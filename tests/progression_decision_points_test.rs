mod common;

use adventure_sheets::importers::feature_grants::seed_feature_grants;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrations = "./migrations")]
async fn preview_progression_returns_multiclass_feature_grants(pool: PgPool) {
    seed_feature_grants(&pool)
        .await
        .expect("seed feature grants");
    let app = common::TestApp::new(pool);

    let body = json!({
        "classes": [
            { "class_name": "Wizard", "source_slug": "XPHB", "level": 5 },
            { "class_name": "Tactician", "source_slug": "TacticianR20", "level": 3, "subclass_short_name": "Scholar" }
        ]
    });

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/progression/preview")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["total_level"], 8);
    let points = json["decision_points"].as_array().unwrap();

    let find_point = |grant_key: &str| {
        points
            .iter()
            .find(|p| p["grant_key"].as_str() == Some(grant_key))
            .unwrap_or_else(|| panic!("missing decision point for {}", grant_key))
    };

    assert_eq!(
        find_point("class:xphb:wizard:scholar:2:expertise")["status"],
        "pending"
    );
    assert_eq!(
        find_point("class:xphb:wizard:asi:4:asi")["status"],
        "pending"
    );
    assert_eq!(
        find_point("class:xphb:wizard:epic_boon:19:epic_boon")["status"],
        "locked"
    );
    assert_eq!(
        find_point("class:tacticianr20:tactician:polyglot:1:language")["status"],
        "pending"
    );
    assert_eq!(
        find_point("class:tacticianr20:tactician:expertise:3:expertise")["status"],
        "pending"
    );
    assert_eq!(
        find_point("class:tacticianr20:tactician:expertise:10:expertise")["status"],
        "locked"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn get_progression_includes_multiclass_and_tracks_grant_key_completion(pool: PgPool) {
    seed_feature_grants(&pool)
        .await
        .expect("seed feature grants");

    let xphb_id = common::seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let tac_id = common::seed_source(&pool, "TacticianR20", "Tactician R20").await;
    let wiz_id = common::seed_class(&pool, "Wizard", xphb_id).await;
    let tac_cls_id = common::seed_class(&pool, "Tactician", tac_id).await;

    let (user_id, token) =
        common::create_test_user(&pool, "progmulti@example.com", common::TEST_JWT_SECRET).await;
    let char_id = common::create_test_character(&pool, user_id, "Multiclass Tester").await;

    common::assign_class(&pool, char_id, wiz_id, 2, true).await;
    common::assign_class(&pool, char_id, tac_cls_id, 3, false).await;

    // Mark Wizard Scholar L2 expertise as filled via grant_key
    sqlx::query(
        "INSERT INTO character_proficiencies (character_id, category, name, proficiency_type, grant_key) VALUES ($1, 'skill', 'arcana', 'expertise', 'class:xphb:wizard:scholar:2:expertise')",
    )
    .bind(char_id)
    .execute(&pool)
    .await
    .unwrap();

    let app = common::TestApp::new(pool);
    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/progression", char_id))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(json["total_level"], 5);
    let points = json["decision_points"].as_array().unwrap();

    let scholar = points
        .iter()
        .find(|p| p["grant_key"].as_str() == Some("class:xphb:wizard:scholar:2:expertise"))
        .expect("Wizard Scholar L2 decision point");
    assert_eq!(scholar["status"], "complete");
    assert_eq!(scholar["current_choices"].as_array().unwrap().len(), 1);

    let polyglot = points
        .iter()
        .find(|p| {
            p["grant_key"].as_str() == Some("class:tacticianr20:tactician:polyglot:1:language")
        })
        .expect("Tactician Polyglot L1 decision point");
    assert_eq!(polyglot["status"], "pending");
    assert_eq!(polyglot["class_name"], "Tactician");
}

#[sqlx::test(migrations = "./migrations")]
async fn multiclass_asi_choice_accepts_secondary_class_asi_level(pool: PgPool) {
    let xphb_id = common::seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;

    // Primary class has NO level 4 ASI; secondary class HAS level 4 ASI.
    let primary_id = common::seed_class(&pool, "PrimaryNoAsi", xphb_id).await;
    sqlx::query("UPDATE classes SET asi_levels = ARRAY[8]::integer[] WHERE id = $1")
        .bind(primary_id)
        .execute(&pool)
        .await
        .unwrap();
    let secondary_id = common::seed_class(&pool, "SecondaryWithAsi", xphb_id).await;

    let (user_id, token) = common::create_test_user(&pool, "mc_asi", common::TEST_JWT_SECRET).await;
    let char_id = common::create_test_character(&pool, user_id, "MC ASI").await;
    common::assign_class(&pool, char_id, primary_id, 1, true).await;
    common::assign_class(&pool, char_id, secondary_id, 4, false).await;

    let app = common::TestApp::new(pool);
    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/characters/{}/asi-choice", char_id))
                .header("authorization", common::bearer(&token))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "bump_int": 2,
                        "source_type": "level",
                        "gained_at_level": 4
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["int"], 12);
}
