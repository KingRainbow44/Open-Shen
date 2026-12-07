//! The 7.2 quest check: a die against the check row's target, plus the bonuses that hold.

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{CheckBonusCondType, QuestCheckBonusCond, QuestCheckBonusRow};
use open_shen_types::{MainQuestId, Retcode};
use tracing::debug;

use crate::content::ContentEvent;
use crate::notify::audience;
use crate::state::{CheckRecord, ParentQuest, ParentQuestState, QuestBook};
use crate::tables;
use crate::trigger::update;
use crate::vars::quest_global_var;

/// Agent pick: the first result stands, so a repeated request answers the record it filed.
pub(crate) fn on_check(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::QuestCheckReq,
) -> wire::QuestCheckRsp {
    let main = MainQuestId(req.parent_quest_id);
    let checked = check(world, ctx.player, main, req.check_id);
    let mut rsp = wire::QuestCheckRsp {
        check_id: req.check_id,
        parent_quest_id: req.parent_quest_id,
        ..Default::default()
    };

    match checked {
        Ok(record) => {
            rsp.total_point = record.total_point;
            rsp.is_success = record.is_success;
            rsp.bonus_id_list = record.bonus_ids;
        }
        Err(retcode) => {
            debug!("quest check {} refused: {retcode:?}", req.check_id);
            rsp.retcode = retcode.0;
        }
    }

    rsp
}

/// Files the check's result on its live parent quest.
///
/// A check already filed keeps its result.
pub(crate) fn check(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    check_id: u32,
) -> Result<CheckRecord, Retcode> {
    let data = tables(world);
    let row = data.quest().checks.get(check_id).ok_or(Retcode::FAIL)?;
    if row.parent_quest_id != main {
        return Err(Retcode::FAIL);
    }

    let parent = book(world, player)
        .and_then(|book| book.parent(main))
        .filter(|parent| parent.state == ParentQuestState::None)
        .ok_or(Retcode::FAIL)?;
    if let Some(record) = parent.check_records.get(&check_id) {
        return Ok(record.clone());
    }

    let bonuses: Vec<(u32, u32)> = row
        .bonus_list
        .iter()
        .filter_map(|&id| data.quest().check_bonuses.get(id))
        .filter(|bonus| bonus_holds(world, player, bonus))
        .map(|bonus| (bonus.id, bonus.point))
        .collect();
    let dice_point = world
        .resource_mut::<WorldRng>()
        .range(1..=row.dice_faces.max(1));
    let record = record(dice_point, &bonuses, row.target_point);
    if let Some(mut book) = world.get_mut::<QuestBook>(player)
        && let Some(parent) = book.parents.get_mut(&main)
    {
        parent.check_records.insert(check_id, record.clone());
    }

    update(world, player, ContentEvent::QuestChecked { check_id });

    Ok(record)
}

/// The die plus each listed `(bonus, point)`.
///
/// The total reaching `target` succeeds.
fn record(dice_point: u32, bonuses: &[(u32, u32)], target: u32) -> CheckRecord {
    let total_point = dice_point + bonuses.iter().map(|&(_, point)| point).sum::<u32>();

    CheckRecord {
        is_success: total_point >= target,
        dice_point,
        total_point,
        bonus_ids: bonuses.iter().map(|&(id, _)| id).collect(),
    }
}

fn bonus_holds(world: &World, player: Entity, bonus: &QuestCheckBonusRow) -> bool {
    let holds: Vec<bool> = bonus
        .cond_list
        .iter()
        .map(|cond| bonus_cond_holds(world, player, cond))
        .collect();

    bonus.logic_type.eval(&holds)
}

/// A cond missing its var or value never holds.
fn bonus_cond_holds(world: &World, player: Entity, cond: &QuestCheckBonusCond) -> bool {
    let [key, want, ..] = cond.params[..] else {
        return false;
    };

    let Ok(key) = u32::try_from(key) else {
        return false;
    };

    let have = i64::from(quest_global_var(world, player, key));

    match cond.kind {
        CheckBonusCondType::QuestGlobalVarEqual => have == want,
        CheckBonusCondType::QuestGlobalVarGreater => have > want,
        CheckBonusCondType::QuestGlobalVarLess => have < want,
        CheckBonusCondType::None => true,
    }
}

/// The record `check_id` holds on its row's parent quest, if any.
pub(crate) fn recorded(world: &World, player: Entity, check_id: u32) -> Option<CheckRecord> {
    let data = tables(world);
    let main = data.quest().checks.get(check_id)?.parent_quest_id;
    let parent = book(world, player)?.parent(main)?;

    parent.check_records.get(&check_id).cloned()
}

pub(crate) fn records_proto(parent: &ParentQuest) -> Vec<wire::QuestCheckRecord> {
    parent
        .check_records
        .iter()
        .map(|(&check_id, record)| wire::QuestCheckRecord {
            check_id,
            is_success: record.is_success,
            dice_point: record.dice_point,
            total_point: record.total_point,
            ..Default::default()
        })
        .collect()
}

/// Drops the parent's records.
///
/// The client replaces its copy with the notify's empty list.
pub(crate) fn clear(world: &mut World, player: Entity, main: MainQuestId) {
    let Some(mut book) = world.get_mut::<QuestBook>(player) else {
        return;
    };

    let Some(parent) = book.parents.get_mut(&main) else {
        return;
    };

    parent.check_records.clear();

    let Some(uid) = audience(world, player) else {
        return;
    };

    let notify = wire::QuestCheckDataNotify { parent_quest_id: main.0, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

fn book(world: &World, player: Entity) -> Option<&QuestBook> {
    world.get::<QuestBook>(player)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::api::state;
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::{QuestBook, QuestState};
    use crate::testing::{
        CHECK, CHECK_MAIN, CHECK_QUEST, HELD_BONUS, Harness, MAIN, OTHER_CHECK, kinds, of,
    };

    fn accept_check_quest(harness: &mut Harness) {
        harness.push(QuestOp::Accept {
            quest: CHECK_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Honour,
        });
        harness.sent();
    }

    fn ask(
        harness: &mut Harness,
        parent_quest_id: MainQuestId,
        check_id: u32,
    ) -> wire::QuestCheckRsp {
        let ctx = harness.ctx();
        let req = wire::QuestCheckReq {
            parent_quest_id: parent_quest_id.0,
            check_id,
            ..Default::default()
        };

        let rsp = on_check(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn filed(harness: &Harness) -> Option<CheckRecord> {
        let book = harness.world.get::<QuestBook>(harness.player)?;
        book.parent(CHECK_MAIN)?.check_records.get(&CHECK).cloned()
    }

    #[test]
    fn the_total_is_the_die_plus_the_bonuses_and_reaching_the_target_succeeds() {
        let bonuses = [(HELD_BONUS, 5), (7, 2)];

        let short = record(7, &bonuses, 15);
        let reached = record(8, &bonuses, 15);

        assert_eq!((short.total_point, short.is_success), (14, false));
        assert_eq!((reached.dice_point, reached.total_point), (8, 15));
        assert!(reached.is_success);
        assert_eq!(reached.bonus_ids, [HELD_BONUS, 7]);
    }

    #[test]
    fn a_check_is_refused_off_its_row_its_parent_or_a_parent_not_running() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert_eq!(
            check(&mut harness.world, player, CHECK_MAIN, CHECK),
            Err(Retcode::FAIL)
        );

        accept_check_quest(&mut harness);
        let world = &mut harness.world;
        assert_eq!(check(world, player, CHECK_MAIN, 1), Err(Retcode::FAIL));
        assert_eq!(check(world, player, MAIN, CHECK), Err(Retcode::FAIL));
        assert_eq!(
            check(world, player, CHECK_MAIN, OTHER_CHECK),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_check_rolls_the_die_adds_only_the_held_bonuses_and_files_the_result() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);

        let rsp = ask(&mut harness, CHECK_MAIN, CHECK);

        let record = filed(&harness).unwrap();
        assert!((1..=20).contains(&record.dice_point));
        assert_eq!(record.total_point, record.dice_point + 5);
        assert_eq!(record.is_success, record.total_point >= 15);
        assert_eq!(record.bonus_ids, [HELD_BONUS]);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.check_id, rsp.parent_quest_id), (CHECK, CHECK_MAIN.0));
        assert_eq!(
            (rsp.total_point, rsp.is_success),
            (record.total_point, record.is_success)
        );
        assert_eq!(rsp.bonus_id_list, [HELD_BONUS]);
    }

    #[test]
    fn a_repeated_check_answers_the_filed_result() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);
        let first = ask(&mut harness, CHECK_MAIN, CHECK);

        let again = ask(&mut harness, CHECK_MAIN, CHECK);

        assert_eq!(again, first);
    }

    #[test]
    fn a_refused_check_answers_its_retcode_and_files_nothing() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);

        let rsp = ask(&mut harness, MAIN, CHECK);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!((rsp.check_id, rsp.parent_quest_id), (CHECK, MAIN.0));
        assert_eq!(filed(&harness), None);
    }

    #[test]
    fn a_successful_check_finishes_the_step_waiting_on_it_and_a_failed_one_does_not() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);

        ask(&mut harness, CHECK_MAIN, CHECK);

        let success = filed(&harness).unwrap().is_success;
        let finished = state(&harness.world, harness.player, CHECK_QUEST) == QuestState::Finished;
        assert_eq!(finished, success);
    }

    #[test]
    fn the_parent_quest_carries_its_records_in_check_order() {
        let mut parent = ParentQuest::new(CHECK_MAIN);
        let record = |is_success, dice_point| CheckRecord {
            is_success,
            dice_point,
            total_point: dice_point + 5,
            bonus_ids: vec![HELD_BONUS],
        };

        parent.check_records.insert(9, record(false, 2));
        parent.check_records.insert(3, record(true, 17));

        let wire = records_proto(&parent);

        let ids: Vec<u32> = wire.iter().map(|record| record.check_id).collect();
        assert_eq!(ids, [3, 9]);
        assert_eq!(
            (wire[0].is_success, wire[0].dice_point, wire[0].total_point),
            (true, 17, 22)
        );
    }

    #[test]
    fn clearing_drops_the_parents_records_and_tells_the_client() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);
        ask(&mut harness, CHECK_MAIN, CHECK);
        harness.sent();

        let player = harness.player;
        clear(&mut harness.world, player, CHECK_MAIN);

        assert_eq!(filed(&harness), None);
        let sent = harness.sent();
        assert_eq!(kinds(&sent), [MessageKind::QuestCheckDataNotify]);
        let notify: Vec<wire::QuestCheckDataNotify> = of(&sent);
        assert_eq!(notify[0].parent_quest_id, CHECK_MAIN.0);
        assert!(notify[0].check_record_list.is_empty());
    }

    #[test]
    fn recorded_reads_the_record_filed_on_the_checks_parent() {
        let mut harness = Harness::new();
        accept_check_quest(&mut harness);
        let player = harness.player;
        assert_eq!(recorded(&harness.world, player, CHECK), None);

        ask(&mut harness, CHECK_MAIN, CHECK);

        let record = recorded(&harness.world, player, CHECK).unwrap();
        assert_eq!(Some(record), filed(&harness));
    }
}
