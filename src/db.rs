use sqlx::PgPool;

use crate::config::Config;

#[derive(Debug, Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Config,
}

pub async fn create_pool(database_url: &str) -> PgPool {
    sqlx::PgPool::connect(database_url)
        .await
        .expect("Failed to connect to Database!!!")
}

/// Run all pending SQL migrations against the pool.
/// Embeds the migrations/ directory at compile time.
pub async fn run_migrations(pool: &PgPool) {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .expect("Migrations failed!!!");
    crate::importers::feature_grants::seed_feature_grants(pool)
        .await
        .expect("Failed to seed feature_grants!!!");
}

/// Add XPHB/2024 columns to the races table.
/// Can be used standalone for one-off schema updates outside of
/// `run_migrations`. Safe to call multiple times — uses `ADD COLUMN IF NOT EXISTS`.
pub async fn add_xphb_race_columns(pool: &PgPool) {
    // The same DDL is also available as a standalone SQL migration at
    // migrations/20260922000000_add_xphb_race_columns.sql.
    sqlx::query(
        r#"
        ALTER TABLE races
        ADD COLUMN IF NOT EXISTS primary_ability TEXT[] DEFAULT '{}',
        ADD COLUMN IF NOT EXISTS asi_choices JSONB DEFAULT jsonb_build_object(),
        ADD COLUMN IF NOT EXISTS optional_features JSONB DEFAULT jsonb_build_object(),
        ADD COLUMN IF NOT EXISTS lineage_options JSONB DEFAULT jsonb_build_object()
        "#,
    )
    .execute(pool)
    .await
    .expect("Failed to add XPHB race columns");
}
