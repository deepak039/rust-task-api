# Setup & Run — Complete Commands

Copy-paste runnable. Needs `cargo`, `curl`, `python3` (used to extract ids/tokens).

## 1. Install Rust (skip if already installed)
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustc --version   # expect 1.70+ (built/tested on 1.94)
```

## 2. Build
```bash
cd rust-task-api
cp .env.example .env
cargo build
```

## 3. Run tests
```bash
cargo test        # 2 integration tests: full flow + 2FA rejection cases
```

## 4. Start the server
```bash
rm -f tasks.db                 # fresh DB (optional)
cargo run                      # serves http://localhost:3000
```
Leave running. Migration runs automatically on startup. Open a second terminal
for the workflow below.

---

## 5. Full validation workflow — one block, no manual edits
Paste this whole block in a second terminal. It extracts every id/token itself.

```bash
B=http://localhost:3000
J(){ python3 -c "import sys,json;print(json.load(sys.stdin)$1)"; }

# 1) seed users
curl -s -X POST $B/seed/users | python3 -m json.tool

# 2) ADMIN: login -> challenge (NOT a JWT)
ACID=$(curl -s -X POST $B/auth/login -H 'Content-Type: application/json' \
  -d '{"email":"admin@example.com","password":"Admin@123"}' | J "['login_challenge_id']")

# 3) read OTP from dev email log
ACODE=$(curl -s $B/dev/email-logs/latest | J "['code']")

# 4) verify -> ADMIN JWT
ATOK=$(curl -s -X POST $B/auth/verify-2fa -H 'Content-Type: application/json' \
  -d "{\"login_challenge_id\":\"$ACID\",\"code\":\"$ACODE\"}" | J "['access_token']")
echo "ADMIN token acquired (len ${#ATOK})"

# 5) create 5 tasks, capture first 3 ids
mk(){ curl -s -X POST $B/tasks -H "Authorization: Bearer $ATOK" \
  -H 'Content-Type: application/json' -d "$1" | J "['id']"; }
ID1=$(mk '{"title":"T1 high","priority":"high"}')
ID2=$(mk '{"title":"T2 medium","priority":"medium"}')
ID3=$(mk '{"title":"T3 low","priority":"low"}')
mk '{"title":"T4 admin-keep","priority":"medium"}' >/dev/null
mk '{"title":"T5 admin-keep","priority":"low"}'    >/dev/null
echo "created 5 tasks"

# 6) assign 3 to James
curl -s -X POST $B/tasks/assign -H "Authorization: Bearer $ATOK" \
  -H 'Content-Type: application/json' \
  -d "{\"task_ids\":[\"$ID1\",\"$ID2\",\"$ID3\"],\"assignee_email\":\"jamesbond@example.com\"}" \
  | python3 -m json.tool

# 7+8) JAMES: login + verify -> JAMES JWT
JCID=$(curl -s -X POST $B/auth/login -H 'Content-Type: application/json' \
  -d '{"email":"jamesbond@example.com","password":"Bond@123"}' | J "['login_challenge_id']")
JCODE=$(curl -s $B/dev/email-logs/latest | J "['code']")
JTOK=$(curl -s -X POST $B/auth/verify-2fa -H 'Content-Type: application/json' \
  -d "{\"login_challenge_id\":\"$JCID\",\"code\":\"$JCODE\"}" | J "['access_token']")
echo "JAMES token acquired (len ${#JTOK})"

# 9) James creates a task -> expect 403
echo -n "James create task HTTP: "
curl -s -o /dev/null -w "%{http_code}\n" -X POST $B/tasks \
  -H "Authorization: Bearer $JTOK" -H 'Content-Type: application/json' -d '{"title":"nope"}'

# 10) view-my-tasks -> 3 tasks, cache.hit=false
echo "--- view #1 (expect cache.hit=false, 3 tasks) ---"
curl -s $B/tasks/view-my-tasks -H "Authorization: Bearer $JTOK" | python3 -m json.tool

# 11) view again -> cache.hit=true
echo "--- view #2 (expect cache.hit=true) ---"
curl -s $B/tasks/view-my-tasks -H "Authorization: Bearer $JTOK" | python3 -m json.tool
```

Expected results:
- step 9 prints `403`
- view #1 → `"cache": { "hit": false }`, `"total_assigned_tasks": 3`
- view #2 → `"cache": { "hit": true }`

## 6. Optional checks
```bash
cargo fmt --all          # format
cargo clippy --all-targets   # lint (clean)
```

## Seed credentials
| Email                  | Password   | Role  |
|------------------------|------------|-------|
| admin@example.com      | `Admin@123`| admin |
| jamesbond@example.com  | `Bond@123` | staff |
