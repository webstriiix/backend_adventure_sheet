use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_character, create_test_user};

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_class_level_without_subclass_id_preserves_existing_subclass(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "hero_patch", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PatchHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('TEST', 'Test Source') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (1, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO subclasses (id, name, short_name, class_id, source_id, unlock_level) VALUES (10, 'Champion', 'Champion', 1, $1, 3) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary, subclass_id) VALUES ($1, 1, 3, true, 10)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{}/classes/1", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "level": 4 }).to_string()))
        .unwrap();

    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let row = sqlx::query!(
        "SELECT level, subclass_id FROM character_classes WHERE character_id = $1 AND class_id = 1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    assert_eq!(row.level, 4);
    assert_eq!(
        row.subclass_id,
        Some(10),
        "Subclass should be preserved when subclass_id is omitted"
    );

    // Level out of bounds (0 or 21) must return 400
    let req_zero = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{}/classes/1", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "level": 0 }).to_string()))
        .unwrap();
    let resp_zero = app.router.clone().oneshot(req_zero).await.unwrap();
    assert_eq!(resp_zero.status(), StatusCode::BAD_REQUEST);

    let req_over = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{}/classes/1", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "level": 21 }).to_string()))
        .unwrap();
    let resp_over = app.router.oneshot(req_over).await.unwrap();
    assert_eq!(resp_over.status(), StatusCode::BAD_REQUEST);
}
