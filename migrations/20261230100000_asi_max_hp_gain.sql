-- Maximum HP that a choice added by raising the Constitution modifier. A
-- level-down takes it away again. NULL for choices made before the server
-- raised maximum HP: there is nothing to take away for them.
ALTER TABLE character_asi_choices
    ADD COLUMN max_hp_gain INT;
