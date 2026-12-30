//! A world from the real scene and ability plugins with a small ability pack.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{AbilityInvocationsNotify, EnterType, VisionType};
use open_shen_resources::{
    AbilityConfigs, AbilityGroup, AbilityGroupTable, AbilityPropRow, AbilityProps, AbilityState,
    AbilityTables, AvatarRow, AvatarSkillDepotRow, AvatarSkillRow, AvatarTables, BuffRow,
    ClimateConfig, ConfigAbility, ConfigEntity, ConfigMixin, ConfigModifier, ConstValueRow,
    ConstValues, CoolDown, DefaultAbilities, DynamicFloat, EntityAbility, FeatureTagGroupRow,
    FeatureTagGroups, GadgetRow, GadgetTables, GroupOutline, ItemTables, LevelBankRow, LevelEntity,
    LocalId, MixinKind, MixinParams, ModifierElement, MonsterAffixRow, MonsterRow, MonsterTables,
    OpenConfigTable, PathHash, PathHashIndex, PathHashRow, ResourcePack, SceneAbilityGroupRow,
    SceneAbilityGroups, SceneRow, SceneTables, ServerBuffType, ShareCdRow, Sites,
    SpecialEnergyType, StateResistanceRow, Table, TalentMixin, TeamAbilityZoneRow,
    TeamAbilityZones, WorldAreaRow, WorldAreaType, ZonePoint, key_hash,
};
use open_shen_types::{
    AbilityHash, AvatarId, ClientSeq, ElementType, EntityCategory, EntityId, GadgetId, Guid,
    MonsterId, PeerId, SceneId, SceneType, SkillDepotId, SkillId, Uid, UnixMillis, Vec2, Vec3,
};
use open_shen_world_combat::{
    AvatarDied, BuffId, ElementReactionTriggered, ShieldAbsorbed, WatchedReaction,
};
use open_shen_world_scene::aoi::{Visibility, activate_view};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::{
    Destination, EnterState, EnterToken, Entering, Origin, SameScene, ScenePresence, TransferReason,
};
use open_shen_world_scene::entity::{
    PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::peer::Peer;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind,
};
use open_shen_world_scene::team::entities::{MpLevelEntity, TeamEntity};
use open_shen_world_scene::team::{CurrentAvatar, OnField};

use crate::exec::mixins::MixinSlot;
use crate::exec::testing::mixin;
use crate::exec::{ExecCtx, ExecError, Executors, MixinHooks};
use crate::grant::SAURIAN_MOVE;
use crate::instance::ids::{InstancedAbilityId, InstancedModifierId};
use crate::instance::{Abilities, DEFAULT_OVERRIDE};
use crate::invoke::meta::AmmunitionChanged;
use crate::modifier::state::AbilityStateChanged;
use crate::modifier::{AppliedModifier, ModifierScope};
use crate::{
    AbilityCookRequested, AbilityStatePassed, AvatarCaptureRequested, AvatarSkillStarted,
    GlobalValueUpdated, PLUGIN, PhlogistonChanged, PlayerTrainCalled, ShieldSourceNumUpdated,
    TeamServerGlobalValueChanged, UseItemFromAbility, VehiclePhlogistonChanged,
};

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
/// Level entity config `Level_World` gives its scene entity `LEVEL_SCENE_ABILITY`.
const BIG_WORLD: SceneId = SceneId(3);
/// Its level entity config `Level_Test` gives avatars `LEVEL_AVATAR_ABILITY`, the scene
/// `LEVEL_SCENE_ABILITY` and team entities `LEVEL_TEAM_ABILITY`.
const LEVEL_DUNGEON: SceneId = SceneId(20020);
/// Its scene rows give `TEAM_GROUP` and `AVATAR_GROUP`, and `TEAM_GROUP_B` around `IN_ZONE`.
pub(crate) const GROUP_DUNGEON: SceneId = SceneId(20274);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
pub(crate) const AVATAR: AvatarId = AvatarId(10000007);
pub(crate) const AVATAR_CONFIG: &str = "BinOutput/Avatar/ConfigAvatar_Test.json";

pub(crate) const BURST_SKILL: SkillId = SkillId(10075);
/// Flins's second burst: 30 energy of a bigger gauge.
pub(crate) const SMALL_BURST_SKILL: SkillId = SkillId(11209);
pub(crate) const STAMINA_SKILL: SkillId = SkillId(10071);
/// Skirk's burst: a 100 gauge, 50 to start.
pub(crate) const SPECIAL_BURST_SKILL: SkillId = SkillId(11145);
/// Its depot holds `CD_SKILL` at slot 2, `SUB_CD_SKILL` at 0 and `ENERGY_CD_SKILL` at 5.
pub(crate) const CD_DEPOT: SkillDepotId = SkillDepotId(1001);
/// 6 s, one charge, cd slot 2, share cooldown `SHARE_CD`.
pub(crate) const CD_SKILL: SkillId = SkillId(10012);
/// 4 s, cd slot 2, ignores the cooldown minus ratio.
pub(crate) const SUB_CD_SKILL: SkillId = SkillId(10013);
/// 15 s, two charges.
pub(crate) const ENERGY_CD_SKILL: SkillId = SkillId(10015);
/// One 4 s charge.
pub(crate) const SHARE_CD: u32 = 20050;
/// `ModifySkillCD` on `CD_SKILL`, -1 s and a -0.2 ratio, then a -0.3 ratio.
pub(crate) const CD_TALENT: &str = "Test_CdTalent";
/// `ModifySkillCD` on `ENERGY_CD_SKILL` only, -5 s.
pub(crate) const ENERGY_CD_TALENT: &str = "Test_EnergyCdTalent";
pub(crate) const SWORD: AbilityHash = AbilityHash::of("Test_Sword");
pub(crate) const SHIELD: AbilityHash = AbilityHash::of("Test_Shield");
pub(crate) const GRANTED: AbilityHash = AbilityHash::of("Test_Granted");
/// Modifiers `A_Plain` (local id 0) and `B_Guard` (1, `Invincible`).
pub(crate) const GUARDED: AbilityHash = AbilityHash::of("Test_Guarded");
pub(crate) const AVATAR_CONFIG_ABILITY: AbilityHash = AbilityHash::of("Avatar_Test_Config");
pub(crate) const DEFAULT_AVATAR_ABILITY: AbilityHash = AbilityHash::of("Avatar_Test_Default");
pub(crate) const LEVEL_AVATAR_ABILITY: AbilityHash = AbilityHash::of("Level_Test_Avatar");
pub(crate) const LEVEL_SCENE_ABILITY: AbilityHash = AbilityHash::of("Level_Test_Scene");
pub(crate) const LEVEL_TEAM_ABILITY: AbilityHash = AbilityHash::of("Level_Test_Team");
/// A dungeon's added config, giving `EXTRA_*_ABILITY` to avatars, the scene and team entities.
pub(crate) const EXTRA_LEVEL: &str = "Level_Extra";
pub(crate) const EXTRA_AVATAR_ABILITY: AbilityHash = AbilityHash::of("Level_Extra_Avatar");
pub(crate) const EXTRA_SCENE_ABILITY: AbilityHash = AbilityHash::of("Level_Extra_Scene");
pub(crate) const EXTRA_TEAM_ABILITY: AbilityHash = AbilityHash::of("Level_Extra_Team");
pub(crate) const TEAM_ABILITY: AbilityHash = AbilityHash::of("TeamAbility_Test");
pub(crate) const MP_LEVEL_ABILITY: AbilityHash = AbilityHash::of("SceneAbility_Test");
/// The only target ability of the `AVATAR_GROUP` ability group.
pub(crate) const AVATAR_GROUP_ABILITY: AbilityHash = AbilityHash::of("Group_Test_Avatar");
/// The only target ability of the `TEAM_GROUP` ability group.
pub(crate) const TEAM_GROUP_ABILITY: AbilityHash = AbilityHash::of("Group_Test_Team");
pub(crate) const AVATAR_GROUP: &str = "AbilityGroup_Test_Avatar";
pub(crate) const TEAM_GROUP: &str = "AbilityGroup_Test_Team";
/// Gives the team entity `TEAM_GROUP_B_ABILITY`.
pub(crate) const TEAM_GROUP_B: &str = "AbilityGroup_Test_Team_B";
pub(crate) const TEAM_GROUP_B_ABILITY: AbilityHash = AbilityHash::of("Group_Test_Team_B");
/// Names `LEVEL_TEAM_ABILITY`, which `LEVEL_DUNGEON`'s level config gives too.
pub(crate) const LEVEL_TEAM_GROUP: &str = "AbilityGroup_Test_Level_Team";
/// Areas: 1 names `TEAM_GROUP`, `AVATAR_GROUP`.
///
/// 2 adds `TEAM_GROUP_B` and avatar `TEAM_GROUP`.
pub(crate) const GROUP_AREA: u32 = 1;
pub(crate) const WIDER_GROUP_AREA: u32 = 2;
/// A scene 3 area whose row names no ability group.
pub(crate) const PLAIN_AREA: u32 = 3;
/// Inside the scene 3 zone of `TEAM_GROUP_B_ABILITY`, from 40 to 50 on x and z, 0 to 10 on y.
pub(crate) const IN_ZONE: Vec3 = Vec3::new(45.0, 5.0, 45.0);
/// Inside the scene 3 zone of `TEAM_GROUP_ABILITY`, from 20 to 30 on x and z, 0 to 10 on y.
pub(crate) const IN_GROUP_ZONE: Vec3 = Vec3::new(25.0, 5.0, 25.0);
/// Element, default, item and server buff lists, one each, in that order.
pub(crate) const LEVEL_ABILITIES: [AbilityHash; 4] = [
    AbilityHash::of("Level_Element"),
    AbilityHash::of("Level_Default"),
    AbilityHash::of("Level_Item"),
    AbilityHash::of("Level_SBuff"),
];

/// 7.2's first avatar heal buff.
pub(crate) const HEAL_BUFF: BuffId = BuffId(100_101);
pub(crate) const TEAM_BUFF: BuffId = BuffId(300_001);

pub(crate) const MONSTER: MonsterId = MonsterId(21010101);
pub(crate) const MONSTER_CONFIG: &str = "BinOutput/Monster/ConfigMonster_Test.json";
/// `preAdd` with ability `Affix_Pre`.
pub(crate) const PRE_AFFIX: u32 = 1006;
/// Ability `Affix_Post`.
pub(crate) const POST_AFFIX: u32 = 1001;
/// Moves by `ConfigRigidbodyMove`, config `Gadget_Rolling`.
pub(crate) const ROLLING_GADGET: GadgetId = GadgetId(70000001);
/// Config `Gadget_Still`, no `move`.
pub(crate) const STILL_GADGET: GadgetId = GadgetId(70000002);
/// Moves by `ConfigMixinDriveMove`, config `Gadget_Driven`.
pub(crate) const DRIVEN_GADGET: GadgetId = GadgetId(70000003);
/// Moves by an obfuscated 7.2 type, config `Gadget_Hidden`.
pub(crate) const HIDDEN_MOVE_GADGET: GadgetId = GadgetId(70000004);
pub(crate) const SAURIAN_GADGET: GadgetId = GadgetId(70000005);

/// A level bank of one red, one blue and their total, which `SLC_Shoot` empties.
pub(crate) const BANK: u32 = 10015;
pub(crate) const BANK_ABILITY: &str = "Bank_Test_Team";

const NAMES: [&str; 32] = [
    BANK_ABILITY,
    "Test_Sword",
    "Test_Shield",
    "Test_Granted",
    "Avatar_Test_Config",
    "Avatar_Test_Default",
    "TeamAbility_Test",
    "SceneAbility_Test",
    "Level_Element",
    "Level_Default",
    "Level_Item",
    "Level_SBuff",
    "Monster_Test_Config",
    "Monster_Test_Light",
    "Affix_Pre",
    "Affix_Post",
    "Elite_Test",
    "NonHumanoid_Test",
    "Gadget_Test_Rolling",
    "Gadget_Test_Still",
    "Gadget_Test_Driven",
    "Gadget_Test_Hidden",
    "Gadget_Test_Saurian",
    "Level_Test_Avatar",
    "Level_Test_Scene",
    "Level_Test_Team",
    "Level_Extra_Avatar",
    "Level_Extra_Scene",
    "Level_Extra_Team",
    "Group_Test_Avatar",
    "Group_Test_Team",
    "Group_Test_Team_B",
];

fn entity(names: &[(&str, bool)]) -> ConfigEntity {
    let abilities = names
        .iter()
        .map(|(name, light_weight_remove)| EntityAbility {
            ability_name: (*name).to_owned(),
            light_weight_remove: *light_weight_remove,
            ..EntityAbility::default()
        })
        .collect();
    ConfigEntity { abilities, ..ConfigEntity::default() }
}

fn plain_modifier() -> ConfigModifier {
    ConfigModifier {
        name: String::new(),
        state: None,
        hp_threshold_ratio: None,
        duration: None,
        properties: Vec::new(),
        is_limited_properties: false,
        element: None,
    }
}

pub(crate) fn ability_tables() -> AbilityTables {
    let mut configs: Vec<ConfigAbility> = NAMES
        .iter()
        .map(|name| ConfigAbility {
            name: (*name).to_owned(),
            hash: AbilityHash::of(name),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: Sites::default(),
        })
        .collect();
    configs.push(ConfigAbility {
        name: "Test_Guarded".to_owned(),
        hash: GUARDED,
        is_dynamic: false,
        modifiers: vec![
            ConfigModifier { name: "A_Plain".to_owned(), ..plain_modifier() },
            ConfigModifier {
                name: "B_Guard".to_owned(),
                state: Some(AbilityState::Invincible),
                ..plain_modifier()
            },
            ConfigModifier {
                name: "C_Limbo".to_owned(),
                state: Some(AbilityState::Limbo),
                hp_threshold_ratio: Some(DynamicFloat::Key(key_hash("LimboHPRatio"))),
                ..plain_modifier()
            },
            ConfigModifier {
                name: "D_Buff".to_owned(),
                duration: Some(DynamicFloat::Const(5.0)),
                properties: vec![(
                    "Actor_AttackRatio".to_owned(),
                    DynamicFloat::Key(key_hash("BuffRatio")),
                )],
                ..plain_modifier()
            },
            ConfigModifier {
                name: "E_Element".to_owned(),
                duration: Some(DynamicFloat::Key(key_hash("BuffRatio"))),
                element: Some(ModifierElement {
                    element: AbilityHash::of("Fire"),
                    durability: DynamicFloat::Key(key_hash("Gauge")),
                }),
                ..plain_modifier()
            },
            ConfigModifier {
                name: "F_Frozen".to_owned(),
                state: Some(AbilityState::ElementFrozen),
                duration: Some(DynamicFloat::Const(5.0)),
                ..plain_modifier()
            },
        ],
        specials: BTreeMap::from([
            (key_hash("LimboHPRatio"), 0.25),
            (key_hash("BuffRatio"), 0.1),
        ]),
        sites: Sites::default(),
    });

    let avatar = ConfigEntity {
        abilities: vec![EntityAbility {
            ability_name: "Avatar_Test_Config".to_owned(),
            ..EntityAbility::default()
        }],
        ..ConfigEntity::default()
    };

    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let monster = entity(&[("Monster_Test_Light", true), ("Monster_Test_Config", false)]);
    let mut rolling = entity(&[("Gadget_Test_Rolling", false)]);
    rolling.movement.kind = "ConfigRigidbodyMove".to_owned();
    let mut driven = entity(&[("Gadget_Test_Driven", false)]);
    driven.movement.kind = "ConfigMixinDriveMove".to_owned();
    let mut hidden = entity(&[("Gadget_Test_Hidden", false)]);
    hidden.movement.kind = "IHAEEBDNCEP".to_owned();
    let mut saurian = entity(&[("Gadget_Test_Saurian", false)]);
    saurian.movement.kind = SAURIAN_MOVE.to_owned();
    let gadgets = HashMap::from([
        ("Gadget_Rolling".to_owned(), rolling),
        ("Gadget_Driven".to_owned(), driven),
        ("Gadget_Hidden".to_owned(), hidden),
        ("Gadget_Saurian".to_owned(), saurian),
        (
            "Gadget_Still".to_owned(),
            entity(&[("Gadget_Test_Still", false)]),
        ),
    ]);
    let scene_abilities = entity(&[("Level_Test_Scene", false)]).abilities;
    let level = LevelEntity {
        avatar_abilities: entity(&[("Level_Test_Avatar", false)]).abilities,
        abilities: scene_abilities.clone(),
        team_abilities: entity(&[("Level_Test_Team", false)]).abilities,
    };

    let extra_level = LevelEntity {
        avatar_abilities: entity(&[("Level_Extra_Avatar", false)]).abilities,
        abilities: entity(&[("Level_Extra_Scene", false)]).abilities,
        team_abilities: entity(&[("Level_Extra_Team", false)]).abilities,
    };

    let world_level = LevelEntity {
        abilities: scene_abilities,
        ..LevelEntity::default()
    };

    AbilityTables {
        configs: AbilityConfigs::from_configs("test", configs).unwrap(),
        entities: HashMap::from([
            (AVATAR_CONFIG.to_owned(), avatar),
            (MONSTER_CONFIG.to_owned(), monster),
        ]),
        gadgets,
        level_entities: HashMap::from([
            ("Level_Test".to_owned(), level),
            ("Level_World".to_owned(), world_level),
            (EXTRA_LEVEL.to_owned(), extra_level),
        ]),
        defaults: DefaultAbilities {
            default_avatar_abilities: names(&["Avatar_Test_Default"]),
            default_team_abilities: names(&["TeamAbility_Test"]),
            default_mp_level_abilities: names(&["SceneAbility_Test"]),
            level_element_abilities: names(&["Level_Element"]),
            level_default_abilities: names(&["Level_Default"]),
            level_item_abilities: names(&["Level_Item"]),
            level_sbuff_abilities: names(&["Level_SBuff"]),
            monster_elite_ability_name: "Elite_Test".to_owned(),
            ..DefaultAbilities::default()
        },
        props: AbilityProps::from_rows(
            "AbilityPropExcelConfigData.json",
            vec![AbilityPropRow {
                prop_name: "Actor_SkillCDMinusRatio".to_owned(),
                overall_min: -5.0,
                overall_max: 0.5,
            }],
        )
        .unwrap(),
        feature_tags: FeatureTagGroups::from_rows(
            "test",
            vec![FeatureTagGroupRow { group_id: FEATURE_GROUP, tag_ids: vec![1051, 0] }],
        )
        .unwrap(),
        state_resistances: Table::from_rows(
            "AbilityStateResistanceByIDExcelConfigData.json",
            vec![StateResistanceRow {
                id: 14002,
                ability_states: vec![AbilityState::ElementFreeze],
            }],
        )
        .unwrap(),
        server_value_keys: [key_hash(SERVER_VALUE)].into(),
        level_banks: level_banks(),
        ..AbilityTables::default()
    }
}

fn level_banks() -> Table<LevelBankRow> {
    let row = |id, stuff: &str| LevelBankRow {
        id,
        bank_id: BANK,
        stuff: stuff.to_owned(),
        max: Some(1),
        values: vec![format!("SGV_{stuff}"), "SGV_Total".to_owned()],
        ability: Some(BANK_ABILITY.to_owned()),
        emptied_by: vec!["SLC_Shoot".to_owned()],
    };

    Table::from_rows("Server/LevelBank.json", vec![row(1, "Red"), row(2, "Blue")]).unwrap()
}

/// The one `SGV_` key the test configs name.
pub(crate) const SERVER_VALUE: &str = "SGV_Test_Charge";

/// The feature tag group of the test avatar and monster rows.
pub(crate) const FEATURE_GROUP: u32 = 10_000_002;

fn skills() -> Vec<AvatarSkillRow> {
    let stamina = AvatarSkillRow {
        id: STAMINA_SKILL,
        cost_stamina: 20.0,
        ..AvatarSkillRow::default()
    };

    let burst = AvatarSkillRow {
        id: BURST_SKILL,
        cost_elem_type: ElementType::Fire,
        cost_elem_val: 60.0,
        ..AvatarSkillRow::default()
    };

    let small_burst = AvatarSkillRow {
        id: SMALL_BURST_SKILL,
        cost_elem_type: ElementType::Fire,
        cost_elem_val: 30.0,
        ..AvatarSkillRow::default()
    };

    let special = AvatarSkillRow {
        id: SPECIAL_BURST_SKILL,
        cost_elem_type: ElementType::Ice,
        special_energy_cost_type: SpecialEnergyType::Skirk,
        special_energy_cost_max: 100.0,
        special_energy_cost_start: 50.0,
        ..AvatarSkillRow::default()
    };

    let cooling = |id, cd_time_s, max_charge_num, cd_slot| AvatarSkillRow {
        id,
        cd_time_s,
        max_charge_num,
        cd_slot,
        ..AvatarSkillRow::default()
    };

    let skill = AvatarSkillRow {
        share_cd_id: SHARE_CD,
        ..cooling(CD_SKILL, 6.0, 1, 2)
    };

    let sub = AvatarSkillRow {
        ignore_cd_minus_ratio: true,
        ..cooling(SUB_CD_SKILL, 4.0, 1, 2)
    };

    let energy = cooling(ENERGY_CD_SKILL, 15.0, 2, 0);

    vec![stamina, burst, small_burst, special, skill, sub, energy]
}

fn cd_depot() -> AvatarSkillDepotRow {
    AvatarSkillDepotRow {
        id: CD_DEPOT,
        skills: vec![SkillId(10011), CD_SKILL],
        sub_skills: vec![SUB_CD_SKILL],
        energy_skill: ENERGY_CD_SKILL,
        ..AvatarSkillDepotRow::default()
    }
}

fn cd_talents() -> OpenConfigTable {
    let modify =
        |skill_id, cd_delta, cd_ratio| TalentMixin::ModifySkillCd { skill_id, cd_delta, cd_ratio };
    let file = [
        (
            CD_TALENT.to_owned(),
            vec![modify(CD_SKILL, -1.0, -0.2), modify(CD_SKILL, 0.0, -0.3)],
        ),
        (
            ENERGY_CD_TALENT.to_owned(),
            vec![modify(ENERGY_CD_SKILL, -5.0, 0.0)],
        ),
    ];

    OpenConfigTable::from_files(vec![file.into_iter().collect()])
}

fn monster_tables() -> MonsterTables {
    let row = MonsterRow {
        id: MONSTER,
        combat_config_hash: PathHash(2),
        feature_tag_group_id: FEATURE_GROUP,
        ..MonsterRow::default()
    };
    let affix = |id, name: &str, pre_add| MonsterAffixRow {
        id,
        ability_name: vec![name.to_owned()],
        pre_add,
    };
    let affixes = vec![
        affix(POST_AFFIX, "Affix_Post", false),
        affix(PRE_AFFIX, "Affix_Pre", true),
    ];

    MonsterTables {
        monsters: Table::from_rows("MonsterExcelConfigData.json", vec![row]).unwrap(),
        affixes: Table::from_rows("MonsterAffixExcelConfigData.json", affixes).unwrap(),
        ..MonsterTables::default()
    }
}

fn gadget_tables() -> GadgetTables {
    let row = |id, json_name: &str, has_move| GadgetRow {
        id,
        json_name: json_name.to_owned(),
        has_move,
        ..GadgetRow::default()
    };
    let rows = vec![
        row(ROLLING_GADGET, "Gadget_Rolling", true),
        row(STILL_GADGET, "Gadget_Still", true),
        row(DRIVEN_GADGET, "Gadget_Driven", true),
        row(HIDDEN_MOVE_GADGET, "Gadget_Hidden", true),
        row(SAURIAN_GADGET, "Gadget_Saurian", true),
    ];

    GadgetTables {
        gadgets: Table::from_rows("GadgetExcelConfigData.json", rows).unwrap(),
        ..GadgetTables::default()
    }
}

pub(crate) fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        level_entity_config: "Level_World".to_owned(),
        ..SceneRow::default()
    };

    let dungeon = SceneRow {
        id: LEVEL_DUNGEON,
        scene_type: SceneType::Dungeon,
        level_entity_config: "Level_Test".to_owned(),
        ..SceneRow::default()
    };

    let group_dungeon = SceneRow {
        id: GROUP_DUNGEON,
        scene_type: SceneType::Dungeon,
        ..SceneRow::default()
    };

    let scenes = vec![scene, dungeon, group_dungeon];
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
        world_areas: Table::from_rows("WorldAreaConfigData.json", world_areas()).unwrap(),
        team_ability_zones: team_ability_zones(),
        scene_ability_groups: scene_ability_groups(),
        climate: ClimateConfig { length: 100.0, ..ClimateConfig::default() },
        ..SceneTables::default()
    });

    let heal = BuffRow {
        server_buff_id: HEAL_BUFF.0,
        server_buff_type: ServerBuffType::Avatar,
        time_s: 31.0,
        ..BuffRow::default()
    };

    let team = BuffRow {
        server_buff_id: TEAM_BUFF.0,
        server_buff_type: ServerBuffType::Team,
        ..BuffRow::default()
    };

    let share_cd = ShareCdRow {
        id: SHARE_CD,
        cool_down_list: vec![CoolDown { cool_down_time_s: 4.0 }],
        max_charge_num: 1,
        is_use_real_time: false,
    };

    pack.set_item(ItemTables {
        const_values: team_consts(),
        buffs: Table::from_rows("BuffExcelConfigData.json", vec![heal, team]).unwrap(),
        share_cds: Table::from_rows("ShareCDExcelConfigData.json", vec![share_cd]).unwrap(),
        ..ItemTables::default()
    });

    let avatar = AvatarRow {
        id: AVATAR,
        combat_config_hash: PathHash(1),
        feature_tag_group_id: FEATURE_GROUP,
        ..AvatarRow::default()
    };

    pack.set_avatar(AvatarTables {
        avatars: Table::from_rows("AvatarExcelConfigData.json", vec![avatar]).unwrap(),
        skills: Table::from_rows("AvatarSkillExcelConfigData.json", skills()).unwrap(),
        skill_depots: Table::from_rows("AvatarSkillDepotExcelConfigData.json", vec![cd_depot()])
            .unwrap(),
        ability_groups: ability_groups(),
        open_configs: cd_talents(),
        ..AvatarTables::default()
    });

    let path = |hash, path: &str| PathHashRow { hash: PathHash(hash), path: path.to_owned() };
    let paths = vec![path(1, AVATAR_CONFIG), path(2, MONSTER_CONFIG)];
    pack.set_path_hashes(PathHashIndex::from_rows(paths).unwrap());
    pack.set_monster(monster_tables());
    pack.set_gadget(gadget_tables());
    pack.set_ability(ability_tables());

    pack
}

/// 7.2's rows.
fn team_consts() -> ConstValues {
    let row = |name: &str, value: &str| ConstValueRow {
        name: name.to_owned(),
        value: vec![value.to_owned()],
    };
    let rows = vec![
        row("CONST_VALUE_SNEZHNAYA_FRIGID_LIMIT", "100"),
        row("CONST_VALUE_SNEZHNAYA_ENERGY_LIMIT", "500"),
        row("CONST_VALUE_SNEZHNAYA_INIT_ENERGY", "0.5"),
        row("CONST_VALUE_SNEZHNAYA_FRIGID_GV", "SGV_SnezhnayaFrigid"),
        row("CONST_VALUE_SNEZHNAYA_ENERGY_GV", "SGV_SnezhnayaEnergy"),
        row("CONST_VALUE_MAGNET_POWER_LIMIT", "100"),
        row(
            "CONST_VALUE_MAGNET_POWER_TEAM_SGV_KEY",
            "SGV_PlayerTeam_MagnetPower",
        ),
    ];

    ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
}

fn world_areas() -> Vec<WorldAreaRow> {
    let groups = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let area = |id, area_id1, team: &[&str], avatars: &[&str]| WorldAreaRow {
        id,
        scene_id: BIG_WORLD,
        area_type: WorldAreaType::Level1,
        area_id1,
        team_ability_group_list: groups(team),
        avatar_ability_group_list: groups(avatars),
        ..WorldAreaRow::default()
    };

    vec![
        area(100, GROUP_AREA, &[TEAM_GROUP], &[AVATAR_GROUP]),
        area(
            200,
            WIDER_GROUP_AREA,
            &[TEAM_GROUP, TEAM_GROUP_B],
            &[AVATAR_GROUP, TEAM_GROUP],
        ),
        area(300, PLAIN_AREA, &[], &[]),
    ]
}

fn team_ability_zones() -> TeamAbilityZones {
    let square = |name: &str, low: f32| TeamAbilityZoneRow {
        ability_name: name.to_owned(),
        scene_id: BIG_WORLD,
        bottom: 0.0,
        top: 10.0,
        points: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
            .map(|(x, y)| ZonePoint { x: low + x, y: low + y })
            .to_vec(),
    };
    let rows = vec![
        square("Group_Test_Team_B", 40.0),
        square("Group_Test_Team", 20.0),
    ];

    TeamAbilityZones::from_rows("Server/TeamAbilityZone.json", rows).unwrap()
}

fn scene_ability_groups() -> SceneAbilityGroups {
    let square = [(40.0, 40.0), (50.0, 40.0), (50.0, 50.0), (40.0, 50.0)];
    let whole = SceneAbilityGroupRow {
        scene_id: GROUP_DUNGEON,
        team_ability_group_list: vec![TEAM_GROUP.to_owned()],
        avatar_ability_group_list: vec![AVATAR_GROUP.to_owned()],
        outline: None,
    };

    let part = SceneAbilityGroupRow {
        scene_id: GROUP_DUNGEON,
        team_ability_group_list: vec![TEAM_GROUP_B.to_owned()],
        outline: Some(GroupOutline {
            bottom: 0.0,
            top: 10.0,
            points: square.map(|(x, y)| ZonePoint { x, y }).to_vec(),
        }),
        ..SceneAbilityGroupRow::default()
    };

    SceneAbilityGroups::from_rows("Server/SceneAbilityGroup.json", vec![whole, part]).unwrap()
}

pub(crate) fn ability_groups() -> AbilityGroupTable {
    let group = |target_type: &str, ability: &str| AbilityGroup {
        target_type: target_type.to_owned(),
        target_abilities: vec![EntityAbility {
            ability_name: ability.to_owned(),
            ..EntityAbility::default()
        }],
    };
    let file = [
        (
            AVATAR_GROUP.to_owned(),
            group("ABILITY_GROUP_TARGET_AVATAR", "Group_Test_Avatar"),
        ),
        (
            TEAM_GROUP.to_owned(),
            group("ABILITY_GROUP_TARGET_TEAM", "Group_Test_Team"),
        ),
        (
            TEAM_GROUP_B.to_owned(),
            group("ABILITY_GROUP_TARGET_TEAM", "Group_Test_Team_B"),
        ),
        (
            LEVEL_TEAM_GROUP.to_owned(),
            group("ABILITY_GROUP_TARGET_TEAM", "Level_Test_Team"),
        ),
    ];

    AbilityGroupTable::from_files(vec![file.into_iter().collect()])
}

pub(crate) fn config(name: AbilityHash) -> Arc<ConfigAbility> {
    let tables = ability_tables();
    tables.configs.by_hash(name).unwrap().clone()
}

/// Each `Test_Guarded` add hook's view of its server `LimboHPRatio`, from `watch_guarded_adds`.
#[derive(Resource, Default)]
pub(crate) struct SeenOnAdd(pub Vec<Option<f32>>);

/// `ability` cut to `Test_Guarded`, given an ability mixin whose added hook fills `SeenOnAdd`.
pub(crate) fn watch_guarded_adds(world: &mut World, ability: AbilityTables) -> AbilityTables {
    let hooks = MixinHooks {
        on_added: Some(seen_on_add),
        ..MixinHooks::default()
    };

    let kind = MixinKind::ServerCreateGadgetOnKill;
    world
        .resource_mut::<Executors>()
        .mixin(kind, hooks)
        .unwrap();
    world.init_resource::<SeenOnAdd>();

    let mut guarded = ConfigAbility::clone(ability.configs.by_hash(GUARDED).unwrap());
    let site = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
    guarded.sites = [(site, mixin(kind, MixinParams::None))]
        .into_iter()
        .collect();

    AbilityTables {
        configs: AbilityConfigs::from_configs("test", [guarded]).unwrap(),
        ..ability
    }
}

fn seen_on_add(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let seen = world
        .get::<Abilities>(ctx.entity)
        .and_then(|abilities| abilities.get(ctx.ability))
        .and_then(|instance| instance.server_overrides.get(key_hash("LimboHPRatio")));
    world.resource_mut::<SeenOnAdd>().0.push(seen);

    Ok(())
}

/// A plain modifier of `SWORD` owned by `owner`.
pub(crate) fn modifier(owner: Entity, parent: InstancedAbilityId, id: u32) -> AppliedModifier {
    AppliedModifier {
        id: InstancedModifierId(id),
        scope: ModifierScope::Ability,
        parent_entity: Some(owner),
        parent_ability: parent,
        parent_name: SWORD,
        parent_override: DEFAULT_OVERRIDE,
        config_index: 0,
        state: None,
        apply_entity_id: 0,
        attached: None,
        is_attached_parent_ability: false,
        is_mute_remote: false,
        durability: None,
        is_durability_zero: false,
        server_buff_uid: 0,
        properties: Vec::new(),
        hp_threshold_ratio: None,
        ability_properties: Vec::new(),
        duration: None,
        element: None,
        applied_at: START,
        added_by: None,
    }
}

#[derive(Resource)]
struct Recorded<E: Send + Sync + 'static>(Vec<E>);

fn record<E: Clone + Send + Sync + 'static>(world: &mut World, event: &E) {
    if !world.contains_resource::<Recorded<E>>() {
        world.insert_resource(Recorded::<E>(Vec::new()));
    }
    world.resource_mut::<Recorded<E>>().0.push(event.clone());
}

fn record_intent<I: Intent + Clone>(world: &mut World, intent: I) {
    record(world, &intent);
}

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-world-ability",
    api: 1,
    build: |r| {
        r.add(PLUGIN);
        r.on_event(record::<AbilityStateChanged>);
        r.on_event(record::<AmmunitionChanged>);
        r.on_event(record::<AbilityStatePassed>);
        r.on_event(record::<AvatarDied>);
        r.on_event(record::<ElementReactionTriggered>);
        r.on_event(record::<WatchedReaction>);
        r.on_event(record::<AbilityCookRequested>);
        r.on_event(record::<AvatarCaptureRequested>);
        r.on_event(record::<AvatarSkillStarted>);
        r.on_event(record::<GlobalValueUpdated>);
        r.on_event(record::<PhlogistonChanged>);
        r.on_event(record::<PlayerTrainCalled>);
        r.on_event(record::<ShieldSourceNumUpdated>);
        r.on_event(record::<TeamServerGlobalValueChanged>);
        r.on_event(record::<VehiclePhlogistonChanged>);
        r.on_event(record::<ShieldAbsorbed>);
        r.on_intent(record_intent::<UseItemFromAbility>);
    },
};

pub(crate) struct Harness {
    pub world: World,
    registry: Arc<Registry>,
    tick: Schedule,
    react: Schedule,
    unread: Vec<Outbound>,
    next_guid: u32,
}

impl Harness {
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack()),
            now: START,
        };

        let layout = SceneLayout {
            begin: Vec2::new(-1000.0, -1000.0),
            size: Vec2::new(2000.0, 2000.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -500.0,
        };

        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut harness = Self {
            world: parts.world,
            registry,
            tick: parts.tick,
            react: parts.react,
            unread: Vec::new(),
            next_guid: 1,
        };

        harness.player(OWNER);

        harness
    }

    /// Restores the player on first use: `OWNER` owns the world, anyone else is a guest.
    pub fn player(&mut self, uid: Uid) -> Entity {
        if let Some(player) = self.world.resource::<PlayerIndex>().get(uid) {
            return player;
        }

        let role = if uid == OWNER {
            WorldRole::Owner
        } else {
            WorldRole::Guest
        };

        self.registry
            .restore_player(&mut self.world, uid, &SaveEnvelope::default(), role)
            .unwrap();
        self.settle();

        self.world.resource::<PlayerIndex>().get(uid).unwrap()
    }

    pub fn big_world(&mut self) -> Entity {
        let scene =
            get_or_spawn_scene_of_kind(&mut self.world, BIG_WORLD, SceneKind::BigWorld).unwrap();
        self.settle();

        scene
    }

    pub fn level_dungeon(&mut self) -> Entity {
        let scene =
            get_or_spawn_scene_of_kind(&mut self.world, LEVEL_DUNGEON, SceneKind::Dungeon).unwrap();
        self.settle();

        scene
    }

    /// `join_scene`'s joining hooks for a move into `scene`, without its spawns.
    pub fn start_joining(&mut self, player: Entity, scene: Entity, same_scene: SameScene) {
        let world = &mut self.world;
        let root = *world.get::<SceneRoot>(scene).unwrap();
        let entering = Entering {
            token: EnterToken(1000),
            state: EnterState::Initialized,
            dest: Destination {
                scene_id: root.id,
                kind: root.kind,
                pos: Vec3::ZERO,
                rot: Vec3::ZERO,
                dungeon: None,
            },
            reason: TransferReason::DungeonEnter,
            enter_type: EnterType::ENTER_DUNGEON,
            origin: Origin::InWorld { scene_id: SceneId(3), pos: Vec3::ZERO, same_scene },
            vision: VisionContext { kind: VisionType::MEET, param: 0 },
        };

        world.entity_mut(player).insert(entering);

        for hook in world.resource::<InfoHooks>().joining.clone() {
            hook(world, player, root.id);
        }
    }

    pub fn group_dungeon(&mut self) -> Entity {
        let scene =
            get_or_spawn_scene_of_kind(&mut self.world, GROUP_DUNGEON, SceneKind::Dungeon).unwrap();
        self.settle();

        scene
    }

    /// A roster avatar of `uid`, outside any scene.
    pub fn avatar(&mut self, uid: Uid) -> Entity {
        let player = self.player(uid);
        let guid = Guid::new(uid, self.next_guid);
        self.next_guid += 1;
        let avatar = spawn_object(&mut self.world, player, guid).unwrap();
        self.world
            .entity_mut(avatar)
            .insert(Avatar { avatar_id: AVATAR });
        self.settle();

        avatar
    }

    /// Turns a bare entity into a roster avatar of `uid`.
    pub fn make_avatar(&mut self, entity: Entity, uid: Uid) {
        let player = self.player(uid);
        self.world
            .entity_mut(entity)
            .insert((Avatar { avatar_id: AVATAR }, ChildOf(player)));
        self.settle();
    }

    /// In the scene with an active view and a current avatar at `pos`.
    pub fn enter(&mut self, uid: Uid, scene: Entity, pos: Vec3) -> Entity {
        let player = self.player(uid);
        let root = *self.world.get::<SceneRoot>(scene).unwrap();
        self.world.entity_mut(player).insert(ScenePresence {
            scene,
            scene_id: root.id,
            kind: root.kind,
        });

        let avatar = self.avatar(uid);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform { pos, rot: Vec3::ZERO },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let avatar =
            spawn_entities(&mut self.world, vec![(Some(avatar), spec)], meet()).unwrap()[0];
        let weapon_id = EntityId::new(EntityCategory::Weapon, uid.0).unwrap();
        self.world
            .entity_mut(avatar)
            .insert((OnField { slot: 0, weapon_id }, CurrentAvatar));
        activate_view(&mut self.world, player, None);
        self.tick();

        avatar
    }

    /// A monster seen by everyone in the scene, whose authority is `uid`'s peer.
    pub fn monster(&mut self, scene: Entity, uid: Uid) -> Entity {
        self.seen_by_all(scene, uid, EntityCategory::Monster)
    }

    /// A gadget seen by everyone in the scene, whose authority is `uid`'s peer.
    pub fn gadget(&mut self, scene: Entity, uid: Uid) -> Entity {
        self.seen_by_all(scene, uid, EntityCategory::Gadget)
    }

    fn seen_by_all(&mut self, scene: Entity, uid: Uid, category: EntityCategory) -> Entity {
        let spec = SpawnSpec {
            scene,
            category,
            transform: Transform::default(),
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };
        let entity = spawn_entities(&mut self.world, vec![(None, spec)], meet()).unwrap()[0];
        self.tick();

        entity
    }

    /// A hidden party member of `uid` beside its current avatar.
    pub fn off_field_avatar(&mut self, uid: Uid, scene: Entity) -> Entity {
        let avatar = self.avatar(uid);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let avatar =
            spawn_entities(&mut self.world, vec![(Some(avatar), spec)], meet()).unwrap()[0];
        let weapon_id = EntityId::new(EntityCategory::Weapon, 100 + uid.0).unwrap();
        self.world
            .entity_mut(avatar)
            .insert(OnField { slot: 1, weapon_id });
        self.settle();

        avatar
    }

    /// A hidden weapon entity beside the field `avatar`, under a fresh id its `OnField` now names.
    pub fn field_weapon(&mut self, avatar: Entity, uid: Uid) -> Entity {
        let scene = self.world.get::<InScene>(avatar).unwrap().scene;
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Weapon,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let weapon = spawn_entities(&mut self.world, vec![(None, spec)], meet()).unwrap()[0];
        let weapon_id = self.world.get::<InScene>(weapon).unwrap().id;
        self.world.get_mut::<OnField>(avatar).unwrap().weapon_id = weapon_id;
        self.settle();

        weapon
    }

    pub fn mp_level(&mut self, scene: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::MpLevel,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        let level = spawn_entities(&mut self.world, vec![(None, spec)], meet()).unwrap()[0];
        self.world.entity_mut(level).insert(MpLevelEntity);
        self.settle();

        level
    }

    pub fn team_entity(&mut self, uid: Uid, scene: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Team,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(uid),
            id: SpawnId::Allocate,
        };

        let team = spawn_entities(&mut self.world, vec![(None, spec)], meet()).unwrap()[0];
        self.world
            .entity_mut(team)
            .insert((TeamEntity { owner: uid }, PlayerOwned(uid)));
        self.settle();

        team
    }

    pub fn entity_id(&self, entity: Entity) -> u32 {
        self.world.get::<InScene>(entity).unwrap().id.raw()
    }

    pub fn peer(&mut self, uid: Uid) -> PeerId {
        let player = self.player(uid);
        self.world.get::<Peer>(player).unwrap().0
    }

    pub fn ctx(&mut self, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player: self.player(uid),
            client_seq: ClientSeq::NONE,
            sent_ms: None,
        }
    }

    pub fn ability_invoke(&mut self, uid: Uid, msg: AbilityInvocationsNotify) {
        let ctx = self.ctx(uid);
        crate::invoke::on_ability_invocations(&mut self.world, &ctx, msg);
        self.settle();
    }

    pub fn events<E: Event + Clone>(&self) -> Vec<E> {
        self.world
            .get_resource::<Recorded<E>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn intents<I: Intent + Clone>(&self) -> Vec<I> {
        self.world
            .get_resource::<Recorded<I>>()
            .map(|recorded| recorded.0.clone())
            .unwrap_or_default()
    }

    pub fn tick(&mut self) {
        self.tick.run(&mut self.world);
        self.settle();
    }

    pub fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }

    pub fn clear_sent(&mut self) {
        self.world.resource_mut::<Outbox>().take();
        self.unread.clear();
    }

    pub fn sent<M: Command>(&mut self) -> Vec<(Recipient, M)> {
        let pushed = self.world.resource_mut::<Outbox>().take();
        self.unread.extend(pushed);
        let (wanted, rest) = std::mem::take(&mut self.unread)
            .into_iter()
            .partition(|entry| entry.packet.kind() == M::KIND);
        self.unread = rest;

        wanted
            .into_iter()
            .map(|entry: Outbound| {
                let message = M::try_from(entry.packet).unwrap_or_else(|_| unreachable!());
                (entry.to, message)
            })
            .collect()
    }
}

fn meet() -> VisionContext {
    VisionContext { kind: VisionType::MEET, param: 0 }
}
