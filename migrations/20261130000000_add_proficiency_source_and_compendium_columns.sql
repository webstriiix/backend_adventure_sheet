ALTER TABLE character_proficiencies
    ADD COLUMN IF NOT EXISTS source text NOT NULL DEFAULT 'manual';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_character_proficiencies_source'
    ) THEN
        ALTER TABLE character_proficiencies
            ADD CONSTRAINT chk_character_proficiencies_source
            CHECK (source IN ('class', 'background', 'species', 'feat', 'manual'));
    END IF;
END $$;

ALTER TABLE classes
    ADD COLUMN IF NOT EXISTS tool_proficiencies jsonb;

ALTER TABLE backgrounds
    ADD COLUMN IF NOT EXISTS language_proficiencies jsonb;
