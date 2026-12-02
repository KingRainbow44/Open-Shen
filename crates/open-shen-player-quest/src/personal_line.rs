//! Personal lines after official `PlayerPersonalLineComp`: unlocks, story keys and the list.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::level::level_limits;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::props::{PlayerProp, is_open, level, prop, set_prop};
use open_shen_player_core::item::{ActionReason, Cost, check_cost, check_grant, grant, pay};
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{QuestCond, QuestCondType, ResourcePack};
use open_shen_types::{ChapterId, ItemCount, ItemId, MainQuestId, QuestId, Retcode};

use crate::api::{is_quest_finished, main_quest_finished_cond, state};
use crate::chapter;
use crate::cond::CondCx;
use crate::config_time::has_passed;
use crate::event::{DailyTaskFinished, PersonalLineUnlocked};
use crate::lifecycle::start_all;
use crate::notify::{audience, uid};
use crate::state::{ChapterState, QuestBook, QuestState};
use crate::tables;
use crate::trigger::accept_by_cond;

const OPEN_STATE: OpenStateId = OpenStateId(57);
const KEY: ItemId = ItemId(107);
/// Slot 1: rewarded commissions per story key.
const CONFIG: &str = "CONST_VALUE_PERSONAL_LINE_CONFIG";

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonalLines {
    pub(crate) unlocked: BTreeSet<u32>,
    /// Rewarded commissions toward the next key, capped at one key's worth.
    pub(crate) finished_daily_tasks: u32,
}

/// Runtime only: official `cannot_unlock_personal_line_set_`, the lines a check refused.
#[derive(Component, Debug, Default)]
pub(crate) struct Locked(BTreeSet<u32>);

/// Why an unlock is refused; the level and chapter ride back in the response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Code(Retcode),
    NotStarted,
    Level(u32),
    /// The lowest-level chapter, under the level limit, holding an unfinished pre quest.
    Quest(ChapterId),
}

impl Refusal {
    fn retcode(self) -> Retcode {
        match self {
            Self::Code(code) => code,
            Self::NotStarted => Retcode::PERSONAL_LINE_NOT_OPEN,
            Self::Level(_) => Retcode::PERSONAL_LINE_LEVEL_NOT_ENOUGH,
            Self::Quest(_) => Retcode::PERSONAL_LINE_PRE_QUEST_NOT_FINISH,
        }
    }
}

fn key_price(data: &ResourcePack) -> u32 {
    data.item().const_values.u32_at(CONFIG, 1).unwrap_or(0)
}

/// Official `isPersonlineUnlockable`.
pub fn check_unlockable(world: &World, player: Entity, line: u32) -> Result<(), Refusal> {
    let data = tables(world);
    let missing = Refusal::Code(Retcode::FAIL);
    let row = data.quest().personal_lines.get(line).ok_or(missing)?;
    let chapter = data.quest().chapters.get(row.chapter_id).ok_or(missing)?;
    if !has_passed(world, &row.start_time) {
        return Err(Refusal::NotStarted);
    }
    let need = chapter::need_level(world, player, chapter);
    if level(world, player) < need {
        return Err(Refusal::Level(need));
    }
    if row.start_quest_id.0 == 0 {
        return Ok(());
    }

    let mut lowest = None;
    let mut below = level_limit(world, player);
    for &quest in &row.pre_quest_id {
        if is_quest_finished(world, player, quest) {
            continue;
        }
        if let Some((need, chapter)) = chapter_of(&data, quest)
            && need < below
        {
            below = need;
            lowest = Some(chapter);
        }
    }
    lowest.map_or(Ok(()), |chapter| Err(Refusal::Quest(chapter)))
}

/// Official `getPlayerLevelLimit`: the level cap of the player's world level band.
fn level_limit(world: &World, player: Entity) -> u32 {
    let data = tables(world);
    let finished = |main: MainQuestId| main_quest_finished_cond(world, player, [main.0, 0]);
    let locks = &data.avatar().level_locks;
    level_limits(locks, level(world, player), &finished).level_cap
}

/// The need level and id of the chapter whose main quest holds `quest`.
fn chapter_of(data: &ResourcePack, quest: QuestId) -> Option<(u32, ChapterId)> {
    let quests = data.quest();
    let main = quests.subs.get(quest)?.main;
    let chapter = quests.mains.get(main)?.chapter_id?;
    let row = quests.chapters.get(chapter)?;
    Some((row.need_player_level, chapter))
}

/// Official `unlockPersonalLine`: one key paid, then the unlock accepts; no notify.
pub fn unlock(world: &mut World, player: Entity, line: u32) -> Result<(), Refusal> {
    let fail = Refusal::Code(Retcode::FAIL);
    if !is_open(world, player, OPEN_STATE) {
        return Err(Refusal::Code(Retcode::PERSONAL_LINE_OPEN_STATE_OFF));
    }
    let lines = world.get::<PersonalLines>(player).ok_or(fail)?;
    if !tables(world).quest().personal_lines.contains(line) || lines.unlocked.contains(&line) {
        return Err(fail);
    }
    check_unlockable(world, player, line)?;
    let cost = Cost(vec![ItemCount {
        item: KEY,
        count: 1,
    }]);
    let reason = ActionReasonType::UNLOCK_PERSON_LINE;
    let paid = check_cost(world, player, &cost, reason);
    let token = paid.map_err(|code| Refusal::Code(Retcode(code.0)))?;

    pay(world, token);
    if let Some(mut lines) = world.get_mut::<PersonalLines>(player) {
        lines.unlocked.insert(line);
    }
    if let Some(uid) = uid(world, player) {
        emit(world, PersonalLineUnlocked { uid, id: line });
    }
    accept_by_cond(world, player, QuestCondType::PersonalLineUnlock, None);
    start_all(world, player);
    Ok(())
}

/// Official `redeemLegendaryKey`: one key for a full counter, which then empties.
pub fn redeem(world: &mut World, player: Entity) -> Result<(), Retcode> {
    if !is_open(world, player, OPEN_STATE) {
        return Err(Retcode::PERSONAL_LINE_OPEN_STATE_OFF);
    }
    let price = key_price(&tables(world));
    let lines = world.get::<PersonalLines>(player).ok_or(Retcode::FAIL)?;
    if lines.finished_daily_tasks < price {
        return Err(Retcode::DAILY_TASK_NOT_ENOUGH_TO_REDEEM);
    }
    let key = [ItemCount {
        item: KEY,
        count: 1,
    }];
    let reason = ActionReason::new(ActionReasonType::DAILY_TASK_EXCHANGE_LEGENDARY_KEY);
    check_grant(world, player, &key, reason).map_err(|code| Retcode(code.0))?;

    grant(world, player, &key, reason);
    set_counter(world, player, 0);
    Ok(())
}

fn set_counter(world: &mut World, player: Entity, count: u32) {
    if let Some(mut lines) = world.get_mut::<PersonalLines>(player) {
        lines.finished_daily_tasks = count;
    }
    set_prop(
        world,
        player,
        PlayerProp::LegendaryDailyTaskNum,
        i64::from(count),
    );
}

/// Official `onDailyTaskRewardEvent`: a rewarded commission counts, up to one key's worth.
pub(crate) fn on_daily_task_finished(world: &mut World, event: &DailyTaskFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if !event.rewarded || !is_open(world, player, OPEN_STATE) {
        return;
    }
    let price = key_price(&tables(world));
    let Some(lines) = world.get::<PersonalLines>(player) else {
        return;
    };

    let count = (lines.finished_daily_tasks + 1).min(price);
    set_counter(world, player, count);
}

/// Official `checkAndRepair`: a line whose start quest was ever accepted counts as unlocked.
fn repair(world: &mut World, player: Entity) {
    let data = tables(world);
    let started: Vec<u32> = data
        .quest()
        .personal_lines
        .iter()
        .filter(|row| state(world, player, row.start_quest_id) != QuestState::None)
        .map(|row| row.id)
        .collect();
    if let Some(mut lines) = world.get_mut::<PersonalLines>(player) {
        lines.unlocked.extend(started);
    }
}

fn chapter_ended(world: &World, player: Entity, chapter: ChapterId) -> bool {
    let book = world.get::<QuestBook>(player);
    let chapter = book.and_then(|book| book.chapter(chapter));
    chapter.is_some_and(|chapter| chapter.state == ChapterState::End)
}

/// Official `PersonalLineAllDataReq`: started lines, ongoing unless their chapter ended.
pub(crate) fn all_data(world: &mut World, player: Entity) -> wire::PersonalLineAllDataRsp {
    use wire::locked_personalline_data::{LockReason, Param};

    repair(world, player);
    let data = tables(world);
    let Some(lines) = world.get::<PersonalLines>(player) else {
        return wire::PersonalLineAllDataRsp {
            retcode: Retcode::FAIL.0,
            ..Default::default()
        };
    };
    let mut rsp = wire::PersonalLineAllDataRsp {
        legendary_key_count: prop(world, player, PlayerProp::LegendaryKey).max(0) as u32,
        cur_finished_daily_task_count: lines.finished_daily_tasks,
        ..Default::default()
    };
    for row in data.quest().personal_lines.iter() {
        if !has_passed(world, &row.start_time) {
            continue;
        }
        if lines.unlocked.contains(&row.id) {
            if !chapter_ended(world, player, row.chapter_id) {
                rsp.ongoing_personal_line_list.push(row.id);
            }
            continue;
        }
        let (lock_reason, param) = match check_unlockable(world, player, row.id) {
            Ok(()) => {
                rsp.can_be_unlocked_personal_line_list.push(row.id);
                continue;
            }
            Err(Refusal::Level(level)) => (LockReason::LEVEL, Param::Level(level)),
            Err(Refusal::Quest(chapter)) => (LockReason::QUEST, Param::ChapterId(chapter.0)),
            Err(_) => continue,
        };
        rsp.locked_personal_line_list
            .push(wire::LockedPersonallineData {
                personal_line_id: row.id,
                lock_reason,
                param: Some(param),
                ..Default::default()
            });
    }
    rsp
}

/// Official `refreshPersonalLineAndRefreshTime`: tells only lines a check refused before.
pub(crate) fn refresh(world: &mut World, player: Entity) {
    let Some(lines) = world.get::<PersonalLines>(player) else {
        return;
    };
    let data = tables(world);
    let mut unlockable = BTreeSet::new();
    let mut refused = BTreeSet::new();
    for row in data.quest().personal_lines.iter() {
        if lines.unlocked.contains(&row.id) {
            continue;
        }
        match check_unlockable(world, player, row.id) {
            Ok(()) => unlockable.insert(row.id),
            Err(_) => refused.insert(row.id),
        };
    }

    let mut entity = world.entity_mut(player);
    let mut locked = entity.entry::<Locked>().or_default();
    let fresh: Vec<u32> = unlockable.intersection(&locked.get().0).copied().collect();
    locked.get_mut().0 = refused;
    let Some(uid) = audience(world, player).filter(|_| !fresh.is_empty()) else {
        return;
    };
    let message = wire::PersonalLineNewUnlockNotify {
        personal_line_id_list: fresh,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), message);
}

/// A finished quest rechecks the lines only when some line waits on it.
pub(crate) fn on_quest_finished(world: &mut World, player: Entity, quest: QuestId) {
    let data = tables(world);
    let mut rows = data.quest().personal_lines.iter();
    if rows.any(|row| row.pre_quest_id.contains(&quest)) {
        refresh(world, player);
    }
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    refresh(world, player);
}

pub(crate) fn personal_line_unlock(cx: &CondCx, cond: &QuestCond) -> bool {
    let Some(line) = cond.params.first().and_then(|&id| u32::try_from(id).ok()) else {
        return false;
    };
    let lines = cx.world.get::<PersonalLines>(cx.player);
    if lines.is_some_and(|lines| lines.unlocked.contains(&line)) {
        return true;
    }

    let data = tables(cx.world);
    let chapter = chapter::chapter_of(data.quest(), cx.main);
    chapter.is_some_and(|chapter| chapter::is_pre_open(cx.world, cx.player, chapter))
}

pub(crate) fn on_unlock(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::UnlockPersonalLineReq,
) -> wire::UnlockPersonalLineRsp {
    use wire::unlock_personal_line_rsp::Param;

    let unlocked = unlock(world, ctx.player, req.personal_line_id);
    let param = match unlocked {
        Err(Refusal::Level(level)) => Some(Param::Level(level)),
        Err(Refusal::Quest(chapter)) => Some(Param::ChapterId(chapter.0)),
        _ => None,
    };
    wire::UnlockPersonalLineRsp {
        personal_line_id: req.personal_line_id,
        retcode: unlocked.err().map_or(Retcode::SUCC, Refusal::retcode).0,
        param,
        ..Default::default()
    }
}

/// The key count rides back whether or not the redeem went through.
pub(crate) fn on_redeem(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::RedeemLegendaryKeyReq,
) -> wire::RedeemLegendaryKeyRsp {
    let redeemed = redeem(world, ctx.player);

    wire::RedeemLegendaryKeyRsp {
        legendary_key_count: prop(world, ctx.player, PlayerProp::LegendaryKey).max(0) as u32,
        retcode: redeemed.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

pub(crate) fn on_all_data(
    world: &mut World,
    ctx: &HandlerCtx,
    _: wire::PersonalLineAllDataReq,
) -> wire::PersonalLineAllDataRsp {
    all_data(world, ctx.player)
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;
    use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
    use open_shen_resources::TypeName;

    use super::*;
    use crate::event::DailyTaskFinished;
    use crate::ops::QuestOp;
    use crate::testing::{
        CHAPTER, HIGH_CHAPTER, HIGH_LEVEL, HIGH_LINE_QUEST, HIGH_MAIN, HIGH_QUEST, Harness,
        IN_ACTIVITY_LEVEL, LINE, LINE_HIGH, LINE_LATER, LINE_LOOSE, LINE_QUEST, QUEST, UID, of,
    };
    use crate::trigger::{QuestTrigger, trigger};

    fn open(harness: &mut Harness) {
        open_state::set(&mut harness.world, harness.player, OPEN_STATE, 1);
    }

    fn keys(harness: &mut Harness, count: u32) {
        let keys = [ItemCount { item: KEY, count }];
        let reason = ActionReason::new(ActionReasonType::DAILY_TASK_EXCHANGE_LEGENDARY_KEY);
        grant(&mut harness.world, harness.player, &keys, reason);
    }

    fn lines(harness: &Harness) -> &PersonalLines {
        harness.world.get::<PersonalLines>(harness.player).unwrap()
    }

    fn commission(harness: &mut Harness, rewarded: bool) {
        let event = DailyTaskFinished {
            uid: UID,
            task_id: 1,
            rewarded,
        };
        on_daily_task_finished(&mut harness.world, &event);
    }

    #[test]
    fn an_unlock_checks_in_official_order() {
        let mut harness = Harness::with_live_quest();
        let player = harness.player;
        let unlock_line = |harness: &mut Harness, line| unlock(&mut harness.world, player, line);

        let closed = unlock_line(&mut harness, LINE);
        open(&mut harness);
        let unknown = unlock_line(&mut harness, 4242);
        let later = unlock_line(&mut harness, LINE_LATER);
        let high = unlock_line(&mut harness, LINE_HIGH);
        let waiting = unlock_line(&mut harness, LINE);
        harness.push(QuestOp::Finish { quest: QUEST });
        let no_key = unlock_line(&mut harness, LINE);

        let off = Refusal::Code(Retcode::PERSONAL_LINE_OPEN_STATE_OFF);
        assert_eq!(closed, Err(off));
        assert_eq!(unknown, Err(Refusal::Code(Retcode::FAIL)));
        assert_eq!(later, Err(Refusal::NotStarted));
        assert_eq!(high, Err(Refusal::Level(HIGH_LEVEL)));
        assert_eq!(waiting, Err(Refusal::Quest(CHAPTER)));
        assert_eq!(
            no_key,
            Err(Refusal::Code(Retcode::LEGENDARY_KEY_NOT_ENOUGH))
        );
    }

    #[test]
    fn an_unlock_pays_a_key_and_accepts_the_line_s_quest() {
        let mut harness = Harness::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        open(&mut harness);
        keys(&mut harness, 2);
        harness.clear_events();

        unlock(&mut harness.world, harness.player, LINE).unwrap();
        harness.settle();
        let again = unlock(&mut harness.world, harness.player, LINE);

        assert!(lines(&harness).unlocked.contains(&LINE));
        let left = prop(&harness.world, harness.player, PlayerProp::LegendaryKey);
        assert_eq!(left, 1);
        let accepted = harness.quest_states();
        assert!(accepted.contains(&(LINE_QUEST, QuestState::Unfinished)));
        assert_eq!(harness.unlocked_lines(), [LINE]);
        assert_eq!(again, Err(Refusal::Code(Retcode::FAIL)));
    }

    #[test]
    fn rewarded_commissions_count_up_to_one_key_and_redeem_it() {
        let mut harness = Harness::new();
        open(&mut harness);

        commission(&mut harness, true);
        let short = redeem(&mut harness.world, harness.player);
        for _ in 0..9 {
            commission(&mut harness, true);
        }
        commission(&mut harness, false);
        let counted = lines(&harness).finished_daily_tasks;
        let redeemed = redeem(&mut harness.world, harness.player);

        assert_eq!(short, Err(Retcode::DAILY_TASK_NOT_ENOUGH_TO_REDEEM));
        assert_eq!(counted, 8);
        assert_eq!(redeemed, Ok(()));
        assert_eq!(lines(&harness).finished_daily_tasks, 0);
        let player = harness.player;
        assert_eq!(prop(&harness.world, player, PlayerProp::LegendaryKey), 1);
        assert_eq!(
            prop(&harness.world, player, PlayerProp::LegendaryDailyTaskNum),
            0
        );
    }

    #[test]
    fn a_redeem_at_the_key_cap_is_refused_and_keeps_the_count() {
        let mut harness = Harness::new();
        open(&mut harness);
        keys(&mut harness, 3);
        for _ in 0..8 {
            commission(&mut harness, true);
        }

        let redeemed = redeem(&mut harness.world, harness.player);

        assert_eq!(redeemed, Err(Retcode::LEGENDARY_KEY_EXCEED_LIMIT));
        assert_eq!(lines(&harness).finished_daily_tasks, 8);
        let player = harness.player;
        assert_eq!(prop(&harness.world, player, PlayerProp::LegendaryKey), 3);
    }

    #[test]
    fn a_commission_counts_nothing_while_the_lines_are_closed() {
        let mut harness = Harness::new();

        commission(&mut harness, true);

        assert_eq!(lines(&harness).finished_daily_tasks, 0);
    }

    #[test]
    fn all_data_sorts_started_lines_by_what_holds_them() {
        use wire::locked_personalline_data::{LockReason, Param};

        let mut harness = Harness::with_live_quest();
        open(&mut harness);

        let rsp = all_data(&mut harness.world, harness.player);

        assert_eq!(rsp.can_be_unlocked_personal_line_list, [LINE_LOOSE]);
        let locked: Vec<_> = rsp
            .locked_personal_line_list
            .iter()
            .map(|line| (line.personal_line_id, line.lock_reason, line.param.clone()))
            .collect();
        let quest = (LINE, LockReason::QUEST, Some(Param::ChapterId(CHAPTER.0)));
        let level = (LINE_HIGH, LockReason::LEVEL, Some(Param::Level(HIGH_LEVEL)));
        assert_eq!(locked, [quest, level]);
    }

    #[test]
    fn a_line_whose_start_quest_was_accepted_is_repaired_into_ongoing() {
        let mut harness = Harness::new();
        harness.push(QuestOp::Accept {
            quest: LINE_QUEST,
            source: crate::ops::AcceptSource::Gm,
            gate: crate::gate::Gate::Skip,
        });

        let rsp = all_data(&mut harness.world, harness.player);

        assert_eq!(rsp.ongoing_personal_line_list, [LINE]);
    }

    #[test]
    fn a_pre_quest_in_no_chapter_never_holds_a_line_back() {
        let harness = Harness::new();

        let loose = check_unlockable(&harness.world, harness.player, LINE_LOOSE);

        assert_eq!(loose, Ok(()));
    }

    #[test]
    fn finishing_a_pre_quest_tells_the_client_once_of_the_new_line() {
        let mut harness = Harness::with_live_quest();
        open(&mut harness);
        refresh(&mut harness.world, harness.player);
        harness.sent();

        harness.push(QuestOp::Finish { quest: QUEST });
        let sent = harness.sent();
        refresh(&mut harness.world, harness.player);

        let told = of::<wire::PersonalLineNewUnlockNotify>(&sent);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].personal_line_id_list, [LINE]);
        assert!(of::<wire::PersonalLineNewUnlockNotify>(&harness.sent()).is_empty());
    }

    #[test]
    fn a_level_up_that_opens_the_lines_tells_only_lines_seen_locked() {
        let mut harness = Harness::with_finished_parent();
        harness.login();
        harness.sent();

        harness.set_level(HIGH_LEVEL);
        open(&mut harness);
        let level_up = PlayerEvent {
            uid: UID,
            player: harness.player,
            kind: PlayerEventKind::LevelUp {
                old: 1,
                new: HIGH_LEVEL,
            },
        };
        emit(&mut harness.world, level_up);
        harness.settle();

        let told = of::<wire::PersonalLineNewUnlockNotify>(&harness.sent());
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].personal_line_id_list, [LINE_HIGH]);
    }

    #[test]
    fn a_pre_open_chapter_s_line_unlocks_at_the_in_activity_level() {
        let mut harness = Harness::new();
        let player = harness.player;

        let closed = check_unlockable(&harness.world, player, LINE_HIGH);
        harness.open_high_activity();
        let under = check_unlockable(&harness.world, player, LINE_HIGH);
        harness.set_level(IN_ACTIVITY_LEVEL);
        let met = check_unlockable(&harness.world, player, LINE_HIGH);

        assert_eq!(closed, Err(Refusal::Level(HIGH_LEVEL)));
        assert_eq!(under, Err(Refusal::Level(IN_ACTIVITY_LEVEL)));
        assert_eq!(met, Ok(()));
    }

    #[test]
    fn personal_line_unlock_holds_for_a_step_of_a_pre_open_chapter() {
        let mut harness = Harness::new();
        let cond = QuestCond {
            kind: TypeName::Known(QuestCondType::PersonalLineUnlock),
            params: vec![i64::from(LINE_HIGH), 0, 0, 0, 0],
            ..QuestCond::default()
        };
        let holds = |harness: &Harness| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: HIGH_QUEST,
                main: HIGH_MAIN,
            };
            personal_line_unlock(&cx, &cond)
        };

        let closed = holds(&harness);
        harness.open_high_activity();

        assert!(!closed);
        assert!(holds(&harness));
    }

    #[test]
    fn an_activity_starting_mid_session_accepts_its_line_s_first_quest() {
        let mut harness = Harness::new();
        harness.open_high_activity();
        let before = harness.book().quest(HIGH_LINE_QUEST).is_some();

        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ActivityStarted,
        );
        harness.settle();

        assert!(!before);
        assert_eq!(
            state(&harness.world, harness.player, HIGH_LINE_QUEST),
            QuestState::Unstarted
        );
    }

    #[test]
    fn an_activity_opened_by_the_login_refresh_starts_its_line_at_the_in_activity_level() {
        let mut harness = Harness::new();
        harness.set_level(IN_ACTIVITY_LEVEL);
        harness.login();
        let before = harness.book().quest(HIGH_LINE_QUEST).is_some();

        harness.open_high_activity();
        trigger(
            &mut harness.world,
            harness.player,
            QuestTrigger::ActivityStarted,
        );
        harness.settle();

        assert!(!before);
        assert_eq!(
            state(&harness.world, harness.player, HIGH_LINE_QUEST),
            QuestState::Unfinished
        );
        assert!(harness.book().pre_open_chapters.contains(&HIGH_CHAPTER));
    }
}
