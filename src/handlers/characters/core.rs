use super::AuthUser;
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{
        AbilityScoreInfo, ArmorClassSheet, Character, CharacterAbilitiesSheet,
        CharacterSheetResponse, CreateCharacter, HitPointsSheet, SavingThrowSheet, SkillSheet,
        SpellcastingSheet, UpdateCharacter, parse_size,
    },
    rules,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use tracing;
use uuid::Uuid;

// GET /characters
#[utoipa::path(
    get,
    path = "/characters",
    tag = "characters",
    summary = "List all characters owned by the authenticated user",
    security(("bearerAuth" = [])),
    responses(
        (status = 200, description = "List current user characters", body = Vec<Character>),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_characters(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
) -> Result<Json<Vec<Character>>> {
    let characters = sqlx::query_as!(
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
        WHERE c.user_id = $1
        ORDER BY c.updated_at DESC
        "#,
        user_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(characters))
}

// GET /characters/:id
#[utoipa::path(
    get,
    path = "/characters/{id}",
    tag = "characters",
    summary = "Get a single character by ID",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Character details", body = Character),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_character(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Character>> {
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
        WHERE c.id = $1 AND c.user_id = $2
        "#,
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    Ok(Json(character))
}

fn normalize_ability_name(name: &str) -> Option<&'static str> {
    match name.trim().to_lowercase().as_str() {
        "str" | "strength" => Some("str"),
        "dex" | "dexterity" => Some("dex"),
        "con" | "constitution" => Some("con"),
        "int" | "intelligence" => Some("int"),
        "wis" | "wisdom" => Some("wis"),
        "cha" | "charisma" => Some("cha"),
        _ => None,
    }
}

// GET /characters/:id/sheet
#[utoipa::path(
    get,
    path = "/characters/{id}/sheet",
    tag = "characters",
    summary = "Get full character sheet with derived statistics",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Character sheet retrieved successfully", body = CharacterSheetResponse),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_character_sheet(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<CharacterSheetResponse>> {
    let character = sqlx::query!(
        r#"
        SELECT id, name, str, dex, con, int, wis, cha,
               max_hp, current_hp, temp_hp, death_saves_successes, death_saves_failures
        FROM characters
        WHERE id = $1 AND user_id = $2
        "#,
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    let str_mod = rules::ability_modifier(character.str);
    let dex_mod = rules::ability_modifier(character.dex);
    let con_mod = rules::ability_modifier(character.con);
    let int_mod = rules::ability_modifier(character.int);
    let wis_mod = rules::ability_modifier(character.wis);
    let cha_mod = rules::ability_modifier(character.cha);

    let abilities = CharacterAbilitiesSheet {
        str: AbilityScoreInfo {
            score: character.str,
            modifier: str_mod,
        },
        dex: AbilityScoreInfo {
            score: character.dex,
            modifier: dex_mod,
        },
        con: AbilityScoreInfo {
            score: character.con,
            modifier: con_mod,
        },
        int: AbilityScoreInfo {
            score: character.int,
            modifier: int_mod,
        },
        wis: AbilityScoreInfo {
            score: character.wis,
            modifier: wis_mod,
        },
        cha: AbilityScoreInfo {
            score: character.cha,
            modifier: cha_mod,
        },
    };

    let initiative = dex_mod;

    let status_str = crate::rules::life_status(
        character.current_hp,
        character.death_saves_successes,
        character.death_saves_failures,
    )
    .as_str()
    .to_string();

    let hit_points = HitPointsSheet {
        max: character.max_hp,
        current: character.current_hp,
        temp: character.temp_hp,
        status: status_str,
        death_saves: crate::models::character::DeathSavesCount {
            successes: character.death_saves_successes,
            failures: character.death_saves_failures,
        },
    };

    let class_rows = sqlx::query!(
        r#"
        SELECT cc.class_id, c.name AS class_name, cc.level, cc.is_primary,
               c.spellcasting_ability, c.proficiency_saves,
               cc.subclass_id, sc.name AS "subclass_name?", sc.spellcasting_ability AS "subclass_spellcasting_ability?",
               sc.unlock_level AS "subclass_unlock_level?"
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        LEFT JOIN subclasses sc ON sc.id = cc.subclass_id
        WHERE cc.character_id = $1
        ORDER BY cc.is_primary DESC, c.name ASC
        "#,
        id
    )
    .fetch_all(&state.db)
    .await?;

    let total_level: i32 = class_rows.iter().map(|r| r.level).sum();
    let pb = rules::proficiency_bonus(total_level);

    let user_profs = sqlx::query!(
        r#"
        SELECT category, name, proficiency_type
        FROM character_proficiencies
        WHERE character_id = $1
        "#,
        id
    )
    .fetch_all(&state.db)
    .await?;

    let ability_mod_fn = |abil: &str| -> i32 {
        match abil {
            "str" => str_mod,
            "dex" => dex_mod,
            "con" => con_mod,
            "int" => int_mod,
            "wis" => wis_mod,
            "cha" => cha_mod,
            _ => 0,
        }
    };

    let primary_class_saves: std::collections::HashSet<String> = class_rows
        .iter()
        .find(|r| r.is_primary)
        .map(|r| {
            r.proficiency_saves
                .iter()
                .filter_map(|s| normalize_ability_name(s).map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let explicit_saves: std::collections::HashSet<String> = user_profs
        .iter()
        .filter(|p| p.category.eq_ignore_ascii_case("saving_throw"))
        .filter_map(|p| normalize_ability_name(&p.name).map(|s| s.to_string()))
        .collect();

    let saving_throws = ["str", "dex", "con", "int", "wis", "cha"]
        .into_iter()
        .map(|abil| {
            let is_prof = primary_class_saves.contains(abil) || explicit_saves.contains(abil);
            let modif = rules::saving_throw_modifier(ability_mod_fn(abil), pb, is_prof);
            SavingThrowSheet {
                ability: abil.to_string(),
                modifier: modif,
                proficient: is_prof,
            }
        })
        .collect();

    const STANDARD_SKILLS: [(&str, &str); 18] = [
        ("Acrobatics", "dex"),
        ("Animal Handling", "wis"),
        ("Arcana", "int"),
        ("Athletics", "str"),
        ("Deception", "cha"),
        ("History", "int"),
        ("Insight", "wis"),
        ("Intimidation", "cha"),
        ("Investigation", "int"),
        ("Medicine", "wis"),
        ("Nature", "int"),
        ("Perception", "wis"),
        ("Performance", "cha"),
        ("Persuasion", "cha"),
        ("Religion", "int"),
        ("Sleight of Hand", "dex"),
        ("Stealth", "dex"),
        ("Survival", "wis"),
    ];

    let skill_map: std::collections::HashMap<String, String> = user_profs
        .iter()
        .filter(|p| p.category.eq_ignore_ascii_case("skill"))
        .map(|p| {
            (
                p.name.trim().to_lowercase(),
                p.proficiency_type.trim().to_lowercase(),
            )
        })
        .collect();

    let skills: Vec<SkillSheet> = STANDARD_SKILLS
        .iter()
        .map(|&(name, abil)| {
            let prof_type = skill_map.get(&name.to_lowercase());
            let proficient = prof_type.is_some();
            let expertise = prof_type.is_some_and(|pt| pt == "expertise");
            let modif = rules::skill_modifier(ability_mod_fn(abil), pb, proficient, expertise);
            SkillSheet {
                skill: name.to_string(),
                ability: abil.to_string(),
                modifier: modif,
                proficient,
                expertise,
            }
        })
        .collect();

    let perception_mod = skills
        .iter()
        .find(|s| s.skill == "Perception")
        .map(|s| s.modifier)
        .unwrap_or(wis_mod);
    let passive_perception = 10 + perception_mod;

    let mut spellcasting = Vec::new();
    for c in &class_rows {
        // 1. Class-level spellcasting
        if let Some(ref abil_raw) = c.spellcasting_ability {
            let abil_norm = normalize_ability_name(abil_raw).unwrap_or(abil_raw.as_str());
            let cast_mod = ability_mod_fn(abil_norm);
            let save_dc = rules::spell_save_dc(pb, cast_mod);
            let attack_bonus = rules::spell_attack_bonus(pb, cast_mod);
            spellcasting.push(SpellcastingSheet {
                class_id: c.class_id,
                class_name: c.class_name.clone(),
                ability: abil_norm.to_string(),
                save_dc,
                attack_bonus,
            });
        }
        // 2. Subclass-level spellcasting (e.g. Scholar, Eldritch Knight, Arcane Trickster)
        // Listed separately per class even if ability matches
        if let (Some(_sc_id), Some(sc_abil_raw), Some(sc_unlock)) = (
            c.subclass_id,
            c.subclass_spellcasting_ability.as_deref(),
            c.subclass_unlock_level,
        ) && c.level >= sc_unlock
        {
            let abil_norm = normalize_ability_name(sc_abil_raw).unwrap_or(sc_abil_raw);
            let cast_mod = ability_mod_fn(abil_norm);
            let save_dc = rules::spell_save_dc(pb, cast_mod);
            let attack_bonus = rules::spell_attack_bonus(pb, cast_mod);
            let label = if let Some(ref sc_name) = c.subclass_name {
                format!("{} ({})", c.class_name, sc_name)
            } else {
                c.class_name.clone()
            };
            spellcasting.push(SpellcastingSheet {
                class_id: c.class_id,
                class_name: label,
                ability: abil_norm.to_string(),
                save_dc,
                attack_bonus,
            });
        }
    }

    let equipped_items = sqlx::query!(
        r#"
        SELECT i.id, i.name, i.type, i.armor_class
        FROM character_inventory ci
        JOIN items i ON i.id = ci.item_id
        WHERE ci.character_id = $1 AND ci.is_equipped = true
        "#,
        id
    )
    .fetch_all(&state.db)
    .await?;

    let mut shield_bonus = 0;
    let mut has_shield = false;

    struct EquippedArmorCandidate {
        name: String,
        category: rules::ArmorCategory,
        base_ac: i32,
        effective_ac: i32,
    }

    let mut armor_candidates: Vec<EquippedArmorCandidate> = Vec::new();

    for item in &equipped_items {
        let item_type = item.r#type.as_deref().unwrap_or("");
        if rules::is_shield(item_type) {
            has_shield = true;
            let bonus = item.armor_class.unwrap_or(2);
            if bonus > shield_bonus {
                shield_bonus = bonus;
            }
        } else if let (Some(category), Some(base_ac)) =
            (rules::parse_armor_category(item_type), item.armor_class)
        {
            let (eff_ac, _) =
                rules::calculate_armor_class(Some(category), Some(base_ac), 0, dex_mod);
            armor_candidates.push(EquippedArmorCandidate {
                name: item.name.clone(),
                category,
                base_ac,
                effective_ac: eff_ac,
            });
        }
    }

    armor_candidates.sort_by(|a, b| {
        b.effective_ac
            .cmp(&a.effective_ac)
            .then_with(|| b.base_ac.cmp(&a.base_ac))
            .then_with(|| a.name.cmp(&b.name))
    });

    let (final_ac, source, armor_name) = if let Some(best) = armor_candidates.first() {
        let (val, src) = rules::calculate_armor_class(
            Some(best.category),
            Some(best.base_ac),
            shield_bonus,
            dex_mod,
        );
        (val, src.to_string(), Some(best.name.clone()))
    } else {
        let (val, src) = rules::calculate_armor_class(None, None, shield_bonus, dex_mod);
        (val, src.to_string(), None)
    };

    let armor_class = ArmorClassSheet {
        value: final_ac,
        source,
        armor: armor_name,
        shield: has_shield,
    };

    Ok(Json(CharacterSheetResponse {
        character_id: character.id,
        name: character.name,
        total_level,
        proficiency_bonus: pb,
        abilities,
        initiative,
        armor_class,
        hit_points,
        saving_throws,
        skills,
        passive_perception,
        spellcasting,
    }))
}

// POST /characters
#[utoipa::path(
    post,
    path = "/characters",
    tag = "characters",
    summary = "Create a new character",
    security(("bearerAuth" = [])),
    request_body = CreateCharacter,
    responses(
        (status = 200, description = "Character created successfully", body = Character),
        (status = 400, description = "Invalid creation data", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Class, race, or feat not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn create_character(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    ValidatedJson(payload): ValidatedJson<CreateCharacter>,
) -> Result<Json<Character>> {
    let span = tracing::info_span!("wizard_create_character", %user_id);
    let _guard = span.enter();

    tracing::info!(name = %payload.name, class_id = payload.class_id, "Starting character creation wizard");

    // The documented "Invalid creation data" 400 has to be enforced here: without
    // it a blank name or an out-of-range ability score creates an unusable
    // character. Ability scores are validated against the 5e ruleset range.
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest("name must be 1-100 characters".into()));
    }
    for (label, score) in [
        ("str", payload.str),
        ("dex", payload.dex),
        ("con", payload.con),
        ("int", payload.int),
        ("wis", payload.wis),
        ("cha", payload.cha),
    ] {
        if !(1..=30).contains(&score) {
            return Err(AppError::BadRequest(format!(
                "{label} must be between 1 and 30"
            )));
        }
    }

    let size = match payload.size.as_deref() {
        None | Some("") => None,
        Some(size) => Some(parse_size(size).map_err(AppError::BadRequest)?),
    };

    // Validate skills if provided
    // (skill, proficiency_type, source, grant_key)
    type ValidatedSkill = (String, String, String, Option<String>);
    let validated_skills: Option<Vec<ValidatedSkill>> = if let Some(ref skills) = payload.skills {
        let mut list = Vec::with_capacity(skills.len());
        for s in skills {
            let skill_norm = s.skill.trim().to_lowercase();
            if !super::proficiencies::STANDARD_SKILL_NAMES.contains(&skill_norm.as_str()) {
                return Err(AppError::BadRequest(format!(
                    "Invalid skill '{}': must be one of the 18 standard skills",
                    s.skill
                )));
            }
            let mut prof_type = s
                .level
                .as_deref()
                .unwrap_or("proficiency")
                .trim()
                .to_lowercase();
            if prof_type == "proficient" {
                prof_type = "proficiency".to_string();
            }
            if prof_type != "proficiency" && prof_type != "expertise" {
                return Err(AppError::BadRequest(
                    "skill level must be 'proficiency' or 'expertise'".into(),
                ));
            }
            let source = s
                .source
                .as_deref()
                .unwrap_or("manual")
                .trim()
                .to_lowercase();
            if !super::proficiencies::VALID_PROFICIENCY_SOURCES.contains(&source.as_str()) {
                return Err(AppError::BadRequest(
                    "skill source must be 'class', 'background', 'species', 'feat', or 'manual'"
                        .into(),
                ));
            }
            let grant_key = s
                .grant_key
                .as_deref()
                .map(|g| g.trim().to_string())
                .filter(|g| !g.is_empty());
            list.push((skill_norm, prof_type, source, grant_key));
        }
        Some(list)
    } else {
        None
    };

    let mut tx = state.db.begin().await?;

    // Validate class exists inside the transaction before inserting anything
    let class_row = sqlx::query!(
        "SELECT hit_die FROM classes WHERE id = $1",
        payload.class_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("Class not found".into()))?;

    // Level 1 max HP = class hit die maximum + CON modifier, bounded below at 1
    let con_mod = crate::rules::ability_modifier(payload.con);
    let calculated_max_hp = (class_row.hit_die + con_mod).max(1);

    let row = sqlx::query!(
        r#"
        INSERT INTO characters (
            user_id, name, race_id, subrace_id, background_id,
            str, dex, con, int, wis, cha, max_hp, current_hp, temp_hp, hp_bonus,
            death_saves_successes, death_saves_failures,
            cp, sp, ep, gp, pp, languages, notes, size
        )
        VALUES (
            $1, $2, $3, $4, $5,
            $6, $7, $8, $9, $10, $11,
            $12, $12, 0, 0,
            0, 0, $13, $14, $15, $16, $17,
            $18, $19, $20
        )
        RETURNING id
        "#,
        user_id,
        payload.name,
        payload.race_id,
        payload.subrace_id,
        payload.background_id,
        payload.str,
        payload.dex,
        payload.con,
        payload.int,
        payload.wis,
        payload.cha,
        calculated_max_hp,
        payload.cp.unwrap_or(0).max(0),
        payload.sp.unwrap_or(0).max(0),
        payload.ep.unwrap_or(0).max(0),
        payload.gp.unwrap_or(0).max(0),
        payload.pp.unwrap_or(0).max(0),
        payload.languages.as_deref(),
        payload.notes.as_deref(),
        size
    )
    .fetch_one(&mut *tx)
    .await?;

    let char_id = row.id;

    tracing::info!(character_id = %char_id, "Saving Wizard Step: Basic Info");

    // Insert class (starting at level 1)
    sqlx::query!(
        "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, 1, true)",
        char_id,
        payload.class_id
    )
    .execute(&mut *tx)
    .await?;

    tracing::info!(character_id = %char_id, "Saving Wizard Step: Class Selection");

    if let (Some(race_id), Some(bonus_feat_id)) = (payload.race_id, payload.bonus_feat_id) {
        let race = sqlx::query!("SELECT grants_bonus_feat FROM races WHERE id = $1", race_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(crate::error::AppError::NotFound("Race not found".into()))?;

        if race.grants_bonus_feat.unwrap_or(false) {
            let feat = sqlx::query!(
                "SELECT has_uses, recharge_on FROM feats WHERE id = $1",
                bonus_feat_id
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(crate::error::AppError::NotFound(
                "Bonus feat not found".into(),
            ))?;

            let max_uses = if feat.has_uses { 1 } else { 0 };

            sqlx::query!(
                r#"
                INSERT INTO character_feats
                    (character_id, feat_id, uses_remaining, uses_max, recharge_on, source_type)
                VALUES ($1, $2, $3, $4, $5, 'race')
                "#,
                char_id,
                bonus_feat_id,
                max_uses,
                max_uses,
                feat.recharge_on,
            )
            .execute(&mut *tx)
            .await?;
        } else {
            return Err(crate::error::AppError::BadRequest(
                "Selected race does not grant a bonus feat".into(),
            ));
        }
    }

    // Insert background feat if granted by background
    if let Some(background_id) = payload.background_id {
        let bg = sqlx::query!(
            "SELECT grants_bonus_feat, granted_feat_id FROM backgrounds WHERE id = $1",
            background_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(crate::error::AppError::NotFound(
            "Background not found".into(),
        ))?;

        let feat_id_to_grant = payload.background_feat_id.or(bg.granted_feat_id);

        if let Some(feat_id) = feat_id_to_grant {
            let feat = sqlx::query!(
                "SELECT has_uses, recharge_on FROM feats WHERE id = $1",
                feat_id
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(crate::error::AppError::NotFound(
                "Background feat not found".into(),
            ))?;

            let max_uses = if feat.has_uses { 1 } else { 0 };

            sqlx::query!(
                r#"
                INSERT INTO character_feats
                    (character_id, feat_id, uses_remaining, uses_max, recharge_on, source_type)
                VALUES ($1, $2, $3, $4, $5, 'background')
                "#,
                char_id,
                feat_id,
                max_uses,
                max_uses,
                feat.recharge_on,
            )
            .execute(&mut *tx)
            .await?;
        } else if bg.grants_bonus_feat.unwrap_or(false) {
            return Err(crate::error::AppError::BadRequest(
                "Selected background grants a bonus feat, but no feat was provided".into(),
            ));
        }
    }

    tracing::info!(character_id = %char_id, "Saving Wizard Step: Background & Feats");

    if let Some(skills) = validated_skills {
        for (s_name, s_type, s_source, s_grant_key) in skills {
            // Same grant-key rules as the add-proficiency handler: proficiency
            // rows store `grant_key`, expertise rows store `expertise_grant_key`,
            // and an existing non-null key is never overwritten with NULL.
            sqlx::query!(
                r#"
                INSERT INTO character_proficiencies
                    (character_id, category, name, proficiency_type, source, grant_key, expertise_grant_key)
                VALUES (
                    $1, 'skill', $2, $3::text, $4,
                    CASE WHEN $3::text = 'proficiency' THEN $5::text ELSE NULL END,
                    CASE WHEN $3::text = 'expertise' THEN $5::text ELSE NULL END
                )
                ON CONFLICT (character_id, category, name)
                DO UPDATE SET
                    proficiency_type = EXCLUDED.proficiency_type,
                    source = EXCLUDED.source,
                    grant_key = CASE
                        WHEN EXCLUDED.proficiency_type = 'proficiency'
                            THEN COALESCE(EXCLUDED.grant_key, character_proficiencies.grant_key)
                        ELSE character_proficiencies.grant_key
                    END,
                    expertise_grant_key = CASE
                        WHEN EXCLUDED.proficiency_type = 'expertise'
                            THEN COALESCE(EXCLUDED.expertise_grant_key, character_proficiencies.expertise_grant_key)
                        ELSE character_proficiencies.expertise_grant_key
                    END
                "#,
                char_id,
                s_name,
                s_type,
                s_source,
                s_grant_key,
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    super::hp_bonus::after_change(&mut tx, char_id).await?;

    tx.commit().await?;

    tracing::info!(character_id = %char_id, "Character creation wizard completed successfully");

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
        char_id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(character))
}

// Helper: D&D 5e XP to Level
fn xp_to_level(xp: i32) -> i32 {
    if xp >= 355000 {
        20
    } else if xp >= 305000 {
        19
    } else if xp >= 265000 {
        18
    } else if xp >= 225000 {
        17
    } else if xp >= 195000 {
        16
    } else if xp >= 165000 {
        15
    } else if xp >= 140000 {
        14
    } else if xp >= 120000 {
        13
    } else if xp >= 100000 {
        12
    } else if xp >= 85000 {
        11
    } else if xp >= 64000 {
        10
    } else if xp >= 48000 {
        9
    } else if xp >= 34000 {
        8
    } else if xp >= 23000 {
        7
    } else if xp >= 14000 {
        6
    } else if xp >= 6500 {
        5
    } else if xp >= 2700 {
        4
    } else if xp >= 900 {
        3
    } else if xp >= 300 {
        2
    } else {
        1
    }
}

// PUT /characters/:id
#[utoipa::path(
    put,
    path = "/characters/{id}",
    tag = "characters",
    summary = "Update character core attributes",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = UpdateCharacter,
    responses(
        (status = 200, description = "Character updated", body = Character),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found or access denied", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_character(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<UpdateCharacter>,
) -> Result<Json<Character>> {
    let span = tracing::info_span!("wizard_update_character", %id, %user_id);
    let _guard = span.enter();

    tracing::info!(character_id = %id, "Starting character update (wizard step)");

    if payload.max_hp < 1 {
        return Err(AppError::BadRequest("max_hp must be at least 1".into()));
    }
    if payload.temp_hp < 0 {
        return Err(AppError::BadRequest("temp_hp cannot be negative".into()));
    }

    for (label, score) in [
        ("str", payload.str),
        ("dex", payload.dex),
        ("con", payload.con),
        ("int", payload.int),
        ("wis", payload.wis),
        ("cha", payload.cha),
    ] {
        if !(1..=30).contains(&score) {
            return Err(AppError::BadRequest(format!(
                "{label} must be between 1 and 30"
            )));
        }
    }

    let size = match payload.size.as_deref() {
        None => None,
        Some("") => Some(""),
        Some(size) => Some(parse_size(size).map_err(AppError::BadRequest)?),
    };

    let clamped_current_hp = payload.current_hp.clamp(0, payload.max_hp);

    let mut tx = state.db.begin().await?;
    super::hp_bonus::before_change(&mut tx, id).await?;

    let updated = sqlx::query!(
        r#"
        UPDATE characters SET
            name = $1, race_id = $2, subrace_id = $3, background_id = $4,
            str = $5, dex = $6, con = $7, int = $8, wis = $9, cha = $10,
            max_hp = $11, experience_pts = $12, current_hp = $13, temp_hp = $14,
            inspiration = COALESCE($15, inspiration), notes = COALESCE($16, notes),
            death_saves_successes = COALESCE($17, death_saves_successes),
            death_saves_failures = COALESCE($18, death_saves_failures),
            cp = COALESCE($19, cp),
            sp = COALESCE($20, sp),
            ep = COALESCE($21, ep),
            gp = COALESCE($22, gp),
            pp = COALESCE($23, pp),
            languages = COALESCE($24, languages),
            size = NULLIF(COALESCE($25, size), ''),
            updated_at = now()
        WHERE id = $26 AND user_id = $27
        RETURNING id
        "#,
        payload.name,
        payload.race_id,
        payload.subrace_id,
        payload.background_id,
        payload.str,
        payload.dex,
        payload.con,
        payload.int,
        payload.wis,
        payload.cha,
        payload.max_hp,
        payload.experience_pts,
        clamped_current_hp,
        payload.temp_hp,
        payload.inspiration,
        payload.notes,
        payload.death_saves_successes,
        payload.death_saves_failures,
        payload.cp,
        payload.sp,
        payload.ep,
        payload.gp,
        payload.pp,
        payload.languages.as_deref(),
        size,
        id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound(
        "Character not found or access denied".into(),
    ))?;

    tracing::info!(character_id = %updated.id, "Updated Stats for character {}", updated.id);

    // Update primary class if provided
    if let Some(class_id) = payload.class_id {
        tracing::info!(character_id = %updated.id, class_id, "Saving Wizard Step: Class Selection");

        // Only a class the character does not have yet takes its level from XP.
        // An existing class keeps its level: a multiclass or milestone
        // character's XP says nothing about it.
        let new_level = xp_to_level(payload.experience_pts);

        let inserted = sqlx::query!(
            r#"
            INSERT INTO character_classes (character_id, class_id, level, is_primary)
            VALUES ($1, $2, $3, true)
            ON CONFLICT (character_id, class_id) DO NOTHING
            "#,
            updated.id,
            class_id,
            new_level
        )
        .execute(&mut *tx)
        .await?;

        if inserted.rows_affected() > 0 && new_level == 20 {
            super::capstone::apply(&mut tx, updated.id, class_id, 0).await?;
        }

        // Mark this class as primary, others as non-primary
        sqlx::query!(
            "UPDATE character_classes SET is_primary = (class_id = $2) WHERE character_id = $1",
            updated.id,
            class_id
        )
        .execute(&mut *tx)
        .await?;
    }

    // Update subclass on primary class if provided
    if let Some(subclass_id) = payload.subclass_id {
        tracing::info!(character_id = %updated.id, "Saving Wizard Step: Subclass Selection");
        let primary = sqlx::query!(
            "SELECT class_id, level FROM character_classes WHERE character_id = $1 AND is_primary = true",
            updated.id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound(
            "Character has no primary class".into(),
        ))?;

        let subclass = sqlx::query!(
            "SELECT unlock_level FROM subclasses WHERE id = $1 AND class_id = $2",
            subclass_id,
            primary.class_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound(
            "Subclass not found for this class".into(),
        ))?;

        if primary.level < subclass.unlock_level {
            return Err(AppError::BadRequest(format!(
                "This subclass unlocks at level {}",
                subclass.unlock_level
            )));
        }

        sqlx::query!(
            "UPDATE character_classes SET subclass_id = $1 WHERE character_id = $2 AND is_primary = true",
            subclass_id,
            updated.id
        )
        .execute(&mut *tx)
        .await?;
    }

    super::hp_bonus::after_change(&mut tx, updated.id).await?;
    tx.commit().await?;

    tracing::info!(character_id = %updated.id, "Updated Stats for character");

    // NEW: Grant lineage spells if level changed or newly assigned
    let _ = crate::handlers::characters::race_lineage::grant_lineage_spells_for_character(
        &state.db, updated.id,
    )
    .await;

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
        updated.id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(character))
}

// DELETE /characters/:id
#[utoipa::path(
    delete,
    path = "/characters/{id}",
    tag = "characters",
    summary = "Delete a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 204, description = "Character deleted"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found or access denied", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn delete_character(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
) -> Result<StatusCode> {
    let result = sqlx::query!(
        "DELETE FROM characters WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "Character not found or access denied".into(),
        ));
    }

    Ok(StatusCode::NO_CONTENT)
}
