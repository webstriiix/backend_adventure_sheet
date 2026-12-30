use crate::{error::Result, rules};
use sqlx::PgConnection;
use uuid::Uuid;

async fn expected(conn: &mut PgConnection, character_id: Uuid) -> Result<i32> {
    let total_level: i32 = sqlx::query_scalar!(
        "SELECT COALESCE(SUM(level), 0)::int FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(0);

    let tough: bool = sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM character_feats cf
            JOIN feats f ON f.id = cf.feat_id
            WHERE cf.character_id = $1 AND f.name = 'Tough'
        )
        "#,
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(false);

    let boon_of_fortitude: bool = sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM character_feats cf
            JOIN feats f ON f.id = cf.feat_id
            WHERE cf.character_id = $1 AND f.name = 'Boon of Fortitude'
        )
        "#,
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(false);

    let dwarven: bool = sqlx::query_scalar!(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM characters c
            JOIN races r ON r.id = c.race_id
            LEFT JOIN sources s ON s.id = r.source_id
            LEFT JOIN subraces sr ON sr.id = c.subrace_id
            WHERE c.id = $1
              AND r.name = 'Dwarf'
              AND (s.slug = 'XPHB' OR sr.name = 'Hill')
        )
        "#,
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(false);

    let draconic_sorcerer_level: i32 = sqlx::query_scalar!(
        r#"
        SELECT COALESCE(MAX(cc.level), 0)::int
        FROM character_classes cc
        JOIN classes cl ON cl.id = cc.class_id
        JOIN subclasses sc ON sc.id = cc.subclass_id
        WHERE cc.character_id = $1
          AND cl.name = 'Sorcerer'
          AND sc.short_name = 'Draconic'
          AND cc.level >= sc.unlock_level
        "#,
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(0);

    Ok(rules::max_hp_bonus(&rules::HpBonusSources {
        total_level,
        tough,
        boon_of_fortitude,
        dwarven,
        draconic_sorcerer_level,
    }))
}

pub async fn before_change(conn: &mut PgConnection, character_id: Uuid) -> Result<()> {
    let row = sqlx::query!(
        "SELECT hp_bonus FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(r) = row
        && r.hp_bonus.is_none()
    {
        let exp = expected(conn, character_id).await?;
        sqlx::query!(
            "UPDATE characters SET hp_bonus = $1 WHERE id = $2",
            exp,
            character_id
        )
        .execute(&mut *conn)
        .await?;
    }

    Ok(())
}

pub async fn after_change(conn: &mut PgConnection, character_id: Uuid) -> Result<i32> {
    let exp = expected(conn, character_id).await?;
    let row = sqlx::query!(
        "SELECT max_hp, current_hp, hp_bonus FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let diff = exp - row.hp_bonus.unwrap_or(0);
    if diff == 0 {
        if row.hp_bonus != Some(exp) {
            sqlx::query!(
                "UPDATE characters SET hp_bonus = $1 WHERE id = $2",
                exp,
                character_id
            )
            .execute(&mut *conn)
            .await?;
        }
        return Ok(0);
    }

    let new_max = (row.max_hp + diff).max(1);
    let new_current = if row.current_hp > 0 {
        (row.current_hp + diff).clamp(1, new_max)
    } else {
        0
    };

    sqlx::query!(
        "UPDATE characters SET max_hp = $1, current_hp = $2, hp_bonus = $3 WHERE id = $4",
        new_max,
        new_current,
        exp,
        character_id
    )
    .execute(&mut *conn)
    .await?;

    Ok(new_max - row.max_hp)
}
