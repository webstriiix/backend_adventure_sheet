use crate::{
    db::AppState,
    docs::ApiDoc,
    error::ErrorResponse,
    handlers::{admin, auth, characters, classes, compendium},
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use subtle::ConstantTimeEq;
use tower_http::services::ServeDir;
use utoipa::OpenApi;
use utoipa_axum::{router::OpenApiRouter, routes};
use utoipa_swagger_ui::SwaggerUi;

/// Middleware layer for the compendium: open to everyone unless the server is
/// configured with `REQUIRE_LOGIN`.
async fn require_login_if_configured(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if state.config.require_login
        && let Err(e) = characters::extract_user_id(request.headers(), &state.config.jwt_secret)
    {
        return e.into_response();
    }
    next.run(request).await
}

async fn check_health() -> &'static str {
    "Server Good"
}

/// Middleware layer for protecting admin routes.
/// Checks `X-Admin-Token` or `Authorization: Bearer <token>` against state.config.admin_token.
/// If `admin_token` is None or empty, strictly rejects (fail-closed).
async fn require_admin_auth(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Response {
    let configured_token = match &state.config.admin_token {
        Some(token) if !token.trim().is_empty() => token.trim(),
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(ErrorResponse {
                    error: "Admin access disabled or unconfigured".into(),
                }),
            )
                .into_response();
        }
    };

    // Check X-Admin-Token header first, then Authorization Bearer
    let provided_token = if let Some(header_val) = headers.get("X-Admin-Token") {
        header_val.to_str().ok()
    } else if let Some(auth_val) = headers.get("Authorization") {
        auth_val
            .to_str()
            .ok()
            .and_then(|s| s.strip_prefix("Bearer "))
    } else {
        None
    };

    let is_valid = match provided_token {
        Some(token) => {
            let a = token.trim().as_bytes();
            let b = configured_token.as_bytes();
            a.len() == b.len() && a.ct_eq(b).into()
        }
        None => false,
    };

    if !is_valid {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                error: "Unauthorized: Invalid or missing admin token".into(),
            }),
        )
            .into_response();
    }

    next.run(request).await
}

/// Builds the full OpenApiRouter (axum routes + collected OpenAPI paths).
///
/// Every handler is registered through `routes!(...)`, so a handler that lacks a
/// `#[utoipa::path]` annotation fails to compile instead of silently drifting out
/// of the OpenAPI specification. The single source of truth for both the live
/// router and the generated spec is this function.
fn build_openapi_router(state: &AppState) -> OpenApiRouter<AppState> {
    let auth_routes = OpenApiRouter::new()
        .routes(routes!(auth::signup))
        .routes(routes!(auth::login));

    let class_routes = OpenApiRouter::new()
        .routes(routes!(classes::list_classes))
        .routes(routes!(classes::get_class_detail))
        .routes(routes!(classes::get_class_resources));

    let compendium_routes = OpenApiRouter::new()
        .routes(routes!(compendium::list_spells))
        .routes(routes!(compendium::list_items))
        .routes(routes!(compendium::list_feats))
        .routes(routes!(compendium::list_monsters))
        .routes(routes!(compendium::list_races))
        .routes(routes!(compendium::list_race_options))
        .routes(routes!(compendium::list_subraces))
        .routes(routes!(compendium::list_backgrounds))
        .routes(routes!(compendium::list_optional_features))
        .routes(routes!(compendium::get_race_lineages));

    let game_data_routes =
        class_routes
            .merge(compendium_routes)
            .route_layer(middleware::from_fn_with_state(
                state.clone(),
                require_login_if_configured,
            ));

    let char_routes = OpenApiRouter::new()
        .routes(routes!(
            characters::list_characters,
            characters::create_character
        ))
        .routes(routes!(
            characters::get_character,
            characters::update_character,
            characters::delete_character
        ))
        .routes(routes!(characters::get_character_sheet))
        // Character classes and leveling
        .routes(routes!(
            characters::list_character_classes,
            characters::add_character_class
        ))
        .routes(routes!(characters::update_character_class))
        .routes(routes!(characters::level_up_character_class))
        .routes(routes!(characters::level_down_character_class))
        .routes(routes!(characters::remove_character_class))
        // Character feats
        .routes(routes!(
            characters::list_character_feats,
            characters::add_character_feat
        ))
        .routes(routes!(characters::remove_character_feat))
        // Character spells
        .routes(routes!(
            characters::list_character_spells,
            characters::add_character_spell
        ))
        .routes(routes!(
            characters::update_character_spell,
            characters::remove_character_spell
        ))
        .routes(routes!(
            characters::update_character_spell_entry,
            characters::remove_character_spell_entry
        ))
        // Character inventory
        .routes(routes!(
            characters::list_character_inventory,
            characters::add_inventory_item
        ))
        .routes(routes!(
            characters::update_inventory_item,
            characters::remove_inventory_item
        ))
        // Resource tracking
        .routes(routes!(characters::update_death_saves))
        .routes(routes!(
            characters::get_conditions,
            characters::update_conditions
        ))
        .routes(routes!(
            characters::get_concentration,
            characters::update_concentration
        ))
        .routes(routes!(characters::get_spell_slots))
        .routes(routes!(
            characters::get_spell_slot,
            characters::update_spell_slots
        ))
        .routes(routes!(characters::get_spellcasting_slots))
        .routes(routes!(characters::update_pact_slots))
        .routes(routes!(
            characters::get_hit_dice,
            characters::update_hit_dice
        ))
        .routes(routes!(characters::update_feature_uses))
        // Generic dynamically-named resources
        .routes(routes!(characters::get_resource_uses))
        .routes(routes!(characters::update_resource_uses))
        // Rests
        .routes(routes!(characters::short_rest))
        .routes(routes!(characters::long_rest))
        // Combat: damage, heal, temp-hp, death-saves roll
        .routes(routes!(characters::apply_damage))
        .routes(routes!(characters::apply_heal))
        .routes(routes!(characters::apply_temp_hp))
        .routes(routes!(characters::roll_death_save))
        // ASI & Feats
        .routes(routes!(characters::list_asi_history))
        .routes(routes!(characters::get_progression))
        .routes(routes!(characters::preview_progression))
        .routes(routes!(
            characters::get_weapon_masteries,
            characters::set_weapon_masteries
        ))
        .routes(routes!(
            characters::get_character_optional_features,
            characters::set_character_optional_features
        ))
        .routes(routes!(characters::list_available_feats))
        .routes(routes!(characters::choose_asi_or_feat))
        // Actions
        .routes(routes!(characters::get_character_actions))
        // Character proficiencies
        .routes(routes!(
            characters::list_character_proficiencies,
            characters::add_character_proficiency
        ))
        .routes(routes!(characters::list_character_skills_only))
        .routes(routes!(characters::add_character_proficiencies_batch))
        .routes(routes!(
            characters::update_character_proficiency,
            characters::remove_character_proficiency
        ))
        // Race options & lineages
        .routes(routes!(characters::add_character_race_option))
        .routes(routes!(
            characters::select_race_lineage,
            characters::get_character_race_lineage
        ));

    let admin_routes = OpenApiRouter::new()
        .routes(routes!(admin::trigger_import))
        .routes(routes!(admin::trigger_import_spell_classes))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_admin_auth,
        ))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024)); // 50MB for large JSON imports

    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .merge(auth_routes)
        .merge(game_data_routes)
        .merge(char_routes)
        .merge(admin_routes)
}

/// Returns the composed [`axum::Router`] and the matching [`utoipa::openapi::OpenApi`].
///
/// Both halves come from the same `OpenApiRouter`, so the registered routes and the
/// documented operations can never drift apart.
pub fn all_routes_with_openapi(state: &AppState) -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let image_dir = std::env::var("IMAGE_ASSETS_DIR")
        .unwrap_or_else(|_| "adventure_sheet_json/img".to_string());

    let (router, openapi) = build_openapi_router(state).split_for_parts();

    let mut router = router
        .route("/check_health", get(check_health))
        .nest_service("/images", ServeDir::new(image_dir));

    if state.config.enable_swagger {
        router = router
            .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", openapi.clone()));
    }

    (router, openapi)
}

/// Returns the fully documented OpenAPI specification (paths included).
///
/// This is the canonical spec source for tests and tooling: it is produced by the
/// same `OpenApiRouter` that serves live traffic.
pub fn app_openapi(state: &AppState) -> utoipa::openapi::OpenApi {
    all_routes_with_openapi(state).1
}

/// Router-only convenience wrapper (Swagger UI included when enabled).
pub fn all_routes(state: &AppState) -> Router<AppState> {
    all_routes_with_openapi(state).0
}
