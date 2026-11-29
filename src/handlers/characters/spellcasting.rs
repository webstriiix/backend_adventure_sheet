use super::{AuthUser, verify_character_ownership};
use crate::db::AppState;
use crate::error::{AppError, ErrorResponse, Result, ValidatedJson};
use crate::models::character::{
    PactMagicInfo, SpellSlotLevelInfo, SpellSlotTableKind, SpellcastingSlotsResponse,
    UpdatePactSlotsRequest,
};
use crate::rules;
use axum::{
    Json,
    extract::{Path, State},
};
use serde_json::Value;
use uuid::Uuid;

/// A class the character owns, with the data needed to compute spell slots.
struct CasterClass {
    class_id: i32,
    class_name: String,
    source_slug: Option<String>,
    level: i32,
    caster_progression: Option<String>,
    spell_slots: Option<Vec<Vec<i32>>>,
    class_table: Vec<Value>,
    subclass_id: Option<i32>,
    subclass_caster_progression: Option<String>,
    subclass_spell_slots: Option<Vec<Vec<i32>>>,
    subclass_unlock_level: Option<i32>,
}

impl CasterClass {
    /// Whether the chosen subclass grants spellcasting at the current class level.
    fn has_active_subclass_spellcasting(&self) -> bool {
        if let (Some(_sc_id), Some(prog), Some(unlock_lvl)) = (
            self.subclass_id,
            self.subclass_caster_progression.as_deref(),
            self.subclass_unlock_level,
        ) {
            self.level >= unlock_lvl && prog == "1/3"
        } else {
            false
        }
    }

    /// The caster category of this class, resolved from its label, subclass, and name.
    fn progression(&self) -> Option<rules::CasterProgression> {
        // Class-level progression takes precedence if defined
        if let Some(p) = rules::caster_progression_for_class(
            self.caster_progression.as_deref(),
            &self.class_name,
        ) {
            return Some(p);
        }
        // Subclass-level 1/3 caster progression if subclass is unlocked and active
        if self.has_active_subclass_spellcasting() {
            return Some(rules::CasterProgression::Third);
        }
        None
    }

    /// How half caster levels of this class are rounded.
    fn half_rounding(&self) -> rules::HalfCasterRounding {
        rules::half_caster_rounding_from_source(self.source_slug.as_deref())
    }

    /// Effective spell slot progression table for single-class calculation.
    fn effective_spell_slots(&self) -> Option<&[Vec<i32>]> {
        if self.spell_slots.is_some() {
            return self.spell_slots.as_deref();
        }
        if self.has_active_subclass_spellcasting() {
            return self.subclass_spell_slots.as_deref();
        }
        None
    }
}

/// Load the character's classes together with their spellcasting data.
async fn load_caster_classes(pool: &sqlx::PgPool, character_id: Uuid) -> Result<Vec<CasterClass>> {
    let rows = sqlx::query!(
        r#"
        SELECT c.id AS class_id, c.name AS class_name, src.slug AS source_slug,
               cc.level, c.caster_progression, c.spell_slots, c.class_table,
               cc.subclass_id, sc.name AS "subclass_name?", sc.caster_progression AS "subclass_caster_progression?",
               sc.spell_slot_table AS "subclass_spell_slots?", sc.unlock_level AS "subclass_unlock_level?"
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        JOIN sources src ON src.id = c.source_id
        LEFT JOIN subclasses sc ON sc.id = cc.subclass_id
        WHERE cc.character_id = $1
        ORDER BY cc.is_primary DESC, cc.class_id ASC
        "#,
        character_id
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| {
            let spell_slots = r.spell_slots.and_then(|v| {
                v.as_array().map(|arr| {
                    arr.iter()
                        .map(|row| {
                            row.as_array()
                                .map(|cells| {
                                    cells
                                        .iter()
                                        .map(|c| c.as_i64().unwrap_or(0) as i32)
                                        .collect::<Vec<i32>>()
                                })
                                .unwrap_or_default()
                        })
                        .collect::<Vec<Vec<i32>>>()
                })
            });
            let subclass_spell_slots = r.subclass_spell_slots.and_then(|v| {
                v.as_array().map(|arr| {
                    arr.iter()
                        .map(|row| {
                            row.as_array()
                                .map(|cells| {
                                    cells
                                        .iter()
                                        .map(|c| c.as_i64().unwrap_or(0) as i32)
                                        .collect::<Vec<i32>>()
                                })
                                .unwrap_or_default()
                        })
                        .collect::<Vec<Vec<i32>>>()
                })
            });
            let class_table = r.class_table.as_array().cloned().unwrap_or_default();
            CasterClass {
                class_id: r.class_id,
                class_name: r.class_name,
                source_slug: Some(r.source_slug),
                level: r.level,
                caster_progression: r.caster_progression,
                spell_slots,
                class_table,
                subclass_id: r.subclass_id,
                subclass_caster_progression: r.subclass_caster_progression,
                subclass_spell_slots,
                subclass_unlock_level: r.subclass_unlock_level,
            }
        })
        .collect())
}

/// Compute the full spell slot picture for a character.
///
/// `table` is `"none"` when the character has no regular spellcasting class,
/// `"class"` for a single one and `"multiclass"` when two or more regular
/// spellcasting classes are present.
async fn build_slots_response(
    state: &AppState,
    character_id: Uuid,
) -> Result<SpellcastingSlotsResponse> {
    let classes = load_caster_classes(&state.db, character_id).await?;

    // Expended regular slots, keyed by spell level.
    let expended_rows = sqlx::query!(
        "SELECT slot_level, expended FROM character_spell_slots WHERE character_id = $1",
        character_id
    )
    .fetch_all(&state.db)
    .await?;
    let mut expended_by_level: std::collections::HashMap<i32, i32> =
        std::collections::HashMap::new();
    for r in expended_rows {
        expended_by_level.insert(r.slot_level, r.expended);
    }

    // Expended Pact Magic slots.
    let pact_expended: i32 = sqlx::query_scalar!(
        "SELECT expended FROM character_pact_slots WHERE character_id = $1",
        character_id
    )
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(0);

    // Split the classes into regular casters and Pact Magic classes.
    //
    // A class is a regular caster when it carries its own spell slot table
    // (`classes.spell_slots` is not null). The `caster_progression` label is
    // only needed to weigh a class in the *combined* multiclass table, so a
    // class with an unresolvable label still contributes its own slots when it
    // is the only caster.
    let mut regular: Vec<&CasterClass> = Vec::new();
    let mut pact: Option<&CasterClass> = None;
    for c in &classes {
        if c.progression() == Some(rules::CasterProgression::Pact) {
            // A character has at most one Pact Magic class in practice;
            // the first one wins.
            if pact.is_none() {
                pact = Some(c);
            }
        } else if c.effective_spell_slots().is_some()
            || c.progression()
                .is_some_and(|p| p != rules::CasterProgression::Pact)
        {
            regular.push(c);
        } else if c.caster_progression.as_deref() == Some("artificer") {
            tracing::warn!(
                character_id = %character_id,
                class_id = c.class_id,
                class_name = %c.class_name,
                "class has no multiclass spell slot rule in the repo data; \
                 skipping it for spell slot calculation"
            );
        }
    }

    // Pact Magic block.
    let pact_magic = match pact {
        Some(c) => match rules::pact_magic_slots(&c.class_table, c.level) {
            Some((max, slot_level)) => {
                let expended = pact_expended.min(max);
                Some(PactMagicInfo {
                    class_id: c.class_id,
                    slot_level,
                    max,
                    expended,
                    remaining: max - expended,
                })
            }
            None => None,
        },
        None => None,
    };

    // Regular slots.
    let (table_kind, caster_level, max_by_level) = match regular.len() {
        0 => (SpellSlotTableKind::None, None, vec![0i32; 9]),
        1 => {
            let c = regular[0];
            let slots = c.effective_spell_slots().unwrap_or(&[]);
            let is_third = c.progression() == Some(rules::CasterProgression::Third);
            (
                SpellSlotTableKind::Class,
                Some(c.level),
                rules::single_class_slots_with_fallback(slots, c.level, is_third),
            )
        }
        _ => {
            // Combined caster level per XPHB Chapter 2, Multiclassing >
            // Class Features > Spellcasting > Spell Slots (id 116).
            let mut total = 0;
            let mut unknown = false;
            for c in &regular {
                match c.progression() {
                    Some(p) => {
                        total += rules::caster_level_contribution_with_rounding(
                            p,
                            c.level,
                            c.half_rounding(),
                        );
                    }
                    None => {
                        tracing::warn!(
                            character_id = %character_id,
                            class_id = c.class_id,
                            caster_progression = ?c.caster_progression,
                            "cannot determine caster level contribution; \
                             combined spell slot table is unavailable"
                        );
                        unknown = true;
                    }
                }
            }

            if unknown {
                // The combined level cannot be computed, so no slots are
                // reported. The caller still learns that the character is a
                // multiclass caster.
                (SpellSlotTableKind::Multiclass, None, vec![0i32; 9])
            } else {
                match rules::multiclass_slots(total) {
                    Some(slots) => (SpellSlotTableKind::Multiclass, Some(total), slots),
                    None => {
                        tracing::warn!(
                            character_id = %character_id,
                            caster_level = total,
                            "combined caster level is outside 1..=20; \
                             combined spell slot table is unavailable"
                        );
                        (SpellSlotTableKind::Multiclass, None, vec![0i32; 9])
                    }
                }
            }
        }
    };

    let mut slots = Vec::new();
    for (idx, max) in max_by_level.iter().enumerate() {
        if *max <= 0 {
            continue;
        }
        let level = idx as i32 + 1;
        let expended = expended_by_level.get(&level).copied().unwrap_or(0);
        // Legacy data may hold an expended count larger than the maximum.
        let expended = expended.min(*max);
        slots.push(SpellSlotLevelInfo {
            level,
            max: *max,
            expended,
            remaining: max - expended,
        });
    }

    Ok(SpellcastingSlotsResponse {
        table: table_kind,
        caster_level,
        slots,
        pact_magic,
    })
}

// GET /characters/:id/spellcasting/slots
#[utoipa::path(
    get,
    path = "/characters/{id}/spellcasting/slots",
    tag = "characters",
    summary = "Get spell slot maximums, expended counts, and Pact Magic for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Spell slot information for the character", body = SpellcastingSlotsResponse),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_spellcasting_slots(
    AuthUser(user_id): AuthUser,
    State(state): State<AppState>,
    Path(character_id): Path<Uuid>,
) -> Result<Json<SpellcastingSlotsResponse>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let resp = build_slots_response(&state, character_id).await?;
    Ok(Json(resp))
}

/// Maximum number of slots for one spell level of a character.
///
/// Returns `None` when the maximum cannot be determined, for example when the
/// character has no spellcasting class or when a class has a caster
/// progression that cannot be weighed for the combined table.
pub(super) async fn max_slots_for_level(
    state: &AppState,
    character_id: Uuid,
    spell_level: i32,
) -> Result<Option<i32>> {
    if !(1..=9).contains(&spell_level) {
        return Ok(Some(0));
    }

    let classes = load_caster_classes(&state.db, character_id).await?;

    let mut regular: Vec<&CasterClass> = Vec::new();
    for c in &classes {
        if c.progression() == Some(rules::CasterProgression::Pact) {
            continue;
        }
        if c.effective_spell_slots().is_some()
            || c.progression()
                .is_some_and(|p| p != rules::CasterProgression::Pact)
        {
            regular.push(c);
            continue;
        }
        tracing::warn!(
            character_id = %character_id,
            class_id = c.class_id,
            class_name = %c.class_name,
            caster_progression = ?c.caster_progression,
            "cannot determine caster level contribution; \
             spell slot maximum is unavailable"
        );
        return Ok(None);
    }

    let max_by_level = match regular.len() {
        0 => return Ok(Some(0)),
        1 => {
            let c = regular[0];
            let slots = c.effective_spell_slots().unwrap_or(&[]);
            let is_third = c.progression() == Some(rules::CasterProgression::Third);
            rules::single_class_slots_with_fallback(slots, c.level, is_third)
        }
        _ => {
            let mut total = 0;
            for c in &regular {
                match c.progression() {
                    Some(p) => {
                        total += rules::caster_level_contribution_with_rounding(
                            p,
                            c.level,
                            c.half_rounding(),
                        );
                    }
                    None => return Ok(None),
                }
            }
            match rules::multiclass_slots(total) {
                Some(slots) => slots,
                None => {
                    tracing::warn!(
                        character_id = %character_id,
                        caster_level = total,
                        "combined caster level is outside 1..=20; \
                         spell slot maximum is unavailable"
                    );
                    return Ok(None);
                }
            }
        }
    };

    Ok(Some(max_by_level[spell_level as usize - 1]))
}

/// Maximum Pact Magic slots for a character, or an error when the character
/// has no Pact Magic class.
pub(super) async fn pact_magic_max(
    state: &AppState,
    character_id: Uuid,
) -> Result<(i32, i32, i32)> {
    let classes = load_caster_classes(&state.db, character_id).await?;
    for c in &classes {
        if c.progression() == Some(rules::CasterProgression::Pact)
            && let Some((max, slot_level)) = rules::pact_magic_slots(&c.class_table, c.level)
        {
            return Ok((c.class_id, slot_level, max));
        }
    }
    Err(AppError::BadRequest(
        "Character does not have Pact Magic".into(),
    ))
}

// PATCH /characters/:id/spellcasting/pact-slots
#[utoipa::path(
    patch,
    path = "/characters/{id}/spellcasting/pact-slots",
    tag = "characters",
    summary = "Update expended Pact Magic spell slots for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = UpdatePactSlotsRequest,
    responses(
        (status = 200, description = "Pact Magic slots updated", body = SpellcastingSlotsResponse),
        (status = 400, description = "Bad request: character has no Pact Magic, or expended out of range", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_pact_slots(
    AuthUser(user_id): AuthUser,
    State(state): State<AppState>,
    Path(character_id): Path<Uuid>,
    ValidatedJson(payload): ValidatedJson<UpdatePactSlotsRequest>,
) -> Result<Json<SpellcastingSlotsResponse>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let (_class_id, _slot_level, max) = pact_magic_max(&state, character_id).await?;

    if payload.expended < 0 {
        return Err(AppError::BadRequest("expended cannot be negative".into()));
    }
    if payload.expended > max {
        return Err(AppError::BadRequest(format!(
            "expended cannot exceed the maximum of {} Pact Magic slots",
            max
        )));
    }

    let mut tx = state.db.begin().await?;

    // Lock the character row.
    sqlx::query!(
        "SELECT id FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    sqlx::query!(
        r#"
        INSERT INTO character_pact_slots (character_id, expended)
        VALUES ($1, $2)
        ON CONFLICT (character_id) DO UPDATE SET expended = $2
        "#,
        character_id,
        payload.expended
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let resp = build_slots_response(&state, character_id).await?;
    Ok(Json(resp))
}
