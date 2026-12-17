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
async fn put_and_get_weapon_masteries_roundtrip_and_completes_progression(pool: PgPool) {
    seed_feature_grants(&pool)
        .await
        .expect("seed feature grants");

    let tac_id = common::seed_source(&pool, "TacticianR20", "Tactician R20").await;
    let tac_cls_id = common::seed_class(&pool, "Tactician", tac_id).await;

    let (user_id, token) =
        common::create_test_user(&pool, "wm_tester@example.com", common::TEST_JWT_SECRET).await;
    let char_id = common::create_test_character(&pool, user_id, "WM Tester").await;
    common::assign_class(&pool, char_id, tac_cls_id, 1, true).await;

    let app = common::TestApp::new(pool);

    let put_body = json!({
        "masteries": [
            {
                "mastery_name": "Dagger (Nick)",
                "source_level": 1,
                "grant_key": "class:tacticianr20:tactician:weapon_mastery:1:weapon_mastery"
            },
            {
                "mastery_name": "Shortsword (Vex)",
                "source_level": 1,
                "grant_key": "class:tacticianr20:tactician:weapon_mastery:1:weapon_mastery"
            }
        ]
    });

    let put_res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/characters/{}/weapon-masteries", char_id))
                .header("authorization", format!("Bearer {}", token))
                .header("content-type", "application/json")
                .body(Body::from(put_body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(put_res.status(), StatusCode::OK);
    let put_bytes = put_res.into_body().collect().await.unwrap().to_bytes();
    let saved: Value = serde_json::from_slice(&put_bytes).unwrap();
    assert_eq!(saved.as_array().unwrap().len(), 2);

    let get_res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}/weapon-masteries", char_id))
                .header("authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(get_res.status(), StatusCode::OK);
    let get_bytes = get_res.into_body().collect().await.unwrap().to_bytes();
    let listed: Value = serde_json::from_slice(&get_bytes).unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 2);
    assert_eq!(listed[0]["mastery_name"], "Dagger (Nick)");
    assert_eq!(listed[1]["mastery_name"], "Shortsword (Vex)");

    let prog_res = app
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

    assert_eq!(prog_res.status(), StatusCode::OK);
    let prog_bytes = prog_res.into_body().collect().await.unwrap().to_bytes();
    let prog: Value = serde_json::from_slice(&prog_bytes).unwrap();
    let wm_point = prog["decision_points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| {
            p["grant_key"].as_str()
                == Some("class:tacticianr20:tactician:weapon_mastery:1:weapon_mastery")
        })
        .expect("weapon_mastery decision point");
    assert_eq!(wm_point["status"], "complete");
    assert_eq!(wm_point["current_choices"].as_array().unwrap().len(), 2);
}
