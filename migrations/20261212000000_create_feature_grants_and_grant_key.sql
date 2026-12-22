-- Feature grants catalog and grant_key tracking on character grant tables

CREATE TABLE feature_grants (
    id BIGSERIAL PRIMARY KEY,
    grant_key TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('class', 'subclass')),
    source_slug TEXT NOT NULL,
    class_name TEXT NOT NULL,
    subclass_short_name TEXT NOT NULL DEFAULT '',
    feature_name TEXT NOT NULL,
    level INT NOT NULL CHECK (level BETWEEN 1 AND 20),
    grant_type TEXT NOT NULL CHECK (
        grant_type IN (
            'skill',
            'expertise',
            'tool',
            'weapon_proficiency',
            'language',
            'weapon_mastery',
            'spell',
            'cantrip',
            'feat',
            'asi',
            'epic_boon'
        )
    ),
    count INT NOT NULL DEFAULT 1 CHECK (count >= 0),
    options JSONB,
    repeatable BOOLEAN NOT NULL DEFAULT FALSE,
    notes TEXT,
    UNIQUE (kind, source_slug, class_name, subclass_short_name, feature_name, level, grant_type)
);

CREATE INDEX idx_feature_grants_lookup
    ON feature_grants (kind, source_slug, class_name, subclass_short_name, level);

ALTER TABLE character_proficiencies
    ADD COLUMN IF NOT EXISTS grant_key TEXT;

CREATE INDEX IF NOT EXISTS idx_character_proficiencies_grant_key
    ON character_proficiencies (grant_key);

ALTER TABLE character_feats
    ADD COLUMN IF NOT EXISTS grant_key TEXT;

CREATE INDEX IF NOT EXISTS idx_character_feats_grant_key
    ON character_feats (grant_key);

ALTER TABLE character_weapon_masteries
    ADD COLUMN IF NOT EXISTS grant_key TEXT;

CREATE INDEX IF NOT EXISTS idx_character_weapon_masteries_grant_key
    ON character_weapon_masteries (grant_key);
