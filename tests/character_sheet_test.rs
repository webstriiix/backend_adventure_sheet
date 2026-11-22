#![allow(clippy::too_many_arguments, clippy::bool_assert_comparison)]

mod common;

use adventure_sheets::models::character::CharacterSheetResponse;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_user, seed_source};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn create_custom_character(
    pool: &PgPool,
    user_id: Uuid,
    name: &str,
    str: i32,
    dex: i32,
    con: i32,
    int: i32,
    wis: i32,
    cha: i32,
    max_hp: i32,
) -> Uuid {
    sqlx::query_scalar!(
        r#"
        INSERT INTO characters (
            user_id, name, str, dex, con, int, wis, cha, max_hp, current_hp, temp_hp
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, 0)
        RETURNING id
        "#,
        user_id,
        name,
        str,
        dex,
        con,
        int,
        wis,
        cha,
        max_hp,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to insert custom character")
}

async fn seed_class_with_details(
    pool: &PgPool,
    source_id: i32,
    name: &str,
    hit_die: i32,
    proficiency_saves: &[&str],
    spellcasting_ability: Option<&str>,
) -> i32 {
    let saves: Vec<String> = proficiency_saves.iter().map(|s| s.to_string()).collect();
    sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, proficiency_saves, spellcasting_ability)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
        name,
        source_id,
        hit_die,
        &saves,
        spellcasting_ability,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed class with details")
}

async fn seed_armor_item(
    pool: &PgPool,
    source_id: i32,
    name: &str,
    item_type: &str,
    armor_class: i32,
) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO items (name, source_id, type, armor_class)
        VALUES ($1, $2, $3, $4)
        RETURNING id
        "#,
        name,
        source_id,
        item_type,
        armor_class,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed item")
}

#[sqlx::test(migrations = "./migrations")]
async fn test_case_1_wizard_level_3_sheet(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wizard_user", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "XPHB_TEST", "Player's Handbook 2024").await;

    let wizard_class_id = seed_class_with_details(
        &app.pool,
        source_id,
        "Wizard",
        6,
        &["int", "wis"],
        Some("int"),
    )
    .await;

    // Wizard level 3: INT 16, DEX 14, CON 14, STR 10, WIS 12, CHA 8, HP 20
    let char_id = create_custom_character(
        &app.pool,
        user_id,
        "Elminster Jr",
        10,
        14,
        14,
        16,
        12,
        8,
        20,
    )
    .await;

    // Assign class Wizard level 3, primary
    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary)
        VALUES ($1, $2, 3, true)
        "#,
        char_id,
        wizard_class_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Add proficiencies: Arcana (proficiency), Stealth (expertise)
    sqlx::query!(
        r#"
        INSERT INTO character_proficiencies (character_id, category, name, proficiency_type)
        VALUES
            ($1, 'skill', 'Arcana', 'proficiency'),
            ($1, 'skill', 'Stealth', 'expertise')
        "#,
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let res = app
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

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
        .await
        .unwrap();
    let sheet: CharacterSheetResponse = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(sheet.character_id, char_id);
    assert_eq!(sheet.name, "Elminster Jr");
    assert_eq!(sheet.total_level, 3);
    assert_eq!(sheet.proficiency_bonus, 2);

    // Abilities & modifiers
    assert_eq!(sheet.abilities.str.score, 10);
    assert_eq!(sheet.abilities.str.modifier, 0);
    assert_eq!(sheet.abilities.dex.score, 14);
    assert_eq!(sheet.abilities.dex.modifier, 2);
    assert_eq!(sheet.abilities.con.score, 14);
    assert_eq!(sheet.abilities.con.modifier, 2);
    assert_eq!(sheet.abilities.int.score, 16);
    assert_eq!(sheet.abilities.int.modifier, 3);
    assert_eq!(sheet.abilities.wis.score, 12);
    assert_eq!(sheet.abilities.wis.modifier, 1);
    assert_eq!(sheet.abilities.cha.score, 8);
    assert_eq!(sheet.abilities.cha.modifier, -1);

    // Initiative (DEX modifier = 2)
    assert_eq!(sheet.initiative, 2);

    // Hit points
    assert_eq!(sheet.hit_points.max, 20);
    assert_eq!(sheet.hit_points.current, 20);
    assert_eq!(sheet.hit_points.temp, 0);

    // Unarmored AC: 10 + DEX mod (2) = 12
    assert_eq!(sheet.armor_class.value, 12);
    assert_eq!(sheet.armor_class.source, "unarmored");
    assert_eq!(sheet.armor_class.armor, None);
    assert_eq!(sheet.armor_class.shield, false);

    // Spellcasting: INT 16 (+3), PB 2 -> DC 13, Attack bonus +5
    assert_eq!(sheet.spellcasting.len(), 1);
    let caster = &sheet.spellcasting[0];
    assert_eq!(caster.class_id, wizard_class_id);
    assert_eq!(caster.class_name, "Wizard");
    assert_eq!(caster.ability, "int");
    assert_eq!(caster.save_dc, 13);
    assert_eq!(caster.attack_bonus, 5);

    // Saving throws (6 abilities in order str..cha)
    let saves = &sheet.saving_throws;
    assert_eq!(saves.len(), 6);
    assert_eq!(saves[0].ability, "str");
    assert_eq!(saves[0].modifier, 0);
    assert_eq!(saves[0].proficient, false);

    assert_eq!(saves[1].ability, "dex");
    assert_eq!(saves[1].modifier, 2);
    assert_eq!(saves[1].proficient, false);

    assert_eq!(saves[2].ability, "con");
    assert_eq!(saves[2].modifier, 2);
    assert_eq!(saves[2].proficient, false);

    assert_eq!(saves[3].ability, "int");
    assert_eq!(saves[3].modifier, 5); // +3 mod + 2 PB
    assert_eq!(saves[3].proficient, true);

    assert_eq!(saves[4].ability, "wis");
    assert_eq!(saves[4].modifier, 3); // +1 mod + 2 PB
    assert_eq!(saves[4].proficient, true);

    assert_eq!(saves[5].ability, "cha");
    assert_eq!(saves[5].modifier, -1);
    assert_eq!(saves[5].proficient, false);

    // Skills (18 skills, alphabetical)
    assert_eq!(sheet.skills.len(), 18);
    let arcana = sheet.skills.iter().find(|s| s.skill == "Arcana").unwrap();
    assert_eq!(arcana.ability, "int");
    assert_eq!(arcana.proficient, true);
    assert_eq!(arcana.expertise, false);
    assert_eq!(arcana.modifier, 5); // 3 INT + 2 PB

    let stealth = sheet.skills.iter().find(|s| s.skill == "Stealth").unwrap();
    assert_eq!(stealth.ability, "dex");
    assert_eq!(stealth.proficient, true);
    assert_eq!(stealth.expertise, true);
    assert_eq!(stealth.modifier, 6); // 2 DEX + 2*2 PB

    let athletics = sheet
        .skills
        .iter()
        .find(|s| s.skill == "Athletics")
        .unwrap();
    assert_eq!(athletics.ability, "str");
    assert_eq!(athletics.proficient, false);
    assert_eq!(athletics.expertise, false);
    assert_eq!(athletics.modifier, 0); // 0 STR

    let perception = sheet
        .skills
        .iter()
        .find(|s| s.skill == "Perception")
        .unwrap();
    assert_eq!(perception.ability, "wis");
    assert_eq!(perception.proficient, false);
    assert_eq!(perception.expertise, false);
    assert_eq!(perception.modifier, 1); // 1 WIS

    // Passive Perception: 10 + 1 = 11
    assert_eq!(sheet.passive_perception, 11);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_case_2_multiclass_fighter_wizard(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "multi_user", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "MC_SRC", "Multiclass Source").await;

    let fighter_id = seed_class_with_details(
        &app.pool,
        source_id,
        "Fighter",
        10,
        &["str", "con"],
        None, // Not a spellcaster
    )
    .await;

    let wizard_id = seed_class_with_details(
        &app.pool,
        source_id,
        "Wizard",
        6,
        &["int", "wis"],
        Some("int"),
    )
    .await;

    // Multiclass character: Fighter 2 / Wizard 1 (Total level 3)
    // Stats: STR 16 (+3), DEX 10 (+0), CON 14 (+2), INT 14 (+2), WIS 10 (+0), CHA 8 (-1)
    let char_id =
        create_custom_character(&app.pool, user_id, "Spellsword", 16, 10, 14, 14, 10, 8, 26).await;

    // Primary class: Fighter 2
    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary)
        VALUES ($1, $2, 2, true)
        "#,
        char_id,
        fighter_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Secondary class: Wizard 1
    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary)
        VALUES ($1, $2, 1, false)
        "#,
        char_id,
        wizard_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let res = app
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

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
        .await
        .unwrap();
    let sheet: CharacterSheetResponse = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(sheet.total_level, 3);
    assert_eq!(sheet.proficiency_bonus, 2);

    // Multiclass saving throws: only primary class (Fighter: STR, CON)
    let saves = &sheet.saving_throws;
    let str_save = saves.iter().find(|s| s.ability == "str").unwrap();
    assert_eq!(str_save.proficient, true);
    assert_eq!(str_save.modifier, 5); // 3 STR + 2 PB

    let con_save = saves.iter().find(|s| s.ability == "con").unwrap();
    assert_eq!(con_save.proficient, true);
    assert_eq!(con_save.modifier, 4); // 2 CON + 2 PB

    let int_save = saves.iter().find(|s| s.ability == "int").unwrap();
    assert_eq!(int_save.proficient, false);
    assert_eq!(int_save.modifier, 2); // 2 INT + 0 (not proficient)

    let wis_save = saves.iter().find(|s| s.ability == "wis").unwrap();
    assert_eq!(wis_save.proficient, false);
    assert_eq!(wis_save.modifier, 0);

    // Spellcasting: Only Wizard appears; Fighter is not in spellcasting array
    assert_eq!(sheet.spellcasting.len(), 1);
    assert_eq!(sheet.spellcasting[0].class_id, wizard_id);
    assert_eq!(sheet.spellcasting[0].class_name, "Wizard");
    assert_eq!(sheet.spellcasting[0].ability, "int");
    assert_eq!(sheet.spellcasting[0].save_dc, 12); // 8 + 2 PB + 2 INT
    assert_eq!(sheet.spellcasting[0].attack_bonus, 4); // 2 PB + 2 INT
}

#[sqlx::test(migrations = "./migrations")]
async fn test_case_3_armor_and_shield_calculations(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "armor_user", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "ARMOR_SRC", "Armor Source").await;

    // Character with DEX 14 (+2)
    let char_id =
        create_custom_character(&app.pool, user_id, "Knight", 16, 14, 14, 10, 10, 10, 25).await;

    let chain_shirt = seed_armor_item(&app.pool, source_id, "Chain Shirt", "MA", 13).await;
    let shield = seed_armor_item(&app.pool, source_id, "Shield", "S", 2).await;
    let plate_armor = seed_armor_item(&app.pool, source_id, "Plate Armor", "HA", 18).await;

    // 3a: Equip Chain Shirt (MA 13) + Shield (S 2) -> AC = 13 + 2 (DEX capped at 2) + 2 (shield) = 17
    sqlx::query!(
        r#"
        INSERT INTO character_inventory (character_id, item_id, is_equipped)
        VALUES
            ($1, $2, true),
            ($1, $3, true)
        "#,
        char_id,
        chain_shirt,
        shield
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let res = app
        .router
        .clone()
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

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
        .await
        .unwrap();
    let sheet: CharacterSheetResponse = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(sheet.armor_class.value, 17);
    assert_eq!(sheet.armor_class.source, "armor");
    assert_eq!(sheet.armor_class.armor, Some("Chain Shirt".to_string()));
    assert_eq!(sheet.armor_class.shield, true);

    // 3b: Unequip Chain Shirt and Shield, Equip Plate Armor (HA 18) -> AC = 18 (DEX ignored)
    sqlx::query!(
        "UPDATE character_inventory SET is_equipped = false WHERE character_id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        r#"
        INSERT INTO character_inventory (character_id, item_id, is_equipped)
        VALUES ($1, $2, true)
        "#,
        char_id,
        plate_armor
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let res2 = app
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

    assert_eq!(res2.status(), StatusCode::OK);
    let bytes2 = axum::body::to_bytes(res2.into_body(), 64 * 1024)
        .await
        .unwrap();
    let sheet2: CharacterSheetResponse = serde_json::from_slice(&bytes2).unwrap();

    assert_eq!(sheet2.armor_class.value, 18);
    assert_eq!(sheet2.armor_class.source, "armor");
    assert_eq!(sheet2.armor_class.armor, Some("Plate Armor".to_string()));
    assert_eq!(sheet2.armor_class.shield, false);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_case_4_classless_character_level_0(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "commoner_user", TEST_JWT_SECRET).await;

    // Commoner: Level 0, all stats 10, DEX 12 (+1)
    let char_id =
        create_custom_character(&app.pool, user_id, "Peasant Bob", 10, 12, 10, 10, 10, 10, 8).await;

    let res = app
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

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 64 * 1024)
        .await
        .unwrap();
    let sheet: CharacterSheetResponse = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(sheet.total_level, 0);
    assert_eq!(sheet.proficiency_bonus, 2);
    assert_eq!(sheet.spellcasting, Vec::new());

    // All saving throws non-proficient
    for save in &sheet.saving_throws {
        assert_eq!(save.proficient, false);
    }

    // Unarmored AC: 10 + DEX mod (1) = 11
    assert_eq!(sheet.armor_class.value, 11);
    assert_eq!(sheet.armor_class.source, "unarmored");
    assert_eq!(sheet.armor_class.armor, None);
    assert_eq!(sheet.armor_class.shield, false);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_character_sheet_auth_and_errors(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_a, token_a) = create_test_user(&app.pool, "user_a_sheet", TEST_JWT_SECRET).await;
    let (_user_b, token_b) = create_test_user(&app.pool, "user_b_sheet", TEST_JWT_SECRET).await;

    let char_a =
        create_custom_character(&app.pool, user_a, "Alpha", 10, 10, 10, 10, 10, 10, 10).await;

    // 1. Missing auth token -> 401
    let res_no_token = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/sheet", char_a))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_no_token.status(), StatusCode::UNAUTHORIZED);

    // 2. User B accessing User A's character -> 404
    let res_wrong_user = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/sheet", char_a))
                .header("authorization", bearer(&token_b))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_wrong_user.status(), StatusCode::NOT_FOUND);

    // 3. Malformed UUID -> 400
    let res_bad_uuid = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/characters/not-a-valid-uuid/sheet")
                .header("authorization", bearer(&token_a))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_bad_uuid.status(), StatusCode::BAD_REQUEST);
}
