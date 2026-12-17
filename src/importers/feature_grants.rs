use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;

#[derive(Debug, Clone, Deserialize)]
pub struct FeatureGrantSeed {
    pub grant_key: String,
    pub kind: String,
    pub source_slug: String,
    pub class_name: String,
    #[serde(default)]
    pub subclass_short_name: String,
    pub feature_name: String,
    pub level: i32,
    pub grant_type: String,
    pub count: i32,
    pub options: Option<Value>,
    #[serde(default)]
    pub repeatable: bool,
    pub notes: Option<String>,
}

const FEATURE_GRANTS_JSON: &str = include_str!("../../data/feature_grants.json");

pub fn load_feature_grants() -> Result<Vec<FeatureGrantSeed>, serde_json::Error> {
    serde_json::from_str(FEATURE_GRANTS_JSON)
}

pub async fn seed_feature_grants(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let grants = load_feature_grants().map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    let mut inserted = 0usize;

    for g in &grants {
        sqlx::query(
            r#"
            INSERT INTO feature_grants (
                grant_key,
                kind,
                source_slug,
                class_name,
                subclass_short_name,
                feature_name,
                level,
                grant_type,
                count,
                options,
                repeatable,
                notes
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            ON CONFLICT (grant_key) DO UPDATE SET
                kind = EXCLUDED.kind,
                source_slug = EXCLUDED.source_slug,
                class_name = EXCLUDED.class_name,
                subclass_short_name = EXCLUDED.subclass_short_name,
                feature_name = EXCLUDED.feature_name,
                level = EXCLUDED.level,
                grant_type = EXCLUDED.grant_type,
                count = EXCLUDED.count,
                options = EXCLUDED.options,
                repeatable = EXCLUDED.repeatable,
                notes = EXCLUDED.notes
            "#,
        )
        .bind(&g.grant_key)
        .bind(&g.kind)
        .bind(&g.source_slug)
        .bind(&g.class_name)
        .bind(&g.subclass_short_name)
        .bind(&g.feature_name)
        .bind(g.level)
        .bind(&g.grant_type)
        .bind(g.count)
        .bind(&g.options)
        .bind(g.repeatable)
        .bind(&g.notes)
        .execute(pool)
        .await?;
        inserted += 1;
    }

    Ok(inserted)
}
