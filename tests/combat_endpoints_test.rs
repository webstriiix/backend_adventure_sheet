use adventure_sheets::models::character::DeathSaveResponse;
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
async fn test_death_save_outcome_is_snake_case_in_json(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "combat_hero", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "CombatHero").await;

    // Drop to 0 HP so character is dying
    sqlx::query!(
        "UPDATE characters SET current_hp = 0, death_saves_successes = 0, death_saves_failures = 0 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Roll a natural 20
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/death-saves/roll", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "roll": 20 }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    // Verify snake_case outcomes in actual JSON responses
    assert_eq!(body["result"]["outcome"], "critical_success");

    // Also verify deserialization into DeathSaveResponse
    let typed: DeathSaveResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(typed.result.outcome.as_str(), "critical_success");
}
