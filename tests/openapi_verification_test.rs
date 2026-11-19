mod common;

use adventure_sheets::{
    error::ErrorResponse,
    models::{character::Character, spells::Spell},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TestApp, create_test_user, seed_class, seed_source, seed_spell};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn test_endpoint_1_get_check_health(pool: PgPool) {
    let app = TestApp::new(pool);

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

#[sqlx::test(migrations = "./migrations")]
async fn test_endpoint_2_list_spells_compendium(pool: PgPool) {
    let app = TestApp::new(pool);

    // Seed at least one spell so the response is non-empty
    let src_id = seed_source(&app.pool, "OAPITEST_SRC", "OApi Test Source").await;
    seed_spell(&app.pool, "Fireball", src_id, 3, "V").await;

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

    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let spells: Vec<Spell> =
        serde_json::from_slice(&bytes).expect("Response body must match Vec<Spell> schema");
    assert_eq!(status, StatusCode::OK);
    assert!(
        !spells.is_empty(),
        "Compendium spells must not be empty after seeding"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_endpoint_3_auth_login_unauthorized(pool: PgPool) {
    let app = TestApp::new(pool);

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
    let err: ErrorResponse =
        serde_json::from_slice(&bytes).expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Unauthorized");
}

#[sqlx::test(migrations = "./migrations")]
async fn test_endpoint_4_characters_crud_and_auth_protection(pool: PgPool) {
    let app = TestApp::new(pool);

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
    let err: ErrorResponse =
        serde_json::from_slice(&bytes).expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Unauthorized");

    // 2. Seed a class so character creation can succeed
    let src_id = seed_source(&app.pool, "OAPITEST_CLASS_SRC", "OApi Class Source").await;
    let class_id = seed_class(&app.pool, "Fighter", src_id).await;

    // 3. Authorized create character
    let (user_id, token) =
        create_test_user(&app.pool, "openapi_u_char", &app.config.jwt_secret).await;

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
    let character: Character =
        serde_json::from_slice(&bytes).expect("Response body must match Character schema");
    assert_eq!(character.name, "Thorin Oakenshield");
    assert_eq!(character.str, 16);
    assert_eq!(character.user_id, user_id);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_endpoint_5_character_not_found(pool: PgPool) {
    let app = TestApp::new(pool);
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
    let err: ErrorResponse =
        serde_json::from_slice(&bytes).expect("Error body must match ErrorResponse schema");
    assert_eq!(err.error, "Character not found");
}
