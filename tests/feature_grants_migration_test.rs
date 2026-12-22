mod common;

use adventure_sheets::importers::feature_grants::seed_feature_grants;
use sqlx::PgPool;

#[sqlx::test(migrations = "./migrations")]
async fn seed_feature_grants_is_idempotent_and_contains_core_entries(pool: PgPool) {
    let first = seed_feature_grants(&pool)
        .await
        .expect("first seed_feature_grants should succeed");
    let second = seed_feature_grants(&pool)
        .await
        .expect("second seed_feature_grants should succeed");

    assert_eq!(first, second);
    assert!(first > 0);

    let total_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM feature_grants")
        .fetch_one(&pool)
        .await
        .expect("count feature_grants");
    assert_eq!(total_rows as usize, first);

    let scholar_grant: Option<(String, i32, i32)> = sqlx::query_as(
        "SELECT grant_type, count, level FROM feature_grants WHERE grant_key = 'class:xphb:wizard:scholar:2:expertise'",
    )
    .fetch_optional(&pool)
    .await
    .expect("query wizard scholar");
    assert_eq!(scholar_grant, Some(("expertise".to_string(), 1, 2)));

    let epic_boon: Option<(String, i32)> = sqlx::query_as(
        "SELECT grant_type, level FROM feature_grants WHERE grant_key = 'class:xphb:wizard:epic_boon:19:epic_boon'",
    )
    .fetch_optional(&pool)
    .await
    .expect("query epic boon");
    assert_eq!(epic_boon, Some(("epic_boon".to_string(), 19)));

    let polyglot: Option<(String, i32)> = sqlx::query_as(
        "SELECT grant_type, count FROM feature_grants WHERE grant_key = 'class:tacticianr20:tactician:polyglot:1:language'",
    )
    .fetch_optional(&pool)
    .await
    .expect("query tactician polyglot");
    assert_eq!(polyglot, Some(("language".to_string(), 2)));
}

#[sqlx::test(migrations = "./migrations")]
async fn grant_key_columns_accept_and_return_values(pool: PgPool) {
    let (user_id, _) =
        common::create_test_user(&pool, "grantkey@example.com", common::TEST_JWT_SECRET).await;
    let char_id = common::create_test_character(&pool, user_id, "Grant Key Tester").await;

    sqlx::query(
        "INSERT INTO character_proficiencies (character_id, category, name, proficiency_type, grant_key) VALUES ($1, 'skill', 'arcana', 'expertise', 'class:xphb:wizard:scholar:2:expertise')",
    )
    .bind(char_id)
    .execute(&pool)
    .await
    .expect("insert proficiency with grant_key");

    let prof_key: Option<String> = sqlx::query_scalar(
        "SELECT grant_key FROM character_proficiencies WHERE character_id = $1 AND name = 'arcana'",
    )
    .bind(char_id)
    .fetch_one(&pool)
    .await
    .expect("read proficiency grant_key");
    assert_eq!(
        prof_key.as_deref(),
        Some("class:xphb:wizard:scholar:2:expertise")
    );

    sqlx::query(
        "INSERT INTO character_weapon_masteries (character_id, mastery_name, source_level, grant_key) VALUES ($1, 'Dagger (Nick)', 1, 'class:tacticianr20:tactician:weapon_mastery:1:weapon_mastery')",
    )
    .bind(char_id)
    .execute(&pool)
    .await
    .expect("insert weapon mastery with grant_key");

    let mastery_key: Option<String> = sqlx::query_scalar(
        "SELECT grant_key FROM character_weapon_masteries WHERE character_id = $1",
    )
    .bind(char_id)
    .fetch_one(&pool)
    .await
    .expect("read weapon mastery grant_key");
    assert_eq!(
        mastery_key.as_deref(),
        Some("class:tacticianr20:tactician:weapon_mastery:1:weapon_mastery")
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn invalid_grant_type_is_rejected_by_check_constraint(pool: PgPool) {
    let res = sqlx::query(
        r#"
        INSERT INTO feature_grants (
            grant_key, kind, source_slug, class_name, subclass_short_name,
            feature_name, level, grant_type, count
        )
        VALUES ('bad:key', 'class', 'XPHB', 'Wizard', '', 'Bad', 1, 'invalid_type', 1)
        "#,
    )
    .execute(&pool)
    .await;

    assert!(
        res.is_err(),
        "invalid grant_type must fail CHECK constraint"
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn feature_grants_covers_all_xphb_classes_asi_and_epic_boon(pool: PgPool) {
    let seeded = seed_feature_grants(&pool)
        .await
        .expect("seed feature grants");
    assert_eq!(seeded, 86);

    let xphb_classes = [
        ("Barbarian", 4i64),
        ("Bard", 4),
        ("Cleric", 4),
        ("Druid", 4),
        ("Fighter", 6),
        ("Monk", 4),
        ("Paladin", 4),
        ("Ranger", 4),
        ("Rogue", 5),
        ("Sorcerer", 4),
        ("Warlock", 4),
        ("Wizard", 4),
    ];

    for (cls, expected_asi) in xphb_classes {
        let asi_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM feature_grants WHERE source_slug = 'XPHB' AND class_name = $1 AND grant_type = 'asi'",
        )
        .bind(cls)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(asi_count, expected_asi, "ASI count mismatch for {cls}");

        let epic_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM feature_grants WHERE source_slug = 'XPHB' AND class_name = $1 AND grant_type = 'epic_boon' AND level = 19",
        )
        .bind(cls)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(epic_count, 1, "Epic Boon L19 missing for {cls}");
    }

    let scholar_opts: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT options FROM feature_grants WHERE grant_key = 'subclass:tacticianr20:tactician:scholar:bonus_proficiencies:3:skill'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        scholar_opts,
        Some(serde_json::json!(["Arcana", "History", "Investigation"]))
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn run_migrations_seeds_feature_grants_automatically(pool: PgPool) {
    adventure_sheets::db::run_migrations(&pool).await;
    let total_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM feature_grants")
        .fetch_one(&pool)
        .await
        .expect("count feature_grants");
    assert!(
        total_rows >= 86,
        "expected >= 86 seeded feature_grants, got {total_rows}"
    );
}
