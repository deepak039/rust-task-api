pub mod auth;
pub mod cache;
pub mod handlers;
pub mod models;

use std::sync::Arc;

use axum::{
    routing::{get, post},
    Router,
};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::SqlitePool;

use cache::TaskCache;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub cache: Arc<TaskCache>,
}

/// Connect to SQLite and run the schema. `max_connections = 1` so an
/// in-memory `sqlite::memory:` URL stays alive for the whole test.
pub async fn init_state(db_url: &str) -> AppState {
    let db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect(db_url)
        .await
        .expect("connect sqlite");

    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&db)
        .await
        .expect("run migration");

    AppState {
        db,
        cache: Arc::new(TaskCache::new()),
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/seed/users", post(handlers::seed_users))
        .route("/auth/login", post(handlers::login))
        .route("/auth/verify-2fa", post(handlers::verify_2fa))
        .route("/dev/email-logs/latest", get(handlers::latest_email))
        .route(
            "/tasks",
            post(handlers::create_task).get(handlers::list_tasks),
        )
        .route("/tasks/assign", post(handlers::assign_tasks))
        .route("/tasks/view-my-tasks", get(handlers::view_my_tasks))
        .with_state(state)
}
