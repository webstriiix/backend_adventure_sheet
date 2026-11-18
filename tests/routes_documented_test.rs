use adventure_sheets::docs::ApiDoc;
use std::collections::HashSet;
use std::fs;
use utoipa::OpenApi;

#[test]
fn test_api_documentation_matches_routes() {
    let doc = fs::read_to_string("API_DOCUMENTATION.md")
        .expect("API_DOCUMENTATION.md should exist in project root");

    let required_routes = vec![
        ("POST", "/signup"),
        ("POST", "/login"),
        ("GET", "/characters"),
        ("POST", "/characters"),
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

#[test]
fn test_openapi_spec_structure_and_validity() {
    let openapi = ApiDoc::openapi();

    // Pastikan serialize ke JSON dan parse kembali berhasil
    let json_str = serde_json::to_string(&openapi).expect("OpenAPI spec should serialize to JSON");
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

#[test]
fn test_openapi_paths_cover_all_axum_routes() {
    let openapi = ApiDoc::openapi();

    // Daftar semua rute yang didefinisikan di routes::all_routes()
    // Catatan: route statis /check_health dan /images adalah probe/asset static
    let expected_axum_routes = vec![
        ("post", "/signup"),
        ("post", "/login"),
        ("get", "/classes"),
        ("get", "/classes/{name}/{source}"),
        ("get", "/classes/{name}/{source}/resources/{level}"),
        ("get", "/spells"),
        ("get", "/items"),
        ("get", "/feats"),
        ("get", "/monsters"),
        ("get", "/races"),
        ("get", "/races/{name}/{source}/options"),
        ("get", "/subraces"),
        ("get", "/backgrounds"),
        ("get", "/optional-features"),
        ("get", "/characters"),
        ("post", "/characters"),
        ("get", "/characters/{id}"),
        ("put", "/characters/{id}"),
        ("delete", "/characters/{id}"),
        ("get", "/characters/{id}/classes"),
        ("post", "/characters/{id}/classes"),
        ("patch", "/characters/{id}/classes/{class_id}"),
        ("get", "/characters/{id}/feats"),
        ("post", "/characters/{id}/feats"),
        ("delete", "/characters/{id}/feats/{feat_id}"),
        ("get", "/characters/{id}/spells"),
        ("post", "/characters/{id}/spells"),
        ("put", "/characters/{id}/spells/{spell_id}"),
        ("delete", "/characters/{id}/spells/{spell_id}"),
        ("get", "/characters/{id}/inventory"),
        ("post", "/characters/{id}/inventory"),
        ("put", "/characters/{id}/inventory/{inventory_id}"),
        ("delete", "/characters/{id}/inventory/{inventory_id}"),
        ("patch", "/characters/{id}/death-saves"),
        ("get", "/characters/{id}/spell-slots"),
        ("get", "/characters/{id}/spell-slots/{level}"),
        ("patch", "/characters/{id}/spell-slots/{level}"),
        ("patch", "/characters/{id}/hit-dice/{size}"),
        ("patch", "/characters/{id}/features/{feat_id}"),
        ("patch", "/characters/{id}/resources/{resource_name}"),
        ("post", "/characters/{id}/short-rest"),
        ("post", "/characters/{id}/long-rest"),
        ("get", "/characters/{id}/asi-history"),
        ("get", "/characters/{id}/progression"),
        ("get", "/characters/{id}/available-feats"),
        ("post", "/characters/{id}/asi-choice"),
        ("get", "/characters/{id}/actions"),
        ("get", "/characters/{id}/proficiencies"),
        ("post", "/characters/{id}/proficiencies"),
        ("get", "/characters/{id}/proficiencies/skills"),
        ("post", "/characters/{id}/proficiencies/batch"),
        ("patch", "/characters/{id}/proficiencies/{prof_id}"),
        ("delete", "/characters/{id}/proficiencies/{prof_id}"),
        ("post", "/characters/{id}/race-options"),
        ("get", "/races/{race_id}/lineages"),
        ("post", "/characters/{id}/race-lineage"),
        ("get", "/characters/{id}/race-lineage"),
        ("post", "/import"),
        ("post", "/import/spell-classes"),
    ];

    let mut openapi_endpoints = HashSet::new();

    for (path, path_item) in openapi.paths.paths {
        if path_item.get.is_some() {
            openapi_endpoints.insert(("get".to_string(), path.clone()));
        }
        if path_item.post.is_some() {
            openapi_endpoints.insert(("post".to_string(), path.clone()));
        }
        if path_item.put.is_some() {
            openapi_endpoints.insert(("put".to_string(), path.clone()));
        }
        if path_item.delete.is_some() {
            openapi_endpoints.insert(("delete".to_string(), path.clone()));
        }
        if path_item.patch.is_some() {
            openapi_endpoints.insert(("patch".to_string(), path.clone()));
        }
    }

    for (expected_method, expected_path) in expected_axum_routes {
        assert!(
            openapi_endpoints.contains(&(expected_method.to_string(), expected_path.to_string())),
            "Route `{} {}` is in Axum router but missing in OpenAPI spec!",
            expected_method.to_uppercase(),
            expected_path
        );
    }
}

