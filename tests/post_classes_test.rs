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
async fn test_post_classes_returns_409_on_duplicate_and_400_when_total_level_exceeds_20(
    pool: PgPool,
) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "hero_multi", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "MultiHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('TEST_MULTI', 'Test Multi Source') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (1, 'Fighter', $1, 10), (2, 'Wizard', $1, 6) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Assign primary class Fighter level 1
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 1, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Adding Fighter again should return 409 Conflict
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 1 }).to_string()))
        .unwrap();

    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "Duplicate class must return 409 Conflict"
    );

    // Now set Fighter level to 20
    sqlx::query!(
        "UPDATE character_classes SET level = 20 WHERE character_id = $1 AND class_id = 1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Adding Wizard (level 1) would bring total level to 21 -> must return 400 Bad Request
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 2 }).to_string()))
        .unwrap();

    let resp2 = app.router.oneshot(req2).await.unwrap();
    assert_eq!(
        resp2.status(),
        StatusCode::BAD_REQUEST,
        "Adding class that exceeds total level 20 must return 400 Bad Request"
    );
}
