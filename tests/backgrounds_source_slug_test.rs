mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::TestApp;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

/// Seed two backgrounds from different sources and return their ids.
async fn seed_two_backgrounds(pool: &PgPool) -> (i32, i32) {
    let src_xphb = sqlx::query_scalar!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ('XPHB', 'Player Handbook (2024)', false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#
    )
    .fetch_one(pool)
    .await
    .expect("insert XPHB source");

    let src_phb = sqlx::query_scalar!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ('PHB', 'Player Handbook (2014)', false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#
    )
    .fetch_one(pool)
    .await
    .expect("insert PHB source");

    let xphb_bg = sqlx::query_scalar!(
        r#"
        INSERT INTO backgrounds (name, source_id, entries, language_proficiencies)
        VALUES ('Soldier', $1, '["XPHB Soldier"]'::jsonb, '[{"anyStandard": 2}]'::jsonb)
        ON CONFLICT (name, source_id) DO UPDATE SET entries = EXCLUDED.entries
        RETURNING id
        "#,
        src_xphb
    )
    .fetch_one(pool)
    .await
    .expect("insert Soldier XPHB");

    let phb_bg = sqlx::query_scalar!(
        r#"
        INSERT INTO backgrounds (name, source_id, entries)
        VALUES ('Acolyte', $1, '["PHB Acolyte"]'::jsonb)
        ON CONFLICT (name, source_id) DO UPDATE SET entries = EXCLUDED.entries
        RETURNING id
        "#,
        src_phb
    )
    .fetch_one(pool)
    .await
    .expect("insert Acolyte PHB");

    (xphb_bg, phb_bg)
}

/// GET /backgrounds returns source_slug and source_name for every row.
#[sqlx::test(migrations = "./migrations")]
async fn test_list_backgrounds_returns_source_slug_and_name(pool: PgPool) {
    let app = TestApp::new(pool);
    let (xphb_bg, phb_bg) = seed_two_backgrounds(&app.pool).await;

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/backgrounds")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    assert_eq!(res.status(), StatusCode::OK);
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let list: Vec<Value> = serde_json::from_slice(&body).expect("json list");

    assert!(list.len() >= 2, "expected both seeded backgrounds");

    let find = |id: i32| {
        list.iter()
            .find(|b| b["id"].as_i64() == Some(id as i64))
            .expect("row")
    };

    let soldier = find(xphb_bg);
    assert_eq!(soldier["source_slug"], "XPHB");
    assert_eq!(soldier["source_name"], "Player Handbook (2024)");
    assert_eq!(soldier["source_id"], 1, "source_id must stay populated");

    let acolyte = find(phb_bg);
    assert_eq!(acolyte["source_slug"], "PHB");
    assert_eq!(acolyte["source_name"], "Player Handbook (2014)");
    assert_eq!(acolyte["source_id"], 2, "source_id must stay populated");
}

/// The source filter still works with the added columns.
#[sqlx::test(migrations = "./migrations")]
async fn test_list_backgrounds_source_filter_still_works(pool: PgPool) {
    let app = TestApp::new(pool);
    seed_two_backgrounds(&app.pool).await;

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/backgrounds?source=XPHB")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    assert_eq!(res.status(), StatusCode::OK);
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let list: Vec<Value> = serde_json::from_slice(&body).expect("json list");

    assert!(!list.is_empty(), "XPHB filter must return the Soldier row");
    for b in &list {
        assert_eq!(b["source_slug"], "XPHB");
    }
    assert!(
        list.iter().all(|b| b["source_slug"] != "PHB"),
        "PHB rows must be filtered out"
    );
}

/// MUTATION CHECK: if the JOIN is broken (e.g. the handler selects no slug),
/// the slug fields disappear from the response and this test fails.
/// Run with the mutation applied (see report) to see it fail, then restore.
#[sqlx::test(migrations = "./migrations")]
async fn test_mutation_detects_missing_join(pool: PgPool) {
    let app = TestApp::new(pool);
    let (xphb_bg, _) = seed_two_backgrounds(&app.pool).await;

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/backgrounds")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request");
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let list: Vec<Value> = serde_json::from_slice(&body).expect("json list");

    let soldier = list
        .iter()
        .find(|b| b["id"].as_i64() == Some(xphb_bg as i64))
        .expect("row");
    assert!(
        soldier.get("source_slug").is_some(),
        "MUTATION GUARD: source_slug missing — the sources JOIN was broken"
    );
    assert!(
        soldier.get("source_name").is_some(),
        "MUTATION GUARD: source_name missing — the sources JOIN was broken"
    );
}
