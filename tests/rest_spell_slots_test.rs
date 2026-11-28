use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, create_test_character, create_test_user,
    seed_caster_class, seed_source,
};

/// Wizard (XPHB) `rowsSpellProgression`, copied from the dev database.
fn wizard_spell_slots() -> Value {
    json!([
        [2, 0, 0, 0, 0, 0, 0, 0, 0],
        [3, 0, 0, 0, 0, 0, 0, 0, 0],
        [4, 2, 0, 0, 0, 0, 0, 0, 0]
    ])
}

/// Warlock (XPHB) class table, copied from the dev database.
/// Columns: [Invocations, Cantrips, Prepared Spells, Spell Slots, Slot Level].
fn warlock_class_table() -> Value {
    json!([{
        "rows": [
            [1, 2, 2, 1, 1],
            [3, 2, 3, 2, 1],
            [3, 2, 4, 2, 2],
            [3, 3, 5, 2, 2],
            [5, 3, 6, 2, 3],
            [5, 3, 7, 2, 3],
            [6, 3, 8, 2, 4],
            [6, 3, 9, 2, 4],
            [7, 3, 10, 2, 5],
            [7, 4, 10, 2, 5],
            [7, 4, 11, 3, 5],
            [8, 4, 11, 3, 5],
            [8, 4, 12, 3, 5],
            [8, 4, 12, 3, 5],
            [9, 4, 13, 3, 5],
            [9, 4, 13, 3, 5],
            [9, 4, 14, 4, 5],
            [10, 4, 14, 4, 5],
            [10, 4, 15, 4, 5],
            [10, 4, 15, 4, 5]
        ],
        "colLabels": ["Invocations", "Cantrips", "Prepared Spells", "Spell Slots", "Slot Level"]
    }])
}

async fn short_rest(app: &TestApp, token: &str, character_id: &uuid::Uuid) -> StatusCode {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/short-rest", character_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "healing": "none", "hit_dice": [] }).to_string(),
        ))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    resp.status()
}

async fn long_rest(app: &TestApp, token: &str, character_id: &uuid::Uuid) -> StatusCode {
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/long-rest", character_id))
        .header("Authorization", format!("Bearer {}", token))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    resp.status()
}

async fn slot_expended(app: &TestApp, character_id: &uuid::Uuid, level: i32) -> i32 {
    sqlx::query_scalar!(
        "SELECT expended FROM character_spell_slots WHERE character_id = $1 AND slot_level = $2",
        character_id,
        level
    )
    .fetch_optional(&app.pool)
    .await
    .unwrap()
    .unwrap_or(0)
}

async fn pact_expended(app: &TestApp, character_id: &uuid::Uuid) -> i32 {
    sqlx::query_scalar!(
        "SELECT expended FROM character_pact_slots WHERE character_id = $1",
        character_id
    )
    .fetch_optional(&app.pool)
    .await
    .unwrap()
    .unwrap_or(0)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_short_rest_restores_pact_magic_but_not_regular_slots(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "rest_slots", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "RestSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_REST", "XPHB Rest").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "RestWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "RestWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    assign_class(&app.pool, char_id, warlock_id, 2, false).await;

    // One regular level 1 slot and one Pact Magic slot expended.
    sqlx::query!(
        "INSERT INTO character_spell_slots (character_id, slot_level, expended) VALUES ($1, 1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_pact_slots (character_id, expended) VALUES ($1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    assert_eq!(short_rest(&app, &token, &char_id).await, StatusCode::OK);

    // Pact Magic recovers on a short rest...
    assert_eq!(pact_expended(&app, &char_id).await, 0);
    // ...but regular spell slots do not.
    assert_eq!(slot_expended(&app, &char_id, 1).await, 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_long_rest_restores_pact_magic_and_regular_slots(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "rest_long", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "RestLong").await;

    let source_id = seed_source(&app.pool, "XPHB_REST_LONG", "XPHB Rest Long").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "RestLongWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "RestLongWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    assign_class(&app.pool, char_id, warlock_id, 2, false).await;

    sqlx::query!(
        "INSERT INTO character_spell_slots (character_id, slot_level, expended) VALUES ($1, 1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_pact_slots (character_id, expended) VALUES ($1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    assert_eq!(long_rest(&app, &token, &char_id).await, StatusCode::OK);

    assert_eq!(pact_expended(&app, &char_id).await, 0);
    assert_eq!(slot_expended(&app, &char_id, 1).await, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_short_rest_without_pact_slots_row_is_fine(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "rest_nopact", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "RestNoPact").await;

    let source_id = seed_source(&app.pool, "XPHB_REST_NOPACT", "XPHB Rest NoPact").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "RestNoPactWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;

    assert_eq!(short_rest(&app, &token, &char_id).await, StatusCode::OK);
    assert_eq!(pact_expended(&app, &char_id).await, 0);
}
