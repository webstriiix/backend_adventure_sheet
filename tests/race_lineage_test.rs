mod common;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::TestApp;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn test_import_xphb_lineages() {
    let app = TestApp::new().await;

    // Insert XPHB source
    sqlx::query!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ('XPHB', 'Xanathar''s Guide to Everything (2024)', false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#
    )
    .fetch_one(&app.pool)
    .await
    .expect("insert XPHB source");

    let xphb_source_id = sqlx::query_scalar!("SELECT id FROM sources WHERE slug = 'XPHB'")
        .fetch_one(&app.pool)
        .await
        .expect("get XPHB source id");

    // Insert Elf race (use DO UPDATE so re-running the test doesn't fail on conflict)
    let elf_race_id = sqlx::query_scalar!(
        r#"
        INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries, trait_tags)
        VALUES ('Elf', $1, ARRAY['Medium'], '{"walk":30}'::jsonb, '[]'::jsonb, '[]'::jsonb, '{}'::text[])
        ON CONFLICT (name, source_id) DO UPDATE SET source_id = EXCLUDED.source_id
        RETURNING id
        "#,
        xphb_source_id
    )
    .fetch_one(&app.pool)
    .await
    .expect("insert/get Elf race");

    // Manually insert Elf lineages (simulating what the importer would do)
    // spell_data menggunakan format baru: string nama spell, bukan boolean
    let lineages = vec![
        (
            "Drow",
            "Darkvision, and you can cast faerie fire...",
            "Dancing Lights",
            "Faerie Fire",
            "Darkness",
        ),
        (
            "High Elf",
            "Darkvision, and you know one cantrip...",
            "Prestidigitation",
            "Detect Magic",
            "Misty Step",
        ),
        (
            "Wood Elf",
            "Darkvision, and your walking speed increases...",
            "Druidcraft",
            "Longstrider",
            "Pass Without Trace",
        ),
    ];

    for (name, description, cantrip, level_3, level_5) in lineages {
        let spell_data = json!({
            "cantrip": cantrip,
            "level_3_spell": level_3,
            "level_5_spell": level_5,
        });

        sqlx::query!(
            r#"
            INSERT INTO race_lineages (
                race_id, source_id, lineage_name, lineage_type,
                description, level_1_benefit, level_3_benefit, level_5_benefit,
                spell_data, ability_data
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            ON CONFLICT (race_id, source_id, lineage_name) DO NOTHING
            "#,
            elf_race_id,
            xphb_source_id,
            name,
            "elven_lineage",
            description,
            description,
            Some(level_3),
            Some(level_5),
            if !spell_data.is_null() {
                Some(spell_data)
            } else {
                None::<serde_json::Value>
            },
            None::<serde_json::Value>,
        )
        .execute(&app.pool)
        .await
        .expect(&format!("insert {} lineage", name));
    }

    // Test GET /races/{race_id}/lineages
    let response = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&format!("/races/{}/lineages", elf_race_id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let lineages_resp: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(lineages_resp.len(), 3);

    let names: Vec<&str> = lineages_resp
        .iter()
        .map(|l| l["lineage_name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Drow"));
    assert!(names.contains(&"High Elf"));
    assert!(names.contains(&"Wood Elf"));

    // Verify High Elf has spell_data with correct spell names (format baru)
    let high_elf = lineages_resp
        .iter()
        .find(|l| l["lineage_name"] == "High Elf")
        .expect("High Elf lineage");
    assert_eq!(
        high_elf["spell_data"]["cantrip"].as_str(),
        Some("Prestidigitation")
    );
    assert_eq!(
        high_elf["spell_data"]["level_3_spell"].as_str(),
        Some("Detect Magic")
    );
    assert_eq!(
        high_elf["spell_data"]["level_5_spell"].as_str(),
        Some("Misty Step")
    );
}

#[tokio::test]
async fn test_select_race_lineage() {
    let app = TestApp::new().await;

    // Setup: Create source, race, and lineage
    let source_id = sqlx::query_scalar!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ('XPHB', 'Test Source', false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    let user = common::create_test_user(&app.pool, "lineage_test", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user.0, "Test Character").await;

    // Insert Elf race (use DO UPDATE so re-running the test doesn't fail on conflict)
    sqlx::query_scalar!(
        r#"
        INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries, trait_tags)
        VALUES ('Elf', $1, ARRAY['Medium'], '{"walk":30}'::jsonb, '[]'::jsonb, '[]'::jsonb, '{}'::text[])
        ON CONFLICT (name, source_id) DO UPDATE SET source_id = EXCLUDED.source_id
        RETURNING id
        "#,
        source_id
    )
    .fetch_one(&app.pool)
    .await
    .expect("insert/get Elf race");

    let race_id = sqlx::query_scalar!(
        r#"SELECT id FROM races WHERE name = 'Elf' AND source_id = $1"#,
        source_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Update character's race
    sqlx::query!(
        "UPDATE characters SET race_id = $1 WHERE id = $2",
        race_id,
        character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Insert lineage

    // Insert lineage (use fetch_optional since ON CONFLICT DO NOTHING may not return a row)
    let lineage_id: Option<i32> = sqlx::query_scalar!(
        r#"
        INSERT INTO race_lineages (race_id, source_id, lineage_name, lineage_type, description, level_1_benefit, spell_data)
        VALUES ($1, $2, 'High Elf', 'elven_lineage', 'You know a cantrip', 'Darkvision', '{"cantrip": true, "level_3": true, "level_5": false}')
        ON CONFLICT (race_id, source_id, lineage_name) DO UPDATE SET spell_data = EXCLUDED.spell_data
        RETURNING id
        "#,
        race_id,
        source_id
    )
    .fetch_optional(&app.pool)
    .await
    .expect("insert lineage");

    // If conflict, get existing lineage for this race
    let lineage_id = if let Some(id) = lineage_id {
        id
    } else {
        sqlx::query_scalar!(
            r#"SELECT id FROM race_lineages WHERE race_id = $1 AND lineage_name = 'High Elf'"#,
            race_id
        )
        .fetch_one(&app.pool)
        .await
        .expect("get existing lineage")
    };

    // Test POST /characters/{id}/race-lineage
    let response = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&format!("/characters/{}/race-lineage", character))
                .header("authorization", &common::bearer(&user.1))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({
                        "race_lineage_id": lineage_id
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let result: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

    assert_eq!(result["character_id"], character.to_string());
    assert_eq!(result["race_lineage_id"], lineage_id as i64);

    // Verify it was stored
    let stored = sqlx::query_scalar!(
        "SELECT race_lineage_id FROM character_race_lineages WHERE character_id = $1",
        character
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(stored, lineage_id);
}

#[tokio::test]
async fn test_select_invalid_lineage_returns_error() {
    let app = TestApp::new().await;

    let user = common::create_test_user(&app.pool, "lineage_test2", common::TEST_JWT_SECRET).await;
    let character = common::create_test_character(&app.pool, user.0, "Test Character 2").await;

    // Try to select a non-existent lineage
    let response = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(&format!("/characters/{}/race-lineage", character))
                .header("authorization", &common::bearer(&user.1))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_string(&json!({
                        "race_lineage_id": 99999
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
