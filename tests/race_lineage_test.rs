mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::{TestApp, create_test_user};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

struct LineageFixture {
    race_id: i32,
    lineage_id: i32,
    cantrip_spell_id: i32,
    level3_spell_id: i32,
    level5_spell_id: i32,
}

async fn setup_high_elf_lineage(app: &TestApp) -> LineageFixture {
    // Insert source
    let source_id = sqlx::query_scalar!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ('XPHB', 'Test Source', false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Insert Elf race
    let race_id = sqlx::query_scalar!(
        r#"
        INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries, trait_tags)
        VALUES ('Elf', $1, ARRAY['Medium'], '{"walk":30}'::jsonb, '[]'::jsonb, '[]'::jsonb, '{}'::text[])
        ON CONFLICT (name, source_id) DO UPDATE SET source_id = EXCLUDED.source_id
        RETURNING id
        "#,
        source_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Insert High Elf lineage
    let lineage_id = sqlx::query_scalar!(
        r#"
        INSERT INTO race_lineages (
            race_id, source_id, lineage_name, lineage_type,
            description, level_1_benefit, spell_data
        )
        VALUES ($1, $2, 'High Elf', 'elven_lineage', 'You know a cantrip', 'Darkvision',
                '{"cantrip": "Prestidigitation", "level_3_spell": "Detect Magic", "level_5_spell": "Misty Step"}')
        ON CONFLICT (race_id, source_id, lineage_name) DO UPDATE SET spell_data = EXCLUDED.spell_data
        RETURNING id
        "#,
        race_id,
        source_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Ensure required spells exist in DB for test
    sqlx::query(
        r#"
        INSERT INTO spells (name, source_id, level, school)
        VALUES 
            ('Prestidigitation', $1, 0, 'T'),
            ('Detect Magic', $1, 1, 'D'),
            ('Misty Step', $1, 2, 'C'),
            ('Minor Illusion', $1, 0, 'I')
        ON CONFLICT (name, source_id) DO NOTHING
        "#,
    )
    .bind(source_id)
    .execute(&app.pool)
    .await
    .unwrap();

    // Get spell IDs
    let cantrip_spell_id = sqlx::query_scalar!(
        "SELECT id FROM spells WHERE name ILIKE 'Prestidigitation' AND level = 0"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let level3_spell_id =
        sqlx::query_scalar!("SELECT id FROM spells WHERE name ILIKE 'Detect Magic'")
            .fetch_one(&app.pool)
            .await
            .unwrap();

    let level5_spell_id =
        sqlx::query_scalar!("SELECT id FROM spells WHERE name ILIKE 'Misty Step'")
            .fetch_one(&app.pool)
            .await
            .unwrap();

    LineageFixture {
        race_id,
        lineage_id,
        cantrip_spell_id,
        level3_spell_id,
        level5_spell_id,
    }
}

async fn request_race_lineage(
    app: &TestApp,
    character_id: Uuid,
    user_token: &str,
    payload: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/characters/{}/race-lineage", character_id))
                .header("authorization", &common::bearer(user_token))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_string(&payload).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    (status, json)
}

async fn has_spell(pool: &PgPool, character_id: Uuid, spell_id: i32) -> bool {
    sqlx::query_scalar!(
        "SELECT EXISTS(SELECT 1 FROM character_spells WHERE character_id = $1 AND spell_id = $2)",
        character_id,
        spell_id
    )
    .fetch_one(pool)
    .await
    .unwrap()
    .unwrap_or(false)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_select_race_lineage_with_spellcasting_ability(pool: PgPool) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test1", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 1").await;

    // Set character's race to Elf
    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Select lineage with spellcasting_ability
    let (status, result) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "spellcasting_ability": "int"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["character_id"], character.to_string());
    assert_eq!(result["race_lineage_id"], fixture.lineage_id as i64);
    assert_eq!(result["spellcasting_ability"], "int");

    // Verify cantrip granted
    assert!(has_spell(&app.pool, character, fixture.cantrip_spell_id).await);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_select_race_lineage_with_chosen_cantrip_name(pool: PgPool) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test2", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 2").await;

    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Get a different cantrip (Minor Illusion) - ensure it exists in spells table
    let minor_illusion_id = sqlx::query_scalar!(
        "SELECT id FROM spells WHERE name ILIKE 'Minor Illusion' AND level = 0"
    )
    .fetch_optional(&app.pool)
    .await
    .unwrap();

    // If Minor Illusion doesn't exist, skip this test (or insert it). For now, we assume it exists.
    if minor_illusion_id.is_none() {
        // Insert Minor Illusion for test
        let source_id = sqlx::query_scalar!("SELECT id FROM sources WHERE slug = 'XPHB'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
        sqlx::query!(
            r#"
            INSERT INTO spells (name, source_id, level, school, casting_time, range, components, duration, entries, ritual, concentration)
            VALUES ('Minor Illusion', $1, 0, 'I', '[]'::jsonb, '{}'::jsonb, '{}'::jsonb, '[]'::jsonb, '[]'::jsonb, false, false)
            ON CONFLICT (name, source_id) DO NOTHING
            "#,
            source_id
        )
        .execute(&app.pool)
        .await
        .unwrap();
    }
    let minor_illusion_id = sqlx::query_scalar!(
        "SELECT id FROM spells WHERE name ILIKE 'Minor Illusion' AND level = 0"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let (status, result) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "chosen_cantrip_name": "Minor Illusion"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["character_id"], character.to_string());
    assert_eq!(result["race_lineage_id"], fixture.lineage_id as i64);

    // Verify chosen cantrip granted
    assert!(has_spell(&app.pool, character, minor_illusion_id).await);
    // Default cantrip should not be granted
    assert!(!has_spell(&app.pool, character, fixture.cantrip_spell_id).await);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_select_race_lineage_with_chosen_cantrip_id(pool: PgPool) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test3", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 3").await;

    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Use Minor Illusion again
    let minor_illusion_id = sqlx::query_scalar!(
        "SELECT id FROM spells WHERE name ILIKE 'Minor Illusion' AND level = 0"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let (status, result) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "chosen_cantrip_id": minor_illusion_id
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["character_id"], character.to_string());
    assert_eq!(result["race_lineage_id"], fixture.lineage_id as i64);

    // Verify chosen cantrip granted
    assert!(has_spell(&app.pool, character, minor_illusion_id).await);
    assert!(!has_spell(&app.pool, character, fixture.cantrip_spell_id).await);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_grant_lineage_spells_at_levels_3_and_5(pool: PgPool) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test4", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 4").await;

    let src_id = common::seed_source(&app.pool, "LINEAGE_CLS_SRC1", "Lineage Class Source 1").await;
    let class_id = common::seed_class(&app.pool, "LineageFighter", src_id).await;

    // Ensure character has a primary class
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        character,
        class_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Select lineage (default cantrip)
    let (status, _) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "spellcasting_ability": "int"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let class_id = 1;

    // Level up to 3
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/characters/{}/classes/{}", character, class_id))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({"level": 3})).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify level 3 spell granted
    assert!(has_spell(&app.pool, character, fixture.level3_spell_id).await);

    // Level up to 5
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/characters/{}/classes/{}", character, class_id))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({"level": 5})).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify level 5 spell granted
    assert!(has_spell(&app.pool, character, fixture.level5_spell_id).await);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_character_languages_create_and_update(pool: PgPool) {
    let app = TestApp::new(pool);

    let (_user_id, token) = create_test_user(&app.pool, "lang_test", common::TEST_JWT_SECRET).await;

    let src_id = common::seed_source(&app.pool, "LANG_CLS_SRC", "Lang Class Source").await;
    let class_id = common::seed_class(&app.pool, "LangFighter", src_id).await;

    // Create character with languages
    let create_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({
                        "name": "Polyglot",
                        "class_id": class_id,
                        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
                        "max_hp": 10,
                        "languages": ["common", "elvish", "draconic"]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(create_response.status(), StatusCode::OK);
    let bytes = to_bytes(create_response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let character: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let char_id = character["id"].as_str().unwrap();

    assert_eq!(
        character["languages"],
        json!(["common", "elvish", "draconic"])
    );

    // Update languages
    let update_response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/characters/{}", char_id))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({
                        "name": "Polyglot",
                        "class_id": 1,
                        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
                        "max_hp": 10,
                        "current_hp": 10,
                        "temp_hp": 0,
                        "experience_pts": 0,
                        "languages": ["common", "dwarvish"]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(update_response.status(), StatusCode::OK);
    let bytes = to_bytes(update_response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let updated: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(updated["languages"], json!(["common", "dwarvish"]));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_select_race_lineage_retroactively_grants_spells_for_higher_level_character(
    pool: PgPool,
) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test6", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 6").await;

    let src_id = common::seed_source(&app.pool, "LINEAGE_CLS_SRC2", "Lineage Class Source 2").await;
    let class_id = common::seed_class(&app.pool, "RetroFighter", src_id).await;

    // Create character with class at level 3 (before selecting lineage)
    // This simulates a character that was created in character builder at level 3+
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 3, true)",
        character,
        class_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Select lineage (should immediately grant both cantrip and level 3 spell)
    let (status, result) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "spellcasting_ability": "int"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(result["character_id"], character.to_string());
    assert_eq!(result["race_lineage_id"], fixture.lineage_id as i64);

    // Verify cantrip (level 1) is granted
    assert!(has_spell(&app.pool, character, fixture.cantrip_spell_id).await);

    // Verify level 3 spell is granted (retroactive)
    assert!(has_spell(&app.pool, character, fixture.level3_spell_id).await);

    // Level 5 spell should NOT be granted yet (character level is only 3)
    assert!(!has_spell(&app.pool, character, fixture.level5_spell_id).await);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_get_character_race_lineage(pool: PgPool) {
    let app = TestApp::new(pool);
    let fixture = setup_high_elf_lineage(&app).await;

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test_get", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character Get").await;

    // Character without lineage should return null
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/race-lineage", character))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or(json!(null));
    assert!(
        json.is_null(),
        "Expected null response for character without lineage"
    );

    // Set character's race and select lineage
    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        fixture.race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, _) = request_race_lineage(
        &app,
        character,
        &token,
        json!({
            "race_lineage_id": fixture.lineage_id,
            "spellcasting_ability": "int"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // GET should now return the lineage with details
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/race-lineage", character))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(""))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["character_id"], character.to_string());
    assert_eq!(json["race_lineage_id"], fixture.lineage_id as i64);
    assert_eq!(json["lineage_name"], "High Elf");
    assert_eq!(json["spellcasting_ability"], "int");
    // Verify lineage type and selected_at are present
    assert_eq!(json["lineage_type"], "elven_lineage");
    assert!(!json["selected_at"].is_null());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_select_invalid_lineage_returns_error(pool: PgPool) {
    let app = TestApp::new(pool);

    let (user_id, token) =
        create_test_user(&app.pool, "lineage_test5", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user_id, "Test Character 5").await;

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/characters/{}/race-lineage", character))
                .header("authorization", &common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({
                        "race_lineage_id": 99999
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_lineage_spells_come_from_the_lineage_source(pool: PgPool) {
    let app = TestApp::new(pool);

    // The 2014 versions exist first, so they have the lowest ids.
    let phb_id = common::seed_source(&app.pool, "PHB", "2014").await;
    for (name, level) in [
        ("Prestidigitation", 0),
        ("Minor Illusion", 0),
        ("Detect Magic", 1),
        ("Misty Step", 2),
    ] {
        sqlx::query("INSERT INTO spells (name, source_id, level, school) VALUES ($1, $2, $3, 'A')")
            .bind(name)
            .bind(phb_id)
            .bind(level)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    let fixture = setup_high_elf_lineage(&app).await;
    let class_id = common::seed_class(&app.pool, "Wizard", phb_id).await;
    let (user_id, token) =
        create_test_user(&app.pool, "lineage_source", common::TEST_JWT_SECRET).await;

    // Once with the lineage's default cantrip, once with a chosen one.
    for (chosen, cantrip) in [
        (None, "Prestidigitation"),
        (Some("Minor Illusion"), "Minor Illusion"),
    ] {
        let character_id = common::create_test_character(&app.pool, user_id, "Biru").await;
        sqlx::query("UPDATE characters SET race_id = $1 WHERE id = $2")
            .bind(fixture.race_id)
            .bind(character_id)
            .execute(&app.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 5, true)",
        )
        .bind(character_id)
        .bind(class_id)
        .execute(&app.pool)
        .await
        .unwrap();

        let (status, body) = request_race_lineage(
            &app,
            character_id,
            &token,
            json!({
                "race_lineage_id": fixture.lineage_id,
                "spellcasting_ability": "int",
                "chosen_cantrip_name": chosen,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let granted: Vec<(String, String)> = sqlx::query_as(
            r#"
            SELECT sp.name, s.slug
            FROM character_spells cs
            JOIN spells sp ON sp.id = cs.spell_id
            JOIN sources s ON s.id = sp.source_id
            WHERE cs.character_id = $1
            ORDER BY sp.level
            "#,
        )
        .bind(character_id)
        .fetch_all(&app.pool)
        .await
        .unwrap();
        let expected = [cantrip, "Detect Magic", "Misty Step"]
            .map(|name| (name.to_string(), "XPHB".to_string()));
        assert_eq!(granted, expected);
    }
}
