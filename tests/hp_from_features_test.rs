mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, bearer, create_test_character, create_test_user,
    seed_class, seed_feat, seed_race, seed_source,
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

async fn set_hp_and_con(pool: &PgPool, char_id: Uuid, con: i32, max_hp: i32, current_hp: i32) {
    sqlx::query!(
        "UPDATE characters SET con = $1, max_hp = $2, current_hp = $3 WHERE id = $4",
        con,
        max_hp,
        current_hp,
        char_id
    )
    .execute(pool)
    .await
    .expect("Failed to update character con/hp");
}

async fn setup_fighter(
    pool: PgPool,
    tag: &str,
    level: i32,
    con: i32,
    max_hp: i32,
    current_hp: i32,
) -> (TestApp, String, Uuid, i32, i32) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) =
        create_test_user(&pool, &format!("hp_feat_{tag}"), TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, &format!("TEST_HP_FEAT_{tag}"), "Test Source").await;
    let class_id = seed_class(&pool, &format!("TestFighter_{tag}"), source_id).await;
    let char_id = create_test_character(&pool, user_id, &format!("HpHero_{tag}")).await;
    assign_class(&pool, char_id, class_id, level, true).await;
    set_hp_and_con(&pool, char_id, con, max_hp, current_hp).await;
    (app, token, char_id, class_id, source_id)
}

#[sqlx::test]
async fn tough_feat_add_and_remove_updates_max_and_current_hp(pool: PgPool) {
    let (app, token, char_id, _, source_id) = setup_fighter(pool.clone(), "a", 4, 10, 32, 20).await;
    let tough_id = seed_feat(&pool, "Tough", source_id).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/feats", char_id),
        &token,
        Some(json!({ "feat_id": tough_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, char_body) = send(
        &app,
        Method::GET,
        format!("/characters/{}", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(char_body["max_hp"], 40);
    assert_eq!(char_body["current_hp"], 28);

    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/feats/{}", char_id, tough_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, char_body) = send(
        &app,
        Method::GET,
        format!("/characters/{}", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(char_body["max_hp"], 32);
    assert_eq!(char_body["current_hp"], 20);
}

#[sqlx::test]
async fn level_up_with_tough_adds_feature_bonus_2(pool: PgPool) {
    let (app, token, char_id, class_id, source_id) =
        setup_fighter(pool.clone(), "b", 4, 10, 32, 32).await;
    let tough_id = seed_feat(&pool, "Tough", source_id).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/feats", char_id),
        &token,
        Some(json!({ "feat_id": tough_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hp_gain"]["feature_bonus"], 2);
    let gained = body["hp_gain"]["gained"].as_i64().unwrap();
    assert_eq!(body["hp_gain"]["new_max_hp"], 40 + gained + 2);
}

#[sqlx::test]
async fn legacy_character_with_null_hp_bonus_only_gains_new_level_tough_bonus(pool: PgPool) {
    let (app, token, char_id, class_id, source_id) =
        setup_fighter(pool.clone(), "c", 4, 10, 40, 40).await;
    let tough_id = seed_feat(&pool, "Tough", source_id).await;

    sqlx::query!(
        "INSERT INTO character_feats (character_id, feat_id, source_type) VALUES ($1, $2, 'level')",
        char_id,
        tough_id
    )
    .execute(&pool)
    .await
    .expect("Failed to insert Tough feat");

    sqlx::query!(
        "UPDATE characters SET hp_bonus = NULL WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .expect("Failed to set hp_bonus NULL");

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hp_gain"]["feature_bonus"], 2);
    let gained = body["hp_gain"]["gained"].as_i64().unwrap();
    assert_eq!(body["hp_gain"]["new_max_hp"], 40 + gained + 2);
}

#[sqlx::test]
async fn level_down_with_tough_reduces_max_hp_and_reports_hp_lost(pool: PgPool) {
    let (app, token, char_id, class_id, source_id) =
        setup_fighter(pool.clone(), "d", 4, 10, 32, 32).await;
    let tough_id = seed_feat(&pool, "Tough", source_id).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/feats", char_id),
        &token,
        Some(json!({ "feat_id": tough_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 3 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    // Level 4->3: hit die 10 average = 6, CON 10 = +0, Tough = 2 -> total lost = 8 (40 -> 32)
    assert_eq!(body["character"]["max_hp"], 32);
    assert_eq!(body["hp_lost"], 8);
}

#[sqlx::test]
async fn draconic_sorcerer_subclass_adds_hp_at_unlock_and_subsequent_levels(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "hp_feat_e", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "TEST_HP_FEAT_E", "Test Source").await;

    let class_id = sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels)
        VALUES ('Sorcerer', $1, 6, ARRAY[4, 8, 12, 16, 19]::integer[])
        ON CONFLICT (name, source_id) DO UPDATE SET hit_die = EXCLUDED.hit_die
        RETURNING id
        "#,
        source_id
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to insert Sorcerer");

    let subclass_id = sqlx::query_scalar!(
        r#"
        INSERT INTO subclasses (class_id, name, short_name, source_id, unlock_level)
        VALUES ($1, 'Draconic Sorcery', 'Draconic', $2, 3)
        RETURNING id
        "#,
        class_id,
        source_id
    )
    .fetch_one(&pool)
    .await
    .expect("Failed to insert Draconic subclass");

    let char_id = create_test_character(&pool, user_id, "DraconicHero").await;
    assign_class(&pool, char_id, class_id, 2, true).await;
    set_hp_and_con(&pool, char_id, 10, 10, 10).await;

    // Level 2 -> 3 while choosing Draconic subclass: gained (4) + feature_bonus (3) = +7
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average", "subclass_id": subclass_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hp_gain"]["feature_bonus"], 3);
    assert_eq!(body["hp_gain"]["new_max_hp"], 17);

    // Level 3 -> 4: gained (4) + feature_bonus (1) = +5
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["hp_gain"]["feature_bonus"], 1);
    assert_eq!(body["hp_gain"]["new_max_hp"], 22);
}

#[sqlx::test]
async fn create_character_with_xphb_dwarf_adds_1_hp(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (_, token) = create_test_user(&pool, "hp_feat_f", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "TestFighter_f", source_id).await;
    let race_id = seed_race(&pool, "Dwarf", source_id).await;

    let (status, body) = send(
        &app,
        Method::POST,
        "/characters".to_string(),
        &token,
        Some(json!({
            "name": "DwarfHero",
            "class_id": class_id,
            "race_id": race_id,
            "str": 10,
            "dex": 10,
            "con": 14,
            "int": 10,
            "wis": 10,
            "cha": 10
        })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    // hit_die 10 + CON 14 (+2) + Dwarf XPHB (+1) = 13
    assert_eq!(body["max_hp"], 13);
}

#[sqlx::test]
async fn put_character_with_same_race_does_not_overwrite_sent_max_hp(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (_, token) = create_test_user(&pool, "hp_feat_g", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "TestFighter_g", source_id).await;
    let race_id = seed_race(&pool, "Dwarf", source_id).await;

    let (status, created) = send(
        &app,
        Method::POST,
        "/characters".to_string(),
        &token,
        Some(json!({
            "name": "DwarfHeroG",
            "class_id": class_id,
            "race_id": race_id,
            "str": 10,
            "dex": 10,
            "con": 14,
            "int": 10,
            "wis": 10,
            "cha": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let char_id = created["id"].as_str().unwrap();

    let (status, updated) = send(
        &app,
        Method::PUT,
        format!("/characters/{}", char_id),
        &token,
        Some(json!({
            "name": "DwarfHeroG",
            "race_id": race_id,
            "str": 10,
            "dex": 10,
            "con": 14,
            "int": 10,
            "wis": 10,
            "cha": 10,
            "max_hp": 25,
            "current_hp": 25,
            "temp_hp": 0,
            "experience_pts": 0
        })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["max_hp"], 25);
}

/// The class and subclass queries of the PUT run in its own transaction;
/// outside it they would wait for the character row forever.
#[sqlx::test]
async fn put_with_new_race_and_class_adds_the_bonus_to_the_sent_max_hp(pool: PgPool) {
    let (app, token, char_id, _, _) = setup_fighter(pool.clone(), "h", 1, 14, 12, 12).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let race_id = seed_race(&pool, "Dwarf", source_id).await;
    let class_id = seed_class(&pool, "TestWizard_h", source_id).await;

    let body = json!({
        "name": "HpHero_h", "race_id": race_id, "class_id": class_id,
        "str": 10, "dex": 10, "con": 14, "int": 10, "wis": 10, "cha": 10,
        "max_hp": 20, "current_hp": 20, "temp_hp": 0, "experience_pts": 0
    });
    let (status, updated) = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        send(
            &app,
            Method::PUT,
            format!("/characters/{char_id}"),
            &token,
            Some(body),
        ),
    )
    .await
    .expect("the PUT is stuck behind its own lock");

    assert_eq!(status, StatusCode::OK);
    // Total level 2, one HP for each level.
    assert_eq!(updated["max_hp"], 22);
    assert_eq!(updated["current_hp"], 22);
}
