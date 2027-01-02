//! `GalleryKind` from the client's type names and the kind table a gallery's own module fills.

pub mod balloon;
pub mod bounce_conjuring;
pub mod buoyant_combat;
pub mod char_amusement;
pub mod coin_collect;
pub mod counts;
pub mod electrohercules;
pub mod fall;
pub mod flower;
pub mod handball;
pub mod hide_and_seek;
pub mod instable_spray;
pub mod irodori_master;
pub mod luminance;
pub mod musket;
pub mod robot_sniper;
pub mod vintage_hunting;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::SceneGalleryInfo;
use open_shen_types::{EntityId, Retcode, Uid};
use tracing::warn;

use crate::gallery::{SettleDetail, StopReason};

macro_rules! gallery_kinds {
    ($($variant:ident => $name:literal,)*) => {
        /// One variant per 7.2 and 7.3 `GALLERY_TYPE_*`, a newer name reads as `Unknown`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum GalleryKind {
            $($variant,)*
            Unknown,
        }

        impl GalleryKind {
            pub fn from_name(name: &str) -> Self {
                match name {
                    $($name => Self::$variant,)*
                    _ => Self::Unknown,
                }
            }
        }
    };
}

gallery_kinds! {
    AbyssCore => "GALLERY_TYPE_ABYSS_CORE",
    AcrobaticsBattle => "GALLERY_TYPE_ACROBATICS_BATTLE",
    AdventurerStatue => "GALLERY_TYPE_ADVENTURER_STATUE",
    Agentrecon => "GALLERY_TYPE_AGENTRECON",
    AkaFesArchaeology => "GALLERY_TYPE_AKA_FES_ARCHAEOLOGY",
    AkaFesArchitect => "GALLERY_TYPE_AKA_FES_ARCHITECT",
    AkaFesPotion => "GALLERY_TYPE_AKA_FES_POTION",
    AkaFesRhythmFish => "GALLERY_TYPE_AKA_FES_RHYTHM_FISH",
    AkaFesRhythmFishAdjust => "GALLERY_TYPE_AKA_FES_RHYTHM_FISH_ADJUST",
    AkaFesRhythmPig => "GALLERY_TYPE_AKA_FES_RHYTHM_PIG",
    AkaFesRhythmPigAdjust => "GALLERY_TYPE_AKA_FES_RHYTHM_PIG_ADJUST",
    AkaFesRhythmWeasel => "GALLERY_TYPE_AKA_FES_RHYTHM_WEASEL",
    AkaFesRhythmWeaselAdjust => "GALLERY_TYPE_AKA_FES_RHYTHM_WEASEL_ADJUST",
    AlchemySim => "GALLERY_TYPE_ALCHEMY_SIM",
    AncientNameSearch => "GALLERY_TYPE_ANCIENT_NAME_SEARCH",
    AnimalView => "GALLERY_TYPE_ANIMAL_VIEW",
    AquariumDiving => "GALLERY_TYPE_AQUARIUM_DIVING",
    AquariumFishing => "GALLERY_TYPE_AQUARIUM_FISHING",
    AquariumPlayArea => "GALLERY_TYPE_AQUARIUM_PLAY_AREA",
    AqTraining => "GALLERY_TYPE_AQ_TRAINING",
    ArenaChallenge => "GALLERY_TYPE_ARENA_CHALLENGE",
    ArenaChallengeV5 => "GALLERY_TYPE_ARENA_CHALLENGE_V5",
    AsyncPerformance => "GALLERY_TYPE_ASYNC_PERFORMANCE",
    AutoTimeStop => "GALLERY_TYPE_AUTO_TIME_STOP",
    AvoidBubbles => "GALLERY_TYPE_AVOID_BUBBLES",
    Balloon => "GALLERY_TYPE_BALLOON",
    BladeDance => "GALLERY_TYPE_BLADE_DANCE",
    BladeHeart => "GALLERY_TYPE_BLADE_HEART",
    BoltbugAbyss => "GALLERY_TYPE_BOLTBUG_ABYSS",
    BoltbugControl => "GALLERY_TYPE_BOLTBUG_CONTROL",
    BoltbugVentipk => "GALLERY_TYPE_BOLTBUG_VENTIPK",
    BounceConjuring => "GALLERY_TYPE_BOUNCE_CONJURING",
    BoxMatch => "GALLERY_TYPE_BOX_MATCH",
    BrickBreaker => "GALLERY_TYPE_BRICK_BREAKER",
    BrokenFloor => "GALLERY_TYPE_BROKEN_FLOOR",
    BubbleDramaAirFight => "GALLERY_TYPE_BUBBLE_DRAMA_AIR_FIGHT",
    BubbleDramaBlade => "GALLERY_TYPE_BUBBLE_DRAMA_BLADE",
    BubbleDramaPhoto => "GALLERY_TYPE_BUBBLE_DRAMA_PHOTO",
    BulletGame => "GALLERY_TYPE_BULLET_GAME",
    BulletHell => "GALLERY_TYPE_BULLET_HELL",
    BuoyantCombat => "GALLERY_TYPE_BUOYANT_COMBAT",
    CatchFlower => "GALLERY_TYPE_CATCH_FLOWER",
    CeremonyBattle => "GALLERY_TYPE_CEREMONY_BATTLE",
    CeremonyGhost => "GALLERY_TYPE_CEREMONY_GHOST",
    CharAmuseAceCombat => "GALLERY_TYPE_CHAR_AMUSE_ACE_COMBAT",
    CharAmuseBaseBall => "GALLERY_TYPE_CHAR_AMUSE_BASE_BALL",
    CharAmuseBasketballShoot => "GALLERY_TYPE_CHAR_AMUSE_BASKETBALL_SHOOT",
    CharAmuseBattle => "GALLERY_TYPE_CHAR_AMUSE_BATTLE",
    CharAmuseBrickWall => "GALLERY_TYPE_CHAR_AMUSE_BRICK_WALL",
    CharAmuseBrokenFloor => "GALLERY_TYPE_CHAR_AMUSE_BROKEN_FLOOR",
    CharAmuseCustom => "GALLERY_TYPE_CHAR_AMUSE_CUSTOM",
    CharAmuseFootBall => "GALLERY_TYPE_CHAR_AMUSE_FOOT_BALL",
    CharAmusePillar => "GALLERY_TYPE_CHAR_AMUSE_PILLAR",
    CharAmuseRunOnWater => "GALLERY_TYPE_CHAR_AMUSE_RUN_ON_WATER",
    CharAmuseSpinBall => "GALLERY_TYPE_CHAR_AMUSE_SPIN_BALL",
    CoinCollect => "GALLERY_TYPE_COIN_COLLECT",
    CollectUnderwater => "GALLERY_TYPE_COLLECT_UNDERWATER",
    ColorBall => "GALLERY_TYPE_COLOR_BALL",
    CooperateChallenge => "GALLERY_TYPE_COOPERATE_CHALLENGE",
    CrystalLink => "GALLERY_TYPE_CRYSTAL_LINK",
    DigCombat => "GALLERY_TYPE_DIG_COMBAT",
    DigV2 => "GALLERY_TYPE_DIG_V2",
    DiversityBattle => "GALLERY_TYPE_DIVERSITY_BATTLE",
    DreamExplore => "GALLERY_TYPE_DREAM_EXPLORE",
    DreamFallingCombat => "GALLERY_TYPE_DREAM_FALLING_COMBAT",
    DrillEnergy => "GALLERY_TYPE_DRILL_ENERGY",
    DuelHeart => "GALLERY_TYPE_DUEL_HEART",
    EffigyChallengeV2 => "GALLERY_TYPE_EFFIGY_CHALLENGE_V2",
    EffigyChallengeV4 => "GALLERY_TYPE_EFFIGY_CHALLENGE_V4",
    EffigyChallengeV5 => "GALLERY_TYPE_EFFIGY_CHALLENGE_V5",
    ElectroherculesBattle => "GALLERY_TYPE_ELECTROHERCULES_BATTLE",
    ElectroherculesBattleV3 => "GALLERY_TYPE_ELECTROHERCULES_BATTLE_V3",
    EscoffierCooking => "GALLERY_TYPE_ESCOFFIER_COOKING",
    EscoffierCookingShort => "GALLERY_TYPE_ESCOFFIER_COOKING_SHORT",
    Explosion => "GALLERY_TYPE_EXPLOSION",
    FadeoutFloor => "GALLERY_TYPE_FADEOUT_FLOOR",
    FairyTalesCombat => "GALLERY_TYPE_FAIRY_TALES_COMBAT",
    FairyTalesCurrent => "GALLERY_TYPE_FAIRY_TALES_CURRENT",
    Fall => "GALLERY_TYPE_FALL",
    FeverBattle => "GALLERY_TYPE_FEVER_BATTLE",
    FilmfestBallGame => "GALLERY_TYPE_FILMFEST_BALL_GAME",
    FilmfestBattle => "GALLERY_TYPE_FILMFEST_BATTLE",
    FilmfestSniper => "GALLERY_TYPE_FILMFEST_SNIPER",
    FindFault => "GALLERY_TYPE_FIND_FAULT",
    FirmamentShowcase => "GALLERY_TYPE_FIRMAMENT_SHOWCASE",
    Fish => "GALLERY_TYPE_FISH",
    FishingJoy => "GALLERY_TYPE_FISHING_JOY",
    FlamingoChaseChallengeTarget => "GALLERY_TYPE_FLAMINGO_CHASE_CHALLENGE_TARGET",
    FlightGear => "GALLERY_TYPE_FLIGHT_GEAR",
    FungusFighterV2 => "GALLERY_TYPE_FUNGUS_FIGHTER_V2",
    FungusFighterV3 => "GALLERY_TYPE_FUNGUS_FIGHTER_V3",
    FungusFightingCapture => "GALLERY_TYPE_FUNGUS_FIGHTING_CAPTURE",
    FungusFightingTraining => "GALLERY_TYPE_FUNGUS_FIGHTING_TRAINING",
    GainBuff => "GALLERY_TYPE_GAIN_BUFF",
    General => "GALLERY_TYPE_GENERAL",
    GoalChallenge => "GALLERY_TYPE_GOAL_CHALLENGE",
    GravenInnocenceRace => "GALLERY_TYPE_GRAVEN_INNOCENCE_RACE",
    GripCutMachine => "GALLERY_TYPE_GRIP_CUT_MACHINE",
    Handball => "GALLERY_TYPE_HANDBALL",
    HideAndSeek => "GALLERY_TYPE_HIDE_AND_SEEK",
    HideAndSeekV4 => "GALLERY_TYPE_HIDE_AND_SEEK_V4",
    HolidayResortBattle => "GALLERY_TYPE_HOLIDAY_RESORT_BATTLE",
    HolidayResortGraffiti => "GALLERY_TYPE_HOLIDAY_RESORT_GRAFFITI",
    HolidayResortSniper => "GALLERY_TYPE_HOLIDAY_RESORT_SNIPER",
    HomeBalloon => "GALLERY_TYPE_HOME_BALLOON",
    HomeRacing => "GALLERY_TYPE_HOME_RACING",
    HomeSeekFurniture => "GALLERY_TYPE_HOME_SEEK_FURNITURE",
    HumanDragonPuzzle => "GALLERY_TYPE_HUMAN_DRAGON_PUZZLE",
    InazumaBadminton => "GALLERY_TYPE_INAZUMA_BADMINTON",
    InspirationSpurt => "GALLERY_TYPE_INSPIRATION_SPURT",
    InstableSpray => "GALLERY_TYPE_INSTABLE_SPRAY",
    IslandPartyDownHill => "GALLERY_TYPE_ISLAND_PARTY_DOWN_HILL",
    IslandPartyRaft => "GALLERY_TYPE_ISLAND_PARTY_RAFT",
    IslandPartySail => "GALLERY_TYPE_ISLAND_PARTY_SAIL",
    JourneyDiceDungeon => "GALLERY_TYPE_JOURNEY_DICE_DUNGEON",
    Lanv3BoatGameMulti => "GALLERY_TYPE_LANV3_BOAT_GAME_MULTI",
    Lanv3BoatGameSingle => "GALLERY_TYPE_LANV3_BOAT_GAME_SINGLE",
    Lanv3Race => "GALLERY_TYPE_LANV3_RACE",
    LanV4CarpJump => "GALLERY_TYPE_LAN_V4_CARP_JUMP",
    LanV4PartyLionCoin => "GALLERY_TYPE_LAN_V4_PARTY_LION_COIN",
    LanV4PartyLionScore => "GALLERY_TYPE_LAN_V4_PARTY_LION_SCORE",
    LanV4PartyLionSurvival => "GALLERY_TYPE_LAN_V4_PARTY_LION_SURVIVAL",
    LanV5BadgetBattle => "GALLERY_TYPE_LAN_V5_BADGET_BATTLE",
    LanV6Battle => "GALLERY_TYPE_LAN_V6_BATTLE",
    LanV6Parkour => "GALLERY_TYPE_LAN_V6_PARKOUR",
    LeyLineChallengeBattle => "GALLERY_TYPE_LEY_LINE_CHALLENGE_BATTLE",
    LeyLineChallengePrepare => "GALLERY_TYPE_LEY_LINE_CHALLENGE_PREPARE",
    LightStrike => "GALLERY_TYPE_LIGHT_STRIKE",
    LoliBattle => "GALLERY_TYPE_LOLI_BATTLE",
    LoliGolf => "GALLERY_TYPE_LOLI_GOLF",
    LostSamachurlBoss => "GALLERY_TYPE_LOST_SAMACHURL_BOSS",
    LostSamachurlSneak => "GALLERY_TYPE_LOST_SAMACHURL_SNEAK",
    LuminanceStoneChallenge => "GALLERY_TYPE_LUMINANCE_STONE_CHALLENGE",
    MachineSlideCut => "GALLERY_TYPE_MACHINE_SLIDE_CUT",
    MakeoverNightwatLantern => "GALLERY_TYPE_MAKEOVER_NIGHTWAT_LANTERN",
    MapMark => "GALLERY_TYPE_MAP_MARK",
    MateCompete => "GALLERY_TYPE_MATE_COMPETE",
    Metatron => "GALLERY_TYPE_METATRON",
    MistTrial => "GALLERY_TYPE_MIST_TRIAL",
    MonsterSnap => "GALLERY_TYPE_MONSTER_SNAP",
    MonsterVsMonsterAttack => "GALLERY_TYPE_MONSTER_VS_MONSTER_ATTACK",
    MonsterVsMonsterDefence => "GALLERY_TYPE_MONSTER_VS_MONSTER_DEFENCE",
    MoonCoreDefender => "GALLERY_TYPE_MOON_CORE_DEFENDER",
    MoonInfo => "GALLERY_TYPE_MOON_INFO",
    MpBlock => "GALLERY_TYPE_MP_BLOCK",
    MpBlockV2 => "GALLERY_TYPE_MP_BLOCK_V2",
    MultiCharacterFight => "GALLERY_TYPE_MULTI_CHARACTER_FIGHT",
    MuqadasPotion => "GALLERY_TYPE_MUQADAS_POTION",
    MusicParty => "GALLERY_TYPE_MUSIC_PARTY",
    MusketChallenge => "GALLERY_TYPE_MUSKET_CHALLENGE",
    Mvm2Pve => "GALLERY_TYPE_MVM2_PVE",
    Mvm2Pvp => "GALLERY_TYPE_MVM2_PVP",
    Mvm2Simulate => "GALLERY_TYPE_MVM2_SIMULATE",
    MxqSniper => "GALLERY_TYPE_MXQ_SNIPER",
    NatlanArena => "GALLERY_TYPE_NATLAN_ARENA",
    NatlanDragonParty => "GALLERY_TYPE_NATLAN_DRAGON_PARTY",
    NatlanDrillDefense => "GALLERY_TYPE_NATLAN_DRILL_DEFENSE",
    NatlanDrillOffense => "GALLERY_TYPE_NATLAN_DRILL_OFFENSE",
    NatlanParkour => "GALLERY_TYPE_NATLAN_PARKOUR",
    NatlanRace => "GALLERY_TYPE_NATLAN_RACE",
    NatlanStylize => "GALLERY_TYPE_NATLAN_STYLIZE",
    NingluTownShoot => "GALLERY_TYPE_NINGLU_TOWN_SHOOT",
    NodkraiTourFight => "GALLERY_TYPE_NODKRAI_TOUR_FIGHT",
    NodkraiTourHack => "GALLERY_TYPE_NODKRAI_TOUR_HACK",
    NodkraiTourParkour => "GALLERY_TYPE_NODKRAI_TOUR_PARKOUR",
    NodkraiTourRobo => "GALLERY_TYPE_NODKRAI_TOUR_ROBO",
    NoSettlementResortTelescopePlay => "GALLERY_TYPE_NO_SETTLEMENT_RESORT_TELESCOPE_PLAY",
    OneShot => "GALLERY_TYPE_ONE_SHOT",
    Pacman => "GALLERY_TYPE_PACMAN",
    PaintProgress => "GALLERY_TYPE_PAINT_PROGRESS",
    PartyActivity => "GALLERY_TYPE_PARTY_ACTIVITY",
    Penumbra => "GALLERY_TYPE_PENUMBRA",
    Photo => "GALLERY_TYPE_PHOTO",
    PitchPot => "GALLERY_TYPE_PITCH_POT",
    QuickTimeCombat => "GALLERY_TYPE_QUICK_TIME_COMBAT",
    RainbowPrinceBattleLevel => "GALLERY_TYPE_RAINBOW_PRINCE_BATTLE_LEVEL",
    RankedMatchPuzzle => "GALLERY_TYPE_RANKED_MATCH_PUZZLE",
    RankedMatchShooting => "GALLERY_TYPE_RANKED_MATCH_SHOOTING",
    RankedMatchSnowBall => "GALLERY_TYPE_RANKED_MATCH_SNOW_BALL",
    RankedMatchTrain => "GALLERY_TYPE_RANKED_MATCH_TRAIN",
    RechargeDisk => "GALLERY_TYPE_RECHARGE_DISK",
    RememberRoad => "GALLERY_TYPE_REMEMBER_ROAD",
    RemusArena => "GALLERY_TYPE_REMUS_ARENA",
    ResonantCrystal => "GALLERY_TYPE_RESONANT_CRYSTAL",
    ResortBuild => "GALLERY_TYPE_RESORT_BUILD",
    ResortTelescopePlay => "GALLERY_TYPE_RESORT_TELESCOPE_PLAY",
    ResortTelescopeSearch => "GALLERY_TYPE_RESORT_TELESCOPE_SEARCH",
    ResortTelescopeSelfie => "GALLERY_TYPE_RESORT_TELESCOPE_SELFIE",
    RobotSniper => "GALLERY_TYPE_ROBOT_SNIPER",
    RoleCombat => "GALLERY_TYPE_ROLE_COMBAT",
    SalvageEscort => "GALLERY_TYPE_SALVAGE_ESCORT",
    SalvagePrevent => "GALLERY_TYPE_SALVAGE_PREVENT",
    SandwormCannon => "GALLERY_TYPE_SANDWORM_CANNON",
    Saurus1V3 => "GALLERY_TYPE_SAURUS_1V3",
    SeatArrangement => "GALLERY_TYPE_SEAT_ARRANGEMENT",
    ShortVideo => "GALLERY_TYPE_SHORT_VIDEO",
    SlimeCannon => "GALLERY_TYPE_SLIME_CANNON",
    SnowBallFight => "GALLERY_TYPE_SNOW_BALL_FIGHT",
    SnowRaceCombat => "GALLERY_TYPE_SNOW_RACE_COMBAT",
    SnowRaceHide => "GALLERY_TYPE_SNOW_RACE_HIDE",
    SnowRaceParkour => "GALLERY_TYPE_SNOW_RACE_PARKOUR",
    SnowRaceThrow => "GALLERY_TYPE_SNOW_RACE_THROW",
    SorushTrialHitman => "GALLERY_TYPE_SORUSH_TRIAL_HITMAN",
    SorushTrialPhotoMatch => "GALLERY_TYPE_SORUSH_TRIAL_PHOTO_MATCH",
    SorushTrialRace => "GALLERY_TYPE_SORUSH_TRIAL_RACE",
    SumeruAdventureGoalFighting => "GALLERY_TYPE_SUMERU_ADVENTURE_GOAL_FIGHTING",
    SumeruAdventureParkour => "GALLERY_TYPE_SUMERU_ADVENTURE_PARKOUR",
    SumeruAdventurePathwayPlanning => "GALLERY_TYPE_SUMERU_ADVENTURE_PATHWAY_PLANNING",
    SummerTimeV2BoatRace => "GALLERY_TYPE_SUMMER_TIME_V2_BOAT_RACE",
    SummonBattle => "GALLERY_TYPE_SUMMON_BATTLE",
    SumoCombat => "GALLERY_TYPE_SUMO_COMBAT",
    SwordWay => "GALLERY_TYPE_SWORD_WAY",
    TargetShooting => "GALLERY_TYPE_TARGET_SHOOTING",
    TartagliaFight => "GALLERY_TYPE_TARTAGLIA_FIGHT",
    TartagliaHelp => "GALLERY_TYPE_TARTAGLIA_HELP",
    TeamChain => "GALLERY_TYPE_TEAM_CHAIN",
    TeyvatDispatch => "GALLERY_TYPE_TEYVAT_DISPATCH",
    TeyvatFlight => "GALLERY_TYPE_TEYVAT_FLIGHT",
    TeyvatRescue => "GALLERY_TYPE_TEYVAT_RESCUE",
    ThemeParkParkour => "GALLERY_TYPE_THEME_PARK_PARKOUR",
    ThemeParkSim => "GALLERY_TYPE_THEME_PARK_SIM",
    ThemeParkTriathlon => "GALLERY_TYPE_THEME_PARK_TRIATHLON",
    TheGreyLevel3 => "GALLERY_TYPE_THE_GREY_LEVEL3",
    TimeAxisPlay => "GALLERY_TYPE_TIME_AXIS_PLAY",
    TimeStopPhoto => "GALLERY_TYPE_TIME_STOP_PHOTO",
    TowerChallenge => "GALLERY_TYPE_TOWER_CHALLENGE",
    TowerDefense => "GALLERY_TYPE_TOWER_DEFENSE",
    ToyBattleCurrent => "GALLERY_TYPE_TOY_BATTLE_CURRENT",
    TpsDefense => "GALLERY_TYPE_TPS_DEFENSE",
    TpsMercenaries => "GALLERY_TYPE_TPS_MERCENARIES",
    TpsReputationDungeon => "GALLERY_TYPE_TPS_REPUTATION_DUNGEON",
    TradeShowBattle => "GALLERY_TYPE_TRADE_SHOW_BATTLE",
    TradeShowShooting => "GALLERY_TYPE_TRADE_SHOW_SHOOTING",
    TradeShowStg => "GALLERY_TYPE_TRADE_SHOW_STG",
    TradeShowTd => "GALLERY_TYPE_TRADE_SHOW_TD",
    TreasureHuntV4 => "GALLERY_TYPE_TREASURE_HUNT_V4",
    TreasureSeelie => "GALLERY_TYPE_TREASURE_SEELIE",
    TrialAvatarTutorial => "GALLERY_TYPE_TRIAL_AVATAR_TUTORIAL",
    Triathlon => "GALLERY_TYPE_TRIATHLON",
    UgcDungeon => "GALLERY_TYPE_UGC_DUNGEON",
    VennessaEventBattle => "GALLERY_TYPE_VENNESSA_EVENT_BATTLE",
    VennessaEventParkour => "GALLERY_TYPE_VENNESSA_EVENT_PARKOUR",
    VennessaEventUndercover => "GALLERY_TYPE_VENNESSA_EVENT_UNDERCOVER",
    VineManRun => "GALLERY_TYPE_VINE_MAN_RUN",
    VintageHunting => "GALLERY_TYPE_VINTAGE_HUNTING",
    Watergun => "GALLERY_TYPE_WATERGUN",
    WindField => "GALLERY_TYPE_WIND_FIELD",
}

impl GalleryKind {
    /// The only kinds a home start takes.
    pub const fn is_home(self) -> bool {
        matches!(
            self,
            Self::HomeBalloon | Self::HomeRacing | Self::HomeSeekFurniture
        )
    }
}

pub type UpdateScoreFn = fn(&mut World, Entity, &ScoreUpdate) -> Result<(), Retcode>;

/// A kind's hooks on the base gallery.
///
/// `init` inserts the kind's component or refuses the start.
#[derive(Clone, Copy)]
pub struct GalleryKindDef {
    pub kind: GalleryKind,
    pub init: fn(&mut World, Entity) -> Result<(), Retcode>,
    /// Runs after `init`, and a home kind checks its furniture scene here.
    pub can_start: Option<fn(&World, Entity) -> bool>,
    pub on_start: Option<fn(&mut World, Entity)>,
    pub on_stop: Option<fn(&mut World, Entity, StopReason)>,
    /// A player entered the running gallery's scene, one of its players or not.
    pub on_player_enter: Option<fn(&mut World, Entity, Uid)>,
    /// Writes the kind's oneof into `SceneGalleryInfo.info`.
    pub fill_info: Option<fn(&World, Entity, &mut SceneGalleryInfo)>,
    pub settle_detail: Option<fn(&World, Entity, StopReason) -> SettleDetail>,
    /// Lua `UpdatePlayerGalleryScore`, called for a started gallery only.
    pub update_score: Option<UpdateScoreFn>,
    /// One of the gallery's players lost an avatar in its scene.
    pub on_avatar_died: Option<fn(&mut World, Entity, Uid)>,
}

#[derive(Resource, Default)]
pub struct GalleryKinds {
    defs: BTreeMap<GalleryKind, GalleryKindDef>,
    /// Type names already warned about, so each runs on the base with one warning.
    warned: BTreeSet<String>,
}

/// Called from `init_world`: by this crate for its kinds, and by the home crate for the home kinds.
pub fn register_gallery_kind(world: &mut World, def: GalleryKindDef) {
    world
        .resource_mut::<GalleryKinds>()
        .defs
        .insert(def.kind, def);
}

pub(crate) fn def_of(world: &World, kind: GalleryKind) -> Option<GalleryKindDef> {
    world.resource::<GalleryKinds>().defs.get(&kind).copied()
}

/// The kind's definition, or a once-per-type warning that `type_name` runs on the base.
pub(crate) fn def_or_warn(
    world: &mut World,
    kind: GalleryKind,
    type_name: &str,
) -> Option<GalleryKindDef> {
    let def = def_of(world, kind);
    if def.is_none()
        && world
            .resource_mut::<GalleryKinds>()
            .warned
            .insert(type_name.to_owned())
    {
        warn!("gallery type {type_name} has no kind module, it runs on the base");
    }

    def
}

/// The Lua table of `UpdatePlayerGalleryScore`: its numbers, booleans, strings and lists, by key.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreUpdate {
    /// The whole numbers.
    pub numbers: BTreeMap<String, i64>,
    /// Every number, whole or not.
    pub floats: BTreeMap<String, f64>,
    pub flags: BTreeMap<String, bool>,
    pub texts: BTreeMap<String, String>,
    /// The tables whose every value is a whole number, in sequence order.
    pub lists: BTreeMap<String, Vec<i64>>,
    /// The calling event's player, `context.uid` in Lua.
    pub uid: Option<Uid>,
    /// The calling event's source, `context.source_entity_id` in Lua.
    pub source_entity: Option<EntityId>,
}

impl ScoreUpdate {
    pub fn get(&self, key: &str) -> i64 {
        self.numbers.get(key).copied().unwrap_or_default()
    }

    pub fn flag(&self, key: &str) -> Option<bool> {
        self.flags.get(key).copied()
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        self.texts.get(key).map(String::as_str)
    }

    pub fn list(&self, key: &str) -> Option<&[i64]> {
        self.lists.get(key).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_map_to_their_kinds_and_a_newer_one_to_unknown() {
        assert_eq!(
            GalleryKind::from_name("GALLERY_TYPE_GENERAL"),
            GalleryKind::General
        );
        assert_eq!(
            GalleryKind::from_name("GALLERY_TYPE_LUMINANCE_STONE_CHALLENGE"),
            GalleryKind::LuminanceStoneChallenge
        );
        assert_eq!(
            GalleryKind::from_name("GALLERY_TYPE_NEXT"),
            GalleryKind::Unknown
        );
    }
}
