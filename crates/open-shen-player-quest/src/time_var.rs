//! Quest time vars: the second a parent marked a key, which the time var conds and contents age.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_proto::game as wire;
use open_shen_resources::{QuestCond, QuestCondType, QuestContent, QuestExec, RefreshType};
use open_shen_types::{MainQuestId, Retcode, UnixMillis};
use tracing::{debug, error};

use crate::cond::CondCx;
use crate::content::{ContentCx, ContentEvent, Step};
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::notify::{audience, send_parent_update};
use crate::state::QuestBook;
use crate::tables;
use crate::trigger::{accept_by_cond, update};

/// Official `QUEST_TIME_VAR_LEN`: keys 0 to 9.
const TIME_VAR_LEN: u32 = 10;
/// Official `tryStartCheckQuestTimeVarTimer`'s period.
const CHECK_PERIOD: Duration = Duration::from_secs(300);
const HOUR_SECS: i64 = 3600;

/// Runtime only: the running check timer, started at most once per player.
#[derive(Component, Debug)]
struct CheckTimer;

/// Official `refreshQuestTimeVar`: `params[0]` the key of the exec's own parent, set to now.
pub(crate) fn init_time_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let key = ExecParams::of(exec).u32(0)?;
    if key >= TIME_VAR_LEN {
        return Err(ExecError::Refused(Retcode::FAIL));
    }
    let now = now_secs(cx.world);
    let mut book = cx
        .world
        .get_mut::<QuestBook>(cx.player)
        .ok_or(ExecError::Refused(Retcode::FAIL))?;
    let parent = book
        .parents
        .get_mut(&cx.main)
        .ok_or(ExecError::Refused(Retcode::FAIL))?;
    parent.time_vars.insert(key, now);

    send_time_vars(cx.world, cx.player, cx.main);
    start_check_timer(cx.world, cx.player);
    Ok(())
}

/// Official `clearQuestTimeVar`: `params[0]` the parent (0 is the exec's own), `params[1]` the key.
pub(crate) fn clear_time_var(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let main = match params.u32(0)? {
        0 => cx.main,
        main => MainQuestId(main),
    };
    let key = params.u32(1)?;
    let mut book = cx
        .world
        .get_mut::<QuestBook>(cx.player)
        .ok_or(ExecError::Refused(Retcode::FAIL))?;
    let parent = book
        .parents
        .get_mut(&main)
        .ok_or(ExecError::Refused(Retcode::FAIL))?;

    if parent.time_vars.remove(&key).is_some() {
        send_time_vars(cx.world, cx.player, main);
    }
    Ok(())
}

/// `params[0]` the parent, `params[1]` the key, `params[2]` the hours.
pub(crate) fn time_var_gt_eq_cond(cx: &CondCx, cond: &QuestCond) -> bool {
    let [main, key, hours, ..] = cond.params[..] else {
        return false;
    };
    elapsed(cx.world, cx.player, main, key).is_some_and(|(set, now)| hours_passed(set, now, hours))
}

/// `params[0]` the parent, `params[1]` the key, `params[2]` the reset days.
pub(crate) fn time_var_pass_day_cond(cx: &CondCx, cond: &QuestCond) -> bool {
    let [main, key, days, ..] = cond.params[..] else {
        return false;
    };
    elapsed(cx.world, cx.player, main, key)
        .is_some_and(|(set, now)| days_passed(cx.world, set, now, days))
}

/// The hours in `param_str`; only the check timer moves it, never the start refresh.
pub(crate) fn time_var_gt_eq(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    timed_content(cx, content, event, hours_passed_in)
}

/// The reset days in `param_str`, as `TIME_VAR_GT_EQ`.
pub(crate) fn time_var_pass_day(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    timed_content(cx, content, event, days_passed)
}

/// Recovered: a `RefreshPolicyExcelConfigData` id in `param_str`, a missing one as one reset.
pub(crate) fn time_var_pass_refresh_policy(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    timed_content(cx, content, event, policy_passed)
}

/// Official `onLogin`: the check timer runs again when any parent holds a time var.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let any = world
        .get::<QuestBook>(player)
        .is_some_and(|book| book.parents().any(|parent| !parent.time_vars.is_empty()));
    if any {
        start_check_timer(world, player);
    }
}

/// Every time var keeps the age it had; each moved parent's map is sent as `init_time_var` does.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = rewound.back_secs();
    if back == 0 {
        return;
    }

    let mut books = world.query::<(Entity, &mut QuestBook)>();
    let mut moved = Vec::new();
    for (player, mut book) in books.iter_mut(world) {
        if book.parents().all(|parent| parent.time_vars.is_empty()) {
            continue;
        }
        for parent in book.parents.values_mut() {
            if parent.time_vars.is_empty() {
                continue;
            }
            for set in parent.time_vars.values_mut() {
                *set = set.saturating_sub(back);
            }
            moved.push((player, parent.id));
        }
    }

    for (player, main) in moved {
        send_time_vars(world, player, main);
    }
}

/// Official `isParamMatch`: an unreadable `param_str` matches, a blank one is 0.
fn timed_content(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
    passed: fn(&World, u32, u32, i64) -> bool,
) -> Option<Step> {
    if *event != ContentEvent::TimeVarCheck {
        return None;
    }
    let [main, key, ..] = content.params[..] else {
        return None;
    };
    let threshold = match content.param_str.trim() {
        "" => 0,
        raw => match raw.parse::<u32>() {
            Ok(threshold) if raw == &*content.param_str => i64::from(threshold),
            _ => return Some(Step::Set(1)),
        },
    };

    let (set, now) = elapsed(cx.world, cx.player, main, key)?;
    passed(cx.world, set, now, threshold).then_some(Step::Set(1))
}

/// The second the key was set and now; `None` when unset or set ahead of now.
fn elapsed(world: &World, player: Entity, main: i64, key: i64) -> Option<(u32, u32)> {
    let main = MainQuestId(u32::try_from(main).ok()?);
    let key = u32::try_from(key).ok()?;
    let set = *world
        .get::<QuestBook>(player)?
        .parent(main)?
        .time_vars
        .get(&key)?;
    let now = now_secs(world);
    if set == 0 {
        return None;
    }
    if now < set {
        debug!("time var {key} of {main} set at {set}, after now {now}");
        return None;
    }

    Some((set, now))
}

fn hours_passed(set: u32, now: u32, hours: i64) -> bool {
    i64::from(now - set) >= HOUR_SECS * hours
}

fn hours_passed_in(_: &World, set: u32, now: u32, hours: i64) -> bool {
    hours_passed(set, now, hours)
}

/// Official `getTimeDay` with the `NextDayClock` offset: reset boundaries, not 24 hours.
fn days_passed(world: &World, set: u32, now: u32, days: i64) -> bool {
    let rules = daily_rules(world);
    let millis = |secs: u32| UnixMillis(u64::from(secs) * 1000);
    i64::from(boundaries_crossed(millis(set), millis(now), rules)) >= days
}

fn daily_rules(world: &World) -> DailyRules {
    world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default()
}

/// Guessed: no row is one reset, an unknown type is `time` resets, a typeless row never passes.
fn policy_passed(world: &World, set: u32, now: u32, policy: i64) -> bool {
    let data = tables(world);
    let row = u32::try_from(policy)
        .ok()
        .and_then(|id| data.scene().refresh_policies.get(id));
    let Some(row) = row else {
        return days_passed(world, set, now, 1);
    };
    if row.refresh_type == RefreshType::Unknown {
        let days = row.time.first().copied().unwrap_or(1);
        return days_passed(world, set, now, i64::from(days));
    }

    let zone = daily_rules(world).timezone;
    row.next_refresh(i64::from(set), zone)
        .is_some_and(|next| i64::from(now) >= next)
}

fn now_secs(world: &World) -> u32 {
    (world.resource::<WallClock>().now().0 / 1000) as u32
}

/// Official `notifyQuestTimeVar`, plus the parent update: the 7.2 client has no such notify.
fn send_time_vars(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let Some(parent) = world
        .get::<QuestBook>(player)
        .and_then(|book| book.parent(main))
    else {
        return;
    };
    let notify = wire::QuestUpdateQuestTimeVarNotify {
        time_var_map: parent.time_vars.clone(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
    send_parent_update(world, player, main);
}

/// Official `tryStartCheckQuestTimeVarTimer`: started once, never stopped, checking at once.
fn start_check_timer(world: &mut World, player: Entity) {
    if world.get::<CheckTimer>(player).is_some() {
        return;
    }
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: CHECK_PERIOD,
        repeat: Repeat::Every(CHECK_PERIOD),
        owner: player,
        callback: on_check,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(_) => {
            world.entity_mut(player).insert(CheckTimer);
        }
        Err(error) => error!("time var check timer for {player} not scheduled: {error}"),
    }
    check(world, player);
}

fn on_check(world: &mut World, fired: Fired) {
    check(world, fired.owner);
}

/// Official `updateTimeVarQuest`: the contents first, then the accepts.
fn check(world: &mut World, player: Entity) {
    update(world, player, ContentEvent::TimeVarCheck);
    accept_by_cond(world, player, QuestCondType::TimeVarGtEq, None);
    accept_by_cond(world, player, QuestCondType::TimeVarPassDay, None);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_resources::{
        QuestContentType, RefreshPolicyRow, ResourcePack, SceneTables, Table, TypeName,
    };

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::gate::Gate;
    use crate::handler::Handlers;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        Harness, MAIN, NOW, QUEST, TIME_ACCEPTED, TIME_MAIN, TIME_QUEST, of, run_exec,
    };

    const HOUR_MS: u64 = 3_600_000;

    fn timed() -> Harness {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: TIME_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        harness.sent();
        harness
    }

    fn time_vars(harness: &Harness) -> BTreeMap<u32, u32> {
        harness.book().parent(TIME_MAIN).unwrap().time_vars.clone()
    }

    fn mark(harness: &mut Harness, key: u32, at: UnixMillis) {
        let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
        let parent = book.parents.get_mut(&TIME_MAIN).unwrap();
        parent.time_vars.insert(key, (at.0 / 1000) as u32);
    }

    fn set_clock(harness: &mut Harness, at: UnixMillis) {
        harness.world.resource_mut::<WallClock>().set(at);
    }

    fn after(hours: u64) -> UnixMillis {
        UnixMillis(NOW.0 + hours * HOUR_MS)
    }

    fn time_cond(kind: QuestCondType, amount: i64) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            params: vec![i64::from(TIME_MAIN.0), 0, amount],
            ..QuestCond::default()
        }
    }

    fn cond_holds(
        harness: &Harness,
        cond: &QuestCond,
        eval: fn(&CondCx, &QuestCond) -> bool,
    ) -> bool {
        let cx = CondCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
        };
        eval(&cx, cond)
    }

    fn fire(harness: &mut Harness) {
        fire_due(&mut harness.world, &mut |_| {});
        harness.settle();
    }

    #[test]
    fn init_time_var_marks_now_on_the_exec_s_parent_and_sends_the_whole_map() {
        let mut harness = timed();

        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["3"]).unwrap();

        let now = harness.now_secs();
        assert_eq!(time_vars(&harness), BTreeMap::from([(3, now)]));
        let sent: Vec<wire::QuestUpdateQuestTimeVarNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].time_var_map, BTreeMap::from([(3, now)]));
        assert_eq!(sent[0].parent_quest_id, 0);
    }

    #[test]
    fn a_time_var_change_also_sends_its_parent_carrying_the_map() {
        let mut harness = timed();

        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["3"]).unwrap();
        let marked: Vec<wire::FinishedParentQuestUpdateNotify> = of(&harness.sent());
        run_exec(
            &mut harness,
            TIME_QUEST,
            TIME_MAIN,
            clear_time_var,
            &["0", "3"],
        )
        .unwrap();
        let cleared: Vec<wire::FinishedParentQuestUpdateNotify> = of(&harness.sent());

        let now = harness.now_secs();
        let [marked] = &marked[..] else {
            panic!("one parent update per mark, got {marked:?}");
        };
        assert_eq!(marked.parent_quest_list.len(), 1);
        assert_eq!(marked.parent_quest_list[0].parent_quest_id, TIME_MAIN.0);
        assert_eq!(
            marked.parent_quest_list[0].time_var_map,
            BTreeMap::from([(3, now)])
        );
        let [cleared] = &cleared[..] else {
            panic!("one parent update per clear, got {cleared:?}");
        };
        assert!(cleared.parent_quest_list[0].time_var_map.is_empty());
    }

    #[test]
    fn init_time_var_refuses_a_key_past_nine_and_a_parent_never_accepted() {
        let mut harness = timed();

        let past = run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["10"]);
        let unaccepted = run_exec(&mut harness, QUEST, MAIN, init_time_var, &["0"]);

        assert!(matches!(past, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(unaccepted, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(time_vars(&harness).is_empty());
    }

    #[test]
    fn clear_time_var_reads_parent_0_as_its_own_and_notifies_only_a_cleared_key() {
        let mut harness = timed();
        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["3"]).unwrap();
        harness.sent();

        run_exec(
            &mut harness,
            TIME_QUEST,
            TIME_MAIN,
            clear_time_var,
            &["0", "4"],
        )
        .unwrap();
        let untouched: Vec<wire::QuestUpdateQuestTimeVarNotify> = of(&harness.sent());
        run_exec(
            &mut harness,
            TIME_QUEST,
            TIME_MAIN,
            clear_time_var,
            &["0", "3"],
        )
        .unwrap();
        let cleared: Vec<wire::QuestUpdateQuestTimeVarNotify> = of(&harness.sent());
        let short = run_exec(&mut harness, TIME_QUEST, TIME_MAIN, clear_time_var, &["0"]);

        assert!(untouched.is_empty());
        assert_eq!(cleared.len(), 1);
        assert!(cleared[0].time_var_map.is_empty());
        assert!(time_vars(&harness).is_empty());
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn clear_time_var_clears_another_parent_s_key() {
        let mut harness = timed();
        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["3"]).unwrap();

        let other = TIME_MAIN.0.to_string();
        run_exec(&mut harness, QUEST, MAIN, clear_time_var, &[&other, "3"]).unwrap();

        assert!(time_vars(&harness).is_empty());
    }

    #[test]
    fn time_var_gt_eq_holds_once_the_hours_pass_and_never_while_unset() {
        let mut harness = timed();
        let two_hours = time_cond(QuestCondType::TimeVarGtEq, 2);
        let unset = cond_holds(&harness, &two_hours, time_var_gt_eq_cond);
        mark(&mut harness, 0, NOW);

        set_clock(&mut harness, UnixMillis(after(2).0 - 1000));
        let early = cond_holds(&harness, &two_hours, time_var_gt_eq_cond);
        set_clock(&mut harness, after(2));
        let due = cond_holds(&harness, &two_hours, time_var_gt_eq_cond);
        mark(&mut harness, 0, after(3));
        let ahead = cond_holds(
            &harness,
            &time_cond(QuestCondType::TimeVarGtEq, 0),
            time_var_gt_eq_cond,
        );

        assert_eq!((unset, early, due, ahead), (false, false, true, false));
    }

    #[test]
    fn a_clock_set_back_keeps_a_time_var_its_age_and_resends_the_map() {
        let mut harness = timed();
        mark(&mut harness, 0, NOW);
        set_clock(&mut harness, after(2));
        let two_hours = time_cond(QuestCondType::TimeVarGtEq, 2);

        rewind_wall_clock(&mut harness.world, after(1));
        harness.settle();

        let moved = harness.now_secs() - 3600;
        assert_eq!(time_vars(&harness), BTreeMap::from([(0, moved)]));
        let sent: Vec<wire::QuestUpdateQuestTimeVarNotify> = of(&harness.sent());
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].time_var_map, BTreeMap::from([(0, moved)]));
        assert!(cond_holds(&harness, &two_hours, time_var_gt_eq_cond));
    }

    #[test]
    fn time_var_pass_day_counts_daily_reset_boundaries_not_24_hours() {
        let mut harness = timed();
        let one_day = time_cond(QuestCondType::TimeVarPassDay, 1);
        // `NOW` is noon UTC and the test resets at 04:00 UTC.
        let three_am = UnixMillis(NOW.0 - 9 * HOUR_MS);

        mark(&mut harness, 0, three_am);
        set_clock(&mut harness, UnixMillis(three_am.0 + 2 * HOUR_MS));
        let past_the_reset = cond_holds(&harness, &one_day, time_var_pass_day_cond);
        mark(&mut harness, 0, UnixMillis(three_am.0 + 2 * HOUR_MS));
        set_clock(&mut harness, UnixMillis(three_am.0 + 24 * HOUR_MS));
        let a_day_short_of_it = cond_holds(&harness, &one_day, time_var_pass_day_cond);

        assert!(past_the_reset);
        assert!(!a_day_short_of_it);
    }

    #[test]
    fn a_time_var_content_moves_on_the_check_timer_and_not_on_start() {
        let mut harness = timed();
        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["0"]).unwrap();
        fire(&mut harness);
        let at_once = state(&harness.world, harness.player, TIME_QUEST);

        set_clock(&mut harness, after(1));
        crate::content::refresh_quest(&mut harness.world, harness.player, TIME_QUEST);
        harness.settle();
        let unchecked = state(&harness.world, harness.player, TIME_QUEST);
        fire(&mut harness);

        assert_eq!(at_once, QuestState::Unfinished);
        assert_eq!(unchecked, QuestState::Unfinished);
        assert_eq!(
            state(&harness.world, harness.player, TIME_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn the_check_timer_accepts_quests_waiting_on_a_time_var_cond() {
        let mut harness = timed();
        let handlers = Handlers {
            conds: CONDS,
            ..*harness.world.resource::<Handlers>()
        };
        harness.world.insert_resource(handlers);
        run_exec(&mut harness, TIME_QUEST, TIME_MAIN, init_time_var, &["0"]).unwrap();
        fire(&mut harness);
        let same_day = state(&harness.world, harness.player, TIME_ACCEPTED);

        set_clock(&mut harness, after(24));
        fire(&mut harness);

        assert_eq!(same_day, QuestState::None);
        assert_eq!(
            state(&harness.world, harness.player, TIME_ACCEPTED),
            QuestState::Unfinished
        );
    }

    #[test]
    fn starting_the_check_timer_checks_at_once_without_a_timer_firing() {
        let mut harness = timed();
        mark(&mut harness, 0, NOW);
        set_clock(&mut harness, after(1));

        on_login(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(
            state(&harness.world, harness.player, TIME_QUEST),
            QuestState::Finished
        );
    }

    #[test]
    fn the_check_timer_starts_at_login_only_when_a_parent_holds_a_time_var() {
        let mut harness = timed();

        on_login(&mut harness.world, harness.player);
        let without = harness.world.get::<CheckTimer>(harness.player).is_some();
        mark(&mut harness, 0, NOW);
        on_login(&mut harness.world, harness.player);

        assert!(!without);
        assert!(harness.world.get::<CheckTimer>(harness.player).is_some());
    }

    const HOUR_SECS_U32: u32 = 3600;

    fn policy_world() -> World {
        let policy = |id, refresh_type, time: &[u32]| RefreshPolicyRow {
            id,
            refresh_type,
            time: time.to_vec(),
        };
        let policies = vec![
            policy(1, RefreshType::Interval, &[86_400]),
            policy(101_000, RefreshType::Daily, &[14_400]),
            policy(990_120, RefreshType::Unknown, &[2]),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_scene(SceneTables {
            refresh_policies: Table::from_rows("policies", policies).unwrap(),
            ..SceneTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world
    }

    #[test]
    fn a_refresh_policy_time_var_waits_for_the_policy_s_next_refresh() {
        let world = policy_world();
        // `NOW` is noon UTC and the default rules reset at 04:00 UTC.
        let three_am = (NOW.0 / 1000) as u32 - 9 * HOUR_SECS_U32;
        let at = |hours: u32| three_am + hours * HOUR_SECS_U32;
        let passed = |set, now, policy| policy_passed(&world, set, now, policy);

        assert!(!passed(three_am, at(23), 1));
        assert!(passed(three_am, at(24), 1));
        assert!(passed(three_am, at(2), 101_000));
        assert!(!passed(at(2), at(24), 101_000));
        assert!(!passed(three_am, at(2), 990_120));
        assert!(passed(three_am, at(26), 990_120));
        assert!(passed(three_am, at(2), 990_210));
        assert!(!passed(at(2), at(24), 990_210));
    }

    #[test]
    fn a_refresh_policy_time_var_content_moves_only_on_the_check() {
        let mut harness = timed();
        harness
            .world
            .insert_resource(GameData(policy_world().resource::<GameData>().0.clone()));
        mark(&mut harness, 0, NOW);
        set_clock(&mut harness, after(24));
        let content = |policy: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::TimeVarPassRefreshPolicy),
            params: vec![i64::from(TIME_MAIN.0), 0],
            param_str: policy.into(),
            ..QuestContent::default()
        };
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: TIME_QUEST,
            main: TIME_MAIN,
            start_game_minutes: 0,
        };
        let check = |policy| {
            time_var_pass_refresh_policy(&cx, &content(policy), &ContentEvent::TimeVarCheck)
        };

        assert_eq!(check("1"), Some(Step::Set(1)));
        assert_eq!(check("990120"), None);
        let other = time_var_pass_refresh_policy(&cx, &content("1"), &ContentEvent::GlobalVar);
        assert_eq!(other, None);
    }

    #[test]
    fn a_time_var_content_with_an_unreadable_param_str_matches_as_official() {
        let harness = timed();
        let content = QuestContent {
            kind: TypeName::Known(QuestContentType::TimeVarGtEq),
            params: vec![i64::from(TIME_MAIN.0), 0],
            param_str: "x".into(),
            ..QuestContent::default()
        };
        let cx = ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: TIME_QUEST,
            main: TIME_MAIN,
            start_game_minutes: 0,
        };

        let checked = time_var_gt_eq(&cx, &content, &ContentEvent::TimeVarCheck);
        let other = time_var_gt_eq(&cx, &content, &ContentEvent::GlobalVar);

        assert_eq!(checked, Some(Step::Set(1)));
        assert_eq!(other, None);
    }
}
