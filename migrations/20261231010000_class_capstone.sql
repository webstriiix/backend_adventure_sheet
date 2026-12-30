-- Ability score and max HP increases applied by the server when a class
-- reaches level 20. NULL means the server has not applied them (including
-- classes that were already level 20 before this migration).
ALTER TABLE character_classes
    ADD COLUMN capstone_first INT,
    ADD COLUMN capstone_second INT,
    ADD COLUMN capstone_hp INT;
