-- Add fluff text and image URL columns to backgrounds table
-- Safe to run multiple times (idempotent)
ALTER TABLE backgrounds ADD COLUMN IF NOT EXISTS image_url TEXT;
ALTER TABLE backgrounds ADD COLUMN IF NOT EXISTS fluff_text TEXT;
