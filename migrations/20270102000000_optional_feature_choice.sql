-- Allow repeatable class options with distinct choices (e.g. a cantrip or feat name).
ALTER TABLE character_optional_features
    ADD COLUMN choice TEXT NULL;

DO $$
DECLARE
    cname text;
BEGIN
    SELECT conname INTO cname
    FROM pg_constraint
    WHERE conrelid = 'character_optional_features'::regclass
      AND contype = 'u';
    IF cname IS NOT NULL THEN
        EXECUTE format('ALTER TABLE character_optional_features DROP CONSTRAINT %I', cname);
    END IF;
END $$;

CREATE UNIQUE INDEX idx_character_optional_features_unique_choice
    ON character_optional_features (character_id, optional_feature_id, lower(COALESCE(choice, '')));
