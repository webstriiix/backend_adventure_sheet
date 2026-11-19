mod common;

use adventure_sheets::{db::AppState, error::ErrorResponse, routes::all_routes};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

#[sqlx::test(migrations = "./migrations")]
async fn test_admin_import_without_token_returns_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(err.error.contains("Unauthorized") || err.error.contains("admin token"));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_admin_import_with_wrong_token_returns_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", "wrong-token-abc")
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(err.error.contains("Unauthorized") || err.error.contains("admin token"));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_admin_import_fails_closed_when_admin_token_unconfigured(pool: PgPool) {
    let base_app = TestApp::new(pool.clone());

    // Config without admin_token (None) means admin access is fail-closed
    let mut config = base_app.config.clone();
    config.admin_token = None;
    let state = AppState { db: pool, config };
    let router = all_routes(&state).with_state(state);

    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", "any-token-attempt")
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(err.error.contains("disabled") || err.error.contains("unconfigured"));
}

#[sqlx::test(migrations = "./migrations")]
async fn test_admin_import_with_valid_token_passes_layer(pool: PgPool) {
    let app = TestApp::new(pool);
    let valid_token = app.config.admin_token.as_ref().unwrap().clone();

    // The handler accepts any JSON Value and returns 200 OK.
    // If the admin layer is passed, the handler processes the empty payload and returns 200.
    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", &valid_token)
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    // Must NOT be 401; layer passed → handler ran and returned 200
    assert_eq!(res.status(), StatusCode::OK);

    // Also verify Authorization: Bearer header passes the layer
    let res_bearer = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import/spell-classes")
                .header("Authorization", format!("Bearer {}", valid_token))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res_bearer.status(), StatusCode::OK);
}

/// Empty X-Admin-Token header when ADMIN_TOKEN is not configured → 401
#[sqlx::test(migrations = "./migrations")]
async fn test_empty_x_admin_token_without_server_token_is_401(pool: PgPool) {
    let base = TestApp::new(pool.clone());
    let mut config = base.config.clone();
    config.admin_token = None;
    let state = AppState { db: pool, config };
    let router = all_routes(&state).with_state(state);

    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", "") // empty
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// Empty X-Admin-Token header when ADMIN_TOKEN IS configured → 401
#[sqlx::test(migrations = "./migrations")]
async fn test_empty_x_admin_token_with_server_token_is_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", "") // empty
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// Empty Authorization: Bearer header when ADMIN_TOKEN is not configured → 401
#[sqlx::test(migrations = "./migrations")]
async fn test_empty_bearer_without_server_token_is_401(pool: PgPool) {
    let base = TestApp::new(pool.clone());
    let mut config = base.config.clone();
    config.admin_token = None;
    let state = AppState { db: pool, config };
    let router = all_routes(&state).with_state(state);

    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("Authorization", "Bearer ") // empty bearer
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// Empty Authorization: Bearer header when ADMIN_TOKEN IS configured → 401
#[sqlx::test(migrations = "./migrations")]
async fn test_empty_bearer_with_server_token_is_401(pool: PgPool) {
    let app = TestApp::new(pool);

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("Authorization", "Bearer ") // empty bearer
                .header("Content-Type", "application/json")
                .body(Body::from(json!({}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_swagger_toggle_enabled_and_disabled(pool: PgPool) {
    let base_app = TestApp::new(pool.clone());

    // 1. Swagger disabled
    let mut config_disabled = base_app.config.clone();
    config_disabled.enable_swagger = false;
    let state_disabled = AppState {
        db: pool.clone(),
        config: config_disabled,
    };
    let router_disabled = all_routes(&state_disabled).with_state(state_disabled);

    let res = router_disabled
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/swagger-ui/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 2. Swagger enabled
    let mut config_enabled = base_app.config.clone();
    config_enabled.enable_swagger = true;
    let state_enabled = AppState {
        db: pool,
        config: config_enabled,
    };
    let router_enabled = all_routes(&state_enabled).with_state(state_enabled);

    let res = router_enabled
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/swagger-ui/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
}
