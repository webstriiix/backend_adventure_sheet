use utoipa::OpenApi;
use crate::{
    error::ErrorResponse,
    handlers::{
        admin, auth,
        characters::{
            actions, asi, classes as char_classes, core, feats, inventory, proficiencies,
            progression, race_lineage, race_options, resources, rests, spells as char_spells,
        },
        classes, compendium,
    },
    models::{
        action::{ActionItem, ActionPayload},
        backgrounds::Background,
        character::{
            AddClassRequest, AsiChoice, AsiChoiceRequest, Character, CharacterClassInfo,
            CharacterHitDice, CharacterSpellSlot, ChoiceDetail, CreateCharacter, DecisionPoint,
            ProgressionManifest, ShortRestRequest, UpdateCharacter, UpdateClassLevelRequest,
            UpdateHitDice, UpdateSpellSlot,
        },
        class::{
            Class, ClassDetail, ClassFeature, ClassResources, Subclass, SubclassFeature,
            SubclassOption, SubclassWithFeatures,
        },
        feats::Feat,
        items::Item,
        monsters::Monster,
        optional_features::OptionalFeature,
        race_lineages::{CharacterRaceLineage, CharacterRaceLineageResponse, RaceLineage},
        race_options::{CharacterRaceOption, RaceOption},
        races::{Race, Subrace},
        spells::Spell,
        users::User,
    },
};

#[derive(OpenApi)]
#[openapi(
    paths(
        // Auth
        auth::signup,
        auth::login,

        // Classes compendium
        classes::list_classes,
        classes::get_class_detail,
        classes::get_class_resources,

        // Compendium
        compendium::list_spells,
        compendium::list_items,
        compendium::list_feats,
        compendium::list_monsters,
        compendium::list_races,
        compendium::list_race_options,
        compendium::list_subraces,
        compendium::list_backgrounds,
        compendium::list_optional_features,
        compendium::get_race_lineages,

        // Characters core
        core::list_characters,
        core::create_character,
        core::get_character,
        core::update_character,
        core::delete_character,

        // Characters classes & leveling
        char_classes::list_character_classes,
        char_classes::add_character_class,
        char_classes::update_character_class,

        // Character feats
        feats::list_character_feats,
        feats::add_character_feat,
        feats::remove_character_feat,
        feats::update_feature_uses,

        // Character spells
        char_spells::list_character_spells,
        char_spells::add_character_spell,
        char_spells::update_character_spell,
        char_spells::remove_character_spell,

        // Character inventory
        inventory::list_character_inventory,
        inventory::add_inventory_item,
        inventory::update_inventory_item,
        inventory::remove_inventory_item,

        // Resource tracking
        resources::update_death_saves,
        resources::get_spell_slots,
        resources::get_spell_slot,
        resources::update_spell_slots,
        resources::update_hit_dice,
        resources::update_resource_uses,

        // Rests
        rests::short_rest,
        rests::long_rest,

        // ASI & Feats progression
        asi::list_asi_history,
        progression::get_progression,
        asi::list_available_feats,
        asi::choose_asi_or_feat,

        // Actions
        actions::get_character_actions,

        // Character proficiencies
        proficiencies::list_character_proficiencies,
        proficiencies::add_character_proficiency,
        proficiencies::list_character_skills_only,
        proficiencies::add_character_proficiencies_batch,
        proficiencies::update_character_proficiency,
        proficiencies::remove_character_proficiency,

        // Race options & lineages
        race_options::add_character_race_option,
        race_lineage::select_race_lineage,
        race_lineage::get_character_race_lineage,

        // Admin
        admin::trigger_import,
        admin::trigger_import_spell_classes,
    ),
    components(
        schemas(
            ErrorResponse,
            auth::AuthPayload,
            auth::LoginPayload,
            auth::AuthResponse,
            User,
            Class,
            ClassDetail,
            ClassFeature,
            Subclass,
            SubclassFeature,
            SubclassWithFeatures,
            ClassResources,
            SubclassOption,
            Spell,
            Item,
            Feat,
            Monster,
            Race,
            Subrace,
            Background,
            OptionalFeature,
            RaceOption,
            CharacterRaceOption,
            RaceLineage,
            CharacterRaceLineage,
            CharacterRaceLineageResponse,
            Character,
            CreateCharacter,
            UpdateCharacter,
            CharacterClassInfo,
            AddClassRequest,
            UpdateClassLevelRequest,
            feats::AddCharacterFeat,
            feats::CharacterFeatRow,
            feats::UpdateFeatureUses,
            char_spells::AddCharacterSpell,
            char_spells::UpdateCharacterSpell,
            char_spells::CharacterSpellRow,
            inventory::AddInventoryItem,
            inventory::UpdateInventoryItem,
            inventory::CharacterInventoryRow,
            resources::UpdateDeathSaves,
            CharacterSpellSlot,
            UpdateSpellSlot,
            CharacterHitDice,
            UpdateHitDice,
            resources::UpdateResourceUses,
            resources::CharacterResourcePoolRow,
            ShortRestRequest,
            AsiChoice,
            AsiChoiceRequest,
            ProgressionManifest,
            DecisionPoint,
            ChoiceDetail,
            ActionItem,
            ActionPayload,
            proficiencies::CharacterProficiencyRow,
            proficiencies::AddCharacterProficiency,
            proficiencies::UpdateCharacterProficiency,
            race_options::CreateCharacterRaceOption,
            race_lineage::SelectRaceLineage,
        )
    ),
    info(
        title = "Adventure Sheets API",
        version = "0.2.1",
        description = "Backend REST API for D&D 5e Character Sheets and Compendium"
    ),
    tags(
        (name = "auth", description = "Authentication and User Management"),
        (name = "characters", description = "Character Management and Progression"),
        (name = "classes", description = "Classes and Subclasses Compendium"),
        (name = "compendium", description = "Compendium Spells, Items, Feats, Races, Monsters, etc."),
        (name = "admin", description = "Administration and 5etools Data Importer")
    ),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearerAuth",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::Http::new(
                        utoipa::openapi::security::HttpAuthScheme::Bearer,
                    ),
                ),
            );
        }
    }
}
