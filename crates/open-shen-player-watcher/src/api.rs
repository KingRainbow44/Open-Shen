//! What owners call: add and remove their watchers, read progress, report leaf triggers.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::Retcode;
use open_shen_resources::{WatcherTriggerType, reward};
use open_shen_types::RewardId;
use tracing::{debug, error};

use crate::client;
use crate::event::WatcherProgressed;
use crate::global;
use crate::state::{
    Announced, Saved, WatcherConfig, WatcherId, WatcherIndex, WatcherKind, WatcherProgress,
    WatcherState, WatcherStatus, Watchers,
};
use crate::table::{Cx, RefreshFn, TriggerMode, handler};

/// `Add` saturates at `u32::MAX`, not the target: official progress runs past it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Add(u32),
    /// Official `subProgress`, floored at 0.
    Sub(u32),
    Set(u32),
    Max(u32),
    /// Official `var_map_.emplace(key, 0)`, then `cur` set to `then` when given.
    Mark {
        key: u32,
        then: Option<u32>,
    },
    /// Official `var_map_[key] = value`, then `cur` set to `then` when given.
    Var {
        key: u32,
        value: i32,
        then: Option<u32>,
    },
}

impl Step {
    fn apply(self, cur: u32) -> u32 {
        match self {
            Self::Add(delta) => cur.saturating_add(delta),
            Self::Sub(delta) => cur.saturating_sub(delta),
            Self::Set(value) => value,
            Self::Max(value) => cur.max(value),
            Self::Mark { then, .. } | Self::Var { then, .. } => then.unwrap_or(cur),
        }
    }
}

/// Leaf refreshes by kind; this crate cannot read the leaf's records itself.
#[derive(Resource, Default)]
struct LeafRefreshes(BTreeMap<WatcherTriggerType, RefreshFn>);

/// Official `RefreshableServerWatcher` for a `Leaf` kind, run on add while unfinished.
pub fn set_leaf_refresh(world: &mut World, kind: WatcherTriggerType, refresh: RefreshFn) {
    let mut refreshes = world.get_resource_or_init::<LeafRefreshes>();
    refreshes.0.insert(kind, refresh);
}

/// Idempotent: a second add with the same config keeps progress; another config is ignored.
pub fn add(world: &mut World, player: Entity, id: WatcherId, config: &WatcherConfig) {
    if insert(world, player, id, config, None) {
        client::announce_added(world, player, id);
    }
}

/// Official `addWatcher` with `initial_progress`: one not live starts at `cur`, not its save.
pub fn add_from(
    world: &mut World,
    player: Entity,
    id: WatcherId,
    config: &WatcherConfig,
    cur: u32,
) {
    if insert(world, player, id, config, Some(cur)) {
        client::announce_added(world, player, id);
    }
}

/// `add` for each, with the combat ability grants redone once at the end, not per combat watcher.
pub fn add_all(
    world: &mut World,
    player: Entity,
    watchers: impl IntoIterator<Item = (WatcherId, WatcherConfig)>,
) {
    client::holding_grants(world, player, |world| {
        for (id, config) in watchers {
            add(world, player, id, &config);
        }
    });
}

/// Official `addWatcher` minus the notify; true when new, and a finished one fires at once.
pub(crate) fn insert(
    world: &mut World,
    player: Entity,
    id: WatcherId,
    config: &WatcherConfig,
    start: Option<u32>,
) -> bool {
    let now = world.get_resource::<WallClock>().map(WallClock::now);
    let mut entity = world.entity_mut(player);
    let mut watchers = entity.entry::<Watchers>().or_default().into_mut();
    if let Some(live) = watchers.active.get(&id) {
        if *live.config != *config {
            error!("watcher {id:?} is live with another config; the new one was ignored");
        }
        return false;
    }
    let (saved, added_at) = match (start, watchers.dormant.remove(&id)) {
        (Some(cur), _) => (
            Saved {
                cur,
                ..Saved::default()
            },
            now,
        ),
        (None, Some(saved)) => (saved, None),
        (None, None) => (Saved::default(), now),
    };
    let state = WatcherState {
        config: Arc::new(config.clone()),
        cur: saved.cur,
        vars: saved.vars,
        added_at,
    };
    let finished = state.is_finished();
    watchers.active.insert(id, state);
    if let Some(kind) = config.trigger.known() {
        let mut index = entity.entry::<WatcherIndex>().or_default().into_mut();
        index.0.entry(kind).or_default().insert(id);
    }
    if config.trigger.known() == Some(WatcherTriggerType::CombatConfigCommon) {
        client::refresh_ability_groups(world, player);
    }

    if finished {
        progressed(world, player, id);
    } else {
        refresh(world, player, id);
    }
    true
}

/// Official `refreshProgress`, run on add while the watcher is unfinished.
pub(crate) fn refresh(world: &mut World, player: Entity, id: WatcherId) {
    let Some(state) = live(world, player, id) else {
        return;
    };
    if state.is_finished() {
        return;
    }
    let Some(kind) = state.config.trigger.known() else {
        return;
    };
    let refresh = match handler(kind).map(|handler| &handler.mode) {
        Some(TriggerMode::Server {
            refresh: Some(refresh),
            ..
        }) => *refresh,
        Some(TriggerMode::Leaf) => {
            let installed = world.get_resource::<LeafRefreshes>();
            let Some(&refresh) = installed.and_then(|refreshes| refreshes.0.get(&kind)) else {
                return;
            };
            refresh
        }
        _ => return,
    };
    let cx = Cx {
        world,
        player,
        cur: state.cur,
        vars: &state.vars,
    };
    if let Some(step) = refresh(&cx, &state.config) {
        apply(world, player, id, step);
    }
}

/// Official `delWatcherAndNotify`; the progress goes with it.
pub fn remove(world: &mut World, player: Entity, id: WatcherId) {
    if take(world, player, id).is_some() {
        client::announce_removed(world, player, id);
    }
}

/// Official `delWatcher`: gone with no `WatcherChangeNotify`, and a dormant save with it.
pub fn delete(world: &mut World, player: Entity, id: WatcherId) {
    take(world, player, id);
    if let Some(mut watchers) = world.get_mut::<Watchers>(player) {
        watchers.dormant.remove(&id);
    }
}

/// `delete` for every watcher of `kind` the player holds, live or dormant.
pub fn delete_kind(world: &mut World, player: Entity, kind: WatcherKind) {
    let Some(watchers) = world.get::<Watchers>(player) else {
        return;
    };
    let held: Vec<WatcherId> = watchers
        .active
        .keys()
        .chain(watchers.dormant.keys())
        .filter(|id| id.kind == kind)
        .copied()
        .collect();

    for id in held {
        delete(world, player, id);
    }
}

/// Unindexes a live watcher and returns its progress.
pub(crate) fn take(world: &mut World, player: Entity, id: WatcherId) -> Option<Saved> {
    let mut entity = world.get_entity_mut(player).ok()?;
    let mut watchers = entity.get_mut::<Watchers>()?;
    let state = watchers.active.remove(&id)?;
    let kind = state.config.trigger.known();
    if let Some(kind) = kind
        && let Some(mut index) = entity.get_mut::<WatcherIndex>()
        && let Some(ids) = index.0.get_mut(&kind)
    {
        ids.remove(&id);
    }
    if kind == Some(WatcherTriggerType::CombatConfigCommon) {
        client::refresh_ability_groups(world, player);
    }

    Some(Saved {
        cur: state.cur,
        vars: state.vars,
    })
}

pub fn progress(world: &World, player: Entity, id: WatcherId) -> Option<WatcherProgress> {
    live(world, player, id).map(|state| state.progress())
}

/// Progress loaded from the save that no owner has re-added yet.
pub fn saved_progress(world: &World, player: Entity, id: WatcherId) -> Option<u32> {
    let watchers = world.get::<Watchers>(player)?;
    watchers.dormant.get(&id).map(|saved| saved.cur)
}

/// Leaf entry for the common case: param 0 empty or equal to `param`, then `delta` added.
pub fn report(world: &mut World, player: Entity, kind: WatcherTriggerType, param: u32, delta: u32) {
    report_with(world, player, kind, &(param, delta), default_matcher);
}

fn default_matcher(config: &WatcherConfig, &(param, delta): &(u32, u32)) -> Option<Step> {
    let matches = config.params[0].is_empty() || config.param(0) == Some(param);
    matches.then_some(Step::Add(delta))
}

/// Leaf entry for anything richer; only a kind whose entry is `Leaf` moves.
pub fn report_with<T>(
    world: &mut World,
    player: Entity,
    kind: WatcherTriggerType,
    input: &T,
    matcher: fn(&WatcherConfig, &T) -> Option<Step>,
) {
    report_matched(world, player, kind, |_, config| matcher(config, input));
}

/// `report_with` for a matcher that reads the watcher's vars or progress, as an `_AND` kind does.
pub fn report_with_cx<T>(
    world: &mut World,
    player: Entity,
    kind: WatcherTriggerType,
    input: &T,
    matcher: fn(&Cx, &WatcherConfig, &T) -> Option<Step>,
) {
    report_matched(world, player, kind, |cx, config| matcher(cx, config, input));
}

fn report_matched(
    world: &mut World,
    player: Entity,
    kind: WatcherTriggerType,
    matcher: impl Fn(&Cx, &WatcherConfig) -> Option<Step>,
) {
    if !matches!(
        handler(kind).map(|entry| &entry.mode),
        Some(TriggerMode::Leaf)
    ) {
        debug!("report of {kind:?}, which no leaf owns, dropped");
        return;
    }
    let Some(watchers) = world.get::<Watchers>(player) else {
        return;
    };
    let ids = world
        .get::<WatcherIndex>(player)
        .map(|index| index.ids(kind))
        .unwrap_or_default();
    let mut steps = Vec::new();
    for id in ids {
        let Some(state) = watchers.active.get(&id) else {
            continue;
        };
        let cx = Cx {
            world,
            player,
            cur: state.cur,
            vars: &state.vars,
        };
        if let Some(step) = matcher(&cx, &state.config) {
            steps.push((id, step));
        }
    }
    for (id, step) in steps {
        apply(world, player, id, step);
    }
}

/// Official `ServerFinishWatcher`: a live watcher jumps to its target; unknown ids are ignored.
pub fn finish(world: &mut World, player: Entity, id: WatcherId) {
    let Some(total) = live(world, player, id).map(|state| state.config.progress) else {
        debug!("finish of watcher {id:?}, which is not live, ignored");
        return;
    };
    apply(world, player, id, Step::Max(total));
}

/// Official `tryAddWatcherProgress` for a bare row id: every live watcher with that id steps.
pub fn add_raw(world: &mut World, player: Entity, id: u32, delta: u32) {
    let ids = live_with_raw_id(world, player, id);
    if ids.is_empty() {
        debug!("progress for watcher {id}, which is not live, ignored");
    }
    for id in ids {
        apply(world, player, id, Step::Add(delta));
    }
}

/// Every kind's live watcher whose row id is `id`.
fn live_with_raw_id(world: &World, player: Entity, id: u32) -> Vec<WatcherId> {
    let Some(watchers) = world.get::<Watchers>(player) else {
        return Vec::new();
    };
    watchers
        .active
        .keys()
        .filter(|key| key.id == id)
        .copied()
        .collect()
}

/// Emits `WatcherProgressed` on a change; a finished global watcher then retires.
pub(crate) fn apply(world: &mut World, player: Entity, id: WatcherId, step: Step) {
    let Some(mut watchers) = world.get_mut::<Watchers>(player) else {
        return;
    };
    let Some(state) = watchers.active.get_mut(&id) else {
        return;
    };
    match step {
        Step::Mark { key, .. } => {
            state.vars.entry(key).or_insert(0);
        }
        Step::Var { key, value, .. } => {
            state.vars.insert(key, value);
        }
        _ => {}
    }
    let cur = step.apply(state.cur);
    if cur == state.cur {
        return;
    }
    state.cur = cur;
    progressed(world, player, id);
}

/// Official `fireWatcherProgressUpdateEvent` and its handler, which retires a finished global.
fn progressed(world: &mut World, player: Entity, id: WatcherId) {
    let Some(progress) = live(world, player, id).map(|state| state.progress()) else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let event = WatcherProgressed {
        uid,
        watcher_id: id,
        cur: progress.cur,
        total: progress.total,
        status: progress.status,
    };
    emit(world, event);
    if id.kind == WatcherKind::Global && progress.status == WatcherStatus::Finished {
        global::finish(world, player, id.id);
    }
}

/// Room for every reward first, then `mark`, then each reward its output limit still allows.
pub(crate) fn pay_rewards(
    world: &mut World,
    player: Entity,
    rewards: Vec<RewardId>,
    reason: ActionReason,
    mark: impl FnOnce(&mut World),
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut lines_of = Vec::new();
    for reward_id in rewards {
        lines_of.push((
            reward_id,
            reward::items(&data, reward_id).map_err(|_| Retcode::FAIL)?,
        ));
    }
    let items: Vec<_> = lines_of
        .iter()
        .flat_map(|(_, lines)| lines.clone())
        .collect();
    item::check_grant(world, player, &items, reason)?;

    mark(world);
    let mut kept = Vec::new();
    for (reward_id, lines) in lines_of {
        if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
            kept.extend(lines);
        }
    }
    item::grant(world, player, &kept, reason);

    Ok(())
}

pub(crate) fn is_announced(world: &World, player: Entity) -> bool {
    world
        .get::<Watchers>(player)
        .is_some_and(|watchers| watchers.announced == Announced::Yes)
}

fn live(world: &World, player: Entity, id: WatcherId) -> Option<WatcherState> {
    world.get::<Watchers>(player)?.active.get(&id).cloned()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{TriggerConfig, TypeName};

    use super::*;
    use crate::testing::{Harness, ITEM, config};

    const ACHIEVEMENT: WatcherId = WatcherId::new(WatcherKind::Achievement, 81001);

    fn obtain(target: u32) -> WatcherConfig {
        config(
            WatcherTriggerType::ObtainMaterialNum,
            ["900001", "", "", "", ""],
            target,
        )
    }

    #[test]
    fn adding_twice_keeps_progress() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.obtain(ITEM, 3);

        harness.add(ACHIEVEMENT, &obtain(10));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 3);
    }

    #[test]
    fn adding_a_live_id_with_another_config_is_ignored() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(10));

        harness.add(ACHIEVEMENT, &obtain(20));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().total, 10);
    }

    #[test]
    fn the_same_row_id_of_two_kinds_is_two_watchers() {
        let mut harness = Harness::new();
        let activity = WatcherId::new(WatcherKind::Activity, ACHIEVEMENT.id);
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.add(activity, &obtain(5));

        harness.obtain(ITEM, 2);

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 2);
        assert_eq!(harness.progress(activity).unwrap().total, 5);
        assert_eq!(harness.progress(activity).unwrap().cur, 2);
    }

    #[test]
    fn add_raw_steps_every_kind_with_that_id_and_ignores_an_unknown_id() {
        let mut harness = Harness::new();
        let activity = WatcherId::new(WatcherKind::Activity, ACHIEVEMENT.id);
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.add(activity, &obtain(5));

        harness.run(|world, player| add_raw(world, player, ACHIEVEMENT.id, 1));
        harness.run(|world, player| add_raw(world, player, ACHIEVEMENT.id + 1, 1));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 1);
        assert_eq!(harness.progress(activity).unwrap().cur, 1);
    }

    #[test]
    fn finish_completes_a_watcher_below_its_target() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(10));

        harness.run(|world, player| finish(world, player, ACHIEVEMENT));

        let progress = harness.progress(ACHIEVEMENT).unwrap();
        assert_eq!(progress.status, crate::WatcherStatus::Finished);
    }

    #[test]
    fn remove_drops_progress_and_the_index_entry() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.obtain(ITEM, 3);

        harness.run(|world, player| remove(world, player, ACHIEVEMENT));
        harness.add(ACHIEVEMENT, &obtain(10));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 0);
    }

    #[test]
    fn delete_drops_a_live_watcher_and_a_dormant_save_with_no_change_notify() {
        let mut harness = Harness::new();
        let dormant = WatcherId::new(WatcherKind::Activity, ACHIEVEMENT.id);
        harness.login();
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.set_dormant(dormant, 4);
        harness.sent();

        harness.run(|world, player| {
            delete(world, player, ACHIEVEMENT);
            delete(world, player, dormant);
        });

        assert!(harness.sent().is_empty());
        assert!(harness.progress(ACHIEVEMENT).is_none());
        assert_eq!(
            saved_progress(&harness.world, harness.player, dormant),
            None
        );
    }

    #[test]
    fn add_from_starts_at_its_progress_over_a_save_and_keeps_a_live_watcher() {
        let mut harness = Harness::new();
        let dormant = WatcherId::new(WatcherKind::Activity, ACHIEVEMENT.id);
        harness.set_dormant(dormant, 4);
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.obtain(ITEM, 3);

        harness.run(|world, player| {
            add_from(world, player, dormant, &obtain(10), 7);
            add_from(world, player, ACHIEVEMENT, &obtain(10), 9);
        });

        assert_eq!(harness.progress(dormant).unwrap().cur, 7);
        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 3);
    }

    #[test]
    fn delete_kind_drops_every_live_and_dormant_watcher_of_that_kind_only() {
        let mut harness = Harness::new();
        let live = WatcherId::new(WatcherKind::ReunionV2, 53047);
        let dormant = WatcherId::new(WatcherKind::ReunionV2, 53002);
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.add(live, &obtain(10));
        harness.set_dormant(dormant, 4);

        harness.run(|world, player| delete_kind(world, player, WatcherKind::ReunionV2));

        assert!(harness.progress(live).is_none());
        assert_eq!(
            saved_progress(&harness.world, harness.player, dormant),
            None
        );
        assert!(harness.progress(ACHIEVEMENT).is_some());
    }

    #[test]
    fn a_dormant_watcher_regains_saved_progress_on_add() {
        let mut harness = Harness::new();
        harness.set_dormant(ACHIEVEMENT, 4);

        harness.add(ACHIEVEMENT, &obtain(10));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 4);
    }

    #[test]
    fn re_adding_a_watcher_already_at_its_target_reports_it_finished() {
        let mut harness = Harness::new();
        harness.set_dormant(ACHIEVEMENT, 10);

        harness.add(ACHIEVEMENT, &obtain(10));

        let progressed = harness.take_progressed();
        assert_eq!(progressed.len(), 1);
        assert_eq!(progressed[0].status, crate::WatcherStatus::Finished);
    }

    #[test]
    fn a_watcher_added_with_a_zero_target_reports_it_finished_at_once() {
        let mut harness = Harness::new();
        let trigger = TriggerConfig {
            trigger: TypeName::Known(WatcherTriggerType::ObtainMaterialNum),
            params: ["900001", "", "", "", ""].map(Box::from),
        };

        harness.add(ACHIEVEMENT, &WatcherConfig::new(&trigger, 0));

        let progressed = harness.take_progressed();
        assert_eq!(progressed.len(), 1);
        assert_eq!((progressed[0].cur, progressed[0].total), (0, 0));
        assert_eq!(progressed[0].status, crate::WatcherStatus::Finished);
    }

    #[test]
    fn progress_runs_past_the_target_as_official() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(2));

        harness.obtain(ITEM, 3);
        harness.obtain(ITEM, 1);

        let progress = harness.progress(ACHIEVEMENT).unwrap();
        assert_eq!(
            (progress.cur, progress.status),
            (4, crate::WatcherStatus::Finished)
        );
    }

    #[test]
    fn the_default_report_matcher_takes_an_empty_param_as_any() {
        let any = config(WatcherTriggerType::GachaNum, ["", "", "", "", ""], 5);
        let named = config(WatcherTriggerType::GachaNum, ["7", "", "", "", ""], 5);

        assert_eq!(default_matcher(&any, &(8, 2)), Some(Step::Add(2)));
        assert_eq!(default_matcher(&named, &(7, 1)), Some(Step::Add(1)));
        assert_eq!(default_matcher(&named, &(8, 1)), None);
    }

    #[test]
    fn max_keeps_the_larger_value() {
        assert_eq!(Step::Max(3).apply(5), 5);
        assert_eq!(Step::Max(7).apply(5), 7);
        assert_eq!(Step::Set(2).apply(5), 2);
        assert_eq!(Step::Add(1).apply(u32::MAX), u32::MAX);
    }

    #[test]
    fn sub_stops_at_zero() {
        assert_eq!(Step::Sub(2).apply(1), 0);
        assert_eq!(Step::Sub(2).apply(5), 3);
    }

    #[test]
    fn progressed_is_emitted_only_on_change() {
        let mut harness = Harness::new();
        harness.add(ACHIEVEMENT, &obtain(10));
        harness.take_progressed();

        harness.obtain(open_shen_types::ItemId(999), 1);
        harness.obtain(ITEM, 2);

        let progressed = harness.take_progressed();
        assert_eq!(progressed.len(), 1);
        assert_eq!((progressed[0].cur, progressed[0].total), (2, 10));
    }

    #[test]
    fn an_unsupported_kind_never_progresses() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::ActivityChannellerSlabFinishAllOneoffDungeon;
        let unsupported = config(kind, ["", "", "", "", ""], 1);
        let unknown = WatcherConfig {
            trigger: TypeName::Unknown("TRIGGER_FROM_8_0".into()),
            ..unsupported.clone()
        };
        let other = WatcherId::new(WatcherKind::Activity, 2);
        harness.add(ACHIEVEMENT, &unsupported);
        harness.add(other, &unknown);

        harness.obtain(ITEM, 1);
        harness.run(|world, player| {
            report(world, player, kind, 0, 1);
        });

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 0);
        assert_eq!(harness.progress(other).unwrap().cur, 0);
    }

    /// Official `CityLevelUpWatcher::refreshProgressImpl`, with city 1 reading level 3.
    fn city_1_at_level_3(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
        let reached = cx.cur == 0 && config.param(0) == Some(1) && config.param(1) <= Some(3);
        reached.then_some(Step::Add(1))
    }

    #[test]
    fn a_leaf_refresh_runs_when_its_watcher_is_added() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::CityLevelUp;
        let reached = config(kind, ["1", "2", "", "", ""], 1);
        let ahead = config(kind, ["1", "4", "", "", ""], 1);
        let other = WatcherId::new(WatcherKind::Achievement, 81002);
        harness.run(|world, _| set_leaf_refresh(world, kind, city_1_at_level_3));

        harness.add(ACHIEVEMENT, &reached);
        harness.add(other, &ahead);

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 1);
        assert_eq!(harness.progress(other).unwrap().cur, 0);
    }

    #[test]
    fn a_leaf_with_no_refresh_installed_waits_for_its_report() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::OfferingLevel;
        harness.add(ACHIEVEMENT, &config(kind, ["4", "1", "", "", ""], 1));

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 0);
        harness.run(|world, player| report(world, player, kind, 4, 1));
        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 1);
    }

    /// Marks `key`, then adds one once keys 1 and 2 are both marked.
    fn mark_both(cx: &Cx, _: &WatcherConfig, &key: &u32) -> Option<Step> {
        let both = [1, 2]
            .iter()
            .all(|id| *id == key || cx.vars.contains_key(id));
        let then = both.then(|| cx.cur + 1);
        Some(Step::Mark { key, then })
    }

    #[test]
    fn a_cx_report_reads_the_watchers_vars_and_progress() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::BuyShopGoodsAnd;
        harness.add(ACHIEVEMENT, &config(kind, ["", "", "", "", ""], 1));

        harness.run(|world, player| report_with_cx(world, player, kind, &1, mark_both));
        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 0);
        harness.run(|world, player| {
            report_with_cx(world, player, kind, &2, mark_both);
            report_with_cx(world, player, kind, &1, mark_both);
        });

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 2);
    }

    #[test]
    fn a_gacha_num_report_adds_its_pulls() {
        let mut harness = Harness::new();
        let gacha = config(WatcherTriggerType::GachaNum, ["", "", "", "", ""], 50);
        harness.add(ACHIEVEMENT, &gacha);

        harness.run(|world, player| {
            report(world, player, WatcherTriggerType::GachaNum, 301, 10);
            report(world, player, WatcherTriggerType::GachaNum, 200, 1);
        });

        assert_eq!(harness.progress(ACHIEVEMENT).unwrap().cur, 11);
    }
}
