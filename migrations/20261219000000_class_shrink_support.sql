-- Support lowering a class level / removing a class: ASI choices are tracked per class,
-- and expertise upgrades keep their own grant key so they can be reverted independently.

ALTER TABLE character_asi_choices ADD COLUMN class_id INT REFERENCES classes(id);

-- Backfill: the character's class whose asi_levels contains the choice level and whose
-- class level reached it; prefer the primary class, otherwise the lowest class_id.
UPDATE character_asi_choices ac
SET class_id = sub.class_id
FROM (
    SELECT DISTINCT ON (ac2.id) ac2.id, cc.class_id
    FROM character_asi_choices ac2
    JOIN character_classes cc ON cc.character_id = ac2.character_id
    JOIN classes c ON c.id = cc.class_id
    WHERE ac2.level = ANY(c.asi_levels) AND cc.level >= ac2.level
    ORDER BY ac2.id, cc.is_primary DESC, cc.class_id ASC
) sub
WHERE ac.id = sub.id;

-- One ASI per (character, class, level) instead of one per (character, level).
ALTER TABLE character_asi_choices DROP CONSTRAINT IF EXISTS character_asi_choices_character_id_level_key;
CREATE UNIQUE INDEX character_asi_choices_char_class_level
    ON character_asi_choices (character_id, COALESCE(class_id, 0), level);

ALTER TABLE character_proficiencies ADD COLUMN IF NOT EXISTS expertise_grant_key TEXT;
