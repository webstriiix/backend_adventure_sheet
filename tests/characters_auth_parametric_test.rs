mod common;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TestApp;
use sqlx::PgPool;
use tower::ServiceExt;

/// All 42 protected endpoints under /characters in `src/routes/mod.rs`.
/// Each route is defined as (Method, Path template, Sample payload for body-bearing requests)
const CHARACTER_ENDPOINTS: &[(Method, &str, Option<&str>)] = &[
    // Core CRUD
    (Method::GET, "/characters", None),
    (
        Method::POST,
        "/characters",
        Some(
            r#"{"name":"Hero","class_id":1,"str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10}"#,
        ),
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001",
        None,
    ),
    (
        Method::PUT,
        "/characters/00000000-0000-0000-0000-000000000001",
        Some(r#"{"name":"Hero Updated"}"#),
    ),
    (
        Method::DELETE,
        "/characters/00000000-0000-0000-0000-000000000001",
        None,
    ),
    // Classes
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/classes",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/classes",
        Some(r#"{"class_id":1}"#),
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/classes/1",
        Some(r#"{"level":2}"#),
    ),
    // Feats
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/feats",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/feats",
        Some(r#"{"feat_id":1}"#),
    ),
    (
        Method::DELETE,
        "/characters/00000000-0000-0000-0000-000000000001/feats/1",
        None,
    ),
    // Spells
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/spells",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/spells",
        Some(r#"{"spell_id":1,"is_prepared":true}"#),
    ),
    (
        Method::PUT,
        "/characters/00000000-0000-0000-0000-000000000001/spells/1",
        Some(r#"{"is_prepared":false}"#),
    ),
    (
        Method::DELETE,
        "/characters/00000000-0000-0000-0000-000000000001/spells/1",
        None,
    ),
    // Inventory
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/inventory",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/inventory",
        Some(r#"{"item_id":1,"quantity":1}"#),
    ),
    (
        Method::PUT,
        "/characters/00000000-0000-0000-0000-000000000001/inventory/1",
        Some(r#"{"quantity":2}"#),
    ),
    (
        Method::DELETE,
        "/characters/00000000-0000-0000-0000-000000000001/inventory/1",
        None,
    ),
    // Resource tracking
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/death-saves",
        Some(r#"{"successes":1,"failures":0}"#),
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/spell-slots",
        None,
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/spell-slots/1",
        None,
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/spell-slots/1",
        Some(r#"{"expended":1}"#),
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/hit-dice/8",
        Some(r#"{"expended":1}"#),
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/features/1",
        Some(r#"{"uses_remaining":2}"#),
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/resources/sorcery_points",
        Some(r#"{"uses_remaining":3}"#),
    ),
    // Rests
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/short-rest",
        Some(r#"{"hit_dice_spent":[]}"#),
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/long-rest",
        None,
    ),
    // ASI & Progression
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/asi-history",
        None,
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/progression",
        None,
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/available-feats",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/asi-choice",
        Some(r#"{"stat_bumps":{"str":2}}"#),
    ),
    // Actions
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/actions",
        None,
    ),
    // Proficiencies
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies",
        Some(r#"{"category":"skill","name":"Athletics"}"#),
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies/skills",
        None,
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies/batch",
        Some(r#"[{"category":"skill","name":"Stealth"}]"#),
    ),
    (
        Method::PATCH,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies/1",
        Some(r#"{"proficiency_type":"expertise"}"#),
    ),
    (
        Method::DELETE,
        "/characters/00000000-0000-0000-0000-000000000001/proficiencies/1",
        None,
    ),
    // Race options & Lineages
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/race-options",
        Some(r#"{"race_option_id":1,"selected_choices":{}}"#),
    ),
    (
        Method::POST,
        "/characters/00000000-0000-0000-0000-000000000001/race-lineage",
        Some(r#"{"race_lineage_id":1}"#),
    ),
    (
        Method::GET,
        "/characters/00000000-0000-0000-0000-000000000001/race-lineage",
        None,
    ),
];

#[sqlx::test(migrations = "./migrations")]
async fn test_all_character_endpoints_without_token_return_401(pool: PgPool) {
    let app = TestApp::new(pool);

    assert_eq!(
        CHARACTER_ENDPOINTS.len(),
        42,
        "Parametric test must cover exactly all 42 character routes"
    );

    for (method, path, body) in CHARACTER_ENDPOINTS {
        let req_body = match body {
            Some(json) => Body::from(*json),
            None => Body::empty(),
        };

        let mut req_builder = Request::builder().method(method.clone()).uri(*path);
        if body.is_some() {
            req_builder = req_builder.header("content-type", "application/json");
        }

        let req = req_builder.body(req_body).unwrap();
        let resp = app.router.clone().oneshot(req).await.unwrap();

        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Route [{} {}] without token MUST return 401 Unauthorized, got: {}",
            method,
            path,
            resp.status()
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn test_all_character_mutating_endpoints_with_malformed_body_without_token_return_401(
    pool: PgPool,
) {
    let app = TestApp::new(pool);

    // Any mutating route with an invalid JSON body or empty body, but without token,
    // must still be rejected with 401 (AuthUser extractor runs before Json body parsing).
    for (method, path, body) in CHARACTER_ENDPOINTS {
        if body.is_none() {
            continue;
        }

        // Test with totally invalid JSON body
        let req = Request::builder()
            .method(method.clone())
            .uri(*path)
            .header("content-type", "application/json")
            .body(Body::from("this is definitely not valid json {{{"))
            .unwrap();

        let resp = app.router.clone().oneshot(req).await.unwrap();

        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Mutating route [{} {}] with invalid JSON body without token must return 401, got: {}",
            method,
            path,
            resp.status()
        );

        // Test with empty body and no content-type
        let req_empty = Request::builder()
            .method(method.clone())
            .uri(*path)
            .body(Body::empty())
            .unwrap();

        let resp_empty = app.router.clone().oneshot(req_empty).await.unwrap();

        assert_eq!(
            resp_empty.status(),
            StatusCode::UNAUTHORIZED,
            "Mutating route [{} {}] with empty body without token must return 401, got: {}",
            method,
            path,
            resp_empty.status()
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn test_character_endpoints_with_invalid_uuid_path_without_token_return_401(pool: PgPool) {
    let app = TestApp::new(pool);

    // Replaces standard UUID with non-UUID segment "not-a-valid-uuid"
    for (method, path, body) in CHARACTER_ENDPOINTS {
        if !path.contains("00000000-0000-0000-0000-000000000001") {
            continue;
        }

        let invalid_path = path.replace("00000000-0000-0000-0000-000000000001", "not-a-valid-uuid");

        let req_body = match body {
            Some(json) => Body::from(*json),
            None => Body::empty(),
        };

        let mut req_builder = Request::builder().method(method.clone()).uri(&invalid_path);
        if body.is_some() {
            req_builder = req_builder.header("content-type", "application/json");
        }

        let req = req_builder.body(req_body).unwrap();
        let resp = app.router.clone().oneshot(req).await.unwrap();

        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Route [{} {}] with invalid UUID path without token must return 401, got: {}",
            method,
            invalid_path,
            resp.status()
        );
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn test_character_endpoints_with_invalid_token_header_return_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let test_cases = &[
        ("Bearer invalid.jwt.signature", "malformed JWT"),
        ("Basic dXNlcjpwYXNz", "wrong scheme (Basic)"),
        ("Bearer ", "empty bearer value"),
        ("", "empty header value"),
    ];

    // Sample endpoints (GET, POST with body, DELETE)
    let sample_routes = &[
        (Method::GET, "/characters"),
        (
            Method::GET,
            "/characters/00000000-0000-0000-0000-000000000001",
        ),
        (
            Method::POST,
            "/characters/00000000-0000-0000-0000-000000000001/short-rest",
        ),
    ];

    for (header_val, desc) in test_cases {
        for (method, path) in sample_routes {
            let req = Request::builder()
                .method(method.clone())
                .uri(*path)
                .header("authorization", *header_val)
                .body(Body::empty())
                .unwrap();

            let resp = app.router.clone().oneshot(req).await.unwrap();

            assert_eq!(
                resp.status(),
                StatusCode::UNAUTHORIZED,
                "Route [{} {}] with {} must return 401, got: {}",
                method,
                path,
                desc,
                resp.status()
            );
        }
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn test_expired_token_returns_401(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, _) =
        common::create_test_user(&app.pool, "exp_user", common::TEST_JWT_SECRET).await;

    // Create an expired token (exp in the past: 1 hour ago)
    let expired_claims = adventure_sheets::services::auth::Claims {
        sub: user_id.to_string(),
        exp: (chrono::Utc::now() - chrono::Duration::hours(1)).timestamp() as usize,
    };
    let expired_token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &expired_claims,
        &jsonwebtoken::EncodingKey::from_secret(common::TEST_JWT_SECRET.as_bytes()),
    )
    .unwrap();

    let req = Request::builder()
        .method(Method::GET)
        .uri("/characters")
        .header("authorization", format!("Bearer {}", expired_token))
        .body(Body::empty())
        .unwrap();

    let resp = app.router.clone().oneshot(req).await.unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "Expired token must be rejected with 401 Unauthorized, got: {}",
        resp.status()
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_wrong_secret_token_returns_401(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, _) =
        common::create_test_user(&app.pool, "wrong_secret_user", common::TEST_JWT_SECRET).await;

    // Create a token signed with a different secret
    let wrong_secret_token =
        adventure_sheets::services::auth::create_token(user_id, "completely-wrong-secret-key")
            .unwrap();

    let req = Request::builder()
        .method(Method::GET)
        .uri("/characters")
        .header("authorization", format!("Bearer {}", wrong_secret_token))
        .body(Body::empty())
        .unwrap();

    let resp = app.router.clone().oneshot(req).await.unwrap();

    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "Token with wrong secret must be rejected with 401 Unauthorized, got: {}",
        resp.status()
    );
}
