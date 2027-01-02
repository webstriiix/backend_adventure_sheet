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

async fn con_fighter(
    pool: PgPool,
    tag: &str,
    level: i32,
    con: i32,
    max_hp: i32,
    current_hp: i32,
) -> (TestApp, String, Uuid, i32) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) =
        create_test_user(&pool, &format!("asi_con_{tag}"), TEST_JWT_SECRET).await;
    let source_id = seed_source(&pool, &format!("TEST_ASI_CON_{tag}"), "Test Source").await;
    let class_id = seed_class(&pool, &format!("TestWarrior_{tag}"), source_id).await;
    let char_id = create_test_character(&pool, user_id, &format!("ConHero_{tag}")).await;
    assign_class(&pool, char_id, class_id, level, true).await;
    set_hp_and_con(&pool, char_id, con, max_hp, current_hp).await;
    (app, token, char_id, class_id)
}

#[sqlx::test]
async fn asi_con_13_to_14_increases_max_and_current_hp(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool, "a", 4, 13, 36, 20).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 14);
    assert_eq!(body["max_hp"], 40);
    assert_eq!(body["current_hp"], 24);
}

#[sqlx::test]
async fn asi_con_14_to_15_does_not_change_max_hp(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool, "b", 4, 14, 36, 36).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 15);
    assert_eq!(body["max_hp"], 36);
}

#[sqlx::test]
async fn asi_con_multiclass_uses_total_level(pool: PgPool) {
    let (app, token, char_id, class1_id) = con_fighter(pool.clone(), "c", 4, 13, 50, 50).await;
    let source_id = seed_source(&pool, "TEST_ASI_CON_C2", "Test Source 2").await;
    let class2_id = seed_class(&pool, "TestWarrior_c2", source_id).await;
    assign_class(&pool, char_id, class2_id, 3, false).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({
            "bump_con": 1,
            "bump_str": 1,
            "class_id": class1_id,
            "gained_at_level": 4
        })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 14);
    assert_eq!(body["max_hp"], 57);
}

#[sqlx::test]
async fn asi_con_at_zero_current_hp_keeps_current_hp_zero(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool, "d", 4, 13, 36, 0).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["max_hp"], 40);
    assert_eq!(body["current_hp"], 0);
}

#[sqlx::test]
async fn level_down_reverts_con_asi_max_hp(pool: PgPool) {
    let (app, token, char_id, class_id) = con_fighter(pool, "e", 4, 13, 36, 36).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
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
    assert_eq!(body["character"]["con"], 13);
    assert_eq!(body["character"]["max_hp"], 29);
}

#[sqlx::test]
async fn level_down_keeps_max_hp_of_older_choices(pool: PgPool) {
    let (app, token, char_id, class_id) = con_fighter(pool.clone(), "f", 4, 13, 36, 36).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query!(
        "UPDATE character_asi_choices SET max_hp_gain = NULL WHERE character_id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .expect("Failed to reset max_hp_gain");

    sqlx::query!(
        "UPDATE characters SET max_hp = 40, current_hp = 40 WHERE id = $1",
        char_id
    )
    .execute(&pool)
    .await
    .expect("Failed to set max_hp");

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 3 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["con"], 13);
    assert_eq!(body["character"]["max_hp"], 32);
}

#[sqlx::test]
async fn asi_history_omits_max_hp_gain_field(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool, "g", 4, 13, 36, 20).await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        Method::GET,
        format!("/characters/{}/asi-history", char_id),
        &token,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let arr = body.as_array().expect("Expected array");
    assert_eq!(arr.len(), 1);
    assert!(arr[0].get("max_hp_gain").is_none());
}

#[sqlx::test]
async fn level_down_reverts_choices_made_out_of_order(pool: PgPool) {
    let (app, token, char_id, class_id) = con_fighter(pool, "h", 8, 13, 68, 68).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1, "gained_at_level": 8 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 14);
    assert_eq!(body["max_hp"], 76);

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "bump_con": 1, "bump_str": 1, "gained_at_level": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 15);
    assert_eq!(body["max_hp"], 76);

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 3 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["character"]["con"], 13);
    assert_eq!(body["character"]["max_hp"], 33);
}

#[sqlx::test]
async fn feat_with_con_bump_raises_hp_and_level_down_reverts_all(pool: PgPool) {
    let (app, token, char_id, class_id) = con_fighter(pool.clone(), "feat_a", 4, 15, 36, 36).await;
    let source_id = seed_source(&pool, "TEST_FEAT_BUMP_A", "Test Source").await;
    let feat_id = common::seed_feat(&pool, "TestHalfFeatA", source_id).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "feat_id": feat_id, "bump_con": 1 })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 16);
    assert_eq!(body["max_hp"], 40);
    assert_eq!(body["current_hp"], 40);

    let chosen = sqlx::query_scalar!(
        "SELECT chosen_ability FROM character_feats WHERE character_id = $1 AND feat_id = $2",
        char_id,
        feat_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(chosen.as_deref(), Some("con"));

    let (status, hist) = send(
        &app,
        Method::GET,
        format!("/characters/{}/asi-history", char_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(hist[0]["feat_id"], feat_id);
    assert_eq!(hist[0]["bump_con"], 1);

    let (status, down) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, class_id),
        &token,
        Some(json!({ "level": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(down["character"]["con"], 15);
    assert_eq!(down["character"]["max_hp"], 28);
}

#[sqlx::test]
async fn feat_with_invalid_bumps_returns_400_and_saves_nothing(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool.clone(), "feat_b", 4, 14, 36, 36).await;
    let source_id = seed_source(&pool, "TEST_FEAT_BUMP_B", "Test Source").await;
    let feat_id = common::seed_feat(&pool, "TestHalfFeatB", source_id).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "feat_id": feat_id, "bump_con": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "A feat raises ability scores by at most 1");

    let count: i64 = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_feats WHERE character_id = $1",
        char_id
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .unwrap_or(0);
    assert_eq!(count, 0);

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "feat_id": feat_id, "bump_str": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "A feat raises ability scores by at most 1");
}

#[sqlx::test]
async fn feat_without_bump_leaves_chosen_ability_null_and_scores_unchanged(pool: PgPool) {
    let (app, token, char_id, _) = con_fighter(pool.clone(), "feat_c", 4, 14, 36, 36).await;
    let source_id = seed_source(&pool, "TEST_FEAT_BUMP_C", "Test Source").await;
    let feat_id = common::seed_feat(&pool, "TestPlainFeatC", source_id).await;

    let (status, body) = send(
        &app,
        Method::POST,
        format!("/characters/{}/asi-choice", char_id),
        &token,
        Some(json!({ "feat_id": feat_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["con"], 14);
    assert_eq!(body["max_hp"], 36);

    let chosen = sqlx::query_scalar!(
        "SELECT chosen_ability FROM character_feats WHERE character_id = $1 AND feat_id = $2",
        char_id,
        feat_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(chosen.is_none());
}
