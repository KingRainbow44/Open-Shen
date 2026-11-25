//! Official `PlayerWatcherComp`'s collectors: the skill window, the 1 s interval flags, records.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MotionState;
use open_shen_resources::{AbilityState, FeatureTagGroups, WatcherTriggerType};
use open_shen_types::Vec3;
use tracing::warn;

use crate::api::{Step, apply};
use crate::input::{WatcherEvent, feed};
use crate::state::{WatcherId, WatcherIndex, Watchers};

/// Official `SkillStatCollector::refreshQueue` keeps this much behind the newest cast.
const SKILL_WINDOW_MS: u64 = 15_000;
/// Official `isNeedTriggerWatcher`: the watchers hear only of a window holding more than this.
const SKILL_TRIGGER_ABOVE: u32 = 2;
/// Official `UseEnergySkillNumTimeLimitWatcher` steps at most once per this.
const SKILL_STEP_EVERY_MS: u64 = 15_000;
const INTERVAL_MS: u64 = 1_000;
const INTERVAL: Duration = Duration::from_millis(INTERVAL_MS);
/// Official `tryTriggerFlyAndDashWatcher` raises a running dash or fly record at most this often.
const MOTION_RECORD_EVERY_MS: u64 = 2_000;
/// Official `ElementReactionStatCollector::refreshQueue` keeps this much behind the newest.
const REACTION_WINDOW_MS: u64 = 2_000;
const REACTION_TRIGGER_ABOVE: usize = 2;
/// Official's three time limit watchers step at most once per this.
const REACTION_STEP_EVERY_MS: u64 = 2_000;
/// Official `updateStat` counts a reaction as damage only above this drop.
const REACTION_DAMAGE_ABOVE: f32 = 0.01;
const REACTION_KINDS: [WatcherTriggerType; 3] = [
    WatcherTriggerType::ElementReactionTimelimitNum,
    WatcherTriggerType::ElementReactionTimelimitKillNum,
    WatcherTriggerType::ElementReactionTimelimitDamageNum,
];
/// Official `ALLOW_ABILITY_NAME_SET`: the only abilities whose hits the interval keeps.
const HURT_BY_ABILITIES: [&str; 1] = ["SceneObj_Storm_Lightning"];

/// Official `SkillStatCollector`; runtime only, as are the watchers' last steps.
#[derive(Component, Debug, Default)]
pub(crate) struct SkillStats {
    casts: VecDeque<(u64, bool)>,
    last_stepped: BTreeMap<WatcherId, u64>,
}

impl SkillStats {
    /// Official `addEntry`: drops casts more than 15 s older than this one; the energy count.
    fn add(&mut self, at_ms: u64, is_energy: bool) -> u32 {
        self.casts.push_back((at_ms, is_energy));
        let oldest = at_ms.saturating_sub(SKILL_WINDOW_MS);
        self.casts.retain(|&(cast_ms, _)| cast_ms >= oldest);

        let energy = self
            .casts
            .iter()
            .filter(|&&(_, is_energy)| is_energy)
            .count();
        u32::try_from(energy).unwrap_or(u32::MAX)
    }
}

/// Official `triggerSkill`, then `UseEnergySkillNumTimeLimitWatcher`: p0 the energy skills.
pub fn skill_used(world: &mut World, player: Entity, is_energy: bool) {
    let now = game_ms(world, player);
    let mut entity = world.entity_mut(player);
    let count = entity
        .entry::<SkillStats>()
        .or_default()
        .into_mut()
        .add(now, is_energy);
    if count <= SKILL_TRIGGER_ABOVE {
        return;
    }

    let kind = WatcherTriggerType::UseEnergySkillNumTimelimit;
    let ids = world
        .get::<WatcherIndex>(player)
        .map(|index| index.ids(kind))
        .unwrap_or_default();
    for id in ids {
        let need = world
            .get::<Watchers>(player)
            .and_then(|watchers| watchers.active.get(&id))
            .and_then(|state| state.config.param(0));
        if need.is_none_or(|need| need > count) {
            continue;
        }

        let Some(mut stats) = world.get_mut::<SkillStats>(player) else {
            return;
        };
        let last = stats.last_stepped.get(&id).copied().unwrap_or(0);
        if now.saturating_sub(last) < SKILL_STEP_EVERY_MS {
            continue;
        }
        stats.last_stepped.insert(id, now);
        apply(world, player, id, Step::Add(1));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ReactionEntry {
    at_ms: u64,
    reaction: u32,
    target: Entity,
    drop_hp: f32,
    is_kill: bool,
}

/// Official `ElementReactionStatCollector`; runtime only, as are the watchers' last steps.
#[derive(Component, Debug, Default)]
pub(crate) struct ReactionStats {
    entries: VecDeque<ReactionEntry>,
    last_stepped: BTreeMap<WatcherId, u64>,
}

impl ReactionStats {
    /// Official `addEntry` and `refreshQueue`; whether the watchers should hear of the window.
    fn add(&mut self, entry: ReactionEntry) -> bool {
        self.entries.push_back(entry);
        let oldest = entry.at_ms.saturating_sub(REACTION_WINDOW_MS);
        self.entries.retain(|kept| kept.at_ms >= oldest);

        self.entries.len() > REACTION_TRIGGER_ABOVE
    }

    /// Official `ElementReactionStat`'s sets: the distinct targets of `reaction` the kind counts.
    fn targets(&self, kind: WatcherTriggerType, reaction: u32) -> u32 {
        let counts = |entry: &ReactionEntry| {
            entry.reaction == reaction
                && match kind {
                    WatcherTriggerType::ElementReactionTimelimitKillNum => entry.is_kill,
                    WatcherTriggerType::ElementReactionTimelimitDamageNum => {
                        entry.drop_hp > REACTION_DAMAGE_ABOVE
                    }
                    _ => true,
                }
        };

        // Yes, this is O(n^2). n is the reactions of 2 s.
        let mut distinct = 0;
        for (at, entry) in self.entries.iter().enumerate() {
            let earlier = |seen: &ReactionEntry| seen.target == entry.target && counts(seen);
            if counts(entry) && !self.entries.range(..at).any(earlier) {
                distinct += 1;
            }
        }
        distinct
    }

    /// Official `tryUpdateProgressImpl`: p0 `type:num` pairs, each needing num distinct targets.
    fn holds(&self, kind: WatcherTriggerType, pairs: &str) -> bool {
        pairs.split(',').all(|pair| {
            let Some((reaction, num)) = pair.split_once(':') else {
                return false;
            };
            let (Ok(reaction), Ok(num)) = (reaction.trim().parse(), num.trim().parse::<u32>())
            else {
                return false;
            };
            num == 0 || self.targets(kind, reaction) >= num
        })
    }
}

/// Official `triggerElementReaction`; `reaction` is the 3.4 `ElementReactionType` code.
pub fn element_reaction(
    world: &mut World,
    player: Entity,
    reaction: u32,
    target: Entity,
    drop_hp: f32,
    is_kill: bool,
) {
    let Some(index) = world.get::<WatcherIndex>(player) else {
        return;
    };
    if !REACTION_KINDS.iter().any(|&kind| index.holds(kind)) {
        return;
    }

    let now = game_ms(world, player);
    let entry = ReactionEntry {
        at_ms: now,
        reaction,
        target,
        drop_hp,
        is_kill,
    };
    let mut entity = world.entity_mut(player);
    if !entity
        .entry::<ReactionStats>()
        .or_default()
        .into_mut()
        .add(entry)
    {
        return;
    }

    for kind in REACTION_KINDS {
        let ids = world
            .get::<WatcherIndex>(player)
            .map(|index| index.ids(kind))
            .unwrap_or_default();
        for id in ids {
            step_reaction(world, player, kind, id, now);
        }
    }
}

fn step_reaction(
    world: &mut World,
    player: Entity,
    kind: WatcherTriggerType,
    id: WatcherId,
    now: u64,
) {
    let Some(stats) = world.get::<ReactionStats>(player) else {
        return;
    };
    let last = stats.last_stepped.get(&id).copied().unwrap_or(0);
    if now < last.saturating_add(REACTION_STEP_EVERY_MS) {
        return;
    }

    let holds = world
        .get::<Watchers>(player)
        .and_then(|watchers| watchers.active.get(&id))
        .is_some_and(|state| stats.holds(kind, &state.config.params[0]));
    if !holds {
        return;
    }

    if let Some(mut stats) = world.get_mut::<ReactionStats>(player) {
        stats.last_stepped.insert(id, now);
    }
    apply(world, player, id, Step::Add(1));
}

/// Official `is_*_in_last_time_interval_`, in the order the timer reports them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Activity {
    Fly,
    Dash,
    Climb,
    Hurt,
}

/// What happened since the last 1 s tick; runtime only.
#[derive(Component, Debug, Default)]
pub(crate) struct Interval {
    last_tick_ms: u64,
    marks: BTreeSet<Activity>,
    /// 3.4 `AbilityState` bits, official `cur_avatar_ability_state_in_last_time_interval_set_`.
    states: BTreeSet<u32>,
    hurt_by: BTreeSet<&'static str>,
    timer: Option<TimerId>,
}

impl Interval {
    /// Official `triggerAndResetStatusInLastTimeInterval`: nothing until 1 s since the last.
    fn take(&mut self, now_ms: u64) -> Vec<WatcherEvent> {
        if now_ms < self.last_tick_ms.saturating_add(INTERVAL_MS) {
            return Vec::new();
        }
        self.last_tick_ms = now_ms;

        let marks = std::mem::take(&mut self.marks);
        let mut events: Vec<_> = marks.into_iter().map(WatcherEvent::Interval).collect();
        if !self.states.is_empty() {
            let codes = std::mem::take(&mut self.states).into_iter().collect();
            events.push(WatcherEvent::IntervalAbilityStates { codes });
        }
        let hurt_by = std::mem::take(&mut self.hurt_by);
        events.extend(hurt_by.into_iter().map(WatcherEvent::IntervalHurtByAbility));
        events
    }
}

pub fn mark(world: &mut World, player: Entity, activity: Activity) {
    let mut entity = world.entity_mut(player);
    let mut interval = entity.entry::<Interval>().or_default().into_mut();
    interval.marks.insert(activity);
}

/// Official `recordCurAvatarAbilityState`; a state with no known 3.4 bit reaches no watcher.
pub fn mark_ability_state(world: &mut World, player: Entity, state: AbilityState) {
    let Some(code) = state_code(state) else {
        return;
    };
    let mut entity = world.entity_mut(player);
    let mut interval = entity.entry::<Interval>().or_default().into_mut();
    interval.states.insert(code);
}

/// Official `tryRecordCurAvatarHurtByAbility`, for a damaging hit on the player's avatar.
pub fn hurt_by_ability(world: &mut World, player: Entity, ability: &str) {
    let Some(&name) = HURT_BY_ABILITIES.iter().find(|&&name| name == ability) else {
        return;
    };
    let mut entity = world.entity_mut(player);
    let mut interval = entity.entry::<Interval>().or_default().into_mut();
    interval.hurt_by.insert(name);
}

/// 3.4's `ConfigElementType` name table; later states and those above 32 bits have none.
pub fn state_code(state: AbilityState) -> Option<u32> {
    let code = match state {
        AbilityState::Invincible => 0x1,
        AbilityState::DenyLockOn => 0x2,
        AbilityState::IsGhostToAllied => 0x4,
        AbilityState::IsGhostToEnemy => 0x8,
        AbilityState::ElementBurning => 0x10,
        AbilityState::ElementWet => 0x20,
        AbilityState::ElementFrozen => 0x80,
        AbilityState::LockHP => 0x200,
        AbilityState::IgnoreTriggerBullet => 0x400,
        AbilityState::ElementShock => 0x800,
        AbilityState::Struggle => 0x1000,
        AbilityState::ElementRock => 0x2000,
        AbilityState::ElementIce => 0x8000,
        AbilityState::ElementFreeze => 0x1_0000,
        AbilityState::AttackUp => 0x2_0000,
        AbilityState::DefenseUp => 0x4_0000,
        AbilityState::SpeedUp => 0x8_0000,
        AbilityState::DefenseDown => 0x10_0000,
        AbilityState::SpeedDown => 0x20_0000,
        AbilityState::ElementWind => 0x40_0000,
        AbilityState::ElementElectric => 0x80_0000,
        AbilityState::ElementFire => 0x100_0000,
        AbilityState::NoHeal => 0x200_0000,
        AbilityState::Limbo => 0x400_0000,
        AbilityState::MuteTaunt => 0x800_0000,
        AbilityState::ElementPetrifaction => 0x1000_0000,
        AbilityState::IgnoreAddEnergy => 0x4000_0000,
        AbilityState::ElementGrass => 0x8000_0000,
        _ => return None,
    };
    Some(code)
}

/// Official `onLogin` starts the 1 s player timer, once.
pub(crate) fn start_interval(world: &mut World, player: Entity) {
    let running = world
        .get::<Interval>(player)
        .is_some_and(|interval| interval.timer.is_some());
    if running {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: INTERVAL,
        repeat: Repeat::Every(INTERVAL),
        owner: player,
        callback: interval_tick,
        payload: 0,
    };
    let timer = match schedule(world, spec) {
        Ok(timer) => timer,
        Err(error) => {
            warn!("watcher interval timer of {player} not started: {error}");
            return;
        }
    };
    let mut entity = world.entity_mut(player);
    entity.entry::<Interval>().or_default().into_mut().timer = Some(timer);
}

fn interval_tick(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let late_ms = u64::try_from(fired.late.as_millis()).unwrap_or(u64::MAX);
    // Due time, not read time: a tick firing less late than the last would skip a whole second.
    let due_ms = game_ms(world, player).saturating_sub(late_ms);
    let events = match world.get_mut::<Interval>(player) {
        Some(mut interval) => interval.take(due_ms),
        None => return,
    };
    for event in events {
        feed(world, player, &event);
    }
}

/// Official `RecordValue`; saved, and each only ever rises.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Records {
    pub max_dash_ms: f32,
    pub max_fly_ms: f32,
    pub max_fly_distance: f32,
    pub max_critical_damage: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    DashTime,
    FlyTime,
    FlyDistance,
    CriticalDamage,
}

impl Records {
    pub fn get(&self, record: Record) -> f32 {
        match record {
            Record::DashTime => self.max_dash_ms,
            Record::FlyTime => self.max_fly_ms,
            Record::FlyDistance => self.max_fly_distance,
            Record::CriticalDamage => self.max_critical_damage,
        }
    }

    fn slot(&mut self, record: Record) -> &mut f32 {
        match record {
            Record::DashTime => &mut self.max_dash_ms,
            Record::FlyTime => &mut self.max_fly_ms,
            Record::FlyDistance => &mut self.max_fly_distance,
            Record::CriticalDamage => &mut self.max_critical_damage,
        }
    }
}

/// Official `tryUpdateDashRecord`.
pub fn raise_dash(world: &mut World, player: Entity, dash_ms: u32) {
    raise(world, player, Record::DashTime, dash_ms as f32);
}

/// Official `tryUpdateFlyRecord`; callers skip it while the player is in a transfer.
pub fn raise_fly(world: &mut World, player: Entity, fly_ms: u32, distance: f32) {
    raise(world, player, Record::FlyTime, fly_ms as f32);
    raise(world, player, Record::FlyDistance, distance);
}

const LONGEST_IGNORED_HOLD_MS: u64 = 2_999;

/// Official `triggerAbilityStatePassTime`: only a hold above 2999 ms with a 3.4 bit counts.
pub fn ability_state_passed(
    world: &mut World,
    player: Entity,
    state: AbilityState,
    pass_time_ms: u64,
) {
    if pass_time_ms <= LONGEST_IGNORED_HOLD_MS {
        return;
    }
    let Some(state) = state_code(state) else {
        return;
    };
    feed(
        world,
        player,
        &WatcherEvent::AbilityStatePassed {
            state,
            pass_time_ms,
        },
    );
}

/// Official `tryUpdateMaxCriticalDamage`; callers keep to critical hits on monsters, not animals.
pub fn raise_critical_damage(world: &mut World, player: Entity, damage: f32) {
    raise(world, player, Record::CriticalDamage, damage);
}

/// 3.4 keeps it in a function static; the one tag every 7.2 animal and fish carries.
pub const ANIMAL_FEATURE_TAG_ID: u32 = 9001;

/// Official `TxtConfigMgr::isMonsterAnimal`, given the monster row's feature tag group.
pub fn is_animal(feature_tags: &FeatureTagGroups, feature_tag_group_id: u32) -> bool {
    feature_tags
        .tags(feature_tag_group_id)
        .contains(&ANIMAL_FEATURE_TAG_ID)
}

/// Only a strictly larger value is kept and told to the watchers.
fn raise(world: &mut World, player: Entity, record: Record, value: f32) {
    let Some(mut watchers) = world.get_mut::<Watchers>(player) else {
        return;
    };
    let slot = watchers.records.slot(record);
    if value <= *slot {
        return;
    }
    *slot = value;
    feed(world, player, &WatcherEvent::RecordRaised(record));
}

/// One accepted motion change of an avatar, as world-combat saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionStep {
    /// The state the client sent.
    pub sent: MotionState,
    /// The kept state before and after; equal for a state official never keeps.
    pub from: MotionState,
    pub to: MotionState,
    /// World-combat's dash flag after this move, official `setIsInDash`.
    pub in_dash: bool,
    pub pos: Vec3,
    pub now_ms: u64,
    pub in_transfer: bool,
}

/// Official `Avatar`'s dash and fly bookkeeping, on the avatar entity; runtime only.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MotionTimes {
    in_dash: bool,
    in_fly: bool,
    dash_start_ms: u64,
    fly_start_ms: u64,
    fly_start: Vec3,
    dash_recorded_ms: u64,
    fly_recorded_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum MotionEffect {
    Mark(Activity),
    Dash { ms: u32 },
    Fly { ms: u32, distance: f32 },
}

impl MotionTimes {
    /// Official `setMotionState`'s watcher half, `setIsInDash`, `setIsInFly`, then the 2 s raise.
    fn step(&mut self, step: &MotionStep) -> Vec<MotionEffect> {
        let now = step.now_ms;
        let mut effects = Vec::new();
        if step.sent == MotionState::DASH_BEFORE_SHAKE {
            effects.push(MotionEffect::Mark(Activity::Dash));
        }
        let climbing = matches!(step.to, MotionState::CLIMB | MotionState::CLIMB_JUMP);
        if step.from != step.to && climbing {
            effects.push(MotionEffect::Mark(Activity::Climb));
        }

        if step.in_dash != self.in_dash {
            self.in_dash = step.in_dash;
            if step.in_dash {
                self.dash_start_ms = now;
                self.dash_recorded_ms = now;
                effects.push(MotionEffect::Mark(Activity::Dash));
            } else {
                let ms = elapsed_ms(now, self.dash_start_ms);
                effects.push(MotionEffect::Dash { ms });
            }
        }

        let in_fly = if step.from == step.to {
            self.in_fly
        } else {
            is_gliding(step.to)
        };
        if in_fly != self.in_fly {
            self.in_fly = in_fly;
            if in_fly {
                self.fly_start_ms = now;
                self.fly_recorded_ms = now;
                self.fly_start = step.pos;
                effects.push(MotionEffect::Mark(Activity::Fly));
            } else {
                effects.push(self.fly_so_far(step));
            }
        }

        if self.in_dash && now > self.dash_recorded_ms.saturating_add(MOTION_RECORD_EVERY_MS) {
            self.dash_recorded_ms = now;
            let ms = elapsed_ms(now, self.dash_start_ms);
            effects.push(MotionEffect::Dash { ms });
        }
        if self.in_fly && now > self.fly_recorded_ms.saturating_add(MOTION_RECORD_EVERY_MS) {
            self.fly_recorded_ms = now;
            effects.push(self.fly_so_far(step));
        }
        effects
    }

    fn fly_so_far(&self, step: &MotionStep) -> MotionEffect {
        MotionEffect::Fly {
            ms: elapsed_ms(step.now_ms, self.fly_start_ms),
            distance: distance(self.fly_start, step.pos),
        }
    }
}

/// Official `Avatar::setMotionState` past its accept check, for the avatar's owner.
pub fn motion_changed(world: &mut World, player: Entity, avatar: Entity, step: MotionStep) {
    let mut times = world
        .get::<MotionTimes>(avatar)
        .copied()
        .unwrap_or_default();
    let effects = times.step(&step);
    world.entity_mut(avatar).insert(times);

    for effect in effects {
        match effect {
            MotionEffect::Mark(activity) => mark(world, player, activity),
            MotionEffect::Dash { ms } => raise_dash(world, player, ms),
            MotionEffect::Fly { .. } if step.in_transfer => {}
            MotionEffect::Fly { ms, distance } => raise_fly(world, player, ms, distance),
        }
    }
}

/// Official `getPlayerTimeMs`.
fn game_ms(world: &World, player: Entity) -> u64 {
    world
        .get::<PausableClock>(player)
        .map_or(0, PausableClock::now_ms)
}

fn elapsed_ms(now_ms: u64, since_ms: u64) -> u32 {
    u32::try_from(now_ms.saturating_sub(since_ms)).unwrap_or(u32::MAX)
}

fn distance(from: Vec3, to: Vec3) -> f32 {
    let (x, y, z) = (to.x - from.x, to.y - from.y, to.z - from.z);
    (x * x + y * y + z * z).sqrt()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::FeatureTagGroupRow;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::state::WatcherKind;
    use crate::testing::{Harness, config};

    const ENERGY: WatcherId = WatcherId::new(WatcherKind::Achievement, 82061);
    const DASH: WatcherId = WatcherId::new(WatcherKind::Achievement, 81022);
    const FLY: WatcherId = WatcherId::new(WatcherKind::Achievement, 81021);

    fn at_game_ms(harness: &mut Harness, game_ms: u64) {
        let clock = PausableClock::new(game_ms, UnixMillis(0));
        harness.world.entity_mut(harness.player).insert(clock);
    }

    fn cast_at(harness: &mut Harness, game_ms: u64, is_energy: bool) {
        at_game_ms(harness, game_ms);
        harness.run(|world, player| skill_used(world, player, is_energy));
    }

    fn step(sent: MotionState, from: MotionState, to: MotionState, now_ms: u64) -> MotionStep {
        MotionStep {
            sent,
            from,
            to,
            in_dash: false,
            pos: Vec3::default(),
            now_ms,
            in_transfer: false,
        }
    }

    #[test]
    fn the_skill_window_keeps_15_s_behind_the_newest_cast() {
        let mut stats = SkillStats::default();

        assert_eq!(stats.add(0, true), 1);
        assert_eq!(stats.add(10_000, true), 2);
        assert_eq!(stats.add(15_000, false), 2);
        assert_eq!(stats.add(15_001, true), 2);
    }

    #[test]
    fn the_energy_watcher_steps_once_per_15_s_while_the_window_holds_its_count() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::UseEnergySkillNumTimelimit,
            ["3", "", "", "", ""],
            9,
        );
        let greedy = WatcherId::new(WatcherKind::Achievement, 82062);
        harness.add(ENERGY, &watcher);
        harness.add(
            greedy,
            &config(
                WatcherTriggerType::UseEnergySkillNumTimelimit,
                ["5", "", "", "", ""],
                9,
            ),
        );

        cast_at(&mut harness, 20_000, true);
        cast_at(&mut harness, 20_000, false);
        cast_at(&mut harness, 20_000, true);
        cast_at(&mut harness, 20_000, true);
        assert_eq!(harness.progress(ENERGY).unwrap().cur, 1);
        cast_at(&mut harness, 21_000, true);
        assert_eq!(harness.progress(ENERGY).unwrap().cur, 1);
        cast_at(&mut harness, 36_000, true);
        cast_at(&mut harness, 36_000, true);

        assert_eq!(harness.progress(ENERGY).unwrap().cur, 2);
        assert_eq!(harness.progress(greedy).unwrap().cur, 0);
    }

    fn react(harness: &mut Harness, game_ms: u64, reaction: u32, target: Entity, drop_hp: f32) {
        at_game_ms(harness, game_ms);
        let is_kill = drop_hp >= 50.0;
        harness.run(|world, player| {
            element_reaction(world, player, reaction, target, drop_hp, is_kill);
        });
    }

    fn entry(at_ms: u64, target: Entity) -> ReactionEntry {
        ReactionEntry {
            at_ms,
            reaction: 8,
            target,
            drop_hp: 0.0,
            is_kill: false,
        }
    }

    #[test]
    fn the_reaction_window_keeps_2_s_behind_the_newest_and_wakes_above_2() {
        let mut stats = ReactionStats::default();
        let target = Entity::PLACEHOLDER;

        assert!(!stats.add(entry(0, target)));
        assert!(!stats.add(entry(1_000, target)));
        assert!(stats.add(entry(2_000, target)));
        assert!(!stats.add(entry(4_001, target)));
        assert_eq!(stats.entries.len(), 1);
    }

    #[test]
    fn each_reaction_kind_counts_distinct_targets_and_steps_once_per_2_s() {
        let mut harness = Harness::new();
        let kind = |id| WatcherId::new(WatcherKind::Achievement, id);
        let (freeze, swirl, kill, damage) = (kind(82025), kind(82022), kind(82028), kind(99_001));
        let watchers = [
            (
                freeze,
                WatcherTriggerType::ElementReactionTimelimitNum,
                "8:4",
            ),
            (
                swirl,
                WatcherTriggerType::ElementReactionTimelimitNum,
                "17:1,18:1,19:1,20:1",
            ),
            (
                kill,
                WatcherTriggerType::ElementReactionTimelimitKillNum,
                "16:4",
            ),
            (
                damage,
                WatcherTriggerType::ElementReactionTimelimitDamageNum,
                "16:2",
            ),
        ];
        for (id, trigger, pairs) in watchers {
            harness.add(id, &config(trigger, [pairs, "", "", "", ""], 9));
        }
        let targets: Vec<_> = (0..5).map(|_| harness.world.spawn_empty().id()).collect();

        for &target in &targets[..4] {
            react(&mut harness, 10_000, 8, target, 0.0);
        }
        react(&mut harness, 10_500, 8, targets[0], 0.0);
        react(&mut harness, 11_000, 16, targets[0], 0.005);
        react(&mut harness, 11_000, 16, targets[0], 30.0);
        react(&mut harness, 11_000, 16, targets[1], 30.0);
        for reaction in 17..=20 {
            react(&mut harness, 11_000, reaction, targets[2], 0.0);
        }
        assert_eq!(harness.progress(freeze).unwrap().cur, 1);
        assert_eq!(harness.progress(damage).unwrap().cur, 1);
        assert_eq!(harness.progress(swirl).unwrap().cur, 1);

        react(&mut harness, 12_500, 8, targets[4], 0.0);
        for &target in &targets[..4] {
            react(&mut harness, 13_000, 16, target, 60.0);
        }

        assert_eq!(harness.progress(freeze).unwrap().cur, 1);
        assert_eq!(harness.progress(kill).unwrap().cur, 1);
        assert_eq!(harness.progress(damage).unwrap().cur, 2);
    }

    #[test]
    fn a_player_with_no_reaction_watcher_keeps_no_window() {
        let mut harness = Harness::new();
        harness.add(
            ENERGY,
            &config(
                WatcherTriggerType::UseEnergySkillNumTimelimit,
                ["3", "", "", "", ""],
                9,
            ),
        );
        let target = harness.world.spawn_empty().id();

        react(&mut harness, 10_000, 8, target, 0.0);

        assert!(harness.world.get::<ReactionStats>(harness.player).is_none());
    }

    #[test]
    fn the_interval_keeps_only_an_allowed_ability_s_hit() {
        let mut harness = Harness::new();

        harness.run(|world, player| {
            hurt_by_ability(world, player, "SceneObj_Storm_Lightning");
            hurt_by_ability(world, player, "ClimateAbility_Cold");
        });

        let mut interval = harness.world.get_mut::<Interval>(harness.player).unwrap();
        assert_eq!(
            interval.take(1_000),
            [WatcherEvent::IntervalHurtByAbility(
                "SceneObj_Storm_Lightning"
            )]
        );
    }

    #[test]
    fn the_interval_reports_each_mark_a_second_after_the_last_report_then_clears() {
        let mut interval = Interval::default();
        interval.marks.extend([Activity::Hurt, Activity::Fly]);
        interval.states.insert(0x1_0000);

        assert!(interval.take(999).is_empty());
        assert_eq!(
            interval.take(1_000),
            [
                WatcherEvent::Interval(Activity::Fly),
                WatcherEvent::Interval(Activity::Hurt),
                WatcherEvent::IntervalAbilityStates {
                    codes: vec![0x1_0000]
                },
            ]
        );
        interval.marks.insert(Activity::Climb);
        assert!(interval.take(1_999).is_empty());
        assert_eq!(
            interval.take(2_000),
            [WatcherEvent::Interval(Activity::Climb)]
        );
    }

    #[test]
    fn the_interval_timer_reports_on_every_tick_however_late_each_one_fires() {
        let mut harness = Harness::new();
        harness.login();
        let wall_start = harness.world.resource::<WallClock>().now();

        for fired_at_ms in [1_001, 2_000, 3_001, 4_000] {
            harness
                .run(|world, player| mark_ability_state(world, player, AbilityState::ElementIce));
            harness
                .world
                .resource_mut::<WallClock>()
                .set(UnixMillis(wall_start.0 + fired_at_ms));
            advance_clocks(&mut harness.world);
            fire_due(&mut harness.world, &mut |_| {});

            let interval = harness.world.get::<Interval>(harness.player).unwrap();
            assert!(
                interval.states.is_empty(),
                "tick at {fired_at_ms} ms kept its states"
            );
        }
    }

    #[test]
    fn each_ability_state_takes_its_bit_from_the_3_4_name_table() {
        assert_eq!(state_code(AbilityState::Invincible), Some(1));
        assert_eq!(state_code(AbilityState::ElementWet), Some(0x20));
        assert_eq!(state_code(AbilityState::ElementFrozen), Some(0x80));
        assert_eq!(state_code(AbilityState::LockHP), Some(0x200));
        assert_eq!(state_code(AbilityState::ElementIce), Some(0x8000));
        assert_eq!(state_code(AbilityState::ElementFreeze), Some(0x1_0000));
        assert_eq!(state_code(AbilityState::ElementWind), Some(0x40_0000));
        assert_eq!(state_code(AbilityState::ElementElectric), Some(0x80_0000));
        assert_eq!(state_code(AbilityState::ElementFire), Some(0x100_0000));
        assert_eq!(state_code(AbilityState::NoHeal), Some(0x200_0000));
        assert_eq!(state_code(AbilityState::ElementGrass), Some(0x8000_0000));
        assert_eq!(state_code(AbilityState::ElementOverdose), None);
        assert_eq!(state_code(AbilityState::NyxState), None);
    }

    #[test]
    fn the_critical_damage_record_keeps_only_a_larger_hit_and_its_watcher_follows() {
        let mut harness = Harness::new();
        let critical = WatcherId::new(WatcherKind::Achievement, 81030);
        harness.add(
            critical,
            &config(
                WatcherTriggerType::MaxCriticalDamage,
                ["", "", "", "", ""],
                10_000,
            ),
        );
        assert_eq!(harness.progress(critical).unwrap().cur, 0);

        harness.run(|world, player| raise_critical_damage(world, player, 1_200.5));
        harness.run(|world, player| raise_critical_damage(world, player, 900.0));

        assert_eq!(harness.progress(critical).unwrap().cur, 1_200);
        let records = harness
            .world
            .get::<Watchers>(harness.player)
            .unwrap()
            .records;
        assert_eq!(records.max_critical_damage, 1_200.5);
    }

    #[test]
    fn a_monster_is_an_animal_only_with_feature_tag_9001() {
        let row = |group_id, tag_ids| FeatureTagGroupRow { group_id, tag_ids };
        let rows = vec![row(1, vec![9004, 9001]), row(2, vec![9004, 9200])];
        let tags = FeatureTagGroups::from_rows("groups", rows).unwrap();

        assert!(is_animal(&tags, 1));
        assert!(!is_animal(&tags, 2));
        assert!(!is_animal(&tags, 3));
    }

    #[test]
    fn a_record_keeps_only_a_strictly_larger_value() {
        let mut harness = Harness::new();
        harness.add(
            DASH,
            &config(
                WatcherTriggerType::MaxDashTime,
                ["", "", "", "", ""],
                15_000,
            ),
        );

        harness.run(|world, player| raise_dash(world, player, 5_000));
        harness.run(|world, player| raise_dash(world, player, 3_000));

        assert_eq!(harness.progress(DASH).unwrap().cur, 5_000);
        let records = harness
            .world
            .get::<Watchers>(harness.player)
            .unwrap()
            .records;
        assert_eq!(records.max_dash_ms, 5_000.0);
    }

    #[test]
    fn a_dash_raises_its_record_when_it_stops_and_every_2_s_while_it_runs() {
        let mut times = MotionTimes::default();
        let dash = MotionStep {
            in_dash: true,
            ..step(
                MotionState::DASH,
                MotionState::RUN,
                MotionState::DASH,
                1_000,
            )
        };
        let jump = MotionStep {
            in_dash: true,
            ..step(
                MotionState::JUMP,
                MotionState::DASH,
                MotionState::JUMP,
                3_500,
            )
        };
        let run = step(MotionState::RUN, MotionState::JUMP, MotionState::RUN, 4_000);

        assert_eq!(times.step(&dash), [MotionEffect::Mark(Activity::Dash)]);
        assert_eq!(times.step(&jump), [MotionEffect::Dash { ms: 2_500 }]);
        assert_eq!(times.step(&run), [MotionEffect::Dash { ms: 3_000 }]);
    }

    #[test]
    fn climbing_and_a_dash_start_shake_mark_their_activity() {
        let mut times = MotionTimes::default();
        let climb = step(
            MotionState::CLIMB,
            MotionState::RUN,
            MotionState::CLIMB,
            500,
        );
        let shake = step(
            MotionState::DASH_BEFORE_SHAKE,
            MotionState::RUN,
            MotionState::DASH_BEFORE_SHAKE,
            600,
        );
        let notify = step(MotionState::NOTIFY, MotionState::RUN, MotionState::RUN, 700);

        assert_eq!(times.step(&climb), [MotionEffect::Mark(Activity::Climb)]);
        assert_eq!(times.step(&shake), [MotionEffect::Mark(Activity::Dash)]);
        assert!(times.step(&notify).is_empty());
    }

    #[test]
    fn a_glide_raises_the_fly_records_by_its_time_and_straight_distance() {
        let mut times = MotionTimes::default();
        let take_off = MotionStep {
            pos: Vec3::new(0.0, 300.0, 0.0),
            ..step(MotionState::FLY, MotionState::DROP, MotionState::FLY, 1_000)
        };
        let land = MotionStep {
            pos: Vec3::new(30.0, 300.0, 40.0),
            ..step(
                MotionState::DROP,
                MotionState::FLY,
                MotionState::DROP,
                2_500,
            )
        };

        assert_eq!(times.step(&take_off), [MotionEffect::Mark(Activity::Fly)]);
        assert_eq!(
            times.step(&land),
            [MotionEffect::Fly {
                ms: 1_500,
                distance: 50.0
            }]
        );
    }

    #[test]
    fn a_glide_in_the_7_2_split_states_raises_the_fly_records_once_it_lands() {
        let mut times = MotionTimes::default();
        let take_off = MotionStep {
            pos: Vec3::new(0.0, 300.0, 0.0),
            ..step(
                MotionState::FLY_SLOW,
                MotionState::DROP,
                MotionState::FLY_SLOW,
                1_000,
            )
        };
        let speed_up = step(
            MotionState::FLY_FAST,
            MotionState::FLY_SLOW,
            MotionState::FLY_FAST,
            1_500,
        );
        let land = MotionStep {
            pos: Vec3::new(30.0, 300.0, 40.0),
            ..step(
                MotionState::LAND_SPEED,
                MotionState::FLY_FAST,
                MotionState::DROP,
                2_500,
            )
        };

        assert_eq!(times.step(&take_off), [MotionEffect::Mark(Activity::Fly)]);
        assert!(times.step(&speed_up).is_empty());
        assert_eq!(
            times.step(&land),
            [MotionEffect::Fly {
                ms: 1_500,
                distance: 50.0
            }]
        );
    }

    #[test]
    fn a_glide_ending_in_a_transfer_keeps_the_fly_records() {
        let mut harness = Harness::new();
        harness.add(
            FLY,
            &config(WatcherTriggerType::MaxFlyTime, ["", "", "", "", ""], 80_000),
        );
        let avatar = harness.world.spawn_empty().id();
        let take_off = step(MotionState::FLY, MotionState::DROP, MotionState::FLY, 1_000);
        let land = MotionStep {
            in_transfer: true,
            ..step(
                MotionState::DROP,
                MotionState::FLY,
                MotionState::DROP,
                9_000,
            )
        };

        harness.run(|world, player| motion_changed(world, player, avatar, take_off));
        harness.run(|world, player| motion_changed(world, player, avatar, land));

        assert_eq!(harness.progress(FLY).unwrap().cur, 0);
    }
}
