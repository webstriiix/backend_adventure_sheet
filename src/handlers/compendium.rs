use crate::error::{AppError, ErrorResponse};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;

use crate::{
    db::AppState,
    error::Result,
    models::{
        backgrounds::Background,
        feats::Feat,
        items::Item,
        monsters::Monster,
        optional_features::OptionalFeature,
        races::{Race, Subrace},
        spells::Spell,
    },
};

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct ListQuery {
    pub name: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct OptionalFeatureQuery {
    pub name: Option<String>,
    pub source: Option<String>,
    pub feature_type: Option<String>,
}

// Spells
#[utoipa::path(
    get,
    path = "/spells",
    tag = "compendium",
    summary = "List spells with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of spells", body = Vec<Spell>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_spells(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Spell>>> {
    let rows = sqlx::query_as!(
        Spell,
        r#"
        SELECT
            s.*,
            src.slug AS "source_slug",
            src.full_name AS "source_name",
            COALESCE(
                (SELECT jsonb_agg(
                            jsonb_build_object('id', c.id, 'name', c.name, 'source', cs.slug)
                            ORDER BY c.name, cs.slug)
                 FROM spell_classes sc
                 JOIN classes c ON c.id = sc.class_id
                 JOIN sources cs ON cs.id = c.source_id
                 WHERE sc.spell_id = s.id),
                '[]'::jsonb
            ) AS "classes!"
        FROM spells s
        JOIN sources src ON src.id = s.source_id
        WHERE ($1::text IS NULL OR s.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY s.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

//  Items
#[utoipa::path(
    get,
    path = "/items",
    tag = "compendium",
    summary = "List items with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of items", body = Vec<Item>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_items(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Item>>> {
    // Note: We cast weight to f64 compatibility if needed, but sqlx should handle BigDecimal -> BigDecimal
    let rows = sqlx::query_as!(
        Item,
        r#"
        SELECT
            i.*,
            src.slug AS "source_slug",
            src.full_name AS "source_name"
        FROM items i
        JOIN sources src ON src.id = i.source_id
        WHERE ($1::text IS NULL OR i.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY i.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

//  Monsters

#[utoipa::path(
    get,
    path = "/monsters",
    tag = "compendium",
    summary = "List monsters with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of monsters", body = Vec<Monster>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_monsters(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Monster>>> {
    let rows = sqlx::query_as!(
        Monster,
        r#"
        SELECT m.* FROM monsters m
        JOIN sources src ON src.id = m.source_id
        WHERE ($1::text IS NULL OR m.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY m.name
        LIMIT 50
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

//  Races

#[utoipa::path(
    get,
    path = "/races",
    tag = "compendium",
    summary = "List races with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of races", body = Vec<Race>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_races(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Race>>> {
    let rows = sqlx::query_as!(
        Race,
        r#"
        SELECT r.*, src.slug as source_slug FROM races r
        JOIN sources src ON src.id = r.source_id
        WHERE ($1::text IS NULL OR r.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY r.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

//  Subraces

#[utoipa::path(
    get,
    path = "/subraces",
    tag = "compendium",
    summary = "List subraces with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of subraces", body = Vec<Subrace>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_subraces(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Subrace>>> {
    let rows = sqlx::query_as!(
        Subrace,
        r#"
        SELECT s.*, src.slug as source_slug
        FROM subraces s
        JOIN sources src ON src.id = s.source_id
        JOIN races r ON r.id = s.race_id
        WHERE ($1::text IS NULL OR s.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY s.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// Race options

#[utoipa::path(
    get,
    path = "/races/{name}/{source}/options",
    tag = "compendium",
    summary = "List selectable options for a race",
    params(
        ("name" = String, Path, description = "Race name"),
        ("source" = String, Path, description = "Source slug, e.g. XPHB")
    ),
    responses(
        (status = 200, description = "List of race options", body = Vec<crate::models::race_options::RaceOption>),
        (status = 404, description = "Race not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_race_options(
    State(state): State<AppState>,
    Path((name, source)): Path<(String, String)>,
) -> Result<Json<Vec<crate::models::race_options::RaceOption>>> {
    // find race id
    let row = sqlx::query!(
        "SELECT r.id FROM races r JOIN sources s ON s.id = r.source_id WHERE r.name = $1 AND s.slug = $2",
        name,
        source,
    )
    .fetch_optional(&state.db)
    .await?;

    let race_id = match row {
        Some(r) => r.id,
        None => {
            return Err(AppError::NotFound(format!(
                "Race {}/{} not found",
                name, source
            )));
        }
    };

    let rows = sqlx::query_as!(
        crate::models::race_options::RaceOption,
        r#"
        SELECT ro.* FROM race_options ro
        WHERE (ro.race_id = $1 OR ro.race_id IS NULL) AND (ro.source_id = (SELECT id FROM sources WHERE slug = $2))
        ORDER BY ro.id
        "#,
        race_id,
        source
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

//  Backgrounds

#[utoipa::path(
    get,
    path = "/backgrounds",
    tag = "compendium",
    summary = "List backgrounds with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of backgrounds", body = Vec<Background>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_backgrounds(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Background>>> {
    let rows = sqlx::query_as!(
        Background,
        r#"
        SELECT
            b.*,
            src.slug AS "source_slug",
            src.full_name AS "source_name"
        FROM backgrounds b
        JOIN sources src ON src.id = b.source_id
        WHERE ($1::text IS NULL OR b.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY b.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// Feats

#[utoipa::path(
    get,
    path = "/feats",
    tag = "compendium",
    summary = "List feats with optional name and source filters",
    params(ListQuery),
    responses(
        (status = 200, description = "List of feats", body = Vec<Feat>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_feats(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<Feat>>> {
    let rows = sqlx::query_as!(
        Feat,
        r#"
        SELECT
            f.id, f.name, f.source_id, src.slug as source_slug, f.page,
            f.prerequisite, f.ability, f.skill_proficiencies, f.resist,
            f.additional_spells, f.has_uses, f.uses_formula, f.recharge_on, f.entries
        FROM feats f
        JOIN sources src ON src.id = f.source_id
        WHERE ($1::text IS NULL OR f.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
        ORDER BY f.name
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// Optional Features

#[utoipa::path(
    get,
    path = "/optional-features",
    tag = "compendium",
    summary = "List optional features with filters",
    params(OptionalFeatureQuery),
    responses(
        (status = 200, description = "List of optional features", body = Vec<OptionalFeature>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_optional_features(
    State(state): State<AppState>,
    Query(q): Query<OptionalFeatureQuery>,
) -> Result<Json<Vec<OptionalFeature>>> {
    let rows = sqlx::query_as!(
        OptionalFeature,
        r#"
        SELECT of.id, of.name, of.source_id, src.slug AS source_slug,
               of.feature_type, of.prerequisite, of.entries
        FROM optional_features of
        JOIN sources src ON src.id = of.source_id
        WHERE ($1::text IS NULL OR of.name ILIKE $1)
          AND ($2::text IS NULL OR src.slug = $2)
          AND ($3::text IS NULL OR of.feature_type = $3)
        ORDER BY of.name
        LIMIT 100
        "#,
        q.name.as_ref().map(|n| format!("%{}%", n)),
        q.source,
        q.feature_type,
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// Race Lineages

#[utoipa::path(
    get,
    path = "/races/{race_id}/lineages",
    tag = "compendium",
    summary = "List available lineages for a race",
    params(
        ("race_id" = i32, Path, description = "Race ID")
    ),
    responses(
        (status = 200, description = "List of race lineages", body = Vec<crate::models::race_lineages::RaceLineage>),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_race_lineages(
    State(state): State<AppState>,
    Path(race_id): Path<i32>,
) -> Result<Json<Vec<crate::models::race_lineages::RaceLineage>>> {
    let rows = sqlx::query_as!(
        crate::models::race_lineages::RaceLineage,
        r#"
        SELECT * FROM race_lineages WHERE race_id = $1 ORDER BY lineage_name
        "#,
        race_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}
