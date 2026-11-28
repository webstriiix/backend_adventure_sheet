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

/// Paladin (XPHB) `rowsSpellProgression`, copied verbatim from the dev database.
///
/// Note the rows are only 5 elements wide: a half caster tops out at spell
/// level 5, so spell levels 6 to 9 have no slots at all.
fn paladin_xphb_spell_slots() -> Value {
    json!([
        [2, 0, 0, 0, 0],
        [2, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 2],
        [4, 3, 3, 3, 2]
    ])
}

/// Ranger (XPHB) `rowsSpellProgression`, copied verbatim from the dev database.
fn ranger_xphb_spell_slots() -> Value {
    json!([
        [2, 0, 0, 0, 0],
        [2, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 2],
        [4, 3, 3, 3, 2]
    ])
}

/// Paladin (PHB) `rowsSpellProgression`, copied verbatim from the dev database.
/// Its level 1 row is empty: a 2014 half caster has no slots until level 2.
fn paladin_phb_spell_slots() -> Value {
    json!([
        [0, 0, 0, 0, 0],
        [2, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 2],
        [4, 3, 3, 3, 2]
    ])
}

/// Artificer (TCE) `rowsSpellProgression`, copied verbatim from the dev database.
/// It carries the same `artificer` label as the XPHB Paladin and Ranger.
fn artificer_tce_spell_slots() -> Value {
    json!([
        [2, 0, 0, 0, 0],
        [2, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 0, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 2, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 0, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 1, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 2, 0],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 1],
        [4, 3, 3, 3, 2],
        [4, 3, 3, 3, 2]
    ])
}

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
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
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

/// (a) Paladin XPHB single class level 1: the `artificer` label must resolve to
/// a half caster, so the class table applies and the level 1 row `[2,0,0,0,0]`
/// gives 2 level 1 slots.
#[sqlx::test(migrations = "./migrations")]
async fn test_paladin_xphb_single_class_uses_its_own_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pal_xphb", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PaladinXphb").await;

    let source_id = seed_source(&app.pool, "XPHB_PAL", "XPHB Paladin").await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "Paladin",
        source_id,
        "artificer",
        paladin_xphb_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, paladin_id, 1, true).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 1);

    // Level 1 row of the Paladin XPHB table is [2, 0, 0, 0, 0].
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 2);
    assert_eq!(slots[0]["remaining"], 2);

    println!("=== JSON_EXAMPLE_PALADIN_XPHB_SINGLE ===");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

/// (a cont.) PATCH enforcement for the XPHB Paladin: within the limit passes,
/// above the limit is 400, and spell levels 6 to 9 have no slots at all.
#[sqlx::test(migrations = "./migrations")]
async fn test_paladin_xphb_patch_slot_limits(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pal_patch", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PaladinPatch").await;

    let source_id = seed_source(&app.pool, "XPHB_PAL_PATCH", "XPHB Paladin Patch").await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "Paladin",
        source_id,
        "artificer",
        paladin_xphb_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, paladin_id, 1, true).await;

    // Level 1 has 2 slots: 2 is fine, 3 is not.
    let (ok_status, ok_body) = patch_slot(&app, &token, &char_id, 1, 2).await;
    assert_eq!(ok_status, StatusCode::OK);
    assert_eq!(ok_body["expended"], 2);

    let (over_status, _over_body) = patch_slot(&app, &token, &char_id, 1, 3).await;
    assert_eq!(over_status, StatusCode::BAD_REQUEST);

    // Spell levels 6 to 9 are beyond the 5 element row, so they have no slots.
    for level in 6..=9 {
        let (status, _body) = patch_slot(&app, &token, &char_id, level, 1).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "level {level} must have no slots for a half caster"
        );
    }
}

/// (b) Ranger XPHB single class on a level that has two spell slot levels.
#[sqlx::test(migrations = "./migrations")]
async fn test_ranger_xphb_single_class(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "rng_xphb", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "RangerXphb").await;

    let source_id = seed_source(&app.pool, "XPHB_RNG", "XPHB Ranger").await;
    let ranger_id = seed_caster_class(
        &app.pool,
        "Ranger",
        source_id,
        "artificer",
        ranger_xphb_spell_slots(),
        json!([]),
    )
    .await;
    // Level 5 row is [4, 2, 0, 0, 0]: two spell slot levels.
    assign_class(&app.pool, char_id, ranger_id, 5, true).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 5);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["level"], 2);
    assert_eq!(slots[1]["max"], 2);
}

/// (c) Paladin XPHB 3 + Wizard XPHB 3: the half caster rounds up, so the
/// combined caster level is 2 + 3 = 5 and the slots come from the combined
/// table row 5: [4, 3, 2].
#[sqlx::test(migrations = "./migrations")]
async fn test_paladin_xphb_and_wizard_combined_caster_level(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pal_wiz", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PaladinWizard").await;

    let source_id = seed_source(&app.pool, "XPHB_PAL_WIZ", "XPHB Paladin Wizard").await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "Paladin",
        source_id,
        "artificer",
        paladin_xphb_spell_slots(),
        json!([]),
    )
    .await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, paladin_id, 3, true).await;
    assign_class(&app.pool, char_id, wizard_id, 3, false).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    // Half of 3 Paladin levels rounded up is 2, plus 3 Wizard levels.
    assert_eq!(body["caster_level"], 5);

    // Combined table row 5 from the XPHB book: [4, 3, 2].
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["max"], 3);
    assert_eq!(slots[2]["max"], 2);

    println!("=== JSON_EXAMPLE_PALADIN_XPHB_PLUS_WIZARD ===");
    println!("{}", serde_json::to_string_pretty(&body).unwrap());
}

/// (d) Paladin PHB (label `1/2`) single class level 1: its level 1 row is
/// empty, so the character has no slots at all. No 500, and every PATCH on any
/// level is rejected.
#[sqlx::test(migrations = "./migrations")]
async fn test_paladin_phb_level_1_has_no_slots(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pal_phb", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PaladinPhb").await;

    let source_id = seed_source(&app.pool, "PHB", "Player Handbook 2014").await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "Paladin",
        source_id,
        "1/2",
        paladin_phb_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, paladin_id, 1, true).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 1);
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);

    for level in 1..=9 {
        let (status, _body) = patch_slot(&app, &token, &char_id, level, 1).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "a level 1 PHB Paladin has no slots at any level"
        );
    }
}

/// (e) Paladin PHB plus Wizard PHB follows the 2014 rule, which rounds the
/// half caster down: floor(3 / 2) = 1, plus 3 Wizard levels, so the combined
/// caster level is 4 and the slots come from combined table row 4: [4, 3].
#[sqlx::test(migrations = "./migrations")]
async fn test_paladin_phb_and_wizard_2014_rounds_down(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pal_phb_wiz", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PaladinPhbWizard").await;

    let source_id = seed_source(&app.pool, "PHB", "Player Handbook 2014").await;
    let paladin_id = seed_caster_class(
        &app.pool,
        "Paladin",
        source_id,
        "1/2",
        paladin_phb_spell_slots(),
        json!([]),
    )
    .await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, paladin_id, 3, true).await;
    assign_class(&app.pool, char_id, wizard_id, 3, false).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    // 2014 rounds the half caster down: floor(3 / 2) = 1, plus 3 Wizard levels.
    assert_eq!(body["caster_level"], 4);

    // Combined table row 4: [4, 3].
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["max"], 3);
}

/// (f) The Artificer carries the same `artificer` label but has no multiclass
/// spell slot rule in this repo's data, so it stays skipped with a warning and
/// never produces a 500.
#[sqlx::test(migrations = "./migrations")]
async fn test_artificer_label_stays_skipped(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "art_multi", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "ArtificerMulti").await;

    let source_id = seed_source(&app.pool, "TCE", "Tome of Heroes 2024").await;
    let artificer_id = seed_caster_class(
        &app.pool,
        "Artificer",
        source_id,
        "artificer",
        artificer_tce_spell_slots(),
        json!([]),
    )
    .await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, artificer_id, 3, true).await;
    assign_class(&app.pool, char_id, wizard_id, 3, false).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert!(body["caster_level"].is_null());
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);
}
