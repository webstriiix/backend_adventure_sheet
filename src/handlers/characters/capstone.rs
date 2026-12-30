use crate::{error::Result, rules};
use sqlx::PgConnection;
use uuid::Uuid;

pub struct Reverted {
    pub first_ability: &'static str,
    pub first_amount: i32,
    pub second_ability: &'static str,
    pub second_amount: i32,
    pub hp: i32,
}

fn ability_deltas(first: (&str, i32), second: (&str, i32)) -> [i32; 6] {
    let mut deltas = [0i32; 6];
    for (ability, amt) in [first, second] {
        match ability {
            "str" => deltas[0] += amt,
            "dex" => deltas[1] += amt,
            "con" => deltas[2] += amt,
            "int" => deltas[3] += amt,
            "wis" => deltas[4] += amt,
            "cha" => deltas[5] += amt,
            _ => {}
        }
    }
    deltas
}

pub async fn apply(
    conn: &mut PgConnection,
    character_id: Uuid,
    class_id: i32,
    level_before: i32,
) -> Result<i32> {
    if level_before >= 20 {
        return Ok(0);
    }

    let cc = sqlx::query!(
        r#"
        SELECT cc.level, cc.capstone_hp, c.name AS class_name, s.slug AS source_slug
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        JOIN sources s ON s.id = c.source_id
        WHERE cc.character_id = $1 AND cc.class_id = $2
        FOR UPDATE OF cc
        "#,
        character_id,
        class_id
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(cc) = cc else {
        return Ok(0);
    };

    if cc.level != 20 || cc.capstone_hp.is_some() {
        return Ok(0);
    }

    let Some(cap) = rules::capstone_scores(&cc.class_name, &cc.source_slug) else {
        return Ok(0);
    };

    let char_row = sqlx::query!(
        "SELECT str, dex, con, int, wis, cha, max_hp, current_hp FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let total_level: i32 = sqlx::query_scalar!(
        "SELECT COALESCE(SUM(level), 0)::int FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?
    .unwrap_or(0)
    .max(1);

    let score_for = |ability: &str| -> i32 {
        match ability {
            "str" => char_row.str,
            "dex" => char_row.dex,
            "con" => char_row.con,
            "int" => char_row.int,
            "wis" => char_row.wis,
            "cha" => char_row.cha,
            _ => 0,
        }
    };

    let inc_first = rules::capped_increase(score_for(cap.first), cap.amount, cap.cap);
    let inc_second = rules::capped_increase(score_for(cap.second), cap.amount, cap.cap);

    let con_inc = if cap.first == "con" {
        inc_first
    } else if cap.second == "con" {
        inc_second
    } else {
        0
    };

    let hp_gain = if con_inc != 0 {
        (rules::ability_modifier(char_row.con + con_inc) - rules::ability_modifier(char_row.con))
            * total_level
    } else {
        0
    };

    let new_max_hp = (char_row.max_hp + hp_gain).max(1);
    let actual_hp_gain = new_max_hp - char_row.max_hp;
    let new_current_hp = if char_row.current_hp > 0 {
        (char_row.current_hp + actual_hp_gain).clamp(1, new_max_hp)
    } else {
        0
    };

    let [d_str, d_dex, d_con, d_int, d_wis, d_cha] =
        ability_deltas((cap.first, inc_first), (cap.second, inc_second));

    sqlx::query!(
        r#"
        UPDATE characters SET
            str = str + $1, dex = dex + $2, con = con + $3,
            int = int + $4, wis = wis + $5, cha = cha + $6,
            max_hp = $7, current_hp = $8
        WHERE id = $9
        "#,
        d_str,
        d_dex,
        d_con,
        d_int,
        d_wis,
        d_cha,
        new_max_hp,
        new_current_hp,
        character_id
    )
    .execute(&mut *conn)
    .await?;

    sqlx::query!(
        r#"
        UPDATE character_classes
        SET capstone_first = $1, capstone_second = $2, capstone_hp = $3
        WHERE character_id = $4 AND class_id = $5
        "#,
        inc_first,
        inc_second,
        actual_hp_gain,
        character_id,
        class_id
    )
    .execute(&mut *conn)
    .await?;

    Ok(actual_hp_gain)
}

pub async fn revert(
    conn: &mut PgConnection,
    character_id: Uuid,
    class_id: i32,
) -> Result<Option<Reverted>> {
    let cc = sqlx::query!(
        r#"
        SELECT cc.capstone_first, cc.capstone_second, cc.capstone_hp,
               c.name AS class_name, s.slug AS source_slug
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        JOIN sources s ON s.id = c.source_id
        WHERE cc.character_id = $1 AND cc.class_id = $2
        FOR UPDATE OF cc
        "#,
        character_id,
        class_id
    )
    .fetch_optional(&mut *conn)
    .await?;

    let Some(cc) = cc else {
        return Ok(None);
    };

    let Some(hp) = cc.capstone_hp else {
        return Ok(None);
    };

    let first_amt = cc.capstone_first.unwrap_or(0);
    let second_amt = cc.capstone_second.unwrap_or(0);

    let Some(cap) = rules::capstone_scores(&cc.class_name, &cc.source_slug) else {
        return Ok(None);
    };
    let (first_ability, second_ability) = (cap.first, cap.second);

    let [d_str, d_dex, d_con, d_int, d_wis, d_cha] =
        ability_deltas((first_ability, first_amt), (second_ability, second_amt));

    let char_row = sqlx::query!(
        "SELECT max_hp, current_hp FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let new_max_hp = (char_row.max_hp - hp).max(1);
    let new_current_hp = char_row.current_hp.min(new_max_hp);

    sqlx::query!(
        r#"
        UPDATE characters SET
            str = GREATEST(1, str - $1),
            dex = GREATEST(1, dex - $2),
            con = GREATEST(1, con - $3),
            int = GREATEST(1, int - $4),
            wis = GREATEST(1, wis - $5),
            cha = GREATEST(1, cha - $6),
            max_hp = $7,
            current_hp = $8
        WHERE id = $9
        "#,
        d_str,
        d_dex,
        d_con,
        d_int,
        d_wis,
        d_cha,
        new_max_hp,
        new_current_hp,
        character_id
    )
    .execute(&mut *conn)
    .await?;

    sqlx::query!(
        r#"
        UPDATE character_classes
        SET capstone_first = NULL, capstone_second = NULL, capstone_hp = NULL
        WHERE character_id = $1 AND class_id = $2
        "#,
        character_id,
        class_id
    )
    .execute(&mut *conn)
    .await?;

    Ok(Some(Reverted {
        first_ability,
        first_amount: first_amt,
        second_ability,
        second_amount: second_amt,
        hp,
    }))
}
