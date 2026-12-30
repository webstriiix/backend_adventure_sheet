mod common;

use adventure_sheets::config::Config;
use adventure_sheets::db::AppState;
use adventure_sheets::routes::app_openapi;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TestApp;
use sqlx::PgPool;
use tower::ServiceExt;

/// Sample request payloads for body-bearing operations, keyed by
/// `"<method> <path>"`. Paths use the OpenAPI `{param}` template form and are
/// substituted to concrete values by `concrete_path`.
///
/// This table only holds *payloads*; the operation list itself is derived from
/// the router-built OpenAPI document in `character_endpoints()` below, so a new
/// `/characters` route cannot be silently left out of the auth sweep.
const PAYLOADS: &[(&str, &str)] = &[
    (
        "post /characters",
        r#"{"name":"Hero","class_id":1,"str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10}"#,
    ),
    ("put /characters/{id}", r#"{"name":"Hero Updated"}"#),
    ("post /characters/{id}/classes", r#"{"class_id":1}"#),
    (
        "post /characters/{id}/classes/{class_id}/level-up",
        r#"{"hp_method":"average"}"#,
    ),
    (
        "patch /characters/{id}/classes/{class_id}",
        r#"{"level":2}"#,
    ),
    (
        "post /characters/{id}/classes/{class_id}/level-down",
        r#"{"level":1}"#,
    ),
    ("post /characters/{id}/feats", r#"{"feat_id":1}"#),
    (
        "post /characters/{id}/spells",
        r#"{"spell_id":1,"is_prepared":true}"#,
    ),
    (
        "put /characters/{id}/spells/{spell_id}",
        r#"{"is_prepared":false}"#,
    ),
    (
        "patch /characters/{id}/spell-entries/{entry_id}",
        r#"{"is_prepared":false}"#,
    ),
    (
        "post /characters/{id}/inventory",
        r#"{"item_id":1,"quantity":1}"#,
    ),
    (
        "put /characters/{id}/inventory/{inventory_id}",
        r#"{"quantity":2}"#,
    ),
    (
        "patch /characters/{id}/death-saves",
        r#"{"successes":1,"failures":0}"#,
    ),
    ("get /characters/{id}/conditions", ""),
    (
        "put /characters/{id}/conditions",
        r#"{"conditions":["Poisoned"]}"#,
    ),
    ("get /characters/{id}/concentration", ""),
    (
        "put /characters/{id}/concentration",
        r#"{"spell_id":null}"#,
    ),
    (
        "patch /characters/{id}/spell-slots/{level}",
        r#"{"expended":1}"#,
    ),
    (
        "patch /characters/{id}/spellcasting/pact-slots",
        r#"{"expended":1}"#,
    ),
    (
        "patch /characters/{id}/hit-dice/{size}",
        r#"{"expended":1}"#,
    ),
    (
        "patch /characters/{id}/features/{feat_id}",
        r#"{"uses_remaining":2}"#,
    ),
    (
        "patch /characters/{id}/resources/{resource_name}",
        r#"{"uses_remaining":3}"#,
    ),
    (
        "post /characters/{id}/short-rest",
        r#"{"healing":"none","hit_dice":[]}"#,
    ),
    ("post /characters/{id}/damage", r#"{"amount":5}"#),
    ("post /characters/{id}/heal", r#"{"amount":5}"#),
    ("post /characters/{id}/temp-hp", r#"{"amount":5}"#),
    ("post /characters/{id}/death-saves/roll", r#"{"roll":10}"#),
    (
        "post /characters/{id}/asi-choice",
        r#"{"stat_bumps":{"str":2}}"#,
    ),
    (
        "post /characters/{id}/proficiencies",
        r#"{"category":"skill","name":"Athletics"}"#,
    ),
    (
        "post /characters/{id}/proficiencies/batch",
        r#"[{"category":"skill","name":"Stealth"}]"#,
    ),
    (
        "patch /characters/{id}/proficiencies/{prof_id}",
        r#"{"proficiency_type":"expertise"}"#,
    ),
    (
        "post /characters/{id}/race-options",
        r#"{"race_option_id":1,"selected_choices":{}}"#,
    ),
    (
        "post /characters/{id}/race-lineage",
        r#"{"race_lineage_id":1}"#,
    ),
    (
        "put /characters/{id}/weapon-masteries",
        r#"{"masteries":[]}"#,
    ),
    (
        "put /characters/{id}/optional-features",
        r#"{"features":[]}"#,
    ),
];

/// Deterministic value for every OpenAPI path parameter used under /characters.
fn param_value(name: &str) -> &'static str {
    match name {
        "id" => "00000000-0000-0000-0000-000000000001",
        "class_id" | "feat_id" | "spell_id" | "inventory_id" | "prof_id" => "1",
        "entry_id" => "1",
        "level" => "1",
        "size" => "8",
        "resource_name" => "sorcery_points",
        other => panic!("No sample value registered for path parameter `{other}`"),
    }
}

/// Replaces `{param}` placeholders with concrete sample values.
fn concrete_path(template: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;

    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after
            .find('}')
            .unwrap_or_else(|| panic!("Unclosed path parameter in `{template}`"));
        out.push_str(param_value(&after[..end]));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn dummy_state() -> AppState {
    // Lazy pool: never connects, only used to build routes and the spec.
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://user:password@localhost:5432/never_connected")
        .expect("lazy pool should build without an available database");
    let config = Config {
        database_url: "postgres://user:password@localhost:5432/never_connected".to_string(),
        jwt_secret: "test-secret".to_string(),
        port: 8080,
        enable_swagger: true,
        admin_token: Some("test-admin-token".to_string()),
        enable_signup: true,
        require_login: false,
    };
    AppState { db: pool, config }
}

/// Every protected `/characters` operation, derived from the same
/// `OpenApiRouter` that serves live traffic. Returned as
/// (Method, concrete path, optional JSON payload).
fn character_endpoints() -> Vec<(Method, String, Option<&'static str>)> {
    let spec = app_openapi(&dummy_state());
    let mut endpoints = Vec::new();

    for (path, item) in spec.paths.paths.iter() {
        if !path.starts_with("/characters") {
            continue;
        }

        for (method, present) in [
            (Method::GET, item.get.is_some()),
            (Method::POST, item.post.is_some()),
            (Method::PUT, item.put.is_some()),
            (Method::DELETE, item.delete.is_some()),
            (Method::PATCH, item.patch.is_some()),
        ] {
            if !present {
                continue;
            }

            // Path parameter names in the spec may differ from our templates only
            // by `{id}` vs `{character_id}`; normalise so payload keys stay stable.
            let template = path.replace("{character_id}", "{id}");
            let key = format!("{} {}", method.as_str().to_lowercase(), template);
            let payload = PAYLOADS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);

            endpoints.push((method, concrete_path(&template), payload));
        }
    }

    endpoints
}

#[sqlx::test(migrations = "./migrations")]
async fn test_all_character_endpoints_without_token_return_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let endpoints = character_endpoints();

    // Derived from the router-built spec. Raw list is printed on failure so a new
    // `/characters` route that is missing here is immediately visible.
    assert_eq!(
        endpoints.len(),
        64,
        "Parametric test must cover exactly all 64 character routes, got {}. Endpoints: {:#?}",
        endpoints.len(),
        endpoints
    );

    for (method, path, body) in &endpoints {
        let req_body = match body {
            Some(json) => Body::from(*json),
            None => Body::empty(),
        };

        let mut req_builder = Request::builder().method(method.clone()).uri(path.as_str());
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
    for (method, path, body) in character_endpoints() {
        if body.is_none() {
            continue;
        }

        // Test with totally invalid JSON body
        let req = Request::builder()
            .method(method.clone())
            .uri(path.as_str())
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
            .uri(path.as_str())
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
    for (method, path, body) in character_endpoints() {
        if !path.contains("00000000-0000-0000-0000-000000000001") {
            continue;
        }

        let invalid_path = path.replace("00000000-0000-0000-0000-000000000001", "not-a-valid-uuid");

        let req_body = match body {
            Some(json) => Body::from(json),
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
