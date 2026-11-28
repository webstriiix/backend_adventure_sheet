use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

mod common;
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, create_test_character, create_test_user,
    seed_caster_class, seed_source,
};

/// Warlock (XPHB) class table, copied from the dev database.
/// Columns: [Invocations, Cantrips, Prepared Spells, Spell Slots, Slot Level].
fn warlock_class_table() -> Value {
    json!([{
        "rows": [
            [1, 2, 2, 1, 1],
            [3, 2, 3, 2, 1],
            [3, 2, 4, 2, 2],
            [3, 3, 5, 2, 2],
            [5, 3, 6, 2, 3],
            [5, 3, 7, 2, 3],
            [6, 3, 8, 2, 4],
            [6, 3, 9, 2, 4],
            [7, 3, 10, 2, 5],
            [7, 4, 10, 2, 5],
            [7, 4, 11, 3, 5],
            [8, 4, 11, 3, 5],
            [8, 4, 12, 3, 5],
            [8, 4, 12, 3, 5],
            [9, 4, 13, 3, 5],
            [9, 4, 13, 3, 5],
            [9, 4, 14, 4, 5],
            [10, 4, 14, 4, 5],
            [10, 4, 15, 4, 5],
            [10, 4, 15, 4, 5]
        ],
        "colLabels": ["Invocations", "Cantrips", "Prepared Spells", "Spell Slots", "Slot Level"]
    }])
}

async fn patch_pact(
    app: &TestApp,
    token: &str,
    character_id: &uuid::Uuid,
    expended: i32,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("PATCH")
        .uri(format!(
            "/characters/{}/spellcasting/pact-slots",
            character_id
        ))
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .body(Body::from(json!({ "expended": expended }).to_string()))
        .unwrap();
    let resp = app.router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_pact_slots_at_the_limit(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pact_ok", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PactOk").await;

    let source_id = seed_source(&app.pool, "XPHB_PACT_OK", "XPHB Pact Ok").await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "PactOkWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    // Warlock level 3 has 2 Pact Magic slots of slot level 2.
    assign_class(&app.pool, char_id, warlock_id, 3, true).await;

    let (status, body) = patch_pact(&app, &token, &char_id, 2).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["table"], "none");
    assert_eq!(body["pact_magic"]["class_id"], warlock_id);
    assert_eq!(body["pact_magic"]["slot_level"], 2);
    assert_eq!(body["pact_magic"]["max"], 2);
    assert_eq!(body["pact_magic"]["expended"], 2);
    assert_eq!(body["pact_magic"]["remaining"], 0);

    // The value is persisted.
    let stored: i32 = sqlx::query_scalar!(
        "SELECT expended FROM character_pact_slots WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored, 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_pact_slots_above_the_limit_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pact_over", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PactOver").await;

    let source_id = seed_source(&app.pool, "XPHB_PACT_OVER", "XPHB Pact Over").await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "PactOverWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_id, warlock_id, 3, true).await;

    // 3 exceeds the maximum of 2.
    let (status, _body) = patch_pact(&app, &token, &char_id, 3).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Nothing was written.
    let rows: i64 = sqlx::query_scalar!(
        "SELECT count(*) FROM character_pact_slots WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_pact_slots_negative_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pact_neg", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PactNeg").await;

    let source_id = seed_source(&app.pool, "XPHB_PACT_NEG", "XPHB Pact Neg").await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "PactNegWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_id, warlock_id, 3, true).await;

    let (status, _body) = patch_pact(&app, &token, &char_id, -1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let rows: i64 = sqlx::query_scalar!(
        "SELECT count(*) FROM character_pact_slots WHERE character_id = $1",
        char_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_pact_slots_non_warlock_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "pact_nowiz", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&app.pool, user_id, "PactNoWiz").await;

    let source_id = seed_source(&app.pool, "XPHB_PACT_NW", "XPHB Pact NW").await;
    let wizard_id = seed_caster_class(
        &app.pool,
        "PactNoWizWizard",
        source_id,
        "full",
        json!([[2, 0, 0, 0, 0, 0, 0, 0, 0]]),
        json!([]),
    )
    .await;
    assign_class(&app.pool, char_id, wizard_id, 3, true).await;

    let (status, _body) = patch_pact(&app, &token, &char_id, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_pact_slots_other_user_character_returns_404(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_a, _token_a) = create_test_user(&app.pool, "pact_a", TEST_JWT_SECRET).await;
    let (_user_b, token_b) = create_test_user(&app.pool, "pact_b", TEST_JWT_SECRET).await;
    let char_a = create_test_character(&app.pool, user_a, "PactHeroA").await;

    let source_id = seed_source(&app.pool, "XPHB_PACT_OTHER", "XPHB Pact Other").await;
    let warlock_id = seed_caster_class(
        &app.pool,
        "PactOtherWarlock",
        source_id,
        "pact",
        Value::Null,
        warlock_class_table(),
    )
    .await;
    assign_class(&app.pool, char_a, warlock_id, 3, true).await;

    let (status, _body) = patch_pact(&app, &token_b, &char_a, 1).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
