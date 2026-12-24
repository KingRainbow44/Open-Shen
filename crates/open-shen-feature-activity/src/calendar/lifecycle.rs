//! Records follow the calendar.

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::mirror;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_quest::event::{QuestGlobalVarChanged, QuestStateChanged};
use open_shen_player_watcher::{self as watcher, WatcherConfig, WatcherId, WatcherKind};
use open_shen_proto::game::{ActivityInfo, ActivityInfoNotify, ActivityScheduleInfoNotify};
use open_shen_resources::ResourcePack;
use open_shen_types::{GadgetId, GroupId, Uid, UnixMillis};

use crate::activities::ley_line;
use crate::calendar::{ActivityCalendar, ActivityEntry};
use crate::cond::exec;
use crate::cond::{
    Notify, eval_item, expire_record_conds, update_conds, update_record_conds, with_ctx,
};
use crate::event::{ActivitySettled, ActivityStarted};
use crate::ids::ActivityId;
use crate::info::{activity_info, schedule_list};
use crate::kind::{ActivityKind, kind_of};
use crate::progress::exhibition;
use crate::progress::watcher::{record_watchers, restore_finished};
use crate::record::{Activities, ActivityPhase, ActivityRecord};
use crate::send_to;
use crate::world::ability_group;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Refreshed {
    pub opened: Vec<ActivityId>,
    /// Open records whose live schedule's window was edited.
    pub moved: Vec<ActivityId>,
    pub settled: Vec<ActivityId>,
    /// Only a login fills it: settled records whose schedule left the calendar.
    pub removed: Vec<ActivityId>,
}

impl Refreshed {
    pub fn is_empty(&self) -> bool {
        self.opened.is_empty()
            && self.moved.is_empty()
            && self.settled.is_empty()
            && self.removed.is_empty()
    }
}

/// What a refresh tells the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sends {
    /// The login: the burst carries the infos of what it settled or removed, then the schedule.
    Nothing,
    /// A player's own change: notifies only when a record opened, moved or settled.
    Changes,
    /// A calendar change: each settled record, the schedule always, then each opened or moved.
    Schedule,
}

/// Brings one player's records in line with the calendar at `now`, reporting what changed.
pub fn refresh(world: &mut World, player: Entity, now: UnixMillis, sends: Sends) -> Refreshed {
    let calendar = world.resource::<ActivityCalendar>();
    // Before the first calendar lands, every record would settle and lose its progress.
    if calendar.revision().is_none() {
        return Refreshed::default();
    }

    let open: Vec<ActivityEntry> = calendar.open_at(now).cloned().collect();
    let mut refreshed = Refreshed::default();
    let notify = if sends == Sends::Nothing {
        Notify::Silent
    } else {
        Notify::Send
    };

    let ongoing = open_or_move_records(world, player, &open, now, notify, &mut refreshed);
    find_leaving_records(world, player, now, sends, &mut refreshed);
    settle_records(world, player, now, notify, &refreshed);

    // `DAYS_*` and `TIME_*` conds count from the record's begin.
    // Every ongoing record also updates all its conds.
    for &activity in refreshed.moved.iter().chain(&ongoing) {
        update_record_conds(world, player, activity, notify);
    }

    send_refresh(world, player, sends, &refreshed);
    drop_removed_records(world, player, &refreshed);

    refreshed
}

/// Opens or moves the record of each open entry, returning the ones left running as they were.
fn open_or_move_records(
    world: &mut World,
    player: Entity,
    open: &[ActivityEntry],
    now: UnixMillis,
    notify: Notify,
    refreshed: &mut Refreshed,
) -> Vec<ActivityId> {
    let mut ongoing = Vec::new();
    for entry in open {
        // A settled record opens afresh when a removal cut it short or its begin moved past it.
        let held = world
            .get::<Activities>(player)
            .and_then(|all| all.get(entry.activity_id))
            .filter(|record| record.schedule_id == entry.schedule_id)
            .filter(|record| {
                // A season running again has the id of the one the player last saw.
                let is_running = record.is_open() && entry.begin < record.end;

                is_running || (!record.is_open() && record.end <= now && entry.begin <= record.end)
            });
        match held {
            Some(record)
                if record.is_open() && (record.begin, record.end) != (entry.begin, entry.end) =>
            {
                move_window(world, player, entry);
                refreshed.moved.push(entry.activity_id);
            }
            Some(record) if record.is_open() => ongoing.push(entry.activity_id),
            Some(_) => {}
            None if open_conds_hold(world, player, entry) => {
                open_activity(world, player, entry, now, notify);
                refreshed.opened.push(entry.activity_id);
            }
            None => {}
        }
    }

    ongoing
}

/// Finds the records that settle or go away, filling `settled` and, at login, `removed`.
fn find_leaving_records(
    world: &World,
    player: Entity,
    now: UnixMillis,
    sends: Sends,
    refreshed: &mut Refreshed,
) {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().activities;
    let calendar = world.resource::<ActivityCalendar>();
    let records = world
        .get::<Activities>(player)
        .map(|all| all.records.clone())
        .unwrap_or_default();
    for (activity, record) in records {
        // A pack that lost the row keeps the record as it is.
        if rows.get(activity.0).is_none() {
            continue;
        }

        let current = calendar
            .current(activity, now)
            .map(|entry| entry.schedule_id);
        let settles = record.is_open() && current != Some(record.schedule_id);
        if settles {
            refreshed.settled.push(activity);
        }

        let gone = (settles || !record.is_open()) && !calendar.has_schedule(record.schedule_id);
        if sends == Sends::Nothing && gone {
            refreshed.removed.push(activity);
        }
    }
}

/// Settles the leaving records and cuts the ends of the edited ones.
fn settle_records(
    world: &mut World,
    player: Entity,
    now: UnixMillis,
    notify: Notify,
    refreshed: &Refreshed,
) {
    for &activity in &refreshed.settled {
        settle_activity(world, player, activity, notify);
    }

    // Only a removal may leave a future end; an edit ends at now, so a later begin reopens it.
    let calendar = world.resource::<ActivityCalendar>();
    let edited: Vec<ActivityId> = refreshed
        .settled
        .iter()
        .copied()
        .filter(|activity| {
            world
                .get::<Activities>(player)
                .and_then(|all| all.get(*activity))
                .is_some_and(|record| calendar.has_schedule(record.schedule_id))
        })
        .collect();
    if let Some(mut activities) = world.get_mut::<Activities>(player) {
        for activity in edited {
            if let Some(record) = activities.records.get_mut(&activity) {
                record.end = record.end.min(now);
            }
        }
    }
}

fn send_refresh(world: &mut World, player: Entity, sends: Sends, refreshed: &Refreshed) {
    let changed = !refreshed.opened.is_empty()
        || !refreshed.moved.is_empty()
        || !refreshed.settled.is_empty();
    match sends {
        Sends::Nothing => hold_finished(world, player, refreshed),
        Sends::Changes if !changed => {}
        Sends::Changes | Sends::Schedule => send_changes(world, player, refreshed),
    }
}

/// Runs after the held infos: the client drops an activity on nothing but `is_finished`.
fn drop_removed_records(world: &mut World, player: Entity, refreshed: &Refreshed) {
    if let Some(mut activities) = world.get_mut::<Activities>(player) {
        for activity in &refreshed.removed {
            activities.records.remove(activity);
        }
    }
}

/// Infos of the records a login settled or removed, for the burst to send before the schedule.
#[derive(Component, Debug)]
pub(crate) struct FinishedAtLogin(pub(crate) Vec<ActivityInfo>);

fn hold_finished(world: &mut World, player: Entity, refreshed: &Refreshed) {
    let mut finished: Vec<ActivityId> = refreshed.settled.clone();
    finished.extend(&refreshed.removed);
    finished.sort_unstable();
    finished.dedup();

    let infos: Vec<ActivityInfo> = finished
        .into_iter()
        .filter_map(|activity| activity_info(world, player, activity))
        .collect();
    if !infos.is_empty() {
        world.entity_mut(player).insert(FinishedAtLogin(infos));
    }
}

/// An operator may edit the window of a live schedule.
///
/// The record follows it.
fn move_window(world: &mut World, player: Entity, entry: &ActivityEntry) {
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };
    if let Some(record) = activities.records.get_mut(&entry.activity_id) {
        (record.begin, record.end) = (entry.begin, entry.end);
    }
}

/// Every player of the world, after a calendar change.
///
/// `first` runs the login hooks held back.
pub fn refresh_all(world: &mut World, first: bool) {
    let now = world.resource::<WallClock>().now();
    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();

    for player in players {
        let refreshed = refresh(world, player, now, Sends::Schedule);
        // A record this calendar opened already ran its start and its conds' execs.
        if first {
            replay_cond_execs(world, player, &refreshed.opened);
            run_login_hooks(world, player, &refreshed.opened);
        }
    }
}

/// An entry's open conds hold for the player.
///
/// An item the base cannot read is false.
fn open_conds_hold(world: &World, player: Entity, entry: &ActivityEntry) -> bool {
    let record = ActivityRecord::new(entry.schedule_id, entry.begin, entry.end);
    with_ctx(world, player, entry.activity_id, &record, |ctx| {
        let mut items = entry.open_conds.iter();
        items.all(|item| eval_item(item, ctx).unwrap_or(false))
    })
}

/// A fresh record, its watchers, its conds, the kind's start.
pub(crate) fn open_activity(
    world: &mut World,
    player: Entity,
    entry: &ActivityEntry,
    now: UnixMillis,
    notify: Notify,
) {
    let activity = entry.activity_id;
    drop_record(world, player, activity, now, notify);
    exhibition::on_activity_started(world, player, activity);

    let mut record = ActivityRecord::new(entry.schedule_id, entry.begin, entry.end);
    record.start_world_level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
    let mut entity = world.entity_mut(player);
    let mut activities = entity.entry::<Activities>().or_default().into_mut();
    activities.records.insert(activity, record);

    let data = world.resource::<GameData>().0.clone();
    let activity_type = data
        .activity()
        .activities
        .get(activity.0)
        .map(|row| row.activity_type.clone());
    let kind = activity_type.map(|activity_type| kind_of(world, &activity_type));
    if let Some(kind) = kind {
        (kind.on_pre_start)(world, player, activity);
    }

    add_watchers(world, player, &data, activity);
    update_record_conds(world, player, activity, Notify::Silent);
    if let Some(kind) = kind {
        (kind.on_start)(world, player, activity);
    }

    ability_group::attach(world, player, activity);
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let started = ActivityStarted {
            uid,
            activity_id: activity,
            schedule_id: entry.schedule_id,
        };
        emit(world, started);
    }
}

/// Met conds expire, the kind's settle, watchers and lent avatars go.
pub(crate) fn settle_activity(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    notify: Notify,
) {
    expire_record_conds(world, player, activity, notify);
    ability_group::detach(world, player, activity);

    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.activity().activities.get(activity.0) {
        (kind_of(world, &row.activity_type).on_settle)(world, player, activity);
    }

    release(world, player, &data, activity);

    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };

    let Some(record) = activities.records.get_mut(&activity) else {
        return;
    };

    record.phase = ActivityPhase::Settled;
    let schedule_id = record.schedule_id;
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let settled = ActivitySettled { uid, activity_id: activity, schedule_id };
        emit(world, settled);
    }
}

/// Drops an earlier schedule's record.
///
/// An open one settles.
fn drop_record(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    now: UnixMillis,
    notify: Notify,
) {
    let held = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .map(|record| (record.is_open(), record.end <= now, record.schedule_id));
    let Some((open, ended, schedule_id)) = held else {
        return;
    };

    // Settle expires conds only on a finished schedule; a live one keeps its conds.
    if open && ended {
        expire_record_conds(world, player, activity, notify);
    }

    if open {
        ability_group::detach(world, player, activity);
    }

    let data = world.resource::<GameData>().0.clone();
    if open && let Some(row) = data.activity().activities.get(activity.0) {
        (kind_of(world, &row.activity_type).on_settle)(world, player, activity);
    }

    release(world, player, &data, activity);
    if let Some(mut activities) = world.get_mut::<Activities>(player) {
        activities.records.remove(&activity);
    }

    if open && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        let settled = ActivitySettled { uid, activity_id: activity, schedule_id };
        emit(world, settled);
    }
}

/// Removes the activity's watchers and, when its kind lends avatars, every mirror of that kind.
fn release(world: &mut World, player: Entity, data: &ResourcePack, activity: ActivityId) {
    let Some(row) = data.activity().activities.get(activity.0) else {
        return;
    };

    for id in record_watchers(world, player, data, row) {
        watcher::remove(world, player, WatcherId::new(WatcherKind::Activity, id));
    }

    if let Some(lends) = kind_of(world, &row.activity_type).lends {
        mirror::remove_kind(world, player, lends);
    }
}

/// Every in-use unfinished watcher of the activity, at login too.
fn add_watchers(world: &mut World, player: Entity, data: &ResourcePack, activity: ActivityId) {
    let tables = data.activity();
    let Some(row) = tables.activities.get(activity.0) else {
        return;
    };

    for id in record_watchers(world, player, data, row) {
        let Some(watcher_row) = tables.watchers.get(id) else {
            continue;
        };

        if watcher_row.is_disuse {
            continue;
        }

        let watcher_id = WatcherId::new(WatcherKind::Activity, id);
        let record = world
            .get::<Activities>(player)
            .and_then(|all| all.get(activity));
        if record.is_some_and(|record| record.is_watcher_finished(id)) {
            // A save made before finished watchers were deleted still holds their progress.
            watcher::delete(world, player, watcher_id);
            continue;
        }

        let config = WatcherConfig::new(&watcher_row.trigger_config, watcher_row.progress);
        watcher::add(world, player, watcher_id, &config);
    }
}

/// Watchers load dormant, so each open record re-adds its own unless its kind's content closed.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let Some(activities) = world.get::<Activities>(player) else {
        return;
    };

    let open: Vec<ActivityId> = activities
        .records
        .iter()
        .filter(|(_, record)| record.is_open())
        .map(|(&id, _)| id)
        .collect();
    let data = world.resource::<GameData>().0.clone();
    for activity in open {
        restore_finished(world, player, activity);
        let row = data.activity().activities.get(activity.0);
        let kind = row.map(|row| kind_of(world, &row.activity_type));
        if kind.is_some_and(|kind| (kind.content_closed)(world, player, activity)) {
            continue;
        }

        add_watchers(world, player, &data, activity);
    }
}

/// On the player while its login hook runs.
///
/// `send_to` drops what is sent meanwhile.
#[derive(Component, Debug)]
pub(crate) struct LoggingIn;

/// On a player whose login hook ran before the world's first calendar, until its burst.
#[derive(Component, Debug)]
pub(crate) struct BannersAtBurst;

/// A world's calendar lands after its first login.
///
/// `refresh_all` runs the hooks then.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    if world.resource::<ActivityCalendar>().revision().is_none() {
        world.entity_mut(player).insert(BannersAtBurst);
        return;
    }

    let now = world.resource::<WallClock>().now();

    world.entity_mut(player).insert(LoggingIn);

    let refreshed = refresh(world, player, now, Sends::Nothing);
    replay_cond_execs(world, player, &refreshed.opened);
    run_login_hooks(world, player, &[]);
    world.entity_mut(player).remove::<LoggingIn>();
}

/// Dynamic groups are runtime only, so each opening record but `except`'s loads its own again.
fn replay_cond_execs(world: &mut World, player: Entity, except: &[ActivityId]) {
    for (activity, _) in opening_kinds(world, player, except) {
        exec::replay(world, player, activity);
    }
}

/// Level and day changes move conds, and an entry's open conds with them.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let moves = matches!(
        event.kind,
        PlayerEventKind::LevelUp { .. } | PlayerEventKind::DailyRefresh { .. }
    );
    if !moves {
        return;
    }

    let now = world.resource::<WallClock>().now();
    refresh(world, event.player, now, Sends::Changes);
    if matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        run_opening_hooks(world, event.player, &[], |kind| kind.on_daily_refresh);
    }

    update_conds(world, event.player);
}

type KindHook = fn(&mut World, Entity, ActivityId);

/// Login of each opening record but `except`'s: its ability groups, then the kind's.
fn run_login_hooks(world: &mut World, player: Entity, except: &[ActivityId]) {
    for (activity, kind) in opening_kinds(world, player, except) {
        if !(kind.content_closed)(world, player, activity) {
            ability_group::attach(world, player, activity);
        }
        (kind.on_login)(world, player, activity);
        exec::resend_banner(world, player, activity);
    }
}

/// From the burst: resends what the login hook's dropped sends or `BannersAtBurst` held back.
pub(crate) fn notify_login_banners(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<BannersAtBurst>();
    if world.resource::<ActivityCalendar>().revision().is_none() {
        return;
    }

    for (activity, _) in opening_kinds(world, player, &[]) {
        exec::resend_banner(world, player, activity);
    }
}

/// The hook `pick` names, of each opening record's kind but `except`, by activity id.
fn run_opening_hooks(
    world: &mut World,
    player: Entity,
    except: &[ActivityId],
    pick: fn(ActivityKind) -> KindHook,
) {
    for (activity, kind) in opening_kinds(world, player, except) {
        pick(kind)(world, player, activity);
    }
}

/// Each opening record's kind but `except`'s, by activity id.
fn opening_kinds(
    world: &World,
    player: Entity,
    except: &[ActivityId],
) -> Vec<(ActivityId, ActivityKind)> {
    let now = world.resource::<WallClock>().now();
    let Some(activities) = world.get::<Activities>(player) else {
        return Vec::new();
    };

    let opening: Vec<ActivityId> = activities
        .records
        .iter()
        .filter(|(id, record)| record.is_opening(now) && !except.contains(*id))
        .map(|(&id, _)| id)
        .collect();
    let data = world.resource::<GameData>().0.clone();
    let mut kinds = Vec::new();
    for activity in opening {
        if let Some(row) = data.activity().activities.get(activity.0) {
            kinds.push((activity, kind_of(world, &row.activity_type)));
        }
    }

    kinds
}

/// Each opening record's kind, then the group bundle finish handler.
pub fn on_group_bundle_finished(world: &mut World, uid: Uid, bundle_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    for (activity, kind) in opening_kinds(world, player, &[]) {
        (kind.on_group_bundle_finished)(world, player, activity, bundle_id);
    }

    recheck(world, uid);
}

/// Rechecks every cond once a region search finished.
pub fn on_region_search_finished(world: &mut World, uid: Uid) {
    recheck(world, uid);
}

/// Each opening record's kind, then the cond refresh.
pub fn on_general_reward_taken(
    world: &mut World,
    uid: Uid,
    group_id: GroupId,
    gadget_id: GadgetId,
) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    for (activity, kind) in opening_kinds(world, player, &[]) {
        (kind.on_general_reward_taken)(world, player, activity, group_id, gadget_id);
    }

    recheck(world, uid);
}

/// Marks the player.
///
/// A login's rollback round raises hundreds, and every recheck reads the same.
pub(crate) fn on_quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        world.entity_mut(player).insert(QuestRecheck);
    }
}

/// A quest moved since the last react pass, runtime only.
#[derive(Component)]
pub(crate) struct QuestRecheck;

/// One recheck per marked player once the round's signals are delivered.
pub(crate) fn recheck_after_quests(
    world: &mut World,
    marked: &mut QueryState<(Entity, &PlayerUid), With<QuestRecheck>>,
) {
    let players: Vec<(Entity, Uid)> = marked
        .iter(world)
        .map(|(player, uid)| (player, uid.0))
        .collect();
    for (player, uid) in players {
        world.entity_mut(player).remove::<QuestRecheck>();
        recheck(world, uid);
    }
}

/// `QUEST_GLOBAL_VAR_EQUAL` conds read the var.
pub(crate) fn on_quest_global_var_changed(world: &mut World, event: &QuestGlobalVarChanged) {
    recheck(world, event.uid);
}

fn recheck(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    refresh(world, player, now, Sends::Changes);
    update_conds(world, player);
    run_opening_hooks(world, player, &[], |kind| kind.on_conds_rechecked);
}

/// Each settled record's info, the schedule, each opened or moved, then an opened ley line's 5027.
fn send_changes(world: &mut World, player: Entity, refreshed: &Refreshed) {
    let mut settled = refreshed.settled.clone();
    settled.sort_unstable();
    for activity in settled {
        if let Some(activity_info) = activity_info(world, player, activity) {
            let notify = ActivityInfoNotify {
                activity_info: Some(activity_info),
                ..ActivityInfoNotify::default()
            };
            send_to(world, player, notify);
        }
    }

    let now = world.resource::<WallClock>().now();
    let activity_schedule_list = schedule_list(world.resource::<ActivityCalendar>(), now);
    let schedule = ActivityScheduleInfoNotify {
        activity_schedule_list,
        ..ActivityScheduleInfoNotify::default()
    };

    send_to(world, player, schedule);

    let mut changed: Vec<ActivityId> = refreshed.opened.clone();
    changed.extend(&refreshed.moved);
    changed.sort_unstable();
    changed.dedup();
    for activity in changed {
        if let Some(mut activity_info) = activity_info(world, player, activity) {
            activity_info.is_starting = refreshed.opened.contains(&activity);
            let notify = ActivityInfoNotify {
                activity_info: Some(activity_info),
                ..ActivityInfoNotify::default()
            };
            send_to(world, player, notify);
        }
    }

    ley_line::notify_reliquaries_after_info(world, player, &refreshed.opened);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::mirror::{MirrorAvatar, SnapshotKind};
    use open_shen_player_core::basic::guid::next_guid;
    use open_shen_player_core::event::emit_player;
    use open_shen_player_quest::state::{QuestBook, QuestState};
    use open_shen_player_quest::vars::set_global_var;
    use open_shen_player_watcher::progress;
    use open_shen_proto::game::ActivityCondStateChangeNotify;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_resources::NewActivityType;
    use open_shen_types::{Guid, QuestId, UnixMillis};

    use super::*;
    use crate::calendar::{RawActivityEntry, apply_calendar};
    use crate::event::ActivityCondChanged;
    use crate::handlers::notify_schedule;
    use crate::ids::{ActivityCondId, ActivityScheduleId};
    use crate::kind::{ActivityKind, ActivityKinds};
    use crate::record::CondState;
    use crate::testing::*;

    fn watcher_live(harness: &Harness, id: u32) -> bool {
        progress(
            &harness.world,
            harness.player,
            WatcherId::new(WatcherKind::Activity, id),
        )
        .is_some()
    }

    fn level_gated(id: u32) -> RawActivityEntry {
        let mut gated = month(id, OTHER);
        gated.conditions = vec![(14, vec![40])];

        gated
    }

    #[test]
    fn an_entry_opening_creates_a_record_and_adds_its_watchers() {
        let harness = Harness::open(BANNER);

        let record = harness.record(BANNER);
        assert_eq!(
            (record.schedule_id, record.phase),
            (ActivityScheduleId(1), ActivityPhase::Open)
        );
        assert!(watcher_live(&harness, WATCHER) && watcher_live(&harness, AUTO_WATCHER));
        assert!(!watcher_live(&harness, DISUSED_WATCHER));
        assert_eq!(record.conds_in(CondState::Met), [COND_DAY_ONE, COND_EARLY]);
        assert_eq!(harness.caught().started.len(), 1);
    }

    #[test]
    fn a_new_schedule_of_the_same_activity_replaces_the_old_record() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);

        harness.apply_next(vec![month(2, BANNER)]);

        let record = harness.record(BANNER);
        assert_eq!(record.schedule_id, ActivityScheduleId(2));
        assert!(record.taken_watchers.is_empty());
        let live = progress(
            &harness.world,
            harness.player,
            WatcherId::new(WatcherKind::Activity, WATCHER),
        );
        assert_eq!(live.map(|live| live.cur), Some(0));
    }

    #[test]
    fn a_new_schedule_replacing_a_live_record_settles_the_old_schedule_once() {
        let mut harness = Harness::open(BANNER);

        harness.apply_next(vec![month(2, BANNER)]);
        harness.apply_next(vec![month(2, BANNER)]);

        let replaced = ActivitySettled {
            uid: UID,
            activity_id: ActivityId(BANNER),
            schedule_id: ActivityScheduleId(1),
        };

        assert_eq!(harness.caught().settled, [replaced]);
    }

    #[test]
    fn a_schedule_running_again_after_its_end_replaces_the_record_left_open() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        let end = harness.record(BANNER).end;
        harness.world.resource_mut::<WallClock>().set(end);

        harness.apply_next(vec![entry(1, BANNER, end, UnixMillis(end.0 + 30 * DAY_MS))]);

        let record = harness.record(BANNER);
        assert_eq!(
            (record.schedule_id, record.begin),
            (ActivityScheduleId(1), end)
        );
        assert_eq!(harness.caught().started.len(), 2);
        assert_eq!(harness.caught().settled.len(), 1);
    }

    #[test]
    fn an_edited_window_of_the_same_schedule_moves_the_held_record() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.sent();
        let earlier = UnixMillis(BEGIN.0 - 2 * DAY_MS);
        let later = UnixMillis(BEGIN.0 + 40 * DAY_MS);

        harness.apply_next(vec![entry(1, BANNER, earlier, later)]);

        let record = harness.record(BANNER);
        assert_eq!((record.begin, record.end), (earlier, later));
        assert_eq!(record.conds_in(CondState::Expired), [COND_EARLY]);
        assert!(watcher_live(&harness, AUTO_WATCHER));
        assert_eq!(harness.caught().started.len(), 1);

        let sent = harness.sent();
        let cond_notifies = sent
            .iter()
            .filter(|packet| packet.kind() == MessageKind::ActivityCondStateChangeNotify)
            .count();
        assert_eq!(cond_notifies, 1);

        let infos: Vec<(u32, bool)> = sent
            .into_iter()
            .filter_map(|packet| ActivityInfoNotify::try_from(packet).ok())
            .filter_map(|notify| notify.activity_info)
            .map(|info| (info.end_time, info.is_starting))
            .collect();
        let end_time = u32::try_from(later.as_secs()).unwrap();
        assert_eq!(infos, [(end_time, false)]);
    }

    #[test]
    fn a_closed_entry_settles_the_record_once_and_removes_its_watchers() {
        let mut harness = Harness::open(BANNER);
        let end = UnixMillis(BEGIN.0 + 30 * DAY_MS);

        harness.advance_to(end);
        harness.advance_to(UnixMillis(end.0 + 1));

        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        assert_eq!(harness.caught().settled.len(), 1);
        assert!(!watcher_live(&harness, WATCHER));
    }

    /// `OTHER` open with `COND_VAR` met, everything sent and caught so far dropped.
    fn var_met() -> Harness {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());
        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.settle();
        assert_eq!(harness.record(OTHER).conds_in(CondState::Met), [COND_VAR]);
        harness.sent();
        harness.world.insert_resource(Caught::default());

        harness
    }

    #[test]
    fn settle_expires_each_met_cond_and_runs_its_expire_execs() {
        let mut harness = var_met();

        harness.apply_next(Vec::new());

        let record = harness.record(OTHER);
        assert!(record.conds_in(CondState::Met).is_empty());
        assert_eq!(record.conds_in(CondState::Expired), [COND_VAR]);
        let expired = ActivityCondChanged {
            uid: UID,
            activity_id: ActivityId(OTHER),
            cond_id: ActivityCondId(COND_VAR),
            state: CondState::Expired,
        };

        assert_eq!(harness.caught().conds, [expired]);
        assert!(var_group_unloaded(&harness));
        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].expire_cond_list, [COND_VAR]);
    }

    #[test]
    fn settle_expires_only_the_conds_that_were_met() {
        let mut harness = Harness::open(BANNER);
        let met = harness.record(BANNER).conds_in(CondState::Met);
        assert!(!met.contains(&COND_WATCHER));

        harness.apply_next(Vec::new());

        let record = harness.record(BANNER);
        assert!(record.conds_in(CondState::Met).is_empty());
        assert_eq!(record.conds_in(CondState::Expired), met);
    }

    #[test]
    fn an_expiring_cond_closes_its_region_search_play_at_settle() {
        let mut harness = Harness::open(SEARCH_DIG);
        assert_eq!(harness.caught().region_opens.len(), 1);

        harness.apply_next(Vec::new());

        let closes = &harness.caught().region_closes;
        assert_eq!(closes.len(), 1);
        assert_eq!(closes[0].play_id, REGION_PLAY);
    }

    fn var_changes(harness: &Harness) -> Vec<CondState> {
        let conds = harness.caught().conds.iter();
        conds
            .filter(|changed| changed.cond_id == ActivityCondId(COND_VAR))
            .map(|changed| changed.state)
            .collect()
    }

    fn var_group_unloaded(harness: &Harness) -> bool {
        let unloaded = harness.caught().unregistered.iter();
        unloaded
            .flat_map(|unload| &unload.groups)
            .any(|group| *group == VAR_GROUP)
    }

    #[test]
    fn a_newer_schedule_after_the_old_one_ended_expires_its_conds_before_they_meet_again() {
        let mut harness = var_met();
        let end = UnixMillis(BEGIN.0 + 30 * DAY_MS);
        harness.world.resource_mut::<WallClock>().set(end);

        harness.apply_next(vec![entry(2, OTHER, end, UnixMillis(end.0 + 30 * DAY_MS))]);

        assert_eq!(harness.record(OTHER).schedule_id, ActivityScheduleId(2));
        assert_eq!(var_changes(&harness), [CondState::Expired, CondState::Met]);
        assert!(var_group_unloaded(&harness));

        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].expire_cond_list, [COND_VAR]);
    }

    #[test]
    fn a_newer_schedule_inside_the_old_window_leaves_the_old_conds_alone() {
        let mut harness = var_met();

        harness.apply_next(vec![month(2, OTHER)]);

        assert_eq!(harness.record(OTHER).schedule_id, ActivityScheduleId(2));
        assert_eq!(var_changes(&harness), [CondState::Met]);
        assert!(!var_group_unloaded(&harness));
        let notifies = harness.sent_of::<ActivityCondStateChangeNotify>();
        assert!(notifies.is_empty());
    }

    #[test]
    fn a_settled_record_is_removed_at_the_login_after_its_schedule_leaves_the_calendar() {
        let mut harness = Harness::open(BANNER);
        let ended = entry(1, BANNER, BEGIN, UnixMillis(BEGIN.0 + DAY_MS));
        harness.apply_next(vec![ended]);
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS));
        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);

        harness.apply_next(Vec::new());
        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        harness.login();

        assert!(harness.records().get(ActivityId(BANNER)).is_none());
    }

    fn finished_flags(sent: Vec<Packet>) -> Vec<(u32, bool)> {
        let infos = sent
            .into_iter()
            .filter_map(|packet| ActivityInfoNotify::try_from(packet).ok())
            .filter_map(|notify| notify.activity_info);
        infos
            .map(|info| (info.activity_id, info.is_finished))
            .collect()
    }

    fn burst(harness: &mut Harness) -> Vec<Packet> {
        harness.sent();
        notify_schedule(&mut harness.world, harness.player);
        harness.settle();

        harness.sent()
    }

    #[test]
    fn removing_an_open_entry_tells_the_client_it_finished() {
        let mut harness = Harness::open(BANNER);

        harness.apply_next(Vec::new());

        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);

        let sent = harness.sent();
        let kinds: Vec<MessageKind> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::ActivityCondStateChangeNotify,
                MessageKind::ActivityInfoNotify,
                MessageKind::ActivityScheduleInfoNotify
            ]
        );

        let schedule = ActivityScheduleInfoNotify::try_from(sent[2].clone()).unwrap();
        assert!(schedule.activity_schedule_list.is_empty());
        assert_eq!(finished_flags(sent), [(BANNER, true)]);
    }

    #[test]
    fn a_finished_info_never_ends_after_now() {
        let mut harness = Harness::open(BANNER);

        harness.apply_next(Vec::new());

        let sent = harness.sent_of::<ActivityInfoNotify>();
        let info = sent[0].activity_info.as_ref().unwrap();
        let now = u32::try_from(NOW.as_secs()).unwrap();
        assert_eq!((info.is_finished, info.end_time), (true, now));
    }

    #[test]
    fn a_login_after_the_entry_was_removed_tells_the_client_it_finished_once() {
        let mut harness = Harness::open(BANNER);
        let envelope = harness.extract();
        harness.apply_next(Vec::new());

        harness.rejoin(&envelope);
        let first = burst(&mut harness);
        harness.relog();
        let second = burst(&mut harness);

        assert!(harness.records().get(ActivityId(BANNER)).is_none());
        let kinds: Vec<MessageKind> = first.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::ActivityInfoNotify,
                MessageKind::ActivityScheduleInfoNotify
            ]
        );
        assert_eq!(finished_flags(first), [(BANNER, true)]);
        assert!(finished_flags(second).is_empty());
    }

    #[test]
    fn a_removal_while_away_reaches_the_next_login() {
        let mut harness = Harness::open(BANNER);
        harness.apply_next(Vec::new());
        harness.sent();

        harness.login();
        let first = burst(&mut harness);
        harness.login();
        let second = burst(&mut harness);

        assert!(harness.records().get(ActivityId(BANNER)).is_none());
        assert_eq!(finished_flags(first), [(BANNER, true)]);
        assert!(finished_flags(second).is_empty());
    }

    #[test]
    fn a_removal_while_away_survives_the_save() {
        let mut harness = Harness::open(BANNER);
        harness.apply_next(Vec::new());
        harness.sent();

        harness.relog();

        assert_eq!(finished_flags(burst(&mut harness)), [(BANNER, true)]);
    }

    #[test]
    fn an_entry_added_back_after_its_removal_opens_afresh() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);
        harness.apply_next(Vec::new());

        harness.apply_next(vec![month(1, BANNER)]);

        assert!(harness.record(BANNER).is_open());
        let id = WatcherId::new(WatcherKind::Activity, WATCHER);
        let live = progress(&harness.world, harness.player, id);
        assert_eq!(live.map(|live| live.cur), Some(0));
        assert_eq!(harness.caught().started.len(), 2);
    }

    #[test]
    fn an_ended_record_stays_settled_when_its_window_is_extended() {
        let mut harness = Harness::open(BANNER);
        let end = UnixMillis(BEGIN.0 + 30 * DAY_MS);
        harness.advance_to(UnixMillis(end.0 + 1));

        harness.apply_next(vec![entry(
            1,
            BANNER,
            BEGIN,
            UnixMillis(end.0 + 30 * DAY_MS),
        )]);
        harness.login();

        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        assert_eq!(harness.caught().started.len(), 1);
    }

    #[test]
    fn a_window_cut_into_the_past_stays_settled_when_extended_again() {
        let mut harness = Harness::open(BANNER);
        harness.apply_next(vec![entry(1, BANNER, BEGIN, UnixMillis(NOW.0 - 1))]);

        harness.apply_next(vec![month(1, BANNER)]);

        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        assert_eq!(harness.caught().started.len(), 1);
    }

    #[test]
    fn a_begin_moved_past_now_reopens_the_record_when_it_arrives() {
        let mut harness = Harness::open(BANNER);
        harness.progress(0);

        let begin = UnixMillis(NOW.0 + 70_000);
        let end = UnixMillis(NOW.0 + 30 * DAY_MS);
        harness.apply_next(vec![entry(1, BANNER, begin, end)]);
        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);
        harness.sent();

        harness.advance_to(begin);

        let record = harness.record(BANNER);
        assert!(record.is_open());
        assert_eq!((record.begin, record.end), (begin, end));

        let id = WatcherId::new(WatcherKind::Activity, WATCHER);
        let live = progress(&harness.world, harness.player, id);
        assert_eq!(live.map(|live| live.cur), Some(0));
        assert_eq!(harness.caught().started.len(), 2);

        let infos = harness.sent_of::<ActivityInfoNotify>();
        assert!(infos[0].activity_info.as_ref().unwrap().is_starting);
    }

    #[test]
    fn a_login_before_the_first_calendar_keeps_every_record() {
        let mut before = Harness::open(BANNER);
        before.progress(0);
        let held = before.record(BANNER);

        let mut harness = Harness::restored(&before.extract());
        assert_eq!(harness.record(BANNER), held);
        assert!(harness.caught().settled.is_empty());
        assert_eq!(harness.watcher_cur(WATCHER), 1);

        harness.apply_next(vec![month(1, BANNER)]);

        assert_eq!(harness.record(BANNER), held);
        assert_eq!(harness.watcher_cur(WATCHER), 1);
    }

    #[test]
    fn refresh_during_login_sends_nothing() {
        let mut harness = Harness::new();
        apply_calendar(&mut harness.world, 1, vec![month(1, BANNER)]);
        harness.sent();
        harness
            .world
            .get_mut::<Activities>(harness.player)
            .unwrap()
            .records
            .clear();

        harness.login();

        assert!(harness.records().get(ActivityId(BANNER)).is_some());
        let kinds: Vec<String> = harness
            .sent()
            .iter()
            .map(|packet| format!("{:?}", packet.kind()))
            .collect();
        assert!(
            !kinds.iter().any(|kind| kind.starts_with("Activity")),
            "{kinds:?}"
        );
    }

    #[test]
    fn refresh_after_login_sends_schedule_before_info() {
        let mut harness = Harness::new();

        harness.apply_next(vec![month(1, BANNER)]);

        let kinds: Vec<MessageKind> = harness.sent().iter().map(|packet| packet.kind()).collect();
        let schedule = kinds
            .iter()
            .position(|kind| *kind == MessageKind::ActivityScheduleInfoNotify);
        let info = kinds
            .iter()
            .position(|kind| *kind == MessageKind::ActivityInfoNotify);
        assert!(schedule.is_some() && schedule < info, "{kinds:?}");
    }

    #[test]
    fn only_the_start_notify_marks_the_activity_starting() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, BANNER)]);
        let started = harness.sent_of::<ActivityInfoNotify>();

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));
        let settled = harness.sent_of::<ActivityInfoNotify>();

        let starting = |sent: &[ActivityInfoNotify]| {
            let info = sent[0].activity_info.as_ref().unwrap();
            (info.is_starting, info.is_finished)
        };

        assert_eq!(starting(&started), (true, false));
        assert_eq!(starting(&settled), (false, true));
    }

    #[test]
    fn an_entry_without_open_conds_opens_for_everyone() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, OTHER)]);
        assert!(harness.record(OTHER).is_open());
    }

    #[test]
    fn an_entry_opens_for_a_player_once_its_open_conds_hold() {
        let mut harness = Harness::new();
        harness.apply_next(vec![level_gated(1)]);
        assert!(harness.records().get(ActivityId(OTHER)).is_none());

        harness.set_level(41);

        assert!(harness.record(OTHER).is_open());
    }

    #[test]
    fn an_open_record_stays_open_when_its_open_conds_stop_holding() {
        let mut harness = Harness::new();
        harness.set_level(41);
        harness.apply_next(vec![level_gated(1)]);

        harness.set_level(20);

        assert!(harness.record(OTHER).is_open());
    }

    #[test]
    fn a_quest_global_var_change_meets_the_cond_reading_it() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());

        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.settle();

        assert_eq!(harness.record(OTHER).conds_in(CondState::Met), [COND_VAR]);
        assert_eq!(harness.sent_of::<ActivityCondStateChangeNotify>().len(), 1);
    }

    #[derive(Resource, Default)]
    struct Rechecks(u32);

    fn count_recheck(world: &mut World, _: Entity, _: ActivityId) {
        world.resource_mut::<Rechecks>().0 += 1;
    }

    fn quest_changed(quest: u32, state: QuestState) -> QuestStateChanged {
        QuestStateChanged { uid: UID, quest_id: QuestId(quest), state }
    }

    #[test]
    fn a_burst_of_quest_changes_in_one_settle_rechecks_the_conds_once() {
        let mut harness = Harness::open(OTHER);
        let counting = ActivityKind {
            on_conds_rechecked: count_recheck,
            ..ActivityKind::base(NewActivityType::Dig)
        };

        harness
            .world
            .insert_resource(ActivityKinds::new(vec![counting]).unwrap());
        harness.world.init_resource::<Rechecks>();

        emit(&mut harness.world, quest_changed(1, QuestState::Unfinished));
        emit(&mut harness.world, quest_changed(1, QuestState::Finished));
        emit(&mut harness.world, quest_changed(2, QuestState::Unfinished));
        harness.settle();

        assert_eq!(harness.world.resource::<Rechecks>().0, 1);
    }

    #[test]
    fn a_quest_change_still_meets_the_cond_its_settle_made_true() {
        let mut harness = Harness::open(OTHER);
        let player = harness.player;
        harness
            .world
            .entity_mut(player)
            .insert(QuestBook::default());
        set_global_var(&mut harness.world, player, VAR_KEY, 2);
        harness.world.resource_mut::<SignalQueue>().clear();

        emit(&mut harness.world, quest_changed(1, QuestState::Finished));
        harness.settle();

        assert_eq!(harness.record(OTHER).conds_in(CondState::Met), [COND_VAR]);
    }

    fn lend_a_mirror(harness: &mut Harness) {
        let player = harness.player;
        let guid = next_guid(&mut harness.world, player).unwrap();
        let lent = spawn_object(&mut harness.world, player, guid).unwrap();
        let mirror = MirrorAvatar {
            kind: SnapshotKind::ROGUE_ACTIVITY,
            source: Guid(1),
        };

        harness.world.entity_mut(lent).insert(mirror);
    }

    fn settle_banner(harness: &mut Harness) -> usize {
        lend_a_mirror(harness);
        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));
        assert_eq!(harness.record(BANNER).phase, ActivityPhase::Settled);

        mirror::mirrors(&harness.world, harness.player).len()
    }

    #[test]
    fn settling_a_lending_kind_removes_its_mirrors() {
        let mut harness = Harness::open(BANNER);
        let lending = ActivityKind {
            lends: Some(SnapshotKind::ROGUE_ACTIVITY),
            ..ActivityKind::base(NewActivityType::GeneralBanner)
        };

        let kinds = ActivityKinds::new(vec![lending]).unwrap();
        harness.world.insert_resource(kinds);

        assert_eq!(settle_banner(&mut harness), 0);
    }

    #[test]
    fn a_kind_without_lends_keeps_its_mirrors_at_settle() {
        let mut harness = Harness::open(BANNER);
        assert_eq!(settle_banner(&mut harness), 1);
    }

    #[test]
    fn a_relog_re_adds_the_watchers_of_open_records() {
        let mut harness = Harness::open(BANNER);
        harness.relog();
        assert!(watcher_live(&harness, WATCHER));
    }

    #[test]
    fn a_day_past_a_days_less_cond_expires_it_on_the_daily_refresh() {
        let mut harness = Harness::open(BANNER);
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(BEGIN.0 + 2 * DAY_MS));

        emit_player(
            &mut harness.world,
            harness.player,
            PlayerEventKind::DailyRefresh { boundaries: 2 },
        );
        harness.settle();

        let record = harness.record(BANNER);
        assert_eq!(record.conds_in(CondState::Expired), [COND_EARLY]);
        assert_eq!(harness.sent_of::<ActivityCondStateChangeNotify>().len(), 1);
    }

    #[test]
    fn a_login_re_evaluates_the_conds_of_an_ongoing_record() {
        let mut harness = Harness::open(BANNER);
        let player = harness.player;
        let mut activities = harness.world.get_mut::<Activities>(player).unwrap();
        let record = activities.records.get_mut(&ActivityId(BANNER)).unwrap();
        record
            .conds
            .insert(ActivityCondId(COND_DAY_ONE), CondState::Unmet);

        harness.relog();

        let record = harness.record(BANNER);
        assert!(record.conds_in(CondState::Met).contains(&COND_DAY_ONE));
    }
}
