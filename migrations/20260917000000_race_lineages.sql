-- Race lineages table: stores Elf lineages, Goliath ancestries, etc.
CREATE TABLE IF NOT EXISTS race_lineages (
    id SERIAL PRIMARY KEY,
    race_id INT NOT NULL REFERENCES races(id) ON DELETE CASCADE,
    source_id INT NOT NULL REFERENCES sources(id),
    lineage_name TEXT NOT NULL,
    lineage_type TEXT NOT NULL,  -- 'elven_lineage', 'giant_ancestry', etc.
    description TEXT,
    level_1_benefit TEXT,
    level_3_benefit TEXT,
    level_5_benefit TEXT,
    spell_data JSONB,
    ability_data JSONB,
    UNIQUE(race_id, source_id, lineage_name)
);

CREATE INDEX IF NOT EXISTS idx_race_lineages_race ON race_lineages(race_id);
CREATE INDEX IF NOT EXISTS idx_race_lineages_type ON race_lineages(lineage_type);

-- Character lineage selection: one lineage per character
CREATE TABLE IF NOT EXISTS character_race_lineages (
    id SERIAL PRIMARY KEY,
    character_id UUID NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    race_lineage_id INT NOT NULL REFERENCES race_lineages(id) ON DELETE CASCADE,
    selected_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE(character_id)
);

CREATE INDEX IF NOT EXISTS idx_character_race_lineages_char ON character_race_lineages(character_id);
