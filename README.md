# Rust Task Management API

Task management backend with email-based two-factor login, role-based access
(admin / staff), task assignment, and per-user caching.

Stack: **Rust 2021 · Axum · SQLx (SQLite) · jsonwebtoken · Argon2 · Tokio**.

## Design at a glance

| Concern        | Choice |
|----------------|--------|
| Web framework  | Axum 0.7 |
| DB             | SQLite via SQLx (runtime queries, no compile-time DB needed) |
| Migrations     | `migrations/0001_init.sql`, run on startup (idempotent `CREATE TABLE IF NOT EXISTS`) |
| Auth           | JWT (HS256), 12h expiry. `AuthUser` extractor reads `Authorization: Bearer` |
| Passwords      | Argon2 hashing |
| 2FA            | 6-digit OTP, hashed in DB, 5-min expiry, single-use |
| Email          | Dev `email_logs` table (no real SMTP); read latest code via an endpoint |
| Cache          | **In-memory** per-user (`Mutex<HashMap>`). See limitation below. |
| Roles          | `admin` (create/assign tasks), `staff` (view own tasks only) |

### Caching note (limitation)
Caching is **in-memory**, scoped to the process — it is lost on restart and is
not shared across instances. Redis would be the production choice. For this
local assignment an in-memory cache is used and documented here. The cache is
invalidated for the affected user whenever tasks are assigned.

## Data model
- **users**: id, full_name, email, hashed_password, role, created_at, updated_at
- **tasks**: id, title, description, status, priority, created_by_id, assigned_to_id, created_at, updated_at
- **login_challenges**: id, user_id, code_hash, expires_at, used, created_at
- **email_logs**: id, to_email, subject, code, challenge_id, created_at

## Endpoints
| Method | Route | Purpose | Auth |
|--------|-------|---------|------|
| POST | `/seed/users` | Create Admin + James Bond | none |
| POST | `/auth/login` | Validate creds, create 2FA challenge, "send" code → returns `login_challenge_id` | none |
| POST | `/auth/verify-2fa` | Verify code → returns JWT | none |
| GET  | `/dev/email-logs/latest` | Dev-only: latest sent code | none |
| POST | `/tasks` | Create a task | admin |
| GET  | `/tasks` | List ALL tasks (with assignee) | admin |
| POST | `/tasks/assign` | Assign tasks to a user | admin |
| GET  | `/tasks/view-my-tasks` | Tasks assigned to caller + cache metadata | any |

## Setup & run
```bash
cp .env.example .env
cargo run            # serves on http://localhost:3000, runs migration on startup
```

## Test
```bash
cargo test           # 2 integration tests cover the full flow + 2FA rejections
```

## Run with Docker
```bash
docker compose up --build       # serves http://localhost:3000, data persisted in a volume
# or plain docker:
docker build -t rust-task-api .
docker run -p 3000:3000 rust-task-api
```

## List all tasks (admin)
James only sees his own tasks via `GET /tasks/view-my-tasks`. To list **every**
task in the system (assigned or not), use the admin-only endpoint:
```bash
curl -s http://localhost:3000/tasks -H "Authorization: Bearer <ADMIN_TOKEN>"
```
Returns `total_tasks` and each task with its `assigned_to` email (`null` if
unassigned). Staff calling this get `403`.

## Seed users (created by `POST /seed/users`)
| Name       | Email                    | Password   | Role  |
|------------|--------------------------|------------|-------|
| Admin User | admin@example.com        | `Admin@123`| admin |
| James Bond | jamesbond@example.com    | `Bond@123` | staff |

## Validation workflow (curl)
```bash
B=http://localhost:3000

# 1. seed users
curl -s -X POST $B/seed/users

# 2. admin login -> 2FA challenge (NOT a JWT)
curl -s -X POST $B/auth/login -H 'Content-Type: application/json' \
  -d '{"email":"admin@example.com","password":"Admin@123"}'
#   -> {"login_challenge_id":"...", ...}

# 3. read the code from the dev email log
curl -s $B/dev/email-logs/latest
#   -> {"code":"518374", "login_challenge_id":"...", ...}

# 4. verify -> admin JWT
curl -s -X POST $B/auth/verify-2fa -H 'Content-Type: application/json' \
  -d '{"login_challenge_id":"<ID>","code":"<CODE>"}'
#   -> {"access_token":"<ADMIN_JWT>", ...}

# 5. create 5 tasks (admin) — capture the first 3 ids
curl -s -X POST $B/tasks -H "Authorization: Bearer <ADMIN_JWT>" \
  -H 'Content-Type: application/json' -d '{"title":"T1","priority":"high"}'
#   ...repeat for medium, low, + 2 more

# 6. assign 3 tasks to James (admin)
curl -s -X POST $B/tasks/assign -H "Authorization: Bearer <ADMIN_JWT>" \
  -H 'Content-Type: application/json' \
  -d '{"task_ids":["<id1>","<id2>","<id3>"],"assignee_email":"jamesbond@example.com"}'

# 7-8. James login + verify (same 2FA steps as above) -> <JAMES_JWT>

# 9. James creates a task -> 403 Forbidden
curl -s -o /dev/null -w "%{http_code}\n" -X POST $B/tasks \
  -H "Authorization: Bearer <JAMES_JWT>" \
  -H 'Content-Type: application/json' -d '{"title":"nope"}'
#   -> 403

# 10. view-my-tasks -> 3 tasks, cache.hit=false
curl -s $B/tasks/view-my-tasks -H "Authorization: Bearer <JAMES_JWT>"

# 11. call again -> cache.hit=true
curl -s $B/tasks/view-my-tasks -H "Authorization: Bearer <JAMES_JWT>"
```

## Final validation response (`GET /tasks/view-my-tasks` as James Bond)
First call — `cache.hit = false`:
```json
{
    "user": {
        "email": "jamesbond@example.com",
        "role": "staff"
    },
    "tasks": [
        {
            "id": "e5c93743-e04e-4894-8180-3fc87c0d0d58",
            "title": "T1 high",
            "status": "todo",
            "priority": "high",
            "assigned_to": "jamesbond@example.com"
        },
        {
            "id": "5ba5d44e-3243-4da2-bf0c-b311c1620819",
            "title": "T2 medium",
            "status": "todo",
            "priority": "medium",
            "assigned_to": "jamesbond@example.com"
        },
        {
            "id": "25972db7-9eba-4658-888f-102a0e510ea7",
            "title": "T3 low",
            "status": "todo",
            "priority": "low",
            "assigned_to": "jamesbond@example.com"
        }
    ],
    "summary": {
        "total_assigned_tasks": 3
    },
    "cache": {
        "hit": false
    }
}
```
Second identical call returns the same body with `"cache": { "hit": true }`.

## 2FA rules enforced
- First login returns `login_challenge_id`, never a JWT.
- Code is 6 digits, hashed in DB (Argon2), expires after 5 minutes, single-use.
- Wrong / expired / reused codes return `400`.
- JWT is issued only after a successful verification.
