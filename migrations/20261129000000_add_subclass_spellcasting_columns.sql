-- Add spellcasting columns to subclasses table for third-caster subclasses (e.g. Scholar, Eldritch Knight, Arcane Trickster)
ALTER TABLE subclasses
ADD COLUMN IF NOT EXISTS caster_progression TEXT,
ADD COLUMN IF NOT EXISTS spellcasting_ability TEXT,
ADD COLUMN IF NOT EXISTS cantrip_progression JSONB,
ADD COLUMN IF NOT EXISTS prepared_progression JSONB,
ADD COLUMN IF NOT EXISTS spell_slot_table JSONB;
