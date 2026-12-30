-- Active conditions on a character (e.g. Poisoned, Prone).
ALTER TABLE characters
    ADD COLUMN conditions TEXT[] NOT NULL DEFAULT '{}';
