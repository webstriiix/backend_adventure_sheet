mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::json;
use tower::ServiceExt;

#[sqlx::test]
async fn test_short_rest_validation_failures(pool: sqlx::PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "rest_user", TEST_JWT_SECRET).await;
    let cid = create_test_character(&pool, user_id, "ShortRestHero").await;

    // Seed class with hit die 6 and level 3
    let src_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_REST', 'Source Rest') RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let class_id = sqlx::query_scalar!(
        "INSERT INTO classes (name, source_id, hit_die) VALUES ('Wizard', $1, 6) RETURNING id",
        src_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 3, true)",
        cid,
        class_id
    )
    .execute(&pool)
    .await
    .unwrap();

    // 1. Unowned die size (e.g. d12) -> 400
    let payload = json!({
        "healing": "none",
        "hit_dice": [
            { "die_size": 12, "count": 1 }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid}/short-rest"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 2. Count exceeds remaining (e.g. 4 d6 when total is 3) -> 400
    let payload = json!({
        "healing": "none",
        "hit_dice": [
            { "die_size": 6, "count": 4 }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid}/short-rest"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. Rolls out of range (e.g. roll 7 on d6) -> 400
    let payload = json!({
        "healing": "rolls",
        "hit_dice": [
            { "die_size": 6, "count": 1, "rolls": [7] }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid}/short-rest"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}
