use crate::{
    error::ErrorResponse,
    handlers::{
        auth,
        characters::{
            feats, inventory, proficiencies, race_lineage, race_options, resources,
            spells as char_spells,
        },
    },
    models::{
        action::{ActionItem, ActionPayload},
        backgrounds::Background,
        character::{
            AbilityScoreInfo, AddClassRequest, ApplyDamageRequest, ApplyHealRequest,
            ApplyTempHpRequest, ArmorClassSheet, AsiChoice, AsiChoiceRequest, Character,
            CharacterAbilitiesSheet, CharacterClassInfo, CharacterHitDice,
            CharacterHitDiceResponse, CharacterSheetResponse, CharacterSpellSlot, ChoiceDetail,
            ClassLevelInput, CreateCharacter, CreateCharacterSkill, DamageResponse,
            DamageResultInfo, DeathSaveResponse, DeathSaveResultInfo, DeathSavesCount,
            DecisionPoint, HealResponse, HealResultInfo, HitPointsSheet, LevelUpClassInfo,
            LevelUpHpGain, LevelUpHpMethod, LevelUpRequest, LevelUpResponse, PactMagicInfo,
            ProgressionManifest, ProgressionPreviewRequest, ProgressionPreviewResponse,
            RollDeathSaveRequest, SavingThrowSheet, ShortRestDieHealing, ShortRestHealingBreakdown,
            ShortRestHealingMode, ShortRestHitDieRequest, ShortRestRequest, ShortRestResponse,
            SkillSheet, SpellSlotLevelInfo, SpellSlotTableKind, SpellcastingSheet,
            SpellcastingSlotsResponse, TempHpResponse, TempHpResultInfo, UpdateCharacter,
            UpdateClassLevelRequest, UpdateHitDice, UpdatePactSlotsRequest, UpdateSpellSlot,
            WeaponMasteryChoice,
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
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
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
            CreateCharacterSkill,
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
            SpellcastingSlotsResponse,
            SpellSlotTableKind,
            SpellSlotLevelInfo,
            PactMagicInfo,
            UpdatePactSlotsRequest,
            CharacterHitDice,
            CharacterHitDiceResponse,
            CharacterSheetResponse,
            AbilityScoreInfo,
            CharacterAbilitiesSheet,
            ArmorClassSheet,
            HitPointsSheet,
            DeathSavesCount,
            SavingThrowSheet,
            SkillSheet,
            SpellcastingSheet,
            ApplyDamageRequest,
            ApplyHealRequest,
            ApplyTempHpRequest,
            RollDeathSaveRequest,
            DamageResultInfo,
            HealResultInfo,
            TempHpResultInfo,
            DeathSaveResultInfo,
            DamageResponse,
            HealResponse,
            TempHpResponse,
            DeathSaveResponse,
            crate::rules::LifeStatus,
            crate::rules::DeathSaveOutcome,
            UpdateHitDice,
            resources::UpdateResourceUses,
            resources::CharacterResourcePoolRow,
            ShortRestRequest,
            ShortRestResponse,
            ShortRestHealingMode,
            ShortRestHitDieRequest,
            ShortRestDieHealing,
            ShortRestHealingBreakdown,
            LevelUpHpMethod,
            LevelUpRequest,
            LevelUpClassInfo,
            LevelUpHpGain,
            LevelUpResponse,
            AsiChoice,
            AsiChoiceRequest,
            ClassLevelInput,
            ProgressionManifest,
            ProgressionPreviewRequest,
            ProgressionPreviewResponse,
            WeaponMasteryChoice,
            crate::handlers::characters::weapon_masteries::SetWeaponMasteriesRequest,
            crate::handlers::characters::weapon_masteries::WeaponMasteryItemInput,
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
    servers(
        (url = "/api/v1", description = "Default API v1 server")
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
            components.add_security_scheme(
                "adminApiKey",
                utoipa::openapi::security::SecurityScheme::ApiKey(
                    utoipa::openapi::security::ApiKey::Header(
                        utoipa::openapi::security::ApiKeyValue::new("X-Admin-Token"),
                    ),
                ),
            );
        }
    }
}
