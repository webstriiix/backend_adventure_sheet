mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{
    TEST_JWT_SECRET, TestApp, assign_class, bearer, create_test_character, create_test_user,
    seed_class, seed_feat, seed_source,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

async fn send(
    app: &TestApp,
    method: Method,
    uri: String,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", bearer(token))
        .header("content-type", "application/json")
        .body(body.map_or(Body::empty(), |v| Body::from(v.to_string())))
        .unwrap();
    let res = app.router.clone().oneshot(request).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_optional_feature(pool: &PgPool, name: &str, source_id: i32, kind: &str) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO optional_features (name, source_id, feature_type, entries)
         VALUES ($1, $2, $3, '[\"text\"]') RETURNING id",
    )
    .bind(name)
    .bind(source_id)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn names(list: &Value) -> Vec<&str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
async fn picks_are_replaced_and_checked(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "2024").await;
    let warlock = seed_class(&pool, "Warlock", src).await;
    let bard = seed_class(&pool, "Bard", src).await;
    let armor = seed_optional_feature(&pool, "Armor of Shadows", src, "EI").await;
    let sight = seed_optional_feature(&pool, "Devil's Sight", src, "EI").await;
    let (user, token) = create_test_user(&pool, "opt@example.com", TEST_JWT_SECRET).await;
    let (_, other) = create_test_user(&pool, "other@example.com", TEST_JWT_SECRET).await;
    let id = create_test_character(&pool, user, "Hexer").await;
    assign_class(&pool, id, warlock, 2, true).await;
    let app = TestApp::new(pool);
    let uri = || format!("/characters/{id}/optional-features");
    let pick = |feature: i32, class: i32, level: i32| json!({"optional_feature_id": feature, "class_id": class, "gained_at_level": level});

    let body = json!({"features": [pick(armor, warlock, 1), pick(sight, warlock, 2)]});
    let (status, saved) = send(&app, Method::PUT, uri(), &token, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(names(&saved), ["Armor of Shadows", "Devil's Sight"]);
    assert_eq!(saved[0]["source_slug"], "XPHB");

    // Invalid sets are refused and leave the saved picks alone.
    for (bad, expected) in [
        (
            json!([pick(armor, warlock, 1), pick(armor, warlock, 2)]),
            400,
        ),
        (json!([pick(armor, warlock, 3)]), 400),
        (json!([pick(armor, bard, 1)]), 400),
        (json!([pick(999_999, warlock, 1)]), 404),
    ] {
        let body = json!({ "features": bad });
        let (status, _) = send(&app, Method::PUT, uri(), &token, Some(body)).await;
        assert_eq!(status.as_u16(), expected, "{bad}");
    }
    let (_, listed) = send(&app, Method::GET, uri(), &token, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 2);

    let (status, _) = send(&app, Method::GET, uri(), &other, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let body = json!({"features": [pick(sight, warlock, 1)]});
    let (_, saved) = send(&app, Method::PUT, uri(), &token, Some(body)).await;
    assert_eq!(names(&saved), ["Devil's Sight"]);
}

#[sqlx::test(migrations = "./migrations")]
async fn level_down_takes_back_options_of_that_class_only(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "2024").await;
    let warlock = seed_class(&pool, "Warlock", src).await;
    let paladin = seed_class(&pool, "Paladin", src).await;
    let armor = seed_optional_feature(&pool, "Armor of Shadows", src, "EI").await;
    let sight = seed_optional_feature(&pool, "Devil's Sight", src, "EI").await;
    let defense = seed_feat(&pool, "Defense", src).await;
    let (user, token) = create_test_user(&pool, "down@example.com", TEST_JWT_SECRET).await;
    let id = create_test_character(&pool, user, "Hexblade").await;
    assign_class(&pool, id, warlock, 2, true).await;
    assign_class(&pool, id, paladin, 2, false).await;
    let app = TestApp::new(pool);

    let body = json!({"features": [
        {"optional_feature_id": armor, "class_id": warlock, "gained_at_level": 1},
        {"optional_feature_id": sight, "class_id": warlock, "gained_at_level": 2},
    ]});
    let uri = format!("/characters/{id}/optional-features");
    send(&app, Method::PUT, uri.clone(), &token, Some(body)).await;
    let grant_key = format!("option:paladin:{paladin}:2:fighting_style");
    let feats_uri = format!("/characters/{id}/feats");
    let body = json!({"feat_id": defense, "source_type": "class", "gained_at_level": 2, "grant_key": grant_key});
    let (status, feat) = send(&app, Method::POST, feats_uri.clone(), &token, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{feat}");
    assert_eq!(feat["grant_key"], grant_key.as_str());

    let down = |class: i32| format!("/characters/{id}/classes/{class}/level-down");
    let (status, report) = send(
        &app,
        Method::POST,
        down(warlock),
        &token,
        Some(json!({"level": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let (_, listed) = send(&app, Method::GET, uri, &token, None).await;
    assert_eq!(names(&listed), ["Armor of Shadows"]);
    let (_, feats) = send(&app, Method::GET, feats_uri.clone(), &token, None).await;
    assert_eq!(feats.as_array().unwrap().len(), 1);

    send(
        &app,
        Method::POST,
        down(paladin),
        &token,
        Some(json!({"level": 1})),
    )
    .await;
    let (_, feats) = send(&app, Method::GET, feats_uri, &token, None).await;
    assert!(feats.as_array().unwrap().is_empty());
}

async fn seed_spell(pool: &PgPool, name: &str, source_id: i32) -> i32 {
    sqlx::query_scalar(
        "INSERT INTO spells (name, source_id, level, school)
         VALUES ($1, $2, 1, 'A') RETURNING id",
    )
    .bind(name)
    .bind(source_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "./migrations")]
async fn spells_of_an_option_go_away_with_it(pool: PgPool) {
    let src = seed_source(&pool, "XPHB", "2024").await;
    let warlock = seed_class(&pool, "Warlock", src).await;
    let armor = seed_optional_feature(&pool, "Armor of Shadows", src, "EI").await;
    let visions = seed_optional_feature(&pool, "Misty Visions", src, "EI").await;
    let mage_armor = seed_spell(&pool, "Mage Armor", src).await;
    let image = seed_spell(&pool, "Silent Image", src).await;
    let (user, token) = create_test_user(&pool, "spells@example.com", TEST_JWT_SECRET).await;
    let id = create_test_character(&pool, user, "Hexer").await;
    assign_class(&pool, id, warlock, 2, true).await;
    let app = TestApp::new(pool);
    let options = format!("/characters/{id}/optional-features");
    let spells = format!("/characters/{id}/spells");
    let pick = |feature: i32, level: i32| json!({"optional_feature_id": feature, "class_id": warlock, "gained_at_level": level});
    let from_option = |spell: i32, option: i32| {
        json!({"spell_id": spell, "is_prepared": true, "always_prepared": true,
               "source_type": "optional_feature", "source_optional_feature_id": option})
    };

    // An option the character does not have cannot grant anything.
    for bad in [
        from_option(mage_armor, armor),
        json!({"spell_id": mage_armor, "source_type": "optional_feature"}),
    ] {
        let (status, _) = send(&app, Method::POST, spells.clone(), &token, Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let both = json!({"features": [pick(armor, 1), pick(visions, 2)]});
    send(
        &app,
        Method::PUT,
        options.clone(),
        &token,
        Some(both.clone()),
    )
    .await;
    // Two options may grant the same spell, and the class may know it too.
    for body in [
        from_option(mage_armor, armor),
        from_option(mage_armor, visions),
        from_option(image, visions),
        json!({"spell_id": mage_armor, "source_type": "class", "source_class_id": warlock}),
    ] {
        let (status, row) = send(&app, Method::POST, spells.clone(), &token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{row}");
        assert_eq!(row["source_class_id"], warlock);
    }
    let rows = |list: Value| -> Vec<(i32, Value)> {
        let list = list.as_array().unwrap().clone();
        list.into_iter()
            .map(|r| {
                let spell = r["spell_id"].as_i64().unwrap() as i32;
                (spell, r["source_optional_feature_id"].clone())
            })
            .collect()
    };

    // Saving the same picks again keeps their spells.
    send(&app, Method::PUT, options.clone(), &token, Some(both)).await;
    let (_, list) = send(&app, Method::GET, spells.clone(), &token, None).await;
    assert_eq!(rows(list).len(), 4);

    // Level 2 granted Misty Visions.
    let down = format!("/characters/{id}/classes/{warlock}/level-down");
    let (_, report) = send(&app, Method::POST, down, &token, Some(json!({"level": 1}))).await;
    assert!(
        report["removed"]
            .to_string()
            .contains("Spell Silent Image removed")
    );
    let (_, list) = send(&app, Method::GET, spells.clone(), &token, None).await;
    let kept = rows(list);
    assert!(kept.contains(&(mage_armor, json!(armor))), "{kept:?}");
    assert!(kept.iter().all(|(_, option)| *option != json!(visions)));

    let none = json!({"features": []});
    send(&app, Method::PUT, options, &token, Some(none)).await;
    let (_, list) = send(&app, Method::GET, spells, &token, None).await;
    assert!(rows(list).iter().all(|(_, option)| option.is_null()));
}

#[sqlx::test]
async fn repeatable_optional_feature_choices_and_legacy_payload(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (user_id, token) = create_test_user(&pool, "opt_choice_u", TEST_JWT_SECRET).await;
    let src = seed_source(&pool, "T_OPT_C", "Test").await;
    let warlock = seed_class(&pool, "WarlockChoice", src).await;
    let char_id = create_test_character(&pool, user_id, "OptChoiceHero").await;
    assign_class(&pool, char_id, warlock, 4, true).await;

    let inv_id: i32 = sqlx::query_scalar!(
        r#"
        INSERT INTO optional_features (name, source_id, feature_type, entries)
        VALUES ('Agonizing Blast', $1, 'EI', '[]'::jsonb)
        RETURNING id
        "#,
        src
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let url = format!("/characters/{char_id}/optional-features");

    // Same feature twice with different choices -> 200
    let (status, body) = send(
        &app,
        Method::PUT,
        url.clone(),
        &token,
        Some(json!({
            "features": [
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 2, "choice": "Eldritch Blast" },
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 4, "choice": "Fire Bolt" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 2);

    // Same choice with different case -> 400
    let (status, _) = send(
        &app,
        Method::PUT,
        url.clone(),
        &token,
        Some(json!({
            "features": [
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 2, "choice": "Fire Bolt" },
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 4, "choice": "fire bolt" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Same feature twice without choice -> 400
    let (status, _) = send(
        &app,
        Method::PUT,
        url.clone(),
        &token,
        Some(json!({
            "features": [
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 2 },
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 4 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Legacy client omitting choice -> choice is null
    let (status, body) = send(
        &app,
        Method::PUT,
        url,
        &token,
        Some(json!({
            "features": [
                { "optional_feature_id": inv_id, "class_id": warlock, "gained_at_level": 2 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body[0]["choice"].is_null());
}
