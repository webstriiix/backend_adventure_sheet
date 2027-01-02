mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, bearer, create_test_character, create_test_user,
    seed_class, seed_feat, seed_source,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn send(
    app: &TestApp,
    method: Method,
    uri: String,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", bearer(token));
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app
        .router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

async fn set_stats(pool: &PgPool, char_id: Uuid, str_: i32, dex: i32, max_hp: i32) {
    sqlx::query!(
        "UPDATE characters SET str = $1, dex = $2, max_hp = $3, current_hp = $3 WHERE id = $4",
        str_,
        dex,
        max_hp,
        char_id
    )
    .execute(pool)
    .await
    .unwrap();
}

#[allow(clippy::too_many_arguments)]
async fn seed_grant(
    pool: &PgPool,
    grant_key: &str,
    kind: &str,
    class_name: &str,
    source_slug: &str,
    subclass_short: &str,
    feature: &str,
    level: i32,
    grant_type: &str,
) {
    sqlx::query!(
        r#"
        INSERT INTO feature_grants
            (grant_key, kind, source_slug, class_name, subclass_short_name, feature_name, level, grant_type)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
        grant_key,
        kind,
        source_slug,
        class_name,
        subclass_short,
        feature,
        level,
        grant_type
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Fighter-like primary (asi at 4 and 8) at level 8, with two ASIs taken under it.
async fn setup_fighter_with_asis(pool: &PgPool) -> (Uuid, String, i32) {
    let src = seed_source(pool, "XPHB", "Player's Handbook (2024)").await;
    let fighter = seed_class(pool, "TestFighter", src).await;
    let (user_id, token) = create_test_user(pool, "shrink_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(pool, user_id, "Shrinker").await;
    assign_class(pool, char_id, fighter, 8, true).await;
    set_stats(pool, char_id, 12, 12, 100).await;

    // ASI at 4: +2 STR (already applied to stats). ASI at 8: +2 DEX.
    for (level, bump_str, bump_dex) in [(4, 2, 0), (8, 0, 2)] {
        sqlx::query!(
            r#"INSERT INTO character_asi_choices
               (character_id, level, bump_str, bump_dex, class_id)
               VALUES ($1, $2, $3, $4, $5)"#,
            char_id,
            level,
            bump_str,
            bump_dex,
            fighter
        )
        .execute(pool)
        .await
        .unwrap();
    }
    (char_id, token, fighter)
}

#[sqlx::test(migrations = "./migrations")]
async fn asi_with_class_id_allows_same_level_in_two_classes(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let fighter = seed_class(&pool, "Fighter", src).await;
    let (user_id, token) = create_test_user(&pool, "asi_two_cls", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Dual").await;
    assign_class(&pool, char_id, wizard, 4, true).await;
    assign_class(&pool, char_id, fighter, 4, false).await;
    let app = TestApp::new(pool.clone());
    let uri = format!("/characters/{}/asi-choice", char_id);

    let (s1, _) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({ "bump_int": 2, "gained_at_level": 4, "class_id": wizard })),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);

    let (s2, body) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({ "bump_str": 2, "gained_at_level": 4, "class_id": fighter })),
    )
    .await;
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(body["str"], 12);
    assert_eq!(body["int"], 12);

    // Same class and level twice is still refused.
    let (s3, _) = send(
        &app,
        Method::POST,
        uri,
        &token,
        Some(json!({ "bump_dex": 2, "gained_at_level": 4, "class_id": fighter })),
    )
    .await;
    assert_eq!(s3, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_removes_asi_above_new_level_and_reverts_stats(pool: PgPool) {
    let (char_id, token, _fighter) = setup_fighter_with_asis(&pool).await;
    let app = TestApp::new(pool.clone());
    let src = sqlx::query_scalar!("SELECT id FROM classes WHERE name = 'TestFighter'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, src),
        &token,
        Some(json!({ "level": 5 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["class_id"], src);
    assert_eq!(body["level_before"], 8);
    assert_eq!(body["level_after"], 5);
    assert_eq!(body["character"]["dex"], 10);
    assert_eq!(body["character"]["str"], 12);
    assert!(
        body["removed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.as_str().unwrap().contains("+2 DEX"))
    );

    let remaining = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_asi_choices WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, Some(1));
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_removes_masteries_and_feats_granted_above_level(pool: PgPool) {
    let (char_id, token, fighter) = setup_fighter_with_asis(&pool).await;
    seed_grant(
        &pool,
        "t:fighter:mastery:3",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Weapon Mastery 3",
        3,
        "weapon_mastery",
    )
    .await;
    seed_grant(
        &pool,
        "t:fighter:mastery:6",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Weapon Mastery 6",
        6,
        "weapon_mastery",
    )
    .await;
    seed_grant(
        &pool,
        "t:fighter:feat:7",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Feat 7",
        7,
        "feat",
    )
    .await;

    sqlx::query!(
        "INSERT INTO character_weapon_masteries (character_id, mastery_name, source_level, grant_key) VALUES ($1, 'Cleave', 3, 't:fighter:mastery:3'), ($1, 'Topple', 6, 't:fighter:mastery:6')",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    let feat_id = seed_feat(
        &pool,
        "Granted Feat",
        seed_source(&pool, "XPHB", "Player's Handbook (2024)").await,
    )
    .await;
    sqlx::query!(
        "INSERT INTO character_feats (character_id, feat_id, source_type, gained_at_level, grant_key) VALUES ($1, $2, 'class', 7, 't:fighter:feat:7')",
        char_id,
        feat_id
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = TestApp::new(pool.clone());
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, fighter),
        &token,
        Some(json!({ "level": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");

    let masteries: Vec<String> = sqlx::query_scalar!(
        "SELECT mastery_name FROM character_weapon_masteries WHERE character_id = $1 ORDER BY mastery_name",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(masteries, vec!["Cleave".to_string()]);

    let feats = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_feats WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(feats, Some(0));
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_downgrades_expertise_granted_above_level(pool: PgPool) {
    let (char_id, token, fighter) = setup_fighter_with_asis(&pool).await;
    seed_grant(
        &pool,
        "t:fighter:expertise:6",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Expertise",
        6,
        "expertise",
    )
    .await;

    sqlx::query!(
        r#"INSERT INTO character_proficiencies
           (character_id, category, name, proficiency_type, source, grant_key, expertise_grant_key)
           VALUES ($1, 'skill', 'stealth', 'expertise', 'class', 't:fighter:prof:2', 't:fighter:expertise:6')"#,
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();
    seed_grant(
        &pool,
        "t:fighter:prof:2",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Skill 2",
        2,
        "skill",
    )
    .await;

    let app = TestApp::new(pool.clone());
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, fighter),
        &token,
        Some(json!({ "level": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");

    let row = sqlx::query!(
        "SELECT proficiency_type, grant_key, expertise_grant_key FROM character_proficiencies WHERE character_id = $1 AND name = 'stealth'",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.proficiency_type, "proficiency");
    assert_eq!(row.grant_key.as_deref(), Some("t:fighter:prof:2"));
    assert_eq!(row.expertise_grant_key, None);
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_clears_subclass_below_unlock_level(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let fighter = seed_class(&pool, "TestFighter", src).await;
    let sc_id = sqlx::query_scalar!(
        "INSERT INTO subclasses (name, short_name, source_id, class_id, unlock_level) VALUES ('Champion', 'Champion', $1, $2, 3) RETURNING id",
        src,
        fighter
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (user_id, token) = create_test_user(&pool, "shrink_sc", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Subbed").await;
    assign_class(&pool, char_id, fighter, 4, true).await;
    sqlx::query!(
        "UPDATE character_classes SET subclass_id = $1 WHERE character_id = $2",
        sc_id,
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = TestApp::new(pool.clone());
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, fighter),
        &token,
        Some(json!({ "level": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");

    let cc = sqlx::query!(
        "SELECT level, subclass_id FROM character_classes WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cc.level, 2);
    assert_eq!(cc.subclass_id, None);
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_reduces_max_hp_and_clamps_current_hp(pool: PgPool) {
    // Hit die 10 -> fixed 6 per level, CON 10 (mod 0). Levels 6..=8 lose 3 * 6 = 18.
    let (char_id, token, fighter) = setup_fighter_with_asis(&pool).await;
    sqlx::query!(
        "UPDATE characters SET current_hp = 100 WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = TestApp::new(pool.clone());
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, fighter),
        &token,
        Some(json!({ "level": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["hp_lost"], 18);
    assert_eq!(body["character"]["max_hp"], 82);
    assert_eq!(body["character"]["current_hp"], 82);
}

#[sqlx::test(migrations = "./migrations")]
async fn remove_secondary_class_removes_its_asi_grants_and_hit_dice(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let fighter = seed_class(&pool, "TestFighter", src).await;
    let (user_id, token) = create_test_user(&pool, "shrink_rm", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Remover").await;
    assign_class(&pool, char_id, wizard, 3, true).await;
    assign_class(&pool, char_id, fighter, 4, false).await;
    set_stats(&pool, char_id, 10, 12, 100).await;
    sqlx::query!(
        "INSERT INTO character_hit_dice (character_id, die_size, expended) VALUES ($1, 10, 2)",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_asi_choices (character_id, level, bump_dex, class_id) VALUES ($1, 4, 2, $2)",
        char_id,
        fighter
    )
    .execute(&pool)
    .await
    .unwrap();
    seed_grant(
        &pool,
        "t:fighter:mastery:2",
        "class",
        "TestFighter",
        "XPHB",
        "",
        "Mastery 2",
        2,
        "weapon_mastery",
    )
    .await;
    sqlx::query!(
        "INSERT INTO character_weapon_masteries (character_id, mastery_name, source_level, grant_key) VALUES ($1, 'Nick', 2, 't:fighter:mastery:2')",
        char_id
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = TestApp::new(pool.clone());
    let (status, body) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/classes/{}", char_id, fighter),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "body: {body}");
    assert_eq!(body["level_after"], 0);
    // Levels 2..=4 of a secondary class: 3 * 6 HP.
    assert_eq!(body["hp_lost"], 18);
    assert_eq!(body["character"]["dex"], 10);
    assert_eq!(body["character"]["max_hp"], 82);

    let classes = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_classes WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(classes, Some(1));

    let asis = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_asi_choices WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(asis, Some(0));

    let masteries = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_weapon_masteries WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(masteries, Some(0));

    // Remaining wizard (hit die 10 still in use) keeps its die; expended clamped to 3 levels.
    let dice = sqlx::query!(
        "SELECT expended FROM character_hit_dice WHERE character_id = $1 AND die_size = 10",
        char_id
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(dice.map(|d| d.expended), Some(2));
}

#[sqlx::test(migrations = "./migrations")]
async fn remove_primary_class_is_rejected(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let fighter = seed_class(&pool, "TestFighter", src).await;
    let (user_id, token) = create_test_user(&pool, "shrink_primary", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Primary").await;
    assign_class(&pool, char_id, wizard, 3, true).await;
    assign_class(&pool, char_id, fighter, 1, false).await;

    let app = TestApp::new(pool.clone());
    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/classes/{}", char_id, wizard),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn remove_only_class_is_rejected(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let (user_id, token) = create_test_user(&pool, "shrink_only", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Only").await;
    assign_class(&pool, char_id, wizard, 3, false).await;

    let app = TestApp::new(pool.clone());
    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/classes/{}", char_id, wizard),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_to_same_or_higher_level_is_rejected(pool: PgPool) {
    let (char_id, token, fighter) = setup_fighter_with_asis(&pool).await;
    let app = TestApp::new(pool.clone());

    for level in [8, 9, 0] {
        let (status, _) = send(
            &app,
            Method::POST,
            format!("/characters/{}/classes/{}/level-down", char_id, fighter),
            &token,
            Some(json!({ "level": level })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "level {level}");
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_other_users_character_is_not_found(pool: PgPool) {
    let (char_id, _owner_token, fighter) = setup_fighter_with_asis(&pool).await;
    let (_other_id, other_token) =
        create_test_user(&pool, "shrink_intruder", TEST_JWT_SECRET).await;
    let app = TestApp::new(pool.clone());

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, fighter),
        &other_token,
        Some(json!({ "level": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/classes/{}", char_id, fighter),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
async fn expertise_upgrade_keeps_proficiency_grant_key_and_fills_both_slots(pool: PgPool) {
    let (user_id, token) = create_test_user(&pool, "prof_gk", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Skilled").await;
    let app = TestApp::new(pool.clone());
    let uri = format!("/characters/{}/proficiencies", char_id);

    let (s1, _) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({ "category": "skill", "name": "stealth", "source": "class", "grant_key": "t:rogue:prof:1" })),
    )
    .await;
    assert_eq!(s1, StatusCode::OK);

    let (s2, _) = send(
        &app,
        Method::POST,
        uri,
        &token,
        Some(json!({ "category": "skill", "name": "stealth", "proficiency_type": "expertise", "source": "class", "grant_key": "t:rogue:expertise:1" })),
    )
    .await;
    assert_eq!(s2, StatusCode::OK);

    let row = sqlx::query!(
        "SELECT proficiency_type, grant_key, expertise_grant_key FROM character_proficiencies WHERE character_id = $1 AND name = 'stealth'",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.proficiency_type, "expertise");
    assert_eq!(row.grant_key.as_deref(), Some("t:rogue:prof:1"));
    assert_eq!(
        row.expertise_grant_key.as_deref(),
        Some("t:rogue:expertise:1")
    );
}

#[sqlx::test]
async fn level_down_removes_feat_grant_key_proficiencies_and_downgrades_expertise(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "shrink_feat_key", TEST_JWT_SECRET).await;
    let src = seed_source(&pool, "T_SHRINK_FK", "Test").await;
    let class_id = seed_class(&pool, "FighterFK", src).await;
    let other_class_id = seed_class(&pool, "RogueFK", src).await;
    let char_id = create_test_character(&pool, user_id, "ShrinkFKHero").await;
    assign_class(&pool, char_id, class_id, 4, true).await;
    assign_class(&pool, char_id, other_class_id, 4, false).await;
    set_stats(&pool, char_id, 14, 14, 40).await;

    let skill_key = format!("feat:{class_id}:4:skill");
    let exp_key = format!("feat:{class_id}:4:expertise");
    let other_key = format!("feat:{other_class_id}:4:skill");

    sqlx::query!(
        r#"
        INSERT INTO character_proficiencies (character_id, category, name, proficiency_type, source, grant_key, expertise_grant_key)
        VALUES
            ($1, 'skill', 'athletics', 'proficiency', 'feat', $2, NULL),
            ($1, 'skill', 'acrobatics', 'expertise', 'feat', NULL, $3),
            ($1, 'tool', 'thieves_tools', 'proficiency', 'background', 'feat:background:tool', NULL),
            ($1, 'skill', 'stealth', 'proficiency', 'feat', $4, NULL)
        "#,
        char_id,
        skill_key,
        exp_key,
        other_key
    )
    .execute(&pool)
    .await
    .unwrap();

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let remaining = sqlx::query!(
        "SELECT name, proficiency_type FROM character_proficiencies WHERE character_id = $1 ORDER BY name",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    let names: Vec<(&str, &str)> = remaining
        .iter()
        .map(|r| (r.name.as_str(), r.proficiency_type.as_str()))
        .collect();
    assert!(!names.iter().any(|(n, _)| *n == "athletics"));
    assert!(names.contains(&("acrobatics", "proficiency")));
    assert!(names.contains(&("thieves_tools", "proficiency")));
    assert!(names.contains(&("stealth", "proficiency")));
}
