use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

mod common;
use common::{TEST_JWT_SECRET, TestApp, create_test_user, seed_class, seed_source};

async fn send_json(
    app: &TestApp,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));

    let req = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        builder
            .body(Body::from(json_body.to_string()))
            .expect("Failed to build request")
    } else {
        builder
            .body(Body::empty())
            .expect("Failed to build request")
    };

    let response = app
        .router
        .clone()
        .oneshot(req)
        .await
        .expect("Failed to execute request");

    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("Failed to read response body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

async fn create_character(pool: &PgPool, user_id: Uuid, class_id: i32, name: &str) -> Uuid {
    let char_id = Uuid::new_v4();
    sqlx::query!(
        r#"
        INSERT INTO characters (
            id, user_id, name, str, dex, con, int, wis, cha,
            max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures,
            cp, sp, ep, gp, pp
        )
        VALUES (
            $1, $2, $3, 10, 10, 10, 10, 10, 10,
            20, 20, 0, 0, 0,
            0, 0, 0, 0, 0
        )
        "#,
        char_id,
        user_id,
        name
    )
    .execute(pool)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        char_id,
        class_id
    )
    .execute(pool)
    .await
    .unwrap();

    char_id
}

#[sqlx::test(migrations = "./migrations")]
async fn test_new_character_resources_empty(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_empty", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-1", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter1", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Fresh Hero").await;

    let (status, body) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_id}/resources"),
        &token,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed, json!([]));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_preserves_reset_on_when_omitted(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_preserve", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-2", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter2", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Preserve Hero").await;

    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/characters/{char_id}/resources/Second%20Wind"),
        &token,
        Some(json!({"uses_remaining": 1, "reset_on": "short_rest"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/characters/{char_id}/resources/Second%20Wind"),
        &token,
        Some(json!({"uses_remaining": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_id}/resources"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        parsed,
        json!([{
            "character_id": char_id,
            "resource_name": "Second Wind",
            "uses_remaining": 0,
            "reset_on": "short_rest"
        }])
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_without_reset_on_defaults_to_null(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_null", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-3", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter3", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Null Reset Hero").await;

    let (status, body) = send_json(
        &app,
        Method::PATCH,
        &format!("/characters/{char_id}/resources/CustomPool"),
        &token,
        Some(json!({"uses_remaining": 3})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed["reset_on"], Value::Null);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_patch_invalid_reset_on_returns_422(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_invalid", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-4", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter4", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Invalid Reset Hero").await;

    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/characters/{char_id}/resources/Wand"),
        &token,
        Some(json!({"uses_remaining": 2, "reset_on": "dawn"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_id}/resources"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed, json!([]));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_short_rest_clears_only_short_rest_resources(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_short", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-5", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter5", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Short Rest Hero").await;

    for (name, payload) in [
        (
            "ActionSurge",
            json!({"uses_remaining": 0, "reset_on": "short_rest"}),
        ),
        (
            "Rage",
            json!({"uses_remaining": 1, "reset_on": "long_rest"}),
        ),
        ("Custom", json!({"uses_remaining": 2})),
    ] {
        let (status, _) = send_json(
            &app,
            Method::PATCH,
            &format!("/characters/{char_id}/resources/{name}"),
            &token,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/characters/{char_id}/short-rest"),
        &token,
        Some(json!({"healing": "none", "hit_dice": []})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_id}/resources"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        parsed,
        json!([
            {
                "character_id": char_id,
                "resource_name": "Custom",
                "uses_remaining": 2,
                "reset_on": null
            },
            {
                "character_id": char_id,
                "resource_name": "Rage",
                "uses_remaining": 1,
                "reset_on": "long_rest"
            }
        ])
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_long_rest_clears_all_character_resources_only(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_long", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-6", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter6", source_id).await;
    let char_a = create_character(&app.pool, user_id, class_id, "Long Rest Hero A").await;
    let char_b = create_character(&app.pool, user_id, class_id, "Long Rest Hero B").await;

    for (name, payload) in [
        (
            "ActionSurge",
            json!({"uses_remaining": 0, "reset_on": "short_rest"}),
        ),
        (
            "Rage",
            json!({"uses_remaining": 1, "reset_on": "long_rest"}),
        ),
        ("Custom", json!({"uses_remaining": 2})),
    ] {
        let (status, _) = send_json(
            &app,
            Method::PATCH,
            &format!("/characters/{char_a}/resources/{name}"),
            &token,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (status, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/characters/{char_b}/resources/Rage"),
        &token,
        Some(json!({"uses_remaining": 1, "reset_on": "long_rest"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send_json(
        &app,
        Method::POST,
        &format!("/characters/{char_a}/long-rest"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body_a) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_a}/resources"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&body_a).unwrap(), json!([]));

    let (status, body_b) = send_json(
        &app,
        Method::GET,
        &format!("/characters/{char_b}/resources"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&body_b).unwrap(),
        json!([{
            "character_id": char_b,
            "resource_name": "Rage",
            "uses_remaining": 1,
            "reset_on": "long_rest"
        }])
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_list_and_single_resource_paths_keep_their_own_methods(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) = create_test_user(&app.pool, "res_methods", TEST_JWT_SECRET).await;
    let source_id = seed_source(&app.pool, "res-src-7", "Resource Source").await;
    let class_id = seed_class(&app.pool, "ResFighter7", source_id).await;
    let char_id = create_character(&app.pool, user_id, class_id, "Method Hero").await;

    let list = format!("/characters/{char_id}/resources");
    let one = format!("{list}/Rage");
    let body = Some(json!({"uses_remaining": 1}));
    let (patch_list, _) = send_json(&app, Method::PATCH, &list, &token, body).await;
    let (get_one, _) = send_json(&app, Method::GET, &one, &token, None).await;
    assert_eq!(patch_list, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(get_one, StatusCode::METHOD_NOT_ALLOWED);
}
