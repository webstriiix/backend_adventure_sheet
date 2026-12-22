use adventure_sheets::models::character::Character;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_user, seed_source};

async fn post_json(
    app: &TestApp,
    uri: &str,
    body: &str,
    token: Option<&str>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");

    if let Some(tok) = token {
        builder = builder.header("authorization", format!("Bearer {tok}"));
    }

    let req = builder
        .body(Body::from(body.to_string()))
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
async fn test_create_character_class_validation_and_hp_calculation(pool: PgPool) {
    let app = TestApp::new(pool);
    let (_user_id, token) = create_test_user(&app.pool, "hero_creator", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "xphb-src", "XPHB Source").await;

    // Seed wizard with d6 hit die
    let wizard_id: i32 = sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels)
        VALUES ('Wizard', $1, 6, ARRAY[4, 8, 12, 16, 19]::integer[])
        RETURNING id
        "#,
        source_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // 1. Nonexistent class should return 404 and NO rows created in characters table
    let non_existent_payload = serde_json::json!({
        "name": "Ghost Caster",
        "class_id": 999999,
        "str": 10,
        "dex": 10,
        "con": 10,
        "int": 10,
        "wis": 10,
        "cha": 10,
        "max_hp": 10
    });

    let (status, resp) = post_json(
        &app,
        "/characters",
        &non_existent_payload.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "Nonexistent class must be 404: {resp}"
    );
    assert!(
        resp.contains("Class not found"),
        "Error message should say 'Class not found': {resp}"
    );

    let count: i64 = sqlx::query_scalar!("SELECT COUNT(*) FROM characters")
        .fetch_one(&app.pool)
        .await
        .unwrap()
        .unwrap_or(0);
    assert_eq!(
        count, 0,
        "No character row should remain after failed class check"
    );

    // 2. Wizard d6 with CON 14 (+2 modifier): max_hp should be 6 + 2 = 8, ignoring client max_hp: 999
    let wizard_con14_payload = serde_json::json!({
        "name": "Mage HighCon",
        "class_id": wizard_id,
        "str": 10,
        "dex": 10,
        "con": 14,
        "int": 16,
        "wis": 10,
        "cha": 10,
        "max_hp": 999
    });

    let (status, resp) = post_json(
        &app,
        "/characters",
        &wizard_con14_payload.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "Creation should succeed: {resp}");
    let char_con14: Character = serde_json::from_str(&resp).expect("Valid Character JSON");
    assert_eq!(
        char_con14.max_hp, 8,
        "Wizard d6 + CON 14 (+2) must have max_hp 8 (client 999 ignored)"
    );
    assert_eq!(char_con14.current_hp, 8, "current_hp must equal max_hp");

    // 3. Wizard d6 with CON 9 (-1 modifier): max_hp should be 6 + (-1) = 5
    let wizard_con9_payload = serde_json::json!({
        "name": "Mage LowCon",
        "class_id": wizard_id,
        "str": 10,
        "dex": 10,
        "con": 9,
        "int": 16,
        "wis": 10,
        "cha": 10,
        "max_hp": 999
    });

    let (status, resp) = post_json(
        &app,
        "/characters",
        &wizard_con9_payload.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "Creation should succeed: {resp}");
    let char_con9: Character = serde_json::from_str(&resp).expect("Valid Character JSON");
    assert_eq!(
        char_con9.max_hp, 5,
        "Wizard d6 + CON 9 (-1) must have max_hp 5"
    );
    assert_eq!(char_con9.current_hp, 5, "current_hp must equal max_hp");

    // 4. Client omits max_hp: should still work (max_hp is optional/ignored)
    let wizard_no_maxhp_payload = serde_json::json!({
        "name": "Mage NoMaxHp",
        "class_id": wizard_id,
        "str": 10,
        "dex": 10,
        "con": 10,
        "int": 16,
        "wis": 10,
        "cha": 10
    });

    let (status, resp) = post_json(
        &app,
        "/characters",
        &wizard_no_maxhp_payload.to_string(),
        Some(&token),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "Creation without max_hp should succeed: {resp}"
    );
    let char_no_maxhp: Character = serde_json::from_str(&resp).expect("Valid Character JSON");
    assert_eq!(
        char_no_maxhp.max_hp, 6,
        "Wizard d6 + CON 10 (+0) must have max_hp 6"
    );
    assert_eq!(char_no_maxhp.current_hp, 6);
}

#[sqlx::test(migrations = "./migrations")]
async fn create_character_persists_optional_notes_and_currency(pool: PgPool) {
    let source_id = common::seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = common::seed_class(&pool, "Wizard", source_id).await;
    let (_user_id, token) =
        common::create_test_user(&pool, "notes_coin_user", common::TEST_JWT_SECRET).await;

    let app = common::TestApp::new(pool);
    let body = serde_json::json!({
        "name": "Coin Scholar",
        "class_id": class_id,
        "str": 10, "dex": 10, "con": 10, "int": 16, "wis": 10, "cha": 10,
        "notes": "Sage scholar",
        "gp": 55,
        "sp": 10
    });

    let (status, resp) = post_json(&app, "/characters", &body.to_string(), Some(&token)).await;

    assert_eq!(status, StatusCode::OK, "Create should succeed: {resp}");
    let created: Character = serde_json::from_str(&resp).expect("Valid Character JSON");
    assert_eq!(created.notes.as_deref(), Some("Sage scholar"));
    assert_eq!(created.gp, 55);
    assert_eq!(created.sp, 10);
    assert_eq!(created.cp, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn create_character_persists_skill_grant_keys(pool: PgPool) {
    let source_id = common::seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = common::seed_class(&pool, "Rogue", source_id).await;
    let (_user_id, token) =
        common::create_test_user(&pool, "skill_grant_user", common::TEST_JWT_SECRET).await;

    let app = common::TestApp::new(pool.clone());
    let body = serde_json::json!({
        "name": "Grant Keeper",
        "class_id": class_id,
        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
        "skills": [
            {"skill": "arcana", "level": "proficiency", "source": "class", "grant_key": "class:x:skill"},
            {"skill": "history", "level": "expertise", "source": "class", "grant_key": "class:x:expertise"}
        ]
    });

    let (status, resp) = post_json(&app, "/characters", &body.to_string(), Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "Create should succeed: {resp}");
    let created: Character = serde_json::from_str(&resp).expect("Valid Character JSON");

    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT name, proficiency_type, grant_key, expertise_grant_key
        FROM character_proficiencies
        WHERE character_id = $1 AND category = 'skill'
        ORDER BY name
        "#,
    )
    .bind(created.id)
    .fetch_all(&pool)
    .await
    .expect("query proficiencies");

    assert_eq!(rows.len(), 2, "both skills must be stored: {rows:?}");
    let arcana = rows.iter().find(|r| r.0 == "arcana").expect("arcana row");
    assert_eq!(arcana.1, "proficiency");
    assert_eq!(arcana.2.as_deref(), Some("class:x:skill"));
    assert_eq!(arcana.3, None);
    let history = rows.iter().find(|r| r.0 == "history").expect("history row");
    assert_eq!(history.1, "expertise");
    assert_eq!(history.2, None);
    assert_eq!(history.3.as_deref(), Some("class:x:expertise"));
}
