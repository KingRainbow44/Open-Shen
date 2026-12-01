//! Official `BartenderActivity`: its unlocks, the drink formulas and the orders they meet.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_watcher::table::id_set;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    BartenderActivityDetailInfo, BartenderCancelOrderReq, BartenderCancelOrderRsp,
    BartenderCompleteOrderReq, BartenderCompleteOrderRsp, BartenderGetFormulaReq,
    BartenderGetFormulaRsp, BartenderLevelInfo, BartenderTaskInfo, ItemParam,
};
use open_shen_resources::{
    ActivityCondItem, BartenderMix, BartenderTables, NewActivityCondType, NewActivityType,
    TypeName, WatcherTriggerType,
};
use open_shen_types::Retcode;
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::lifecycle::QuestRecheck;
use crate::proto::BartenderDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: unlock_default_formulas,
    on_login,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::Bartender)
};

/// Official `execAction`'s bartender unlocks; its content close runs as the common close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BartenderExec {
    Materials(Vec<u32>),
    Tasks(Vec<u32>),
    Levels(Vec<u32>),
    DevelopModule,
}

pub(crate) fn run_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    exec: BartenderExec,
) {
    let Some(mut detail) = read_detail::<BartenderDetailBin>(world, player, activity) else {
        return debug!("bartender {activity:?}: no record for {exec:?}");
    };

    apply(&mut detail, &exec);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official keeps an unlocked task's or level's progress when it is unlocked again.
fn apply(detail: &mut BartenderDetailBin, exec: &BartenderExec) {
    match exec {
        BartenderExec::Materials(items) => {
            for &item in items {
                insert_sorted(&mut detail.unlocked_materials, item);
            }
        }
        BartenderExec::Tasks(tasks) => {
            for &task in tasks {
                detail.tasks.entry(task).or_default();
            }
        }
        BartenderExec::Levels(levels) => {
            for &level in levels {
                detail.levels.entry(level).or_default();
            }
        }
        BartenderExec::DevelopModule => detail.is_develop_module_open = true,
    }
}

fn insert_sorted(ids: &mut Vec<u32>, id: u32) -> bool {
    let Err(at) = ids.binary_search(&id) else {
        return false;
    };

    ids.insert(at, id);
    true
}

/// A record whose unlock conds were met before their execs were known gets their unlocks.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<BartenderDetailBin>(world, player, activity) else {
        return;
    };

    let before = detail.clone();
    for action in met_actions(world, player, activity) {
        if let CondAction::Bartender(exec) = action {
            apply(&mut detail, &exec);
        }
    }

    if detail != before {
        write_detail(world, player, activity, &detail);
    }
    unlock_default_formulas(world, player, activity);
}

/// Official `updateDefaultUnlockFormula`, at the start and at every login.
fn unlock_default_formulas(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let formulas = data.activity().bartender.default_unlocks();

    unlock_formulas(world, player, activity, &formulas);
}

/// Official `onQuestStateChangeEvent`: a quest's start, not its finish, unlocks its formulas.
pub(crate) fn on_quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state != QuestState::Unfinished {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let formulas = data.activity().bartender.quest_unlocks(event.quest_id.0);
    if formulas.is_empty() {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Bartender) else {
        return;
    };

    unlock_formulas(world, player, activity, &formulas);
    send_info(world, player, activity);
}

/// Unlocks the formulas not yet unlocked; each but the default fail one moves the watcher.
fn unlock_formulas(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    formulas: &[u32],
) -> bool {
    let Some(mut detail) = read_detail::<BartenderDetailBin>(world, player, activity) else {
        return false;
    };
    let mut unlocked = Vec::new();
    for &formula in formulas {
        if insert_sorted(&mut detail.unlocked_formulas, formula) {
            unlocked.push(formula);
        }
    }
    if unlocked.is_empty() {
        return false;
    }

    write_detail(world, player, activity, &detail);

    let data = world.resource::<GameData>().0.clone();
    let fail = data.activity().bartender.default_fail_formula();
    for formula in unlocked {
        if Some(formula) != fail {
            let kind = WatcherTriggerType::BartenderUnlockFormula;
            watcher::report_with(world, player, kind, &(), formula_step);
        }
    }

    true
}

/// Official `checkCondIsMeet`: every listed level unlocked and finished.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    if item.cond_type != TypeName::Known(NewActivityCondType::FinishBartenderLevel) {
        return None;
    }
    let detail = read_detail::<BartenderDetailBin>(world, player, activity)?;
    if item.params.is_empty() {
        return Some(false);
    }
    let finished = |slot| {
        let level = item.param(slot).and_then(|level| u32::try_from(level).ok());
        let record = level.and_then(|level| detail.levels.get(&level));
        record.is_some_and(|record| record.is_finish)
    };

    Some((0..item.params.len()).all(finished))
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<BartenderDetailBin>(world, player, activity)?;
    let closed = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .is_some_and(|record| record.content_closed);
    let tasks = saved
        .tasks
        .iter()
        .map(|(&id, &is_finish)| BartenderTaskInfo {
            id,
            is_finish,
            ..BartenderTaskInfo::default()
        });
    let levels = saved.levels.iter().map(|(&id, level)| BartenderLevelInfo {
        id,
        is_finish: level.is_finish,
        max_score: level.max_score,
        ..BartenderLevelInfo::default()
    });

    Some(Detail::BartenderInfo(BartenderActivityDetailInfo {
        unlock_task_list: tasks.collect(),
        unlock_formula_list: saved.unlocked_formulas.clone(),
        unlock_level_list: levels.collect(),
        unlock_item_list: saved.unlocked_materials.clone(),
        is_develop_module_open: saved.is_develop_module_open,
        is_content_closed: closed,
        ..BartenderActivityDetailInfo::default()
    }))
}

/// Official `onParentQuestFinish`: each unlocked task of the quest finishes once, then the conds.
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Bartender) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tasks = data.activity().bartender.tasks.iter();
    let tasks = tasks.filter(|task| task.parent_quest_id == event.main_id.0);
    let tasks: Vec<u32> = tasks.map(|task| task.id).collect();
    if tasks.is_empty() {
        return;
    }
    let Some(mut detail) = read_detail::<BartenderDetailBin>(world, player, activity) else {
        return;
    };

    let mut finished = Vec::new();
    for task in tasks {
        match detail.tasks.get_mut(&task) {
            Some(done) if !*done => {
                *done = true;
                finished.push(task);
            }
            Some(_) => debug!("bartender task {task} was finished already"),
            None => debug!("bartender task {task} is locked"),
        }
    }
    if !finished.is_empty() {
        write_detail(world, player, activity, &detail);
    }

    for task in finished {
        let kind = WatcherTriggerType::BartenderFinishStoryModule;
        watcher::report_with(world, player, kind, &task, task_step);
    }
    send_info(world, player, activity);
    world.entity_mut(player).insert(QuestRecheck);
}

/// Official `BartenderFinishStoryModuleWatcher`: `param[0]` lists the tasks.
fn task_step(config: &WatcherConfig, task: &u32) -> Option<Step> {
    id_set(config, 0).contains(task).then_some(Step::Add(1))
}

/// Official `BartenderUnlockFormulaWatcher`: one per newly unlocked formula.
fn formula_step(_: &WatcherConfig, _: &()) -> Option<Step> {
    Some(Step::Add(1))
}

/// Official `onBartenderGetFormulaReq`: the formula the materials make, nothing unlocked.
pub(crate) fn on_get_formula(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BartenderGetFormulaReq,
) -> BartenderGetFormulaRsp {
    let mixed = open_record(world, ctx.player).and_then(|(_, detail)| {
        let data = world.resource::<GameData>().0.clone();
        mix(&data.activity().bartender, &detail, &req.item_list)
    });

    match mixed {
        Ok(formula) => BartenderGetFormulaRsp {
            formula_id: formula[0],
            affix_list: formula[1..].to_vec(),
            ..BartenderGetFormulaRsp::default()
        },
        Err(retcode) => BartenderGetFormulaRsp {
            retcode: retcode.0,
            ..BartenderGetFormulaRsp::default()
        },
    }
}

/// Official `completeOrder` outside a level: a quest's order is matched, the formula unlocked.
pub(crate) fn on_complete_order(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BartenderCompleteOrderReq,
) -> BartenderCompleteOrderRsp {
    let mut rsp = BartenderCompleteOrderRsp {
        quest_id: req.quest_id,
        ..BartenderCompleteOrderRsp::default()
    };
    let retcode = complete_order(world, ctx.player, &req, &mut rsp);
    rsp.retcode = retcode.0;
    if retcode == Retcode::ACTIVITY_CLOSE {
        rsp.quest_id = 0;
    }

    rsp
}

fn complete_order(
    world: &mut World,
    player: Entity,
    req: &BartenderCompleteOrderReq,
    rsp: &mut BartenderCompleteOrderRsp,
) -> Retcode {
    let (activity, detail) = match open_record(world, player) {
        Ok(open) => open,
        Err(retcode) => return retcode,
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().bartender;
    let formula = match mix(tables, &detail, &req.item_list) {
        Ok(formula) => formula,
        Err(retcode) => return retcode,
    };
    rsp.formula_id = formula[0];
    rsp.affix_list = formula[1..].to_vec();

    let mut order_id = 0;
    if req.quest_id != 0 {
        let Some(task) = tables.task_orders.get(req.quest_id) else {
            debug!("bartender quest {}: no task order row", req.quest_id);
            return Retcode::FAIL;
        };
        order_id = tables.meet_order(&task.order_id, &formula, req.cup_type);
    }

    if unlock_formulas(world, player, activity, &formula[..1]) {
        rsp.is_new = true;
        send_info(world, player, activity);
    }
    if req.quest_id != 0 {
        rsp.finish_order_id = order_id;
    }

    Retcode::SUCC
}

/// Official's handler checks: the opening bartender, then its content still open.
fn open_record(world: &World, player: Entity) -> Result<(ActivityId, BartenderDetailBin), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Bartender)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_none_or(|record| record.content_closed) {
        return Err(Retcode::FAIL);
    }
    let detail = read_detail::<BartenderDetailBin>(world, player, activity).unwrap_or_default();

    Ok((activity, detail))
}

/// Official `internalGetFormulaAndAffix`: the formula id, then its affixes.
fn mix(
    tables: &BartenderTables,
    detail: &BartenderDetailBin,
    items: &[ItemParam],
) -> Result<Vec<u32>, Retcode> {
    let (min_count, max_count) = tables.material_counts();
    let mut mix = BartenderMix::new();
    let mut total: u32 = 0;
    for item in items {
        let unlocked = detail
            .unlocked_materials
            .binary_search(&item.item_id)
            .is_ok();
        if !tables.is_material(item.item_id) || !unlocked {
            debug!(
                "bartender material {} is not one or not unlocked",
                item.item_id
            );
            return Err(Retcode::FAIL);
        }
        if mix.insert(item.item_id, item.count).is_some() {
            debug!("bartender material {} given twice", item.item_id);
            return Err(Retcode::FAIL);
        }
        total = total.saturating_add(item.count);
        if total > max_count {
            return Err(Retcode::FAIL);
        }
    }
    if total < min_count {
        return Err(Retcode::FAIL);
    }

    let formula = tables.formula_of(&mix);
    if formula.is_empty() {
        debug!("bartender: no formula and no default fail formula");
        return Err(Retcode::FAIL);
    }

    Ok(formula)
}

/// Official `onBartenderCancelOrderReq`: nothing to undo, so an open content answers 0.
pub(crate) fn on_cancel_order(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BartenderCancelOrderReq,
) -> BartenderCancelOrderRsp {
    let retcode = cancel_order(world, ctx.player);

    BartenderCancelOrderRsp {
        retcode: retcode.0,
        quest_id: if retcode == Retcode::ACTIVITY_CLOSE {
            0
        } else {
            req.quest_id
        },
        ..BartenderCancelOrderRsp::default()
    }
}

fn cancel_order(world: &World, player: Entity) -> Retcode {
    match open_record(world, player) {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => retcode,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::ParentQuestState;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, ActivityTables, ActivityWatcherRow, BartenderAffixRow,
        BartenderBasicRow, BartenderFormulaRow, BartenderMaterial, BartenderMaterialRow,
        BartenderOrderRow, BartenderTaskOrderRow, BartenderTaskRow, NewActivityActionType,
        NewActivityRow, ResourcePack, Table, TriggerConfig,
    };
    use open_shen_types::{MainQuestId, QuestId, UnixMillis};

    use super::*;
    use crate::proto::BartenderLevelBin;
    use crate::testing::*;

    const BARTENDER: u32 = 5062;
    const QUEST: u32 = 7_050_402;
    const PARENT: u32 = 70_504;
    const COFFEE: u32 = 410_001;
    const MILK: u32 = 410_004;
    const SUGAR: u32 = 410_005;
    const LOCKED: u32 = 410_009;
    /// Three coffees.
    const PLAIN: u32 = 1001;
    /// A coffee, a milk and a sugar; milk and sugar each add an affix past it.
    const HEAVY: u32 = 1004;
    const FAIL_FORMULA: u32 = 1022;
    /// Two milks and a sugar, unlocked from the start.
    const DEFAULT_FORMULA: u32 = 1016;
    /// Three sugars, unlocked by `UNLOCK_QUEST`'s start.
    const QUEST_FORMULA: u32 = 1006;
    const UNLOCK_QUEST: u32 = 7_050_301;
    const DAY_TWO_COND: u32 = 5_062_012;
    const PLAIN_ORDER: u32 = 10_101;
    const HEAVY_ORDER: u32 = 10_102;
    const STORY_WATCHER: u32 = 15_062_001;
    const FORMULA_WATCHER: u32 = 15_062_002;

    fn watcher(id: u32, trigger: WatcherTriggerType, param: &str) -> ActivityWatcherRow {
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = param.into();
        ActivityWatcherRow {
            id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(trigger),
                params,
            },
            progress: 10,
            ..ActivityWatcherRow::default()
        }
    }

    fn bartender_tables() -> BartenderTables {
        let material = |id, count| BartenderMaterial { id, count };
        let formula =
            |id, materials: Vec<BartenderMaterial>, affixes: Vec<u32>| BartenderFormulaRow {
                id,
                base_material: materials,
                extra_material: vec![BartenderMaterial::default()],
                available_affix_list: affixes,
                ..BartenderFormulaRow::default()
            };
        let affix = |id, material_id| BartenderAffixRow {
            id,
            material_id,
            material_count: 1,
            order_type: "GreaterOrEqual".into(),
        };
        let order = |id, formula_id, affix_id: Vec<u32>| BartenderOrderRow {
            id,
            formula_id,
            affix_id,
            cup_type: String::new(),
        };
        let heavy = vec![material(COFFEE, 1), material(MILK, 1), material(SUGAR, 1)];
        let materials = [COFFEE, MILK, SUGAR, LOCKED].map(|id| BartenderMaterialRow { id });

        let mut tables = BartenderTables::default();
        tables.basics = Table::from_rows(
            "basics",
            vec![BartenderBasicRow {
                activity_id: BARTENDER,
                min_material_count: 3,
                max_material_count: 5,
            }],
        )
        .unwrap();
        tables.affixes =
            Table::from_rows("affixes", vec![affix(101, MILK), affix(102, SUGAR)]).unwrap();
        tables.formulas = Table::from_rows(
            "formulas",
            vec![
                formula(PLAIN, vec![material(COFFEE, 3)], Vec::new()),
                formula(HEAVY, heavy, vec![101, 102]),
                formula(FAIL_FORMULA, Vec::new(), Vec::new()),
            ],
        )
        .unwrap();
        tables.orders = Table::from_rows(
            "orders",
            vec![
                order(PLAIN_ORDER, PLAIN, vec![0, 0]),
                order(HEAVY_ORDER, HEAVY, vec![101, 0]),
            ],
        )
        .unwrap();
        tables.tasks = Table::from_rows(
            "tasks",
            vec![
                BartenderTaskRow {
                    id: 1,
                    parent_quest_id: PARENT,
                },
                BartenderTaskRow {
                    id: 3,
                    parent_quest_id: PARENT,
                },
            ],
        )
        .unwrap();
        tables.task_orders = Table::from_rows(
            "task orders",
            vec![BartenderTaskOrderRow {
                quest_id: QUEST,
                order_id: vec![PLAIN_ORDER, HEAVY_ORDER],
            }],
        )
        .unwrap();
        tables.materials = Table::from_rows("materials", materials.to_vec()).unwrap();
        tables
    }

    fn tables() -> ActivityTables {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: BARTENDER,
            activity_type: TypeName::Known(NewActivityType::Bartender),
            watchers: vec![STORY_WATCHER, FORMULA_WATCHER],
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        let story = WatcherTriggerType::BartenderFinishStoryModule;
        watchers.push(watcher(STORY_WATCHER, story, "1,2,3"));
        let formula = WatcherTriggerType::BartenderUnlockFormula;
        watchers.push(watcher(FORMULA_WATCHER, formula, ""));
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        tables.bartender = bartender_tables();
        tables
    }

    /// `tables`, with official's default fail and default unlocks and a quest's unlock.
    fn unlocking_tables() -> ActivityTables {
        let mut tables = tables();
        let material = |id, count| BartenderMaterial { id, count };
        let mut formulas: Vec<BartenderFormulaRow> =
            tables.bartender.formulas.iter().cloned().collect();
        for formula in &mut formulas {
            formula.is_default_unlock = formula.id == FAIL_FORMULA;
        }
        formulas.push(BartenderFormulaRow {
            id: DEFAULT_FORMULA,
            base_material: vec![material(MILK, 2), material(SUGAR, 1)],
            is_default_unlock: true,
            ..BartenderFormulaRow::default()
        });
        formulas.push(BartenderFormulaRow {
            id: QUEST_FORMULA,
            base_material: vec![material(SUGAR, 3)],
            unlock_quest: UNLOCK_QUEST,
            ..BartenderFormulaRow::default()
        });
        tables.bartender.formulas = Table::from_rows("formulas", formulas).unwrap();
        tables
    }

    fn pack_of(tables: ActivityTables) -> ResourcePack {
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    /// Open with coffee, milk and sugar unlocked and story tasks 1 and 2.
    fn open_bar() -> Harness {
        let mut harness = Harness::open_in(BARTENDER, pack_of(tables()));
        exec(
            &mut harness,
            BartenderExec::Materials(vec![COFFEE, MILK, SUGAR]),
        );
        exec(&mut harness, BartenderExec::Tasks(vec![1, 2]));
        harness.sent();
        harness
    }

    fn exec(harness: &mut Harness, exec: BartenderExec) {
        let player = harness.player;
        run_exec(&mut harness.world, player, ActivityId(BARTENDER), exec);
    }

    fn items(pairs: &[(u32, u32)]) -> Vec<ItemParam> {
        let item = |&(item_id, count)| ItemParam {
            item_id,
            count,
            ..ItemParam::default()
        };
        pairs.iter().map(item).collect()
    }

    fn get_formula(harness: &mut Harness, pairs: &[(u32, u32)]) -> BartenderGetFormulaRsp {
        let req = BartenderGetFormulaReq {
            item_list: items(pairs),
            quest_id: QUEST,
            ..BartenderGetFormulaReq::default()
        };
        harness.request(req.into())
    }

    fn complete(
        harness: &mut Harness,
        quest_id: u32,
        pairs: &[(u32, u32)],
    ) -> BartenderCompleteOrderRsp {
        let req = BartenderCompleteOrderReq {
            item_list: items(pairs),
            quest_id,
            ..BartenderCompleteOrderReq::default()
        };
        harness.request(req.into())
    }

    fn cancel(harness: &mut Harness) -> BartenderCancelOrderRsp {
        let req = BartenderCancelOrderReq {
            quest_id: QUEST,
            ..BartenderCancelOrderReq::default()
        };
        harness.request(req.into())
    }

    fn current(harness: &Harness) -> BartenderActivityDetailInfo {
        let Some(Detail::BartenderInfo(info)) =
            detail(&harness.world, harness.player, ActivityId(BARTENDER))
        else {
            panic!("no bartender detail");
        };
        info
    }

    fn infos(harness: &mut Harness) -> usize {
        harness.sent_of::<ActivityInfoNotify>().len()
    }

    fn close_content(harness: &mut Harness) {
        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities.records.get_mut(&ActivityId(BARTENDER)).unwrap();
        record.content_closed = true;
    }

    fn tasks(info: &BartenderActivityDetailInfo) -> Vec<(u32, bool)> {
        let task = |task: &BartenderTaskInfo| (task.id, task.is_finish);
        info.unlock_task_list.iter().map(task).collect()
    }

    #[test]
    fn the_unlock_execs_open_materials_tasks_levels_and_the_develop_module() {
        let mut harness = open_bar();

        exec(&mut harness, BartenderExec::Levels(vec![2]));
        exec(&mut harness, BartenderExec::DevelopModule);
        exec(&mut harness, BartenderExec::Materials(vec![MILK]));

        let info = current(&harness);
        assert_eq!(infos(&mut harness), 3);
        assert_eq!(info.unlock_item_list, [COFFEE, MILK, SUGAR]);
        assert_eq!(tasks(&info), [(1, false), (2, false)]);
        let level = &info.unlock_level_list[0];
        assert_eq!((level.id, level.is_finish, level.max_score), (2, false, 0));
        assert!(info.is_develop_module_open);
        assert!(!info.is_content_closed);
    }

    #[test]
    fn a_formula_request_names_the_formula_and_affixes_of_unlocked_materials() {
        let mut harness = open_bar();

        let plain = get_formula(&mut harness, &[(COFFEE, 3)]);
        let affixed = get_formula(&mut harness, &[(COFFEE, 1), (MILK, 2), (SUGAR, 2)]);
        let failed = get_formula(&mut harness, &[(MILK, 3)]);

        assert_eq!((plain.retcode, plain.formula_id), (0, PLAIN));
        assert!(plain.affix_list.is_empty());
        assert_eq!(
            (affixed.formula_id, affixed.affix_list),
            (HEAVY, vec![101, 102])
        );
        assert_eq!((failed.retcode, failed.formula_id), (0, FAIL_FORMULA));
        assert!(current(&harness).unlock_formula_list.is_empty());
    }

    #[test]
    fn a_formula_request_refuses_locked_unknown_repeated_or_miscounted_materials() {
        let mut harness = open_bar();

        let locked = get_formula(&mut harness, &[(COFFEE, 2), (LOCKED, 1)]);
        let unknown = get_formula(&mut harness, &[(COFFEE, 2), (100_022, 1)]);
        let twice = get_formula(&mut harness, &[(COFFEE, 2), (COFFEE, 1)]);
        let few = get_formula(&mut harness, &[(COFFEE, 2)]);
        let many = get_formula(&mut harness, &[(COFFEE, 4), (MILK, 2)]);

        for refused in [locked, unknown, twice, few, many] {
            assert_eq!((refused.retcode, refused.formula_id), (Retcode::FAIL.0, 0));
        }
    }

    #[test]
    fn a_quest_order_finishes_its_met_order_and_unlocks_the_formula_once() {
        let mut harness = open_bar();

        let first = complete(&mut harness, QUEST, &[(COFFEE, 1), (MILK, 2), (SUGAR, 1)]);
        let sent = infos(&mut harness);
        let again = complete(&mut harness, QUEST, &[(COFFEE, 1), (MILK, 2), (SUGAR, 1)]);
        let unmet = complete(&mut harness, QUEST, &[(COFFEE, 1), (MILK, 1), (SUGAR, 2)]);

        assert_eq!((first.retcode, first.quest_id), (0, QUEST));
        assert_eq!((first.formula_id, first.affix_list), (HEAVY, vec![101]));
        assert_eq!((first.finish_order_id, first.is_new), (HEAVY_ORDER, true));
        assert_eq!(sent, 1);
        assert_eq!((again.finish_order_id, again.is_new), (HEAVY_ORDER, false));
        assert_eq!((unmet.retcode, unmet.finish_order_id), (0, 0));
        assert_eq!(current(&harness).unlock_formula_list, [HEAVY]);
        assert_eq!(harness.watcher_cur(FORMULA_WATCHER), 1);
    }

    #[test]
    fn the_default_fail_formula_unlocks_without_moving_the_formula_watcher() {
        let mut harness = open_bar();

        let failed = complete(&mut harness, QUEST, &[(MILK, 3)]);

        assert_eq!((failed.formula_id, failed.is_new), (FAIL_FORMULA, true));
        assert_eq!(failed.finish_order_id, 0);
        assert_eq!(current(&harness).unlock_formula_list, [FAIL_FORMULA]);
        assert_eq!(harness.watcher_cur(FORMULA_WATCHER), 0);
    }

    #[test]
    fn a_develop_module_drink_unlocks_its_formula_and_finishes_no_order() {
        let mut harness = open_bar();

        let made = complete(&mut harness, 0, &[(COFFEE, 3)]);

        assert_eq!(
            (made.retcode, made.formula_id, made.is_new),
            (0, PLAIN, true)
        );
        assert_eq!(made.finish_order_id, 0);
        assert_eq!(current(&harness).unlock_formula_list, [PLAIN]);
    }

    #[test]
    fn an_order_of_a_quest_without_a_row_is_refused_after_naming_its_formula() {
        let mut harness = open_bar();

        let refused = complete(&mut harness, 404, &[(COFFEE, 3)]);

        assert_eq!((refused.retcode, refused.quest_id), (Retcode::FAIL.0, 404));
        assert_eq!(refused.formula_id, PLAIN);
        assert!(current(&harness).unlock_formula_list.is_empty());
    }

    #[test]
    fn a_closed_content_fails_and_a_closed_activity_answers_activity_close() {
        let mut harness = open_bar();
        let mut other = Harness::open_in(BANNER, pack_of(tables()));

        let shut = complete(&mut other, QUEST, &[(COFFEE, 3)]);
        let shut_formula = get_formula(&mut other, &[(COFFEE, 3)]);
        close_content(&mut harness);
        let closed = complete(&mut harness, QUEST, &[(COFFEE, 3)]);
        let closed_formula = get_formula(&mut harness, &[(COFFEE, 3)]);

        assert_eq!(
            (shut.retcode, shut.quest_id),
            (Retcode::ACTIVITY_CLOSE.0, 0)
        );
        assert_eq!(shut_formula.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!((closed.retcode, closed.quest_id), (Retcode::FAIL.0, QUEST));
        assert_eq!(closed_formula.retcode, Retcode::FAIL.0);
        assert!(current(&harness).is_content_closed);
    }

    #[test]
    fn a_parent_quest_finishes_its_unlocked_tasks_once_and_moves_the_story_watcher() {
        let mut harness = open_bar();
        let finish = |harness: &mut Harness| {
            let event = ParentQuestStateChanged {
                uid: UID,
                main_id: MainQuestId(PARENT),
                state: ParentQuestState::Finished,
            };
            emit(&mut harness.world, event);
            harness.settle();
        };

        finish(&mut harness);
        finish(&mut harness);

        assert_eq!(tasks(&current(&harness)), [(1, true), (2, false)]);
        assert_eq!(harness.watcher_cur(STORY_WATCHER), 1);
    }

    #[test]
    fn finish_bartender_level_holds_only_when_every_listed_level_finished() {
        let mut harness = open_bar();
        exec(&mut harness, BartenderExec::Levels(vec![1, 2]));
        let player = harness.player;
        let activity = ActivityId(BARTENDER);
        let mut saved =
            read_detail::<BartenderDetailBin>(&harness.world, player, activity).unwrap();
        let finished = BartenderLevelBin {
            is_finish: true,
            max_score: 300,
            ..BartenderLevelBin::default()
        };
        saved.levels.insert(1, finished);
        write_detail(&mut harness.world, player, activity, &saved);
        let held = |params: &[&str]| {
            let item = ActivityCondItem {
                cond_type: TypeName::Known(NewActivityCondType::FinishBartenderLevel),
                params: params.iter().map(|&param| param.into()).collect(),
            };
            cond(&harness.world, player, activity, &item)
        };

        assert_eq!(held(&["1"]), Some(true));
        assert_eq!(held(&["1", "2"]), Some(false));
        assert_eq!(held(&["3"]), Some(false));
        assert_eq!(held(&[]), Some(false));
    }

    #[test]
    fn a_record_whose_unlock_execs_were_skipped_gets_them_on_login() {
        let mut tables = tables();
        let unlock = ActivityCondExec {
            exec_type: TypeName::Known(NewActivityActionType::UnlockBartenderMaterial),
            param: vec![COFFEE.to_string(), MILK.to_string()],
        };
        add_day_one_cond(&mut tables, BARTENDER, 5_062_011, vec![unlock]);
        let mut harness = Harness::open_in(BARTENDER, pack_of(tables));
        let live = current(&harness).unlock_item_list;
        let as_skipped_exec = |world: &mut World, player: Entity| {
            let activity = ActivityId(BARTENDER);
            write_detail(world, player, activity, &BartenderDetailBin::default());
        };

        harness.relog_with(as_skipped_exec);

        assert_eq!(live, [COFFEE, MILK]);
        assert_eq!(current(&harness).unlock_item_list, live);
    }

    #[test]
    fn the_start_unlocks_the_default_formulas_and_only_the_fail_one_moves_no_watcher() {
        let mut harness = Harness::open_in(BARTENDER, pack_of(unlocking_tables()));
        exec(&mut harness, BartenderExec::Materials(vec![MILK, SUGAR]));

        let failed = complete(&mut harness, QUEST, &[(MILK, 3)]);

        let unlocked = current(&harness).unlock_formula_list;
        assert_eq!(unlocked, [DEFAULT_FORMULA, FAIL_FORMULA]);
        assert_eq!(harness.watcher_cur(FORMULA_WATCHER), 1);
        assert_eq!((failed.formula_id, failed.is_new), (FAIL_FORMULA, false));
    }

    #[test]
    fn a_login_unlocks_the_default_formulas_a_record_lacks() {
        let mut harness = Harness::open_in(BARTENDER, pack_of(unlocking_tables()));
        let as_older_record = |world: &mut World, player: Entity| {
            let activity = ActivityId(BARTENDER);
            write_detail(world, player, activity, &BartenderDetailBin::default());
        };

        harness.relog_with(as_older_record);

        let unlocked = current(&harness).unlock_formula_list;
        assert_eq!(unlocked, [DEFAULT_FORMULA, FAIL_FORMULA]);
    }

    #[test]
    fn a_quest_start_unlocks_its_formula_once_and_its_finish_unlocks_nothing() {
        let mut harness = Harness::open_in(BARTENDER, pack_of(unlocking_tables()));
        let quest = |harness: &mut Harness, state| {
            let event = QuestStateChanged {
                uid: UID,
                quest_id: QuestId(UNLOCK_QUEST),
                state,
            };
            emit(&mut harness.world, event);
            harness.settle();
        };

        quest(&mut harness, QuestState::Finished);
        let finished = current(&harness).unlock_formula_list;
        harness.sent();
        quest(&mut harness, QuestState::Unfinished);
        let sent = infos(&mut harness);
        quest(&mut harness, QuestState::Unfinished);

        assert_eq!(finished, [DEFAULT_FORMULA, FAIL_FORMULA]);
        let unlocked = current(&harness).unlock_formula_list;
        assert_eq!(unlocked, [QUEST_FORMULA, DEFAULT_FORMULA, FAIL_FORMULA]);
        assert_eq!(sent, 1);
        assert_eq!(harness.watcher_cur(FORMULA_WATCHER), 2);
    }

    #[test]
    fn a_parent_quest_with_tasks_rechecks_the_conds_once_finished() {
        let mut tables = tables();
        let unlock = ActivityCondExec {
            exec_type: TypeName::Known(NewActivityActionType::UnlockBartenderMaterial),
            param: vec![LOCKED.to_string()],
        };
        add_day_one_cond(&mut tables, BARTENDER, DAY_TWO_COND, vec![unlock]);
        let mut conds: Vec<ActivityCondRow> = tables.conds.iter().cloned().collect();
        let day_two = conds.iter_mut().find(|row| row.cond_id == DAY_TWO_COND);
        day_two.unwrap().items[0].params = vec!["2".into()];
        tables.conds = Table::from_rows("conds", conds).unwrap();
        let mut harness = Harness::open_in(BARTENDER, pack_of(tables));
        let next_day = UnixMillis(NOW.0 + DAY_MS);
        harness.world.resource_mut::<WallClock>().set(next_day);

        let event = ParentQuestStateChanged {
            uid: UID,
            main_id: MainQuestId(PARENT),
            state: ParentQuestState::Finished,
        };
        emit(&mut harness.world, event);
        harness.settle();

        assert_eq!(current(&harness).unlock_item_list, [LOCKED]);
    }

    #[test]
    fn a_cancel_answers_success_while_the_content_is_open_and_fail_once_closed() {
        let mut harness = open_bar();

        let open = cancel(&mut harness);
        close_content(&mut harness);
        let closed = cancel(&mut harness);

        assert_eq!((open.retcode, open.quest_id), (0, QUEST));
        assert_eq!((closed.retcode, closed.quest_id), (Retcode::FAIL.0, QUEST));
    }

    #[test]
    fn a_cancel_without_the_opening_activity_answers_activity_close() {
        let mut harness = Harness::open_in(BANNER, pack_of(tables()));

        let closed = cancel(&mut harness);

        assert_eq!(
            (closed.retcode, closed.quest_id),
            (Retcode::ACTIVITY_CLOSE.0, 0)
        );
    }
}
