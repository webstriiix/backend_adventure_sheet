-- Migrate character skills stored in notes field via [SKILLS:a,b,c] convention
DO $$
DECLARE
    rec RECORD;
    m TEXT[];
    skills_arr TEXT[];
    s TEXT;
    s_clean TEXT;
    all_valid BOOLEAN;
    has_valid BOOLEAN;
    cleaned_notes TEXT;
    valid_skills CONSTANT TEXT[] := ARRAY[
        'acrobatics', 'animal handling', 'arcana', 'athletics', 'deception',
        'history', 'insight', 'intimidation', 'investigation', 'medicine',
        'nature', 'perception', 'performance', 'persuasion', 'religion',
        'sleight of hand', 'stealth', 'survival'
    ];
BEGIN
    FOR rec IN SELECT id, notes FROM characters WHERE notes ~* '\[SKILLS:[^\]]+\]' LOOP
        m := regexp_matches(rec.notes, '\[SKILLS:([^\]]+)\]', 'i');
        IF m IS NOT NULL AND array_length(m, 1) >= 1 THEN
            skills_arr := string_to_array(m[1], ',');
            all_valid := true;
            has_valid := false;

            FOREACH s IN ARRAY skills_arr LOOP
                s_clean := lower(trim(s));
                IF s_clean = ANY(valid_skills) THEN
                    has_valid := true;
                    INSERT INTO character_proficiencies (character_id, category, name, proficiency_type, source)
                    VALUES (rec.id, 'skill', s_clean, 'proficiency', 'manual')
                    ON CONFLICT (character_id, category, name) DO NOTHING;
                ELSE
                    all_valid := false;
                END IF;
            END LOOP;

            -- Strip the tag only when every listed skill was valid and at least one skill was processed
            IF all_valid AND has_valid THEN
                cleaned_notes := regexp_replace(rec.notes, '\s*\[SKILLS:[^\]]+\]\s*', ' ', 'gi');
                cleaned_notes := trim(cleaned_notes);
                IF cleaned_notes = '' THEN
                    cleaned_notes := NULL;
                END IF;
                UPDATE characters SET notes = cleaned_notes WHERE id = rec.id;
            END IF;
        END IF;
    END LOOP;
END $$;
