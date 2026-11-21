mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrations = "./migrations")]
async fn test_death_saves_range_validation(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "death_save_user", TEST_JWT_SECRET).await;
    let cid = create_test_character(&app.pool, user_id, "DeathSaver").await;

    // Test out of range successes (4) -> should fail with 400
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{cid}/death-saves"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"successes": 4, "failures": 0}).to_string(),
        ))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Test out of range failures (-1) -> should fail with 400
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{cid}/death-saves"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"successes": 0, "failures": -1}).to_string(),
        ))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Test valid range (3 successes, 2 failures) -> 200
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{cid}/death-saves"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({"successes": 3, "failures": 2}).to_string(),
        ))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}
