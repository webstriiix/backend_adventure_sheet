mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::{Value, json};
use tower::ServiceExt;

#[sqlx::test]
async fn test_get_hit_dice_endpoint(pool: sqlx::PgPool) {
    let app = TestApp::new(pool.clone());

    // 1. Create User A and User B
    let (user_a_id, token_a) = create_test_user(&pool, "user_a", TEST_JWT_SECRET).await;
    let (_user_b_id, token_b) = create_test_user(&pool, "user_b", TEST_JWT_SECRET).await;

    // 2. Classless character
    let cid_classless = create_test_character(&pool, user_a_id, "Classless Hero").await;

    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{cid_classless}/hit-dice"))
        .header("authorization", bearer(&token_a))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    // Default con is 10 -> modifier (10 - 10).div_euclid(2) = 0
    assert_eq!(val["con_modifier"], 0);
    assert_eq!(val["dice"], json!([]));

    // 3. User B accessing User A character returns 404
    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{cid_classless}/hit-dice"))
        .header("authorization", bearer(&token_b))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // 4. Create Wizard Level 3 (d6) with CON 14 (modifier +2)
    let cid_wizard = create_test_character(&pool, user_a_id, "Wizard Hero").await;
    sqlx::query!("UPDATE characters SET con = 14 WHERE id = $1", cid_wizard)
        .execute(&pool)
        .await
        .unwrap();

    // Insert source and class wizard (hit_die = 6)
    let src_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('TEST_SRC', 'Test Source') RETURNING id"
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
        cid_wizard,
        wizard_class_id
    )
    .execute(&pool)
    .await
    .unwrap();

    // Verify GET /characters/{id}/hit-dice returns [{die_size: 6, total: 3, expended: 0, remaining: 3}]
    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{cid_wizard}/hit-dice"))
        .header("authorization", bearer(&token_a))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["con_modifier"], 2);
    assert_eq!(
        val["dice"],
        json!([
            { "die_size": 6, "total": 3, "expended": 0, "remaining": 3 }
        ])
    );

    // 5. Multiclass: add Fighter Level 2 (d10) and Rogue Level 1 (d8)
    let fighter_class_id = sqlx::query_scalar!(
        "INSERT INTO classes (name, source_id, hit_die) VALUES ('Fighter', $1, 10) RETURNING id",
        src_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let rogue_class_id = sqlx::query_scalar!(
        "INSERT INTO classes (name, source_id, hit_die) VALUES ('Rogue', $1, 8) RETURNING id",
        src_id
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 2, false)",
        cid_wizard,
        fighter_class_id
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, false)",
        cid_wizard,
        rogue_class_id
    )
    .execute(&pool)
    .await
    .unwrap();

    // Simulate 1 d6 spent in character_hit_dice
    sqlx::query!(
        "INSERT INTO character_hit_dice (character_id, die_size, expended) VALUES ($1, 6, 1)",
        cid_wizard
    )
    .execute(&pool)
    .await
    .unwrap();

    let req = Request::builder()
        .method("GET")
        .uri(format!("/characters/{cid_wizard}/hit-dice"))
        .header("authorization", bearer(&token_a))
        .body(Body::empty())
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let val: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(val["con_modifier"], 2);
    // dice must be sorted ascending by die_size: 6, 8, 10
    assert_eq!(
        val["dice"],
        json!([
            { "die_size": 6, "total": 3, "expended": 1, "remaining": 2 },
            { "die_size": 8, "total": 1, "expended": 0, "remaining": 1 },
            { "die_size": 10, "total": 2, "expended": 0, "remaining": 2 }
        ])
    );
}
