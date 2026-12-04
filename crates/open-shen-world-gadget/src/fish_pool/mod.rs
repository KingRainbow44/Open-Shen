//! Fish pools and their fish, official `FishPoolComp` and `MonsterFishComp`.

mod angler;
mod stock;
mod upkeep;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, ScriptEvent};
use open_shen_proto::game::{
    FishBattleResult, FishPoolInfo, SceneEntityInfo, SceneFishInfo, VisionType, scene_entity_info,
    scene_gadget_info, scene_monster_info,
};
use open_shen_resources::{ConstValues, FishStockType, ResourcePack};
use open_shen_types::{EntityId, ItemId, MonsterId, Uid, Vec3};
use open_shen_world_combat::CreatureHurt;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::ids::InScene;
use tracing::{debug, warn};

use crate::gadget::{Gadget, MISS, now_s};
use crate::state::set_state;
use angler::exit_pool;
use upkeep::{disperse, refresh_daily, tick};

pub use angler::{
    begin_battle, bite, cast, cast_by_gm, check_battle_end, check_bite, check_enter,
    empty_after_catch, enter, exit, finish_battle, start, take_catch,
};

const TICK_EVERY: Duration = Duration::from_secs(1);
const STATE_EMPTY: u32 = 202;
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

/// One of a pool's fish in the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PoolFish {
    entity: Entity,
    id: EntityId,
    fish: Fish,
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

/// Every exit, so the seam restores the team this pool's enter swapped (official `recoverAvatar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnglerExited {
    pub uid: Uid,
    pub pool: Entity,
    pub pool_id: u32,
}

impl Event for AnglerExited {}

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
        .map(|fish| fish.entity)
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
fn live_fish(world: &World, pool: Entity) -> Vec<PoolFish> {
    let Some(held) = world.get::<FishPool>(pool) else {
        return Vec::new();
    };
    let mut live: Vec<PoolFish> = held
        .fish
        .iter()
        .filter_map(|entity| {
            Some(PoolFish {
                entity: *entity,
                id: world.get::<InScene>(*entity)?.id,
                fish: *world.get::<Fish>(*entity)?,
            })
        })
        .collect();
    live.sort_by_key(|fish| fish.id.raw());

    live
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
    use open_shen_resources::ConstValueRow;

    use super::*;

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
