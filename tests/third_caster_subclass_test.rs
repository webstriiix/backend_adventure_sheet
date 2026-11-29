use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{
    TEST_JWT_SECRET, TestApp, create_test_character, create_test_user,
    seed_caster_class_with_ability, seed_source,
};

/// Helper to seed a subclass with spellcasting fields.
#[allow(clippy::too_many_arguments)]
async fn seed_subclass_with_spellcasting(
    pool: &PgPool,
    name: &str,
    short_name: &str,
    source_id: i32,
    class_id: i32,
    unlock_level: i32,
    caster_progression: Option<&str>,
    spellcasting_ability: Option<&str>,
    cantrip_progression: Option<Value>,
    prepared_progression: Option<Value>,
    spell_slot_table: Option<Value>,
) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO subclasses (
            name, short_name, source_id, class_id, unlock_level,
            caster_progression, spellcasting_ability, cantrip_progression, prepared_progression, spell_slot_table
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        ON CONFLICT (short_name, source_id, class_id)
        DO UPDATE SET
            name = EXCLUDED.name,
            unlock_level = EXCLUDED.unlock_level,
            caster_progression = EXCLUDED.caster_progression,
            spellcasting_ability = EXCLUDED.spellcasting_ability,
            cantrip_progression = EXCLUDED.cantrip_progression,
            prepared_progression = EXCLUDED.prepared_progression,
            spell_slot_table = EXCLUDED.spell_slot_table
        RETURNING id
        "#,
        name,
        short_name,
        source_id,
        class_id,
        unlock_level,
        caster_progression,
        spellcasting_ability,
        cantrip_progression,
        prepared_progression,
        spell_slot_table,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed subclass with spellcasting")
}

/// Assign a class and subclass to a character.
async fn assign_class_with_subclass(
    pool: &PgPool,
    character_id: uuid::Uuid,
    class_id: i32,
    level: i32,
    is_primary: bool,
    subclass_id: Option<i32>,
) {
    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary, subclass_id)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (character_id, class_id)
        DO UPDATE SET level = EXCLUDED.level, subclass_id = EXCLUDED.subclass_id
        "#,
        character_id,
        class_id,
        level,
        is_primary,
        subclass_id,
    )
    .execute(pool)
    .await
    .expect("Failed to assign class with subclass");
}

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

async fn get_sheet(app: &TestApp, token: &str, character_id: &uuid::Uuid) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{}/sheet", character_id))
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
async fn test_subclass_import_normalization_and_saved_array_len(pool: PgPool) {
    use adventure_sheets::importers::import_helpers::extract_subclass_spell_slots;

    // Load actual Scholar subclass JSON from repo
    let scholar_raw_json = serde_json::json!([
        {
            "title": "Tactician Spellcasting",
            "colLabels": ["1st", "2nd", "3rd", "4th"],
            "startLevel": 3,
            "rowsSpellProgression": [
                [2, 0, 0, 0], [3, 0, 0, 0], [3, 0, 0, 0], [3, 0, 0, 0],
                [4, 2, 0, 0], [4, 2, 0, 0], [4, 2, 0, 0],
                [4, 3, 0, 0], [4, 3, 0, 0], [4, 3, 0, 0],
                [4, 3, 2, 0], [4, 3, 2, 0], [4, 3, 2, 0],
                [4, 3, 3, 0], [4, 3, 3, 0], [4, 3, 3, 0],
                [4, 3, 3, 1], [4, 3, 3, 1]
            ]
        }
    ]);

    let normalized = extract_subclass_spell_slots(&scholar_raw_json);
    let arr = normalized.as_array().expect("Should be a JSON array");
    assert_eq!(
        arr.len(),
        20,
        "Normalized table must have exactly 20 levels"
    );

    // Level 1-2: 0 slots
    assert_eq!(arr[0], json!([0, 0, 0, 0]));
    assert_eq!(arr[1], json!([0, 0, 0, 0]));

    // Level 3 (startLevel 3): [2, 0, 0, 0]
    assert_eq!(arr[2], json!([2, 0, 0, 0]));

    // Level 7: [4, 2, 0, 0]
    assert_eq!(arr[6], json!([4, 2, 0, 0]));

    // Level 19: [4, 3, 3, 1]
    assert_eq!(arr[18], json!([4, 3, 3, 1]));

    // Level 20: [4, 3, 3, 1]
    assert_eq!(arr[19], json!([4, 3, 3, 1]));

    // Now insert into DB and check jsonb_array_length in scratch DB
    let source_id = seed_source(&pool, "TACTICIAN_TEST", "Tactician Source").await;
    let class_id = common::seed_class(&pool, "Tactician", source_id).await;

    let subclass_id = seed_subclass_with_spellcasting(
        &pool,
        "Scholar",
        "Scholar",
        source_id,
        class_id,
        3,
        Some("1/3"),
        Some("int"),
        Some(json!([
            0, 0, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3
        ])),
        Some(json!([
            0, 0, 3, 4, 4, 4, 5, 6, 6, 7, 8, 8, 9, 10, 10, 11, 11, 11, 12, 13
        ])),
        Some(normalized),
    )
    .await;

    let saved_len: i32 = sqlx::query_scalar!(
        "SELECT jsonb_array_length(spell_slot_table) FROM subclasses WHERE id = $1",
        subclass_id
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .unwrap();

    println!(
        "=== SAVED SUBCLASS SPELL_SLOT_TABLE ARRAY LENGTH: {} ===",
        saved_len
    );
    assert_eq!(saved_len, 20);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_tactician_only_no_subclass_has_no_slots(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "tac_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "TacticianOnly").await;

    let source_id = seed_source(&app.pool, "TACTICIAN_SRC", "Tactician Src").await;
    let class_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    // Tactician level 5 without subclass
    assign_class_with_subclass(&app.pool, char_id, class_id, 5, true, None).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert!(body["caster_level"].is_null());
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);

    // Sheet check: no spellcasting entry
    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    assert_eq!(sheet["spellcasting"].as_array().unwrap().len(), 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_tactician_3_scholar_single_class_slots_and_sheet(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "scholar_single", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "ScholarHero").await;

    // Set INT to 16 (+3 modifier)
    sqlx::query!("UPDATE characters SET int = 16 WHERE id = $1", char_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let source_id = seed_source(&app.pool, "TACTICIAN_SCHOLAR", "Tactician Scholar Src").await;
    let class_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    let scholar_slots = json!([
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [2, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 1],
        [4, 3, 3, 1]
    ]);

    let subclass_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Scholar",
        "Scholar",
        source_id,
        class_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        Some(scholar_slots),
    )
    .await;

    assign_class_with_subclass(&app.pool, char_id, class_id, 3, true, Some(subclass_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 3);

    // Level 3 Scholar: exactly 2 level 1 spell slots from data
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 2);
    assert_eq!(slots[0]["remaining"], 2);

    // Sheet check: Tactician (Scholar) with INT (DC = 8 + 2 (PB) + 3 (INT) = 13, attack = 2 + 3 = 5)
    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    let spellcasting = sheet["spellcasting"].as_array().unwrap();
    assert_eq!(spellcasting.len(), 1);
    assert_eq!(spellcasting[0]["class_name"], "Tactician (Scholar)");
    assert_eq!(spellcasting[0]["ability"], "int");
    assert_eq!(spellcasting[0]["save_dc"], 13);
    assert_eq!(spellcasting[0]["attack_bonus"], 5);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_wizard_3_plus_tactician_3_scholar_multiclass(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wiz_scholar", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WizScholarHero").await;

    sqlx::query!("UPDATE characters SET int = 16 WHERE id = $1", char_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let source_id = seed_source(&app.pool, "WIZ_TAC_SRC", "Wiz Tac Src").await;
    let wizard_id = seed_caster_class_with_ability(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        Some("int"),
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let tactician_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    let scholar_slots = json!([
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [2, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 1],
        [4, 3, 3, 1]
    ]);

    let scholar_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Scholar",
        "Scholar",
        source_id,
        tactician_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        Some(scholar_slots),
    )
    .await;

    // Wizard level 3 + Tactician level 3 (Scholar)
    // Arithmetic:
    // Wizard level 3 contributes: 3
    // Tactician level 3 (Scholar 1/3 caster) contributes: floor(3 / 3) = 1
    // Total combined caster level: 3 + 1 = 4
    // Combined table row 4 from XPHB book (id 113): [4, 3, 0, 0, 0, 0, 0, 0, 0]
    assign_class_with_subclass(&app.pool, char_id, wizard_id, 3, true, None).await;
    assign_class_with_subclass(&app.pool, char_id, tactician_id, 3, false, Some(scholar_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert_eq!(body["caster_level"], 4);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["level"], 2);
    assert_eq!(slots[1]["max"], 3);

    // Sheet check: Two spellcasting entries listed separately (Wizard and Tactician (Scholar))
    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    let spellcasting = sheet["spellcasting"].as_array().unwrap();
    assert_eq!(spellcasting.len(), 2);
    assert_eq!(spellcasting[0]["class_name"], "Wizard");
    assert_eq!(spellcasting[0]["ability"], "int");
    assert_eq!(spellcasting[1]["class_name"], "Tactician (Scholar)");
    assert_eq!(spellcasting[1]["ability"], "int");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_wizard_5_plus_tactician_6_scholar_multiclass(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wiz5_tac6", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "Wiz5Tac6Hero").await;

    let source_id = seed_source(&app.pool, "W5_T6_SRC", "W5 T6 Src").await;
    let wizard_id = seed_caster_class_with_ability(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        Some("int"),
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let tactician_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    let scholar_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Scholar",
        "Scholar",
        source_id,
        tactician_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        None, // Test fallback to standard third-caster table if null
    )
    .await;

    // Wizard level 5 + Tactician level 6 (Scholar)
    // Arithmetic:
    // Wizard 5: 5
    // Tactician 6 with Scholar (1/3): floor(6 / 3) = 2
    // Total combined caster level: 5 + 2 = 7
    // Combined table row 7 from XPHB book (id 113): [4, 3, 3, 1, 0, 0, 0, 0, 0]
    assign_class_with_subclass(&app.pool, char_id, wizard_id, 5, true, None).await;
    assign_class_with_subclass(&app.pool, char_id, tactician_id, 6, false, Some(scholar_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert_eq!(body["caster_level"], 7);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 4);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["level"], 2);
    assert_eq!(slots[1]["max"], 3);
    assert_eq!(slots[2]["level"], 3);
    assert_eq!(slots[2]["max"], 3);
    assert_eq!(slots[3]["level"], 4);
    assert_eq!(slots[3]["max"], 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_wizard_1_plus_tactician_2_scholar_pending_no_contribution(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wiz1_tac2", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "Wiz1Tac2Hero").await;

    let source_id = seed_source(&app.pool, "W1_T2_SRC", "W1 T2 Src").await;
    let wizard_id = seed_caster_class_with_ability(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        Some("int"),
        wizard_spell_slots(),
        json!([]),
    )
    .await;
    let tactician_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    let scholar_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Scholar",
        "Scholar",
        source_id,
        tactician_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        None,
    )
    .await;

    // Tactician level is 2 (< unlock level 3), so even if subclass_id is linked,
    // Scholar spellcasting is not active and contributes 0.
    // Result: only Wizard 1 is an active spellcaster -> table "class", caster_level 1
    assign_class_with_subclass(&app.pool, char_id, wizard_id, 1, true, None).await;
    assign_class_with_subclass(&app.pool, char_id, tactician_id, 2, false, Some(scholar_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "class");
    assert_eq!(body["caster_level"], 1);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0]["level"], 1);
    assert_eq!(slots[0]["max"], 2);

    // Sheet check: only Wizard is present in spellcasting
    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    let spellcasting = sheet["spellcasting"].as_array().unwrap();
    assert_eq!(spellcasting.len(), 1);
    assert_eq!(spellcasting[0]["class_name"], "Wizard");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_fighter_without_ek_and_rogue_without_at_have_no_spellcasting(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "martial_heroes", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "MartialHero").await;

    let source_id = seed_source(&app.pool, "MARTIAL_SRC", "Martial Src").await;
    let fighter_id = common::seed_class(&app.pool, "Fighter", source_id).await;
    let rogue_id = common::seed_class(&app.pool, "Rogue", source_id).await;

    // Champion subclass for Fighter (unlock 3) - NOT Eldritch Knight
    let champion_id = seed_subclass_with_spellcasting(
        &app.pool, "Champion", "Champion", source_id, fighter_id, 3, None, None, None, None, None,
    )
    .await;

    assign_class_with_subclass(&app.pool, char_id, fighter_id, 5, true, Some(champion_id)).await;
    assign_class_with_subclass(&app.pool, char_id, rogue_id, 3, false, None).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert_eq!(body["slots"].as_array().unwrap().len(), 0);

    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    assert_eq!(sheet["spellcasting"].as_array().unwrap().len(), 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_eldritch_knight_subclass_works_as_third_caster(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "ek_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "EkHero").await;

    let source_id = seed_source(&app.pool, "EK_SRC", "EK Src").await;
    let fighter_id = common::seed_class(&app.pool, "Fighter", source_id).await;
    let wizard_id = seed_caster_class_with_ability(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        Some("int"),
        wizard_spell_slots(),
        json!([]),
    )
    .await;

    let ek_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Eldritch Knight",
        "Eldritch Knight",
        source_id,
        fighter_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        None,
    )
    .await;

    // Fighter 6 with Eldritch Knight + Wizard 3
    // Caster level: Wizard 3 (3) + Fighter 6 (floor(6/3) = 2) = 5
    // Combined table row 5: [4, 3, 2]
    assign_class_with_subclass(&app.pool, char_id, wizard_id, 3, true, None).await;
    assign_class_with_subclass(&app.pool, char_id, fighter_id, 6, false, Some(ek_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert_eq!(body["caster_level"], 5);

    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 3);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["max"], 3);
    assert_eq!(slots[2]["max"], 2);

    // Sheet check: Wizard and Fighter (Eldritch Knight) both present
    let (sheet_status, sheet) = get_sheet(&app, &token, &char_id).await;
    assert_eq!(sheet_status, StatusCode::OK);
    let spellcasting = sheet["spellcasting"].as_array().unwrap();
    assert_eq!(spellcasting.len(), 2);
    assert_eq!(spellcasting[0]["class_name"], "Wizard");
    assert_eq!(spellcasting[1]["class_name"], "Fighter (Eldritch Knight)");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_wizard_3_plus_fighter_4_eldritch_knight_rounding(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "ek_round_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "EkRoundHero").await;

    let source_id = seed_source(&app.pool, "EK_RND_SRC", "EK Rnd Src").await;
    let fighter_id = common::seed_class(&app.pool, "Fighter", source_id).await;
    let wizard_id = seed_caster_class_with_ability(
        &app.pool,
        "Wizard",
        source_id,
        "full",
        Some("int"),
        wizard_spell_slots(),
        json!([]),
    )
    .await;

    let ek_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Eldritch Knight",
        "Eldritch Knight",
        source_id,
        fighter_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        None,
    )
    .await;

    // Wizard 3 (3) + Fighter 4 with Eldritch Knight (floor(4 / 3) = 1) -> combined caster level 4
    // If rounding is broken (e.g. round up: ceil(4 / 3) = 2), caster level would be 5 instead of 4.
    assign_class_with_subclass(&app.pool, char_id, wizard_id, 3, true, None).await;
    assign_class_with_subclass(&app.pool, char_id, fighter_id, 4, false, Some(ek_id)).await;

    let (status, body) = get_slots(&app, &token, &char_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "multiclass");
    assert_eq!(
        body["caster_level"], 4,
        "Fighter 4 (1/3) must contribute floor(4/3) = 1 to caster level"
    );

    // Combined table row 4: [4, 3]
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["max"], 4);
    assert_eq!(slots[1]["max"], 3);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_slots_and_long_rest_with_subclass_slots(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "patch_lr_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PatchLrHero").await;

    let source_id = seed_source(&app.pool, "PLR_SRC", "PLR Src").await;
    let class_id = common::seed_class(&app.pool, "Tactician", source_id).await;

    let scholar_slots = json!([
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        [2, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [3, 0, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 2, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 0, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 2, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 0],
        [4, 3, 3, 1],
        [4, 3, 3, 1]
    ]);

    let scholar_id = seed_subclass_with_spellcasting(
        &app.pool,
        "Scholar",
        "Scholar",
        source_id,
        class_id,
        3,
        Some("1/3"),
        Some("int"),
        None,
        None,
        Some(scholar_slots),
    )
    .await;

    // Tactician 3 with Scholar: 2 level 1 slots
    assign_class_with_subclass(&app.pool, char_id, class_id, 3, true, Some(scholar_id)).await;

    // 1. PATCH 2 slots at level 1 -> OK
    let req = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{}/spell-slots/1", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "expended": 2 }).to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 2. PATCH 3 slots at level 1 (> max 2) -> 400 Bad Request
    let req2 = Request::builder()
        .method("PATCH")
        .uri(format!("/characters/{}/spell-slots/1", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "expended": 3 }).to_string()))
        .unwrap();
    let resp2 = app.router.clone().oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::BAD_REQUEST);

    // 3. Long rest -> restores slots
    let req3 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/long-rest", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .body(Body::empty())
        .unwrap();
    let resp3 = app.router.clone().oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::OK);

    // Verify slots are reset
    let (_status, body) = get_slots(&app, &token, &char_id).await;
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots[0]["expended"], 0);
    assert_eq!(slots[0]["remaining"], 2);
}
