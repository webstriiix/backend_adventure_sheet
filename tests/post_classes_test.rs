use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_character, create_test_user};

#[sqlx::test(migrations = "./migrations")]
async fn test_post_classes_returns_409_on_duplicate_and_400_when_total_level_exceeds_20(
    pool: PgPool,
) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "hero_multi", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "MultiHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('TEST_MULTI', 'Test Multi Source') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die) VALUES (1, 'Fighter', $1, 10), (2, 'Wizard', $1, 6) ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Assign primary class Fighter level 1
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 1, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Adding Fighter again should return 409 Conflict
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 1 }).to_string()))
        .unwrap();

    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "Duplicate class must return 409 Conflict"
    );

    // Now set Fighter level to 20
    sqlx::query!(
        "UPDATE character_classes SET level = 20 WHERE character_id = $1 AND class_id = 1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Adding Wizard (level 1) would bring total level to 21 -> must return 400 Bad Request
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 2 }).to_string()))
        .unwrap();

    let resp2 = app.router.oneshot(req2).await.unwrap();
    assert_eq!(
        resp2.status(),
        StatusCode::BAD_REQUEST,
        "Adding class that exceeds total level 20 must return 400 Bad Request"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_adding_class_with_proficiencies_gained_multiclass_requirements_returns_200(
    pool: PgPool,
) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "barb_hero", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "BarbHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_MC', 'Player Handbook 2024') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Primary class: Rogue (dex 14)
    sqlx::query!(
        "UPDATE characters SET str = 14, dex = 14, con = 12, int = 10, wis = 10, cha = 10 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, multiclass_requirements) VALUES (10, 'Rogue', $1, 8, '{}') ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Barbarian XPHB: multiclass_requirements contains only proficienciesGained, primary_ability_groups is [["str"]]
    let barb_mc_json = json!({
        "proficienciesGained": {"armor": ["shield"], "weapons": ["martial"]}
    });
    let barb_pa_json = json!([["str"]]);
    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, multiclass_requirements, primary_ability_groups) VALUES (20, 'Barbarian', $1, 12, $2, $3) ON CONFLICT (id) DO NOTHING",
        source_id,
        barb_mc_json,
        barb_pa_json
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 10, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 20 }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "Adding Barbarian with proficienciesGained multiclass_requirements and STR 14 should return 200"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_prerequisites_fighter_or_condition(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "fighter_user", TEST_JWT_SECRET).await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_F', 'XPHB Fighter') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Fighter class with primary_ability_groups = [["str"], ["dex"]]
    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, primary_ability_groups) VALUES 
         (30, 'Cleric', $1, 8, '[]'),
         (31, 'Fighter', $1, 10, '[[\"str\"], [\"dex\"]]') ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. STR 13, DEX 10 -> passes
    let c1 = create_test_character(&app.pool, user_id, "FighterHero1").await;
    sqlx::query!("UPDATE characters SET str = 13, dex = 10 WHERE id = $1", c1)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 30, 1, true)", c1).execute(&app.pool).await.unwrap();

    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c1))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 31 }).to_string()))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);

    // 2. STR 10, DEX 13 -> passes
    let c2 = create_test_character(&app.pool, user_id, "FighterHero2").await;
    sqlx::query!("UPDATE characters SET str = 10, dex = 13 WHERE id = $1", c2)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 30, 1, true)", c2).execute(&app.pool).await.unwrap();

    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c2))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 31 }).to_string()))
        .unwrap();
    let resp2 = app.router.clone().oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);

    // 3. STR 12, DEX 12 -> fails with 400
    let c3 = create_test_character(&app.pool, user_id, "FighterHero3").await;
    sqlx::query!("UPDATE characters SET str = 12, dex = 12 WHERE id = $1", c3)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 30, 1, true)", c3).execute(&app.pool).await.unwrap();

    let req3 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c3))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 31 }).to_string()))
        .unwrap();
    let resp3 = app.router.oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::BAD_REQUEST);
    let bytes = axum::body::to_bytes(resp3.into_body(), usize::MAX)
        .await
        .unwrap();
    let err_body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    println!("=== FIGHTER_400_MESSAGE ===");
    println!("{}", err_body["error"].as_str().unwrap());
    assert_eq!(
        err_body["error"],
        "Fighter requires Strength 13 or Dexterity 13"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_prerequisites_fighter_phb_or_shape(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "fighter_phb", TEST_JWT_SECRET).await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('PHB_F', 'Player Handbook 2014') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Exact JSON shape stored for Fighter (PHB) in the dev database:
    // one object inside "or" holding two keys.
    let fighter_phb_json = json!({
        "requirements": {"or": [{"dex": 13, "str": 13}]},
        "proficienciesGained": {"armor": ["light", "medium", "shield"], "weapons": ["simple", "martial"]}
    });

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, multiclass_requirements) VALUES
         (80, 'Cleric', $1, 8, '{}'),
         (81, 'Fighter', $1, 10, $2) ON CONFLICT (id) DO NOTHING",
        source_id,
        fighter_phb_json
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. STR 13, DEX 10 -> passes (Strength 13 satisfies the requirement)
    let c1 = create_test_character(&app.pool, user_id, "PhbFighter1").await;
    sqlx::query!("UPDATE characters SET str = 13, dex = 10 WHERE id = $1", c1)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 80, 1, true)",
        c1
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c1))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 81 }).to_string()))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);

    // 2. STR 10, DEX 13 -> passes (Dexterity 13 satisfies the requirement)
    let c2 = create_test_character(&app.pool, user_id, "PhbFighter2").await;
    sqlx::query!("UPDATE characters SET str = 10, dex = 13 WHERE id = $1", c2)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 80, 1, true)",
        c2
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c2))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 81 }).to_string()))
        .unwrap();
    let resp2 = app.router.clone().oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);

    // 3. STR 12, DEX 12 -> rejected 400
    let c3 = create_test_character(&app.pool, user_id, "PhbFighter3").await;
    sqlx::query!("UPDATE characters SET str = 12, dex = 12 WHERE id = $1", c3)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 80, 1, true)",
        c3
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let req3 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c3))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 81 }).to_string()))
        .unwrap();
    let resp3 = app.router.oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::BAD_REQUEST);
    let bytes = axum::body::to_bytes(resp3.into_body(), usize::MAX)
        .await
        .unwrap();
    let err_body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    println!("=== FIGHTER_PHB_400_MESSAGE ===");
    println!("{}", err_body["error"].as_str().unwrap());
    assert_eq!(
        err_body["error"],
        "Fighter requires Strength 13 or Dexterity 13"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_prerequisites_monk_and_condition(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "monk_user", TEST_JWT_SECRET).await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_M', 'XPHB Monk') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Monk class with primary_ability_groups = [["dex", "wis"]]
    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, primary_ability_groups) VALUES 
         (40, 'Rogue', $1, 8, '[[\"dex\"]]'),
         (41, 'Monk', $1, 8, '[[\"dex\", \"wis\"]]') ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. DEX 13, WIS 12 -> fails with 400
    let c1 = create_test_character(&app.pool, user_id, "MonkHero1").await;
    sqlx::query!("UPDATE characters SET dex = 13, wis = 12 WHERE id = $1", c1)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 40, 1, true)", c1).execute(&app.pool).await.unwrap();

    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c1))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 41 }).to_string()))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::BAD_REQUEST);
    let bytes1 = axum::body::to_bytes(resp1.into_body(), usize::MAX)
        .await
        .unwrap();
    let err_body1: serde_json::Value = serde_json::from_slice(&bytes1).unwrap();
    println!("=== MONK_400_MESSAGE ===");
    println!("{}", err_body1["error"].as_str().unwrap());
    assert_eq!(
        err_body1["error"],
        "Monk requires Dexterity 13 and Wisdom 13"
    );

    // 2. DEX 13, WIS 13 -> passes with 200
    let c2 = create_test_character(&app.pool, user_id, "MonkHero2").await;
    sqlx::query!("UPDATE characters SET dex = 13, wis = 13 WHERE id = $1", c2)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 40, 1, true)", c2).execute(&app.pool).await.unwrap();

    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", c2))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 41 }).to_string()))
        .unwrap();
    let resp2 = app.router.oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_prerequisites_existing_class_failed(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "wiz_multi", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "WizFailHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_W', 'XPHB Wizard') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, primary_ability_groups) VALUES 
         (50, 'Wizard', $1, 6, '[[\"int\"]]'),
         (51, 'Fighter', $1, 10, '[[\"str\"], [\"dex\"]]') ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // INT 12 (fails Wizard prereq), STR 14 (meets Fighter prereq)
    sqlx::query!(
        "UPDATE characters SET int = 12, str = 14, dex = 10 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 50, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Adding Fighter should fail because existing class Wizard requires Intelligence 13
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 51 }).to_string()))
        .unwrap();

    let resp = app.router.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let err_body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(err_body["error"], "Wizard requires Intelligence 13");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_ignore_prerequisites_flag(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "dm_bypass", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "DMBypassHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_BP', 'XPHB Bypass') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO classes (id, name, source_id, hit_die, primary_ability_groups) VALUES 
         (60, 'Wizard', $1, 6, '[[\"int\"]]'),
         (61, 'Paladin', $1, 10, '[[\"str\", \"cha\"]]') ON CONFLICT (id) DO NOTHING",
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // All stats 10 (fails everything)
    sqlx::query!(
        "UPDATE characters SET str = 10, dex = 10, con = 10, int = 10, wis = 10, cha = 10 WHERE id = $1",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 60, 1, true)",
        char_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // 1. Without flag: rejected 400
    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 61 }).to_string()))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::BAD_REQUEST);

    // 2. With ignore_prerequisites: true -> passes with 200
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "class_id": 61, "ignore_prerequisites": true }).to_string(),
        ))
        .unwrap();
    let resp2 = app.router.clone().oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::OK);

    // 3. Duplicate still rejected 409 even with ignore_prerequisites
    let req3 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({ "class_id": 61, "ignore_prerequisites": true }).to_string(),
        ))
        .unwrap();
    let resp3 = app.router.clone().oneshot(req3).await.unwrap();
    assert_eq!(resp3.status(), StatusCode::CONFLICT);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_multiclass_class_without_prerequisites_or_unknown_shapes(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "unknown_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "UnknownHero").await;

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_UNK', 'Src Unknown') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // 70: primary_ability_groups null, multiclass_requirements null
    // 71: unknown JSON shape (does not cause 500)
    // 72: legacy {"requirements": {"str": 13}}
    sqlx::query!(
        r#"
        INSERT INTO classes (id, name, source_id, hit_die, multiclass_requirements, primary_ability_groups) VALUES 
         (70, 'Mystic', $1, 8, NULL, NULL),
         (71, 'CorruptDataClass', $1, 8, '{"random": true, "list": [1, 2]}', NULL),
         (72, 'LegacyBarbarian', $1, 12, '{"requirements": {"str": 13}}', NULL)
        ON CONFLICT (id) DO NOTHING
        "#,
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Stats: str 10
    sqlx::query!("UPDATE characters SET str = 10 WHERE id = $1", char_id)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query!("INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, 70, 1, true)", char_id).execute(&app.pool).await.unwrap();

    // CorruptDataClass has unknown shape -> does not 500, warning logged, passes 200
    let req1 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 71 }).to_string()))
        .unwrap();
    let resp1 = app.router.clone().oneshot(req1).await.unwrap();
    assert_eq!(resp1.status(), StatusCode::OK);

    // LegacyBarbarian: requires str 13, character has 10 -> rejected 400
    let req2 = Request::builder()
        .method("POST")
        .uri(format!("/characters/{}/classes", char_id))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "class_id": 72 }).to_string()))
        .unwrap();
    let resp2 = app.router.oneshot(req2).await.unwrap();
    assert_eq!(resp2.status(), StatusCode::BAD_REQUEST);
}
