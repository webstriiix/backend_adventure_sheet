//! The documented 400 "invalid input" responses must actually reject bad input
//! instead of silently creating unusable rows.

mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TestApp;
use sqlx::PgPool;
use tower::ServiceExt;

async fn post_json(
    app: &TestApp,
    path: &str,
    body: &str,
    token: Option<&str>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    let resp = app
        .router
        .clone()
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

#[sqlx::test(migrations = "./migrations")]
async fn test_signup_rejects_malformed_credentials(pool: PgPool) {
    let app = TestApp::new(pool);

    for (label, body) in [
        (
            "blank username",
            r#"{"username":"","email":"a@b.co","password":"password123"}"#,
        ),
        (
            "invalid email",
            r#"{"username":"okuser","email":"bad","password":"password123"}"#,
        ),
        (
            "short password",
            r#"{"username":"okuser2","email":"a@b.co","password":"y"}"#,
        ),
    ] {
        let (status, body) = post_json(&app, "/signup", body, None).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{label} should be 400: {body}"
        );
        let json: serde_json::Value = serde_json::from_str(&body).expect("json error body");
        assert!(
            json["error"].is_string(),
            "{label} should return a JSON error"
        );
    }

    // A well-formed payload still succeeds.
    let (status, _) = post_json(
        &app,
        "/signup",
        r#"{"username":"gooduser","email":"good@example.com","password":"password123"}"#,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_create_character_rejects_invalid_data(pool: PgPool) {
    let app = TestApp::new(pool);
    let (_uid, token) =
        common::create_test_user(&app.pool, "valid_user", common::TEST_JWT_SECRET).await;
    // `create_character` links the chosen class, so it has to exist in this
    // isolated database.
    let source_id = common::seed_source(&app.pool, "valid-src", "Valid Source").await;
    let class_id = common::seed_class(&app.pool, "ValidFighter", source_id).await;

    let base = |name: &str, str_score: i32| {
        format!(
            r#"{{"name":"{name}","class_id":{class_id},"str":{str_score},"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10}}"#
        )
    };

    for (label, body) in [
        ("blank name", base("", 10)),
        ("ability score too high", base("Hero", 99)),
        ("ability score too low", base("Hero", 0)),
    ] {
        let (status, resp) = post_json(&app, "/characters", &body, Some(&token)).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "{label} should be 400: {resp}"
        );
    }

    // `POST /characters` documents 200 (not 201) for a successful creation.
    let (status, _) = post_json(&app, "/characters", &base("Valid Hero", 10), Some(&token)).await;
    assert_eq!(status, StatusCode::OK);
}
