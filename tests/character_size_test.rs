mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_user, seed_class, seed_source};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn send(
    app: &TestApp,
    method: Method,
    uri: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", bearer(token))
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.router.clone().oneshot(request).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrations = "./migrations")]
async fn size_is_optional_checked_and_can_be_cleared(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "2024").await;
    let class = seed_class(&pool, "Warlock", src).await;
    let (_, token) = create_test_user(&pool, "size@example.com", TEST_JWT_SECRET).await;
    let app = TestApp::new(pool);
    let with = |mut body: Value, size: Option<&str>| {
        if let Some(size) = size {
            body["size"] = json!(size);
        }
        body
    };
    let new = json!({"name": "Hexer", "class_id": class,
        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10});

    let (status, plain) = send(&app, Method::POST, "/characters", &token, new.clone()).await;
    assert_eq!(status, StatusCode::OK, "{plain}");
    assert_eq!(plain["size"], Value::Null);
    let huge = with(new.clone(), Some("Enormous"));
    let (status, _) = send(&app, Method::POST, "/characters", &token, huge).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let small = with(new, Some("small"));
    let (_, character) = send(&app, Method::POST, "/characters", &token, small).await;
    assert_eq!(character["size"], "Small");

    let uri = format!("/characters/{}", character["id"].as_str().unwrap());
    let update = json!({"name": "Hexer", "experience_pts": 0, "max_hp": 8, "current_hp": 8,
        "temp_hp": 0, "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10});
    for (size, expected) in [
        (None, json!("Small")),
        (Some("Medium"), json!("Medium")),
        (Some(""), Value::Null),
    ] {
        let body = with(update.clone(), size);
        let (status, saved) = send(&app, Method::PUT, &uri, &token, body).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["size"], expected, "{size:?}");
    }
    let bad = with(update, Some("Enormous"));
    let (status, _) = send(&app, Method::PUT, &uri, &token, bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
