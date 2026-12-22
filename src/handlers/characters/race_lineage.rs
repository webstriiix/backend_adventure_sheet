use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SelectRaceLineage {
    pub race_lineage_id: i32,
    pub spellcasting_ability: Option<String>,
    pub chosen_cantrip_id: Option<i32>,
    pub chosen_cantrip_name: Option<String>,
}

// POST /characters/{id}/race-lineage
#[utoipa::path(
    post,
    path = "/characters/{id}/race-lineage",
    tag = "characters",
    summary = "Select a race lineage for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = SelectRaceLineage,
    responses(
        (status = 200, description = "Race lineage selected and spells granted", body = crate::models::race_lineages::CharacterRaceLineage),
        (status = 400, description = "Invalid lineage selection or ability", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn select_race_lineage(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<SelectRaceLineage>,
) -> Result<Json<crate::models::race_lineages::CharacterRaceLineage>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let spellcasting_ability = payload
        .spellcasting_ability
        .as_deref()
        .map(str::to_lowercase);

    if let Some(ability) = &spellcasting_ability
        && !matches!(ability.as_str(), "int" | "wis" | "cha")
    {
        return Err(AppError::BadRequest(
            "spellcasting_ability must be 'int', 'wis', or 'cha'".into(),
        ));
    }

    // Verify lineage exists and matches character's race
    sqlx::query!(
        r#"
        SELECT 1 AS lineage_match
        FROM race_lineages rl
        JOIN characters c ON c.race_id = rl.race_id
        WHERE rl.id = $1 AND c.id = $2
        "#,
        payload.race_lineage_id,
        character_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::BadRequest(
        "Lineage is not valid for this character's race".into(),
    ))?;

    // Get lineage details for potential spell granting
    let lineage_details = sqlx::query_as!(
        crate::models::race_lineages::RaceLineage,
        "SELECT * FROM race_lineages WHERE id = $1",
        payload.race_lineage_id
    )
    .fetch_one(&state.db)
    .await?;

    // Insert or update character race lineage
    let result = sqlx::query_as!(
        crate::models::race_lineages::CharacterRaceLineage,
        r#"
        INSERT INTO character_race_lineages (character_id, race_lineage_id, spellcasting_ability)
        VALUES ($1, $2, $3)
        ON CONFLICT (character_id) DO UPDATE SET race_lineage_id = EXCLUDED.race_lineage_id,
            spellcasting_ability = EXCLUDED.spellcasting_ability
        RETURNING id, character_id, race_lineage_id, spellcasting_ability, selected_at
        "#,
        character_id,
        payload.race_lineage_id,
        spellcasting_ability.clone()
    )
    .fetch_one(&state.db)
    .await?;

    // Grant level 1 spell/cantrip if applicable
    let chosen_cantrip = resolve_chosen_cantrip(
        &state.db,
        payload.chosen_cantrip_id,
        payload.chosen_cantrip_name.as_deref(),
        &lineage_details,
    )
    .await?;

    if let Some(spell_id) = chosen_cantrip {
        insert_prepared_spell(&state.db, character_id, spell_id).await?;
    }

    // NEW: Grant other lineage spells (level 3, 5) if character is already higher level
    grant_lineage_spells_for_character(&state.db, character_id).await?;

    Ok(Json(result))
}

/// Resolve the level-1 lineage spell/cantrip when a character selects a lineage.
async fn resolve_chosen_cantrip(
    pool: &PgPool,
    chosen_cantrip_id: Option<i32>,
    chosen_cantrip_name: Option<&str>,
    lineage: &crate::models::race_lineages::RaceLineage,
) -> Result<Option<i32>> {
    if let Some(spell_id) = chosen_cantrip_id {
        let spell_id = sqlx::query_scalar!(
            "SELECT id FROM spells WHERE id = $1 AND level = 0",
            spell_id
        )
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            AppError::BadRequest("chosen_cantrip_id not found or is not a cantrip".into())
        })?;
        return Ok(Some(spell_id));
    }

    if let Some(name) = chosen_cantrip_name {
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::BadRequest(
                "chosen_cantrip_name must not be empty".into(),
            ));
        }

        let spell_id = find_lineage_spell(pool, name, lineage.source_id, true)
            .await?
            .ok_or_else(|| {
                AppError::BadRequest("chosen_cantrip_name not found or is not a cantrip".into())
            })?;
        return Ok(Some(spell_id));
    }

    let cantrip_name = lineage
        .spell_data
        .as_ref()
        .and_then(|spell_data| spell_data.get("cantrip"))
        .and_then(|spell_name| spell_name.as_str())
        .map(str::trim)
        .filter(|spell_name| !spell_name.is_empty());

    let Some(cantrip_name) = cantrip_name else {
        return Ok(None);
    };

    find_lineage_spell(pool, cantrip_name, lineage.source_id, true).await
}

/// Find a lineage spell by name.
///
/// Several books can hold a spell with the same name (PHB and XPHB both have
/// Detect Magic), so the one from the lineage's own source is preferred.
async fn find_lineage_spell(
    pool: &PgPool,
    name: &str,
    lineage_source_id: i32,
    cantrip_only: bool,
) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar!(
        r#"
        SELECT id FROM spells
        WHERE name ILIKE $1 AND (level = 0 OR NOT $3)
        ORDER BY (source_id = $2) DESC, id
        LIMIT 1
        "#,
        name,
        lineage_source_id,
        cantrip_only
    )
    .fetch_optional(pool)
    .await?)
}

/// Grants a species (lineage) spell: always prepared, source `species`.
/// An existing row for the same spell and source is left as it is.
async fn insert_prepared_spell(pool: &PgPool, character_id: Uuid, spell_id: i32) -> Result<()> {
    sqlx::query!(
        r#"
        INSERT INTO character_spells
            (character_id, spell_id, is_prepared, source_type, in_spellbook, always_prepared)
        VALUES ($1, $2, true, 'species', false, true)
        ON CONFLICT (character_id, spell_id, source_type,
                     (COALESCE(source_class_id, 0)), (COALESCE(source_feat_id, 0)),
                     (COALESCE(source_optional_feature_id, 0)))
        DO NOTHING
        "#,
        character_id,
        spell_id
    )
    .execute(pool)
    .await?;

    Ok(())
}

/// Grants all lineage spells unlocked by the character's total level (Levels 1, 3, 5).
pub async fn grant_lineage_spells_for_character(pool: &PgPool, character_id: Uuid) -> Result<()> {
    // 1. Fetch total character level
    let total_level_record = sqlx::query!(
        "SELECT COALESCE(SUM(level), 0)::int as total_level FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(pool)
    .await?;

    let total_level = total_level_record.total_level.unwrap_or(1).max(1);

    // 2. Fetch character race lineage
    let char_lineage = sqlx::query_as!(
        crate::models::race_lineages::CharacterRaceLineage,
        "SELECT * FROM character_race_lineages WHERE character_id = $1",
        character_id
    )
    .fetch_optional(pool)
    .await?;

    let lineage_id = match char_lineage {
        Some(cl) => cl.race_lineage_id,
        None => return Ok(()),
    };

    // 3. Fetch lineage details
    let lineage = sqlx::query_as!(
        crate::models::race_lineages::RaceLineage,
        "SELECT * FROM race_lineages WHERE id = $1",
        lineage_id
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::Internal(anyhow::anyhow!("Race lineage not found")))?;

    // 4. Grant spells based on level (Level 3 and Level 5 innate spells)
    if let Some(spell_data) = &lineage.spell_data {
        // Level 3 spell
        if total_level >= 3
            && let Some(spell_name) = spell_data.get("level_3_spell").and_then(|v| v.as_str())
        {
            let _ =
                grant_single_lineage_spell(pool, character_id, spell_name, lineage.source_id).await;
        }
        // Level 5 spell
        if total_level >= 5
            && let Some(spell_name) = spell_data.get("level_5_spell").and_then(|v| v.as_str())
        {
            let _ =
                grant_single_lineage_spell(pool, character_id, spell_name, lineage.source_id).await;
        }
    }

    Ok(())
}

async fn grant_single_lineage_spell(
    pool: &PgPool,
    character_id: Uuid,
    spell_name: &str,
    lineage_source_id: i32,
) -> Result<()> {
    let spell_id = find_lineage_spell(pool, spell_name, lineage_source_id, false)
        .await?
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("Spell '{}' not found", spell_name)))?;

    insert_prepared_spell(pool, character_id, spell_id).await?;

    Ok(())
}

// GET /characters/{id}/race-lineage
#[utoipa::path(
    get,
    path = "/characters/{id}/race-lineage",
    tag = "characters",
    summary = "Get the selected race lineage of a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Get selected character race lineage", body = Option<crate::models::race_lineages::CharacterRaceLineageResponse>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_character_race_lineage(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Option<crate::models::race_lineages::CharacterRaceLineageResponse>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let lineage = sqlx::query_as!(
        crate::models::race_lineages::CharacterRaceLineageResponse,
        r#"
        SELECT
            crl.id,
            crl.character_id,
            crl.race_lineage_id,
            rl.lineage_name,
            rl.lineage_type,
            crl.spellcasting_ability,
            rl.level_1_benefit,
            rl.level_3_benefit,
            rl.level_5_benefit,
            rl.spell_data,
            rl.ability_data,
            crl.selected_at
        FROM character_race_lineages crl
        JOIN race_lineages rl ON rl.id = crl.race_lineage_id
        WHERE crl.character_id = $1
        "#,
        character_id
    )
    .fetch_optional(&state.db)
    .await?;

    Ok(Json(lineage))
}

/// Grant lineage spell at specific level (3 or 5) for selected lineage
/// Kept as a backward-compatible wrapper (see grant_lineage_spells_for_character)
#[allow(dead_code)]
#[deprecated(note = "Use grant_lineage_spells_for_character instead")]
pub async fn grant_lineage_spell_at_level(
    pool: &PgPool,
    character_id: Uuid,
    _level: i32,
) -> Result<()> {
    grant_lineage_spells_for_character(pool, character_id).await
}
