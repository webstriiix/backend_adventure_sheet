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

async fn get_slots(app: &TestApp, token: &str, character_id: &uuid::Uuid) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{}/spellcasting/slots", character_id))
        .header("Authorization", format!("Bearer {}", token))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    (status, body)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_wizard_level_3(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_wiz", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WizardSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS", "XPHB Slots").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "SlotsWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;

    // Expended one level 1 slot.
    sqlx::query!(
        "INSERT INTO character_spell_slots (character_id, slot_level, expended) VALUES ($1, 1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 3);
    assert!(body["pact_magic"].is_null());

    let slots = body["slots"].as_array().unwrap();
    // Wizard level 3 from the data: 4 level 1 slots and 2 level 2 slots.
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[0]["expended"], 1);
    assert_eq!(slots[0]["remaining"], 3);
    assert_eq!(slots[1]["level"], 2);
    assert_eq!(slots[1]["max"], 2);
    assert_eq!(slots[1]["expended"], 0);
    assert_eq!(slots[1]["remaining"], 2);

    println!("=== JSON_EXAMPLE_WIZARD_LEVEL_3 ===");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_fighter_has_no_caster_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_ftr", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "FighterSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_F", "XPHB Slots F").await;
    let fighter_id = seed_caster_class(
        &app.pool,
        "SlotsFighter",
        source_id,
        "",
        Value::Null,
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, fighter_id, 3, true).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert!(body["caster_level"].is_null());
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);
    assert!(body["pact_magic"].is_null());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_character_without_class(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_nocls", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "NoClassSlots").await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert!(body["slots"].as_array().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_multiclass_two_full_casters(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_multi", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "MultiSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_M", "XPHB Slots M").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "MultiWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let cleric_id = seed_caster_class(
        &app.pool,
        "MultiCleric",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;

    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    assign_class(&app.pool, char_id, cleric_id, 2, false).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    // 3 Wizard levels + 2 Cleric levels = combined caster level 5.
    assert_eq!(body["caster_level"], 5);

    // Multiclass Spellcaster table, level 5 row: [4, 3, 2, 0, 0, 0, 0, 0, 0]
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["level"], 2);
    assert_eq!(slots[1]["max"], 3);
    assert_eq!(slots[2]["level"], 3);
    assert_eq!(slots[2]["max"], 2);

    println!("=== JSON_EXAMPLE_MULTICLASS ===");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_multiclass_with_half_caster_rounds_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_half", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "HalfSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_H", "XPHB Slots H").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "HalfWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "HalfPaladin",
        source_id,
        "1/2",
        wizard_spell_slots(),
        json!([]),
    )
    .await;

    // 3 full levels + 1 half level (rounded up to 1) = combined caster level 4.
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    assign_class(&app.pool, char_id, paladin_id, 1, false).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert_eq!(body["caster_level"], 4);

    // Multiclass Spellcaster table, level 4 row: [4, 3, 0, 0, 0, 0, 0, 0, 0]
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["max"], 3);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_pure_warlock(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_wlk", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WarlockSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_W", "XPHB Slots W").await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "SlotsWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_id, warlock_id, 3, true).await;

    sqlx::query!(
        "INSERT INTO character_pact_slots (character_id, expended) VALUES ($1, 1)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert!(body["caster_level"].is_null());
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);

    // Warlock level 3 from the class table: 2 slots of slot level 2.
    let pact = &body["pact_magic"];
    assert_eq!(pact["class_id"], warlock_id);
    assert_eq!(pact["slot_level"], 2);
    assert_eq!(pact["max"], 2);
    assert_eq!(pact["expended"], 1);
    assert_eq!(pact["remaining"], 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_warlock_and_wizard_are_separate(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_wlwiz", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WarlockWizardSlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_WW", "XPHB Slots WW").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "WWWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "WWWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;

    assign_class(&app.pool, char_id, wizard_id, 3, true).await;
    assign_class(&app.pool, char_id, warlock_id, 2, false).await;

    sqlx::query!(
        "INSERT INTO character_spell_slots (character_id, slot_level, expended) VALUES ($1, 1, 2)",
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

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);

    // The Wizard is the only regular caster, so the class table applies.
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 3);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[0]["expended"], 2);
    assert_eq!(slots[0]["remaining"], 2);

    // Pact Magic is tracked separately.
    let pact = &body["pact_magic"];
    assert_eq!(pact["slot_level"], 1);
    assert_eq!(pact["max"], 2);
    assert_eq!(pact["expended"], 1);
    assert_eq!(pact["remaining"], 1);

    println!("=== JSON_EXAMPLE_WARLOCK_PLUS_WIZARD ===");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_expended_above_max_is_clamped(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "slots_legacy", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "LegacySlots").await;

    let source_id = seed_source(&app.pool, "XPHB_SLOTS_L", "XPHB Slots L").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "LegacyWizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 1, true).await;

    // Legacy data: 9 slots expended for a level that only has 2.
    sqlx::query!(
        "INSERT INTO character_spell_slots (character_id, slot_level, expended) VALUES ($1, 1, 9)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 2);
    assert_eq!(slots[0]["expended"], 2);
    assert_eq!(slots[0]["remaining"], 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spellcasting_slots_other_user_character_returns_404(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_a, _token_a) = create_test_user(&app.pool, "slots_a", TEST_JWT_SECRET).await;
    let (_user_b, token_b) = create_test_user(&app.pool, "slots_b", TEST_JWT_SECRET).await;
    let char_a = create_test_character(&app.pool, user_a, "SlotsHeroA").await;

    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{}/spellcasting/slots", char_a))
        .header("Authorization", format!("Bearer {}", token_b))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}
