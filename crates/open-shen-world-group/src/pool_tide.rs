use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{MonsterPoolScript, MonsterScript, PointScript, ScriptEvent, Vm};
use open_shen_types::{ConfigId, EntityId, SceneId};
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::Group;
use crate::spawn::{RemoveMode, SpawnSource, remove_member, spawn_member_with_values};
use crate::tide::{TideState, live_monster_configs};

/// Official `findMonsterPoolByPoolId` reads the main world scene's pools only.
pub const POOL_SCENE: SceneId = SceneId(3);

/// Official `PoolMonsterTideComp::checkAndAddTideMonster` caps one death refill at this.
const MAX_SPAWNS_PER_FILL: usize = 32;

/// Official `PoolMonsterTideComp`'s scene timer, which checks every timer tide.
const FILL_CHECK_EVERY: Duration = Duration::from_secs(1);

/// By pool id, from `POOL_SCENE`'s `monster.pool.lua`.
#[derive(Resource, Clone, Debug, Default)]
pub struct MonsterPools(pub Arc<BTreeMap<u32, MonsterPoolScript>>);

/// By tide index.
#[derive(Component, Debug, Default)]
pub struct PoolMonsterTides(pub(crate) BTreeMap<u32, PoolMonsterTide>);

/// The group's fill check runs while it holds a timer tide.
#[derive(Component, Debug)]
pub struct PoolFillTimer;

#[derive(Clone, Debug, PartialEq)]
pub struct PoolMonsterTide {
    /// Pool monsters already bound to group points.
    pub candidates: Vec<MonsterScript>,
    pub total: u32,
    pub min_alive: u32,
    pub max_alive: u32,
    pub values: BTreeMap<String, f32>,
    pub fill: PoolFill,
    /// Wall clock, official `getNowMs`; a pause shifts it by its length.
    pub last_fill_ms: u64,
    pub paused_ms: u64,
    pub created: u32,
    /// Refills that spawned at least one monster.
    pub fills: u32,
    pub alive: BTreeMap<ConfigId, (Entity, Option<EntityId>)>,
    pub next: usize,
    pub state: TideState,
}

/// Official `monster_pool_id`: `Group::toBin` saves no monster carrying one.
#[derive(Component, Debug)]
pub struct FromMonsterPool;

/// Official `PoolMonsterTideFillType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolFill {
    /// Below `min_alive` after a death, at most `MAX_SPAWNS_PER_FILL` at once.
    OnDeath,
    /// Every `every_s` seconds whatever is alive, at most `count` at once; a death never refills.
    OnTimer { every_s: u32, count: u32 },
}

impl PoolMonsterTide {
    /// Official `resumeMonsterTide`: a timer tide refills only once due, the pause not counted.
    pub(crate) fn resumed(&mut self, now_ms: u64) -> bool {
        if self.fill == PoolFill::OnDeath {
            return true;
        }

        self.last_fill_ms += now_ms.saturating_sub(self.paused_ms);
        let due = self.fill_due(now_ms);
        if due {
            self.last_fill_ms = now_ms;
        }
        due
    }

    fn fill_due(&self, now_ms: u64) -> bool {
        match self.fill {
            PoolFill::OnDeath => false,
            PoolFill::OnTimer { every_s, .. } => {
                now_ms >= self.last_fill_ms + 1000 * u64::from(every_s)
            }
        }
    }
}

/// Which group points a pool monster may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointFilter {
    Tag(u32),
    /// Any point sharing a tag bit with the monster.
    BitMatch,
    Any,
}

impl PointFilter {
    fn admits(self, point: &PointScript, monster: &MonsterScript) -> bool {
        match self {
            Self::Tag(tag) => point.tag == tag,
            Self::BitMatch => point.tag & monster.tag != 0,
            Self::Any => true,
        }
    }
}

/// `ScriptLib.AutoPoolMonsterTide` after its pool pick.
#[derive(Clone, Debug, PartialEq)]
pub struct PoolTideSpec {
    pub pool: u32,
    /// Replaces every pool monster's affixes when not empty.
    pub affix: Vec<u32>,
    pub filter: PointFilter,
    /// Points by config id; otherwise script order.
    pub ordered: bool,
    pub total: u32,
    pub min_alive: u32,
    pub max_alive: u32,
    pub values: BTreeMap<String, f32>,
    pub fill: PoolFill,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PoolPlan {
    /// Indexes into `candidates`.
    pub picks: Vec<usize>,
    pub next: usize,
    pub finish: bool,
}

/// Empty when the file is missing or broken; the `Vm` logs why.
pub fn load_monster_pools(vm: &mut Vm) -> MonsterPools {
    let pools = vm.load_monster_pools(POOL_SCENE).unwrap_or_default();
    let by_id = pools.into_iter().map(|pool| (pool.pool_id, pool)).collect();
    MonsterPools(Arc::new(by_id))
}

/// Each pool monster takes the first free point it admits; one with none is left out.
pub(crate) fn pool_candidates(
    monsters: &[MonsterScript],
    points: &[PointScript],
    occupied: &BTreeSet<ConfigId>,
    spec: &PoolTideSpec,
) -> Vec<MonsterScript> {
    let mut free: Vec<&PointScript> = points
        .iter()
        .filter(|point| !occupied.contains(&point.config_id))
        .collect();
    if spec.ordered {
        free.sort_by_key(|point| point.config_id);
    }

    let mut candidates = Vec::new();
    for monster in monsters {
        let Some(at) = free
            .iter()
            .position(|point| spec.filter.admits(point, monster))
        else {
            continue;
        };
        let point = free.remove(at);
        // Official's fresh `MonsterParam` leaves out the pool row's drop and guest ban.
        let mut candidate = MonsterScript {
            config_id: point.config_id,
            pos: point.pos,
            rot: point.rot,
            drop_id: None,
            drop_tag: None,
            guest_ban_drop: 0,
            ..monster.clone()
        };
        if !spec.affix.is_empty() {
            candidate.affix = spec.affix.clone();
        }
        candidates.push(candidate);
    }

    candidates
}

/// Official `checkAndAddTideMonster`: round robin past ids a live monster holds.
pub(crate) fn pool_fill_plan(tide: &PoolMonsterTide, taken: &BTreeSet<ConfigId>) -> PoolPlan {
    let mut plan = PoolPlan {
        picks: Vec::new(),
        next: tide.next,
        finish: false,
    };
    let below_min = tide.alive.len() < usize::try_from(tide.min_alive).unwrap_or(usize::MAX);
    let (open, cap) = match tide.fill {
        PoolFill::OnDeath => (below_min, MAX_SPAWNS_PER_FILL),
        PoolFill::OnTimer { count, .. } => (true, usize::try_from(count).unwrap_or(usize::MAX)),
    };
    if tide.state != TideState::Running || !open || tide.candidates.is_empty() {
        return plan;
    }

    let count = tide.candidates.len();
    let max_alive = usize::try_from(tide.max_alive).unwrap_or(usize::MAX);
    let (mut alive, mut created) = (tide.alive.len(), tide.created);
    while alive < max_alive && plan.picks.len() < cap {
        if created >= tide.total {
            plan.finish = true;
            break;
        }
        let free = (0..count)
            .map(|delta| (plan.next + delta) % count)
            .find(|index| {
                !plan.picks.contains(index) && !taken.contains(&tide.candidates[*index].config_id)
            });
        let Some(index) = free else {
            break;
        };
        plan.picks.push(index);
        plan.next = (index + 1) % count;
        alive += 1;
        created += 1;
    }

    plan
}

/// Official `AutoPoolMonsterTide` from the pool on: refuses a held index or too few points.
pub fn start_pool_tide(
    world: &mut World,
    group: Entity,
    index: u32,
    spec: PoolTideSpec,
) -> Result<(), GroupError> {
    let pools = world
        .get_resource::<MonsterPools>()
        .map(|pools| pools.0.clone())
        .unwrap_or_default();
    let pool = pools
        .get(&spec.pool)
        .ok_or(GroupError::NoMonsterPool(spec.pool))?;
    let script = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .script
        .clone();
    let tides = world
        .get::<PoolMonsterTides>(group)
        .ok_or(GroupError::NotAGroup(group))?;

    let occupied = tides
        .0
        .values()
        .flat_map(|tide| tide.alive.keys().copied())
        .collect();
    let candidates = pool_candidates(&pool.monsters, &script.points, &occupied, &spec);
    let too_few = !usize::try_from(spec.max_alive).is_ok_and(|max| max <= candidates.len());
    if candidates.is_empty() || too_few {
        return Err(GroupError::PoolTooSmall {
            needed: spec.max_alive,
            found: candidates.len(),
        });
    }
    if tides.0.contains_key(&index) {
        return Err(GroupError::TideExists(group, index));
    }
    if spec.fill != PoolFill::OnDeath && world.get::<PoolFillTimer>(group).is_none() {
        schedule(world, fill_timer(world, group)?)?;
        world.entity_mut(group).insert(PoolFillTimer);
    }

    let tide = PoolMonsterTide {
        candidates,
        total: spec.total,
        min_alive: spec.min_alive,
        max_alive: spec.max_alive,
        values: spec.values,
        fill: spec.fill,
        last_fill_ms: world.resource::<WallClock>().now().0,
        paused_ms: 0,
        created: 0,
        fills: 0,
        alive: BTreeMap::new(),
        next: 0,
        state: TideState::Running,
    };
    if let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) {
        tides.0.insert(index, tide);
    }
    fill(world, group, index);

    Ok(())
}

/// Official `finishPoolMonsterTide`: a no-op for a missing or finished tide.
pub fn finish_pool_tide(world: &mut World, group: Entity, index: u32) {
    let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) else {
        return;
    };
    let Some(tide) = tides.0.get_mut(&index) else {
        return;
    };
    if tide.state == TideState::Finished {
        return;
    }

    tide.state = TideState::Finished;
    let gone = gone(tide);
    let empty = tide.alive.is_empty();
    if empty {
        tides.0.remove(&index);
    }

    raise_tide(
        world,
        group,
        EventType::PoolMonsterTideOver,
        index,
        None,
        gone,
        0,
    );
}

/// Official `delMonsterTide`: its monsters leave with no event.
pub fn clear_pool_tide(world: &mut World, group: Entity, index: u32) {
    let Some(tide) = world
        .get_mut::<PoolMonsterTides>(group)
        .and_then(|mut tides| tides.0.remove(&index))
    else {
        return;
    };

    for (member, _) in tide.alive.into_values() {
        remove_member(world, member, RemoveMode::Silent);
    }
}

pub fn pause_pool_tide(world: &mut World, group: Entity, index: u32) -> bool {
    let now = world.resource::<WallClock>().now().0;
    let Some(mut tide) = tide_in_state(world, group, index, TideState::Running) else {
        return false;
    };

    tide.state = TideState::Paused;
    tide.paused_ms = now;

    true
}

/// Official `resumeMonsterTide`: a death tide refills at once, a timer tide once it is due.
pub fn resume_pool_tide(world: &mut World, group: Entity, index: u32) -> bool {
    let now = world.resource::<WallClock>().now().0;
    let Some(mut tide) = tide_in_state(world, group, index, TideState::Paused) else {
        return false;
    };

    tide.state = TideState::Running;
    if tide.resumed(now) {
        fill(world, group, index);
    }

    true
}

fn tide_in_state(
    world: &mut World,
    group: Entity,
    index: u32,
    state: TideState,
) -> Option<Mut<'_, PoolMonsterTide>> {
    let tides = world.get_mut::<PoolMonsterTides>(group)?;
    Mut::filter_map_unchanged(tides, |tides| {
        tides.0.get_mut(&index).filter(|tide| tide.state == state)
    })
}

fn fill_timer(world: &World, group: Entity) -> Result<TimerSpec, GroupError> {
    let scene = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .scene;
    Ok(TimerSpec {
        clock: Clock::Game(scene),
        delay: FILL_CHECK_EVERY,
        repeat: Repeat::Every(FILL_CHECK_EVERY),
        owner: group,
        callback: on_fill_timer,
        payload: 0,
    })
}

/// Official `onTimer`; the check stops with the group's last timer tide.
fn on_fill_timer(world: &mut World, fired: Fired) {
    let group = fired.owner;
    let now = world.resource::<WallClock>().now().0;
    let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) else {
        return;
    };
    if tides.0.values().all(|tide| tide.fill == PoolFill::OnDeath) {
        cancel(world, fired.id);
        world.entity_mut(group).remove::<PoolFillTimer>();
        return;
    }

    let mut due = Vec::new();
    for (index, tide) in &mut tides.0 {
        if tide.state == TideState::Running && tide.fill_due(now) {
            tide.last_fill_ms = now;
            due.push(*index);
        }
    }

    for index in due {
        fill(world, group, index);
    }
}

/// A pool monster's death raises `POOL_MONSTER_TIDE_DIE`, even while paused.
pub(crate) fn on_pool_member_died(world: &mut World, group: Entity, member: Entity) {
    let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) else {
        return;
    };
    let found = tides.0.iter_mut().find_map(|(index, tide)| {
        let (config, (_, id)) = tide
            .alive
            .iter()
            .find(|(_, (entity, _))| *entity == member)
            .map(|(config, held)| (*config, *held))?;
        tide.alive.remove(&config);
        let refill = tide.state == TideState::Running && tide.fill == PoolFill::OnDeath;
        let done = tide.state == TideState::Finished && tide.alive.is_empty();
        Some((*index, id, gone(tide), refill, done))
    });
    let Some((index, id, gone, refill, done)) = found else {
        return;
    };
    if done {
        tides.0.remove(&index);
    }

    raise_tide(
        world,
        group,
        EventType::PoolMonsterTideDie,
        index,
        id,
        gone,
        0,
    );
    if refill {
        fill(world, group, index);
    }
}

/// Official `monster_count - alive`: every member created that is no longer alive.
fn gone(tide: &PoolMonsterTide) -> u32 {
    tide.created.saturating_sub(tide.alive.len() as u32)
}

fn fill(world: &mut World, group: Entity, index: u32) {
    let Some(tide) = world
        .get::<PoolMonsterTides>(group)
        .and_then(|tides| tides.0.get(&index))
    else {
        return;
    };
    let plan = pool_fill_plan(tide, &live_monster_configs(world, group));
    let candidates: Vec<MonsterScript> = plan
        .picks
        .iter()
        .map(|pick| tide.candidates[*pick].clone())
        .collect();
    let values = tide.values.clone();
    if let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group)
        && let Some(tide) = tides.0.get_mut(&index)
    {
        tide.next = plan.next;
    }

    let mut first = true;
    for candidate in &candidates {
        let source = SpawnSource::PoolMonster(candidate);
        let spawned = spawn_member_with_values(world, group, candidate.level, source, &values);
        let entity = match spawned {
            Ok(entity) => entity,
            Err(error) => {
                warn!("pool tide {index}: {error}");
                return;
            }
        };
        world.entity_mut(entity).insert(FromMonsterPool);
        let id = world.get::<InScene>(entity).map(|in_scene| in_scene.id);
        let Some(mut tides) = world.get_mut::<PoolMonsterTides>(group) else {
            return;
        };
        let Some(tide) = tides.0.get_mut(&index) else {
            return;
        };
        tide.alive.insert(candidate.config_id, (entity, id));
        tide.created += 1;
        if first {
            tide.fills += 1;
            first = false;
        }
        let (created, fills) = (tide.created, tide.fills);
        raise_tide(
            world,
            group,
            EventType::PoolMonsterTideCreate,
            index,
            id,
            created,
            fills,
        );
    }

    if plan.finish {
        finish_pool_tide(world, group, index);
    }
}

fn raise_tide(
    world: &mut World,
    group: Entity,
    kind: EventType,
    index: u32,
    source_eid: Option<EntityId>,
    param1: u32,
    param2: u32,
) {
    let evt = ScriptEvent {
        source_name: index.to_string(),
        source_eid,
        param1: param1.into(),
        param2: param2.into(),
        ..ScriptEvent::default()
    };
    raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

#[cfg(test)]
mod tests {
    use open_shen_types::{MonsterId, Vec3};

    use super::*;
    use crate::load::GroupLoadConfig;
    use crate::testing::{Harness, Setup};

    fn monster(id: u32, tag: u32) -> MonsterScript {
        MonsterScript {
            config_id: ConfigId(0),
            monster_id: MonsterId(id),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            level: 1,
            area_id: None,
            room: 0,
            drop_id: Some(5),
            drop_tag: None,
            pose_id: None,
            affix: vec![7],
            is_oneoff: false,
            persistent: false,
            disable_wander: false,
            is_elite: false,
            is_light_config: false,
            title_id: None,
            special_name_id: None,
            ai_config_id: None,
            vision_level: None,
            tag,
            kill_score: 0,
            guest_ban_drop: 0,
            ban_excel_drop: false,
            climate_area_id: 0,
            mark_flag: 0,
        }
    }

    fn point(config: u32, tag: u32) -> PointScript {
        PointScript {
            config_id: ConfigId(config),
            pos: Vec3::new(config as f32, 0.0, 0.0),
            rot: Vec3::new(0.0, config as f32, 0.0),
            tag,
        }
    }

    fn spec(filter: PointFilter, ordered: bool, affix: &[u32]) -> PoolTideSpec {
        PoolTideSpec {
            pool: 1,
            affix: affix.to_vec(),
            filter,
            ordered,
            total: 0,
            min_alive: 0,
            max_alive: 0,
            values: BTreeMap::new(),
            fill: PoolFill::OnDeath,
        }
    }

    fn bound(candidates: &[MonsterScript]) -> Vec<(u32, u32)> {
        candidates
            .iter()
            .map(|monster| (monster.monster_id.0, monster.config_id.0))
            .collect()
    }

    #[test]
    fn pool_candidates_bind_each_monster_to_the_first_free_point_it_admits() {
        let monsters = [monster(1, 1), monster(2, 2), monster(3, 4)];
        let points = [point(13, 2), point(10, 1), point(11, 2), point(12, 3)];
        let occupied = BTreeSet::from([ConfigId(13)]);

        let bits = pool_candidates(
            &monsters,
            &points,
            &occupied,
            &spec(PointFilter::BitMatch, false, &[]),
        );
        let tag = pool_candidates(
            &monsters,
            &points,
            &occupied,
            &spec(PointFilter::Tag(2), false, &[]),
        );
        let ordered = pool_candidates(
            &monsters,
            &points,
            &BTreeSet::new(),
            &spec(PointFilter::Any, true, &[9]),
        );

        assert_eq!(bound(&bits), [(1, 10), (2, 11)]);
        assert_eq!(bound(&tag), [(1, 11)]);
        assert_eq!(bound(&ordered), [(1, 10), (2, 11), (3, 12)]);
        let first = &ordered[0];
        assert_eq!(
            (first.pos, first.rot),
            (Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 10.0, 0.0))
        );
        assert_eq!(
            (first.affix.as_slice(), first.drop_id),
            ([9].as_slice(), None)
        );
        assert_eq!(bits[0].affix, [7]);
    }

    #[test]
    fn pool_candidates_leave_the_pool_rows_guest_ban_off() {
        let banned = MonsterScript {
            guest_ban_drop: 63,
            ..monster(1, 0)
        };

        let candidates = pool_candidates(
            &[banned],
            &[point(10, 0)],
            &BTreeSet::new(),
            &spec(PointFilter::Any, false, &[]),
        );

        assert_eq!(candidates[0].guest_ban_drop, 0);
    }

    fn tide(candidates: u32, total: u32, min_alive: u32, max_alive: u32) -> PoolMonsterTide {
        let candidates = (1..=candidates)
            .map(|config| MonsterScript {
                config_id: ConfigId(config),
                ..monster(1, 0)
            })
            .collect();
        PoolMonsterTide {
            candidates,
            total,
            min_alive,
            max_alive,
            values: BTreeMap::new(),
            fill: PoolFill::OnDeath,
            last_fill_ms: 0,
            paused_ms: 0,
            created: 0,
            fills: 0,
            alive: BTreeMap::new(),
            next: 0,
            state: TideState::Running,
        }
    }

    #[test]
    fn pool_fill_plan_fills_to_max_past_taken_ids_and_finishes_at_the_total() {
        let fresh = tide(4, 10, 2, 3);
        let taken = BTreeSet::from([ConfigId(2)]);
        assert_eq!(
            pool_fill_plan(&fresh, &taken),
            PoolPlan {
                picks: vec![0, 2, 3],
                next: 0,
                finish: false
            }
        );

        let mut full = tide(4, 10, 2, 3);
        full.alive.insert(ConfigId(1), (Entity::PLACEHOLDER, None));
        full.alive.insert(ConfigId(2), (Entity::PLACEHOLDER, None));
        assert!(pool_fill_plan(&full, &BTreeSet::new()).picks.is_empty());

        let mut ending = tide(4, 3, 2, 3);
        ending.created = 2;
        ending.next = 3;
        assert_eq!(
            pool_fill_plan(&ending, &BTreeSet::new()),
            PoolPlan {
                picks: vec![3],
                next: 0,
                finish: true
            }
        );

        let endless = tide(4, 0, 1, 3);
        assert_eq!(
            pool_fill_plan(&endless, &BTreeSet::new()),
            PoolPlan {
                picks: vec![],
                next: 0,
                finish: true
            }
        );

        let mut paused = tide(4, 10, 2, 3);
        paused.state = TideState::Paused;
        assert!(pool_fill_plan(&paused, &BTreeSet::new()).picks.is_empty());
    }

    #[test]
    fn pool_fill_plan_on_a_timer_skips_the_min_gate_and_caps_at_the_fill_count() {
        let mut timed = tide(4, 10, 1, 3);
        timed.fill = PoolFill::OnTimer {
            every_s: 10,
            count: 2,
        };
        timed.alive.insert(ConfigId(4), (Entity::PLACEHOLDER, None));
        assert_eq!(pool_fill_plan(&timed, &BTreeSet::new()).picks, [0, 1]);

        timed.created = 9;
        let ending = pool_fill_plan(&timed, &BTreeSet::new());
        assert_eq!((ending.picks, ending.finish), (vec![0], true));
    }

    #[test]
    fn a_resumed_timer_tide_does_not_count_its_pause_towards_the_next_fill() {
        let mut timed = tide(2, 10, 1, 1);
        timed.fill = PoolFill::OnTimer {
            every_s: 60,
            count: 1,
        };
        timed.last_fill_ms = 1_000;
        timed.paused_ms = 31_000;
        assert!(!timed.resumed(70_000));
        assert_eq!(timed.last_fill_ms, 40_000);

        timed.last_fill_ms = 0;
        timed.paused_ms = 61_000;
        assert!(timed.resumed(62_000));
        assert_eq!(timed.last_fill_ms, 62_000);

        let mut on_death = tide(2, 10, 1, 1);
        assert!(on_death.resumed(5_000));
    }

    const POOLED: &str = r#"
points = {
    { config_id = 21, pos = { x = 150, y = 0, z = 150 }, tag = 2 },
    { config_id = 22, pos = { x = 152, y = 0, z = 150 }, tag = 2 },
    { config_id = 23, pos = { x = 154, y = 0, z = 150 }, tag = 2 },
}
triggers = {
    { config_id = 11, name = "create", event = EventType.EVENT_POOL_MONSTER_TIDE_CREATE, source = "1", action = "action_create", trigger_count = 0 },
    { config_id = 12, name = "die", event = EventType.EVENT_POOL_MONSTER_TIDE_DIE, source = "1", action = "action_die", trigger_count = 0 },
    { config_id = 13, name = "over", event = EventType.EVENT_POOL_MONSTER_TIDE_OVER, source = "1", action = "action_over", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "create", "die", "over" }, rand_weight = 100 } }
function action_create(context, evt) Record(context, "create " .. evt.param1 .. " " .. evt.param2) end
function action_die(context, evt) Record(context, "die " .. evt.param1) end
function action_over(context, evt) Record(context, "over " .. evt.param1) end
"#;

    fn pooled_group() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), POOLED)],
            config: GroupLoadConfig {
                unload_delay: Duration::from_secs(3600),
                ..GroupLoadConfig::default()
            },
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let pool = MonsterPoolScript {
            pool_id: 5,
            monsters: vec![monster(1, 2), monster(2, 2), monster(3, 2)],
        };
        harness
            .world
            .insert_resource(MonsterPools(Arc::new(BTreeMap::from([(5, pool)]))));
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        harness.log();
        (harness, group)
    }

    fn pool_spec(total: u32, min_alive: u32, max_alive: u32) -> PoolTideSpec {
        PoolTideSpec {
            pool: 5,
            total,
            min_alive,
            max_alive,
            ..spec(PointFilter::Tag(2), false, &[])
        }
    }

    fn alive(harness: &Harness, group: Entity) -> Vec<Entity> {
        harness.world.get::<PoolMonsterTides>(group).unwrap().0[&1]
            .alive
            .values()
            .map(|(entity, _)| *entity)
            .collect()
    }

    fn tide_log(harness: &mut Harness) -> Vec<String> {
        harness
            .log()
            .into_iter()
            .filter(|line| line.starts_with("7 "))
            .collect()
    }

    #[test]
    fn a_pool_tide_refills_on_death_finishes_at_its_total_and_goes_with_its_last_monster() {
        let (mut harness, group) = pooled_group();
        start_pool_tide(&mut harness.world, group, 1, pool_spec(3, 2, 2)).unwrap();
        harness.settle();
        let first = alive(&harness, group)[0];
        harness.kill(first);
        for _ in 0..2 {
            let member = alive(&harness, group)[0];
            harness.kill(member);
        }

        assert_eq!(
            tide_log(&mut harness),
            [
                "7 create 1 1",
                "7 create 2 1",
                "7 die 1",
                "7 create 3 2",
                "7 die 2",
                "7 over 2",
                "7 die 3",
            ]
        );
        let tides = &harness.world.get::<PoolMonsterTides>(group).unwrap().0;
        assert!(tides.is_empty());
    }

    #[test]
    fn a_timer_pool_tide_fills_on_its_timer_only_and_drops_the_timer_once_gone() {
        let (mut harness, group) = pooled_group();
        let spec = PoolTideSpec {
            fill: PoolFill::OnTimer {
                every_s: 10,
                count: 1,
            },
            ..pool_spec(3, 2, 2)
        };
        start_pool_tide(&mut harness.world, group, 1, spec).unwrap();
        harness.settle();
        harness.advance(Duration::from_secs(9));
        let early = alive(&harness, group).len();
        harness.advance(Duration::from_secs(1));
        let first = alive(&harness, group)[0];
        harness.kill(first);
        let after_death = alive(&harness, group).len();
        harness.advance(Duration::from_secs(10));
        let second = alive(&harness, group)[0];
        harness.kill(second);
        harness.advance(Duration::from_secs(10));
        let last = alive(&harness, group)[0];
        harness.kill(last);
        harness.advance(Duration::from_secs(1));

        assert_eq!((early, after_death), (1, 1));
        assert_eq!(
            tide_log(&mut harness),
            [
                "7 create 1 1",
                "7 create 2 2",
                "7 die 1",
                "7 create 3 3",
                "7 die 2",
                "7 over 2",
                "7 die 3",
            ]
        );
        assert!(harness.world.get::<PoolFillTimer>(group).is_none());
    }

    #[test]
    fn a_pool_tide_refuses_a_held_index_and_more_alive_than_it_has_points() {
        let (mut harness, group) = pooled_group();
        let short = start_pool_tide(&mut harness.world, group, 1, pool_spec(3, 1, 4));
        let unknown = start_pool_tide(
            &mut harness.world,
            group,
            1,
            PoolTideSpec {
                pool: 6,
                ..pool_spec(3, 1, 1)
            },
        );
        start_pool_tide(&mut harness.world, group, 1, pool_spec(3, 1, 1)).unwrap();
        let held = start_pool_tide(&mut harness.world, group, 1, pool_spec(3, 1, 1));
        // Tide 1 holds one of the three points.
        let taken = start_pool_tide(&mut harness.world, group, 2, pool_spec(3, 1, 3));

        assert!(matches!(short, Err(GroupError::PoolTooSmall { .. })));
        assert!(matches!(unknown, Err(GroupError::NoMonsterPool(6))));
        assert!(matches!(held, Err(GroupError::TideExists(_, 1))));
        assert!(matches!(taken, Err(GroupError::PoolTooSmall { .. })));
    }

    #[test]
    fn a_paused_pool_tide_raises_die_but_refills_only_once_resumed() {
        let (mut harness, group) = pooled_group();
        start_pool_tide(&mut harness.world, group, 1, pool_spec(0, 1, 1)).unwrap();
        start_pool_tide(&mut harness.world, group, 2, pool_spec(5, 1, 1)).unwrap();
        harness.settle();
        tide_log(&mut harness);
        assert!(pause_pool_tide(&mut harness.world, group, 2));
        assert!(!pause_pool_tide(&mut harness.world, group, 2));
        let member = harness.world.get::<PoolMonsterTides>(group).unwrap().0[&2]
            .alive
            .values()
            .next()
            .unwrap()
            .0;
        harness.kill(member);
        let paused = harness.world.get::<PoolMonsterTides>(group).unwrap().0[&2]
            .alive
            .len();
        assert!(resume_pool_tide(&mut harness.world, group, 2));
        assert!(!resume_pool_tide(&mut harness.world, group, 2));

        let tides = &harness.world.get::<PoolMonsterTides>(group).unwrap().0;
        assert!(!tides.contains_key(&1));
        assert_eq!((paused, tides[&2].alive.len(), tides[&2].fills), (0, 1, 2));
    }

    #[test]
    fn clearing_a_pool_tide_removes_its_monsters_with_no_event() {
        let (mut harness, group) = pooled_group();
        start_pool_tide(&mut harness.world, group, 1, pool_spec(5, 2, 2)).unwrap();
        harness.settle();
        harness.log();

        clear_pool_tide(&mut harness.world, group, 1);
        clear_pool_tide(&mut harness.world, group, 1);
        harness.settle();

        let log = harness.log();
        assert_eq!(log.len(), 2);
        assert!(log.iter().all(|line| line.starts_with("remove Silent")));
        assert!(
            harness
                .world
                .get::<PoolMonsterTides>(group)
                .unwrap()
                .0
                .is_empty()
        );
        start_pool_tide(&mut harness.world, group, 1, pool_spec(5, 3, 3)).unwrap();
    }
}
