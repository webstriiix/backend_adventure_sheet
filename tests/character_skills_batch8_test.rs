mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

// ---------------------------------------------------------------------------
// 1. NOTES MIGRATION TESTS
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_notes_migration_all_valid(pool: PgPool) {
    let (user_id, _) = create_test_user(&pool, "mig_u1", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "MigChar1").await;

    // Set notes with [SKILLS:Arcana,History]
    sqlx::query!(
        "UPDATE characters SET notes = '[SKILLS:Arcana,History]' WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    // Re-run the migration logic
    sqlx::raw_sql(include_str!(
        "../migrations/20261130000001_migrate_character_skills_from_notes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    // Verify notes is stripped (NULL)
    let char_row = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(char_row.notes, None);

    // Verify character_proficiencies has arcana and history with source 'manual'
    let profs = sqlx::query!(
        "SELECT name, proficiency_type, source FROM character_proficiencies WHERE character_id = $1 ORDER BY name",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(profs.len(), 2);
    assert_eq!(profs[0].name, "arcana");
    assert_eq!(profs[0].proficiency_type, "proficiency");
    assert_eq!(profs[0].source, "manual");
    assert_eq!(profs[1].name, "history");
    assert_eq!(profs[1].proficiency_type, "proficiency");
    assert_eq!(profs[1].source, "manual");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_notes_migration_one_invalid_name(pool: PgPool) {
    let (user_id, _) = create_test_user(&pool, "mig_u2", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "MigChar2").await;

    sqlx::query!(
        "UPDATE characters SET notes = '[SKILLS:Arcana,FooBar]' WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!(
        "../migrations/20261130000001_migrate_character_skills_from_notes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    // Notes must be left untouched because not all names were valid
    let char_row = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(char_row.notes, Some("[SKILLS:Arcana,FooBar]".to_string()));

    // Arcana was valid so it was inserted, FooBar was skipped
    let profs = sqlx::query!(
        "SELECT name FROM character_proficiencies WHERE character_id = $1 ORDER BY name",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(profs.len(), 1);
    assert_eq!(profs[0].name, "arcana");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_notes_migration_mixed_case_and_spaces(pool: PgPool) {
    let (user_id, _) = create_test_user(&pool, "mig_u3", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "MigChar3").await;

    sqlx::query!(
        "UPDATE characters SET notes = '[SKILLS:sLeIgHt Of HaNd, ANIMAL HANDLING]' WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!(
        "../migrations/20261130000001_migrate_character_skills_from_notes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    let char_row = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(char_row.notes, None);

    let profs = sqlx::query!(
        "SELECT name FROM character_proficiencies WHERE character_id = $1 ORDER BY name",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(profs.len(), 2);
    assert_eq!(profs[0].name, "animal handling");
    assert_eq!(profs[1].name, "sleight of hand");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_notes_migration_duplicate_already_in_table(pool: PgPool) {
    let (user_id, _) = create_test_user(&pool, "mig_u4", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "MigChar4").await;

    // Seed stealth already in character_proficiencies
    sqlx::query!(
        "INSERT INTO character_proficiencies (character_id, category, name, proficiency_type, source) VALUES ($1, 'skill', 'stealth', 'proficiency', 'manual')",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "UPDATE characters SET notes = '[SKILLS:Stealth]' WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!(
        "../migrations/20261130000001_migrate_character_skills_from_notes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    let char_row = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(char_row.notes, None);

    let profs = sqlx::query!(
        "SELECT name FROM character_proficiencies WHERE character_id = $1",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(profs.len(), 1);
    assert_eq!(profs[0].name, "stealth");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_notes_migration_surrounding_text_and_no_tag(pool: PgPool) {
    let (user_id, _) = create_test_user(&pool, "mig_u5", TEST_JWT_SECRET).await;
    let char_id1 = create_test_character(&pool, user_id, "MigChar5A").await;
    let char_id2 = create_test_character(&pool, user_id, "MigChar5B").await;

    sqlx::query!(
        "UPDATE characters SET notes = 'Intro backstory [SKILLS:Perception] Outro notes' WHERE id = $1",
        char_id1
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "UPDATE characters SET notes = 'Plain character notes without skills tag' WHERE id = $1",
        char_id2
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!(
        "../migrations/20261130000001_migrate_character_skills_from_notes.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();

    let char_row1 = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id1)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        char_row1.notes,
        Some("Intro backstory Outro notes".to_string())
    );

    let profs1 = sqlx::query!(
        "SELECT name FROM character_proficiencies WHERE character_id = $1",
        char_id1
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(profs1.len(), 1);
    assert_eq!(profs1[0].name, "perception");

    let char_row2 = sqlx::query!("SELECT notes FROM characters WHERE id = $1", char_id2)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        char_row2.notes,
        Some("Plain character notes without skills tag".to_string())
    );

    let profs2 = sqlx::query!(
        "SELECT name FROM character_proficiencies WHERE character_id = $1",
        char_id2
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(profs2.len(), 0);
}

// ---------------------------------------------------------------------------
// 2. API CREATE CHARACTER WITH SKILLS
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_create_character_with_valid_skills_and_sources(pool: PgPool) {
    let app = TestApp::new(pool);
    let (_user_id, token) = create_test_user(&app.pool, "api_u1", TEST_JWT_SECRET).await;
    let source_id = common::seed_source(&app.pool, "SRC1", "Source 1").await;
    let class_id = common::seed_class(&app.pool, "Wizard", source_id).await;

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("content-type", "application/json")
                .header("authorization", bearer(&token))
                .body(Body::from(
                    json!({
                        "name": "SkillWizard",
                        "class_id": class_id,
                        "str": 10, "dex": 12, "con": 14, "int": 16, "wis": 13, "cha": 8,
                        "skills": [
                            { "skill": "Arcana", "level": "proficiency", "source": "class" },
                            { "skill": "History", "level": "expertise", "source": "background" },
                            { "skill": "Stealth" } // defaults to proficiency, manual
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let char_id = body["id"].as_str().unwrap();

    // Verify GET /characters/{id}/proficiencies includes the new source column
    let prof_res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/proficiencies", char_id))
                .header("authorization", bearer(&token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(prof_res.status(), StatusCode::OK);
    let prof_bytes = to_bytes(prof_res.into_body(), 1024 * 1024).await.unwrap();
    let prof_body: Value = serde_json::from_slice(&prof_bytes).unwrap();
    let arr = prof_body.as_array().unwrap();

    let arcana = arr.iter().find(|p| p["name"] == "arcana").unwrap();
    assert_eq!(arcana["proficiency_type"], "proficiency");
    assert_eq!(arcana["source"], "class");

    let history = arr.iter().find(|p| p["name"] == "history").unwrap();
    assert_eq!(history["proficiency_type"], "expertise");
    assert_eq!(history["source"], "background");

    let stealth = arr.iter().find(|p| p["name"] == "stealth").unwrap();
    assert_eq!(stealth["proficiency_type"], "proficiency");
    assert_eq!(stealth["source"], "manual");

    // Verify GET /characters/{id}/sheet shows modifiers matching rules
    let sheet_res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/sheet", char_id))
                .header("authorization", bearer(&token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(sheet_res.status(), StatusCode::OK);
    let sheet_bytes = to_bytes(sheet_res.into_body(), 1024 * 1024).await.unwrap();
    let sheet: Value = serde_json::from_slice(&sheet_bytes).unwrap();
    let skills = sheet["skills"].as_array().unwrap();

    // Level 1 pb = 2, int = 16 -> mod = 3
    let s_arcana = skills.iter().find(|s| s["skill"] == "Arcana").unwrap();
    assert_eq!(s_arcana["proficient"], true);
    assert_eq!(s_arcana["expertise"], false);
    assert_eq!(s_arcana["modifier"], 5); // 3 + 2

    let s_history = skills.iter().find(|s| s["skill"] == "History").unwrap();
    assert_eq!(s_history["proficient"], true);
    assert_eq!(s_history["expertise"], true);
    assert_eq!(s_history["modifier"], 7); // 3 + 2*2

    // Unproficient skill: Acrobatics (dex = 12 -> mod = 1)
    let s_acro = skills.iter().find(|s| s["skill"] == "Acrobatics").unwrap();
    assert_eq!(s_acro["proficient"], false);
    assert_eq!(s_acro["expertise"], false);
    assert_eq!(s_acro["modifier"], 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_create_character_invalid_skill_rolls_back(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "api_u2", TEST_JWT_SECRET).await;
    let source_id = common::seed_source(&app.pool, "SRC2", "Source 2").await;
    let class_id = common::seed_class(&app.pool, "Fighter", source_id).await;

    // Count characters before request
    let count_before = sqlx::query_scalar!(
        "SELECT count(*) FROM characters WHERE user_id = $1",
        user_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap()
    .unwrap_or(0);

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("content-type", "application/json")
                .header("authorization", bearer(&token))
                .body(Body::from(
                    json!({
                        "name": "FailedChar",
                        "class_id": class_id,
                        "str": 15, "dex": 10, "con": 14, "int": 10, "wis": 10, "cha": 10,
                        "skills": [
                            { "skill": "arcana", "level": "proficiency" },
                            { "skill": "invalid_skill_name", "level": "proficiency" }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    // Character must NOT have been created
    let count_after = sqlx::query_scalar!(
        "SELECT count(*) FROM characters WHERE user_id = $1",
        user_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap()
    .unwrap_or(0);
    assert_eq!(count_after, count_before);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_create_character_invalid_level_and_source(pool: PgPool) {
    let app = TestApp::new(pool);
    let (_user_id, token) = create_test_user(&app.pool, "api_u3", TEST_JWT_SECRET).await;
    let source_id = common::seed_source(&app.pool, "SRC3", "Source 3").await;
    let class_id = common::seed_class(&app.pool, "Rogue", source_id).await;

    // Bad level
    let res1 = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("content-type", "application/json")
                .header("authorization", bearer(&token))
                .body(Body::from(
                    json!({
                        "name": "BadLevelChar",
                        "class_id": class_id,
                        "str": 10, "dex": 15, "con": 14, "int": 10, "wis": 10, "cha": 10,
                        "skills": [{ "skill": "stealth", "level": "super_expert" }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res1.status(), StatusCode::BAD_REQUEST);

    // Bad source
    let res2 = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("content-type", "application/json")
                .header("authorization", bearer(&token))
                .body(Body::from(
                    json!({
                        "name": "BadSourceChar",
                        "class_id": class_id,
                        "str": 10, "dex": 15, "con": 14, "int": 10, "wis": 10, "cha": 10,
                        "skills": [{ "skill": "stealth", "source": "divine_blessing" }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res2.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_create_character_duplicate_skill_in_payload_upgrades_to_expertise(pool: PgPool) {
    let app = TestApp::new(pool);
    let (_user_id, token) = create_test_user(&app.pool, "api_u4", TEST_JWT_SECRET).await;
    let source_id = common::seed_source(&app.pool, "SRC4", "Source 4").await;
    let class_id = common::seed_class(&app.pool, "Rogue", source_id).await;

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("content-type", "application/json")
                .header("authorization", bearer(&token))
                .body(Body::from(
                    json!({
                        "name": "DupSkillChar",
                        "class_id": class_id,
                        "str": 10, "dex": 16, "con": 12, "int": 10, "wis": 12, "cha": 10,
                        "skills": [
                            { "skill": "stealth", "level": "proficiency", "source": "class" },
                            { "skill": "stealth", "level": "expertise", "source": "class" }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let char_id = body["id"].as_str().unwrap();

    let prof_res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/proficiencies", char_id))
                .header("authorization", bearer(&token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let prof_bytes = to_bytes(prof_res.into_body(), 1024 * 1024).await.unwrap();
    let prof_body: Value = serde_json::from_slice(&prof_bytes).unwrap();
    let arr = prof_body.as_array().unwrap();

    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["name"], "stealth");
    assert_eq!(arr[0]["proficiency_type"], "expertise");
}

// ---------------------------------------------------------------------------
// 3. IMPORTER VERIFICATION (TOOL & LANGUAGE PROFICIENCIES)
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_importer_stores_tool_and_language_proficiencies_idempotent(pool: PgPool) {
    // 1. Import Wizard XPHB (null/empty tool_proficiencies)
    let wizard_json = json!({
        "name": "Wizard",
        "source": "XPHB",
        "hd": { "number": 1, "faces": 6 },
        "startingProficiencies": {
            "weapons": ["simple"],
            "skills": [{ "choose": { "from": ["arcana", "history"], "count": 2 } }]
        },
        "startingEquipment": { "defaultData": [] },
        "proficiency": ["int", "wis"],
        "classFeatures": [],
        "classTableGroups": []
    });

    let source_id = common::seed_source(&pool, "XPHB", "Player's Handbook").await;
    let wizard_id =
        adventure_sheets::importers::import_helpers::upsert_class(&pool, &wizard_json, source_id)
            .await
            .unwrap();

    let row = sqlx::query!(
        "SELECT tool_proficiencies FROM classes WHERE id = $1",
        wizard_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(row.tool_proficiencies.is_none() || row.tool_proficiencies == Some(json!(null)));

    // 2. Import Rogue XPHB (has thieves' tools)
    let rogue_json = json!({
        "name": "Rogue",
        "source": "XPHB",
        "hd": { "number": 1, "faces": 8 },
        "startingProficiencies": {
            "weapons": ["simple", "martial"],
            "skills": [{ "choose": { "from": ["stealth", "acrobatics"], "count": 4 } }],
            "tools": ["{@item Thieves' Tools|XPHB}"]
        },
        "startingEquipment": { "defaultData": [] },
        "proficiency": ["dex", "int"],
        "classFeatures": [],
        "classTableGroups": []
    });

    let rogue_id =
        adventure_sheets::importers::import_helpers::upsert_class(&pool, &rogue_json, source_id)
            .await
            .unwrap();

    let rogue_row = sqlx::query!(
        "SELECT tool_proficiencies FROM classes WHERE id = $1",
        rogue_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        rogue_row.tool_proficiencies,
        Some(json!(["{@item Thieves' Tools|XPHB}"]))
    );

    // 3. Import Tactician R20 (tools: "any two tools of your choice")
    let r20_source_id = common::seed_source(&pool, "TacticianR20", "Tactician R20").await;
    let tactician_json = json!({
        "name": "Tactician",
        "source": "TacticianR20",
        "hd": { "number": 1, "faces": 8 },
        "startingProficiencies": {
            "weapons": ["simple", "martial"],
            "skills": [{ "choose": { "from": ["athletics", "insight"], "count": 3 } }],
            "tools": ["any two tools of your choice"]
        },
        "startingEquipment": { "defaultData": [] },
        "proficiency": ["con", "int"],
        "classFeatures": [],
        "classTableGroups": []
    });

    let tact_id = adventure_sheets::importers::import_helpers::upsert_class(
        &pool,
        &tactician_json,
        r20_source_id,
    )
    .await
    .unwrap();

    let tact_row = sqlx::query!(
        "SELECT tool_proficiencies FROM classes WHERE id = $1",
        tact_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        tact_row.tool_proficiencies,
        Some(json!(["any two tools of your choice"]))
    );

    // 4. Import Background with languageProficiencies
    let bg_data = json!({
        "background": [
            {
                "name": "Acolyte",
                "source": "PHB",
                "skillProficiencies": [{ "insight": true, "religion": true }],
                "toolProficiencies": [{ "calligrapher's supplies": true }],
                "languageProficiencies": [{ "anyStandard": 2 }],
                "entries": ["Religious devotion"]
            }
        ]
    });

    adventure_sheets::importers::import_backgrounds::import_backgrounds(&pool, &bg_data)
        .await
        .unwrap();

    let bg_row = sqlx::query!(
        "SELECT language_count, language_proficiencies FROM backgrounds WHERE name = 'Acolyte'"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(bg_row.language_count, Some(1));
    assert_eq!(
        bg_row.language_proficiencies,
        Some(json!([{ "anyStandard": 2 }]))
    );

    // 5. Test idempotency: re-importing must succeed without error or drift
    let reimport_rogue_id =
        adventure_sheets::importers::import_helpers::upsert_class(&pool, &rogue_json, source_id)
            .await
            .unwrap();
    assert_eq!(reimport_rogue_id, rogue_id);

    adventure_sheets::importers::import_backgrounds::import_backgrounds(&pool, &bg_data)
        .await
        .unwrap();
}

#[tokio::test]
async fn seed_scratch_db_for_inspection() {
    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://user:password@localhost:5432/adventure_sheet_scratch".to_string()
    });
    let pool = sqlx::PgPool::connect(&db_url).await.unwrap();

    let xphb_id = common::seed_source(&pool, "XPHB", "Player's Handbook").await;
    let _phb_id = common::seed_source(&pool, "PHB", "Player's Handbook (2014)").await;
    let r20_id = common::seed_source(&pool, "TacticianR20", "Tactician R20").await;

    // Load actual repo JSON files
    let wizard_file: Value = serde_json::from_str(
        &std::fs::read_to_string("adventure_sheet_json/data/class/class-wizard.json").unwrap(),
    )
    .unwrap();
    let wizard_cls = wizard_file["class"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Wizard" && c["source"] == "XPHB")
        .unwrap();
    adventure_sheets::importers::import_helpers::upsert_class(&pool, wizard_cls, xphb_id)
        .await
        .unwrap();

    let rogue_file: Value = serde_json::from_str(
        &std::fs::read_to_string("adventure_sheet_json/data/class/class-rogue.json").unwrap(),
    )
    .unwrap();
    let rogue_cls = rogue_file["class"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Rogue" && c["source"] == "XPHB")
        .unwrap();
    adventure_sheets::importers::import_helpers::upsert_class(&pool, rogue_cls, xphb_id)
        .await
        .unwrap();

    let tact_file: Value = serde_json::from_str(
        &std::fs::read_to_string("adventure_sheet_json/data/class/class-tactician-r20.json")
            .unwrap(),
    )
    .unwrap();
    let tact_cls = tact_file["class"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Tactician")
        .unwrap();
    adventure_sheets::importers::import_helpers::upsert_class(&pool, tact_cls, r20_id)
        .await
        .unwrap();

    let bg_file: Value = serde_json::from_str(
        &std::fs::read_to_string("adventure_sheet_json/data/backgrounds.json").unwrap(),
    )
    .unwrap();
    adventure_sheets::importers::import_backgrounds::import_backgrounds(&pool, &bg_file)
        .await
        .unwrap();
}
