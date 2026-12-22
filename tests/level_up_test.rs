use adventure_sheets::handlers::characters::classes::level_up_character_class_with_rng;
use adventure_sheets::models::character::{LevelUpHpMethod, LevelUpRequest};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use rand::SeedableRng;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_character, create_test_user};

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_wizard_average_gain(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wiz_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WizHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_TEST', 'Test XPHB') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Wizard d6 class, id=101
    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (101, 'Wizard', $1, 6) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Set CON to 14 (+2 mod), initial max_hp = 8, current_hp = 8
    sqlx::query!(
        "UPDATE characters SET con = 14, max_hp = 8, current_hp = 8 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Assign Wizard level 1
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 101, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // POST /characters/{id}/classes/101/level-up with "average"
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/101/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    // Fixed HP for d6 is 4, con mod is +2 -> gained = 6
    assert_eq!(body["hp_gain"]["method"], "average");
    assert_eq!(body["hp_gain"]["base"], 4);
    assert_eq!(body["hp_gain"]["con_modifier"], 2);
    assert_eq!(body["hp_gain"]["gained"], 6);
    assert_eq!(body["hp_gain"]["new_max_hp"], 14);
    assert_eq!(body["hp_gain"]["new_current_hp"], 14);
    assert_eq!(body["class"]["level_before"], 1);
    assert_eq!(body["class"]["level_after"], 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_roll_minimum_one(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "low_con_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "LowConHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_LOW_CON', 'Src Low Con') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (102, 'Rogue', $1, 8) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // CON 9 -> mod -1. max_hp 7, current_hp 7
    sqlx::query!(
        "UPDATE characters SET con = 9, max_hp = 7, current_hp = 7 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 102, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // hp_roll: 1 with CON mod -1 -> (1 + -1).max(1) = 1
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/102/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "roll", "hp_roll": 1 }).to_string(),
        ))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    assert_eq!(body["hp_gain"]["method"], "roll");
    assert_eq!(body["hp_gain"]["base"], 1);
    assert_eq!(body["hp_gain"]["con_modifier"], -1);
    assert_eq!(body["hp_gain"]["gained"], 1);
    assert_eq!(body["hp_gain"]["new_max_hp"], 8);
    assert_eq!(body["hp_gain"]["new_current_hp"], 8);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_hp_roll_validations(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "val_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "ValHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_VAL', 'Src Val') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (103, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 103, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. hp_roll 0 (out of bounds) -> 400
    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/103/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "roll", "hp_roll": 0 }).to_string(),
        ))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::BAD_REQUEST);

    // 2. hp_roll 11 for d10 -> 400
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/103/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "roll", "hp_roll": 11 }).to_string(),
        ))
        .unwrap();
    let resp2 = app.router.clone().oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::BAD_REQUEST);

    // 3. "roll" without hp_roll -> 400
    let req3 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/103/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "roll" }).to_string()))
        .unwrap();
    let resp3 = app.router.clone().oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::BAD_REQUEST);

    // 4. hp_roll together with "average" -> 400
    let req4 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/103/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "average", "hp_roll": 5 }).to_string(),
        ))
        .unwrap();
    let resp4 = app.router.clone().oneshot(req4).await.unwrap();
    assert_eq!(resp4.status(), StatusCode::BAD_REQUEST);

    // 5. hp_roll together with "auto" -> 400
    let req5 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/103/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "auto", "hp_roll": 5 }).to_string(),
        ))
        .unwrap();
    let resp5 = app.router.oneshot(req5).await.unwrap();
    assert_eq!(resp5.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_auto_method_with_injected_rng(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, _token) = create_test_user(&app.pool, "rng_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "RngHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_RNG', 'Src Rng') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (104, 'Cleric', $1, 8) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 104, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Use deterministic RNG seed
    let mut rng = rand::rngs::StdRng::seed_from_u64(42);

    let state = adventure_sheets::db::AppState {
        db: app.pool.clone(),
        config: adventure_sheets::config::Config {
            database_url: "postgres://fake".into(),
            jwt_secret: TEST_JWT_SECRET.into(),
            port: 8080,
            enable_swagger: false,
            admin_token: None,
            enable_signup: true,
            require_login: false,
        },
    };

    let payload = LevelUpRequest {
        hp_method: LevelUpHpMethod::Auto,
        hp_roll: None,
        subclass_id: None,
    };

    let resp = level_up_character_class_with_rng(&state, user_id, char_id, 104, payload, &mut rng)
        .await
        .unwrap();

    assert_eq!(resp.hp_gain.method, "auto");
    assert!((1..=8).contains(&resp.hp_gain.base));
    assert_eq!(resp.class.level_after, 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_current_hp_advances_and_clamped(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "injured_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "InjuredHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_INJ', 'Src Inj') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (105, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Injured: max_hp = 12, current_hp = 5. CON = 10 (mod 0).
    sqlx::query!(
        "UPDATE characters SET con = 10, max_hp = 12, current_hp = 5 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 105, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Average for d10 is 6. With CON 0 -> gained = 6.
    // New max_hp = 12 + 6 = 18. New current_hp = 5 + 6 = 11.
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/105/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    assert_eq!(body["hp_gain"]["new_max_hp"], 18);
    assert_eq!(body["hp_gain"]["new_current_hp"], 11);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_caps_and_restrictions(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "cap_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "CapHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_CAP', 'Src Cap') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (106, 'Barbarian', $1, 12), (107, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. Level 20 class cap rejected
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 106, 20, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req_l20 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/106/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp_l20 = app.router.clone().oneshot(req_l20).await.unwrap();
    assert_eq!(resp_l20.status(), StatusCode::BAD_REQUEST);

    // 2. Multiclass total 20 cap rejected (Barbarian 19, Fighter 1 -> total 20)
    sqlx::query!(
        "UPDATE character_classes SET level = 19 WHERE character_id = $1 AND class_id = 106",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 107, 1, false)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req_multi20 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/107/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp_multi20 = app.router.clone().oneshot(req_multi20).await.unwrap();
    assert_eq!(resp_multi20.status(), StatusCode::BAD_REQUEST);

    // 3. Level up on unowned class returns 404
    let req_unowned = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/999/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp_unowned = app.router.oneshot(req_unowned).await.unwrap();
    assert_eq!(resp_unowned.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_subclass_handling(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "sc_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "SubclassHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_SC', 'Src Subclass') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (108, 'Fighter', $1, 10), (109, 'Wizard', $1, 6) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Subclasses: Champion (for Fighter, unlock 3), Abjurer (for Wizard, unlock 3)
    sqlx::query!(
        "INSERT INTO subclasses (id, name, short_name, class_id, source_id, unlock_level) VALUES 
         (201, 'Champion', 'Champion', 108, $1, 3),
         (202, 'Abjurer', 'Abjurer', 109, $1, 3) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Gate feature at level 3
    sqlx::query!(
        "INSERT INTO class_features (class_id, source_id, name, level, is_subclass_gate) VALUES (108, $1, 'Martial Archetype', 3, true)",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Start Fighter at level 2
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 108, 2, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. Level up 2 -> 3 without subclass: returns 200 with subclass_pending = true
    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/108/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);
    let body1: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp1.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    assert_eq!(body1["class"]["level_after"], 3);
    assert_eq!(body1["class"]["subclass_pending"], true);
    assert!(body1["class"]["subclass_id"].is_null());

    // 2. Level up with subclass from another class (Abjurer id=202 belongs to Wizard id=109) -> 404
    let req_wrong_sc = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/108/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "average", "subclass_id": 202 }).to_string(),
        ))
        .unwrap();

    let resp_wrong_sc = app.router.clone().oneshot(req_wrong_sc).await.unwrap();
    assert_eq!(resp_wrong_sc.status(), StatusCode::NOT_FOUND);

    // 3. Level up with valid subclass (Champion id=201): level 3 -> 4
    let req_valid_sc = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/108/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "average", "subclass_id": 201 }).to_string(),
        ))
        .unwrap();

    let resp_valid_sc = app.router.clone().oneshot(req_valid_sc).await.unwrap();
    assert_eq!(resp_valid_sc.status(), StatusCode::OK);
    let body_valid_sc: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp_valid_sc.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    assert_eq!(body_valid_sc["class"]["level_after"], 4);
    assert_eq!(body_valid_sc["class"]["subclass_pending"], false);
    assert_eq!(body_valid_sc["class"]["subclass_id"], 201);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_hit_dice_increment(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "hd_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "HdHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_HD', 'Src HD') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (110, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 110, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/110/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let body: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();

    let dice = body["hit_dice"]["dice"].as_array().unwrap();
    assert_eq!(dice.len(), 1);
    assert_eq!(dice[0]["die_size"], 10);
    assert_eq!(dice[0]["total"], 2);
    assert_eq!(dice[0]["expended"], 0);
    assert_eq!(dice[0]["remaining"], 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_level_up_other_user_character_returns_404(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_a, _token_a) = create_test_user(&app.pool, "user_a", TEST_JWT_SECRET).await;
    let (_user_b, token_b) = create_test_user(&app.pool, "user_b", TEST_JWT_SECRET).await;
    let char_a = create_test_character(&app.pool, user_a, "HeroA").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_OTHER', 'Src Other') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (111, 'Wizard', $1, 6) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 111, 1, true)",
        char_a
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/111/level-up", char_a))
        .header("Authorization", format!("Bearer {}", token_b))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
async fn print_json_examples_for_report(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "print_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PrintHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_PRINT', 'Src Print') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (301, 'Wizard', $1, 6), (302, 'Rogue', $1, 8), (303, 'Fighter', $1, 10) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. Average level-up (Wizard d6, CON 14 = +2)
    sqlx::query!(
        "UPDATE characters SET con = 14, max_hp = 8, current_hp = 8 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 301, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req_avg = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/301/level-up", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();
    let resp_avg = app.router.clone().oneshot(req_avg).await.unwrap();
    let body_avg: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp_avg.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    println!("=== JSON_EXAMPLE_AVERAGE ===");
    println!("{}", serde_json::to_string_pretty(&body_avg).unwrap());

    // 2. Roll level-up (Rogue d8, CON 12 = +1, roll 5)
    let char_rogue = create_test_character(&app.pool, user_id, "RoguePrint").await;
    sqlx::query!(
        "UPDATE characters SET con = 12, max_hp = 9, current_hp = 9 WHERE id = $1",
        char_rogue
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 302, 1, true)",
        char_rogue
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req_roll = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/302/level-up", char_rogue))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "hp_method": "roll", "hp_roll": 5 }).to_string(),
        ))
        .unwrap();
    let resp_roll = app.router.clone().oneshot(req_roll).await.unwrap();
    let body_roll: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp_roll.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    println!("=== JSON_EXAMPLE_ROLL ===");
    println!("{}", serde_json::to_string_pretty(&body_roll).unwrap());

    // 3. Level 3 without subclass (subclass_pending: true)
    let char_fighter = create_test_character(&app.pool, user_id, "FighterPrint").await;
    sqlx::query!(
        "UPDATE characters SET con = 14, max_hp = 20, current_hp = 20 WHERE id = $1",
        char_fighter
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 303, 2, true)",
        char_fighter
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO class_features (class_id, source_id, name, level, is_subclass_gate) VALUES (303, $1, 'Martial Archetype', 3, true)",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req_sc = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes/303/level-up", char_fighter))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "hp_method": "average" }).to_string()))
        .unwrap();
    let resp_sc = app.router.oneshot(req_sc).await.unwrap();
    let body_sc: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp_sc.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    println!("=== JSON_EXAMPLE_SUBCLASS_PENDING ===");
    println!("{}", serde_json::to_string_pretty(&body_sc).unwrap());
}
