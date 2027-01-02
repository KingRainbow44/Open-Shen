//! Cond groups: meet checks and updates.

pub(crate) mod exec;

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::basic::time::register_time;
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_quest::vars::quest_global_var;
use open_shen_proto::game::ActivityCondStateChangeNotify;
use open_shen_resources::{
    ActivityCondDefaultState, ActivityCondItem, ActivityCondRow, LogicType, NewActivityCondType,
    TypeName,
};
use open_shen_types::{QuestId, UnixMillis};
use tracing::debug;

use crate::event::ActivityCondChanged;
use crate::ids::{ActivityCondId, ActivityId};
use crate::index::ActivityIndex;
use crate::kind::kind_of;
use crate::play::mp::scene_play_reads;
use crate::record::{Activities, ActivityRecord, CondActive, CondState};
use crate::sale;
use crate::send_to;
use crate::world::group_bundle;
use crate::world::region_search;
use crate::world::transfer_point;

/// 7.2, the oldest client served by default: the save keeps no registration version.
const OLDEST_SERVED_VERSION: i64 = 702;

const DAY: Duration = Duration::from_secs(86_400);

/// Post-3.4 base types: no 3.4 code, so they arrive by excel name.
const NOT_TAKE_ALL_WATCHER: &str = "NEW_ACTIVITY_COND_NOT_TAKE_ALL_WATCHER";
const NOT_TAKE_ALL_SCORE_REWARD: &str = "NEW_ACTIVITY_COND_NOT_TAKE_ALL_SCORE_REWARD";
const DAYS_GREAT_EQUAL_GLOBAL_UNITY: &str = "NEW_ACTIVITY_COND_DAYS_GREAT_EQUAL_GLOBAL_UNITY";
const SCORE_REACH: &str = "NEW_ACTIVITY_COND_SCORE_REACH";
const REGISTER_DAYS_LESS_EQUAL: &str = "NEW_ACTIVITY_COND_REGISTER_DAYS_LESS_EQUAL";
const REGISTER_VERSION_GREAT_EQUAL: &str =
    "NEW_ACTIVITY_COND_REGISTER_VERSION_CONFIG_ID_GREAT_EQUAL";

/// What one player's conds read.
///
/// Quest and watcher reads come in as closures over the world.
pub struct CondCtx<'a> {
    pub now: UnixMillis,
    pub rules: DailyRules,
    pub register_time: UnixMillis,
    pub player_level: u32,
    pub record: &'a ActivityRecord,
    pub quest_finished: &'a dyn Fn(QuestId) -> bool,
    pub quest_var: &'a dyn Fn(u32) -> i32,
    /// A bundle finished under the record's activity, the group link's finished set.
    pub bundle_finished: &'a dyn Fn(u32) -> bool,
    /// The plays: whether a play is finished, then the region search of a play's search.
    pub play_finished: &'a dyn Fn(u32) -> bool,
    pub search_finished: &'a dyn Fn(u32, u32) -> bool,
    /// The mp play's scene play of the id, still in its activated phase.
    pub scene_play_activated: &'a dyn Fn(u32) -> bool,
}

impl CondCtx<'_> {
    /// 1 on the reset day of `since`, 0 before it.
    fn day_index(&self, since: UnixMillis) -> i64 {
        if self.now < since {
            return 0;
        }

        i64::from(boundaries_crossed(since, self.now, self.rules)) + 1
    }

    fn days_after(&self, days: i64) -> UnixMillis {
        let days = u32::try_from(days.max(0)).unwrap_or(u32::MAX);
        self.record.begin.saturating_add(DAY * days)
    }
}

/// `None` when the base does not know the cond type.
///
/// The kind's hook is asked next.
pub fn eval_item(item: &ActivityCondItem, ctx: &CondCtx) -> Option<bool> {
    use NewActivityCondType as Cond;

    let first = item.param(0);
    let all_ids = |test: &dyn Fn(u32) -> bool| {
        let mut ids = item.params.iter().map(|param| param.trim().parse::<u32>());
        !item.params.is_empty() && ids.all(|id| id.is_ok_and(test))
    };

    let record = ctx.record;
    let held = match &item.cond_type {
        TypeName::Known(Cond::TimeGreater) => {
            first.is_some_and(|days| ctx.now > ctx.days_after(days))
        }
        TypeName::Known(Cond::TimeLess) => first.is_some_and(|days| ctx.now < ctx.days_after(days)),
        TypeName::Known(Cond::PlayerLevelGreater) => {
            first.is_some_and(|level| i64::from(ctx.player_level) > level)
        }
        TypeName::Known(Cond::PlayerLevelGreatEqual) => {
            first.is_some_and(|level| i64::from(ctx.player_level) >= level)
        }
        TypeName::Known(Cond::QuestFinish | Cond::QuestFinishAllowQuickOpen) => {
            all_ids(&|quest| (ctx.quest_finished)(QuestId(quest)))
        }
        TypeName::Known(Cond::FinishWatcher) => {
            let finished = |id| record.finished_watchers.contains(&id);
            all_ids(&|id| finished(id) || record.taken_watchers.contains(&id))
        }
        TypeName::Known(Cond::DaysGreatEqual) => {
            first.is_some_and(|days| ctx.day_index(record.begin) >= days.max(1))
        }
        TypeName::Known(Cond::DaysLess) => {
            let today = ctx.day_index(record.begin);
            first.is_some_and(|days| today > 0 && today < days)
        }
        TypeName::Known(Cond::QuestGlobalVarEqual) => {
            let key = first.and_then(|key| u32::try_from(key).ok());
            let (Some(key), Some(value)) = (key, item.param(1)) else {
                return Some(false);
            };

            i64::from((ctx.quest_var)(key)) == value
        }
        TypeName::Known(Cond::GroupBundleFinished) => {
            let bundle = first.and_then(|bundle| u32::try_from(bundle).ok());
            bundle.is_some_and(|bundle| (ctx.bundle_finished)(bundle))
        }
        TypeName::Known(Cond::FinishRegionSearchLogic) => {
            let id = |slot| item.param(slot).and_then(|id| u32::try_from(id).ok());
            match (id(0), id(1)) {
                (Some(play), Some(search)) => (ctx.search_finished)(play, search),
                _ => false,
            }
        }
        TypeName::Known(Cond::FinishRegionSearch) => {
            let play = first.and_then(|play| u32::try_from(play).ok());
            play.is_some_and(|play| (ctx.play_finished)(play))
        }
        TypeName::Known(Cond::SceneMpPlayActivated) => {
            let play = first.and_then(|play| u32::try_from(play).ok());
            play.is_some_and(|play| (ctx.scene_play_activated)(play))
        }
        TypeName::Unknown(name) => match &**name {
            NOT_TAKE_ALL_WATCHER => !all_ids(&|id| record.taken_watchers.contains(&id)),
            NOT_TAKE_ALL_SCORE_REWARD => !all_ids(&|id| record.taken_score_rewards.contains(&id)),
            DAYS_GREAT_EQUAL_GLOBAL_UNITY => {
                first.is_some_and(|days| ctx.day_index(record.begin) >= days.max(1))
            }
            SCORE_REACH => first.is_some_and(|score| i64::from(record.score) >= score),
            REGISTER_DAYS_LESS_EQUAL => {
                let since = ctx.day_index(ctx.register_time);
                first.is_some_and(|days| since > 0 && since <= days)
            }
            REGISTER_VERSION_GREAT_EQUAL
                if first.is_some_and(|version| version <= OLDEST_SERVED_VERSION) =>
            {
                true
            }
            _ => return None,
        },
        TypeName::Known(_) => return None,
    };

    Some(held)
}

/// The cond's state first, then its items, under `condComb`.
pub fn eval_group(
    row: &ActivityCondRow,
    ctx: &CondCtx,
    kind_hook: &dyn Fn(&ActivityCondItem) -> Option<bool>,
) -> bool {
    if !ctx.record.is_open() {
        return false;
    }

    let state = match (
        ctx.record.cond_overrides.get(&ActivityCondId(row.cond_id)),
        row.default_state,
    ) {
        (Some(state), _) => *state == CondActive::Active,
        (None, Some(default)) => default == ActivityCondDefaultState::Active,
        // No server row: active, except on OR rows, which it would always meet.
        (None, None) => row.cond_comb != LogicType::Or,
    };

    let mut holds = vec![state];
    for item in &row.items {
        let held = eval_item(item, ctx).or_else(|| kind_hook(item));
        if held.is_none() {
            unknown(item);
        }
        holds.push(held.unwrap_or(false));
    }

    row.cond_comb.eval(&holds)
}

/// A cond is only `Expired` after `Met`, and a meet-once one stays so.
pub(crate) fn next_state(state: CondState, holds: bool, only_meet_once: bool) -> CondState {
    match (state, holds) {
        (CondState::Expired, true) if only_meet_once => CondState::Expired,
        (_, true) => CondState::Met,
        (CondState::Met, false) => CondState::Expired,
        (state, false) => state,
    }
}

/// Re-evaluates every cond of every open record.
///
/// Each changed record sends its cond lists.
pub fn update_conds(world: &mut World, player: Entity) {
    let Some(activities) = world.get::<Activities>(player) else {
        return;
    };

    let open: Vec<ActivityId> = activities
        .records
        .iter()
        .filter(|(_, record)| record.is_open())
        .map(|(&id, _)| id)
        .collect();
    for activity in open {
        update_record_conds(world, player, activity, Notify::Send);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notify {
    Send,
    Silent,
}

/// True when any cond of the record changed state.
pub(crate) fn update_record_conds(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    notify: Notify,
) -> bool {
    let changes = evaluate(world, player, activity, Reading::Live);
    apply_changes(world, player, activity, &changes, notify)
}

/// Settling updates every cond: the activity finished, so each met cond expires.
pub(crate) fn expire_record_conds(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    notify: Notify,
) {
    let changes = evaluate(world, player, activity, Reading::Finished);
    apply_changes(world, player, activity, &changes, notify);
}

/// Stores each change, emits it, runs its execs, then notifies, false when there is none.
fn apply_changes(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    changes: &[(ActivityCondId, CondState)],
    notify: Notify,
) -> bool {
    if changes.is_empty() {
        return false;
    }

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return false;
    };

    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return false;
    };

    let Some(record) = activities.records.get_mut(&activity) else {
        return false;
    };

    for &(cond, state) in changes {
        record.conds.insert(cond, state);
    }

    for &(cond_id, state) in changes {
        let changed = ActivityCondChanged { uid, activity_id: activity, cond_id, state };
        emit(world, changed);
    }

    exec::run_changed(world, player, activity, changes);
    if notify == Notify::Send {
        send_cond_lists(world, player, activity);
    }

    true
}

/// The cond id lists, read after the execs, which can move conds and sales.
fn send_cond_lists(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return;
    };
    let notify = ActivityCondStateChangeNotify {
        activity_id: activity.0,
        schedule_id: record.schedule_id.0,
        meet_cond_list: record.conds_in(CondState::Met),
        expire_cond_list: record.conds_in(CondState::Expired),
        activated_sale_id_list: sale::activated_in(world, player, &[activity])
            .into_iter()
            .collect(),
        disable_transfer_point_interaction_list: transfer_point::disabled_in(
            world,
            player,
            &[activity],
        ),
        ..ActivityCondStateChangeNotify::default()
    };

    send_to(world, player, notify);
}

/// `Finished` is the vector check on a finished activity: no cond holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Live,
    Finished,
}

fn evaluate(
    world: &World,
    player: Entity,
    activity: ActivityId,
    reading: Reading,
) -> Vec<(ActivityCondId, CondState)> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.activity();
    let Some(row) = tables.activities.get(activity.0) else {
        return Vec::new();
    };

    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
    else {
        return Vec::new();
    };

    let kind = kind_of(world, &row.activity_type);
    let hook = |item: &ActivityCondItem| (kind.cond)(world, player, activity, item);
    let conds = world.resource::<ActivityIndex>().activity_conds(activity);
    let live = reading == Reading::Live;
    let away = !in_own_world(world, player);

    with_ctx(world, player, activity, record, |ctx| {
        let mut changes = Vec::new();
        for &id in conds {
            let Some(cond_row) = tables.conds.get(id.0) else {
                continue;
            };

            if live && away && reads_own_world(cond_row) {
                continue;
            }

            let holds = live && eval_group(cond_row, ctx, &hook);
            let old = record.conds.get(&id).copied().unwrap_or(CondState::Unmet);
            let new = next_state(old, holds, cond_row.is_only_meet_once);
            if new != old {
                changes.push((id, new));
            }
        }

        changes
    })
}

/// The group link's world-owner parts, which these items read, load only in the player's own world.
pub(crate) fn in_own_world(world: &World, player: Entity) -> bool {
    let owner = world.resource::<WorldOwner>().uid;
    world
        .get::<PlayerUid>(player)
        .is_some_and(|uid| uid.0 == owner)
}

/// Owner-only group link parts: a guest's world has none, so these conds hold until home.
fn reads_own_world(row: &ActivityCondRow) -> bool {
    use NewActivityCondType as Cond;

    row.items.iter().any(|item| {
        matches!(
            item.cond_type,
            TypeName::Known(
                Cond::GroupBundleFinished
                    | Cond::FinishRegionSearch
                    | Cond::FinishRegionSearchLogic
            )
        )
    })
}

/// Builds the player's `CondCtx` over `activity`'s `record` and hands it to `read`.
pub(crate) fn with_ctx<R>(
    world: &World,
    player: Entity,
    activity: ActivityId,
    record: &ActivityRecord,
    read: impl FnOnce(&CondCtx) -> R,
) -> R {
    let quest_finished = |quest: QuestId| is_quest_finished(world, player, quest);
    let quest_var = |key: u32| quest_global_var(world, player, key);
    let is_finished = group_bundle::reads(world).is_finished;
    let bundle_finished = |bundle: u32| is_finished(world, player, activity.0, bundle);
    let finished = region_search::finish_reads(world);
    let play_finished = |play: u32| (finished.play)(world, player, play);
    let search_finished = |play: u32, search: u32| (finished.search)(world, player, play, search);
    let activated = scene_play_reads(world).activated;
    let scene_play_activated = |play: u32| activated(world, player, play);
    let ctx = CondCtx {
        now: world.resource::<WallClock>().now(),
        rules: *world.resource::<DailyRules>(),
        register_time: register_time(world, player),
        player_level: world.get::<PlayerLevel>(player).map_or(0, |level| level.0),
        record,
        quest_finished: &quest_finished,
        quest_var: &quest_var,
        bundle_finished: &bundle_finished,
        play_finished: &play_finished,
        search_finished: &search_finished,
        scene_play_activated: &scene_play_activated,
    };

    read(&ctx)
}

/// Quest execs `ACTIVE/INACTIVE_ACTIVITY_COND_STATE`.
///
/// Every open record listing the cond takes it.
pub fn set_cond_state(world: &mut World, player: Entity, cond: ActivityCondId, state: CondActive) {
    let listed = world.resource::<ActivityIndex>().cond(cond).to_vec();
    let Some(mut activities) = world.get_mut::<Activities>(player) else {
        return;
    };

    let mut touched = Vec::new();
    for activity in listed {
        if let Some(record) = activities
            .records
            .get_mut(&activity)
            .filter(|record| record.is_open())
        {
            record.cond_overrides.insert(cond, state);
            touched.push(activity);
        }
    }

    for activity in touched {
        update_record_conds(world, player, activity, Notify::Send);
    }
}

/// One `debug!` per unknown type per process.
fn unknown(item: &ActivityCondItem) {
    static SEEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let name = match &item.cond_type {
        TypeName::Known(kind) => kind.excel_name().to_owned(),
        TypeName::Unknown(name) => name.to_string(),
    };

    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if seen.insert(name.clone()) {
        debug!("activity cond type {name} has no base reading; it reads false");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::world::{WorldKind, WorldOwner};
    use open_shen_resources::LogicType;
    use open_shen_types::{Uid, UnixMillis};

    use super::*;
    use crate::ids::ActivityScheduleId;
    use crate::play::mp::ScenePlayChange;
    use crate::record::ActivityPhase;
    use crate::testing::{
        COND_DIG_BUNDLE, COND_ISLAND, COND_SCENE_PLAY_OPEN, COND_SEARCH_FINISHED, Caught,
        DIG_BUNDLE, DRAGONSPINE, GROUPED_DIG, Harness, REGION_PLAY, REGION_SEARCH, SCENE_PLAY,
        SUMMER, UID, WATER_SPIRIT,
    };

    /// The world a guest visits.
    const HOST: Uid = Uid(UID.0 + 1);

    /// 2026-11-18 12:00 UTC.
    ///
    /// The schedule began at the 04:00 reset of that day.
    const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
    const BEGIN: UnixMillis = UnixMillis(1_794_974_400_000);
    const DAY_MS: u64 = 86_400_000;
    /// The one bundle `eval_at`'s activity finished.
    const FINISHED_BUNDLE: u32 = 50_490_401;
    const FINISHED_PLAY: u32 = 1001;
    const FINISHED_SEARCH: u32 = 10_010_101;
    const ACTIVATED_SCENE_PLAY: u32 = 3;

    fn item(cond_type: NewActivityCondType, params: &[&str]) -> ActivityCondItem {
        named(TypeName::Known(cond_type), params)
    }

    fn named(cond_type: TypeName<NewActivityCondType>, params: &[&str]) -> ActivityCondItem {
        ActivityCondItem {
            cond_type,
            params: params.iter().map(|param| (*param).into()).collect(),
        }
    }

    fn record() -> ActivityRecord {
        ActivityRecord::new(
            ActivityScheduleId(1),
            BEGIN,
            UnixMillis(BEGIN.0 + 30 * DAY_MS),
        )
    }

    fn eval_at(item: &ActivityCondItem, now: UnixMillis, record: &ActivityRecord) -> Option<bool> {
        let finished = |quest: QuestId| quest == QuestId(7);
        let ctx = CondCtx {
            now,
            rules: DailyRules::default(),
            register_time: BEGIN,
            player_level: 30,
            record,
            quest_finished: &finished,
            quest_var: &|key| if key == 9 { 2 } else { 0 },
            bundle_finished: &|bundle| bundle == FINISHED_BUNDLE,
            play_finished: &|play| play == FINISHED_PLAY,
            search_finished: &|play, search| (play, search) == (FINISHED_PLAY, FINISHED_SEARCH),
            scene_play_activated: &|play| play == ACTIVATED_SCENE_PLAY,
        };

        eval_item(item, &ctx)
    }

    fn eval(item: &ActivityCondItem) -> Option<bool> {
        eval_at(item, NOW, &record())
    }

    fn row(items: Vec<ActivityCondItem>, cond_comb: LogicType) -> ActivityCondRow {
        ActivityCondRow {
            cond_id: 3,
            items,
            cond_comb,
            ..ActivityCondRow::default()
        }
    }

    fn group(row: &ActivityCondRow, record: &ActivityRecord) -> bool {
        let ctx = CondCtx {
            now: NOW,
            rules: DailyRules::default(),
            register_time: BEGIN,
            player_level: 30,
            record,
            quest_finished: &|_| false,
            quest_var: &|_| 0,
            bundle_finished: &|_| false,
            play_finished: &|_| false,
            search_finished: &|_, _| false,
            scene_play_activated: &|_| false,
        };
        eval_group(row, &ctx, &|_| None)
    }

    #[test]
    fn days_great_equal_counts_from_the_first_reset_day() {
        let third_day = item(NewActivityCondType::DaysGreatEqual, &["3"]);
        let day = |days: u64| UnixMillis(NOW.0 + days * DAY_MS);

        assert_eq!(eval_at(&third_day, day(1), &record()), Some(false));
        assert_eq!(eval_at(&third_day, day(2), &record()), Some(true));
        let before = UnixMillis(BEGIN.0 - 1);
        assert_eq!(
            eval_at(
                &item(NewActivityCondType::DaysGreatEqual, &["0"]),
                before,
                &record()
            ),
            Some(false)
        );
    }

    #[test]
    fn days_less_expires_after_the_given_day() {
        let before_day_three = item(NewActivityCondType::DaysLess, &["3"]);
        let day = |days: u64| UnixMillis(NOW.0 + days * DAY_MS);
        assert_eq!(eval_at(&before_day_three, day(1), &record()), Some(true));
        assert_eq!(eval_at(&before_day_three, day(2), &record()), Some(false));
    }

    #[test]
    fn quest_finish_reads_the_quest_crate() {
        let one = item(NewActivityCondType::QuestFinish, &["7"]);
        let both = item(NewActivityCondType::QuestFinishAllowQuickOpen, &["7", "8"]);
        assert_eq!((eval(&one), eval(&both)), (Some(true), Some(false)));
    }

    #[test]
    fn level_time_var_watcher_and_score_conds_read_their_inputs() {
        let mut scored = record();
        scored.score = 40;
        scored.finished_watchers.insert(15);

        let reach = named(TypeName::Unknown(SCORE_REACH.into()), &["40"]);
        let checks = [
            (
                item(NewActivityCondType::PlayerLevelGreatEqual, &["30"]),
                true,
            ),
            (
                item(NewActivityCondType::PlayerLevelGreater, &["30"]),
                false,
            ),
            (item(NewActivityCondType::TimeGreater, &["0"]), true),
            (item(NewActivityCondType::TimeGreater, &["1"]), false),
            (
                item(NewActivityCondType::QuestGlobalVarEqual, &["9", "2"]),
                true,
            ),
            (
                item(NewActivityCondType::FinishWatcher, &["15", "16"]),
                false,
            ),
            (item(NewActivityCondType::FinishWatcher, &["15"]), true),
        ];
        for (cond, expected) in checks {
            assert_eq!(eval_at(&cond, NOW, &scored), Some(expected), "{cond:?}");
        }

        assert_eq!(eval_at(&reach, NOW, &scored), Some(true));
    }

    #[test]
    fn not_take_all_watcher_turns_false_after_the_last_claim() {
        let cond = named(
            TypeName::Unknown(NOT_TAKE_ALL_WATCHER.into()),
            &["15", "16"],
        );
        let mut claimed = record();
        claimed.taken_watchers.insert(15);

        assert_eq!(eval_at(&cond, NOW, &claimed), Some(true));
        claimed.taken_watchers.insert(16);
        assert_eq!(eval_at(&cond, NOW, &claimed), Some(false));
    }

    #[test]
    fn register_days_count_from_the_registration_reset_day() {
        let cond = named(TypeName::Unknown(REGISTER_DAYS_LESS_EQUAL.into()), &["2"]);
        let day = |days: u64| UnixMillis(NOW.0 + days * DAY_MS);
        assert_eq!(eval_at(&cond, day(1), &record()), Some(true));
        assert_eq!(eval_at(&cond, day(2), &record()), Some(false));
    }

    #[test]
    fn every_account_registered_on_the_oldest_served_version_or_later() {
        let since = |version: &str| {
            let name = TypeName::Unknown(REGISTER_VERSION_GREAT_EQUAL.into());
            eval(&named(name, &[version]))
        };

        assert_eq!((since("601"), since("702")), (Some(true), Some(true)));
        assert_eq!(since("703"), None);
    }

    #[test]
    fn group_bundle_finished_reads_the_activitys_finished_bundles() {
        let finished = FINISHED_BUNDLE.to_string();
        let cond = NewActivityCondType::GroupBundleFinished;
        let bundle = |params: &[&str]| eval(&item(cond, params));

        assert_eq!(bundle(&[&finished]), Some(true));
        assert_eq!(bundle(&["50490403"]), Some(false));
        assert_eq!(bundle(&[]), Some(false));
    }

    #[test]
    fn finish_region_search_reads_the_play_and_its_logic_twin_the_search() {
        let play = |params: &[&str]| eval(&item(NewActivityCondType::FinishRegionSearch, params));
        let search =
            |params: &[&str]| eval(&item(NewActivityCondType::FinishRegionSearchLogic, params));

        assert_eq!(play(&["1001"]), Some(true));
        assert_eq!(play(&["1002"]), Some(false));
        assert_eq!(play(&[]), Some(false));
        assert_eq!(search(&["1001", "10010101"]), Some(true));
        assert_eq!(search(&["1001", "10010102"]), Some(false));
        assert_eq!(search(&["1001"]), Some(false));
    }

    #[test]
    fn scene_mp_play_activated_reads_only_a_play_still_activated() {
        let cond = NewActivityCondType::SceneMpPlayActivated;
        let activated = |params: &[&str]| eval(&item(cond, params));

        assert_eq!(activated(&[&ACTIVATED_SCENE_PLAY.to_string()]), Some(true));
        assert_eq!(activated(&["4"]), Some(false));
        assert_eq!(activated(&["play"]), Some(false));
        assert_eq!(activated(&[]), Some(false));
    }

    #[test]
    fn an_unknown_cond_type_asks_the_kind_and_defaults_to_false() {
        let salvage = item(NewActivityCondType::FinishSalvageStage, &["1"]);
        let later = named(
            TypeName::Unknown("NEW_ACTIVITY_COND_LAN_V5_CARD".into()),
            &["1"],
        );
        let row = row(vec![salvage.clone(), later], LogicType::And);
        let ctx_record = record();
        let ctx = CondCtx {
            now: NOW,
            rules: DailyRules::default(),
            register_time: BEGIN,
            player_level: 30,
            record: &ctx_record,
            quest_finished: &|_| false,
            quest_var: &|_| 0,
            bundle_finished: &|_| false,
            play_finished: &|_| false,
            search_finished: &|_, _| false,
            scene_play_activated: &|_| false,
        };

        assert_eq!(eval(&salvage), None);
        assert!(!eval_group(&row, &ctx, &|_| None));
        assert!(eval_group(&row, &ctx, &|_| Some(true)));
    }

    #[test]
    fn a_cond_group_without_comb_is_an_and() {
        let level = item(NewActivityCondType::PlayerLevelGreatEqual, &["0"]);
        let never = item(NewActivityCondType::QuestFinish, &["1"]);

        assert!(!group(
            &row(vec![level.clone(), never.clone()], LogicType::None),
            &record()
        ));
        assert!(group(
            &row(vec![level.clone(), never], LogicType::Or),
            &record()
        ));
        assert!(group(&row(vec![level], LogicType::None), &record()));
    }

    #[test]
    fn an_or_group_with_no_item_holding_is_not_met_until_activated() {
        let never = item(NewActivityCondType::QuestFinish, &["1"]);
        let or = row(vec![never.clone(), never], LogicType::Or);
        let mut activated = record();
        activated
            .cond_overrides
            .insert(ActivityCondId(3), CondActive::Active);

        assert!(!group(&or, &record()));
        assert!(group(&or, &activated));
    }

    #[test]
    fn a_server_default_state_replaces_the_or_stand_in() {
        let level = item(NewActivityCondType::PlayerLevelGreatEqual, &["0"]);
        let never = item(NewActivityCondType::QuestFinish, &["1"]);
        let inactive_and = ActivityCondRow {
            default_state: Some(ActivityCondDefaultState::Inactive),
            ..row(vec![level], LogicType::And)
        };

        let active_or = ActivityCondRow {
            default_state: Some(ActivityCondDefaultState::Active),
            ..row(vec![never], LogicType::Or)
        };

        assert!(!group(&inactive_and, &record()));
        assert!(group(&active_or, &record()));
    }

    #[test]
    fn a_chess_step_cond_meets_from_day_three_once_its_quest_is_finished() {
        let chess = ActivityCondRow {
            cond_id: 2_012_011,
            items: vec![
                item(NewActivityCondType::DaysGreatEqual, &["3"]),
                item(NewActivityCondType::DaysLess, &["19"]),
                item(NewActivityCondType::QuestFinish, &["4005610"]),
            ],
            cond_comb: LogicType::And,
            default_state: Some(ActivityCondDefaultState::Active),
            ..ActivityCondRow::default()
        };

        let held = |days: u64, finished: bool| {
            let record = record();
            let quest_finished = |quest: QuestId| finished && quest == QuestId(4_005_610);
            let ctx = CondCtx {
                now: UnixMillis(NOW.0 + days * DAY_MS),
                rules: DailyRules::default(),
                register_time: BEGIN,
                player_level: 30,
                record: &record,
                quest_finished: &quest_finished,
                quest_var: &|_| 0,
                bundle_finished: &|_| false,
                play_finished: &|_| false,
                search_finished: &|_, _| false,
                scene_play_activated: &|_| false,
            };

            eval_group(&chess, &ctx, &|_| None)
        };

        assert!(!held(0, true));
        assert!(!held(2, false));
        assert!(held(2, true));
    }

    #[test]
    fn an_inactive_override_makes_the_group_false() {
        let level = item(NewActivityCondType::PlayerLevelGreatEqual, &["0"]);
        let mut overridden = record();
        overridden
            .cond_overrides
            .insert(ActivityCondId(3), CondActive::Inactive);
        assert!(!group(&row(vec![level], LogicType::None), &overridden));
    }

    #[test]
    fn a_cond_a_blossom_refresh_pairs_with_the_activity_is_tracked_outside_its_group() {
        let harness = Harness::open(SUMMER);

        let met = harness.record(SUMMER).conds_in(CondState::Met);
        let mut changed = harness.caught().conds.iter().map(|changed| changed.cond_id);
        assert_eq!(met, [COND_ISLAND]);
        assert!(changed.any(|cond| cond == ActivityCondId(COND_ISLAND)));
    }

    #[test]
    fn a_settled_record_holds_no_cond() {
        let mut settled = record();
        settled.phase = ActivityPhase::Settled;
        assert!(!group(&row(Vec::new(), LogicType::None), &settled));
    }

    fn visit(harness: &mut Harness, owner: Uid) {
        let kind = WorldKind::Big;
        harness
            .world
            .insert_resource(WorldOwner { uid: owner, kind });
    }

    fn recheck(harness: &mut Harness) {
        crate::calendar::lifecycle::on_region_search_finished(&mut harness.world, UID);
        harness.settle();
    }

    #[test]
    fn a_guests_recheck_keeps_a_met_bundle_cond_that_home_expires() {
        let mut harness = Harness::open(GROUPED_DIG);
        let met = |harness: &Harness| harness.record(GROUPED_DIG).conds_in(CondState::Met);
        harness.finish_bundle(GROUPED_DIG, DIG_BUNDLE);
        harness.world.resource_mut::<Caught>().finished.clear();

        visit(&mut harness, HOST);
        recheck(&mut harness);
        assert_eq!(met(&harness), [COND_DIG_BUNDLE]);

        visit(&mut harness, UID);
        recheck(&mut harness);
        assert!(met(&harness).is_empty());
    }

    #[test]
    fn a_guests_recheck_keeps_a_met_region_search_cond_that_home_expires() {
        let mut harness = Harness::open(WATER_SPIRIT);
        let met = |harness: &Harness| harness.record(WATER_SPIRIT).conds_in(CondState::Met);
        harness.finish_region_search(REGION_PLAY, REGION_SEARCH, false);
        harness
            .world
            .resource_mut::<Caught>()
            .finished_searches
            .clear();

        visit(&mut harness, HOST);
        recheck(&mut harness);
        assert_eq!(met(&harness), [COND_SEARCH_FINISHED]);

        visit(&mut harness, UID);
        recheck(&mut harness);
        assert!(met(&harness).is_empty());
    }

    #[test]
    fn a_guests_settle_still_expires_a_met_region_search_cond() {
        let mut harness = Harness::open(WATER_SPIRIT);
        harness.finish_region_search(REGION_PLAY, REGION_SEARCH, false);
        visit(&mut harness, HOST);

        harness.apply_next(Vec::new());

        let expired = harness.record(WATER_SPIRIT).conds_in(CondState::Expired);
        assert_eq!(expired, [COND_SEARCH_FINISHED]);
    }

    fn set_scene_play_activated(harness: &mut Harness, activated: bool) {
        let mut caught = harness.world.resource_mut::<Caught>();
        if activated {
            caught.activated_scene_plays.insert(SCENE_PLAY);
        } else {
            caught.activated_scene_plays.remove(&SCENE_PLAY);
        }
    }

    fn scene_play_changes(harness: &Harness) -> Vec<(u32, ScenePlayChange)> {
        let toggles = harness.caught().scene_plays.iter();
        toggles
            .map(|toggle| (toggle.play_id, toggle.change))
            .collect()
    }

    #[test]
    fn an_activated_scene_play_meets_its_cond_which_expires_once_the_play_moves_on() {
        let mut harness = Harness::open(DRAGONSPINE);
        let met = |harness: &Harness| harness.record(DRAGONSPINE).conds_in(CondState::Met);
        let before = met(&harness);

        set_scene_play_activated(&mut harness, true);
        recheck(&mut harness);
        let activated = (met(&harness), scene_play_changes(&harness));
        set_scene_play_activated(&mut harness, false);
        recheck(&mut harness);

        assert!(before.is_empty());

        let opened = vec![(SCENE_PLAY, ScenePlayChange::Open)];
        assert_eq!(activated, (vec![COND_SCENE_PLAY_OPEN], opened));

        let expired = harness.record(DRAGONSPINE).conds_in(CondState::Expired);
        assert_eq!(expired, [COND_SCENE_PLAY_OPEN]);
        assert_eq!(
            scene_play_changes(&harness),
            [
                (SCENE_PLAY, ScenePlayChange::Open),
                (SCENE_PLAY, ScenePlayChange::Close)
            ]
        );
    }

    #[test]
    fn the_activity_ending_expires_a_met_scene_play_cond_and_closes_its_play() {
        let mut harness = Harness::open(DRAGONSPINE);
        set_scene_play_activated(&mut harness, true);
        recheck(&mut harness);

        harness.apply_next(Vec::new());

        let expired = harness.record(DRAGONSPINE).conds_in(CondState::Expired);
        assert_eq!(expired, [COND_SCENE_PLAY_OPEN]);
        let changes = scene_play_changes(&harness);
        assert_eq!(changes.last(), Some(&(SCENE_PLAY, ScenePlayChange::Close)));
    }

    #[test]
    fn a_met_cond_that_stops_holding_becomes_expired() {
        assert_eq!(next_state(CondState::Met, false, false), CondState::Expired);
    }

    #[test]
    fn an_expired_cond_that_holds_again_returns_to_met() {
        assert_eq!(next_state(CondState::Expired, true, false), CondState::Met);
    }

    #[test]
    fn an_only_meet_once_cond_stays_expired() {
        assert_eq!(
            next_state(CondState::Expired, true, true),
            CondState::Expired
        );
        assert_eq!(next_state(CondState::Unmet, true, true), CondState::Met);
    }

    #[test]
    fn an_unmet_cond_never_becomes_expired() {
        assert_eq!(next_state(CondState::Unmet, false, false), CondState::Unmet);
    }
}
