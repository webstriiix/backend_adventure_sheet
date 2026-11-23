mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::{Value, json};
use tower::ServiceExt;

#[sqlx::test]
async fn test_short_rest_comprehensive(pool: sqlx::PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "wizard_user", TEST_JWT_SECRET).await;
    let cid = create_test_character(&pool, user_id, "WizardHero").await;

    // Seed class Wizard (hit_die = 6)
    let src_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('SRC_WIZ', 'Source Wiz') RETURNING id"
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let wizard_class_id = sqlx::query_scalar!(
        "INSERT INTO classes (name, source_id, hit_die) VALUES ('Wizard', $1, 6) RETURNING id",
        src_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 3, true)",
        cid,
        wizard_class_id
    )
    .execute(&pool)
    .await
    .unwrap();

    // 1. Wizard Level 3 CON 14 (modifier +2) max_hp 20, current_hp 5
    // Spends 2d6 with rolls [4, 3] -> healing = (4+2) + (3+2) = 11 -> current_hp becomes 16
    sqlx::query!(
        "UPDATE characters SET con = 14, max_hp = 20, current_hp = 5 WHERE id = $1",
        cid
    )
    .execute(&pool)
    .await
    .unwrap();

    let payload = json!({
        "healing": "rolls",
        "hit_dice": [
            { "die_size": 6, "count": 2, "rolls": [4, 3] }
        ]
    });

    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid}/short-rest"))
        .header("authorization", bearer(&token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(val["healing"]["total"], 11);
    assert_eq!(val["character"]["current_hp"], 16);
    assert_eq!(val["hit_dice"]["dice"][0]["remaining"], 1);
    assert_eq!(val["hit_dice"]["dice"][0]["expended"], 2);

    // 2. CON 9 (modifier -1) with roll 1 -> heals (1 + (-1)).max(1) = 1 (XPHB: minimum of 1 Hit Point)
    let (user_low_con, token_low_con) =
        create_test_user(&pool, "low_con_user", TEST_JWT_SECRET).await;
    let cid_low_con = create_test_character(&pool, user_low_con, "LowConHero").await;
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        cid_low_con,
        wizard_class_id
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query!(
        "UPDATE characters SET con = 9, max_hp = 10, current_hp = 5 WHERE id = $1",
        cid_low_con
    )
    .execute(&pool)
    .await
    .unwrap();

    let payload = json!({
        "healing": "rolls",
        "hit_dice": [
            { "die_size": 6, "count": 1, "rolls": [1] }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid_low_con}/short-rest"))
        .header("authorization", bearer(&token_low_con))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["healing"]["total"], 1);
    assert_eq!(val["character"]["current_hp"], 6); // Healed 1 HP

    // 3. Mode none: hit dice reduced, HP not changed
    let (user_none, token_none) = create_test_user(&pool, "none_user", TEST_JWT_SECRET).await;
    let cid_none = create_test_character(&pool, user_none, "NoneHero").await;
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 2, true)",
        cid_none,
        wizard_class_id
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query!(
        "UPDATE characters SET con = 10, max_hp = 15, current_hp = 5 WHERE id = $1",
        cid_none
    )
    .execute(&pool)
    .await
    .unwrap();

    let payload = json!({
        "healing": "none",
        "hit_dice": [
            { "die_size": 6, "count": 1 }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid_none}/short-rest"))
        .header("authorization", bearer(&token_none))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["healing"]["total"], 0);
    assert_eq!(val["healing"]["dice"], json!([]));
    assert_eq!(val["character"]["current_hp"], 5);
    assert_eq!(val["hit_dice"]["dice"][0]["remaining"], 1);
    assert_eq!(val["hit_dice"]["dice"][0]["expended"], 1);

    // 4. Failed request does not mutate anything (state check before and after)
    let payload_fail = json!({
        "healing": "none",
        "hit_dice": [
            { "die_size": 6, "count": 99 } // exceeds remaining
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid_none}/short-rest"))
        .header("authorization", bearer(&token_none))
        .header("content-type", "application/json")
        .body(Body::from(payload_fail.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Verify state still has expended = 1, current_hp = 5
    let char_after = sqlx::query!("SELECT current_hp FROM characters WHERE id = $1", cid_none)
        .fetch_one(&pool)
        .await
        .unwrap();
    let expended_after = sqlx::query_scalar!(
        "SELECT expended FROM character_hit_dice WHERE character_id = $1 AND die_size = 6",
        cid_none
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(char_after.current_hp, 5);
    assert_eq!(expended_after, 1);

    // 5. A second rest must count already-expended dice: only 1 d6 remains of 2,
    //    so spending 2 more must fail even though total (2) >= 2.
    let payload_over_remaining = json!({
        "healing": "rolls",
        "hit_dice": [
            { "die_size": 6, "count": 2, "rolls": [5, 5] }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid_none}/short-rest"))
        .header("authorization", bearer(&token_none))
        .header("content-type", "application/json")
        .body(Body::from(payload_over_remaining.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Spending the last remaining die succeeds.
    let payload_last_die = json!({
        "healing": "rolls",
        "hit_dice": [
            { "die_size": 6, "count": 1, "rolls": [5] }
        ]
    });
    let req = Request::builder()
        .method("POST")
        .uri(format!("/characters/{cid_none}/short-rest"))
        .header("authorization", bearer(&token_none))
        .header("content-type", "application/json")
        .body(Body::from(payload_last_die.to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["hit_dice"]["dice"][0]["expended"], 2);
    assert_eq!(val["hit_dice"]["dice"][0]["remaining"], 0);
}
