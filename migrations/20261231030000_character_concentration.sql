-- Spell currently maintained with concentration by the character.
ALTER TABLE characters
    ADD COLUMN concentration_spell_id INT REFERENCES spells(id) ON DELETE SET NULL;
