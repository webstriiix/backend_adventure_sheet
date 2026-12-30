-- Exhaustion level (0..=6) for a character.
ALTER TABLE characters
    ADD COLUMN exhaustion INT NOT NULL DEFAULT 0 CHECK (exhaustion BETWEEN 0 AND 6);

UPDATE characters
SET exhaustion = 1
WHERE 'Exhaustion' = ANY(conditions);
