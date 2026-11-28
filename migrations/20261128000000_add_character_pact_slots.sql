-- Track expended Pact Magic spell slots separately from regular spell slots.
-- A multiclass character can have Pact Magic slots and regular slots at the
-- same spell level, so they cannot share the character_spell_slots table.
CREATE TABLE IF NOT EXISTS character_pact_slots (
    character_id UUID PRIMARY KEY REFERENCES characters(id) ON DELETE CASCADE,
    expended INT NOT NULL DEFAULT 0 CHECK (expended >= 0)
);
