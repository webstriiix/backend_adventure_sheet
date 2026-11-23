use adventure_sheets::config::Config;
use adventure_sheets::db::AppState;
use adventure_sheets::routes::app_openapi;
use std::collections::BTreeSet;
use std::fs;

#[test]
fn test_api_documentation_matches_routes() {
    let doc = fs::read_to_string("API_DOCUMENTATION.md")
        .expect("API_DOCUMENTATION.md should exist in project root");

    let required_routes = vec![
        ("POST", "/signup"),
        ("POST", "/login"),
        ("GET", "/characters"),
        ("POST", "/characters"),
        ("GET", "/characters/{id}/sheet"),
        ("GET", "/characters/{id}/progression"),
        ("GET", "/characters/{id}/asi-history"),
        ("GET", "/characters/{id}/proficiencies"),
        ("POST", "/characters/{id}/proficiencies"),
        ("POST", "/characters/{id}/proficiencies/batch"),
        ("GET", "/characters/{id}/proficiencies/skills"),
    ];

    for (method, path) in required_routes {
        let pattern_header = format!("`{} {}`", method, path);
        let pattern_summary = format!("| `{}` | `{}` |", method, path);

        let found = doc.contains(&pattern_header)
            || doc.contains(&pattern_summary)
            || doc.contains(&format!("{} {}", method, path));

        assert!(
            found,
            "Route `{} {}` is not documented in API_DOCUMENTATION.md",
            method, path
        );
    }
}

#[tokio::test]
async fn test_openapi_spec_structure_and_validity() {
    let openapi = spec();

    // Pastikan serialize ke JSON dan parse kembali berhasil
    let json_str = serde_json::to_string(&openapi).expect("OpenAPI spec should serialize to JSON");
    std::fs::write("/tmp/openapi_dump.json", &json_str).unwrap();
    let parsed: serde_json::Value =
        serde_json::from_str(&json_str).expect("OpenAPI JSON should be valid JSON");

    assert!(
        parsed["openapi"].as_str().unwrap().starts_with("3."),
        "openapi version should be 3.x"
    );
    assert_eq!(parsed["info"]["title"], "Adventure Sheets API");
    assert!(parsed["paths"].is_object(), "paths should be an object");
    assert!(
        parsed["components"]["schemas"].is_object(),
        "schemas should be present"
    );

    // Verifikasi bearerAuth terkonfigurasi di securitySchemes
    assert!(
        parsed["components"]["securitySchemes"]["bearerAuth"].is_object(),
        "bearerAuth security scheme should be defined"
    );
}

/// Operations registered by the live router, derived from the same
/// `OpenApiRouter` that serves traffic. No handwritten list: routes and the
/// OpenAPI spec are produced by one call to `routes::app_openapi`, so drift is
/// impossible by construction and this test only guards regressions in that wiring.
fn spec_operations() -> BTreeSet<(String, String)> {
    let openapi = spec();
    let mut operations = BTreeSet::new();

    for (path, item) in openapi.paths.paths.iter() {
        for (method, present) in [
            ("get", item.get.is_some()),
            ("post", item.post.is_some()),
            ("put", item.put.is_some()),
            ("delete", item.delete.is_some()),
            ("patch", item.patch.is_some()),
        ] {
            if present {
                operations.insert((method.to_string(), path.clone()));
            }
        }
    }

    operations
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
    };
    AppState { db: pool, config }
}

fn spec() -> utoipa::openapi::OpenApi {
    app_openapi(&dummy_state())
}

/// The documented surface must stay at the audited size. Changing this number is
/// a deliberate API change: add the handler with `routes!()` and bump the count.
#[tokio::test]
async fn test_openapi_operation_count_matches_audit() {
    let operations = spec_operations();
    assert_eq!(
        operations.len(),
        65,
        "expected 65 documented operations, got {}. Operations: {:#?}",
        operations.len(),
        operations
    );
}

/// Every documented operation must be reachable and every mutation must declare
/// authentication. This replaces the previous handwritten `expected_axum_routes`
/// list: the list is now derived from the router-built spec above.
#[tokio::test]
async fn test_openapi_operations_are_complete() {
    let openapi = spec();

    let mut undocumented = Vec::new();
    let mut unauthenticated_mutations = Vec::new();

    for (path, item) in openapi.paths.paths.iter() {
        let all_ops = [
            ("get", item.get.as_ref()),
            ("post", item.post.as_ref()),
            ("put", item.put.as_ref()),
            ("delete", item.delete.as_ref()),
            ("patch", item.patch.as_ref()),
        ];

        for (method, op) in all_ops {
            let Some(op) = op else { continue };

            if op.summary.is_none() {
                undocumented.push(format!("{} {} (missing summary)", method, path));
            }

            // /signup and /login are the only public mutations (they mint tokens).
            let is_public = path == "/signup" || path == "/login";
            if method != "get" && !is_public && op.security.is_none() {
                unauthenticated_mutations.push(format!("{} {}", method, path));
            }
        }
    }

    assert!(
        undocumented.is_empty(),
        "operations missing documentation: {:#?}",
        undocumented
    );
    assert!(
        unauthenticated_mutations.is_empty(),
        "mutations without a security requirement: {:#?}",
        unauthenticated_mutations
    );
}

/// Admin imports must use the admin token scheme, not the user bearer scheme.
#[tokio::test]
async fn test_admin_imports_use_admin_api_key_scheme() {
    let openapi = spec();

    for path in ["/import", "/import/spell-classes"] {
        let item = openapi
            .paths
            .paths
            .get(path)
            .unwrap_or_else(|| panic!("{} should be documented", path));
        let op = item
            .post
            .as_ref()
            .unwrap_or_else(|| panic!("POST {} should be documented", path));
        let security = op
            .security
            .as_ref()
            .unwrap_or_else(|| panic!("POST {} should declare security", path));
        let security_json = serde_json::to_value(security).expect("security should serialize");
        assert!(
            security_json
                .as_array()
                .is_some_and(|reqs| reqs.iter().any(|r| r.get("adminApiKey").is_some())),
            "POST {} must require adminApiKey, got {}",
            path,
            security_json
        );
    }
}
