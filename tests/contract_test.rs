//! Contract tests: real HTTP requests validated against the OpenAPI document.
//!
//! For every documented operation we send at least one success request and one
//! error request through the live router, then validate the response body against
//! the JSON schema taken from `routes::app_openapi()` (the same document served at
//! `/api-docs/openapi.json`). `$ref: "#/components/schemas/..."` is resolved by
//! using the whole OpenAPI document as the schema root.

mod common;

use adventure_sheets::routes::app_openapi;
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use common::TestApp;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::BTreeSet;
use tower::ServiceExt;

fn spec_state(pool: sqlx::PgPool) -> adventure_sheets::db::AppState {
    adventure_sheets::db::AppState {
        db: pool,
        config: adventure_sheets::config::Config {
            database_url: "postgres://never".to_string(),
            jwt_secret: "test-secret".to_string(),
            port: 8080,
            enable_swagger: true,
            admin_token: Some("test-admin-token-12345".to_string()),
            enable_signup: true,
            require_login: false,
        },
    }
}

fn live_spec_operations() -> BTreeSet<String> {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://user:password@localhost:5432/never_connected")
        .expect("lazy pool");
    let spec = app_openapi(&spec_state(pool));

    let mut out = BTreeSet::new();
    for (path, item) in spec.paths.paths.iter() {
        for (m, present) in [
            ("get", item.get.is_some()),
            ("post", item.post.is_some()),
            ("put", item.put.is_some()),
            ("delete", item.delete.is_some()),
            ("patch", item.patch.is_some()),
        ] {
            if present {
                out.insert(format!("{m} {path}"));
            }
        }
    }
    out
}

/// Validates `body` against the response schema for `status` of `operation`.
fn validate_response(
    openapi: &Value,
    operation: &str,
    status: u16,
    body: &[u8],
) -> Result<(), String> {
    let (method, path) = operation
        .split_once(' ')
        .ok_or_else(|| format!("invalid operation key `{operation}`"))?;

    let op = openapi["paths"]
        .get(path)
        .ok_or_else(|| format!("path `{path}` not in spec"))?
        .get(method)
        .ok_or_else(|| format!("method `{method}` not in spec for `{path}`"))?;

    let response = op["responses"].get(status.to_string()).ok_or_else(|| {
        format!(
            "operation `{operation}` does not document status {status}; documented: {:?}",
            op["responses"]
                .as_object()
                .map(|m| m.keys().collect::<Vec<_>>())
        )
    })?;

    let Some(content) = response
        .get("content")
        .and_then(|c| c.get("application/json"))
    else {
        if body.is_empty() {
            return Ok(());
        }
        return Err(format!(
            "`{operation}` status {status} has no JSON content schema but body was {} bytes",
            body.len()
        ));
    };

    let schema = content
        .get("schema")
        .ok_or_else(|| format!("`{operation}` status {status} has content but no schema"))?;

    let instance: Value = serde_json::from_slice(body)
        .map_err(|e| format!("`{operation}` status {status} body is not valid JSON: {e}"))?;

    // jsonschema resolves `$ref` against the document root, so nest the components.
    let mut root = schema.clone();
    if let (Some(obj), Some(components)) = (root.as_object_mut(), openapi.get("components")) {
        obj.insert("components".to_string(), components.clone());
    }

    jsonschema::validator_for(&root)
        .map_err(|e| format!("`{operation}` status {status} has an invalid JSON schema: {e}"))?
        .validate(&instance)
        .map_err(|e| {
            format!(
                "`{operation}` status {status} body does not match schema: {e}\nbody: {}",
                String::from_utf8_lossy(body)
            )
        })
}

fn build_request(
    method: &Method,
    path: &str,
    body: Option<&str>,
    bearer: Option<&str>,
    admin_auth: bool,
) -> Request<Body> {
    let mut builder = Request::builder().method(method.clone()).uri(path);

    if let Some(token) = bearer {
        builder = if admin_auth {
            builder.header("x-admin-token", token)
        } else {
            builder.header("authorization", format!("Bearer {token}"))
        };
    }

    match body {
        Some(b) => builder
            .header("content-type", "application/json")
            .body(Body::from(b.to_string()))
            .expect("request"),
        None => builder.body(Body::empty()).expect("request"),
    }
}

/// A single operation's success + error request pair.
struct Case {
    /// `"<method> <openapi path>"`, exactly as registered in the spec.
    operation: String,
    method: Method,
    success_path: String,
    success_body: Option<String>,
    error_path: String,
    error_body: Option<String>,
    error_status: u16,
    /// Reserved for responses that are not plain JSON (e.g. NDJSON). Every
    /// documented operation currently answers JSON, so no case sets it.
    #[allow(dead_code)]
    skip_schema: Option<&'static str>,
    /// Use `X-Admin-Token` instead of the user bearer token.
    admin_auth: bool,
}

/// Full fixture graph needed for character mutation success cases:
/// source -> class/spell/feat/item, user, character, and a level-5 class link.
const ASI_LEVEL: i32 = 4;

struct Fixtures {
    user_id: uuid::Uuid,
    cid: String,
    class_id: i32,
    multiclass_id: i32,
    prereq_fail_class_id: i32,
    pact_class_id: i32,
    spell_id: i32,
    feat_id: i32,
    item_id: i32,
    race_id: i32,
    race_option_id: i32,
    race_lineage_id: i32,
    delete_feat_id: i32,
    /// Spell entries backing the PATCH and DELETE spell-entries success cases.
    patch_entry_id: i64,
    delete_entry_id: i64,
}

async fn setup_fixtures(app: &TestApp, user_id: uuid::Uuid, username: &str) -> Fixtures {
    let source_id = common::seed_source(&app.pool, "contract-src", "Contract Source").await;
    let class_id = common::seed_class(&app.pool, "ContractWizard", source_id).await;
    let multiclass_id = common::seed_class(&app.pool, "ContractFighter", source_id).await;
    let prereq_fail_class_id: i32 = sqlx::query_scalar(
        "INSERT INTO classes (name, source_id, hit_die, primary_ability_groups) VALUES ($1, $2, 8, '[[\"dex\", \"wis\"]]') \
         ON CONFLICT (name, source_id) DO UPDATE SET hit_die = EXCLUDED.hit_die RETURNING id",
    )
    .bind("ContractMonkPrereq")
    .bind(source_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed prereq class");
    // A Pact Magic class backs the PATCH pact-slots case.
    let pact_class_id: i32 = sqlx::query_scalar(
        "INSERT INTO classes (name, source_id, hit_die, caster_progression, class_table) \
         VALUES ($1, $2, 10, 'pact', $3::jsonb) \
         ON CONFLICT (name, source_id) DO UPDATE SET class_table = EXCLUDED.class_table RETURNING id",
    )
    .bind("ContractWarlock")
    .bind(source_id)
    .bind(
        r#"[{"rows":[[1,2,2,1,1],[3,2,3,2,1],[3,2,4,2,2],[3,3,5,2,2],[5,3,6,2,3],[5,3,7,2,3],[6,3,8,2,4],[6,3,9,2,4],[7,3,10,2,5],[7,4,10,2,5],[7,4,11,3,5],[8,4,11,3,5],[8,4,12,3,5],[8,4,12,3,5],[9,4,13,3,5],[9,4,13,3,5],[9,4,14,4,5],[10,4,14,4,5],[10,4,15,4,5],[10,4,15,4,5]]}]"#,
    )
    .fetch_one(&app.pool)
    .await
    .expect("seed pact class");
    let spell_id = common::seed_spell(&app.pool, "ContractBolt", source_id, 0, "evocation").await;
    let feat_id = common::seed_feat(&app.pool, "ContractTough", source_id).await;
    // A second feat backs the DELETE case so it cannot consume the row that the
    // PATCH case updates.
    let delete_feat_id = common::seed_feat(&app.pool, "ContractSecondTough", source_id).await;

    let item_id: i32 = sqlx::query_scalar(
        "INSERT INTO items (name, source_id, type) VALUES ($1, $2, 'G') \
         ON CONFLICT (name, source_id) DO UPDATE SET type = EXCLUDED.type RETURNING id",
    )
    .bind("ContractRock")
    .bind(source_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed item");

    // A race is required by the race-options and race-lineage endpoints, which
    // check the selection against the character's own race.
    let race_id: i32 = sqlx::query_scalar(
        "INSERT INTO races (name, source_id) VALUES ($1, $2) \
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind("ContractRace")
    .bind(source_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed race");

    let race_option_id: i32 = sqlx::query_scalar(
        "INSERT INTO race_options (race_id, source_id, option_type, choices, min_choose, max_choose) \
         VALUES ($1, $2, 'skill', $3::jsonb, 1, 1) RETURNING id",
    )
    .bind(race_id)
    .bind(source_id)
    .bind(r#"["ContractSkill"]"#)
    .fetch_one(&app.pool)
    .await
    .expect("seed race option");

    let race_lineage_id: i32 = sqlx::query_scalar(
        "INSERT INTO race_lineages (race_id, source_id, lineage_name, lineage_type) \
         VALUES ($1, $2, 'ContractLineage', 'subrace') RETURNING id",
    )
    .bind(race_id)
    .bind(source_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed race lineage");

    let cid = common::create_test_character(&app.pool, user_id, username).await;

    sqlx::query("UPDATE characters SET race_id = $1 WHERE id = $2")
        .bind(race_id)
        .bind(cid)
        .execute(&app.pool)
        .await
        .expect("attach race to character");

    sqlx::query(
        "INSERT INTO character_feats (character_id, feat_id, uses_remaining, uses_max, source_type) \
         VALUES ($1, $2, 3, 3, 'level') ON CONFLICT DO NOTHING",
    )
    .bind(cid)
    .bind(feat_id)
    .execute(&app.pool)
    .await
    .expect("link feat");

    sqlx::query(
        "INSERT INTO character_feats (character_id, feat_id, uses_remaining, uses_max, source_type) \
         VALUES ($1, $2, 1, 1, 'level') ON CONFLICT DO NOTHING",
    )
    .bind(cid)
    .bind(delete_feat_id)
    .execute(&app.pool)
    .await
    .expect("link delete-target feat");

    // Level 4 makes the first ASI level reachable, spell slots and feature uses a place to land.
    sqlx::query(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) \
         VALUES ($1, $2, $3, true) ON CONFLICT (character_id, class_id) DO NOTHING",
    )
    .bind(cid)
    .bind(class_id)
    .bind(ASI_LEVEL)
    .execute(&app.pool)
    .await
    .expect("link class");

    let entry_spell_id =
        common::seed_spell(&app.pool, "ContractEntryBolt", source_id, 0, "evocation").await;
    let delete_entry_spell_id = common::seed_spell(
        &app.pool,
        "ContractDeleteEntryBolt",
        source_id,
        0,
        "evocation",
    )
    .await;
    let patch_entry_id: i64 = sqlx::query_scalar(
        "INSERT INTO character_spells (character_id, spell_id, source_type) \
         VALUES ($1, $2, 'manual') RETURNING id",
    )
    .bind(cid)
    .bind(entry_spell_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed patch spell entry");
    let delete_entry_id: i64 = sqlx::query_scalar(
        "INSERT INTO character_spells (character_id, spell_id, source_type) \
         VALUES ($1, $2, 'manual') RETURNING id",
    )
    .bind(cid)
    .bind(delete_entry_spell_id)
    .fetch_one(&app.pool)
    .await
    .expect("seed delete spell entry");

    Fixtures {
        user_id,
        cid: cid.to_string(),
        patch_entry_id,
        delete_entry_id,
        class_id,
        multiclass_id,
        prereq_fail_class_id,
        pact_class_id,
        spell_id,
        feat_id,
        item_id,
        race_id,
        race_option_id,
        race_lineage_id,
        delete_feat_id,
    }
}

async fn build_cases(app: &TestApp, token: &str, fx: &Fixtures) -> Vec<Case> {
    let cid = fx.cid.as_str();
    let _ = (app, token);
    let mut cases: Vec<Case> = Vec::new();

    let mut push = |operation: &str,
                    method: Method,
                    success_path: String,
                    success_body: Option<String>,
                    error_path: String,
                    error_body: Option<String>,
                    error_status: u16| {
        let error_path_ok = error_path.clone();
        cases.push(Case {
            operation: operation.to_string(),
            method,
            success_path,
            success_body,
            error_path: error_path_ok,
            error_body,
            error_status,
            skip_schema: None,
            admin_auth: false,
        });
    };

    // ---------- auth ----------
    push(
        "post /signup",
        Method::POST,
        "/signup".into(),
        Some(r#"{"username":"contract_signup","email":"contract_signup@test.com","password":"password123"}"#.into()),
        "/signup".into(),
        Some(r#"{"username":"x","email":"bad","password":"y"}"#.into()),
        400,
    );
    push(
        "post /login",
        Method::POST,
        "/login".into(),
        Some(r#"{"email":"contract_user@test.com","password":"password123"}"#.into()),
        "/login".into(),
        Some(r#"{"email":"contract_user@test.com","password":"wrong"}"#.into()),
        401,
    );

    // ---------- compendium: single-resource endpoints have a 404 case ----------
    push(
        "get /classes/{name}/{source}",
        Method::GET,
        "/classes/ContractWizard/contract-src".into(),
        None,
        "/classes/NoSuchClass/no-such-source".into(),
        None,
        404,
    );
    push(
        "get /classes/{name}/{source}/resources/{level}",
        Method::GET,
        "/classes/ContractWizard/contract-src/resources/1".into(),
        None,
        "/classes/NoSuchClass/no-such-source/resources/1".into(),
        None,
        404,
    );
    push(
        "get /races/{name}/{source}/options",
        Method::GET,
        "/races/ContractRace/contract-src/options".into(),
        None,
        "/races/NoSuchRace/no-such-source/options".into(),
        None,
        404,
    );
    // This endpoint has no true 404 branch: `race_lineages` is queried directly by
    // `race_id` with no existence check, so an unknown id is indistinguishable
    // from a race that simply has no lineages — both yield `200 []`. The error
    // case therefore exercises the empty-but-valid response.
    push(
        "get /races/{race_id}/lineages",
        Method::GET,
        format!("/races/{}/lineages", fx.race_id),
        None,
        "/races/999999/lineages".into(),
        None,
        200,
    );

    // ---------- compendium: collection endpoints always 200 ----------
    for (op, path) in [
        ("get /classes", "/classes"),
        ("get /spells", "/spells"),
        ("get /items", "/items"),
        ("get /feats", "/feats"),
        ("get /monsters", "/monsters"),
        ("get /races", "/races"),
        ("get /subraces", "/subraces"),
        ("get /backgrounds", "/backgrounds"),
        ("get /optional-features", "/optional-features"),
    ] {
        push(op, Method::GET, path.into(), None, path.into(), None, 200);
    }

    // ---------- character CRUD ----------
    push(
        "get /characters",
        Method::GET,
        "/characters".into(),
        None,
        "/characters".into(),
        None,
        200,
    );
    push(
        "post /characters",
        Method::POST,
        "/characters".into(),
        Some(
            r#"{"name":"ContractHero","class_id":1,"race_id":null,"subrace_id":null,"background_id":null,"str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10,"bonus_feat_id":null,"background_feat_id":null,"languages":null}"#.into(),
        ),
        "/characters".into(),
        Some(r#"{"name":"","class_id":1,"str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10}"#.into()),
        400,
    );
    push(
        "get /characters/{id}",
        Method::GET,
        format!("/characters/{cid}"),
        None,
        "/characters/not-a-uuid".into(),
        None,
        400,
    );
    push(
        "put /characters/{id}",
        Method::PUT,
        format!("/characters/{cid}"),
        // `UpdateCharacter` has no `Default`, so every required scalar must be
        // present; `Option` fields may be omitted.
        Some(format!(
            r#"{{"name":"ContractHero2","experience_pts":0,"str":10,"dex":10,"con":10,
                    "int":10,"wis":10,"cha":10,"max_hp":20,"current_hp":20,"temp_hp":0,
                    "race_id":{}}}"#,
            fx.race_id
        )),
        "/characters/not-a-uuid".into(),
        Some(r#"{"name":"x"}"#.into()),
        400,
    );
    // Deleting the shared fixture would break every later case, so the success
    // case runs against a disposable character created for this purpose only.
    let disposable = common::create_test_character(&app.pool, fx.user_id, "Disposable").await;
    push(
        "delete /characters/{id}",
        Method::DELETE,
        format!("/characters/{disposable}"),
        None,
        "/characters/00000000-0000-0000-0000-0000000000ff".into(),
        None,
        404,
    );

    // The Pact Magic PATCH needs a character that actually owns a Pact Magic
    // class, so it gets its own character.
    let pact_character = common::create_test_character(&app.pool, fx.user_id, "PactHolder").await;
    sqlx::query(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) \
         VALUES ($1, $2, 3, true) ON CONFLICT (character_id, class_id) DO NOTHING",
    )
    .bind(pact_character)
    .bind(fx.pact_class_id)
    .execute(&app.pool)
    .await
    .expect("link pact class");
    push(
        "patch /characters/{id}/spellcasting/pact-slots",
        Method::PATCH,
        format!("/characters/{pact_character}/spellcasting/pact-slots"),
        Some(r#"{"expended":1}"#.to_string()),
        format!("/characters/{pact_character}/spellcasting/pact-slots"),
        Some(r#"{"expended":99}"#.to_string()),
        400,
    );

    // ---------- character sub-resource reads: 200 vs 404 (unknown character) ----------
    for (op, suffix) in [
        ("get /characters/{id}/classes", "classes"),
        ("get /characters/{id}/feats", "feats"),
        ("get /characters/{id}/spells", "spells"),
        ("get /characters/{id}/inventory", "inventory"),
        ("get /characters/{id}/spell-slots", "spell-slots"),
        ("get /characters/{id}/spell-slots/{level}", "spell-slots/1"),
        (
            "get /characters/{id}/spellcasting/slots",
            "spellcasting/slots",
        ),
        ("get /characters/{id}/hit-dice", "hit-dice"),
        ("get /characters/{id}/resources", "resources"),
        ("get /characters/{id}/sheet", "sheet"),
        ("get /characters/{id}/asi-history", "asi-history"),
        ("get /characters/{id}/progression", "progression"),
        ("get /characters/{id}/available-feats", "available-feats"),
        ("get /characters/{id}/actions", "actions"),
        ("get /characters/{id}/proficiencies", "proficiencies"),
        (
            "get /characters/{id}/proficiencies/skills",
            "proficiencies/skills",
        ),
        ("get /characters/{id}/race-lineage", "race-lineage"),
    ] {
        push(
            op,
            Method::GET,
            format!("/characters/{cid}/{suffix}"),
            None,
            format!("/characters/00000000-0000-0000-0000-0000000000ff/{suffix}"),
            None,
            404,
        );
    }

    push(
        "post /progression/preview",
        Method::POST,
        "/progression/preview".to_string(),
        Some(r#"{"classes":[]}"#.to_string()),
        "/progression/preview".to_string(),
        Some("{}".to_string()),
        422,
    );

    push(
        "get /characters/{id}/weapon-masteries",
        Method::GET,
        format!("/characters/{cid}/weapon-masteries"),
        None,
        "/characters/00000000-0000-0000-0000-0000000000ff/weapon-masteries".to_string(),
        None,
        404,
    );

    push(
        "put /characters/{id}/weapon-masteries",
        Method::PUT,
        format!("/characters/{cid}/weapon-masteries"),
        Some(r#"{"masteries":[{"mastery_name":"Dagger (Nick)","source_level":1}]}"#.to_string()),
        format!("/characters/{cid}/weapon-masteries"),
        Some("{}".to_string()),
        422,
    );

    push(
        "get /characters/{id}/optional-features",
        Method::GET,
        format!("/characters/{cid}/optional-features"),
        None,
        "/characters/00000000-0000-0000-0000-0000000000ff/optional-features".to_string(),
        None,
        404,
    );

    push(
        "put /characters/{id}/optional-features",
        Method::PUT,
        format!("/characters/{cid}/optional-features"),
        Some(r#"{"features":[]}"#.to_string()),
        format!("/characters/{cid}/optional-features"),
        Some("{}".to_string()),
        422,
    );

    push(
        "post /characters/{id}/classes",
        Method::POST,
        format!("/characters/{cid}/classes"),
        Some(format!(r#"{{"class_id":{}}}"#, fx.multiclass_id)),
        format!("/characters/{cid}/classes"),
        Some(format!(r#"{{"class_id":{}}}"#, fx.prereq_fail_class_id)),
        400,
    );

    // ---------- character mutations: 200 vs 404 (unknown character) ----------
    let mutation_cases: Vec<(&str, Method, String, Option<String>, u16)> = vec![
        (
            "post /characters/{id}/classes/{class_id}/level-up",
            Method::POST,
            format!("classes/{}/level-up", fx.class_id),
            Some(r#"{"hp_method":"average"}"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/classes/{class_id}",
            Method::PATCH,
            format!("classes/{}", fx.class_id),
            Some(r#"{"level":2}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/classes/{class_id}/level-down",
            Method::POST,
            format!("classes/{}/level-down", fx.class_id),
            Some(r#"{"level":1}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/feats",
            Method::POST,
            "feats".to_string(),
            Some(format!(r#"{{"feat_id":{}}}"#, fx.feat_id)),
            404,
        ),
        (
            "delete /characters/{id}/feats/{feat_id}",
            Method::DELETE,
            format!("feats/{}", fx.delete_feat_id),
            None,
            404,
        ),
        (
            "post /characters/{id}/spells",
            Method::POST,
            "spells".to_string(),
            Some(format!(
                r#"{{"spell_id":{},"is_prepared":true}}"#,
                fx.spell_id
            )),
            404,
        ),
        (
            "put /characters/{id}/spells/{spell_id}",
            Method::PUT,
            format!("spells/{}", fx.spell_id),
            Some(r#"{"is_prepared":false}"#.to_string()),
            404,
        ),
        (
            "delete /characters/{id}/spells/{spell_id}",
            Method::DELETE,
            format!("spells/{}", fx.spell_id),
            None,
            404,
        ),
        (
            "patch /characters/{id}/spell-entries/{entry_id}",
            Method::PATCH,
            format!("spell-entries/{}", fx.patch_entry_id),
            Some(r#"{"is_prepared":true}"#.to_string()),
            404,
        ),
        (
            "delete /characters/{id}/spell-entries/{entry_id}",
            Method::DELETE,
            format!("spell-entries/{}", fx.delete_entry_id),
            None,
            404,
        ),
        (
            "post /characters/{id}/inventory",
            Method::POST,
            "inventory".to_string(),
            Some(format!(r#"{{"item_id":{},"quantity":1}}"#, fx.item_id)),
            404,
        ),
        (
            "put /characters/{id}/inventory/{inventory_id}",
            Method::PUT,
            "inventory/1".to_string(),
            Some(r#"{"quantity":2}"#.to_string()),
            404,
        ),
        (
            "delete /characters/{id}/inventory/{inventory_id}",
            Method::DELETE,
            "inventory/1".to_string(),
            None,
            404,
        ),
        (
            "patch /characters/{id}/death-saves",
            Method::PATCH,
            "death-saves".to_string(),
            Some(r#"{"successes":1,"failures":0}"#.to_string()),
            404,
        ),
        (
            "get /characters/{id}/conditions",
            Method::GET,
            "conditions".to_string(),
            None,
            404,
        ),
        (
            "put /characters/{id}/conditions",
            Method::PUT,
            "conditions".to_string(),
            Some(r#"{"conditions":["Poisoned"]}"#.to_string()),
            404,
        ),
        (
            "get /characters/{id}/concentration",
            Method::GET,
            "concentration".to_string(),
            None,
            404,
        ),
        (
            "put /characters/{id}/concentration",
            Method::PUT,
            "concentration".to_string(),
            Some(r#"{"spell_id":null}"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/spell-slots/{level}",
            Method::PATCH,
            "spell-slots/1".to_string(),
            Some(r#"{"expended":1}"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/hit-dice/{size}",
            Method::PATCH,
            // `setup_fixtures` seeds a class with hit_die = 10, so d10 is the only
            // die size the fixture character owns; PATCH validates ownership.
            "hit-dice/10".to_string(),
            Some(r#"{"expended":1}"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/features/{feat_id}",
            Method::PATCH,
            format!("features/{}", fx.feat_id),
            Some(r#"{"uses_remaining":2}"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/resources/{resource_name}",
            Method::PATCH,
            "resources/sorcery_points".to_string(),
            Some(r#"{"uses_remaining":3}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/short-rest",
            Method::POST,
            "short-rest".to_string(),
            Some(r#"{"healing":"none","hit_dice":[]}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/long-rest",
            Method::POST,
            "long-rest".to_string(),
            None,
            404,
        ),
        (
            "post /characters/{id}/asi-choice",
            Method::POST,
            "asi-choice".to_string(),
            Some(format!(r#"{{"bump_str":2,"gained_at_level":{ASI_LEVEL}}}"#)),
            404,
        ),
        (
            "post /characters/{id}/proficiencies",
            Method::POST,
            "proficiencies".to_string(),
            Some(r#"{"category":"skill","name":"Athletics"}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/proficiencies/batch",
            Method::POST,
            "proficiencies/batch".to_string(),
            Some(r#"[{"category":"skill","name":"Stealth"}]"#.to_string()),
            404,
        ),
        (
            "patch /characters/{id}/proficiencies/{prof_id}",
            Method::PATCH,
            "proficiencies/1".to_string(),
            Some(r#"{"proficiency_type":"expertise"}"#.to_string()),
            404,
        ),
        (
            "delete /characters/{id}/proficiencies/{prof_id}",
            Method::DELETE,
            "proficiencies/1".to_string(),
            None,
            404,
        ),
        (
            "post /characters/{id}/race-options",
            Method::POST,
            "race-options".to_string(),
            Some(format!(
                r#"{{"race_option_id":{},"selection":"ContractSkill"}}"#,
                fx.race_option_id
            )),
            404,
        ),
        (
            "post /characters/{id}/damage",
            Method::POST,
            "damage".to_string(),
            Some(r#"{"amount":5}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/heal",
            Method::POST,
            "heal".to_string(),
            Some(r#"{"amount":5}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/temp-hp",
            Method::POST,
            "temp-hp".to_string(),
            Some(r#"{"amount":5}"#.to_string()),
            404,
        ),
        (
            "post /characters/{id}/race-lineage",
            Method::POST,
            "race-lineage".to_string(),
            Some(format!(r#"{{"race_lineage_id":{}}}"#, fx.race_lineage_id)),
            404,
        ),
    ];

    for (op, method, suffix, body, err_status) in mutation_cases {
        push(
            op,
            method.clone(),
            format!("/characters/{cid}/{suffix}"),
            body.clone(),
            format!("/characters/00000000-0000-0000-0000-0000000000ff/{suffix}"),
            body,
            err_status,
        );
    }

    // Removing a class needs a secondary class: the "post /characters/{id}/classes" case
    // above has just attached the multiclass, so it can be removed here.
    push(
        "delete /characters/{id}/classes/{class_id}",
        Method::DELETE,
        format!("/characters/{cid}/classes/{}", fx.multiclass_id),
        None,
        format!(
            "/characters/00000000-0000-0000-0000-0000000000ff/classes/{}",
            fx.multiclass_id
        ),
        None,
        404,
    );

    // For rolling death saves, the character must be dying (current_hp = 0, not dead).
    let dying_character = common::create_test_character(&app.pool, fx.user_id, "DyingHero").await;
    sqlx::query!(
        "UPDATE characters SET current_hp = 0 WHERE id = $1",
        dying_character
    )
    .execute(&app.pool)
    .await
    .unwrap();

    push(
        "post /characters/{id}/death-saves/roll",
        Method::POST,
        format!("/characters/{dying_character}/death-saves/roll"),
        Some(r#"{"roll":10}"#.to_string()),
        "/characters/00000000-0000-0000-0000-0000000000ff/death-saves/roll".to_string(),
        Some(r#"{"roll":10}"#.to_string()),
        404,
    );

    // ---------- admin imports ----------
    cases.push(Case {
        operation: "post /import".to_string(),
        method: Method::POST,
        success_path: "/import".into(),
        success_body: Some(
            r#"{"spells":[],"classes":[],"races":[],"items":[],"feats":[],"backgrounds":[]}"#
                .into(),
        ),
        error_path: "/import".into(),
        error_body: Some("{ not json }".into()),
        error_status: 422,
        skip_schema: None,
        admin_auth: true,
    });
    cases.push(Case {
        operation: "post /import/spell-classes".to_string(),
        method: Method::POST,
        success_path: "/import/spell-classes".into(),
        // The importer parses a top-level object keyed by source slug; `[]` is
        // rejected by `as_object()` and surfaces as a 500. An empty object is
        // the minimal *valid* payload that exercises the success path.
        success_body: Some("{}".into()),
        error_path: "/import/spell-classes".into(),
        error_body: Some("{ not json }".into()),
        error_status: 422,
        skip_schema: None,
        admin_auth: true,
    });

    cases
}

#[sqlx::test(migrations = "./migrations")]
async fn test_every_documented_operation_has_a_contract_case(pool: PgPool) {
    let live = live_spec_operations();

    let app = TestApp::new(pool.clone());
    let (user_id, token) =
        common::create_test_user(&app.pool, "contract_cover_user", common::TEST_JWT_SECRET).await;
    let fx = setup_fixtures(&app, user_id, "CoverHero").await;
    let cases = build_cases(&app, &token, &fx).await;

    let covered: BTreeSet<String> = cases.iter().map(|c| c.operation.clone()).collect();

    let missing: Vec<&String> = live.difference(&covered).collect();
    let stale: Vec<&String> = covered.difference(&live).collect();

    assert!(
        stale.is_empty(),
        "contract cases reference operations that no longer exist in the spec: {:#?}",
        stale
    );
    assert!(
        missing.is_empty(),
        "documented operations without a contract case ({} of {} covered): {:#?}",
        covered.len(),
        live.len(),
        missing
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn test_contract_success_and_error_responses_match_spec(pool: PgPool) {
    let app = TestApp::new(pool);
    let (user_id, token) =
        common::create_test_user(&app.pool, "contract_user", common::TEST_JWT_SECRET).await;
    let fx = setup_fixtures(&app, user_id, "ContractHero").await;

    let openapi =
        serde_json::to_value(app_openapi(&spec_state(app.pool.clone()))).expect("spec to json");

    let cases = build_cases(&app, &token, &fx).await;
    let admin_token = "test-admin-token-12345";
    let auth_value = |case: &Case| -> String {
        if case.admin_auth {
            admin_token.to_string()
        } else {
            token.clone()
        }
    };

    let mut failures = Vec::new();
    let mut checked = 0usize;

    for case in &cases {
        let auth = auth_value(case);

        // ---- success request ----
        let req = build_request(
            &case.method,
            &case.success_path,
            case.success_body.as_deref(),
            Some(auth.as_str()),
            case.admin_auth,
        );
        let resp = app.router.clone().oneshot(req).await.expect("router call");
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 16 * 1024 * 1024)
            .await
            .expect("read body");

        if !status.is_success() {
            failures.push(format!(
                "`{}` success case {} got {status}: {}",
                case.operation,
                case.success_path,
                String::from_utf8_lossy(&bytes)
            ));
        } else {
            match validate_response(&openapi, &case.operation, status.as_u16(), &bytes) {
                Ok(()) => checked += 1,
                Err(e) => failures.push(e),
            }
        }

        // ---- error request ----
        let req = build_request(
            &case.method,
            &case.error_path,
            case.error_body.as_deref(),
            Some(auth.as_str()),
            case.admin_auth,
        );
        let resp = app.router.clone().oneshot(req).await.expect("router call");
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 16 * 1024 * 1024)
            .await
            .expect("read body");

        let expected = StatusCode::from_u16(case.error_status).unwrap();
        if status != expected {
            failures.push(format!(
                "`{}` error case expected {expected}, got {status}: {}",
                case.operation,
                String::from_utf8_lossy(&bytes)
            ));
        } else {
            match validate_response(&openapi, &case.operation, status.as_u16(), &bytes) {
                Ok(()) => checked += 1,
                Err(e) => failures.push(e),
            }
        }
    }

    // Also test 400 Bad Request on invalid death saves (successes out of range)
    let bad_death_saves_req = build_request(
        &Method::PATCH,
        &format!("/characters/{}/death-saves", fx.cid),
        Some(r#"{"successes":5}"#),
        Some(&token),
        false,
    );
    let resp = app
        .router
        .clone()
        .oneshot(bad_death_saves_req)
        .await
        .expect("router call");
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .expect("read body");
    match validate_response(&openapi, "patch /characters/{id}/death-saves", 400, &bytes) {
        Ok(()) => checked += 1,
        Err(e) => failures.push(e),
    }

    // Also test 409 Conflict on duplicate signup in contract test
    let dup_signup_req = build_request(
        &Method::POST,
        "/signup",
        Some(
            r#"{"username":"contract_user","email":"contract_user@test.com","password":"password123"}"#,
        ),
        None,
        false,
    );
    let resp = app
        .router
        .clone()
        .oneshot(dup_signup_req)
        .await
        .expect("router call");
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .expect("read body");
    match validate_response(&openapi, "post /signup", 409, &bytes) {
        Ok(()) => checked += 1,
        Err(e) => failures.push(e),
    }

    // Also test 400 Bad Request on long-rest when character has 0 HP
    let cid_uuid: uuid::Uuid = fx.cid.parse().unwrap();
    sqlx::query!(
        "UPDATE characters SET current_hp = 0 WHERE id = $1",
        cid_uuid
    )
    .execute(&app.pool)
    .await
    .unwrap();

    let long_rest_0hp_req = build_request(
        &Method::POST,
        &format!("/characters/{}/long-rest", fx.cid),
        None,
        Some(&token),
        false,
    );
    let resp = app
        .router
        .clone()
        .oneshot(long_rest_0hp_req)
        .await
        .expect("router call");
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .expect("read body");
    match validate_response(&openapi, "post /characters/{id}/long-rest", 400, &bytes) {
        Ok(()) => checked += 1,
        Err(e) => failures.push(e),
    }

    assert!(
        failures.is_empty(),
        "{} contract violation(s) across {checked} validated response(s):\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
    assert!(checked > 0, "no responses were validated");
}
