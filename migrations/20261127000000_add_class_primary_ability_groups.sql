-- Add primary_ability_groups JSONB column to classes for 2024 / XPHB multiclass prerequisites
ALTER TABLE classes ADD COLUMN IF NOT EXISTS primary_ability_groups JSONB;
