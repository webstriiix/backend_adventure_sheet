mod common;

use adventure_sheets::{
    error::ErrorResponse,
    models::{character::Character, spells::Spell},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TestApp, create_test_user};
use serde_json::json;
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
async fn test_endpoint_1_get_check_health() {
    let app = TestApp::new().await;

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/check_health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"Server Good");
}

#[tokio::test]
async fn test_endpoint_2_list_spells_compendium() {
    let app = TestApp::new().await;

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/spells")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let spells: Vec<Spell> = serde_json::from_slice(&bytes)
        .expect("Response body must match Vec<Spell> schema");
    assert!(!spells.is_empty(), "Compendium spells should return items");
}

#[tokio::test]
async fn test_endpoint_3_auth_login_unauthorized() {
    let app = TestApp::new().await;

    let login_payload = json!({
        "email": "non_existent_user_9999@example.com",
        "password": "WrongPassword!"
    });

    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/login")
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_vec(&login_payload).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes)
        .expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Unauthorized");
}

#[tokio::test]
async fn test_endpoint_4_characters_crud_and_auth_protection() {
    let app = TestApp::new().await;

    // 1. Unauthorized attempt without token
    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/characters")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes)
        .expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Unauthorized");

    // 2. Authorized create character
    let (user_id, token) = create_test_user(&app.pool, "openapi_u_char", &app.config.jwt_secret).await;

    let class_id = sqlx::query_scalar!("SELECT id FROM classes LIMIT 1")
        .fetch_one(&app.pool)
        .await
        .unwrap();

    let create_payload = json!({
        "name": "Thorin Oakenshield",
        "class_id": class_id,
        "str": 16,
        "dex": 12,
        "con": 14,
        "int": 10,
        "wis": 12,
        "cha": 8,
        "max_hp": 12
    });

    let res = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/characters")
                .header("Authorization", format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_vec(&create_payload).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let character: Character = serde_json::from_slice(&bytes)
        .expect("Response body must match Character schema");
    assert_eq!(character.name, "Thorin Oakenshield");
    assert_eq!(character.str, 16);
    assert_eq!(character.user_id, user_id);
}

#[tokio::test]
async fn test_endpoint_5_character_not_found() {
    let app = TestApp::new().await;
    let (_, token) = create_test_user(&app.pool, "openapi_u_nf", &app.config.jwt_secret).await;

    let non_existent_id = Uuid::new_v4();
    let res = app
        .router
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/characters/{}", non_existent_id))
                .header("Authorization", format!("Bearer {}", token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let err: ErrorResponse = serde_json::from_slice(&bytes)
        .expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Character not found");
}
