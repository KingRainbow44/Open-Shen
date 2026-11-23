//! Fish pools and their fish, official `FishPoolComp` and `MonsterFishComp`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, MonsterScript, ScriptEvent};
use open_shen_proto::game::{
    ExitFishingRsp, FishAttractNotify, FishBaitGoneNotify, FishBattleEndRsp, FishBattleResult,
    FishChosenNotify, FishEscapeNotify, FishEscapeReason, FishPoolDataNotify, FishPoolInfo,
    MonsterBornType, SceneEntityInfo, SceneFishInfo, VisionType, scene_entity_info,
    scene_gadget_info, scene_monster_info,
};
use open_shen_resources::{
    ConstValues, FishBaitFeature, FishPoolRow, FishRow, FishStockRow, FishStockType, ResourcePack,
    Table,
};
use open_shen_types::{
    ConfigId, EntityId, ItemId, MonsterId, Retcode, TimeZone, Uid, UnixMillis, Vec3,
};
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_combat::{CreatureHurt, InCombat};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::load::RefreshZone;
use open_shen_world_scene::aoi::GroupVisionType;
use open_shen_world_scene::authority::force_authority;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::peer_of;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::time::{MINUTES_PER_DAY, game_minutes};
use tracing::{debug, warn};

use crate::gadget::{Gadget, MISS, now_s};
use crate::monster::{MonsterSpawn, spawn_monster};
use crate::state::set_state;

const TICK_EVERY: Duration = Duration::from_secs(1);
const REFRESH_EVERY_S: u32 = 5;
const CHOOSE_TIMEOUT_S: u32 = 60;
/// Official `getTimeOffsetSec`: the daily count turns at 4 am, the server's daily reset.
const DAY_START_MS: i64 = 4 * 3_600_000;
/// Official `isGameDayHour`; every other hour is a night hour.
const DAY_HOURS: std::ops::RangeInclusive<u32> = 6..=17;
/// Agent: official `MonsterParam`'s level is not in the sources.
const FISH_LEVEL: u32 = 1;
const STATE_DISPERSED: u32 = 201;
const STATE_EMPTY: u32 = 202;
const STATE_FURNITURE_FISH: u32 = 203;
const FISHING: &str = "CONST_VALUE_FISHING";

/// `CONST_VALUE_FISHING`; agent slot order, 3.4's getters are not in the sources.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct FishingRules {
    pub shock_s: u32,
    pub disperse_s: u32,
    pub max_distance: f32,
    pub check_max_distance: f32,
    pub battle_min_s: u32,
}

impl Default for FishingRules {
    /// The 7.2 row, `["10","10","30","50","1",""]`.
    fn default() -> Self {
        Self {
            shock_s: 10,
            disperse_s: 10,
            max_distance: 30.0,
            check_max_distance: 50.0,
            battle_min_s: 1,
        }
    }
}

impl FishingRules {
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        let slot = |slot| values.u32_at(FISHING, slot);

        Some(Self {
            shock_s: slot(0)?,
            disperse_s: slot(1)?,
            max_distance: slot(2)? as f32,
            check_max_distance: slot(3)? as f32,
            battle_min_s: slot(4)?,
        })
    }
}

/// Official `FishState`, ordered as official compares it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum FishState {
    #[default]
    None,
    Cast,
    Choose,
    Bite,
    Qte,
    End,
}

/// Official `FishStock`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FishStock {
    pub gen_num: u32,
    /// 0 is unlimited.
    pub max_num: u32,
}

impl FishStock {
    /// Official `getLeftNum`.
    fn left(self, wanted: u32) -> u32 {
        if self.max_num == 0 {
            return wanted;
        }
        wanted.min(self.max_num.saturating_sub(self.gen_num))
    }

    fn spent(self) -> bool {
        self.max_num != 0 && self.gen_num >= self.max_num
    }
}

/// The saved half of a pool, official `GadgetFishPoolBin`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct FishPoolSave {
    pub stocks: BTreeMap<FishStockType, FishStock>,
    pub today: u32,
    pub today_refreshed_s: u32,
    /// Fish id to fish owed, official `cached_fish_map`.
    pub cached: BTreeMap<u32, u32>,
}

impl FishPoolSave {
    /// Official `isFishPoolEmpty`.
    fn is_empty(&self) -> bool {
        self.cached.is_empty() && self.stocks.values().all(|stock| stock.spent())
    }
}

/// A saved part waiting for its pool's spawn, taken by `attach`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedFishPool(pub FishPoolSave);

/// On a `FishPool` gadget whose script entry carries `fishing_id`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct FishPool {
    pub pool_id: u32,
    pub areas: Vec<u32>,
    last_refresh_s: u32,
    last_disperse_s: u32,
    fish: BTreeSet<Entity>,
    anglers: BTreeMap<Uid, Angler>,
}

/// On each fish monster, official `MonsterFishComp`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fish {
    pub fish_id: u32,
    pub pool: Entity,
    pub last_shock_s: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct Angler {
    state: FishState,
    changed_s: u32,
    started: bool,
    rod: Option<EntityId>,
    bladder: Option<EntityId>,
    cast_pos: Vec3,
    bait: ItemId,
    fish: Option<Entity>,
}

impl Angler {
    fn new(now: u32) -> Self {
        Self {
            state: FishState::None,
            changed_s: now,
            started: false,
            rod: None,
            bladder: None,
            cast_pos: Vec3::ZERO,
            bait: ItemId(0),
            fish: None,
        }
    }

    fn set_state(&mut self, state: FishState, now: u32) {
        self.state = state;
        self.changed_s = now;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// Already angling at this pool, official's early 0.
    Angling,
    New(Entity),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cast {
    pub pos: Vec3,
    pub bait: ItemId,
    /// The bobber the client made, official `rod_entity_id` of the cast.
    pub bladder: EntityId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catch {
    pub pool: Entity,
    pub pool_id: u32,
    pub fish: Entity,
    pub fish_id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleEnd {
    /// Not in the QTE: failed as `CANCEL`, official answers 0.
    Cancelled,
    Hooked(Catch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleEnded {
    pub result: FishBattleResult,
    pub rewarded: bool,
    pub max_bonus_time: u32,
}

/// The pool's `dailyLimitNum` is reached, official `FISH_NO_REWARD_REASON_POOL_LIMIT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolLimit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notify {
    Send,
    Silent,
}

/// Every exit, so the seam restores the team the enter swapped (official `recoverAvatar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnglerExited {
    pub uid: Uid,
    pub pool_id: u32,
}

impl Event for AnglerExited {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Cast,
    Wait,
}

/// `insert_kind` for type `FishPool`: official `initByConfig` needs the script's `fishing_id`.
pub(crate) fn attach(world: &mut World, pool: Entity, script: Option<&GadgetScript>) {
    let Some((pool_id, areas)) =
        script.and_then(|script| Some((script.fishing_id?, script.fishing_areas.clone())))
    else {
        return;
    };
    let saved = world
        .entity_mut(pool)
        .take::<SavedFishPool>()
        .map(|saved| saved.0)
        .unwrap_or_default();
    let held = FishPool {
        pool_id,
        areas,
        last_refresh_s: 0,
        last_disperse_s: 0,
        fish: BTreeSet::new(),
        anglers: BTreeMap::new(),
    };
    world.entity_mut(pool).insert((held, saved));

    let now = now_s(world);
    refresh_daily(world, pool, now, Notify::Silent);

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: TICK_EVERY,
        repeat: Repeat::Every(TICK_EVERY),
        owner: pool,
        callback: tick,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("fish pool {pool_id} at {pool} never refreshes: {error}");
    }
}

/// The pool whose anglers hold `uid`, official `PlayerFishingComp::cur_fish_pool_wtr_`.
pub fn angling_pool(world: &World, uid: Uid) -> Option<Entity> {
    let mut pools = world.try_query::<(Entity, &FishPool)>()?;
    pools
        .iter(world)
        .find(|(_, held)| held.anglers.contains_key(&uid))
        .map(|(pool, _)| pool)
}

/// The fish monster's feature tags, which a bait's features and 061's watchers match.
pub fn fish_feature_tags(data: &ResourcePack, monster: MonsterId) -> Vec<u32> {
    let group = data
        .monster()
        .monsters
        .get(monster)
        .map_or(0, |row| row.feature_tag_group_id);
    data.ability().feature_tags.tags(group).to_vec()
}

/// Official `playerEnterFishing` up to the team swap, which the seam runs between this and `enter`.
pub fn check_enter(world: &World, player: Entity, pool_id: EntityId) -> Result<Enter, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::FAIL)?
        .scene;
    let pool = entity_by_id(world, scene, pool_id).ok_or(Retcode::FAIL)?;
    let held = world.get::<FishPool>(pool).ok_or(Retcode::FAIL)?;
    let data = &world.resource::<GameData>().0;
    if data.gadget().fish_pools.get(held.pool_id).is_none() {
        return Err(Retcode::FAIL);
    }

    let avatar = current_avatar(world, player).ok_or(Retcode::FAIL)?;
    let rules = world.resource::<FishingRules>();
    if plane_distance(world, avatar, pool) > rules.max_distance {
        return Err(Retcode::FISHING_MAX_DISTANCE);
    }
    if world.get::<InCombat>(avatar).is_some() {
        return Err(Retcode::FISHING_IN_COMBAT);
    }
    if held.anglers.contains_key(&uid) {
        return Ok(Enter::Angling);
    }

    Ok(Enter::New(pool))
}

/// The rest of `playerEnterFishing`: the angler, the old pool left, the ability groups.
pub fn enter(world: &mut World, player: Entity, pool: Entity) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let before = angling_pool(world, uid).filter(|before| *before != pool);
    let now = now_s(world);
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    let pool_id = held.pool_id;
    held.anglers.insert(uid, Angler::new(now));

    if let Some(before) = before {
        exit_pool(world, before, uid, Notify::Send);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(pool_id) else {
        return;
    };
    if !row.ability_group.is_empty() {
        let names = [row.ability_group.as_str()];
        attach_ability_groups(world, player, AbilityTarget::Avatars, names);
    }
    if !row.team_ability_group.is_empty() {
        let names = [row.team_ability_group.as_str()];
        attach_ability_groups(world, player, AbilityTarget::Team, names);
    }
}

/// Official `playerStartFishing`; a second start is 0 and raises nothing.
pub fn start(world: &mut World, player: Entity, rod: EntityId) -> Result<(), Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let started = with_angler(world, pool, uid, |angler| {
        let first = !angler.started;
        angler.started = true;
        if first {
            angler.rod = Some(rod);
        }
        first
    });
    if started != Some(true) {
        return Ok(());
    }

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let config_id = world
        .get::<FromGroup>(pool)
        .map_or(ConfigId(0), |from| from.config_id);
    let evt = ScriptEvent {
        param1: config_id.0.into(),
        param2: pool_id.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, pool, EventType::FishingStart, evt);
    Ok(())
}

/// Official `playerCastRod`; `has_bait` is the seam's bag check. Returns the fish it shocked.
pub fn cast(world: &mut World, player: Entity, cast: Cast, has_bait: bool) -> Result<u32, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state == FishState::Cast {
        return Err(Retcode::FISH_STATE_ERROR);
    }

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let data = world.resource::<GameData>().0.clone();
    let bait = data
        .gadget()
        .fish_baits
        .get(cast.bait.0)
        .ok_or(Retcode::FAIL)?;
    if !bait.pool_id_list.is_empty() && !bait.pool_id_list.contains(&pool_id) {
        return Err(Retcode::FISH_BAIT_LIMIT);
    }
    if !has_bait {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    let pool_pos = position(world, pool).ok_or(Retcode::FAIL)?;
    if cast.pos.xz().distance(pool_pos.xz()) > world.resource::<FishingRules>().max_distance {
        return Err(Retcode::FISHING_MAX_DISTANCE);
    }

    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Cast, now);
        angler.cast_pos = cast.pos;
        angler.bait = cast.bait;
        angler.bladder = Some(cast.bladder);
    });

    Ok(filter(world, pool, uid, Filter::Cast))
}

/// Official `fishBite` before its bait cost, which the seam pays; the bait to pay.
pub fn check_bite(world: &World, player: Entity) -> Result<ItemId, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state != FishState::Choose {
        return Err(Retcode::FISH_STATE_ERROR);
    }
    if !angler.fish.is_some_and(|fish| is_live_fish(world, fish)) {
        return Err(Retcode::FISH_GONE_AWAY);
    }

    Ok(angler.bait)
}

/// The rest of `fishBite`, once the bait is paid.
pub fn bite(world: &mut World, player: Entity) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let Some(pool) = angling_pool(world, uid) else {
        return;
    };
    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Bite, now)
    });

    let gone = FishBaitGoneNotify {
        uid: uid.0,
        ..FishBaitGoneNotify::default()
    };
    send_scene(world, pool, gone);
}

/// Official `fishBattleBegin`.
pub fn begin_battle(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    if angler.state != FishState::Bite {
        return Err(Retcode::FISH_STATE_ERROR);
    }

    let now = now_s(world);
    with_angler(world, pool, uid, |angler| {
        angler.set_state(FishState::Qte, now)
    });
    Ok(())
}

/// Official `fishBattleEnd`'s checks; out of the QTE it fails the cast as `CANCEL`.
pub fn check_battle_end(world: &mut World, player: Entity) -> Result<BattleEnd, Retcode> {
    let uid = player_uid(world, player).ok_or(Retcode::FAIL)?;
    let pool = angling_pool(world, uid).ok_or(Retcode::FAIL)?;
    let mut angler = angler_of(world, pool, uid).ok_or(Retcode::NOT_IN_FISHING)?;
    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let data = world.resource::<GameData>().0.clone();
    if data.gadget().fish_pools.get(pool_id).is_none() {
        return Err(Retcode::FAIL);
    }
    if angler.state != FishState::Qte {
        fail(
            world,
            pool,
            uid,
            &mut angler,
            Notify::Silent,
            FishBattleResult::CANCEL,
        );
        with_angler(world, pool, uid, |held| *held = angler);
        return Ok(BattleEnd::Cancelled);
    }

    let now = now_s(world);
    let battle_min_s = world.resource::<FishingRules>().battle_min_s;
    if angler.changed_s.saturating_add(battle_min_s) > now {
        return Err(Retcode::FISHING_BATTLE_TOO_SHORT);
    }
    let fish = angler
        .fish
        .filter(|fish| is_live_fish(world, *fish))
        .ok_or(Retcode::FAIL)?;
    let fish_id = world.get::<Fish>(fish).map_or(0, |held| held.fish_id);

    Ok(BattleEnd::Hooked(Catch {
        pool,
        pool_id,
        fish,
        fish_id,
    }))
}

/// Official `onFishingSucc`'s pool half and `tryGrantFishReward`'s daily limit.
pub fn take_catch(world: &mut World, catch: &Catch) -> Result<(), PoolLimit> {
    if let Some(mut save) = world.get_mut::<FishPoolSave>(catch.pool) {
        match save.cached.get(&catch.fish_id).copied() {
            Some(owed) if owed > 1 => {
                save.cached.insert(catch.fish_id, owed - 1);
            }
            Some(_) => {
                save.cached.remove(&catch.fish_id);
            }
            None => {}
        }
    }
    let now = now_s(world);
    refresh_daily(world, catch.pool, now, Notify::Silent);

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(catch.pool_id) else {
        return Ok(());
    };
    if row.exclude_fish.contains(&catch.fish_id) {
        return Ok(());
    }
    let today = world
        .get::<FishPoolSave>(catch.pool)
        .map_or(0, |save| save.today);
    if row.daily_limit_num != 0 && today >= row.daily_limit_num {
        return Err(PoolLimit);
    }
    if let Some(mut save) = world.get_mut::<FishPoolSave>(catch.pool) {
        save.today += 1;
    }

    notify_pool_data(world, catch.pool);
    Ok(())
}

/// Official `isFishPoolEmpty` after a host's catch: true, with state 202, when nothing is left.
pub fn empty_after_catch(world: &mut World, catch: &Catch, guest: bool) -> bool {
    let empty = world
        .get::<FishPoolSave>(catch.pool)
        .is_some_and(FishPoolSave::is_empty);
    if !empty || guest {
        return false;
    }

    set_pool_state(world, catch.pool, STATE_EMPTY);
    true
}

/// The end of `fishBattleEnd`: the fish leaves, the cast ends, `FISHING_QTE_FINISH`.
pub fn finish_battle(world: &mut World, player: Entity, catch: &Catch, end: BattleEnded) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    let vision = if end.result == FishBattleResult::SUCC {
        VisionType::FISH_QTE_SUCC
    } else {
        VisionType::FISH_BIG_SHOCK
    };
    kill_fish(world, catch.pool, catch.fish, vision);

    let now = now_s(world);
    with_angler(world, catch.pool, uid, |angler| {
        angler.set_state(FishState::End, now);
        angler.fish = None;
    });

    let evt = ScriptEvent {
        param1: catch.fish_id.into(),
        param2: i64::from(end.result == FishBattleResult::SUCC),
        param3: i64::from(end.rewarded),
        param4: end.max_bonus_time.into(),
        source_eid: world.get::<InScene>(catch.pool).map(|at| at.id),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, catch.pool, EventType::FishingQteFinish, evt);
}

/// Official `playerExitFishing` on the player's current pool, if any.
pub fn exit(world: &mut World, player: Entity, notify: Notify) {
    let Some(uid) = player_uid(world, player) else {
        return;
    };
    if let Some(pool) = angling_pool(world, uid) {
        exit_pool(world, pool, uid, notify);
    }
}

/// Official `doExitFishing`, then `ExitFishingRsp` when notified.
fn exit_pool(world: &mut World, pool: Entity, uid: Uid, notify: Notify) {
    let Some(mut angler) = world
        .get_mut::<FishPool>(pool)
        .and_then(|mut held| held.anglers.remove(&uid))
    else {
        return;
    };
    fail(
        world,
        pool,
        uid,
        &mut angler,
        Notify::Silent,
        FishBattleResult::EXIT,
    );

    let pool_id = world.get::<FishPool>(pool).map_or(0, |held| held.pool_id);
    let player = world.resource::<PlayerIndex>().get(uid);
    let data = world.resource::<GameData>().0.clone();
    if let (Some(player), Some(row)) = (player, data.gadget().fish_pools.get(pool_id)) {
        detach_ability_groups(
            world,
            player,
            AbilityTarget::Avatars,
            [row.ability_group.as_str()],
        );
        let team = [row.team_ability_group.as_str()];
        detach_ability_groups(world, player, AbilityTarget::Team, team);
    }

    let scene = world.get::<InScene>(pool).map(|at| at.scene);
    let rods: Vec<Entity> = [angler.rod, angler.bladder]
        .into_iter()
        .flatten()
        .filter_map(|id| entity_by_id(world, scene?, id))
        .collect();
    despawn_entities(world, &rods, MISS);

    emit(world, AnglerExited { uid, pool_id });
    let evt = ScriptEvent {
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    raise_pool_event(world, pool, EventType::FishingStop, evt);
    if notify == Notify::Send {
        send(world, Recipient::Player(uid), ExitFishingRsp::default());
    }
}

/// Official `failFishing` on an angler the caller holds and writes back.
fn fail(
    world: &mut World,
    pool: Entity,
    uid: Uid,
    angler: &mut Angler,
    notify: Notify,
    result: FishBattleResult,
) {
    let now = now_s(world);
    if let Some(fish) = angler.fish.filter(|fish| is_live_fish(world, *fish)) {
        let fish_id = world.get::<Fish>(fish).map_or(0, |held| held.fish_id);
        if angler.state == FishState::Qte {
            kill_fish(world, pool, fish, VisionType::FISH_BIG_SHOCK);
        } else {
            shock_fish(world, pool, fish, now);
        }
        if result == FishBattleResult::TIMEOUT && angler.state > FishState::Choose {
            let evt = ScriptEvent {
                param1: fish_id.into(),
                uid: Some(uid),
                ..ScriptEvent::default()
            };
            raise_pool_event(world, pool, EventType::FishingTimeoutFlee, evt);
        }
    }
    if angler.state == FishState::Choose {
        let gone = FishBaitGoneNotify {
            uid: uid.0,
            ..FishBaitGoneNotify::default()
        };
        send_scene(world, pool, gone);
    }

    let need_end = angler.state > FishState::None && angler.state != FishState::End;
    angler.fish = None;
    angler.set_state(FishState::End, now);

    if notify == Notify::Send && need_end {
        let rsp = FishBattleEndRsp {
            battle_result: result,
            ..FishBattleEndRsp::default()
        };
        send(world, Recipient::Player(uid), rsp);
    }
}

/// Official `shockFish` with its notify.
fn shock_fish(world: &mut World, pool: Entity, fish: Entity, now: u32) {
    if let Some(mut held) = world.get_mut::<Fish>(fish) {
        held.last_shock_s = now;
    }
    let Some(id) = world.get::<InScene>(fish).map(|at| at.id) else {
        return;
    };

    let escape = FishEscapeNotify {
        fish_id_list: vec![id.raw()],
        pos: position(world, fish).map(to_vector),
        reason: FishEscapeReason::SHOCKED,
        ..FishEscapeNotify::default()
    };
    send_scene(world, pool, escape);
}

/// Official `anglerFilterFish`: fish in reach of the cast flee, are attracted or are chosen.
fn filter(world: &mut World, pool: Entity, uid: Uid, mode: Filter) -> u32 {
    let Some(angler) = angler_of(world, pool, uid) else {
        return 0;
    };
    let data = world.resource::<GameData>().0.clone();
    let now = now_s(world);
    let shock_s = world.resource::<FishingRules>().shock_s;
    let occupied = occupied_fish(world, pool);
    let bait = data.gadget().fish_baits.get(angler.bait.0);

    let mut seen = Vec::new();
    let mut sightings = Vec::new();
    for (fish, id, held) in live_fish(world, pool) {
        if occupied.contains(&fish) {
            continue;
        }
        let (Some(row), Some(pos)) = (data.gadget().fish.get(held.fish_id), position(world, fish))
        else {
            continue;
        };
        let tags = fish_feature_tags(&data, row.monster_id);
        sightings.push(Sighting {
            distance: angler.cast_pos.xz().distance(pos.xz()),
            flee_range: row.flee_range,
            attract_range: row.attract_range,
            calm: held.last_shock_s.saturating_add(shock_s) < now,
            feature: bait.and_then(|bait| bait.feature_for(&tags)),
        });
        seen.push((fish, id));
    }
    let filtered = filter_fish(&sightings, mode == Filter::Cast);

    for &index in &filtered.flee {
        if let Some(mut held) = world.get_mut::<Fish>(seen[index].0) {
            held.last_shock_s = now;
        }
    }
    if let Some(index) = filtered.chosen {
        let (fish, id) = seen[index];
        with_angler(world, pool, uid, |angler| {
            angler.set_state(FishState::Choose, now);
            angler.fish = Some(fish);
        });
        if let Some(peer) = peer_of(world, uid) {
            force_authority(world, fish, peer);
        }
        let chosen = FishChosenNotify {
            fish_id: id.raw(),
            ..FishChosenNotify::default()
        };
        send(world, Recipient::Player(uid), chosen);
    }
    let ids = |indices: &[usize]| -> Vec<u32> {
        indices.iter().map(|index| seen[*index].1.raw()).collect()
    };
    if !filtered.attract.is_empty() {
        let attract = FishAttractNotify {
            fish_id_list: ids(&filtered.attract),
            pos: Some(to_vector(angler.cast_pos)),
            uid: uid.0,
            ..FishAttractNotify::default()
        };
        send_scene(world, pool, attract);
    }
    if mode == Filter::Cast && !filtered.flee.is_empty() {
        let escape = FishEscapeNotify {
            fish_id_list: ids(&filtered.flee),
            pos: Some(to_vector(angler.cast_pos)),
            uid: uid.0,
            reason: FishEscapeReason::SHOCKED,
            ..FishEscapeNotify::default()
        };
        send_scene(world, pool, escape);
        return u32::try_from(filtered.flee.len()).unwrap_or(u32::MAX);
    }

    0
}

/// One fish as the filter sees it from the cast point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sighting {
    distance: f32,
    flee_range: f32,
    attract_range: f32,
    /// Not shocked within the shock time.
    calm: bool,
    feature: Option<FishBaitFeature>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Filtered {
    chosen: Option<usize>,
    attract: Vec<usize>,
    flee: Vec<usize>,
}

/// The pure half of `anglerFilterFish`, over sightings in entity id order.
fn filter_fish(sightings: &[Sighting], cast: bool) -> Filtered {
    let mut filtered = Filtered::default();
    let mut least = f32::MAX;
    for (index, sighting) in sightings.iter().enumerate() {
        if cast && sighting.flee_range >= sighting.distance {
            filtered.flee.push(index);
            continue;
        }
        let Some(feature) = sighting.feature.filter(|_| sighting.calm) else {
            continue;
        };
        if sighting.distance > sighting.attract_range * feature.bonus_range {
            continue;
        }

        filtered.attract.push(index);
        let weight = sighting.distance * feature.weight;
        if weight > f32::EPSILON && weight < least {
            least = weight;
            filtered.chosen = Some(index);
        }
    }
    if let Some(chosen) = filtered.chosen {
        filtered.attract.retain(|index| *index != chosen);
    }

    filtered
}

/// Official `onUpdateTimer`.
fn tick(world: &mut World, fired: Fired) {
    let pool = fired.owner;
    if world.get::<FishPool>(pool).is_none() || world.get::<InScene>(pool).is_none() {
        return;
    }

    let now = now_s(world);
    refresh_anglers(world, pool, now);
    refresh_disperse(world, pool, now);
    refresh_fish(world, pool, now);
    refresh_daily(world, pool, now, Notify::Send);
}

/// Official `refreshAngler`: gone players, the auto-exit distance, the waits and their timeouts.
fn refresh_anglers(world: &mut World, pool: Entity, now: u32) {
    let uids: Vec<Uid> = world
        .get::<FishPool>(pool)
        .map(|held| held.anglers.keys().copied().collect())
        .unwrap_or_default();
    let check_max = world.resource::<FishingRules>().check_max_distance;
    let data = world.resource::<GameData>().0.clone();
    for uid in uids {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            if let Some(mut held) = world.get_mut::<FishPool>(pool) {
                held.anglers.remove(&uid);
            }
            continue;
        };
        let away = current_avatar(world, player)
            .is_some_and(|avatar| plane_distance(world, avatar, pool) > check_max);
        if away {
            exit_pool(world, pool, uid, Notify::Silent);
            continue;
        }

        let Some(mut angler) = angler_of(world, pool, uid) else {
            continue;
        };
        let live = angler.fish.filter(|fish| is_live_fish(world, *fish));
        let timeout = match angler.state {
            FishState::Bite => live
                .and_then(|fish| world.get::<Fish>(fish))
                .and_then(|held| data.gadget().fish.get(held.fish_id))
                .map(|row| row.bite_timeout),
            FishState::Cast => {
                filter(world, pool, uid, Filter::Wait);
                None
            }
            FishState::Choose if live.is_some() => Some(CHOOSE_TIMEOUT_S),
            FishState::Choose => {
                filter(world, pool, uid, Filter::Wait);
                None
            }
            _ => None,
        };
        let Some(timeout) = timeout.filter(|timeout| *timeout != 0) else {
            continue;
        };
        if now > angler.changed_s.saturating_add(timeout) {
            fail(
                world,
                pool,
                uid,
                &mut angler,
                Notify::Send,
                FishBattleResult::TIMEOUT,
            );
            with_angler(world, pool, uid, |held| *held = angler);
        }
    }
}

/// Official `refreshDisperse`: a current avatar inside the zone's flee radius scatters the fish.
fn refresh_disperse(world: &mut World, pool: Entity, now: u32) {
    let Some(radius) = fishing_zone(world, pool).map(|zone| zone.flee_radius) else {
        return;
    };
    let Some(scene) = world.get::<InScene>(pool).map(|at| at.scene) else {
        return;
    };
    let near = players_in_scene(world, scene).into_iter().any(|uid| {
        world
            .resource::<PlayerIndex>()
            .get(uid)
            .and_then(|player| current_avatar(world, player))
            .is_some_and(|avatar| plane_distance(world, avatar, pool) < radius)
    });
    if near {
        disperse(world, pool, now);
    }
}

/// Official `disperseFishPool`, at most once a second; hooked fish stay.
fn disperse(world: &mut World, pool: Entity, now: u32) {
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    if now <= held.last_disperse_s {
        return;
    }
    held.last_disperse_s = now;

    let occupied = occupied_fish(world, pool);
    let fish = live_fish(world, pool);
    for (entity, _, _) in &fish {
        if !occupied.contains(entity) {
            kill_fish(world, pool, *entity, VisionType::FISH_BIG_SHOCK);
        }
    }
    if !fish.is_empty() {
        set_pool_state(world, pool, STATE_DISPERSED);
    }
}

/// Official `refreshFish`, every 5 s outside the disperse time.
fn refresh_fish(world: &mut World, pool: Entity, now: u32) {
    let disperse_s = world.resource::<FishingRules>().disperse_s;
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    let due = now > held.last_refresh_s.saturating_add(REFRESH_EVERY_S)
        && now > held.last_disperse_s.saturating_add(disperse_s);
    if !due {
        return;
    }
    held.last_refresh_s = now;
    let pool_id = held.pool_id;

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(pool_id) else {
        return;
    };
    let minute = game_minutes(world) % u64::from(MINUTES_PER_DAY);
    let hour = u32::try_from(minute / 60).expect("an hour of the day fits u32");
    let occupied = occupied_fish(world, pool);
    let live: Vec<LiveFish> = live_fish(world, pool)
        .into_iter()
        .map(|(entity, _, held)| LiveFish {
            entity,
            fish_id: held.fish_id,
            hooked: occupied.contains(&entity),
        })
        .collect();
    let mut save = world.get::<FishPoolSave>(pool).cloned().unwrap_or_default();
    let plan = {
        let mut rng = world.resource_mut::<WorldRng>();
        let mut below = |bound| rng.below(bound);
        plan_refresh(
            row,
            &data.gadget().fish_stocks,
            hour,
            &mut save,
            &live,
            &mut below,
        )
    };
    if world.get::<FishPoolSave>(pool) != Some(&save) {
        world.entity_mut(pool).insert(save);
    }

    for fish in plan.leave {
        kill_fish(world, pool, fish, VisionType::FISH_REFRESH);
    }
    gen_fish(world, pool, &plan.add, row.max_num);
    refresh_pool_state(world, pool);
}

/// Official `genFish`: the pool's max is checked per fish id, not per fish, as official.
fn gen_fish(world: &mut World, pool: Entity, add: &BTreeMap<u32, u32>, max: u32) {
    let Some(zone) = fishing_zone(world, pool) else {
        return;
    };
    let (Some(scene), Some(center)) = (
        world.get::<InScene>(pool).map(|at| at.scene),
        position(world, pool),
    ) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    for (&fish_id, &count) in add {
        let held = world
            .get::<FishPool>(pool)
            .map_or(0, |held| held.fish.len());
        if u32::try_from(held).unwrap_or(u32::MAX) >= max {
            break;
        }
        let Some(row) = data.gadget().fish.get(fish_id) else {
            warn!("fish pool {pool} owes fish {fish_id}, which has no fish row");
            continue;
        };
        for _ in 0..count {
            spawn_fish(world, pool, scene, center, row, zone.born_radius);
        }
    }
}

fn spawn_fish(
    world: &mut World,
    pool: Entity,
    scene: Entity,
    center: Vec3,
    row: &FishRow,
    radius: f32,
) {
    let (pos, rot) = {
        let mut rng = world.resource_mut::<WorldRng>();
        let x = center.x + spread(&mut rng, radius);
        let z = center.z + spread(&mut rng, radius);
        let yaw = rng.range(0..=360) as f32;
        (Vec3::new(x, center.y, z), Vec3::new(0.0, yaw, 0.0))
    };
    let held = Fish {
        fish_id: row.id,
        pool,
        last_shock_s: 0,
    };
    let fish = world.spawn(held).id();
    if let Some(vision) = world.get::<GroupVisionType>(pool).copied() {
        world.entity_mut(fish).insert(vision);
    }

    // Only for the pose: official sets the fish row's `initPose` on a scriptless monster.
    let script = MonsterScript {
        config_id: ConfigId(0),
        monster_id: row.monster_id,
        pos,
        rot,
        level: FISH_LEVEL,
        area_id: None,
        room: 0,
        drop_id: None,
        drop_tag: None,
        pose_id: Some(row.init_pose),
        affix: Vec::new(),
        is_oneoff: false,
        persistent: false,
        disable_wander: false,
        is_elite: false,
        is_light_config: false,
        title_id: None,
        special_name_id: None,
        ai_config_id: None,
        vision_level: None,
        tag: 0,
    };
    let spawn = MonsterSpawn {
        entity: Some(fish),
        scene,
        monster_id: row.monster_id,
        pos,
        rot,
        level: FISH_LEVEL,
        born: MonsterBornType::DEFAULT,
        script: Some(&script),
    };
    match spawn_monster(world, spawn) {
        Ok(_) => {
            if let Some(mut held) = world.get_mut::<FishPool>(pool) {
                held.fish.insert(fish);
            }
        }
        Err(error) => {
            world.despawn(fish);
            warn!("fish {} of pool {pool} did not spawn: {error}", row.id);
        }
    }
}

/// A uniform offset in `-radius..=radius`, official `rand<float>(-r, r)`.
fn spread(rng: &mut WorldRng, radius: f32) -> f32 {
    let unit = rng.next_u32() as f32 / u32::MAX as f32;
    radius * (2.0 * unit - 1.0)
}

/// Official `refreshFishPoolState`.
fn refresh_pool_state(world: &mut World, pool: Entity) {
    let empty = world
        .get::<FishPoolSave>(pool)
        .is_some_and(FishPoolSave::is_empty);
    let data = world.resource::<GameData>().0.clone();
    let furniture = live_fish(world, pool).iter().any(|(_, _, held)| {
        data.gadget()
            .fish
            .get(held.fish_id)
            .is_some_and(FishRow::is_furniture)
    });
    let state = if empty {
        STATE_EMPTY
    } else if furniture {
        STATE_FURNITURE_FISH
    } else {
        0
    };

    set_pool_state(world, pool, state);
}

/// Official `refreshDailyOutput`; the count resets on a new day in the refresh zone.
fn refresh_daily(world: &mut World, pool: Entity, now: u32, notify: Notify) {
    let zone = world
        .get_resource::<RefreshZone>()
        .map_or_else(TimeZone::default, |zone| zone.timezone);
    let Some(save) = world.get::<FishPoolSave>(pool) else {
        return;
    };
    if same_day(zone, now, save.today_refreshed_s) {
        return;
    }
    let reset = save.today != 0;
    if let Some(mut save) = world.get_mut::<FishPoolSave>(pool) {
        save.today = 0;
        save.today_refreshed_s = now;
    }

    if notify == Notify::Send && reset {
        notify_pool_data(world, pool);
    }
}

fn same_day(zone: TimeZone, a_s: u32, b_s: u32) -> bool {
    let day = |at_s: u32| zone.local_day(UnixMillis(u64::from(at_s) * 1000), DAY_START_MS);
    day(a_s) == day(b_s)
}

/// Official `notifyFishPoolData`.
fn notify_pool_data(world: &mut World, pool: Entity) {
    let Some(id) = world.get::<InScene>(pool).map(|at| at.id) else {
        return;
    };
    let today = world.get::<FishPoolSave>(pool).map_or(0, |save| save.today);
    let notify = FishPoolDataNotify {
        entity_id: id.raw(),
        today_fish_num: today,
        ..FishPoolDataNotify::default()
    };
    send_scene(world, pool, notify);
}

/// Official `MonsterFishComp::doHurt`: hitting a fish scatters its pool.
pub(crate) fn on_creature_hurt(world: &mut World, hurt: &CreatureHurt) {
    let Some(pool) = world.get::<Fish>(hurt.target).map(|fish| fish.pool) else {
        return;
    };
    let now = now_s(world);
    disperse(world, pool, now);
}

/// `InfoHooks::player_leaving`, official `PlayerFishingComp::onLeaveScene` and `onDisconnect`.
pub(crate) fn on_player_leaving(world: &mut World, player: Entity) {
    exit(world, player, Notify::Send);
}

/// `InfoHooks::leaving`: a pool takes its anglers and fish along, official `onBeforeLeaveScene`.
pub(crate) fn on_leaving(world: &mut World, entity: Entity) {
    if let Some(pool) = world.get::<Fish>(entity).map(|fish| fish.pool) {
        if let Some(mut held) = world.get_mut::<FishPool>(pool) {
            held.fish.remove(&entity);
        }
        return;
    }
    let Some(uids) = world
        .get::<FishPool>(entity)
        .map(|held| held.anglers.keys().copied().collect::<Vec<Uid>>())
    else {
        return;
    };
    for uid in uids {
        exit_pool(world, entity, uid, Notify::Send);
    }

    let fish: Vec<Entity> = live_fish(world, entity)
        .into_iter()
        .map(|(fish, _, _)| fish)
        .collect();
    despawn_entities(world, &fish, MISS);
}

/// 039's `InfoHooks::entity`: a pool's `fish_pool_info`.
pub(crate) fn fish_pool_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(held) = world.get::<FishPool>(entity) else {
        return;
    };
    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };
    let pool = FishPoolInfo {
        pool_id: held.pool_id,
        fish_area_list: held.areas.clone(),
        today_fish_num: world
            .get::<FishPoolSave>(entity)
            .map_or(0, |save| save.today),
        ..FishPoolInfo::default()
    };
    gadget.content = Some(scene_gadget_info::Content::FishPoolInfo(pool));
}

/// 039's `InfoHooks::entity`: a fish's `fish_info`, official `MonsterFishComp::toClient`.
pub(crate) fn fish_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(fish) = world.get::<Fish>(entity) else {
        return;
    };
    let Some(scene_entity_info::Entity::Monster(monster)) = &mut info.entity else {
        return;
    };
    let fish_info = SceneFishInfo {
        fish_id: fish.fish_id,
        fish_pool_entity_id: world.get::<InScene>(fish.pool).map_or(0, |at| at.id.raw()),
        fish_pool_pos: position(world, fish.pool).map(to_vector),
        fish_pool_gadget_id: world
            .get::<Gadget>(fish.pool)
            .map_or(0, |held| held.gadget_id.0),
        last_shock_time: fish.last_shock_s,
        ..SceneFishInfo::default()
    };
    monster.content = Some(scene_monster_info::Content::FishInfo(fish_info));
}

/// A fish of the pool in its refresh: hooked fish (bite or QTE) stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LiveFish {
    entity: Entity,
    fish_id: u32,
    hooked: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct RefreshPlan {
    leave: Vec<Entity>,
    /// Fish id to the count to spawn.
    add: BTreeMap<u32, u32>,
}

/// Official `isValidFishStock` at the scene owner's game hour.
fn valid_stock(stock_type: FishStockType, hour: u32) -> bool {
    match stock_type {
        FishStockType::Any => true,
        FishStockType::Day => DAY_HOURS.contains(&hour),
        FishStockType::Night => !DAY_HOURS.contains(&hour),
        FishStockType::None => false,
    }
}

/// The pure half of `refreshFish`: which fish leave and which spawn, owing and spending stock.
fn plan_refresh(
    row: &FishPoolRow,
    stocks: &Table<FishStockRow>,
    hour: u32,
    save: &mut FishPoolSave,
    live: &[LiveFish],
    below: &mut impl FnMut(u32) -> u32,
) -> RefreshPlan {
    let stock_ids: BTreeSet<u32> = row
        .stock_list
        .iter()
        .chain(row.stock_guarantee.keys())
        .copied()
        .collect();
    let valid: BTreeSet<u32> = stock_ids
        .into_iter()
        .filter(|id| {
            stocks
                .get(*id)
                .is_some_and(|stock| valid_stock(stock.stock_type, hour))
        })
        .collect();
    let valid_fish: BTreeSet<u32> = valid
        .iter()
        .filter_map(|id| stocks.get(*id))
        .flat_map(|stock| stock.fish_weight.keys().copied())
        .collect();
    let mut owed: BTreeMap<u32, u32> = save
        .cached
        .iter()
        .filter(|(fish_id, _)| valid_fish.contains(fish_id))
        .map(|(fish_id, count)| (*fish_id, *count))
        .collect();

    let mut plan = RefreshPlan::default();
    let mut kept: BTreeMap<u32, u32> = BTreeMap::new();
    let mut staying = Vec::new();
    for fish in live {
        match owed.get_mut(&fish.fish_id) {
            Some(count) if *count > 0 => *count -= 1,
            _ if fish.hooked => {}
            _ => {
                plan.leave.push(fish.entity);
                continue;
            }
        }
        *kept.entry(fish.fish_id).or_default() += 1;
        staying.push(*fish);
    }
    let mut cur: u32 = kept.values().sum();

    for (&stock_id, &wanted) in &row.stock_guarantee {
        let Some(stock) = stocks.get(stock_id).filter(|_| valid.contains(&stock_id)) else {
            continue;
        };
        let mut have: u32 = stock
            .fish_weight
            .keys()
            .filter_map(|fish_id| kept.get(fish_id))
            .sum();
        if have >= wanted {
            continue;
        }
        for fish_id in stock.fish_weight.keys() {
            let Some(count) = owed.get_mut(fish_id) else {
                continue;
            };
            // Official subtracts the wrong way round, so this wraps and takes every owed fish.
            let taken = have.wrapping_sub(wanted).min(*count);
            *count -= taken;
            *plan.add.entry(*fish_id).or_default() += taken;
            have += taken;
            cur += taken;
            if have >= wanted {
                break;
            }
        }
        if have < wanted {
            for fish_id in draw(&stock.fish_weight, wanted - have, below) {
                *plan.add.entry(fish_id).or_default() += 1;
                *save.cached.entry(fish_id).or_default() += 1;
                cur += 1;
            }
        }
    }

    for fish in &staying {
        if cur <= row.max_num {
            break;
        }
        if fish.fish_id == 0 || !fish.hooked {
            plan.leave.push(fish.entity);
            cur -= 1;
        }
    }
    for (&fish_id, &count) in &owed {
        if cur >= row.max_num {
            break;
        }
        let taken = (row.max_num - cur).min(count);
        *plan.add.entry(fish_id).or_default() += taken;
        cur += taken;
    }
    if row.max_num > cur {
        for fish_id in select_fish(row, stocks, &valid, row.max_num - cur, save, below) {
            *plan.add.entry(fish_id).or_default() += 1;
        }
    }

    plan.add.retain(|_, count| *count != 0);
    plan
}

/// Official `selectFish` over the pool: per stock type, within that type's stock.
fn select_fish(
    row: &FishPoolRow,
    stocks: &Table<FishStockRow>,
    valid: &BTreeSet<u32>,
    wanted: u32,
    save: &mut FishPoolSave,
    below: &mut impl FnMut(u32) -> u32,
) -> Vec<u32> {
    if wanted == 0 {
        return Vec::new();
    }
    let mut by_type: BTreeMap<FishStockType, BTreeMap<u32, u32>> = BTreeMap::new();
    for stock in row
        .stock_list
        .iter()
        .filter(|id| valid.contains(id))
        .filter_map(|id| stocks.get(*id))
    {
        let weights = by_type.entry(stock.stock_type).or_default();
        for (&fish_id, &weight) in &stock.fish_weight {
            *weights.entry(fish_id).or_default() += weight;
        }
        if !save.stocks.contains_key(&stock.stock_type) {
            let limit = row
                .stock_limit_list
                .iter()
                .find(|limit| limit.stock_type == stock.stock_type);
            let max_num = limit.map_or(0, |limit| {
                let span = limit.max_num.saturating_sub(limit.min_num);
                limit.min_num + below(span + 1)
            });
            let fresh = FishStock {
                gen_num: 0,
                max_num,
            };
            save.stocks.insert(stock.stock_type, fresh);
        }
    }

    let mut left = wanted;
    let mut picked = Vec::new();
    for (stock_type, weights) in &by_type {
        let Some(stock) = save.stocks.get_mut(stock_type) else {
            continue;
        };
        let take = stock.left(left);
        if take == 0 {
            continue;
        }
        let drawn = draw(weights, take, below);
        let count = u32::try_from(drawn.len()).unwrap_or(u32::MAX);
        left = left.saturating_sub(count);
        stock.gen_num += count;
        picked.extend(drawn);
        // Official owes every pick so far again for each type, not only this type's.
        for fish_id in &picked {
            *save.cached.entry(*fish_id).or_default() += 1;
        }
    }

    picked
}

/// `count` draws by weight with replacement, official `weightSelectOne` in a loop.
fn draw(weights: &BTreeMap<u32, u32>, count: u32, below: &mut impl FnMut(u32) -> u32) -> Vec<u32> {
    let total: u32 = weights.values().sum();
    if total == 0 {
        return Vec::new();
    }
    let mut drawn = Vec::new();
    for _ in 0..count {
        let mut roll = below(total);
        for (&fish_id, &weight) in weights {
            if roll < weight {
                drawn.push(fish_id);
                break;
            }
            roll -= weight;
        }
    }

    drawn
}

fn player_uid(world: &World, player: Entity) -> Option<Uid> {
    world.get::<PlayerUid>(player).map(|uid| uid.0)
}

fn angler_of(world: &World, pool: Entity, uid: Uid) -> Option<Angler> {
    world.get::<FishPool>(pool)?.anglers.get(&uid).cloned()
}

fn with_angler<R>(
    world: &mut World,
    pool: Entity,
    uid: Uid,
    change: impl FnOnce(&mut Angler) -> R,
) -> Option<R> {
    let mut held = world.get_mut::<FishPool>(pool)?;
    held.anglers.get_mut(&uid).map(change)
}

/// Fish of anglers at a bite or in the QTE, official `getOccupiedFish`.
fn occupied_fish(world: &World, pool: Entity) -> BTreeSet<Entity> {
    let Some(held) = world.get::<FishPool>(pool) else {
        return BTreeSet::new();
    };
    held.anglers
        .values()
        .filter(|angler| matches!(angler.state, FishState::Bite | FishState::Qte))
        .filter_map(|angler| angler.fish)
        .collect()
}

/// The pool's fish in the scene, in entity id order as official's map holds them.
fn live_fish(world: &World, pool: Entity) -> Vec<(Entity, EntityId, Fish)> {
    let Some(held) = world.get::<FishPool>(pool) else {
        return Vec::new();
    };
    let mut fish: Vec<(Entity, EntityId, Fish)> = held
        .fish
        .iter()
        .filter_map(|entity| {
            let id = world.get::<InScene>(*entity)?.id;
            Some((*entity, id, *world.get::<Fish>(*entity)?))
        })
        .collect();
    fish.sort_by_key(|(_, id, _)| id.raw());
    fish
}

fn is_live_fish(world: &World, fish: Entity) -> bool {
    world.get::<Fish>(fish).is_some() && world.get::<InScene>(fish).is_some()
}

fn kill_fish(world: &mut World, pool: Entity, fish: Entity, kind: VisionType) {
    if let Some(mut held) = world.get_mut::<FishPool>(pool) {
        held.fish.remove(&fish);
    }
    let vision = VisionContext { kind, param: 0 };
    despawn_entities(world, &[fish], vision);
}

fn set_pool_state(world: &mut World, pool: Entity, state: u32) {
    if let Err(error) = set_state(world, pool, state) {
        debug!("fish pool {pool} keeps its state: {error}");
    }
}

fn fishing_zone(world: &World, pool: Entity) -> Option<open_shen_resources::FishingZone> {
    let gadget_id = world.get::<Gadget>(pool)?.gadget_id;
    let data = &world.resource::<GameData>().0;
    let json_name = &data.gadget().gadgets.get(gadget_id)?.json_name;
    data.gadget().configs.fishing_zone(json_name).copied()
}

fn position(world: &World, entity: Entity) -> Option<Vec3> {
    world
        .get::<Transform>(entity)
        .map(|transform| transform.pos)
}

/// Official `getPlaneDistance`; a missing position is never in reach.
fn plane_distance(world: &World, from: Entity, to: Entity) -> f32 {
    match (position(world, from), position(world, to)) {
        (Some(from), Some(to)) => from.xz().distance(to.xz()),
        _ => f32::MAX,
    }
}

fn send_scene<M: open_shen_proto::Command>(world: &mut World, pool: Entity, message: M) {
    let Some(scene) = world.get::<InScene>(pool).map(|at| at.scene) else {
        return;
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        message,
    );
}

fn raise_pool_event(world: &mut World, pool: Entity, kind: EventType, evt: ScriptEvent) {
    let Some(group) = world.get::<FromGroup>(pool).map(|from| from.group) else {
        return;
    };
    raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{ConstValueRow, FishStockLimit};

    use super::*;

    fn stock(id: u32, stock_type: FishStockType, weights: &[(u32, u32)]) -> FishStockRow {
        FishStockRow {
            id,
            stock_type,
            fish_weight: weights.iter().copied().collect(),
        }
    }

    fn stocks(rows: Vec<FishStockRow>) -> Table<FishStockRow> {
        Table::from_rows("FishStockExcelConfigData.json", rows).unwrap()
    }

    fn pool(max_num: u32, stock_list: &[u32]) -> FishPoolRow {
        FishPoolRow {
            id: 10001,
            max_num,
            stock_list: stock_list.to_vec(),
            ..FishPoolRow::default()
        }
    }

    fn live(world: &mut World, fish: &[(u32, bool)]) -> Vec<LiveFish> {
        fish.iter()
            .map(|&(fish_id, hooked)| LiveFish {
                entity: world.spawn_empty().id(),
                fish_id,
                hooked,
            })
            .collect()
    }

    /// Rolls 0 every time: the first fish of a weight map, a stock limit's minimum.
    fn lowest(_: u32) -> u32 {
        0
    }

    #[test]
    fn a_day_stock_is_valid_from_six_to_seventeen_and_a_night_stock_otherwise() {
        assert!(valid_stock(FishStockType::Day, 6) && valid_stock(FishStockType::Day, 17));
        assert!(!valid_stock(FishStockType::Day, 5) && !valid_stock(FishStockType::Day, 18));
        assert!(valid_stock(FishStockType::Night, 18) && valid_stock(FishStockType::Night, 5));
        assert!(!valid_stock(FishStockType::Night, 12));
        assert!(valid_stock(FishStockType::Any, 0));
        assert!(!valid_stock(FishStockType::None, 12));
    }

    #[test]
    fn a_stock_with_no_max_is_unlimited_and_a_spent_one_gives_nothing() {
        let unlimited = FishStock {
            gen_num: 50,
            max_num: 0,
        };
        let capped = FishStock {
            gen_num: 5,
            max_num: 7,
        };
        let spent = FishStock {
            gen_num: 7,
            max_num: 7,
        };

        assert_eq!(unlimited.left(4), 4);
        assert_eq!(capped.left(4), 2);
        assert_eq!(spent.left(4), 0);
        assert!(!unlimited.spent() && !capped.spent() && spent.spent());
    }

    #[test]
    fn a_pool_is_empty_only_with_nothing_owed_and_every_stock_spent() {
        let spent = FishStock {
            gen_num: 7,
            max_num: 7,
        };
        let mut save = FishPoolSave {
            stocks: BTreeMap::from([(FishStockType::Day, spent)]),
            ..FishPoolSave::default()
        };
        assert!(save.is_empty());

        save.cached.insert(1, 1);
        assert!(!save.is_empty());
        save.cached.clear();
        save.stocks
            .insert(FishStockType::Night, FishStock::default());
        assert!(!save.is_empty());
    }

    #[test]
    fn select_fish_draws_per_type_within_its_stock_and_owes_every_pick_so_far_again() {
        let table = stocks(vec![
            stock(1, FishStockType::Day, &[(11, 1)]),
            stock(2, FishStockType::Night, &[(22, 1)]),
            stock(3, FishStockType::Any, &[(33, 1)]),
        ]);
        let mut row = pool(5, &[1, 2, 3]);
        row.stock_limit_list = vec![FishStockLimit {
            stock_type: FishStockType::Any,
            min_num: 2,
            max_num: 2,
        }];
        let valid = BTreeSet::from([1, 3]);
        let mut save = FishPoolSave::default();

        let picked = select_fish(&row, &table, &valid, 5, &mut save, &mut lowest);

        assert_eq!(picked, [33, 33, 11, 11, 11]);
        let any = FishStock {
            gen_num: 2,
            max_num: 2,
        };
        let day = FishStock {
            gen_num: 3,
            max_num: 0,
        };
        assert_eq!(
            save.stocks,
            BTreeMap::from([(FishStockType::Any, any), (FishStockType::Day, day)])
        );
        assert_eq!(save.cached, BTreeMap::from([(11, 3), (33, 4)]));
    }

    #[test]
    fn a_refresh_keeps_owed_and_hooked_fish_and_lets_the_rest_go() {
        let mut world = World::new();
        let table = stocks(vec![stock(1, FishStockType::Any, &[(11, 1), (12, 1)])]);
        let row = pool(2, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 1), (99, 4)]),
            ..FishPoolSave::default()
        };
        let fish = live(
            &mut world,
            &[(11, false), (11, false), (12, true), (12, false)],
        );

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        assert_eq!(plan.leave, [fish[1].entity, fish[3].entity]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn a_guarantee_takes_every_owed_fish_of_its_stock_then_draws_the_rest() {
        let mut world = World::new();
        let table = stocks(vec![
            stock(1, FishStockType::Any, &[(11, 1)]),
            stock(9, FishStockType::Any, &[(91, 1), (92, 1)]),
        ]);
        let mut row = pool(4, &[1]);
        row.stock_guarantee = BTreeMap::from([(9, 3)]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(91, 2)]),
            ..FishPoolSave::default()
        };
        let fish = live(&mut world, &[(91, false)]);

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        // One owed 91 stays, the other spawns, a third is drawn, then stock 1 fills the max.
        assert!(plan.leave.is_empty());
        assert_eq!(plan.add, BTreeMap::from([(11, 1), (91, 2)]));
        assert_eq!(save.cached, BTreeMap::from([(11, 1), (91, 3)]));
    }

    #[test]
    fn a_short_guarantee_draws_from_its_stock_and_owes_the_draws() {
        let table = stocks(vec![stock(9, FishStockType::Any, &[(91, 1)])]);
        let mut row = pool(5, &[]);
        row.stock_guarantee = BTreeMap::from([(9, 2)]);
        let mut save = FishPoolSave::default();

        let plan = plan_refresh(&row, &table, 12, &mut save, &[], &mut lowest);

        assert_eq!(plan.add, BTreeMap::from([(91, 2)]));
        assert_eq!(save.cached, BTreeMap::from([(91, 2)]));
    }

    #[test]
    fn a_refresh_over_the_pool_max_lets_unhooked_fish_go_first() {
        let mut world = World::new();
        let table = stocks(vec![stock(1, FishStockType::Any, &[(11, 1)])]);
        let row = pool(1, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 3)]),
            ..FishPoolSave::default()
        };
        let fish = live(&mut world, &[(11, true), (11, false), (11, false)]);

        let plan = plan_refresh(&row, &table, 12, &mut save, &fish, &mut lowest);

        assert_eq!(plan.leave, [fish[1].entity, fish[2].entity]);
        assert!(plan.add.is_empty());
    }

    #[test]
    fn a_refresh_fills_from_owed_fish_then_selects_up_to_the_max() {
        let table = stocks(vec![stock(1, FishStockType::Day, &[(11, 1)])]);
        let row = pool(3, &[1]);
        let mut save = FishPoolSave {
            cached: BTreeMap::from([(11, 1)]),
            ..FishPoolSave::default()
        };

        let plan = plan_refresh(&row, &table, 12, &mut save, &[], &mut lowest);
        assert_eq!(plan.add, BTreeMap::from([(11, 3)]));
        assert_eq!(save.cached, BTreeMap::from([(11, 3)]));

        let mut night = FishPoolSave::default();
        let plan = plan_refresh(&row, &table, 22, &mut night, &[], &mut lowest);
        assert!(plan.add.is_empty());
    }

    fn sighting(distance: f32, feature: Option<(f32, f32)>) -> Sighting {
        Sighting {
            distance,
            flee_range: 1.0,
            attract_range: 5.0,
            calm: true,
            feature: feature.map(|(weight, bonus_range)| FishBaitFeature {
                feature_tag: 9201,
                weight,
                bonus_range,
            }),
        }
    }

    #[test]
    fn a_cast_shocks_fish_in_flee_range_and_chooses_the_least_weighted_distance() {
        let sightings = [
            sighting(0.5, Some((1.0, 1.0))),
            sighting(4.0, Some((1.0, 1.0))),
            sighting(3.0, Some((1.0, 1.0))),
            sighting(9.0, Some((1.0, 1.0))),
        ];

        let cast = filter_fish(&sightings, true);
        assert_eq!(
            cast,
            Filtered {
                chosen: Some(2),
                attract: vec![1],
                flee: vec![0],
            }
        );
        let wait = filter_fish(&sightings, false);
        assert_eq!((wait.chosen, wait.flee.len()), (Some(0), 0));
    }

    #[test]
    fn a_zero_weight_attracts_without_choosing_and_a_shocked_fish_is_ignored() {
        let mut shocked = sighting(2.0, Some((1.0, 1.0)));
        shocked.calm = false;
        let sightings = [
            sighting(2.0, Some((0.0, 1.0))),
            shocked,
            sighting(2.0, None),
            sighting(6.0, Some((1.0, 1.5))),
        ];

        let filtered = filter_fish(&sightings, true);
        assert_eq!(
            filtered,
            Filtered {
                chosen: Some(3),
                attract: vec![0],
                flee: Vec::new(),
            }
        );
    }

    #[test]
    fn the_daily_count_turns_at_four_in_the_morning() {
        let zone = TimeZone::default();
        let day = 86_400 * 20_000;
        let three_am = day + 3 * 3600;
        let five_am = day + 5 * 3600;
        let next_three_am = day + 27 * 3600;

        assert!(!same_day(zone, three_am, five_am));
        assert!(same_day(zone, five_am, next_three_am));
    }

    #[test]
    fn fishing_rules_read_the_7_2_const_slots_in_the_agent_order() {
        let row = ConstValueRow {
            name: FISHING.to_owned(),
            value: ["10", "10", "30", "50", "1", ""]
                .map(str::to_owned)
                .to_vec(),
        };
        let values = ConstValues::from_rows("ConstValueExcelConfigData.json", vec![row]).unwrap();

        assert_eq!(
            FishingRules::from_const_values(&values),
            Some(FishingRules::default())
        );
    }
}
