mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TestApp;
use sqlx::PgPool;
use tower::ServiceExt;

/// Regression: a freshly created character has no `character_classes` row, so a
/// `LEFT JOIN character_classes` yields NULL `class_id`. `GET /characters` and
/// `GET /characters/{id}` must still return 200 with `class_id: null` instead of
/// a 500 `ColumnDecode` database error.
#[sqlx::test(migrations = "./migrations")]
async fn test_classless_character_reads_succeed(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) =
        common::create_test_user(&app.pool, "classless_user", common::TEST_JWT_SECRET).await;
    let cid = common::create_test_character(&app.pool, user_id, "Classless Hero").await;

    let list_resp = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/characters")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        list_resp.status(),
        StatusCode::OK,
        "GET /characters must not fail when a character has no primary class"
    );
    let body = axum::body::to_bytes(list_resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert!(
        json[0]["class_id"].is_null(),
        "class_id should be null without a class, got {}",
        json[0]["class_id"]
    );
    assert_eq!(json[0]["name"], "Classless Hero");

    let single = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(format!("/characters/{cid}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(
        single.status(),
        StatusCode::OK,
        "GET /characters/{{id}} must not fail when the character has no primary class"
    );
    let body = axum::body::to_bytes(single.into_body(), 1 << 20)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(json["class_id"].is_null());
}
