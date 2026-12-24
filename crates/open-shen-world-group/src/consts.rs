use open_shen_lua::ConstTable;
use open_shen_types::ElementType;
use open_shen_world_scene::aoi::VisionLevel;

use crate::challenge::cond::FatherProperty;

macro_rules! event_types {
    ($($variant:ident = $code:literal => $name:literal,)*) => {
        /// 3.4's event types, the values the scripts' `EventType` table holds.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u32)]
        pub enum EventType {
            $($variant = $code,)*
        }

        impl EventType {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            pub const fn code(self) -> u32 {
                self as u32
            }

            pub fn from_code(code: i64) -> Option<Self> {
                match code {
                    $($code => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub const fn lua_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }

        const EVENT_MEMBERS: &[(&str, i64)] = &[$(($name, $code),)*];
    };
}

event_types! {
    None = 0 => "EVENT_NONE",
    AnyMonsterDie = 1 => "EVENT_ANY_MONSTER_DIE",
    AnyGadgetDie = 2 => "EVENT_ANY_GADGET_DIE",
    VariableChange = 3 => "EVENT_VARIABLE_CHANGE",
    EnterRegion = 4 => "EVENT_ENTER_REGION",
    LeaveRegion = 5 => "EVENT_LEAVE_REGION",
    GadgetCreate = 6 => "EVENT_GADGET_CREATE",
    GadgetStateChange = 7 => "EVENT_GADGET_STATE_CHANGE",
    DungeonSettle = 8 => "EVENT_DUNGEON_SETTLE",
    SelectOption = 9 => "EVENT_SELECT_OPTION",
    ClientExecute = 10 => "EVENT_CLIENT_EXECUTE",
    AnyMonsterLive = 11 => "EVENT_ANY_MONSTER_LIVE",
    SpecificMonsterHpChange = 12 => "EVENT_SPECIFIC_MONSTER_HP_CHANGE",
    CityLevelupUnlockDungeonEntry = 13 => "EVENT_CITY_LEVELUP_UNLOCK_DUNGEON_ENTRY",
    DungeonBroadcastOntimer = 14 => "EVENT_DUNGEON_BROADCAST_ONTIMER",
    TimerEvent = 15 => "EVENT_TIMER_EVENT",
    ChallengeSuccess = 16 => "EVENT_CHALLENGE_SUCCESS",
    ChallengeFail = 17 => "EVENT_CHALLENGE_FAIL",
    SealBattleBegin = 18 => "EVENT_SEAL_BATTLE_BEGIN",
    SealBattleEnd = 19 => "EVENT_SEAL_BATTLE_END",
    Gather = 20 => "EVENT_GATHER",
    QuestFinish = 21 => "EVENT_QUEST_FINISH",
    MonsterBattle = 22 => "EVENT_MONSTER_BATTLE",
    CityLevelup = 23 => "EVENT_CITY_LEVELUP",
    CutsceneEnd = 24 => "EVENT_CUTSCENE_END",
    AvatarNearPlatform = 25 => "EVENT_AVATAR_NEAR_PLATFORM",
    PlatformReachPoint = 26 => "EVENT_PLATFORM_REACH_POINT",
    UnlockTransPoint = 27 => "EVENT_UNLOCK_TRANS_POINT",
    QuestStart = 28 => "EVENT_QUEST_START",
    GroupLoad = 29 => "EVENT_GROUP_LOAD",
    GroupWillUnload = 30 => "EVENT_GROUP_WILL_UNLOAD",
    GroupWillRefresh = 31 => "EVENT_GROUP_WILL_REFRESH",
    GroupRefresh = 32 => "EVENT_GROUP_REFRESH",
    DungeonRewardGet = 33 => "EVENT_DUNGEON_REWARD_GET",
    SpecificGadgetHpChange = 34 => "EVENT_SPECIFIC_GADGET_HP_CHANGE",
    MonsterTideOver = 35 => "EVENT_MONSTER_TIDE_OVER",
    MonsterTideCreate = 36 => "EVENT_MONSTER_TIDE_CREATE",
    MonsterTideDie = 37 => "EVENT_MONSTER_TIDE_DIE",
    SealampPhaseChange = 38 => "EVENT_SEALAMP_PHASE_CHANGE",
    BlossomProgressFinish = 39 => "EVENT_BLOSSOM_PROGRESS_FINISH",
    BlossomChestDie = 40 => "EVENT_BLOSSOM_CHEST_DIE",
    GadgetPlayStart = 41 => "EVENT_GADGET_PLAY_START",
    GadgetPlayStartCd = 42 => "EVENT_GADGET_PLAY_START_CD",
    GadgetPlayStop = 43 => "EVENT_GADGET_PLAY_STOP",
    GadgetLuaNotify = 44 => "EVENT_GADGET_LUA_NOTIFY",
    MpPlayPrepare = 45 => "EVENT_MP_PLAY_PREPARE",
    MpPlayBattle = 46 => "EVENT_MP_PLAY_BATTLE",
    MpPlayPrepareInterrupt = 47 => "EVENT_MP_PLAY_PREPARE_INTERRUPT",
    SelectDifficulty = 48 => "EVENT_SELECT_DIFFICULTY",
    SceneMpPlayBattleState = 49 => "EVENT_SCENE_MP_PLAY_BATTLE_STATE",
    SceneMpPlayBattleStageChange = 50 => "EVENT_SCENE_MP_PLAY_BATTLE_STAGE_CHANGE",
    SceneMpPlayBattleResult = 51 => "EVENT_SCENE_MP_PLAY_BATTLE_RESULT",
    SealBattleProgressDecrease = 52 => "EVENT_SEAL_BATTLE_PROGRESS_DECREASE",
    GeneralRewardDie = 53 => "EVENT_GENERAL_REWARD_DIE",
    SceneMpPlayBattleInterrupt = 54 => "EVENT_SCENE_MP_PLAY_BATTLE_INTERRUPT",
    MonsterDieBeforeLeaveScene = 55 => "EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE",
    SceneMpPlayOpen = 56 => "EVENT_SCENE_MP_PLAY_OPEN",
    OfferingLevelup = 57 => "EVENT_OFFERING_LEVELUP",
    DungeonRevive = 58 => "EVENT_DUNGEON_REVIVE",
    SceneMpPlayAllAvatarDie = 59 => "EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE",
    DungeonAllAvatarDie = 60 => "EVENT_DUNGEON_ALL_AVATAR_DIE",
    GeneralRewardTaken = 61 => "EVENT_GENERAL_REWARD_TAKEN",
    PlatformReachArraypoint = 62 => "EVENT_PLATFORM_REACH_ARRAYPOINT",
    SceneMultistagePlayStageEnd = 63 => "EVENT_SCENE_MULTISTAGE_PLAY_STAGE_END",
    SceneMultistagePlayEndStageReq = 64 => "EVENT_SCENE_MULTISTAGE_PLAY_END_STAGE_REQ",
    MechanicusPickedCard = 65 => "EVENT_MECHANICUS_PICKED_CARD",
    PoolMonsterTideOver = 66 => "EVENT_POOL_MONSTER_TIDE_OVER",
    PoolMonsterTideCreate = 67 => "EVENT_POOL_MONSTER_TIDE_CREATE",
    PoolMonsterTideDie = 68 => "EVENT_POOL_MONSTER_TIDE_DIE",
    DungeonAvatarSlipDie = 69 => "EVENT_DUNGEON_AVATAR_SLIP_DIE",
    GalleryStart = 70 => "EVENT_GALLERY_START",
    GalleryStop = 71 => "EVENT_GALLERY_STOP",
    TimeAxisPass = 72 => "EVENT_TIME_AXIS_PASS",
    FleurFairDungeonAllPlayerEnter = 73 => "EVENT_FLEUR_FAIR_DUNGEON_ALL_PLAYER_ENTER",
    GadgettalkDone = 74 => "EVENT_GADGETTALK_DONE",
    SetGameTime = 75 => "EVENT_SET_GAME_TIME",
    HideAndSeekPlayerQuit = 76 => "EVENT_HIDE_AND_SEEK_PLAYER_QUIT",
    AvatarDie = 77 => "EVENT_AVATAR_DIE",
    SceneMultistagePlayStageStart = 78 => "EVENT_SCENE_MULTISTAGE_PLAY_STAGE_START",
    GalleryProgressPass = 79 => "EVENT_GALLERY_PROGRESS_PASS",
    GalleryProgressEmpty = 80 => "EVENT_GALLERY_PROGRESS_EMPTY",
    GalleryProgressFull = 81 => "EVENT_GALLERY_PROGRESS_FULL",
    HuntingFinishFinal = 82 => "EVENT_HUNTING_FINISH_FINAL",
    UseWidgetToyFoxCamera = 83 => "EVENT_USE_WIDGET_TOY_FOX_CAMERA",
    LunaRiteSacrifice = 84 => "EVENT_LUNA_RITE_SACRIFICE",
    SumoSwitchTeamEvent = 85 => "EVENT_SUMO_SWITCH_TEAM_EVENT",
    FishingStart = 86 => "EVENT_FISHING_START",
    FishingStop = 87 => "EVENT_FISHING_STOP",
    FishingQteFinish = 88 => "EVENT_FISHING_QTE_FINISH",
    FishingTimeoutFlee = 89 => "EVENT_FISHING_TIMEOUT_FLEE",
    RogueCellStateChange = 90 => "EVENT_ROGUE_CELL_STATE_CHANGE",
    RogueCellConstruct = 91 => "EVENT_ROGUE_CELL_CONSTRUCT",
    RogueCellFinishSelectCard = 92 => "EVENT_ROGUE_CELL_FINISH_SELECT_CARD",
    AnyMonsterCapture = 93 => "EVENT_ANY_MONSTER_CAPTURE",
    ActivityInteractGadget = 94 => "EVENT_ACTIVITY_INTERACT_GADGET",
    ChallengePause = 95 => "EVENT_CHALLENGE_PAUSE",
    LevelTagChange = 96 => "EVENT_LEVEL_TAG_CHANGE",
    CustomDungeonStart = 97 => "EVENT_CUSTOM_DUNGEON_START",
    CustomDungeonRestart = 98 => "EVENT_CUSTOM_DUNGEON_RESTART",
    CustomDungeonReactive = 99 => "EVENT_CUSTOM_DUNGEON_REACTIVE",
    CustomDungeonOutStuck = 100 => "EVENT_CUSTOM_DUNGEON_OUT_STUCK",
    CustomDungeonExitTry = 101 => "EVENT_CUSTOM_DUNGEON_EXIT_TRY",
    CustomDungeonOfficialRestart = 102 => "EVENT_CUSTOM_DUNGEON_OFFICIAL_RESTART",
    AnyMonsterCaptureAndDisappear = 103 => "EVENT_ANY_MONSTER_CAPTURE_AND_DISAPPEAR",
    MichiaeInteract = 104 => "EVENT_MICHIAE_INTERACT",
    SelectUiinteract = 105 => "EVENT_SELECT_UIINTERACT",
    LuaNotify = 106 => "EVENT_LUA_NOTIFY",
    PhotoFinish = 107 => "EVENT_PHOTO_FINISH",
    IrodoriMasterReady = 108 => "EVENT_IRODORI_MASTER_READY",
    RogueStartFight = 109 => "EVENT_ROGUE_START_FIGHT",
    RogueCreageFightGadget = 110 => "EVENT_ROGUE_CREAGE_FIGHT_GADGET",
    RogueCreageRepairGadget = 111 => "EVENT_ROGUE_CREAGE_REPAIR_GADGET",
    RogueOpenAccess = 112 => "EVENT_ROGUE_OPEN_ACCESS",
    GadgetGivingFinished = 113 => "EVENT_GADGET_GIVING_FINISHED",
    ObservationPointNotify = 114 => "EVENT_OBSERVATION_POINT_NOTIFY",
    GadgetGivingTakeback = 115 => "EVENT_GADGET_GIVING_TAKEBACK",
    EchoShellInteract = 116 => "EVENT_ECHO_SHELL_INTERACT",
    AranaraCollectionCollected = 117 => "EVENT_ARANARA_COLLECTION_COLLECTED",
    DeathZoneObserve = 118 => "EVENT_DEATH_ZONE_OBSERVE",
    DeathZoneStatusChange = 119 => "EVENT_DEATH_ZONE_STATUS_CHANGE",
    GalleryPlayerLeaveScene = 120 => "EVENT_GALLERY_PLAYER_LEAVE_SCENE",
    PlatformArrival = 2701 => "EVENT_PLATFORM_ARRIVAL",
    PlayerBackGalleryRevivePoint = 2800 => "EVENT_PLAYER_BACK_GALLERY_REVIVE_POINT",
    GalleryCannotStartAfterCountdown = 2801 => "EVENT_GALLERY_CANNOT_START_AFTER_COUNTDOWN",
    CustomGadgetSlotMapChanged = 3000 => "EVENT_CUSTOM_GADGET_SLOT_MAP_CHANGED",
    GravenPhotoRefreshGroup = 3001 => "EVENT_GRAVEN_PHOTO_REFRESH_GROUP",
    GadgetChainLevelChange = 3101 => "EVENT_GADGET_CHAIN_LEVEL_CHANGE",
    GcgTavernSceneRefresh = 3200 => "EVENT_GCG_TAVERN_SCENE_REFRESH",
    CharAmusementDungeonAllPlayerEnter = 3201 => "EVENT_CHAR_AMUSEMENT_DUNGEON_ALL_PLAYER_ENTER",
    TrainingFungusSelectDone = 3202 => "EVENT_TRAINING_FUNGUS_SELECT_DONE",
    GalleryPreStart = 3300 => "EVENT_GALLERY_PRE_START",
    // Our names from here on: the client has only the numbers.
    ClientAction = 5801 => "EVENT_CLIENT_ACTION",
    ClientNotify = 5802 => "EVENT_CLIENT_NOTIFY",
    GroupNotify = 6307 => "EVENT_GROUP_NOTIFY",
    BrokenIceTile = 7003 => "EVENT_BROKEN_ICE_TILE",
}

pub const EVENT_TYPE: ConstTable = ConstTable { name: "EventType", members: EVENT_MEMBERS };

/// The Lua table drops the `REGION_` prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionShape {
    None = 0,
    Sphere = 1,
    Cubic = 2,
    Cylinder = 3,
    Polygon = 4,
}

impl RegionShape {
    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::None,
            1 => Self::Sphere,
            2 => Self::Cubic,
            3 => Self::Cylinder,
            4 => Self::Polygon,
            _ => return None,
        })
    }
}

pub const REGION_SHAPE: ConstTable = ConstTable {
    name: "RegionShape",
    members: &[
        ("NONE", RegionShape::None as i64),
        ("SPHERE", RegionShape::Sphere as i64),
        ("CUBIC", RegionShape::Cubic as i64),
        ("CYLINDER", RegionShape::Cylinder as i64),
        ("POLYGON", RegionShape::Polygon as i64),
    ],
};

/// Read by `KillGroupEntity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKillPolicy {
    None = 0,
    All = 1,
    Monster = 2,
    Gadget = 3,
    Npc = 4,
}

pub const GROUP_KILL_POLICY: ConstTable = ConstTable {
    name: "GroupKillPolicy",
    members: &[
        ("GROUP_KILL_NONE", GroupKillPolicy::None as i64),
        ("GROUP_KILL_ALL", GroupKillPolicy::All as i64),
        ("GROUP_KILL_MONSTER", GroupKillPolicy::Monster as i64),
        ("GROUP_KILL_GADGET", GroupKillPolicy::Gadget as i64),
        ("GROUP_KILL_NPC", GroupKillPolicy::Npc as i64),
    ],
};

/// The Lua table drops the `FLOW_SUITE_OP_` prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowSuitePolicy {
    /// Every gadget of the disk, in its script state.
    Default = 0,
    /// Gadgets in their disk state.
    ///
    /// Removal spares one whose state moved on.
    Complete = 1,
}

impl FlowSuitePolicy {
    pub fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Default,
            1 => Self::Complete,
            _ => return None,
        })
    }
}

pub const FLOW_SUITE_POLICY: ConstTable = ConstTable {
    name: "FlowSuiteOperatePolicy",
    members: &[
        ("DEFAULT", FlowSuitePolicy::Default as i64),
        ("COMPLETE", FlowSuitePolicy::Complete as i64),
    ],
};

/// The six entity types bound as `EntityType`.
pub const ENTITY_TYPE: ConstTable = ConstTable {
    name: "EntityType",
    members: &[
        ("NONE", 0),
        ("AVATAR", 1),
        ("MONSTER", 2),
        ("NPC", 3),
        ("GADGET", 4),
        ("REGION", 5),
    ],
};

/// `VisionLevel` codes under the names `VisionLevel::from_name` reads.
pub const VISION_LEVEL_TYPE: ConstTable = ConstTable {
    name: "VisionLevelType",
    members: &[
        ("VISION_LEVEL_NORMAL", VisionLevel::Normal as i64),
        (
            "VISION_LEVEL_LITTLE_REMOTE",
            VisionLevel::LittleRemote as i64,
        ),
        ("VISION_LEVEL_REMOTE", VisionLevel::Remote as i64),
        ("VISION_LEVEL_SUPER", VisionLevel::Super as i64),
        ("VISION_LEVEL_NEARBY", VisionLevel::Nearby as i64),
        ("VISION_LEVEL_SUPER_NEARBY", VisionLevel::SuperNearby as i64),
        ("VISION_LEVEL_HALF_REMOTE", VisionLevel::HalfRemote as i64),
    ],
};

/// Read by `ModifyFatherChallengeProperty`.
pub const FATHER_CHALLENGE_PROPERTY: ConstTable = ConstTable {
    name: "FatherChallengeProperty",
    members: &[
        ("DURATION", FatherProperty::Duration as i64),
        ("CUR_SUCC", FatherProperty::CurSucc as i64),
        ("CUR_FAIL", FatherProperty::CurFail as i64),
        ("SUM_SUCC", FatherProperty::SumSucc as i64),
        ("SUM_FAIL", FatherProperty::SumFail as i64),
    ],
};

/// 3.4's challenge event mark types.
pub const CHALLENGE_EVENT_MARK_TYPE: ConstTable = ConstTable {
    name: "ChallengeEventMarkType",
    members: &[
        ("CHALLENGE_EVENT_NONE", 0),
        ("FLIGHT_TIME", 1),
        ("FLIGHT_GATHER_POINT", 2),
        ("SUMMER_TIME_SPRINT_BOAT_TIME", 3),
        ("SUMMER_TIME_SPRINT_BOAT_GATHER_POINT", 4),
    ],
};

/// 3.4's quest states.
///
/// Player-quest's `QuestState` holds the same codes.
pub const QUEST_STATE: ConstTable = ConstTable {
    name: "QuestState",
    members: &[
        ("NONE", 0),
        ("UNSTARTED", 1),
        ("UNFINISHED", 2),
        ("FINISHED", 3),
        ("FAILED", 4),
    ],
};

/// Eight of the element codes, `Frozen` and `AntiFire` not among them.
pub const ELEMENT_TYPE: ConstTable = ConstTable {
    name: "ElementType",
    members: &[
        ("None", ElementType::None.code() as i64),
        ("Fire", ElementType::Fire.code() as i64),
        ("Water", ElementType::Water.code() as i64),
        ("Grass", ElementType::Grass.code() as i64),
        ("Electric", ElementType::Electric.code() as i64),
        ("Ice", ElementType::Ice.code() as i64),
        ("Wind", ElementType::Wind.code() as i64),
        ("Rock", ElementType::Rock.code() as i64),
    ],
};

/// 3.4's seal battle types.
pub const SEAL_BATTLE_TYPE: ConstTable = ConstTable {
    name: "SealBattleType",
    members: &[("KEEP_ALIVE", 0), ("KILL_MONSTER", 1), ("ENERGY_CHARGE", 2)],
};

/// 7.3's curve kinds, the values of `CurveKind`.
pub const CURVE_KIND: ConstTable = ConstTable {
    name: "CurveKind",
    members: &[
        ("defaultCurveKind", 0),
        ("RollerCoaster", 1),
        ("OceanCurrent", 2),
        ("ArcLight", 3),
        ("Maglev", 4),
        ("MagJump", 5),
        ("SnezhnayaTrain", 6),
    ],
};

/// 3.4 binds seven of the eleven multistage play type codes.
pub const MULTISTAGE_PLAY_TYPE: ConstTable = ConstTable {
    name: "MultistagePlayType",
    members: &[
        ("None", 0),
        ("Mechanicus", 1),
        ("FleurFair", 2),
        ("BounceConjuring", 4),
        ("Chess", 5),
        ("IrodoriChess", 6),
        ("CharAmusement", 7),
    ],
};

/// 3.4's multistage stage types, bound as `Multistage`.
pub const MULTISTAGE: ConstTable = ConstTable {
    name: "Multistage",
    members: &[
        ("MechanicusBuild", 0),
        ("MechanicusKill", 1),
        ("MechanicusFlipCard", 2),
        ("Idle", 3),
        ("FleurFairGallery", 4),
        ("FleurFairBoss", 5),
        ("FleurFairPreview", 6),
        ("ChessBuild", 7),
        ("ChessKill", 8),
        ("IrodoriChessBuild", 9),
        ("IrodoriChessKill", 10),
        ("CharAmusementGallery", 11),
        ("CharAmusementPreview", 12),
    ],
};

/// 3.4's gallery progress score UI types.
pub const GALLERY_PROGRESS_SCORE_UI_TYPE: ConstTable = ConstTable {
    name: "GalleryProgressScoreUIType",
    members: &[
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_NONE", 0),
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_BUOYANT_COMBAT", 1),
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_SUMO_STAGE", 2),
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_DIG", 3),
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_CRYSTAL_LINK", 4),
        ("GALLERY_PROGRESS_SCORE_UI_TYPE_TREASURE", 5),
    ],
};

/// 3.4's gallery progress score types.
///
/// NONE is bound to NO_DEGRADE's 1.
pub const GALLERY_PROGRESS_SCORE_TYPE: ConstTable = ConstTable {
    name: "GalleryProgressScoreType",
    members: &[
        ("GALLERY_PROGRESS_SCORE_NONE", 1),
        ("GALLERY_PROGRESS_SCORE_NO_DEGRADE", 1),
    ],
};

/// 3.4's exhibition play types.
pub const EXHIBITION_PLAY_TYPE: ConstTable = ConstTable {
    name: "ExhibitionPlayType",
    members: &[("Challenge", 0), ("Gallery", 1)],
};

/// 3.4's mechanicus card challenge states, bound as `MechanicusChallenge`.
pub const MECHANICUS_CHALLENGE: ConstTable = ConstTable {
    name: "MechanicusChallenge",
    members: &[("None", 0), ("OnGoing", 1), ("Fail", 2), ("Success", 3)],
};

/// This crate's tables only.
///
/// The gadget crate brings `GadgetState` and its own.
pub const SANDBOX_TABLES: &[ConstTable] = &[
    EVENT_TYPE,
    REGION_SHAPE,
    GROUP_KILL_POLICY,
    FLOW_SUITE_POLICY,
    ENTITY_TYPE,
    VISION_LEVEL_TYPE,
    FATHER_CHALLENGE_PROPERTY,
    CHALLENGE_EVENT_MARK_TYPE,
    QUEST_STATE,
    ELEMENT_TYPE,
    CURVE_KIND,
    SEAL_BATTLE_TYPE,
    MULTISTAGE_PLAY_TYPE,
    MULTISTAGE,
    GALLERY_PROGRESS_SCORE_UI_TYPE,
    GALLERY_PROGRESS_SCORE_TYPE,
    EXHIBITION_PLAY_TYPE,
    MECHANICUS_CHALLENGE,
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    /// Every `EventType.EVENT_*` name the 7.1-era scripts use.
    const PACK_EVENT_NAMES: &[&str] = &[
        "EVENT_ANY_GADGET_DIE",
        "EVENT_ANY_MONSTER_CAPTURE_AND_DISAPPEAR",
        "EVENT_ANY_MONSTER_DIE",
        "EVENT_ANY_MONSTER_LIVE",
        "EVENT_ARANARA_COLLECTION_COLLECTED",
        "EVENT_AVATAR_DIE",
        "EVENT_AVATAR_NEAR_PLATFORM",
        "EVENT_BLOSSOM_CHEST_DIE",
        "EVENT_BLOSSOM_PROGRESS_FINISH",
        "EVENT_CHALLENGE_FAIL",
        "EVENT_CHALLENGE_PAUSE",
        "EVENT_CHALLENGE_SUCCESS",
        "EVENT_CHAR_AMUSEMENT_DUNGEON_ALL_PLAYER_ENTER",
        "EVENT_CLIENT_EXECUTE",
        "EVENT_CUSTOM_GADGET_SLOT_MAP_CHANGED",
        "EVENT_CUTSCENE_END",
        "EVENT_DEATH_ZONE_OBSERVE",
        "EVENT_DEATH_ZONE_STATUS_CHANGE",
        "EVENT_DUNGEON_ALL_AVATAR_DIE",
        "EVENT_DUNGEON_AVATAR_SLIP_DIE",
        "EVENT_DUNGEON_REVIVE",
        "EVENT_DUNGEON_REWARD_GET",
        "EVENT_DUNGEON_SETTLE",
        "EVENT_ECHO_SHELL_INTERACT",
        "EVENT_ENTER_REGION",
        "EVENT_FISHING_QTE_FINISH",
        "EVENT_FISHING_STOP",
        "EVENT_GADGET_CHAIN_LEVEL_CHANGE",
        "EVENT_GADGET_CREATE",
        "EVENT_GADGET_GIVING_FINISHED",
        "EVENT_GADGET_GIVING_TAKEBACK",
        "EVENT_GADGET_LUA_NOTIFY",
        "EVENT_GADGET_STATE_CHANGE",
        "EVENT_GADGETTALK_DONE",
        "EVENT_GALLERY_CANNOT_START_AFTER_COUNTDOWN",
        "EVENT_GALLERY_PLAYER_LEAVE_SCENE",
        "EVENT_GALLERY_PRE_START",
        "EVENT_GALLERY_PROGRESS_PASS",
        "EVENT_GALLERY_START",
        "EVENT_GALLERY_STOP",
        "EVENT_GATHER",
        "EVENT_GCG_TAVERN_SCENE_REFRESH",
        "EVENT_GRAVEN_PHOTO_REFRESH_GROUP",
        "EVENT_GROUP_LOAD",
        "EVENT_GROUP_REFRESH",
        "EVENT_GROUP_WILL_UNLOAD",
        "EVENT_HIDE_AND_SEEK_PLAYER_QUIT",
        "EVENT_HUNTING_FINISH_FINAL",
        "EVENT_LEAVE_REGION",
        "EVENT_LEVEL_TAG_CHANGE",
        "EVENT_LUA_NOTIFY",
        "EVENT_MONSTER_BATTLE",
        "EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE",
        "EVENT_MONSTER_TIDE_DIE",
        "EVENT_MONSTER_TIDE_OVER",
        "EVENT_NONE",
        "EVENT_OBSERVATION_POINT_NOTIFY",
        "EVENT_OFFERING_LEVELUP",
        "EVENT_PHOTO_FINISH",
        "EVENT_PLATFORM_ARRIVAL",
        "EVENT_PLATFORM_REACH_POINT",
        "EVENT_PLAYER_BACK_GALLERY_REVIVE_POINT",
        "EVENT_POOL_MONSTER_TIDE_DIE",
        "EVENT_POOL_MONSTER_TIDE_OVER",
        "EVENT_QUEST_FINISH",
        "EVENT_QUEST_START",
        "EVENT_SCENE_MP_PLAY_ALL_AVATAR_DIE",
        "EVENT_SCENE_MP_PLAY_OPEN",
        "EVENT_SCENE_MULTISTAGE_PLAY_STAGE_END",
        "EVENT_SEAL_BATTLE_END",
        "EVENT_SELECT_DIFFICULTY",
        "EVENT_SELECT_OPTION",
        "EVENT_SET_GAME_TIME",
        "EVENT_SPECIFIC_GADGET_HP_CHANGE",
        "EVENT_SPECIFIC_MONSTER_HP_CHANGE",
        "EVENT_SUMO_SWITCH_TEAM_EVENT",
        "EVENT_TIME_AXIS_PASS",
        "EVENT_TIMER_EVENT",
        "EVENT_TRAINING_FUNGUS_SELECT_DONE",
        "EVENT_USE_WIDGET_TOY_FOX_CAMERA",
        "EVENT_VARIABLE_CHANGE",
    ];

    #[test]
    fn event_type_codes_match_the_official_table() {
        assert_eq!(EventType::ALL.len(), 135);
        let pinned = [
            (EventType::None, 0),
            (EventType::AnyMonsterDie, 1),
            (EventType::VariableChange, 3),
            (EventType::EnterRegion, 4),
            (EventType::TimerEvent, 15),
            (EventType::GroupLoad, 29),
            (EventType::GroupRefresh, 32),
            (EventType::MonsterTideDie, 37),
            (EventType::TimeAxisPass, 72),
            (EventType::LuaNotify, 106),
            (EventType::GalleryPlayerLeaveScene, 120),
            (EventType::PlatformArrival, 2701),
            (EventType::GalleryPreStart, 3300),
            (EventType::ClientAction, 5801),
            (EventType::ClientNotify, 5802),
            (EventType::GroupNotify, 6307),
            (EventType::BrokenIceTile, 7003),
        ];
        for (event, code) in pinned {
            assert_eq!(event.code(), code, "{event:?}");
        }

        let mut codes = HashSet::new();
        for event in EventType::ALL {
            assert!(codes.insert(event.code()), "{event:?} repeats a code");
            assert_eq!(EventType::from_code(event.code().into()), Some(*event));
        }
    }

    #[test]
    fn every_event_name_used_by_the_pack_scripts_has_a_code() {
        assert_eq!(PACK_EVENT_NAMES.len(), 81);
        for name in PACK_EVENT_NAMES {
            let member = EVENT_TYPE.members.iter().find(|(member, _)| member == name);
            let Some((_, code)) = member else {
                panic!("{name} has no code");
            };
            assert_eq!(
                EventType::from_code(*code).map(EventType::lua_name),
                Some(*name)
            );
        }
    }

    #[test]
    fn codes_outside_the_table_have_no_event_type() {
        for code in [-1, 121, 2700, 9999] {
            assert_eq!(EventType::from_code(code), None);
        }
    }

    #[test]
    fn vision_level_names_match_the_scene_crate() {
        for (name, code) in VISION_LEVEL_TYPE.members {
            let level = VisionLevel::from_name(name).unwrap();
            assert_eq!(VisionLevel::from_code(*code as u32), Some(level));
        }
        assert_eq!(VISION_LEVEL_TYPE.members.len(), VisionLevel::ALL.len());
    }

    #[test]
    fn quest_state_values_match_the_official_table() {
        let official = [
            ("NONE", 0),
            ("UNSTARTED", 1),
            ("UNFINISHED", 2),
            ("FINISHED", 3),
            ("FAILED", 4),
        ];
        assert_eq!(QUEST_STATE.members, official);
    }

    #[test]
    fn the_added_tables_hold_the_official_values_and_are_installed() {
        let official: [(ConstTable, &[(&str, i64)]); 11] = [
            (QUEST_STATE, QUEST_STATE.members),
            (
                CHALLENGE_EVENT_MARK_TYPE,
                &[
                    ("CHALLENGE_EVENT_NONE", 0),
                    ("FLIGHT_TIME", 1),
                    ("FLIGHT_GATHER_POINT", 2),
                    ("SUMMER_TIME_SPRINT_BOAT_TIME", 3),
                    ("SUMMER_TIME_SPRINT_BOAT_GATHER_POINT", 4),
                ],
            ),
            (
                ELEMENT_TYPE,
                &[
                    ("None", 0),
                    ("Fire", 1),
                    ("Water", 2),
                    ("Grass", 3),
                    ("Electric", 4),
                    ("Ice", 5),
                    ("Wind", 7),
                    ("Rock", 8),
                ],
            ),
            (
                CURVE_KIND,
                &[
                    ("defaultCurveKind", 0),
                    ("RollerCoaster", 1),
                    ("OceanCurrent", 2),
                    ("ArcLight", 3),
                    ("Maglev", 4),
                    ("MagJump", 5),
                    ("SnezhnayaTrain", 6),
                ],
            ),
            (
                SEAL_BATTLE_TYPE,
                &[("KEEP_ALIVE", 0), ("KILL_MONSTER", 1), ("ENERGY_CHARGE", 2)],
            ),
            (
                MULTISTAGE_PLAY_TYPE,
                &[
                    ("None", 0),
                    ("Mechanicus", 1),
                    ("FleurFair", 2),
                    ("BounceConjuring", 4),
                    ("Chess", 5),
                    ("IrodoriChess", 6),
                    ("CharAmusement", 7),
                ],
            ),
            (
                MULTISTAGE,
                &[
                    ("MechanicusBuild", 0),
                    ("MechanicusKill", 1),
                    ("MechanicusFlipCard", 2),
                    ("Idle", 3),
                    ("FleurFairGallery", 4),
                    ("FleurFairBoss", 5),
                    ("FleurFairPreview", 6),
                    ("ChessBuild", 7),
                    ("ChessKill", 8),
                    ("IrodoriChessBuild", 9),
                    ("IrodoriChessKill", 10),
                    ("CharAmusementGallery", 11),
                    ("CharAmusementPreview", 12),
                ],
            ),
            (
                GALLERY_PROGRESS_SCORE_UI_TYPE,
                &[
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_NONE", 0),
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_BUOYANT_COMBAT", 1),
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_SUMO_STAGE", 2),
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_DIG", 3),
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_CRYSTAL_LINK", 4),
                    ("GALLERY_PROGRESS_SCORE_UI_TYPE_TREASURE", 5),
                ],
            ),
            (
                GALLERY_PROGRESS_SCORE_TYPE,
                &[
                    ("GALLERY_PROGRESS_SCORE_NONE", 1),
                    ("GALLERY_PROGRESS_SCORE_NO_DEGRADE", 1),
                ],
            ),
            (EXHIBITION_PLAY_TYPE, &[("Challenge", 0), ("Gallery", 1)]),
            (
                MECHANICUS_CHALLENGE,
                &[("None", 0), ("OnGoing", 1), ("Fail", 2), ("Success", 3)],
            ),
        ];
        for (table, members) in official {
            assert_eq!(table.members, members, "{}", table.name);
            let installed = SANDBOX_TABLES
                .iter()
                .any(|sandbox| sandbox.name == table.name);
            assert!(installed, "{} is not in SANDBOX_TABLES", table.name);
        }
    }
}
