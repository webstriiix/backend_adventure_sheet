mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrations = "./migrations")]
async fn test_update_character_hp_limits(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "hp_user", TEST_JWT_SECRET).await;
    let cid = create_test_character(&app.pool, user_id, "HpHero").await;

    let base_payload = json!({
        "name": "HpHero",
        "experience_pts": 0,
        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
        "max_hp": 20,
        "current_hp": 15,
        "temp_hp": 0
    });

    // 1. max_hp < 1 -> 400 Bad Request
    let mut payload = base_payload.clone();
    payload["max_hp"] = json!(0);
    let req = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{cid}"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 2. temp_hp < 0 -> 400 Bad Request
    let mut payload = base_payload.clone();
    payload["temp_hp"] = json!(-1);
    let req = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{cid}"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // 3. current_hp > max_hp -> clamped to max_hp
    let mut payload = base_payload.clone();
    payload["max_hp"] = json!(20);
    payload["current_hp"] = json!(35);
    let req = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{cid}"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(val["current_hp"], 20);

    // 4. current_hp negative -> clamped to 0
    let mut payload = base_payload.clone();
    payload["max_hp"] = json!(20);
    payload["current_hp"] = json!(-5);
    let req = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{cid}"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(val["current_hp"], 0);

    // 5. Normal path
    let mut payload = base_payload.clone();
    payload["max_hp"] = json!(25);
    payload["current_hp"] = json!(18);
    payload["temp_hp"] = json!(5);
    let req = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{cid}"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body_bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(val["max_hp"], 25);
    assert_eq!(val["current_hp"], 18);
    assert_eq!(val["temp_hp"], 5);

    // 6. Ability score validation on PUT (1..=30)
    for (stat, bad_score) in [
        ("str", 0),
        ("str", 31),
        ("str", 999),
        ("dex", -5),
        ("con", 0),
        ("int", 31),
        ("wis", 0),
        ("cha", 99),
    ] {
        let mut payload = base_payload.clone();
        payload[stat] = json!(bad_score);
        let req = Request::builder()
            .method("PUT")
            .uri(format!("/characters/{cid}"))
            .header("authorization", bearer(&token))
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        let resp = app.router.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "stat {} with score {} should be rejected with 400",
            stat,
            bad_score
        );
        let body_bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(val["error"], format!("{stat} must be between 1 and 30"));
    }
}
