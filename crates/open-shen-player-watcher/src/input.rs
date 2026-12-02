//! The facts that move server watchers, built from `PlayerEvent` here and by the game's routes.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::dungeon_records::{FirstPass, RunMode, WeeklyBossRules};
use open_shen_player_core::equip::{EquipChange, EquipSlot};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{Reliquary, Weapon};
use open_shen_player_core::team::facts::FieldAvatars;
use open_shen_proto::game::ActionReasonType;
use open_shen_types::{
    AvatarId, ConfigId, DungeonId, GadgetId, GroupId, Guid, ItemCount, ItemId, MainQuestId,
    MonsterId, PointId, QuestId, SceneId, UnixMillis,
};

use crate::api::{Step, apply};
use crate::global;
use crate::state::{WatcherIndex, WatcherState, Watchers};
use crate::stats::{Activity, Record};
use crate::table::{Cx, HANDLERS, TriggerMode, cur_element, non_main_element, worn_relics};

#[derive(Clone, Debug, PartialEq)]
pub enum WatcherEvent {
    QuestFinished {
        quest_id: QuestId,
    },
    ParentQuestFinished {
        main_id: MainQuestId,
    },
    ItemsObtained {
        items: Vec<ItemCount>,
    },
    ItemsLost {
        items: Vec<ItemCount>,
    },
    ItemUsed {
        item_id: ItemId,
        count: u32,
    },
    /// Official `UseElementEnergyItemEvent`.
    ElementEnergyItemUsed,
    LevelUp {
        old: u32,
        new: u32,
    },
    AvatarLevelUp {
        old: u32,
        new: u32,
    },
    /// Official `AvatarPromoteEvent`; `element` is the energy skill's, `None` for the main character.
    AvatarPromoted {
        old: u32,
        new: u32,
        element: Option<u32>,
    },
    /// Official `ObtainAvatarEvent`, with what `getAvatarFilterParam` reads off the new avatar.
    AvatarObtained {
        avatar_id: AvatarId,
        weapon_type: u32,
        element: u32,
    },
    /// Official `ElementTypeChangeEvent`: the new element's code.
    ElementTypeChanged {
        element: u32,
    },
    /// Official `AvatarExpeditionStartEvent`.
    ExpeditionStarted,
    /// Official `AvatarExpeditionFinishEvent`; `city_id` is the expedition row's, 0 without one.
    ExpeditionFinished {
        city_id: u32,
    },
    /// Official `AvatarSkillOrProudSkillLevelupEvent`.
    SkillUpgraded,
    /// Official `FetterLevelUpdateEvent`.
    FetterLevelUpdated,
    /// Official `KillMonsterEvent`, raised for the killer only.
    MonsterKilled {
        group_id: GroupId,
        config_id: ConfigId,
    },
    /// Official `KilledByCertainMonsterEvent`: the killer's describe id, not its monster id.
    AvatarKilled {
        describe_id: u32,
    },
    /// Official `MonsterBeKilledByHateListEvent`, raised for each player on the hate list.
    BossKilledByHate {
        monster_id: MonsterId,
    },
    SceneEntered {
        scene: SceneClass,
    },
    /// Official `UnlockTransPointEvent`, raised once per fresh unlock.
    PointUnlocked {
        scene_id: SceneId,
        point_id: PointId,
    },
    /// Official `GalleryTimeUpEvent`, raised for the gallery's players in its scene.
    GalleryTimeUp {
        gallery_id: u32,
    },
    /// Official `ScenePlayBattleSettleEvent`, to each world player; `values` its battle uid values.
    ScenePlayBattleSettled {
        play_id: u32,
        play_type: u32,
        is_win: bool,
        values: BTreeMap<String, i64>,
    },
    /// Official `ScenePlayBattleSettleResultEvent`, to each world player of a won battle.
    ScenePlayBattleSettleResult {
        is_win: bool,
        score: u32,
        battle_world_level: u32,
        finished_watchers: BTreeSet<u32>,
    },
    /// Official `MpPlayBattleSettleEvent`, to each world player; `score` the player's own.
    MpPlayBattleSettled {
        play_type: u32,
        is_win: bool,
        score: u32,
        team_score: u32,
        battle_world_level: u32,
    },
    /// Official `CrucibleMaxElementScore`, to the battle's top element scorer.
    CrucibleMaxScore,
    /// Official `CrucibleSubmitMaxBall`, to the player who submitted the most balls.
    CrucibleMaxBall,
    /// Official `CrucibleSubmitBall`: `num` balls of one element type, `ElementType`'s code.
    CrucibleBallSubmitted {
        element_type: u32,
        num: u32,
    },
    /// Official `UnlockAreaEvent` plus the scene, which only the 7.2 kinds read.
    AreaUnlocked {
        scene_id: SceneId,
        area_id: u32,
    },
    /// Official `WeaponLevelupEvent`.
    WeaponUpgraded {
        weapon_id: ItemId,
        old: u32,
        new: u32,
    },
    WeaponPromoted {
        old: u32,
        new: u32,
    },
    /// Official `WeaponAwakenEvent`: `refinement` is the 0-based awaken level.
    WeaponRefined {
        weapon_id: ItemId,
        refinement: u32,
    },
    /// Official `WearOrTakeOffEquipEvent` for a formal avatar's artifact; `relics` are worn after.
    RelicChanged {
        item_id: ItemId,
        change: EquipChange,
        relics: Vec<ItemId>,
    },
    /// Official `ReliquaryLevelupEvent`; levels start at 1, shown as +0.
    RelicUpgraded {
        rank: u32,
        old: u32,
        new: u32,
    },
    ChallengeSucceeded(ChallengeSuccess),
    /// Official `ChestOpenEvent`; `area_id` is the chest's group script entry's, 0 outside one.
    ChestOpened {
        scene_id: SceneId,
        gadget_id: GadgetId,
        area_id: u32,
        /// The block's area for the chest's group, official `deprecated_group_area_id`.
        group_area_id: u32,
    },
    /// Official `InteractConsumeGadgetEvent`; `area_id` is the gadget's script entry's, else 0.
    GadgetInteractConsumed {
        gadget_id: GadgetId,
        area_id: u32,
        interact_id: u32,
    },
    /// Official `GadgetInteractableEvent`: a script turned the gadget interactable.
    GadgetInteractable {
        gadget_id: GadgetId,
    },
    /// Official `KillGadgetsBySpecificSkillEvent`: the killing change carried this ability.
    GadgetKilledByAbility {
        ability: String,
        gadget_id: GadgetId,
        group_id: GroupId,
    },
    /// Official `TakeGeneralRewardEvent`, to the taker once the reward is paid.
    GeneralRewardTaken {
        gadget_id: GadgetId,
    },
    /// Official `GroupVariableSetValueToEvent`: every script set, changed or not, to the owner.
    GroupVariableSet {
        group_id: GroupId,
        name: String,
        value: i64,
    },
    /// Official `WorldGatherEvent`, raised for the scene's own player.
    WorldGathered {
        group_id: GroupId,
        point_type: u32,
    },
    /// Official `PlatformStartMoveEvent`: a `StartPlatform` call, for the scene's own player.
    PlatformStarted {
        gadget_id: GadgetId,
    },
    /// Official `CompleteTalkEvent`.
    TalkCompleted,
    /// Official `EnterClimateAreaEvent`: the area's climate type changed to this nonzero one.
    ClimateAreaEntered {
        climate_type: u32,
    },
    /// Official `EnvAnimalEvent`: a caught env animal's gadget or monster id.
    EnvAnimalCaught {
        animal_id: u32,
    },
    /// Official `CaptureSuccEvent`; `match_tags` are the widget's tags the monster also has.
    AnimalCaptured {
        material_id: ItemId,
        monster_id: MonsterId,
        describe_id: Option<u32>,
        match_tags: BTreeSet<u32>,
    },
    /// Official `EnterVehicleEvent`; `vehicle_type` is resources' `VehicleType::code`.
    VehicleEntered {
        vehicle_type: u32,
    },
    /// Official `ExitVehicleEvent`.
    VehicleExited {
        vehicle_type: u32,
        seated_s: u32,
    },
    /// Official `VehicleFriendsEvent`: two players each boarded a vehicle the other owns.
    VehicleFriends {
        vehicle_type: u32,
    },
    /// Official `VehicleDashEvent`: the rider's avatar or vehicle left a skiff dash held `dash_s`.
    VehicleDashed {
        vehicle_type: u32,
        dash_s: u32,
    },
    /// Official `VehicleKilledEvent`, to the vehicle's owner; `by_monster` is its attacker type 2.
    VehicleKilled {
        vehicle_type: u32,
        by_monster: bool,
    },
    /// Official `GroupMarkPlayerActionEvent`; `area_id` is the group's, 0 without one.
    GroupActionMarked {
        area_id: u32,
        params: [u32; 3],
    },
    /// Official `FinishDungeonEvent`; a `Multi` run is also official `MpDungeonSucceedEvent`.
    DungeonFinished {
        dungeon_id: DungeonId,
        first_pass: FirstPass,
        mode: RunMode,
    },
    /// Official `DoneDungeonWithSameElementAvatarsEvent`: the most team avatars of one element.
    DungeonTeamDone {
        most_of_one_element: u32,
    },
    /// Official `DungeonEntryChangeToBeExploredEvent`: the entrance's scene point.
    DungeonEntryToBeExplored {
        point_id: PointId,
    },
    /// Official `TeleportWithCertainPortalEvent`: a transfer to a scene point started.
    PointJumped {
        scene_id: SceneId,
        point_id: PointId,
    },
    /// Official `DailyTaskRewardEvent`.
    DailyTaskFinished,
    /// Official `RandTaskFinishEvent`, to each player a finished random task paid.
    RandTaskFinished,
    /// Official `RoundMonsterDieEvent`; `mode` is the world's, `Multi` in co-op.
    MonsterDied {
        monster_id: MonsterId,
        mode: RunMode,
        /// The group script entry's area, `None` for a monster outside a group.
        area_id: Option<u32>,
        describe_id: u32,
    },
    /// Official `MpAreaGatherTimesEvent`: a gather in another player's world or scene.
    MpAreaGathered {
        area_id: u32,
    },
    /// Official `MpKillMonsterNumEvent`, raised only for a monster several players fought.
    MpMonsterKilled {
        describe_id: u32,
        monster_id: MonsterId,
    },
    /// Official `KillMonstersWithoutVehicleEvent`, to each hater riding no vehicle.
    KilledWithoutVehicle {
        group_id: GroupId,
        monster_id: MonsterId,
    },
    /// Official `WeeklyBossKillEvent`.
    WeeklyBossKilled(WeeklyBoss),
    /// Official `BossChestTakeEvent`, once per open-world boss chest take.
    BossChestTaken,
    /// Official `PlayerLoginEvent`; `last` is 0 before the first login.
    LoggedIn {
        last: UnixMillis,
        now: UnixMillis,
    },
    /// Official `PlayerWorldLevelLimitUpEvent`.
    WorldLevelLimitChanged {
        old: u32,
        new: u32,
    },
    /// Official `TimeIntervalFlyEvent` and its dash, climb and hurt siblings.
    Interval(Activity),
    /// Official `TimeIntervalAbilityStateEvent`: the 3.4 state bits added to an avatar.
    IntervalAbilityStates {
        codes: Vec<u32>,
    },
    /// Official `TimeIntervalHurtByAbilityEvent`, once per ability name kept in the interval.
    IntervalHurtByAbility(&'static str),
    /// Official `AbilityStatePassTimeEvent`: a 3.4 state bit a monster held that long.
    AbilityStatePassed {
        state: u32,
        pass_time_ms: u64,
    },
    /// Official `KilledBySpecificAbilityEvent`: the ability behind the avatar's death.
    KilledByAbility {
        ability: String,
    },
    /// Official `RecordMaxDashTimeUpdateEvent` and its fly siblings.
    RecordRaised(Record),
    /// Official `ShieldSourceNumUpdateEvent`: the shield abilities one avatar holds after an add.
    ShieldSourceNumUpdated {
        source_num: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeeklyBoss {
    /// A weekly boss domain run, official `is_dungeon`.
    Dungeon,
    /// A monster's death, for each player on its hate list.
    World {
        group_id: GroupId,
        config_id: ConfigId,
    },
}

/// Official `DungeonChallengeSuccessEvent` and a successful `ChallengeFinishEvent` in one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChallengeSuccess {
    /// The dungeon of the challenge's scene, `None` outside a dungeon.
    pub dungeon_id: Option<DungeonId>,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub challenge_id: u32,
    pub index: u32,
    pub duration_s: u32,
    pub left_time_s: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneClass {
    Dungeon,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventKind {
    QuestFinished,
    ParentQuestFinished,
    ItemsObtained,
    ItemsLost,
    ItemUsed,
    ElementEnergyItemUsed,
    LevelUp,
    AvatarLevelUp,
    AvatarPromoted,
    AvatarObtained,
    ElementTypeChanged,
    ExpeditionStarted,
    ExpeditionFinished,
    SkillUpgraded,
    FetterLevelUpdated,
    MonsterKilled,
    AvatarKilled,
    BossKilledByHate,
    SceneEntered,
    PointUnlocked,
    GalleryTimeUp,
    ScenePlayBattleSettled,
    ScenePlayBattleSettleResult,
    MpPlayBattleSettled,
    CrucibleMaxScore,
    CrucibleMaxBall,
    CrucibleBallSubmitted,
    AreaUnlocked,
    WeaponUpgraded,
    WeaponPromoted,
    WeaponRefined,
    RelicChanged,
    RelicUpgraded,
    ChallengeSucceeded,
    ChestOpened,
    GadgetInteractConsumed,
    GadgetInteractable,
    GadgetKilledByAbility,
    GeneralRewardTaken,
    GroupVariableSet,
    WorldGathered,
    PlatformStarted,
    TalkCompleted,
    ClimateAreaEntered,
    EnvAnimalCaught,
    AnimalCaptured,
    VehicleEntered,
    VehicleExited,
    VehicleFriends,
    VehicleDashed,
    VehicleKilled,
    GroupActionMarked,
    DungeonFinished,
    DungeonTeamDone,
    DungeonEntryToBeExplored,
    PointJumped,
    DailyTaskFinished,
    RandTaskFinished,
    MonsterDied,
    MpAreaGathered,
    MpMonsterKilled,
    KilledWithoutVehicle,
    WeeklyBossKilled,
    BossChestTaken,
    LoggedIn,
    WorldLevelLimitChanged,
    Interval,
    IntervalAbilityStates,
    IntervalHurtByAbility,
    AbilityStatePassed,
    KilledByAbility,
    RecordRaised,
    ShieldSourceNumUpdated,
}

impl WatcherEvent {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::QuestFinished { .. } => EventKind::QuestFinished,
            Self::ParentQuestFinished { .. } => EventKind::ParentQuestFinished,
            Self::ItemsObtained { .. } => EventKind::ItemsObtained,
            Self::ItemsLost { .. } => EventKind::ItemsLost,
            Self::ItemUsed { .. } => EventKind::ItemUsed,
            Self::ElementEnergyItemUsed => EventKind::ElementEnergyItemUsed,
            Self::LevelUp { .. } => EventKind::LevelUp,
            Self::AvatarLevelUp { .. } => EventKind::AvatarLevelUp,
            Self::AvatarPromoted { .. } => EventKind::AvatarPromoted,
            Self::AvatarObtained { .. } => EventKind::AvatarObtained,
            Self::ElementTypeChanged { .. } => EventKind::ElementTypeChanged,
            Self::ExpeditionStarted => EventKind::ExpeditionStarted,
            Self::ExpeditionFinished { .. } => EventKind::ExpeditionFinished,
            Self::SkillUpgraded => EventKind::SkillUpgraded,
            Self::FetterLevelUpdated => EventKind::FetterLevelUpdated,
            Self::MonsterKilled { .. } => EventKind::MonsterKilled,
            Self::AvatarKilled { .. } => EventKind::AvatarKilled,
            Self::BossKilledByHate { .. } => EventKind::BossKilledByHate,
            Self::SceneEntered { .. } => EventKind::SceneEntered,
            Self::PointUnlocked { .. } => EventKind::PointUnlocked,
            Self::GalleryTimeUp { .. } => EventKind::GalleryTimeUp,
            Self::ScenePlayBattleSettled { .. } => EventKind::ScenePlayBattleSettled,
            Self::ScenePlayBattleSettleResult { .. } => EventKind::ScenePlayBattleSettleResult,
            Self::MpPlayBattleSettled { .. } => EventKind::MpPlayBattleSettled,
            Self::CrucibleMaxScore => EventKind::CrucibleMaxScore,
            Self::CrucibleMaxBall => EventKind::CrucibleMaxBall,
            Self::CrucibleBallSubmitted { .. } => EventKind::CrucibleBallSubmitted,
            Self::AreaUnlocked { .. } => EventKind::AreaUnlocked,
            Self::WeaponUpgraded { .. } => EventKind::WeaponUpgraded,
            Self::WeaponPromoted { .. } => EventKind::WeaponPromoted,
            Self::WeaponRefined { .. } => EventKind::WeaponRefined,
            Self::RelicChanged { .. } => EventKind::RelicChanged,
            Self::RelicUpgraded { .. } => EventKind::RelicUpgraded,
            Self::ChallengeSucceeded(_) => EventKind::ChallengeSucceeded,
            Self::ChestOpened { .. } => EventKind::ChestOpened,
            Self::GadgetInteractConsumed { .. } => EventKind::GadgetInteractConsumed,
            Self::GadgetInteractable { .. } => EventKind::GadgetInteractable,
            Self::GadgetKilledByAbility { .. } => EventKind::GadgetKilledByAbility,
            Self::GeneralRewardTaken { .. } => EventKind::GeneralRewardTaken,
            Self::GroupVariableSet { .. } => EventKind::GroupVariableSet,
            Self::WorldGathered { .. } => EventKind::WorldGathered,
            Self::PlatformStarted { .. } => EventKind::PlatformStarted,
            Self::TalkCompleted => EventKind::TalkCompleted,
            Self::ClimateAreaEntered { .. } => EventKind::ClimateAreaEntered,
            Self::EnvAnimalCaught { .. } => EventKind::EnvAnimalCaught,
            Self::AnimalCaptured { .. } => EventKind::AnimalCaptured,
            Self::VehicleEntered { .. } => EventKind::VehicleEntered,
            Self::VehicleExited { .. } => EventKind::VehicleExited,
            Self::VehicleFriends { .. } => EventKind::VehicleFriends,
            Self::VehicleDashed { .. } => EventKind::VehicleDashed,
            Self::VehicleKilled { .. } => EventKind::VehicleKilled,
            Self::GroupActionMarked { .. } => EventKind::GroupActionMarked,
            Self::DungeonFinished { .. } => EventKind::DungeonFinished,
            Self::DungeonTeamDone { .. } => EventKind::DungeonTeamDone,
            Self::DungeonEntryToBeExplored { .. } => EventKind::DungeonEntryToBeExplored,
            Self::PointJumped { .. } => EventKind::PointJumped,
            Self::DailyTaskFinished => EventKind::DailyTaskFinished,
            Self::RandTaskFinished => EventKind::RandTaskFinished,
            Self::MonsterDied { .. } => EventKind::MonsterDied,
            Self::MpAreaGathered { .. } => EventKind::MpAreaGathered,
            Self::MpMonsterKilled { .. } => EventKind::MpMonsterKilled,
            Self::KilledWithoutVehicle { .. } => EventKind::KilledWithoutVehicle,
            Self::WeeklyBossKilled(_) => EventKind::WeeklyBossKilled,
            Self::BossChestTaken => EventKind::BossChestTaken,
            Self::LoggedIn { .. } => EventKind::LoggedIn,
            Self::WorldLevelLimitChanged { .. } => EventKind::WorldLevelLimitChanged,
            Self::Interval(_) => EventKind::Interval,
            Self::IntervalAbilityStates { .. } => EventKind::IntervalAbilityStates,
            Self::IntervalHurtByAbility(_) => EventKind::IntervalHurtByAbility,
            Self::AbilityStatePassed { .. } => EventKind::AbilityStatePassed,
            Self::KilledByAbility { .. } => EventKind::KilledByAbility,
            Self::RecordRaised(_) => EventKind::RecordRaised,
            Self::ShieldSourceNumUpdated { .. } => EventKind::ShieldSourceNumUpdated,
        }
    }
}

/// Official `onBaseEvent`: every live watcher listening to the event steps, finished or not.
pub fn feed(world: &mut World, player: Entity, event: &WatcherEvent) {
    if let WatcherEvent::QuestFinished { quest_id } = event {
        global::on_quest_finished(world, player, *quest_id);
    }
    count(world, player, event);

    let steps = steps(world, player, event);
    for (id, step) in steps {
        apply(world, player, id, step);
    }
}

fn steps(world: &World, player: Entity, event: &WatcherEvent) -> Vec<(crate::WatcherId, Step)> {
    let (Some(watchers), Some(index)) = (
        world.get::<Watchers>(player),
        world.get::<WatcherIndex>(player),
    ) else {
        return Vec::new();
    };
    let kind = event.kind();
    let mut steps = Vec::new();
    for handler in HANDLERS {
        let TriggerMode::Server { on, step, .. } = handler.mode else {
            continue;
        };
        if on != kind {
            continue;
        }
        for id in index.ids(handler.kind) {
            let Some(state) = watchers.active.get(&id) else {
                continue;
            };
            if missed_login(event, state) {
                continue;
            }
            let cx = Cx {
                world,
                player,
                cur: state.cur,
                vars: &state.vars,
            };
            if let Some(found) = step(&cx, &state.config, event) {
                steps.push((id, found));
            }
        }
    }
    steps
}

/// Official raises `PlayerLoginEvent` before later comps' logins add watchers, so those miss it.
fn missed_login(event: &WatcherEvent, state: &WatcherState) -> bool {
    let WatcherEvent::LoggedIn { now, .. } = *event else {
        return false;
    };
    state.added_at.is_some_and(|added_at| added_at >= now)
}

/// Official fire sites skip forge returns and costs and furniture make; so does this.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let Some(input) = translate(world, &event.kind) else {
        return;
    };
    feed(world, event.player, &input);
    if matches!(input, WatcherEvent::DungeonFinished { .. }) {
        let team = dungeon_team_done(world, event.player);
        feed(world, event.player, &team);
    }
    if is_weekly_boss_run(world, &input) {
        feed(
            world,
            event.player,
            &WatcherEvent::WeeklyBossKilled(WeeklyBoss::Dungeon),
        );
    }
}

/// Official `countPlayerAvatarsByElementType` over the player's own field avatars.
fn dungeon_team_done(world: &World, player: Entity) -> WatcherEvent {
    let mut elements: BTreeMap<u32, u32> = BTreeMap::new();
    let field = world.get_resource::<FieldAvatars>();
    for avatar in field.iter().flat_map(|field| field.0.iter()) {
        if owner_of(world, *avatar).map(|(owner, _)| owner) == Some(player) {
            *elements.entry(cur_element(world, *avatar)).or_default() += 1;
        }
    }

    WatcherEvent::DungeonTeamDone {
        most_of_one_element: elements.into_values().max().unwrap_or(0),
    }
}

/// Official `onDungeonSucceed` raises `WeeklyBossKillEvent` for a weekly boss domain.
fn is_weekly_boss_run(world: &World, input: &WatcherEvent) -> bool {
    let WatcherEvent::DungeonFinished { dungeon_id, .. } = *input else {
        return false;
    };
    let rules = WeeklyBossRules::from_pack(&world.resource::<GameData>().0);
    rules.dungeons.contains(&dungeon_id)
}

/// Official `PlayerItemComp` and `GadgetInteractComp` count before their events reach watchers.
fn count(world: &mut World, player: Entity, input: &WatcherEvent) {
    let Some(mut watchers) = world.get_mut::<Watchers>(player) else {
        return;
    };
    let counters = &mut watchers.counters;
    match *input {
        WatcherEvent::WeaponUpgraded { old, new, .. } => counters.add_weapon_levels(old, new),
        WatcherEvent::WeaponPromoted { old, new } => counters.add_weapon_promote_levels(old, new),
        WatcherEvent::RelicUpgraded { rank, old, new } => counters.add_relic_levels(rank, old, new),
        WatcherEvent::GadgetInteractConsumed { gadget_id, .. } => {
            counters.add_gadget_interact(gadget_id.0)
        }
        _ => {}
    }
}

pub(crate) fn translate(world: &World, kind: &PlayerEventKind) -> Option<WatcherEvent> {
    Some(match kind {
        PlayerEventKind::ItemsObtained { items, reason } => {
            if matches!(
                *reason,
                ActionReasonType::FORGE_RETURN | ActionReasonType::FURNITURE_MAKE_CANCEL
            ) {
                return None;
            }
            let items = items
                .iter()
                .map(|item| ItemCount {
                    item: item.item_id,
                    count: item.count,
                })
                .collect();
            WatcherEvent::ItemsObtained { items }
        }
        PlayerEventKind::ItemsLost { items, reason } => {
            if matches!(
                *reason,
                ActionReasonType::FORGE_COST | ActionReasonType::FURNITURE_MAKE_START
            ) {
                return None;
            }
            WatcherEvent::ItemsLost {
                items: items.clone(),
            }
        }
        PlayerEventKind::ItemUsed { item, count } => WatcherEvent::ItemUsed {
            item_id: *item,
            count: *count,
        },
        PlayerEventKind::LevelUp { old, new } => WatcherEvent::LevelUp {
            old: *old,
            new: *new,
        },
        PlayerEventKind::LoggedIn { last, now } => WatcherEvent::LoggedIn {
            last: *last,
            now: *now,
        },
        PlayerEventKind::PropChanged {
            prop: PlayerProp::WorldLevelLimit,
            old,
            new,
        } => WatcherEvent::WorldLevelLimitChanged {
            old: u32::try_from(*old).unwrap_or(0),
            new: u32::try_from(*new).unwrap_or(0),
        },
        PlayerEventKind::AvatarLevelUp {
            old_level,
            new_level,
            ..
        } => WatcherEvent::AvatarLevelUp {
            old: *old_level,
            new: *new_level,
        },
        // Promotion only ever moves one level, so the level before is one below.
        PlayerEventKind::AvatarPromoted {
            guid,
            promote_level,
        } => WatcherEvent::AvatarPromoted {
            old: promote_level.saturating_sub(1),
            new: *promote_level,
            element: promoted_element(world, *guid),
        },
        PlayerEventKind::AvatarObtained {
            guid, avatar_id, ..
        } => obtained_avatar(world, *guid, *avatar_id),
        PlayerEventKind::ElementChanged { new, .. } => WatcherEvent::ElementTypeChanged {
            element: new.code(),
        },
        PlayerEventKind::ExpeditionStarted { .. } => WatcherEvent::ExpeditionStarted,
        PlayerEventKind::ExpeditionFinished { expedition_id, .. } => {
            WatcherEvent::ExpeditionFinished {
                city_id: expedition_city(world, *expedition_id),
            }
        }
        PlayerEventKind::SkillUpgraded { .. } => WatcherEvent::SkillUpgraded,
        PlayerEventKind::FetterLevelUp { .. } => WatcherEvent::FetterLevelUpdated,
        PlayerEventKind::PointUnlocked { scene_id, point_id } => WatcherEvent::PointUnlocked {
            scene_id: *scene_id,
            point_id: *point_id,
        },
        PlayerEventKind::AreaUnlocked { scene_id, area_id } => WatcherEvent::AreaUnlocked {
            scene_id: *scene_id,
            area_id: *area_id,
        },
        PlayerEventKind::WeaponUpgraded {
            guid,
            old_level,
            new_level,
        } => WatcherEvent::WeaponUpgraded {
            weapon_id: weapon_id(world, *guid)?,
            old: *old_level,
            new: *new_level,
        },
        // Promotion only ever moves one level, so the level before is one below.
        PlayerEventKind::WeaponPromoted { promote_level, .. } => WatcherEvent::WeaponPromoted {
            old: promote_level.saturating_sub(1),
            new: *promote_level,
        },
        PlayerEventKind::WeaponRefined { guid, refinement } => WatcherEvent::WeaponRefined {
            weapon_id: weapon_id(world, *guid)?,
            refinement: *refinement,
        },
        PlayerEventKind::RelicUpgraded {
            guid,
            old_level,
            new_level,
        } => WatcherEvent::RelicUpgraded {
            rank: relic_rank(world, *guid)?,
            old: *old_level,
            new: *new_level,
        },
        PlayerEventKind::DungeonFinished {
            dungeon_id,
            first_pass,
            mode,
        } => WatcherEvent::DungeonFinished {
            dungeon_id: *dungeon_id,
            first_pass: *first_pass,
            mode: *mode,
        },
        PlayerEventKind::BossChestTaken => WatcherEvent::BossChestTaken,
        PlayerEventKind::EquipChanged {
            avatar,
            slot,
            item,
            change,
        } => relic_changed(world, *avatar, *slot, *item, *change)?,
        _ => return None,
    })
}

/// Weapons and trial avatars are dropped: both artifact watchers ignore them.
fn relic_changed(
    world: &World,
    avatar_guid: Guid,
    slot: EquipSlot,
    item_id: ItemId,
    change: EquipChange,
) -> Option<WatcherEvent> {
    let index = slot.relic_index()?;
    let entity = world.get_resource::<GuidIndex>()?.get(avatar_guid)?;
    let (owner, _) = owner_of(world, entity)?;
    let avatar_id = world.get::<Avatar>(entity)?.avatar_id;
    if avatar::by_id(world, owner, avatar_id) != Some(entity) {
        return None;
    }

    let mut equipment = world.get::<Equipment>(entity).copied().unwrap_or_default();
    equipment.relics[index] = None;
    let mut relics = worn_relics(world, &equipment);
    if change == EquipChange::Worn {
        relics.push(item_id);
    }

    Some(WatcherEvent::RelicChanged {
        item_id,
        change,
        relics,
    })
}

fn promoted_element(world: &World, guid: Guid) -> Option<u32> {
    let entity = world.get_resource::<GuidIndex>()?.get(guid)?;
    non_main_element(world, entity)
}

/// Official reads 0 for an avatar it cannot find or a row it lacks.
fn obtained_avatar(world: &World, guid: Guid, avatar_id: AvatarId) -> WatcherEvent {
    let data = world.resource::<GameData>().0.clone();
    let row = data.avatar().avatars.get(avatar_id);
    let entity = world
        .get_resource::<GuidIndex>()
        .and_then(|index| index.get(guid));
    WatcherEvent::AvatarObtained {
        avatar_id,
        weapon_type: row.map_or(0, |row| row.weapon_type.code()),
        element: entity.map_or(0, |entity| cur_element(world, entity)),
    }
}

/// Official reads the row's `city_id` into a 0, so an unknown expedition counts as city 0.
fn expedition_city(world: &World, expedition_id: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().expeditions.get(expedition_id);
    row.map_or(0, |row| row.city_id)
}

fn weapon_id(world: &World, guid: Guid) -> Option<ItemId> {
    let entity = world.get_resource::<GuidIndex>()?.get(guid)?;
    Some(world.get::<Weapon>(entity)?.item_id)
}

fn relic_rank(world: &World, guid: Guid) -> Option<u32> {
    let entity = world.get_resource::<GuidIndex>()?.get(guid)?;
    let item_id = world.get::<Reliquary>(entity)?.item_id;
    let data = &world.resource::<GameData>().0;
    Some(data.item().reliquaries.get(item_id)?.rank_level)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::ObtainedItem;
    use open_shen_types::ElementType;

    use super::*;

    fn obtained(reason: ActionReasonType) -> PlayerEventKind {
        PlayerEventKind::ItemsObtained {
            items: vec![ObtainedItem {
                item_id: ItemId(101),
                count: 3,
                guid: None,
                new: false,
                by_overflow_transform: false,
            }],
            reason,
        }
    }

    #[test]
    fn an_obtain_becomes_item_counts() {
        let input = translate(&World::new(), &obtained(ActionReasonType::GATHER));

        assert_eq!(
            input,
            Some(WatcherEvent::ItemsObtained {
                items: vec![ItemCount {
                    item: ItemId(101),
                    count: 3
                }]
            })
        );
    }

    #[test]
    fn a_forge_return_never_reaches_the_watchers() {
        assert_eq!(
            translate(&World::new(), &obtained(ActionReasonType::FORGE_RETURN)),
            None
        );
    }

    #[test]
    fn a_promotion_reads_as_one_level_up() {
        let promoted = PlayerEventKind::AvatarPromoted {
            guid: open_shen_types::Guid(1),
            promote_level: 2,
        };

        assert_eq!(
            translate(&World::new(), &promoted),
            Some(WatcherEvent::AvatarPromoted {
                old: 1,
                new: 2,
                element: None
            })
        );
    }

    #[test]
    fn an_element_change_reads_as_the_new_element_s_code() {
        let changed = PlayerEventKind::ElementChanged {
            guid: open_shen_types::Guid(1),
            old: ElementType::None,
            new: ElementType::Wind,
        };

        assert_eq!(
            translate(&World::new(), &changed),
            Some(WatcherEvent::ElementTypeChanged { element: 7 })
        );
    }

    #[test]
    fn an_expedition_without_a_row_finishes_in_city_0() {
        let mut world = World::new();
        world.insert_resource(GameData(std::sync::Arc::new(crate::testing::test_pack())));
        let finished = PlayerEventKind::ExpeditionFinished {
            guid: open_shen_types::Guid(1),
            expedition_id: 9_999_999,
        };

        assert_eq!(
            translate(&world, &finished),
            Some(WatcherEvent::ExpeditionFinished { city_id: 0 })
        );
    }
}
