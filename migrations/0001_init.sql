-- Users
CREATE TABLE IF NOT EXISTS users (
    id              TEXT PRIMARY KEY,
    full_name       TEXT NOT NULL,
    email           TEXT NOT NULL UNIQUE,
    hashed_password TEXT NOT NULL,
    role            TEXT NOT NULL,            -- 'admin' | 'staff'
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

-- Tasks
CREATE TABLE IF NOT EXISTS tasks (
    id             TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    status         TEXT NOT NULL DEFAULT 'todo',   -- todo | in_progress | done
    priority       TEXT NOT NULL DEFAULT 'medium', -- low | medium | high
    created_by_id  TEXT NOT NULL,
    assigned_to_id TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    FOREIGN KEY (created_by_id)  REFERENCES users(id),
    FOREIGN KEY (assigned_to_id) REFERENCES users(id)
);

-- Two-factor login challenges
CREATE TABLE IF NOT EXISTS login_challenges (
    id          TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL,
    code_hash   TEXT NOT NULL,   -- hashed OTP, never plaintext
    expires_at  TEXT NOT NULL,
    used        INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users(id)
);

-- Dev email log (simulates the inbox that receives the OTP)
CREATE TABLE IF NOT EXISTS email_logs (
    id           TEXT PRIMARY KEY,
    to_email     TEXT NOT NULL,
    subject      TEXT NOT NULL,
    code         TEXT NOT NULL,   -- plaintext code, dev-only inbox
    challenge_id TEXT NOT NULL,
    created_at   TEXT NOT NULL
);
