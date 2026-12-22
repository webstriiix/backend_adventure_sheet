-- Class options a character has picked: Eldritch Invocations, Metamagic, ...
-- Each pick remembers the class level that granted it, so that lowering the
-- level can take it back.
CREATE TABLE character_optional_features (
    id BIGSERIAL PRIMARY KEY,
    character_id UUID NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
    optional_feature_id INT NOT NULL REFERENCES optional_features(id),
    class_id INT NOT NULL REFERENCES classes(id),
    gained_at_level INT NOT NULL CHECK (gained_at_level BETWEEN 1 AND 20),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (character_id, optional_feature_id)
);
