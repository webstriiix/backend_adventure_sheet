-- Add XPHB/2024 columns to races table
ALTER TABLE races
ADD COLUMN IF NOT EXISTS primary_ability TEXT[] DEFAULT '{}',
ADD COLUMN IF NOT EXISTS asi_choices JSONB DEFAULT jsonb_build_object(),
ADD COLUMN IF NOT EXISTS optional_features JSONB DEFAULT jsonb_build_object(),
ADD COLUMN IF NOT EXISTS lineage_options JSONB DEFAULT jsonb_build_object();
