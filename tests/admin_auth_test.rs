mod common;

use adventure_sheets::{db::AppState, error::ErrorResponse, routes::all_routes};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::TestApp;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn test_admin_import_without_token_returns_401() {
    let app = TestApp::new().await;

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

#[tokio::test]
async fn test_admin_import_with_wrong_token_returns_401() {
    let app = TestApp::new().await;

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

#[tokio::test]
async fn test_admin_import_fails_closed_when_admin_token_unconfigured() {
    let base_app = TestApp::new().await;

    // Config tanpa admin_token
    let mut config = base_app.config.clone();
    config.admin_token = None;
    let state = AppState {
        db: base_app.pool.clone(),
        config,
    };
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

#[tokio::test]
async fn test_admin_import_with_valid_token_passes_layer() {
    let app = TestApp::new().await;
    let valid_token = app.config.admin_token.as_ref().unwrap();

    // Kirim payload JSON kosong yang tidak valid untuk trigger_import
    // Bila lolos dari layer admin, handler akan mencoba deserialisasi dan mengembalikan 422 Unprocessable Entity
    // atau 400 Bad Request, BUKAN 401 Unauthorized.
    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import")
                .header("X-Admin-Token", valid_token)
                .header("Content-Type", "application/json")
                .body(Body::from(json!({ "invalid": "dummy" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_ne!(res.status(), StatusCode::UNAUTHORIZED);

    // Coba juga dengan Authorization Bearer header
    let res_bearer = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/import/spell-classes")
                .header("Authorization", format!("Bearer {}", valid_token))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({ "invalid": "dummy" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_ne!(res_bearer.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_swagger_toggle_enabled_and_disabled() {
    let base_app = TestApp::new().await;

    // 1. Swagger disabled
    let mut config_disabled = base_app.config.clone();
    config_disabled.enable_swagger = false;
    let state_disabled = AppState {
        db: base_app.pool.clone(),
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
        db: base_app.pool.clone(),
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
