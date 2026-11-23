use adventure_sheets::models::character::Character;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_user, seed_class, seed_source};

async fn post_empty(app: &TestApp, uri: &str, token: Option<&str>) -> (StatusCode, String) {
    let mut builder = Request::builder().method("POST").uri(uri);

    if let Some(tok) = token {
        builder = builder.header("authorization", format!("Bearer {tok}"));
    }

    let req = builder
        .body(Body::empty())
        .expect("Failed to build request");

    let response = app
        .router
        .clone()
        .oneshot(req)
        .await
        .expect("Failed to execute request");

    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("Failed to read response body");
    let body_str = String::from_utf8_lossy(&bytes).into_owned();

    (status, body_str)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_long_rest_requires_at_least_1_hp(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "rest_tester", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "rest-src", "Rest Source").await;
    let class_id = seed_class(&app.pool, "RestFighter", source_id).await;

    // Create character with 0 HP (unconscious/downed)
    let char_id = Uuid::new_v4();
    sqlx::query!(
        r#"
        INSERT INTO characters (
            id, user_id, name, str, dex, con, int, wis, cha,
            max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures,
            cp, sp, ep, gp, pp
        )
        VALUES (
            $1, $2, 'Fallen Hero', 10, 10, 10, 10, 10, 10,
            20, 0, 0, 1, 2,
            0, 0, 0, 0, 0
        )
        "#,
        char_id,
        user_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        char_id,
        class_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Add expended hit dice and spell slots to verify state is untouched on 400
    sqlx::query!(
        "INSERT INTO character_hit_dice (character_id, die_size, expended) VALUES ($1, 10, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. Long rest with 0 HP should return 400 Bad Request
    let (status, resp) = post_empty(
        &app,
        &format!("/characters/{char_id}/long-rest"),
        Some(&token),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "Long rest on 0 HP must return 400: {resp}"
    );

    // Verify database state is completely unchanged
    let char_after = sqlx::query!(
        "SELECT current_hp, death_saves_successes, death_saves_failures FROM characters WHERE id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    assert_eq!(char_after.current_hp, 0, "current_hp must remain 0");
    assert_eq!(
        char_after.death_saves_successes, 1,
        "death saves successes must be unchanged"
    );
    assert_eq!(
        char_after.death_saves_failures, 2,
        "death saves failures must be unchanged"
    );

    let hd_after = sqlx::query!(
        "SELECT expended FROM character_hit_dice WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(hd_after.expended, 1, "Hit dice must remain expended");

    // 2. Now set current_hp to 1: Long rest should succeed (200 OK) and restore full HP and reset death saves
    sqlx::query!(
        "UPDATE characters SET current_hp = 1 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status_ok, resp_ok) = post_empty(
        &app,
        &format!("/characters/{char_id}/long-rest"),
        Some(&token),
    )
    .await;

    assert_eq!(
        status_ok,
        StatusCode::OK,
        "Long rest on 1 HP must return 200: {resp_ok}"
    );
    let char_rested: Character = serde_json::from_str(&resp_ok).expect("Valid Character JSON");
    assert_eq!(
        char_rested.current_hp, 20,
        "HP must be restored to max_hp (20)"
    );
    assert_eq!(char_rested.death_saves_successes, 0);
    assert_eq!(char_rested.death_saves_failures, 0);

    let hd_rested = sqlx::query!(
        "SELECT expended FROM character_hit_dice WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(hd_rested.expended, 0, "Hit dice must be restored");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_long_rest_clears_temp_hp(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "temp_tester", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "temp-src", "Temp Source").await;
    let class_id = seed_class(&app.pool, "TempFighter", source_id).await;

    let char_id = Uuid::new_v4();
    sqlx::query!(
        r#"
        INSERT INTO characters (
            id, user_id, name, str, dex, con, int, wis, cha,
            max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures,
            cp, sp, ep, gp, pp
        )
        VALUES (
            $1, $2, 'Temp Hero', 10, 10, 10, 10, 10, 10,
            20, 10, 8, 0, 0,
            0, 0, 0, 0, 0
        )
        "#,
        char_id,
        user_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        char_id,
        class_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status_ok, resp_ok) = post_empty(
        &app,
        &format!("/characters/{char_id}/long-rest"),
        Some(&token),
    )
    .await;

    assert_eq!(status_ok, StatusCode::OK);
    let char_rested: Character = serde_json::from_str(&resp_ok).expect("Valid Character JSON");
    assert_eq!(
        char_rested.temp_hp, 0,
        "temp_hp must be cleared to 0 after long rest"
    );

    let char_db = sqlx::query!("SELECT temp_hp FROM characters WHERE id = $1", char_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(char_db.temp_hp, 0, "temp_hp in DB must be 0");
}
