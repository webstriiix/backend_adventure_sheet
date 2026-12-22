//! `ENABLE_SIGNUP=false` and `REQUIRE_LOGIN=true`: a server on the internet
//! that only its owner uses.

mod common;

use adventure_sheets::{db::AppState, routes::all_routes, services::auth};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

const SEEDED_EMAIL: &str = "test@gmail.com";

fn private_server(pool: &PgPool) -> Router {
    let mut config = TestApp::new(pool.clone()).config;
    config.enable_signup = false;
    config.require_login = true;
    let state = AppState {
        db: pool.clone(),
        config,
    };
    all_routes(&state).with_state(state)
}

async fn post(router: &Router, uri: &str, body: serde_json::Value) -> StatusCode {
    let request = Request::post(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    router.clone().oneshot(request).await.unwrap().status()
}

async fn get(router: &Router, uri: &str, token: Option<&str>) -> StatusCode {
    let mut request = Request::get(uri);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap().status()
}

#[sqlx::test(migrations = "./migrations")]
async fn signup_is_refused(pool: PgPool) {
    let account =
        json!({"username": "guest", "email": "guest@example.com", "password": "password123"});
    let status = post(&private_server(&pool), "/signup", account).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let guests = sqlx::query_scalar!("SELECT count(*) FROM users WHERE username = 'guest'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(guests, Some(0));
}

#[sqlx::test(migrations = "./migrations")]
async fn game_data_needs_a_login(pool: PgPool) {
    let (_, token) = common::create_test_user(&pool, "owner", common::TEST_JWT_SECRET).await;
    let router = private_server(&pool);

    let spec = adventure_sheets::routes::app_openapi(&AppState {
        db: pool.clone(),
        config: TestApp::new(pool.clone()).config,
    });
    let mut checked = 0;
    for (path, item) in &spec.paths.paths {
        if item.get.is_none() {
            continue;
        }
        let uri = path
            .replace("{race_id}", "1")
            .replace("{level}", "1")
            .replace(['{', '}'], "");
        assert_eq!(
            get(&router, &uri, None).await,
            StatusCode::UNAUTHORIZED,
            "GET {path} without a login"
        );
        checked += 1;
    }
    assert!(checked > 13, "only {checked} routes checked");

    for uri in ["/classes", "/spells", "/items"] {
        assert_eq!(get(&router, uri, Some(&token)).await, StatusCode::OK);
        assert_eq!(
            get(&router, uri, Some("not-a-token")).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(get(&router, "/check_health", None).await, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
async fn test_account_works_only_after_it_gets_a_new_login(pool: PgPool) {
    // The server recognizes the test account by this hash.
    let seeded = sqlx::query_scalar!(
        "SELECT password_hash FROM users WHERE email = $1",
        SEEDED_EMAIL
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(seeded, auth::SEEDED_TEST_HASH, "the migration changed");

    let router = private_server(&pool);
    assert!(
        auth::set_login(&pool, SEEDED_EMAIL, "me@example.com", "short")
            .await
            .is_err()
    );
    assert!(
        auth::set_login(&pool, "nobody@example.com", "me@example.com", "long enough")
            .await
            .is_err()
    );
    auth::set_login(&pool, SEEDED_EMAIL, "me@example.com", "long enough")
        .await
        .unwrap();
    let login = json!({"email": "me@example.com", "password": "long enough"});
    assert_eq!(post(&router, "/login", login).await, StatusCode::OK);
}
