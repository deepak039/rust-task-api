# AI Usage

I used **Claude (Claude Code)** as an assistant to scaffold and draft parts of this project — the module layout (`auth`, `cache`, `handlers`, `models`, `lib`), argon2 hashing, JWT issue/decode, the `AuthUser` extractor, the 2FA challenge flow, the per-user in-memory cache, and the two integration tests in `tests/flow.rs`.

I directed the design, reviewed all generated code, and made the key fixes myself: switching the schema runner to `sqlx::raw_sql` (the prepared `query` only ran the first statement of the multi-table migration), adding `#[async_trait]` to the `FromRequestParts` impl for axum 0.7, and confirming the negative paths (wrong code, reused code, expired rejection, bad password).

I verified the full workflow end to end against a running instance (seed → login → 2FA → create → assign → 403 → view-my-tasks cache miss/hit) and can explain every part — the 2FA challenge lifecycle, role enforcement, the cache hit/miss/invalidation logic, and the JWT claim flow.