use super::{get_user_id, verify_character_ownership};
use crate::{
    db::AppState,
    error::{AppError, Result},
};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct SelectRaceLineage {
    pub race_lineage_id: i32,
}

// POST /characters/{id}/race-lineage
pub async fn select_race_lineage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(character_id): Path<Uuid>,
    Json(payload): Json<SelectRaceLineage>,
) -> Result<Json<crate::models::race_lineages::CharacterRaceLineage>> {
    let user_id = get_user_id(&headers, &state.config.jwt_secret)?;
    verify_character_ownership(&state.db, character_id, user_id).await?;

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
        "Lineage tidak valid untuk race character ini".into(),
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
        INSERT INTO character_race_lineages (character_id, race_lineage_id)
        VALUES ($1, $2)
        ON CONFLICT (character_id) DO UPDATE SET race_lineage_id = EXCLUDED.race_lineage_id
        RETURNING id, character_id, race_lineage_id, selected_at
        "#,
        character_id,
        payload.race_lineage_id
    )
    .fetch_one(&state.db)
    .await?;

    // Grant level 1 spell/cantrip if applicable
    grant_level_1_lineage_spell(&state.db, character_id, &lineage_details).await?;

    Ok(Json(result))
}

/// Grant level 1 lineage spell/cantrip when character selects a lineage
async fn grant_level_1_lineage_spell(
    pool: &PgPool,
    character_id: Uuid,
    lineage: &crate::models::race_lineages::RaceLineage,
) -> anyhow::Result<()> {
    if let Some(spell_data) = &lineage.spell_data {
        if spell_data.get("cantrip").and_then(|v| v.as_bool()) == Some(true) {
            // Get cantrip name from spell_data (importer stores it)
            let cantrip_name = spell_data
                .get("cantrip_name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            
            if cantrip_name.is_empty() {
                return Ok(());
            }

            let spell = sqlx::query_scalar!(
                "SELECT id FROM spells WHERE name ILIKE $1 LIMIT 1",
                cantrip_name
            )
            .fetch_optional(pool)
            .await?;

            if let Some(spell_id) = spell {
                sqlx::query!(
                    r#"
                    INSERT INTO character_spells (character_id, spell_id, is_prepared)
                    VALUES ($1, $2, true)
                    ON CONFLICT (character_id, spell_id) DO UPDATE SET is_prepared = true
                    "#,
                    character_id,
                    spell_id
                )
                .execute(pool)
                .await?;
            }
        }
    }
    Ok(())
}

/// Grant lineage spell at specific level (3 or 5) for selected lineage
pub async fn grant_lineage_spell_at_level(
    pool: &PgPool,
    character_id: Uuid,
    level: i32,
) -> anyhow::Result<()> {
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

    let lineage = sqlx::query_as!(
        crate::models::race_lineages::RaceLineage,
        "SELECT * FROM race_lineages WHERE id = $1",
        lineage_id
    )
    .fetch_optional(pool)
    .await?;

    let lineage = match lineage {
        Some(l) => l,
        None => return Ok(()),
    };

    if let Some(spell_data) = &lineage.spell_data {
        // Check if we have spell data for this level
        let spell_key = format!("level_{}", level);
        let has_spell = spell_data.get(&spell_key).and_then(|v| v.as_bool()) == Some(true);
        
        if has_spell {
            // Get spell name from spell_data (importer stores it)
            let spell_name_key = format!("level_{}_spell", level);
            let spell_name = spell_data
                .get(&spell_name_key)
                .and_then(|v| v.as_str())
                .unwrap_or("");
            
            if !spell_name.is_empty() {
                let spell =
                    sqlx::query_scalar!("SELECT id FROM spells WHERE name ILIKE $1 LIMIT 1", spell_name)
                        .fetch_optional(pool)
                        .await?;

                if let Some(spell_id) = spell {
                    sqlx::query!(
                        r#"
                        INSERT INTO character_spells (character_id, spell_id, is_prepared)
                        VALUES ($1, $2, true)
                        ON CONFLICT (character_id, spell_id) DO UPDATE SET is_prepared = true
                        "#,
                        character_id,
                        spell_id
                    )
                    .execute(pool)
                    .await?;
                }
            }
        }
    }

    Ok(())
}
