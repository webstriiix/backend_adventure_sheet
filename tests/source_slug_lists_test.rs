//! Batch 9b: `source_slug` + `source_name` on the LIST responses of
//! `GET /classes`, `GET /spells` and `GET /items`.
//!
//! The same pair already exists on `GET /backgrounds`; these tests pin the
//! three endpoints this batch touches, plus the XPHB filter the CLI needs.

mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, seed_source};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

/// Insert a class row directly; `seed_class` only sets name/source/hit_die.
async fn insert_class(pool: &PgPool, name: &str, source_id: i32) {
    sqlx::query!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels)
        VALUES ($1, $2, 10, ARRAY[4, 8, 12, 16, 19]::integer[])
        "#,
        name,
        source_id
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_spell(pool: &PgPool, name: &str, source_id: i32, level: i32) {
    sqlx::query!(
        r#"
        INSERT INTO spells (name, source_id, level, school)
        VALUES ($1, $2, $3, 'evocation')
        "#,
        name,
        source_id,
        level
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_item(pool: &PgPool, name: &str, source_id: i32) {
    sqlx::query!(
        r#"
        INSERT INTO items (name, source_id)
        VALUES ($1, $2)
        "#,
        name,
        source_id
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn get_json(app: &TestApp, uri: &str) -> Value {
    let _ = TEST_JWT_SECRET;
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "GET {uri} failed");
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn find_by_name<'a>(body: &'a Value, name: &str) -> &'a Value {
    body.as_array()
        .expect("response is an array")
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("entry {name} missing from response"))
}

// ---------------------------------------------------------------------------
// GET /classes
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_classes_list_includes_source_slug_and_name(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_S9B", "Player's Handbook (2024)").await;
    let phb = seed_source(&app.pool, "PHB_S9B", "Player's Handbook").await;

    insert_class(&app.pool, "AlphaNine", xphb).await;
    insert_class(&app.pool, "BetaNine", phb).await;

    let body = get_json(&app, "/classes").await;

    let alpha = find_by_name(&body, "AlphaNine");
    assert_eq!(alpha["source_slug"], "XPHB_S9B");
    assert_eq!(alpha["source_name"], "Player's Handbook (2024)");
    // Additive change: the fields that already existed must survive.
    assert!(alpha["id"].is_number());
    assert_eq!(alpha["hit_die"], 10);

    let beta = find_by_name(&body, "BetaNine");
    assert_eq!(beta["source_slug"], "PHB_S9B");
    assert_eq!(beta["source_name"], "Player's Handbook");
    assert_eq!(beta["hit_die"], 10);
    let _ = (xphb, phb);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_classes_list_filter_by_xphb_slug(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_F9B", "Player's Handbook (2024)").await;
    let phb = seed_source(&app.pool, "PHB_F9B", "Player's Handbook").await;

    insert_class(&app.pool, "GammaNine", xphb).await;
    insert_class(&app.pool, "DeltaNine", phb).await;

    let body = get_json(&app, "/classes?source=XPHB_F9B").await;
    let rows = body.as_array().unwrap();

    assert_eq!(rows.len(), 1, "expected only the XPHB class, got {body}");
    assert_eq!(rows[0]["name"], "GammaNine");
    assert_eq!(rows[0]["source_slug"], "XPHB_F9B");
}

// ---------------------------------------------------------------------------
// GET /spells
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_spells_list_includes_source_slug_and_name(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_SP9B", "Player's Handbook (2024)").await;
    let scag = seed_source(&app.pool, "SCAG_SP9B", "Sword Coast Adventurer's Guide").await;

    insert_spell(&app.pool, "AlphaBolt", xphb, 0).await;
    insert_spell(&app.pool, "BetaBolt", scag, 1).await;

    let body = get_json(&app, "/spells").await;

    let alpha = find_by_name(&body, "AlphaBolt");
    assert_eq!(alpha["source_slug"], "XPHB_SP9B");
    assert_eq!(alpha["source_name"], "Player's Handbook (2024)");
    assert_eq!(alpha["source_id"], xphb);

    let beta = find_by_name(&body, "BetaBolt");
    assert_eq!(beta["source_slug"], "SCAG_SP9B");
    assert_eq!(beta["source_name"], "Sword Coast Adventurer's Guide");
    assert_eq!(beta["source_id"], scag);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_spells_list_filter_by_xphb_slug(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_SF9B", "Player's Handbook (2024)").await;
    let scag = seed_source(&app.pool, "SCAG_SF9B", "Sword Coast Adventurer's Guide").await;

    insert_spell(&app.pool, "GammaBolt", xphb, 0).await;
    insert_spell(&app.pool, "DeltaBolt", scag, 1).await;

    let body = get_json(&app, "/spells?source=XPHB_SF9B").await;
    let rows = body.as_array().unwrap();

    assert_eq!(rows.len(), 1, "expected only the XPHB spell, got {body}");
    assert_eq!(rows[0]["name"], "GammaBolt");
    assert_eq!(rows[0]["source_slug"], "XPHB_SF9B");
    assert_eq!(rows[0]["source_name"], "Player's Handbook (2024)");
}

// ---------------------------------------------------------------------------
// GET /items
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_items_list_includes_source_slug_and_name(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_IT9B", "Player's Handbook (2024)").await;
    let dmg = seed_source(&app.pool, "DMG_IT9B", "Dungeon Master's Guide").await;

    insert_item(&app.pool, "AlphaBlade", xphb).await;
    insert_item(&app.pool, "BetaBlade", dmg).await;

    let body = get_json(&app, "/items").await;

    let alpha = find_by_name(&body, "AlphaBlade");
    assert_eq!(alpha["source_slug"], "XPHB_IT9B");
    assert_eq!(alpha["source_name"], "Player's Handbook (2024)");
    assert_eq!(alpha["source_id"], xphb);

    let beta = find_by_name(&body, "BetaBlade");
    assert_eq!(beta["source_slug"], "DMG_IT9B");
    assert_eq!(beta["source_name"], "Dungeon Master's Guide");
    assert_eq!(beta["source_id"], dmg);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_items_list_filter_by_xphb_slug(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_IF9B", "Player's Handbook (2024)").await;
    let dmg = seed_source(&app.pool, "DMG_IF9B", "Dungeon Master's Guide").await;

    insert_item(&app.pool, "GammaShield", xphb).await;
    insert_item(&app.pool, "DeltaShield", dmg).await;

    let body = get_json(&app, "/items?source=XPHB_IF9B").await;
    let rows = body.as_array().unwrap();

    assert_eq!(rows.len(), 1, "expected only the XPHB item, got {body}");
    assert_eq!(rows[0]["name"], "GammaShield");
    assert_eq!(rows[0]["source_slug"], "XPHB_IF9B");
    assert_eq!(rows[0]["source_name"], "Player's Handbook (2024)");
}

// ---------------------------------------------------------------------------
// GET /classes/{name}/{source} must stay consistent with the list response
// ---------------------------------------------------------------------------

#[sqlx::test(migrations = "./migrations")]
async fn test_class_detail_source_fields_match_list(pool: PgPool) {
    let app = TestApp::new(pool);

    let xphb = seed_source(&app.pool, "XPHB_BOTH9B", "Player's Handbook (2024)").await;
    insert_class(&app.pool, "EpsilonNine", xphb).await;

    let list = get_json(&app, "/classes").await;
    let from_list = find_by_name(&list, "EpsilonNine");

    let detail = get_json(&app, "/classes/EpsilonNine/XPHB_BOTH9B").await;
    let from_detail = &detail["class"];

    assert_eq!(from_list["source_slug"], from_detail["source_slug"]);
    assert_eq!(from_list["source_name"], from_detail["source_name"]);
    assert_eq!(from_detail["source_slug"], "XPHB_BOTH9B");
    assert_eq!(from_detail["source_name"], "Player's Handbook (2024)");
}
