use axum::{extract::State, http::StatusCode, Json};
use chrono::{Duration, Utc};
use rand::Rng;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::auth::{hash_password, issue_jwt, verify_password, AuthUser};
use crate::models::*;
use crate::AppState;

type ApiError = (StatusCode, Json<Value>);

fn err(code: StatusCode, msg: &str) -> ApiError {
    (code, Json(json!({ "error": msg })))
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

// ---------- POST /seed/users ----------
// Creates Admin and James Bond. Idempotent: skips users that already exist.
pub async fn seed_users(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let seeds = [
        ("Admin User", "admin@example.com", "Admin@123", "admin"),
        ("James Bond", "jamesbond@example.com", "Bond@123", "staff"),
    ];

    let mut created = vec![];
    for (full_name, email, password, role) in seeds {
        let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE email = ?")
            .bind(email)
            .fetch_optional(&st.db)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

        if exists.is_some() {
            created.push(json!({ "email": email, "status": "already_exists" }));
            continue;
        }

        let id = Uuid::new_v4().to_string();
        let ts = now();
        sqlx::query(
            "INSERT INTO users (id, full_name, email, hashed_password, role, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(full_name)
        .bind(email)
        .bind(hash_password(password))
        .bind(role)
        .bind(&ts)
        .bind(&ts)
        .execute(&st.db)
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

        created.push(json!({ "id": id, "email": email, "role": role, "status": "created" }));
    }

    Ok(Json(json!({
        "users": created,
        "note": "default passwords -> admin@example.com:Admin@123, jamesbond@example.com:Bond@123"
    })))
}

// ---------- POST /auth/login ----------
// Validates credentials, creates a 2FA challenge, "emails" a code. Returns challenge id, NOT a JWT.
pub async fn login(
    State(st): State<AppState>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<Value>, ApiError> {
    let user: Option<User> = sqlx::query_as("SELECT * FROM users WHERE email = ?")
        .bind(&body.email)
        .fetch_optional(&st.db)
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    let user = user.ok_or_else(|| err(StatusCode::UNAUTHORIZED, "invalid credentials"))?;

    if !verify_password(&body.password, &user.hashed_password) {
        return Err(err(StatusCode::UNAUTHORIZED, "invalid credentials"));
    }

    // 6-digit one-time code
    let code = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000));
    let challenge_id = Uuid::new_v4().to_string();
    let expires_at = (Utc::now() + Duration::minutes(5)).to_rfc3339();
    let ts = now();

    sqlx::query(
        "INSERT INTO login_challenges (id, user_id, code_hash, expires_at, used, created_at)
         VALUES (?, ?, ?, ?, 0, ?)",
    )
    .bind(&challenge_id)
    .bind(&user.id)
    .bind(hash_password(&code)) // never store plaintext
    .bind(&expires_at)
    .bind(&ts)
    .execute(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    // "send" the email -> dev inbox
    sqlx::query(
        "INSERT INTO email_logs (id, to_email, subject, code, challenge_id, created_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&user.email)
    .bind("Your verification code")
    .bind(&code)
    .bind(&challenge_id)
    .bind(&ts)
    .execute(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    tracing::info!("2FA code for {} = {}", user.email, code);

    Ok(Json(json!({
        "login_challenge_id": challenge_id,
        "message": "2FA code sent. Retrieve it via GET /dev/email-logs/latest",
        "expires_in_seconds": 300
    })))
}

// ---------- GET /dev/email-logs/latest ----------
pub async fn latest_email(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT to_email, subject, code, challenge_id, created_at
         FROM email_logs ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_optional(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    match row {
        Some((to_email, subject, code, challenge_id, created_at)) => Ok(Json(json!({
            "to": to_email,
            "subject": subject,
            "code": code,
            "login_challenge_id": challenge_id,
            "created_at": created_at
        }))),
        None => Err(err(StatusCode::NOT_FOUND, "no emails yet")),
    }
}

// ---------- POST /auth/verify-2fa ----------
pub async fn verify_2fa(
    State(st): State<AppState>,
    Json(body): Json<Verify2faRequest>,
) -> Result<Json<Value>, ApiError> {
    let row: Option<(String, String, String, i64)> = sqlx::query_as(
        "SELECT user_id, code_hash, expires_at, used FROM login_challenges WHERE id = ?",
    )
    .bind(&body.login_challenge_id)
    .fetch_optional(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    let (user_id, code_hash, expires_at, used) =
        row.ok_or_else(|| err(StatusCode::BAD_REQUEST, "unknown challenge"))?;

    if used != 0 {
        return Err(err(StatusCode::BAD_REQUEST, "code already used"));
    }

    let expiry = chrono::DateTime::parse_from_rfc3339(&expires_at)
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "bad expiry"))?;
    if Utc::now() > expiry {
        return Err(err(StatusCode::BAD_REQUEST, "code expired"));
    }

    if !verify_password(&body.code, &code_hash) {
        return Err(err(StatusCode::BAD_REQUEST, "incorrect code"));
    }

    // single-use: burn it
    sqlx::query("UPDATE login_challenges SET used = 1 WHERE id = ?")
        .bind(&body.login_challenge_id)
        .execute(&st.db)
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    let user: User = sqlx::query_as("SELECT * FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_one(&st.db)
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    let token = issue_jwt(&user.id, &user.email, &user.role);

    Ok(Json(json!({
        "access_token": token,
        "token_type": "Bearer",
        "role": user.role
    })))
}

// ---------- POST /tasks (admin only) ----------
pub async fn create_task(
    State(st): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(body): Json<CreateTaskRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if claims.role != "admin" {
        return Err(err(StatusCode::FORBIDDEN, "only admin can create tasks"));
    }

    let id = Uuid::new_v4().to_string();
    let ts = now();
    sqlx::query(
        "INSERT INTO tasks (id, title, description, status, priority, created_by_id, assigned_to_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?)",
    )
    .bind(&id)
    .bind(&body.title)
    .bind(&body.description)
    .bind(&body.status)
    .bind(&body.priority)
    .bind(&claims.sub)
    .bind(&ts)
    .bind(&ts)
    .execute(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "title": body.title,
            "status": body.status,
            "priority": body.priority
        })),
    ))
}

// ---------- GET /tasks (admin only) — list ALL tasks ----------
pub async fn list_tasks(
    State(st): State<AppState>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Value>, ApiError> {
    if claims.role != "admin" {
        return Err(err(StatusCode::FORBIDDEN, "only admin can list all tasks"));
    }

    // join assignee email so the list is readable
    let rows: Vec<(String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT t.id, t.title, t.status, t.priority, u.email
         FROM tasks t
         LEFT JOIN users u ON u.id = t.assigned_to_id
         ORDER BY t.created_at ASC",
    )
    .fetch_all(&st.db)
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

    let tasks: Vec<Value> = rows
        .into_iter()
        .map(|(id, title, status, priority, assignee)| {
            json!({
                "id": id,
                "title": title,
                "status": status,
                "priority": priority,
                "assigned_to": assignee, // null if unassigned
            })
        })
        .collect();

    Ok(Json(json!({
        "total_tasks": tasks.len(),
        "tasks": tasks
    })))
}

// ---------- POST /tasks/assign (admin only) ----------
pub async fn assign_tasks(
    State(st): State<AppState>,
    AuthUser(claims): AuthUser,
    Json(body): Json<AssignTasksRequest>,
) -> Result<Json<Value>, ApiError> {
    if claims.role != "admin" {
        return Err(err(StatusCode::FORBIDDEN, "only admin can assign tasks"));
    }

    let assignee: Option<User> = sqlx::query_as("SELECT * FROM users WHERE email = ?")
        .bind(&body.assignee_email)
        .fetch_optional(&st.db)
        .await
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;
    let assignee = assignee.ok_or_else(|| err(StatusCode::NOT_FOUND, "assignee not found"))?;

    let ts = now();
    let mut assigned = 0;
    for task_id in &body.task_ids {
        let res = sqlx::query("UPDATE tasks SET assigned_to_id = ?, updated_at = ? WHERE id = ?")
            .bind(&assignee.id)
            .bind(&ts)
            .bind(task_id)
            .execute(&st.db)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;
        assigned += res.rows_affected();
    }

    // task set changed -> drop assignee's cached view
    st.cache.invalidate(&assignee.id);

    Ok(Json(json!({
        "assigned_to": assignee.email,
        "assigned_count": assigned
    })))
}

// ---------- GET /tasks/view-my-tasks ----------
pub async fn view_my_tasks(
    State(st): State<AppState>,
    AuthUser(claims): AuthUser,
) -> Result<Json<Value>, ApiError> {
    // cache check
    let (tasks, hit) = match st.cache.get(&claims.sub) {
        Some(cached) => (cached, true),
        None => {
            let rows: Vec<Task> = sqlx::query_as(
                "SELECT * FROM tasks WHERE assigned_to_id = ? ORDER BY created_at ASC",
            )
            .bind(&claims.sub)
            .fetch_all(&st.db)
            .await
            .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?;

            st.cache.set(&claims.sub, rows.clone());
            (rows, false)
        }
    };

    let tasks_json: Vec<Value> = tasks
        .iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "status": t.status,
                "priority": t.priority,
                "assigned_to": claims.email,
            })
        })
        .collect();

    Ok(Json(json!({
        "user": { "email": claims.email, "role": claims.role },
        "tasks": tasks_json,
        "summary": { "total_assigned_tasks": tasks.len() },
        "cache": { "hit": hit }
    })))
}
