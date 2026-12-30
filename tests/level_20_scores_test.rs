mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, bearer, create_test_character, create_test_user,
    seed_class, seed_source,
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

async fn set_scores_and_hp(
    pool: &PgPool,
    char_id: Uuid,
    str_: i32,
    dex: i32,
    con: i32,
    wis: i32,
    max_hp: i32,
) {
    sqlx::query!(
        "UPDATE characters SET str = $1, dex = $2, con = $3, wis = $4, max_hp = $5, current_hp = $5 WHERE id = $6",
        str_,
        dex,
        con,
        wis,
        max_hp,
        char_id
    )
    .execute(pool)
    .await
    .expect("Failed to update character scores/hp");
}

#[sqlx::test]
async fn barbarian_xphb_level_up_19_to_20_applies_scores_and_hp(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_a", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Barbarian", source_id).await;
    let char_id = create_test_character(&pool, user_id, "BarbXphb").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 20, 10, 16, 10, 200).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 24);
    assert_eq!(body["character"]["con"], 20);
    let gained = body["hp_gain"]["gained"].as_i64().unwrap();
    assert_eq!(body["hp_gain"]["feature_bonus"], 40);
    assert_eq!(body["hp_gain"]["new_max_hp"], 200 + gained + 40);
}

#[sqlx::test]
async fn barbarian_xphb_respects_cap_and_level_down_reverts_exact_amounts(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_b", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Barbarian", source_id).await;
    let char_id = create_test_character(&pool, user_id, "BarbCap").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 23, 10, 16, 10, 200).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 25);
    assert_eq!(body["character"]["con"], 20);
    let max_hp_before = body["hp_gain"]["new_max_hp"].as_i64().unwrap();

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 19 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 23);
    assert_eq!(body["character"]["con"], 16);
    assert_eq!(body["character"]["max_hp"], 200);
    assert_eq!(body["hp_lost"], max_hp_before - 200);
    let removed = body["removed"].as_array().unwrap();
    assert!(
        removed
            .iter()
            .any(|v| v.as_str().unwrap_or("").contains("from the level 20 feature"))
    );
}

#[sqlx::test]
async fn barbarian_phb_respects_cap_24(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_c", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "PHB", "Player's Handbook").await;
    let class_id = seed_class(&pool, "Barbarian", source_id).await;
    let char_id = create_test_character(&pool, user_id, "BarbPhb").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 22, 10, 22, 10, 200).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 24);
    assert_eq!(body["character"]["con"], 24);
}

#[sqlx::test]
async fn monk_xphb_increases_dex_and_wis_without_extra_hp(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_d", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Monk", source_id).await;
    let char_id = create_test_character(&pool, user_id, "MonkXphb").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 10, 20, 14, 20, 150).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["dex"], 24);
    assert_eq!(body["character"]["wis"], 24);
    let gained = body["hp_gain"]["gained"].as_i64().unwrap();
    assert_eq!(body["hp_gain"]["feature_bonus"], 0);
    assert_eq!(body["hp_gain"]["new_max_hp"], 150 + gained);
}

#[sqlx::test]
async fn patch_class_level_applies_idempotently_and_reverts(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_e", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Barbarian", source_id).await;
    let char_id = create_test_character(&pool, user_id, "BarbPatch").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 20, 10, 16, 10, 200).await;

    // PATCH 19 -> 20
    let (status, body) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/classes/{}", char_id, class_id),
        &token,
        Some(json!({ "level": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["str"], 24);
    assert_eq!(body["con"], 20);

    // PATCH 20 -> 20 (idempotent)
    let (status, body) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/classes/{}", char_id, class_id),
        &token,
        Some(json!({ "level": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["str"], 24);
    assert_eq!(body["con"], 20);

    // PATCH 20 -> 19 (reverts)
    let (status, body) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/classes/{}", char_id, class_id),
        &token,
        Some(json!({ "level": 19 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["str"], 20);
    assert_eq!(body["con"], 16);
}

#[sqlx::test]
async fn legacy_level_20_class_with_null_capstone_is_untouched(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_f", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Barbarian", source_id).await;
    let char_id = create_test_character(&pool, user_id, "BarbLegacy").await;
    assign_class(&pool, char_id, class_id, 20, true).await;
    set_scores_and_hp(&pool, char_id, 20, 10, 16, 10, 200).await;

    // PATCH 20 -> 20 does not touch scores
    let (status, body) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/classes/{}", char_id, class_id),
        &token,
        Some(json!({ "level": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["str"], 20);
    assert_eq!(body["con"], 16);

    // Level-down 20 -> 19 does not revert scores
    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 19 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 20);
    assert_eq!(body["character"]["con"], 16);
}

#[sqlx::test]
async fn fighter_19_to_20_does_not_change_scores(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "cap_g", TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let class_id = seed_class(&pool, "Fighter", source_id).await;
    let char_id = create_test_character(&pool, user_id, "Fighter20").await;
    assign_class(&pool, char_id, class_id, 19, true).await;
    set_scores_and_hp(&pool, char_id, 20, 14, 16, 10, 200).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-up", char_id, class_id),
        &token,
        Some(json!({ "hp_method": "average" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["str"], 20);
    assert_eq!(body["character"]["dex"], 14);
    assert_eq!(body["character"]["con"], 16);
    assert_eq!(body["character"]["wis"], 10);
    assert_eq!(body["hp_gain"]["feature_bonus"], 0);
}
