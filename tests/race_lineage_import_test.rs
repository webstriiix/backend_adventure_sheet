mod common;

use adventure_sheets::importers::import_races::import_xphb_lineages;
use common::TestApp;
use serde_json::Value;
use sqlx::PgPool;
use std::fs;

#[sqlx::test(migrations = "./migrations")]
async fn test_importer_race_lineages(pool: PgPool) {
    let app = TestApp::new(pool);

    // Read actual JSON data
    let data_str =
        fs::read_to_string("adventure_sheet_json/data/races.json").expect("read races.json");
    let data: Value = serde_json::from_str(&data_str).expect("parse races.json");

    // Call the generic importer directly
    import_xphb_lineages(&app.pool, &data)
        .await
        .expect("import lineages");

    // Verify total count = 27
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM race_lineages WHERE source_id = (SELECT id FROM sources WHERE slug = 'XPHB')"
    )
    .fetch_one(&app.pool)
    .await
    .expect("count total");
    assert_eq!(total, 27, "expected 27 lineage rows for XPHB");

    // Verify groups
    let groups = sqlx::query_as::<_, (String, i64)>(
        "SELECT lineage_type, COUNT(*) FROM race_lineages WHERE source_id = (SELECT id FROM sources WHERE slug = 'XPHB') GROUP BY lineage_type ORDER BY 1"
    )
    .fetch_all(&app.pool)
    .await
    .expect("group by");

    let mut found = std::collections::HashMap::new();
    for (lt, cnt) in groups {
        found.insert(lt, cnt);
    }

    assert_eq!(
        found.get("elven_lineage").copied().unwrap_or(0),
        3,
        "Elf lineages missing? regression guard!"
    );
    assert_eq!(found.get("giant_ancestry").copied().unwrap_or(0), 6);
    assert_eq!(found.get("draconic_ancestry").copied().unwrap_or(0), 10);
    assert_eq!(found.get("fiendish_legacy").copied().unwrap_or(0), 3);
    assert_eq!(found.get("gnomish_lineage").copied().unwrap_or(0), 2);
    assert_eq!(found.get("celestial_revelation").copied().unwrap_or(0), 3);

    // Verify Elf spell_data
    let drow_spell: Option<Value> = sqlx::query_scalar(
        "SELECT spell_data FROM race_lineages WHERE lineage_name = 'Drow' AND lineage_type = 'elven_lineage'"
    )
    .fetch_optional(&app.pool)
    .await
    .expect("get drow spell");
    assert!(drow_spell.is_some(), "Drow must have spell_data");
    let s = drow_spell.unwrap();
    assert_eq!(s["level_3_spell"].as_str(), Some("Faerie Fire"));
    assert_eq!(s["level_5_spell"].as_str(), Some("Darkness"));
    assert_eq!(s["cantrip"].as_str(), Some("Dancing Lights"));

    let high_elf_spell: Option<Value> = sqlx::query_scalar(
        "SELECT spell_data FROM race_lineages WHERE lineage_name = 'High Elf' AND lineage_type = 'elven_lineage'"
    )
    .fetch_optional(&app.pool)
    .await
    .expect("get high elf spell");
    assert!(high_elf_spell.is_some(), "High Elf must have spell_data");
    let s = high_elf_spell.unwrap();
    assert_eq!(s["level_3_spell"].as_str(), Some("Detect Magic"));
    assert_eq!(s["level_5_spell"].as_str(), Some("Misty Step"));
    assert_eq!(s["cantrip"].as_str(), Some("Prestidigitation"));

    // Dragonborn ability_data
    let black_dragon: Option<Value> = sqlx::query_scalar(
        "SELECT ability_data FROM race_lineages WHERE lineage_name = 'Black' AND lineage_type = 'draconic_ancestry'"
    )
    .fetch_optional(&app.pool)
    .await
    .expect("get black dragon ability");
    assert!(black_dragon.is_some());
    assert_eq!(black_dragon.unwrap()["damage_type"].as_str(), Some("Acid"));
}
