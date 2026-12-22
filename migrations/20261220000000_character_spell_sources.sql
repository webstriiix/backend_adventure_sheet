-- Spells are tracked per source (class, subclass, feat, species, manual) like D&D Beyond.
-- The same spell may now appear once per source.

ALTER TABLE character_spells ADD COLUMN id BIGSERIAL;
ALTER TABLE character_spells DROP CONSTRAINT character_spells_pkey;
ALTER TABLE character_spells ADD PRIMARY KEY (id);

ALTER TABLE character_spells
    ADD COLUMN source_type TEXT NOT NULL DEFAULT 'manual'
        CHECK (source_type IN ('class', 'subclass', 'feat', 'species', 'manual')),
    ADD COLUMN source_class_id INT NULL REFERENCES classes(id),
    ADD COLUMN source_feat_id INT NULL REFERENCES feats(id),
    ADD COLUMN in_spellbook BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN always_prepared BOOLEAN NOT NULL DEFAULT false;

CREATE UNIQUE INDEX character_spells_source_uniq
    ON character_spells (character_id, spell_id, source_type,
                         COALESCE(source_class_id, 0), COALESCE(source_feat_id, 0));

-- Magic Initiate style feats: the spell list the feat grants from (e.g. 'Wizard').
ALTER TABLE character_feats ADD COLUMN spell_list TEXT NULL;
