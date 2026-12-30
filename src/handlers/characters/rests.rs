use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{
        Character, CharacterHitDiceResponse, ShortRestDieHealing, ShortRestHealingBreakdown,
        ShortRestHealingMode, ShortRestRequest, ShortRestResponse,
    },
};
use axum::{
    Json,
    extract::{Path, State},
};
use rand::SeedableRng;
use std::collections::HashSet;
use uuid::Uuid;

// POST /characters/:id/short-rest
#[utoipa::path(
    post,
    path = "/characters/{id}/short-rest",
    tag = "characters",
    summary = "Apply a short rest to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = ShortRestRequest,
    responses(
        (status = 200, description = "Short rest applied; returns updated character, healing breakdown, and hit dice status", body = ShortRestResponse),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn short_rest(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<ShortRestRequest>,
) -> Result<Json<ShortRestResponse>> {
    let mut rng = rand::rngs::StdRng::from_entropy();
    let res = short_rest_with_rng(&state.db, character_id, user_id, payload, &mut rng).await?;
    Ok(Json(res))
}

/// Core short rest logic parameterized over RNG for deterministic testing.
pub async fn short_rest_with_rng<R: rand::RngCore + Send>(
    pool: &sqlx::PgPool,
    character_id: Uuid,
    user_id: Uuid,
    payload: ShortRestRequest,
    rng: &mut R,
) -> Result<ShortRestResponse> {
    verify_character_ownership(pool, character_id, user_id).await?;

    let mut tx = pool.begin().await?;

    // Concurrency lock: lock the character row first
    let char_row = sqlx::query!(
        "SELECT con, max_hp, current_hp FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found".into()))?;

    let con_modifier = crate::rules::ability_modifier(char_row.con);

    // Fetch existing hit dice state inside the transaction
    let hit_dice_entries = crate::rules::fetch_character_hit_dice_tx(&mut tx, character_id).await?;
    let hit_dice_by_size: std::collections::HashMap<i32, crate::rules::HitDieEntry> =
        hit_dice_entries
            .into_iter()
            .map(|entry| (entry.die_size, entry))
            .collect();

    let mut dice_healing = Vec::new();
    let mut total_healed = 0;
    let mut seen_die_sizes = HashSet::new();

    if let Some(requested_dice) = payload.hit_dice {
        for hd in requested_dice {
            if hd.count < 1 {
                return Err(AppError::BadRequest("count must be at least 1".into()));
            }

            if !seen_die_sizes.insert(hd.die_size) {
                return Err(AppError::BadRequest(format!(
                    "Duplicate die size {} in request",
                    hd.die_size
                )));
            }

            let entry = hit_dice_by_size.get(&hd.die_size).ok_or_else(|| {
                AppError::BadRequest(format!(
                    "Character does not have hit dice of size {}",
                    hd.die_size
                ))
            })?;

            if hd.count > entry.remaining {
                return Err(AppError::BadRequest(format!(
                    "Requested {} d{} but only {} remaining",
                    hd.count, hd.die_size, entry.remaining
                )));
            }

            match payload.healing {
                ShortRestHealingMode::None => {
                    if hd.rolls.is_some() {
                        return Err(AppError::BadRequest(
                            "rolls must not be provided when healing is none".into(),
                        ));
                    }
                }
                ShortRestHealingMode::Auto => {
                    if hd.rolls.is_some() {
                        return Err(AppError::BadRequest(
                            "rolls must not be provided when healing is auto".into(),
                        ));
                    }
                    for _ in 0..hd.count {
                        let roll = crate::rules::roll_die(rng, hd.die_size);
                        // XPHB Short Rest rules (variantrules.json p. 373): a hit die restores at least 1 HP.
                        let healed_die = (roll + con_modifier).max(1);
                        total_healed += healed_die;
                        dice_healing.push(ShortRestDieHealing {
                            die_size: hd.die_size,
                            roll,
                            con_modifier,
                            healed: healed_die,
                        });
                    }
                }
                ShortRestHealingMode::Rolls => {
                    let rolls = hd.rolls.ok_or_else(|| {
                        AppError::BadRequest("rolls array is required when healing is rolls".into())
                    })?;
                    if rolls.len() != hd.count as usize {
                        return Err(AppError::BadRequest(format!(
                            "rolls length {} does not match count {}",
                            rolls.len(),
                            hd.count
                        )));
                    }
                    for roll in rolls {
                        if !(1..=hd.die_size).contains(&roll) {
                            return Err(AppError::BadRequest(format!(
                                "roll {} is outside valid range 1..={}",
                                roll, hd.die_size
                            )));
                        }
                        // XPHB Short Rest rules (variantrules.json p. 373): a hit die restores at least 1 HP.
                        let healed_die = (roll + con_modifier).max(1);
                        total_healed += healed_die;
                        dice_healing.push(ShortRestDieHealing {
                            die_size: hd.die_size,
                            roll,
                            con_modifier,
                            healed: healed_die,
                        });
                    }
                }
            }

            // Record spent hit dice in character_hit_dice
            sqlx::query!(
                r#"
                INSERT INTO character_hit_dice (character_id, die_size, expended)
                VALUES ($1, $2, $3)
                ON CONFLICT (character_id, die_size) 
                DO UPDATE SET expended = character_hit_dice.expended + $3
                "#,
                character_id,
                hd.die_size,
                hd.count
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    // Refresh Short Rest features
    sqlx::query!(
        r#"
        UPDATE character_feats 
        SET uses_remaining = uses_max 
        WHERE character_id = $1 AND recharge_on = 'short_rest'
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    // Apply healing to current_hp if healing != None
    if !matches!(payload.healing, ShortRestHealingMode::None) && total_healed > 0 {
        let new_hp = (char_row.current_hp + total_healed).min(char_row.max_hp);
        sqlx::query!(
            "UPDATE characters SET current_hp = $1, updated_at = now() WHERE id = $2",
            new_hp,
            character_id
        )
        .execute(&mut *tx)
        .await?;
    }

    // Pact Magic slots recover on a short rest.
    // Source: adventure_sheet_json/data/class/class-warlock.json, XPHB
    // "Pact Magic > Spell Slots" (a long rest restores them too).
    // Regular spell slots are not restored by a short rest; per
    // adventure_sheet_json/data/book/book-xphb.json Chapter 7 "Spell Slots",
    // only a long rest does that.
    sqlx::query!(
        "UPDATE character_pact_slots SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    // Reset short-rest dynamic resource pools by removing their rows.
    sqlx::query!(
        "DELETE FROM character_resource_pools WHERE character_id = $1 AND reset_on = 'short_rest'",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let character = sqlx::query_as!(
        Character,
        r#"
        SELECT c.id, c.user_id, c.name, c.experience_pts, c.race_id, c.subrace_id,
               c.background_id,
               CASE WHEN cc.character_id IS NULL THEN NULL ELSE cc.class_id END AS class_id,
               c.str, c.dex, c.con, c.int, c.wis, c.cha,
               c.max_hp, c.current_hp, c.temp_hp, c.inspiration, c.notes,
               c.death_saves_successes, c.death_saves_failures,
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages, c.size
        FROM characters c
        LEFT JOIN character_classes cc ON cc.character_id = c.id AND cc.is_primary = true
        WHERE c.id = $1
        "#,
        character_id
    )
    .fetch_one(pool)
    .await?;

    let final_hit_dice = crate::rules::fetch_character_hit_dice(pool, character_id).await?;

    Ok(ShortRestResponse {
        character,
        healing: ShortRestHealingBreakdown {
            total: total_healed,
            dice: dice_healing,
        },
        hit_dice: CharacterHitDiceResponse {
            con_modifier,
            dice: final_hit_dice,
        },
    })
}

// POST /characters/:id/long-rest
#[utoipa::path(
    post,
    path = "/characters/{id}/long-rest",
    tag = "characters",
    summary = "Apply a long rest to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Long rest applied; returns updated character", body = Character),
        (status = 400, description = "Bad request: character must have at least 1 HP to start a long rest, or malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn long_rest(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Character>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    // D&D rules (XPHB Long Rest): a character at 0 HP cannot start one.
    let current_hp = sqlx::query_scalar!(
        "SELECT current_hp FROM characters WHERE id = $1",
        character_id
    )
    .fetch_one(&state.db)
    .await?;

    if current_hp < 1 {
        return Err(crate::error::AppError::BadRequest(
            "Character must have at least 1 Hit Point to start a Long Rest".into(),
        ));
    }

    let mut tx = state.db.begin().await?;

    sqlx::query!(
        r#"
        UPDATE characters 
        SET current_hp = max_hp,
            temp_hp = 0,
            death_saves_successes = 0,
            death_saves_failures = 0,
            exhaustion = GREATEST(0, exhaustion - 1),
            conditions = CASE
                WHEN exhaustion <= 1 THEN array_remove(conditions, 'Exhaustion')
                ELSE conditions
            END
        WHERE id = $1
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE character_spell_slots SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    // Pact Magic slots also recover on a long rest.
    sqlx::query!(
        "UPDATE character_pact_slots SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        r#"
        UPDATE character_feats 
        SET uses_remaining = uses_max 
        WHERE character_id = $1 AND (recharge_on = 'long_rest' OR recharge_on = 'short_rest' OR recharge_on = 'dawn')
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE character_hit_dice SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    // Reset all dynamic resource pools by removing their rows.
    sqlx::query!(
        "DELETE FROM character_resource_pools WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let character = sqlx::query_as!(
        Character,
        r#"
        SELECT c.id, c.user_id, c.name, c.experience_pts, c.race_id, c.subrace_id,
               c.background_id,
               CASE WHEN cc.character_id IS NULL THEN NULL ELSE cc.class_id END AS class_id,
               c.str, c.dex, c.con, c.int, c.wis, c.cha,
               c.max_hp, c.current_hp, c.temp_hp, c.inspiration, c.notes,
               c.death_saves_successes, c.death_saves_failures,
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages, c.size
        FROM characters c
        LEFT JOIN character_classes cc ON cc.character_id = c.id AND cc.is_primary = true
        WHERE c.id = $1
        "#,
        character_id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(character))
}
