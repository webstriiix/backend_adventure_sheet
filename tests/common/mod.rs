#![allow(dead_code)]

use adventure_sheets::{
    config::Config,
    db::AppState,
    routes::all_routes,
    services::auth::{create_token, hash_password},
};
use axum::Router;
use sqlx::PgPool;
use uuid::Uuid;

pub const TEST_JWT_SECRET: &str = "test-secret-key-for-unit-tests-12345";

pub struct TestApp {
    pub pool: PgPool,
    pub router: Router,
    pub config: Config,
}

impl TestApp {
    pub fn new(pool: PgPool) -> Self {
        let config = Config {
            database_url: "postgres://isolated_test_db".to_string(),
            jwt_secret: TEST_JWT_SECRET.to_string(),
            port: 8080,
            enable_swagger: true,
            admin_token: Some("test-admin-token-12345".to_string()),
            enable_signup: true,
            require_login: false,
        };

        let state = AppState {
            db: pool.clone(),
            config: config.clone(),
        };

        let router = all_routes(&state).with_state(state);

        Self {
            pool,
            router,
            config,
        }
    }
}

pub async fn seed_source(pool: &PgPool, slug: &str, full_name: &str) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ($1, $2, false)
        ON CONFLICT (slug) DO UPDATE SET full_name = EXCLUDED.full_name
        RETURNING id
        "#,
        slug,
        full_name
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed source")
}

pub async fn seed_class(pool: &PgPool, name: &str, source_id: i32) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels)
        VALUES ($1, $2, 10, ARRAY[4, 8, 12, 16, 19]::integer[])
        ON CONFLICT (name, source_id) DO UPDATE SET hit_die = EXCLUDED.hit_die
        RETURNING id
        "#,
        name,
        source_id
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed class")
}

/// Seed a spellcasting class with its slot table, caster progression and
/// (for Pact Magic classes) its class table.
///
/// This is a new helper; `seed_class` keeps its original signature so the
/// older tests are unaffected.
/// Seed a spellcasting class with its slot table, caster progression and
/// (for Pact Magic classes) its class table, and optionally spellcasting ability.
pub async fn seed_caster_class_with_ability(
    pool: &PgPool,
    name: &str,
    source_id: i32,
    caster_progression: &str,
    spellcasting_ability: Option<&str>,
    spell_slots: serde_json::Value,
    class_table: serde_json::Value,
) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels, caster_progression, spellcasting_ability, spell_slots, class_table)
        VALUES ($1, $2, 10, ARRAY[4, 8, 12, 16, 19]::integer[], $3, $4, $5, $6)
        ON CONFLICT (name, source_id) DO UPDATE SET
            caster_progression = EXCLUDED.caster_progression,
            spellcasting_ability = EXCLUDED.spellcasting_ability,
            spell_slots = EXCLUDED.spell_slots,
            class_table = EXCLUDED.class_table
        RETURNING id
        "#,
        name,
        source_id,
        caster_progression,
        spellcasting_ability,
        spell_slots,
        class_table
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed caster class with ability")
}

pub async fn seed_caster_class(
    pool: &PgPool,
    name: &str,
    source_id: i32,
    caster_progression: &str,
    spell_slots: serde_json::Value,
    class_table: serde_json::Value,
) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, asi_levels, caster_progression, spell_slots, class_table)
        VALUES ($1, $2, 10, ARRAY[4, 8, 12, 16, 19]::integer[], $3, $4, $5)
        ON CONFLICT (name, source_id) DO UPDATE SET
            caster_progression = EXCLUDED.caster_progression,
            spell_slots = EXCLUDED.spell_slots,
            class_table = EXCLUDED.class_table
        RETURNING id
        "#,
        name,
        source_id,
        caster_progression,
        spell_slots,
        class_table
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed caster class")
}

/// Assign a class to a character at the given level.
pub async fn assign_class(
    pool: &PgPool,
    character_id: Uuid,
    class_id: i32,
    level: i32,
    is_primary: bool,
) {
    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary)
        VALUES ($1, $2, $3, $4)
        "#,
        character_id,
        class_id,
        level,
        is_primary
    )
    .execute(pool)
    .await
    .expect("Failed to assign class");
}

pub async fn seed_spell(
    pool: &PgPool,
    name: &str,
    source_id: i32,
    level: i32,
    school: &str,
) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO spells (name, source_id, level, school)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (name, source_id) DO UPDATE SET level = EXCLUDED.level
        RETURNING id
        "#,
        name,
        source_id,
        level,
        school
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed spell")
}

pub async fn seed_race(pool: &PgPool, name: &str, source_id: i32) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries, trait_tags)
        VALUES ($1, $2, ARRAY['Medium'], '{"walk":30}'::jsonb, '[]'::jsonb, '[]'::jsonb, '{}'::text[])
        ON CONFLICT (name, source_id) DO UPDATE SET source_id = EXCLUDED.source_id
        RETURNING id
        "#,
        name,
        source_id
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed race")
}

pub async fn seed_feat(pool: &PgPool, name: &str, source_id: i32) -> i32 {
    sqlx::query_scalar!(
        r#"
        INSERT INTO feats (name, source_id, has_uses, recharge_on, entries)
        VALUES ($1, $2, false, NULL, '[]'::jsonb)
        ON CONFLICT (name, source_id) DO UPDATE SET has_uses = EXCLUDED.has_uses
        RETURNING id
        "#,
        name,
        source_id
    )
    .fetch_one(pool)
    .await
    .expect("Failed to seed feat")
}

pub async fn create_test_user(pool: &PgPool, username: &str, secret: &str) -> (Uuid, String) {
    let password_hash = hash_password("password123").expect("Failed to hash password");
    let email = format!("{}@test.com", username);

    let user_id = sqlx::query_scalar!(
        r#"
        INSERT INTO users (username, email, password_hash)
        VALUES ($1, $2, $3)
        ON CONFLICT (email) DO UPDATE SET username = EXCLUDED.username
        RETURNING id
        "#,
        username,
        email,
        password_hash,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to insert test user");

    let token = create_token(user_id, secret).expect("Failed to create token");
    (user_id, token)
}

pub async fn create_test_character(pool: &PgPool, user_id: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar!(
        r#"
        INSERT INTO characters (
            user_id, name, str, dex, con, int, wis, cha, max_hp, current_hp
        )
        VALUES ($1, $2, 10, 10, 10, 10, 10, 10, 20, 20)
        RETURNING id
        "#,
        user_id,
        name,
    )
    .fetch_one(pool)
    .await
    .expect("Failed to insert test character")
}

pub fn bearer(token: &str) -> String {
    format!("Bearer {}", token)
}
