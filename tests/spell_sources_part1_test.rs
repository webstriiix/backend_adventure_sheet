mod common;

use adventure_sheets::handlers::characters::race_lineage::grant_lineage_spells_for_character;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, bearer, create_test_character, create_test_user,
    seed_caster_class_with_ability, seed_class, seed_feat, seed_source, seed_spell,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn send(
    app: &TestApp,
    method: Method,
    uri: String,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", bearer(token));
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = app
        .router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

/// Spell slot table for a full caster, indexed by class level - 1, 9 spell levels per row.
/// Wizard level 2 -> max spell level 1, level 3 -> max 2, level 5 -> max 3.
fn full_caster_slots() -> Value {
    json!([
        [2, 0, 0, 0, 0, 0, 0, 0, 0],
        [3, 0, 0, 0, 0, 0, 0, 0, 0],
        [4, 2, 0, 0, 0, 0, 0, 0, 0],
        [4, 3, 0, 0, 0, 0, 0, 0, 0],
        [4, 3, 2, 0, 0, 0, 0, 0, 0]
    ])
}

async fn spell_rows(pool: &PgPool, char_id: Uuid) -> Vec<(String, String, Option<i32>)> {
    sqlx::query!(
        r#"
        SELECT s.name, cs.source_type, cs.source_class_id
        FROM character_spells cs JOIN spells s ON s.id = cs.spell_id
        WHERE cs.character_id = $1
        ORDER BY s.name, cs.source_type
        "#,
        char_id
    )
    .fetch_all(pool)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.name, r.source_type, r.source_class_id))
    .collect()
}

#[sqlx::test(migrations = "./migrations")]
async fn same_spell_from_two_sources_is_stored_as_two_rows(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_caster_class_with_ability(
        &pool,
        "Wizard",
        src,
        "full",
        Some("int"),
        full_caster_slots(),
        json!([]),
    )
    .await;
    let prest = seed_spell(&pool, "Prestidigitation", src, 0, "T").await;
    let (user_id, token) = create_test_user(&pool, "srcs_two", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Two Sources").await;

    let uri = format!("/characters/{}/spells", char_id);
    let (s1, species) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({"spell_id": prest, "is_prepared": true, "source_type": "species", "always_prepared": true})),
    )
    .await;
    assert_eq!(s1, StatusCode::OK, "{species}");
    let (s2, class_row) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({"spell_id": prest, "source_type": "class", "source_class_id": wizard})),
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "{class_row}");

    assert_ne!(species["id"], class_row["id"]);
    let (status, list) = send(&app, Method::GET, uri, &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let rows = list.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["id"].is_i64()));
    assert_eq!(rows[0]["source_type"], "species");
    assert_eq!(rows[0]["always_prepared"], true);
    assert_eq!(rows[0]["in_spellbook"], false);
    assert_eq!(rows[1]["source_type"], "class");
    assert_eq!(rows[1]["source_class_id"], wizard);
}

#[sqlx::test(migrations = "./migrations")]
async fn post_again_upserts_flags_on_the_same_row(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let magic_missile = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let (user_id, token) = create_test_user(&pool, "upsert_user", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Upserter").await;
    let uri = format!("/characters/{}/spells", char_id);

    let (_, first) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({"spell_id": magic_missile, "source_type": "class", "source_class_id": wizard})),
    )
    .await;
    assert_eq!(first["is_prepared"], false);

    let (status, second) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({
            "spell_id": magic_missile, "is_prepared": true, "in_spellbook": true,
            "source_type": "class", "source_class_id": wizard
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(second["id"], first["id"]);
    assert_eq!(second["is_prepared"], true);
    assert_eq!(second["in_spellbook"], true);

    let (_, list) = send(&app, Method::GET, uri, &token, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn invalid_source_type_is_rejected(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let mm = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let (user_id, token) = create_test_user(&pool, "bad_source", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Bad Source").await;

    let (status, _) = send(
        &app,
        Method::POST,
        format!("/characters/{}/spells", char_id),
        &token,
        Some(json!({"spell_id": mm, "source_type": "bogus"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
async fn spell_entry_patch_and_delete_work_and_hide_other_users_entries(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    let mm = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let prest = seed_spell(&pool, "Prestidigitation", src, 0, "T").await;

    let (user_id, token) = create_test_user(&pool, "entry_owner", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Owner").await;
    let (other_id, other_token) = create_test_user(&pool, "entry_other", TEST_JWT_SECRET).await;
    let other_char = create_test_character(&pool, other_id, "Other").await;

    let uri = format!("/characters/{}/spells", char_id);
    let (_, a) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({"spell_id": mm, "source_type": "class", "source_class_id": wizard})),
    )
    .await;
    let (_, b) = send(
        &app,
        Method::POST,
        uri.clone(),
        &token,
        Some(json!({"spell_id": prest, "source_type": "species", "always_prepared": true, "is_prepared": true})),
    )
    .await;
    let a_id = a["id"].as_i64().unwrap();
    let b_id = b["id"].as_i64().unwrap();

    // PATCH changes only the given flags.
    let (status, patched) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/spell-entries/{}", char_id, a_id),
        &token,
        Some(json!({"is_prepared": true, "in_spellbook": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["is_prepared"], true);
    assert_eq!(patched["in_spellbook"], true);
    assert_eq!(patched["source_type"], "class");

    // Another user's entry is not visible through either path.
    let other_entry = sqlx::query_scalar!(
        "INSERT INTO character_spells (character_id, spell_id) VALUES ($1, $2) RETURNING id",
        other_char,
        mm
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, _) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/spell-entries/{}", char_id, other_entry),
        &token,
        Some(json!({"is_prepared": true})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/spell-entries/{}", char_id, other_entry),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        Method::PATCH,
        format!("/characters/{}/spell-entries/{}", char_id, a_id),
        &other_token,
        Some(json!({"is_prepared": false})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // DELETE removes one entry; the other source of the same spell stays.
    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/spell-entries/{}", char_id, b_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/spell-entries/{}", char_id, b_id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        spell_rows(&pool, char_id).await,
        vec![(
            "Magic Missile".to_string(),
            "class".to_string(),
            Some(wizard)
        )]
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn lineage_grant_creates_always_prepared_species_rows(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let race_id = sqlx::query_scalar!(
        r#"INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries, trait_tags)
           VALUES ('Elf', $1, ARRAY['Medium'], '{"walk":30}'::jsonb, '[]'::jsonb, '[]'::jsonb, '{}'::text[])
           RETURNING id"#,
        src
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let lineage_id = sqlx::query_scalar!(
        r#"INSERT INTO race_lineages (race_id, source_id, lineage_name, lineage_type, description, level_1_benefit, spell_data)
           VALUES ($1, $2, 'High Elf', 'elven_lineage', 'x', 'y',
                   '{"cantrip": "Prestidigitation", "level_3_spell": "Detect Magic", "level_5_spell": "Misty Step"}')
           RETURNING id"#,
        race_id,
        src
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    seed_spell(&pool, "Prestidigitation", src, 0, "T").await;
    seed_spell(&pool, "Detect Magic", src, 1, "D").await;
    seed_spell(&pool, "Misty Step", src, 2, "C").await;

    let (user_id, _) = create_test_user(&pool, "lineage_grant", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Elf").await;
    let wizard = seed_class(&pool, "Wizard", src).await;
    assign_class(&pool, char_id, wizard, 5, true).await;
    sqlx::query!(
        "INSERT INTO character_race_lineages (character_id, race_lineage_id) VALUES ($1, $2)",
        char_id,
        lineage_id
    )
    .execute(&pool)
    .await
    .unwrap();

    grant_lineage_spells_for_character(&pool, char_id)
        .await
        .unwrap();
    // Granting again must not duplicate rows.
    grant_lineage_spells_for_character(&pool, char_id)
        .await
        .unwrap();

    let rows = sqlx::query!(
        "SELECT source_type, is_prepared, always_prepared FROM character_spells WHERE character_id = $1",
        char_id
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    // Level 3 and level 5 innate spells; the cantrip is granted by the race-lineage route.
    assert_eq!(rows.len(), 2);
    for r in rows {
        assert_eq!(r.source_type, "species");
        assert_eq!(r.is_prepared, Some(true));
        assert!(r.always_prepared);
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn removing_a_class_deletes_its_spells_and_keeps_species_and_manual(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_caster_class_with_ability(
        &pool,
        "Wizard",
        src,
        "full",
        Some("int"),
        full_caster_slots(),
        json!([]),
    )
    .await;
    let sorc = seed_caster_class_with_ability(
        &pool,
        "Sorcerer",
        src,
        "full",
        Some("cha"),
        full_caster_slots(),
        json!([]),
    )
    .await;
    let mm = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let prest = seed_spell(&pool, "Prestidigitation", src, 0, "T").await;
    let fire = seed_spell(&pool, "Fireball", src, 3, "V").await;

    let (user_id, token) = create_test_user(&pool, "remove_class_spells", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Remover").await;
    assign_class(&pool, char_id, wizard, 3, true).await;
    assign_class(&pool, char_id, sorc, 1, false).await;

    let uri = format!("/characters/{}/spells", char_id);
    for body in [
        json!({"spell_id": mm, "source_type": "class", "source_class_id": sorc}),
        json!({"spell_id": prest, "source_type": "species", "always_prepared": true, "is_prepared": true}),
        json!({"spell_id": fire, "source_type": "manual"}),
    ] {
        let (s, v) = send(&app, Method::POST, uri.clone(), &token, Some(body)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }

    let (status, report) = send(
        &app,
        Method::DELETE,
        format!("/characters/{}/classes/{}", char_id, sorc),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let removed: Vec<&str> = report["removed"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        removed.contains(&"Spell Magic Missile removed"),
        "{removed:?}"
    );
    assert_eq!(
        report["warnings"],
        json!(["1 manual spells aren't tied to a class; review them."])
    );

    assert_eq!(
        spell_rows(&pool, char_id).await,
        vec![
            ("Fireball".to_string(), "manual".to_string(), None),
            ("Prestidigitation".to_string(), "species".to_string(), None),
        ]
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_drops_class_spells_above_new_max_level(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let wizard = seed_caster_class_with_ability(
        &pool,
        "Wizard",
        src,
        "full",
        Some("int"),
        full_caster_slots(),
        json!([]),
    )
    .await;
    let mm = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let fire = seed_spell(&pool, "Fireball", src, 3, "V").await;

    let (user_id, token) = create_test_user(&pool, "level_down_spells", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Levelled").await;
    assign_class(&pool, char_id, wizard, 3, true).await;
    let uri = format!("/characters/{}/spells", char_id);
    for spell in [mm, fire] {
        let (s, v) = send(
            &app,
            Method::POST,
            uri.clone(),
            &token,
            Some(json!({"spell_id": spell, "source_type": "class", "source_class_id": wizard})),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }

    // Level 3 allows spell level 2; dropping to level 2 allows spell level 1 only.
    let (status, report) = send(
        &app,
        Method::POST,
        format!("/characters/{}/classes/{}/level-down", char_id, wizard),
        &token,
        Some(json!({"level": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let removed: Vec<&str> = report["removed"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(removed.contains(&"Spell Fireball removed"), "{removed:?}");

    assert_eq!(
        spell_rows(&pool, char_id).await,
        vec![(
            "Magic Missile".to_string(),
            "class".to_string(),
            Some(wizard)
        )]
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn feat_spell_list_is_stored_from_post(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let src = seed_source(&pool, "XPHB", "Player's Handbook (2024)").await;
    let feat = seed_feat(&pool, "Magic Initiate", src).await;
    let mm = seed_spell(&pool, "Magic Missile", src, 1, "V").await;
    let (user_id, token) = create_test_user(&pool, "feat_list", TEST_JWT_SECRET).await;
    let char_id = create_test_character(&pool, user_id, "Initiate").await;
    sqlx::query!(
        "INSERT INTO character_feats (character_id, feat_id) VALUES ($1, $2)",
        char_id,
        feat
    )
    .execute(&pool)
    .await
    .unwrap();

    let (status, row) = send(
        &app,
        Method::POST,
        format!("/characters/{}/spells", char_id),
        &token,
        Some(json!({
            "spell_id": mm, "source_type": "feat", "source_feat_id": feat,
            "spell_list": "Wizard"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["source_type"], "feat");
    assert_eq!(row["source_feat_id"], feat);

    let list = sqlx::query_scalar!(
        "SELECT spell_list FROM character_feats WHERE character_id = $1 AND feat_id = $2",
        char_id,
        feat
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(list.as_deref(), Some("Wizard"));
}
