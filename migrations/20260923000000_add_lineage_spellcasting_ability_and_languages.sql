-- Add spellcasting_ability to character_race_lineages (e.g. 'int', 'wis', 'cha')
ALTER TABLE character_race_lineages
ADD COLUMN IF NOT EXISTS spellcasting_ability TEXT;

-- Add languages array to characters table (e.g. ARRAY['common', 'elvish', 'draconic'])
ALTER TABLE characters
ADD COLUMN IF NOT EXISTS languages TEXT[] DEFAULT ARRAY['common']::TEXT[];