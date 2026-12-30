mod common;

use adventure_sheets::config::Config;
use adventure_sheets::db::AppState;
use adventure_sheets::error::ErrorResponse;
use adventure_sheets::routes::app_openapi;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use sqlx::PgPool;
use tower::ServiceExt;

const PAYLOADS: &[(&str, &str)] = &[
    (
        "put /characters/{id}",
        r#"{"name":"Hero","str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10,"current_hp":10,"temp_hp":0,"experience_pts":0}"#,
    ),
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
        r#"{"bump_str":2,"gained_at_level":4}"#,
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
        r#"{"race_option_id":1,"selection":"Sample"}"#,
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

fn param_value(name: &str, char_id: &str) -> String {
    match name {
        "id" | "character_id" => char_id.to_string(),
        "class_id" | "feat_id" | "spell_id" | "inventory_id" | "prof_id" | "entry_id" => {
            "1".to_string()
        }
        "level" => "1".to_string(),
        "size" => "8".to_string(),
        "resource_name" => "sorcery_points".to_string(),
        other => panic!("No sample value registered for path parameter `{other}`"),
    }
}

fn concrete_path(template: &str, char_id: &str) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;

    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after
            .find('}')
            .unwrap_or_else(|| panic!("Unclosed path parameter in `{template}`"));
        let p_name = &after[..end];
        out.push_str(&param_value(p_name, char_id));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn dummy_state() -> AppState {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://user:password@localhost:5432/never_connected")
        .expect("lazy pool");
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

fn character_scoped_endpoints(
    char_id: &str,
) -> Vec<(String, Method, String, Option<&'static str>)> {
    let spec = app_openapi(&dummy_state());
    let mut endpoints = Vec::new();

    for (path, item) in spec.paths.paths.iter() {
        // We test only endpoints scoped to a specific character: /characters/{id}/...
        if !path.starts_with("/characters/{") {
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

            let template = path.replace("{character_id}", "{id}");
            let key = format!("{} {}", method.as_str().to_lowercase(), template);
            let payload = PAYLOADS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);

            endpoints.push((key, method, concrete_path(&template, char_id), payload));
        }
    }

    endpoints.sort_by(|a, b| a.0.cmp(&b.0));
    endpoints
}

#[sqlx::test(migrations = "./migrations")]
async fn test_user_b_cannot_access_user_a_character_endpoints(pool: PgPool) {
    let app = TestApp::new(pool);

    // User A owns Character A
    let (user_a, _token_a) = create_test_user(&app.pool, "user_a", TEST_JWT_SECRET).await;
    let char_a_id = create_test_character(&app.pool, user_a, "HeroA").await;
    let char_a_str = char_a_id.to_string();

    // User B has their own valid token
    let (_user_b, token_b) = create_test_user(&app.pool, "user_b", TEST_JWT_SECRET).await;

    let endpoints = character_scoped_endpoints(&char_a_str);
    assert!(
        endpoints.len() >= 35,
        "Must test at least 35 character-scoped endpoints, found {}",
        endpoints.len()
    );

    let mut failures = Vec::new();

    for (op, method, path, body) in &endpoints {
        let req_body = match body {
            Some(json) => Body::from(*json),
            None => Body::empty(),
        };

        let mut req_builder = Request::builder()
            .method(method.clone())
            .uri(path.as_str())
            .header("authorization", bearer(&token_b));

        if body.is_some() {
            req_builder = req_builder.header("content-type", "application/json");
        }

        let req = req_builder.body(req_body).unwrap();
        let resp = app.router.clone().oneshot(req).await.unwrap();

        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
            .await
            .unwrap();

        if status != StatusCode::NOT_FOUND {
            failures.push(format!(
                "Operation `{op}` on `{path}` returned status {status} instead of 404. Body: {}",
                String::from_utf8_lossy(&bytes)
            ));
            continue;
        }

        // Must deserialize as ErrorResponse
        match serde_json::from_slice::<ErrorResponse>(&bytes) {
            Ok(err_resp) => {
                if err_resp.error.is_empty() {
                    failures.push(format!(
                        "Operation `{op}` on `{path}` returned empty error message in ErrorResponse"
                    ));
                }
            }
            Err(e) => {
                failures.push(format!(
                    "Operation `{op}` on `{path}` did not return a valid ErrorResponse: {e}. Body: {}",
                    String::from_utf8_lossy(&bytes)
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "Isolation test failed for {} endpoint(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
