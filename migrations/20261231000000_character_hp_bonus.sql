-- Maximum HP from feats, species and class features that is already part of
-- characters.max_hp. The server only ever adds or removes the difference, so
-- numbers edited by the player stay. NULL for characters made before this:
-- it is not known whether the player added the HP by hand.
ALTER TABLE characters
    ADD COLUMN hp_bonus INT;
