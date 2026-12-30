mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user,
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
async fn conditions_crud_normalization_validation_and_ownership(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cond_owner", TEST_JWT_SECRET).await;
    let (_, other_token) = create_test_user(&pool, "cond_other", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "CondHero").await;

    // 1. New character starts with empty conditions and exhaustion 0
    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "conditions": [], "exhaustion": 0 }));

    // 2. PUT then GET returns the same conditions
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned", "Prone"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Poisoned", "Prone"], "exhaustion": 0 })
    );

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Poisoned", "Prone"], "exhaustion": 0 })
    );

    // 3. PUT replaces, not appends; normalizes case, whitespace, and duplicates
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": [" blinded ", "PRONE", "Blinded"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Blinded", "Prone"], "exhaustion": 0 })
    );

    // 4. Unknown condition returns 400 and leaves existing list unchanged
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned", "Sleepy"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let msg = body["error"].as_str().unwrap_or("");
    assert!(
        msg.contains("unknown condition: Sleepy"),
        "unexpected error message: {body}"
    );

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Blinded", "Prone"], "exhaustion": 0 })
    );

    // 5. Empty list clears all conditions
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "conditions": [], "exhaustion": 0 }));

    // 6. Another user gets 404 for both GET and PUT
    let (status, _) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &other_token,
        Some(json!({ "conditions": ["Poisoned"] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn exhaustion_sync_bounds_and_long_rest(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "exh_owner", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "ExhHero").await;

    // 1. Omitting exhaustion with "Exhaustion" in conditions when level is 0 -> sets 1
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Exhaustion"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Exhaustion"], "exhaustion": 1 })
    );

    // 2. Setting exhaustion = 3 without "Exhaustion" in conditions -> appends "Exhaustion"
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned"], "exhaustion": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Poisoned", "Exhaustion"], "exhaustion": 3 })
    );

    // 3. Omitting exhaustion with "Exhaustion" in conditions -> keeps stored level 3
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned", "Exhaustion"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Poisoned", "Exhaustion"], "exhaustion": 3 })
    );

    // 4. Out-of-bounds exhaustion (-1 or 7) -> 400 and leaves state unchanged
    for bad in [-1, 7] {
        let (status, body) = send(
            &app,
            Method::PUT,
            format!("/characters/{}/conditions", char_id),
            &token,
            Some(json!({ "conditions": [], "exhaustion": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let msg = body["error"].as_str().unwrap_or("");
        assert!(
            msg.contains("exhaustion must be between 0 and 6"),
            "unexpected error message: {body}"
        );
    }

    // 5. Setting exhaustion = 0 removes "Exhaustion"
    let (status, body) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned", "Exhaustion"], "exhaustion": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "conditions": ["Poisoned"], "exhaustion": 0 }));

    // 6. Long rest reduces exhaustion: 2 -> 1 (keeps "Exhaustion"), 1 -> 0 (removes "Exhaustion"), Poisoned stays
    let (status, _) = send(
        &app,
        Method::PUT,
        format!("/characters/{}/conditions", char_id),
        &token,
        Some(json!({ "conditions": ["Poisoned"], "exhaustion": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/long-rest", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conditions": ["Poisoned", "Exhaustion"], "exhaustion": 1 })
    );

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/long-rest", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/conditions", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "conditions": ["Poisoned"], "exhaustion": 0 }));
}
