use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{
        ApplyDamageRequest, ApplyHealRequest, ApplyTempHpRequest, Character, DamageResponse,
        DamageResultInfo, DeathSaveResponse, DeathSaveResultInfo, DeathSavesCount, HealResponse,
        HealResultInfo, RollDeathSaveRequest, TempHpResponse, TempHpResultInfo,
    },
    rules::{self, CombatState, LifeStatus},
};
use axum::{
    Json,
    extract::{Path, State},
};
use rand::SeedableRng;
use uuid::Uuid;

// POST /characters/:id/damage
#[utoipa::path(
    post,
    path = "/characters/{id}/damage",
    tag = "characters",
    summary = "Apply damage to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = ApplyDamageRequest,
    responses(
        (status = 200, description = "Damage applied successfully", body = DamageResponse),
        (status = 400, description = "Bad request: invalid amount or character is dead", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn apply_damage(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<ApplyDamageRequest>,
) -> Result<Json<DamageResponse>> {
    if payload.amount < 1 {
        return Err(AppError::BadRequest("amount must be at least 1".into()));
    }

    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    let char_row = sqlx::query!(
        "SELECT max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found".into()))?;

    let current_status = rules::life_status(
        char_row.current_hp,
        char_row.death_saves_successes,
        char_row.death_saves_failures,
    );

    if current_status == LifeStatus::Dead {
        return Err(AppError::BadRequest(
            "Cannot apply damage to a dead character".into(),
        ));
    }

    let combat_state = CombatState {
        max_hp: char_row.max_hp,
        current_hp: char_row.current_hp,
        temp_hp: char_row.temp_hp,
        death_save_successes: char_row.death_saves_successes,
        death_save_failures: char_row.death_saves_failures,
    };

    let (new_state, damage_res) =
        rules::apply_damage(combat_state, payload.amount, payload.critical);

    sqlx::query!(
        r#"
        UPDATE characters
        SET current_hp = $1, temp_hp = $2, death_saves_successes = $3, death_saves_failures = $4
        WHERE id = $5
        "#,
        new_state.current_hp,
        new_state.temp_hp,
        new_state.death_save_successes,
        new_state.death_save_failures,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    let character = fetch_character_in_tx(&mut tx, character_id).await?;

    tx.commit().await?;

    let final_status = rules::life_status(
        character.current_hp,
        character.death_saves_successes,
        character.death_saves_failures,
    );

    Ok(Json(DamageResponse {
        character,
        status: final_status,
        death_saves: DeathSavesCount {
            successes: new_state.death_save_successes,
            failures: new_state.death_save_failures,
        },
        result: DamageResultInfo {
            absorbed_by_temp_hp: damage_res.absorbed_by_temp_hp,
            hp_lost: damage_res.hp_lost,
            instant_death: damage_res.instant_death,
            death_save_failures_added: damage_res.death_save_failures_added,
        },
    }))
}

// POST /characters/:id/heal
#[utoipa::path(
    post,
    path = "/characters/{id}/heal",
    tag = "characters",
    summary = "Apply healing to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = ApplyHealRequest,
    responses(
        (status = 200, description = "Healing applied successfully", body = HealResponse),
        (status = 400, description = "Bad request: invalid amount", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn apply_heal(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<ApplyHealRequest>,
) -> Result<Json<HealResponse>> {
    if payload.amount < 1 {
        return Err(AppError::BadRequest("amount must be at least 1".into()));
    }

    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    let char_row = sqlx::query!(
        "SELECT max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found".into()))?;

    let combat_state = CombatState {
        max_hp: char_row.max_hp,
        current_hp: char_row.current_hp,
        temp_hp: char_row.temp_hp,
        death_save_successes: char_row.death_saves_successes,
        death_save_failures: char_row.death_saves_failures,
    };

    let (new_state, heal_res) = rules::apply_heal(combat_state, payload.amount);

    sqlx::query!(
        r#"
        UPDATE characters
        SET current_hp = $1, death_saves_successes = $2, death_saves_failures = $3
        WHERE id = $4
        "#,
        new_state.current_hp,
        new_state.death_save_successes,
        new_state.death_save_failures,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    let character = fetch_character_in_tx(&mut tx, character_id).await?;

    tx.commit().await?;

    let final_status = rules::life_status(
        character.current_hp,
        character.death_saves_successes,
        character.death_saves_failures,
    );

    Ok(Json(HealResponse {
        character,
        status: final_status,
        death_saves: DeathSavesCount {
            successes: new_state.death_save_successes,
            failures: new_state.death_save_failures,
        },
        result: HealResultInfo {
            healed: heal_res.healed,
            revived: heal_res.revived,
        },
    }))
}

// POST /characters/:id/temp-hp
#[utoipa::path(
    post,
    path = "/characters/{id}/temp-hp",
    tag = "characters",
    summary = "Apply temporary hit points to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = ApplyTempHpRequest,
    responses(
        (status = 200, description = "Temporary hit points applied successfully", body = TempHpResponse),
        (status = 400, description = "Bad request: invalid amount", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn apply_temp_hp(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<ApplyTempHpRequest>,
) -> Result<Json<TempHpResponse>> {
    if payload.amount < 1 {
        return Err(AppError::BadRequest("amount must be at least 1".into()));
    }

    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    let char_row = sqlx::query!(
        "SELECT max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found".into()))?;

    let combat_state = CombatState {
        max_hp: char_row.max_hp,
        current_hp: char_row.current_hp,
        temp_hp: char_row.temp_hp,
        death_save_successes: char_row.death_saves_successes,
        death_save_failures: char_row.death_saves_failures,
    };

    let (new_state, temp_res) = rules::apply_temp_hp(combat_state, payload.amount, payload.replace);

    sqlx::query!(
        "UPDATE characters SET temp_hp = $1 WHERE id = $2",
        new_state.temp_hp,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    let character = fetch_character_in_tx(&mut tx, character_id).await?;

    tx.commit().await?;

    let final_status = rules::life_status(
        character.current_hp,
        character.death_saves_successes,
        character.death_saves_failures,
    );

    Ok(Json(TempHpResponse {
        character,
        status: final_status,
        death_saves: DeathSavesCount {
            successes: new_state.death_save_successes,
            failures: new_state.death_save_failures,
        },
        result: TempHpResultInfo {
            previous: temp_res.previous,
            current: temp_res.current,
            replaced: temp_res.replaced,
        },
    }))
}

// POST /characters/:id/death-saves/roll
#[utoipa::path(
    post,
    path = "/characters/{id}/death-saves/roll",
    tag = "characters",
    summary = "Roll or record a death saving throw",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = RollDeathSaveRequest,
    responses(
        (status = 200, description = "Death saving throw rolled successfully", body = DeathSaveResponse),
        (status = 400, description = "Bad request: character is not dying or roll is out of range 1..=20", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn roll_death_save(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<RollDeathSaveRequest>,
) -> Result<Json<DeathSaveResponse>> {
    let mut rng = rand::rngs::StdRng::from_entropy();
    let res = roll_death_save_with_rng(&state.db, character_id, user_id, payload, &mut rng).await?;
    Ok(Json(res))
}

pub async fn roll_death_save_with_rng<R: rand::RngCore + Send>(
    pool: &sqlx::PgPool,
    character_id: Uuid,
    user_id: Uuid,
    payload: RollDeathSaveRequest,
    rng: &mut R,
) -> Result<DeathSaveResponse> {
    if let Some(r) = payload.roll
        && !(1..=20).contains(&r)
    {
        return Err(AppError::BadRequest("roll must be between 1 and 20".into()));
    }

    verify_character_ownership(pool, character_id, user_id).await?;

    let mut tx = pool.begin().await?;

    let char_row = sqlx::query!(
        "SELECT max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found".into()))?;

    let current_status = rules::life_status(
        char_row.current_hp,
        char_row.death_saves_successes,
        char_row.death_saves_failures,
    );

    if current_status != LifeStatus::Dying {
        return Err(AppError::BadRequest(format!(
            "Death saving throws can only be rolled when dying; character is currently {}",
            current_status.as_str()
        )));
    }

    let roll_val = payload.roll.unwrap_or_else(|| rules::roll_die(rng, 20));

    let combat_state = CombatState {
        max_hp: char_row.max_hp,
        current_hp: char_row.current_hp,
        temp_hp: char_row.temp_hp,
        death_save_successes: char_row.death_saves_successes,
        death_save_failures: char_row.death_saves_failures,
    };

    let (new_state, death_res) = rules::apply_death_save(combat_state, roll_val);

    sqlx::query!(
        r#"
        UPDATE characters
        SET current_hp = $1, death_saves_successes = $2, death_saves_failures = $3
        WHERE id = $4
        "#,
        new_state.current_hp,
        new_state.death_save_successes,
        new_state.death_save_failures,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    let character = fetch_character_in_tx(&mut tx, character_id).await?;

    tx.commit().await?;

    let final_status = rules::life_status(
        character.current_hp,
        character.death_saves_successes,
        character.death_saves_failures,
    );

    Ok(DeathSaveResponse {
        character,
        status: final_status,
        death_saves: DeathSavesCount {
            successes: new_state.death_save_successes,
            failures: new_state.death_save_failures,
        },
        result: DeathSaveResultInfo {
            roll: death_res.roll,
            outcome: death_res.outcome,
            became_stable: death_res.became_stable,
            died: death_res.died,
        },
    })
}

async fn fetch_character_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    character_id: Uuid,
) -> Result<Character> {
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
    .fetch_one(&mut **tx)
    .await?;

    Ok(character)
}
