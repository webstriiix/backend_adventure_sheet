-- Size of a character whose species offers a choice (Human: Small or Medium).
-- NULL means the size of the species.
ALTER TABLE characters
    ADD COLUMN size TEXT NULL
        CHECK (size IN ('Tiny', 'Small', 'Medium', 'Large', 'Huge', 'Gargantuan'));

-- Spells a class option grants, such as Mage Armor from Armor of Shadows.
ALTER TABLE character_spells
    ADD COLUMN source_optional_feature_id INT NULL REFERENCES optional_features(id);

ALTER TABLE character_spells DROP CONSTRAINT character_spells_source_type_check;
ALTER TABLE character_spells ADD CONSTRAINT character_spells_source_type_check
    CHECK (source_type IN ('class', 'subclass', 'feat', 'species', 'manual', 'optional_feature'));

-- Two options may grant the same spell, so the option is part of the key.
DROP INDEX character_spells_source_uniq;
CREATE UNIQUE INDEX character_spells_source_uniq
    ON character_spells (character_id, spell_id, source_type,
                         COALESCE(source_class_id, 0), COALESCE(source_feat_id, 0),
                         COALESCE(source_optional_feature_id, 0));
