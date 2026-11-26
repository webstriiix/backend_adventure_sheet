use adventure_sheets::importers::import_helpers::{
    extract_primary_ability, extract_primary_ability_groups, upsert_class,
};
use serde_json::json;
use sqlx::PgPool;

mod common;
use common::TestApp;

#[test]
fn test_extractor_with_xphb_classes() {
    // 1. Fighter: [{"str": true}, {"dex": true}]
    let fighter_json = json!([{"str": true}, {"dex": true}]);
    assert_eq!(
        extract_primary_ability_groups(&fighter_json),
        Some(json!([["str"], ["dex"]]))
    );
    assert_eq!(extract_primary_ability(&fighter_json), vec!["str", "dex"]);

    // 2. Monk: [{"dex": true, "wis": true}]
    let monk_json = json!([{"dex": true, "wis": true}]);
    assert_eq!(
        extract_primary_ability_groups(&monk_json),
        Some(json!([["dex", "wis"]]))
    );
    assert_eq!(extract_primary_ability(&monk_json), vec!["dex", "wis"]);

    // 3. Paladin: [{"str": true, "cha": true}]
    let paladin_json = json!([{"str": true, "cha": true}]);
    assert_eq!(
        extract_primary_ability_groups(&paladin_json),
        Some(json!([["str", "cha"]]))
    );
    assert_eq!(extract_primary_ability(&paladin_json), vec!["str", "cha"]);

    // 4. Ranger: [{"dex": true, "wis": true}]
    let ranger_json = json!([{"dex": true, "wis": true}]);
    assert_eq!(
        extract_primary_ability_groups(&ranger_json),
        Some(json!([["dex", "wis"]]))
    );
    assert_eq!(extract_primary_ability(&ranger_json), vec!["dex", "wis"]);

    // 5. Barbarian: [{"str": true}]
    let barbarian_json = json!([{"str": true}]);
    assert_eq!(
        extract_primary_ability_groups(&barbarian_json),
        Some(json!([["str"]]))
    );
    assert_eq!(extract_primary_ability(&barbarian_json), vec!["str"]);

    // 6. Missing or empty primaryAbility
    assert_eq!(extract_primary_ability_groups(&json!(null)), None);
    assert_eq!(extract_primary_ability(&json!(null)), Vec::<String>::new());
    assert_eq!(extract_primary_ability_groups(&json!([])), None);
    assert_eq!(extract_primary_ability(&json!([])), Vec::<String>::new());
}

#[sqlx::test(migrations = "./migrations")]
async fn test_upsert_class_sets_and_updates_primary_ability_groups(pool: PgPool) {
    let app = TestApp::new(pool);

    let source_id = sqlx::query_scalar!(
        "INSERT INTO sources (slug, full_name) VALUES ('XPHB_TEST', 'Test XPHB') RETURNING id"
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // First insert a legacy class row without primary_ability_groups and with partial primary_ability
    sqlx::query!(
        r#"
        INSERT INTO classes (name, source_id, hit_die, primary_ability, primary_ability_groups)
        VALUES ('Monk', $1, 8, '{"dex"}', NULL)
        "#,
        source_id
    )
    .execute(&app.pool)
    .await
    .unwrap();

    // Now simulate re-importing the Monk class with full XPHB primaryAbility
    let monk_class_json = json!({
        "name": "Monk",
        "hd": { "faces": 8 },
        "primaryAbility": [{"dex": true, "wis": true}],
        "classFeatures": []
    });

    let class_id = upsert_class(&app.pool, &monk_class_json, source_id)
        .await
        .unwrap();

    let row = sqlx::query!(
        "SELECT primary_ability, primary_ability_groups FROM classes WHERE id = $1",
        class_id
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Both columns must be updated properly
    assert_eq!(
        row.primary_ability,
        Some(vec!["dex".to_string(), "wis".to_string()])
    );
    assert_eq!(row.primary_ability_groups, Some(json!([["dex", "wis"]])));
}
