use rust_task_api::{build_router, init_state};
use serde_json::{json, Value};

// Spin up the app on an ephemeral port backed by a private in-memory DB.
async fn spawn() -> String {
    let state = init_state("sqlite::memory:").await;
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

// Run login + 2FA and return the JWT for an email/password pair.
async fn login_2fa(c: &reqwest::Client, base: &str, email: &str, pw: &str) -> String {
    let login: Value = c
        .post(format!("{base}/auth/login"))
        .json(&json!({ "email": email, "password": pw }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        login.get("access_token").is_none(),
        "login must NOT return a JWT"
    );
    let challenge = login["login_challenge_id"].as_str().unwrap().to_string();

    let mail: Value = c
        .get(format!("{base}/dev/email-logs/latest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = mail["code"].as_str().unwrap().to_string();

    let verify: Value = c
        .post(format!("{base}/auth/verify-2fa"))
        .json(&json!({ "login_challenge_id": challenge, "code": code }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    verify["access_token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn full_validation_flow() {
    let base = spawn().await;
    let c = reqwest::Client::new();

    // seed
    c.post(format!("{base}/seed/users")).send().await.unwrap();

    // admin 2FA -> JWT
    let admin = login_2fa(&c, &base, "admin@example.com", "Admin@123").await;

    // create 5 tasks
    let mut ids = vec![];
    for (i, prio) in ["high", "medium", "low", "medium", "low"]
        .iter()
        .enumerate()
    {
        let r: Value = c
            .post(format!("{base}/tasks"))
            .bearer_auth(&admin)
            .json(&json!({ "title": format!("Task {i}"), "priority": prio }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        ids.push(r["id"].as_str().unwrap().to_string());
    }
    assert_eq!(ids.len(), 5);

    // assign first 3 to James
    let assign: Value = c
        .post(format!("{base}/tasks/assign"))
        .bearer_auth(&admin)
        .json(&json!({ "task_ids": &ids[..3], "assignee_email": "jamesbond@example.com" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(assign["assigned_count"], 3);

    // James 2FA -> JWT
    let james = login_2fa(&c, &base, "jamesbond@example.com", "Bond@123").await;

    // James cannot create a task -> 403
    let resp = c
        .post(format!("{base}/tasks"))
        .bearer_auth(&james)
        .json(&json!({ "title": "nope" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);

    // first view -> cache miss, exactly 3 tasks
    let v1: Value = c
        .get(format!("{base}/tasks/view-my-tasks"))
        .bearer_auth(&james)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v1["cache"]["hit"], false);
    assert_eq!(v1["summary"]["total_assigned_tasks"], 3);
    assert_eq!(v1["tasks"].as_array().unwrap().len(), 3);
    assert_eq!(v1["user"]["role"], "staff");

    // second view -> cache hit
    let v2: Value = c
        .get(format!("{base}/tasks/view-my-tasks"))
        .bearer_auth(&james)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v2["cache"]["hit"], true);
}

#[tokio::test]
async fn rejects_wrong_and_reused_codes() {
    let base = spawn().await;
    let c = reqwest::Client::new();
    c.post(format!("{base}/seed/users")).send().await.unwrap();

    // wrong code rejected
    let login: Value = c
        .post(format!("{base}/auth/login"))
        .json(&json!({ "email": "admin@example.com", "password": "Admin@123" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let challenge = login["login_challenge_id"].as_str().unwrap().to_string();
    let bad = c
        .post(format!("{base}/auth/verify-2fa"))
        .json(&json!({ "login_challenge_id": challenge, "code": "000000" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);

    // correct code works once, reuse rejected
    let mail: Value = c
        .get(format!("{base}/dev/email-logs/latest"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let code = mail["code"].as_str().unwrap().to_string();
    let ok = c
        .post(format!("{base}/auth/verify-2fa"))
        .json(&json!({ "login_challenge_id": challenge, "code": code }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 200);
    let reuse = c
        .post(format!("{base}/auth/verify-2fa"))
        .json(&json!({ "login_challenge_id": challenge, "code": code }))
        .send()
        .await
        .unwrap();
    assert_eq!(reuse.status(), 400);
}
