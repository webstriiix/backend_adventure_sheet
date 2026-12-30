mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user, seed_source,
    seed_spell,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn send(
    app: &TestApp,
    method: Method,
    uri: String,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", bearer(token));
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app
        .router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

#[sqlx::test]
async fn concentration_crud_validation_and_ownership(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "conc_owner", TEST_JWT_SECRET).await;
    let (_, other_token) = create_test_user(&pool, "conc_other", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "ConcHero").await;

    let source_id = seed_source(&pool, "TEST_CONC", "Test Source").await;
    let spell1_id = seed_spell(&pool, "TestFocusOne", source_id, 1, "Abjuration").await;
    let spell2_id = seed_spell(&pool, "TestFocusTwo", source_id, 2, "Evocation").await;

    // 1. Initially null
    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/concentration", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": null }));

    // 2. PUT then GET returns the same spell_id
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/concentration", char_id),
        &token,
        Some(json!({ "spell_id": spell1_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": spell1_id }));

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/concentration", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": spell1_id }));

    // 3. Replace with another spell
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/concentration", char_id),
        &token,
        Some(json!({ "spell_id": spell2_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": spell2_id }));

    // 4. Unknown spell returns 400 and leaves previous value unchanged
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/concentration", char_id),
        &token,
        Some(json!({ "spell_id": 999999 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let msg = body["error"].as_str().unwrap_or("");
    assert!(
        msg.contains("unknown spell: 999999"),
        "unexpected error message: {body}"
    );

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/concentration", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": spell2_id }));

    // 5. null clears concentration
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/concentration", char_id),
        &token,
        Some(json!({ "spell_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "spell_id": null }));

    // 6. Another user gets 404 for both GET and PUT
    let (status, _) = send(
        &app,
        Method::GET,
        format!("/characters/{}/concentration", char_id),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/concentration", char_id),
        &other_token,
        Some(json!({ "spell_id": spell1_id })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
