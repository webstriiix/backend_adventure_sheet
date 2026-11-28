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
        [4, 2, 0, 0, 0, 0, 0, 0, 0],
        [4, 3, 0, 0, 0, 0, 0, 0, 0],
        [4, 3, 2, 0, 0, 0, 0, 0, 0],
        [4, 3, 3, 0, 0, 0, 0, 0, 0],
        [4, 3, 3, 1, 0, 0, 0, 0, 0],
        [4, 3, 3, 2, 0, 0, 0, 0, 0],
        [4, 3, 3, 3, 1, 0, 0, 0, 0],
        [4, 3, 3, 3, 2, 0, 0, 0, 0],
        [4, 3, 3, 3, 2, 1, 0, 0, 0],
        [4, 3, 3, 3, 2, 1, 0, 0, 0],
        [4, 3, 3, 3, 2, 1, 1, 0, 0],
        [4, 3, 3, 3, 2, 1, 1, 0, 0],
        [4, 3, 3, 3, 2, 1, 1, 1, 0],
        [4, 3, 3, 3, 2, 1, 1, 1, 0],
        [4, 3, 3, 3, 2, 1, 1, 1, 1],
        [4, 3, 3, 3, 3, 1, 1, 1, 1],
        [4, 3, 3, 3, 3, 2, 1, 1, 1],
        [4, 3, 3, 3, 3, 2, 2, 1, 1]
    ])
}

async fn patch_slot(
    app: &TestApp,
    token: &str,
    character_id: &uuid::Uuid,
    level: i32,
    expended: i32,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("PATCH")
        .uri(format!(
            "/characters/{}/spell-slots/{}",
            character_id, level
        ))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "expended": expended }).to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

/// Seed a level 3 Wizard so the level 1 slots have a maximum of 4 and the
/// level 2 slots a maximum of 2.
async fn seed_wizard_level_3(app: &TestApp, user_id: uuid::Uuid, name: &str) -> (uuid::Uuid, i32) {
    let char_id = create_test_character(&app.pool, user_id, name).await;
    let source_id = seed_source(&app.pool, "XPHB_PATCH_SLOTS", "XPHB Patch Slots").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "PatchSlotsWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    (char_id, wizard_id)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_within_maximum_is_accepted(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_ok", TEST_JWT_SECRET).await;
    let (char_id, _wizard_id) = seed_wizard_level_3(&app, user_id, "SlotOk").await;

    // Level 1 has 4 slots at Wizard level 3.
    let (status, body) = patch_slot(&app, &token, &char_id, 1, 4).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["slot_level"], 1);
    assert_eq!(body["expended"], 4);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_above_maximum_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_over", TEST_JWT_SECRET).await;
    let (char_id, _wizard_id) = seed_wizard_level_3(&app, user_id, "SlotOver").await;

    // Level 1 only has 4 slots.
    let (status, _body) = patch_slot(&app, &token, &char_id, 1, 5).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Nothing was written.
    let rows: i64 = sqlx::query_scalar!(
        "SELECT count(*) FROM character_spell_slots WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_negative_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_neg", TEST_JWT_SECRET).await;
    let (char_id, _wizard_id) = seed_wizard_level_3(&app, user_id, "SlotNeg").await;

    let (status, _body) = patch_slot(&app, &token, &char_id, 1, -1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_level_without_slots_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_nolevel", TEST_JWT_SECRET).await;
    let (char_id, _wizard_id) = seed_wizard_level_3(&app, user_id, "SlotNoLevel").await;

    // A level 3 Wizard has no level 4 slots.
    let (status, _body) = patch_slot(&app, &token, &char_id, 4, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Level 0 and level 10 are outside 1..=9.
    let (status0, _b0) = patch_slot(&app, &token, &char_id, 0, 1).await;
    assert_eq!(status0, StatusCode::BAD_REQUEST);

    let (status10, _b10) = patch_slot(&app, &token, &char_id, 10, 1).await;
    assert_eq!(status10, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_zero_is_accepted(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_zero", TEST_JWT_SECRET).await;
    let (char_id, _wizard_id) = seed_wizard_level_3(&app, user_id, "SlotZero").await;

    let (status, body) = patch_slot(&app, &token, &char_id, 1, 0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["expended"], 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_spell_slot_without_caster_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slot_nocaster", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "SlotNoCaster").await;

    // No class at all: there is no slot table to validate against.
    let (status, _body) = patch_slot(&app, &token, &char_id, 1, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
