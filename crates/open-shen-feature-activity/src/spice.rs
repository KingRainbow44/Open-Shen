//! Official `SpiceActivity`: its stages, opened by exec, and the spice a stage makes.

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, SpiceActivityDetailInfo, SpiceActivityFinishMakeSpiceReq,
    SpiceActivityFinishMakeSpiceRsp, SpiceStageData,
};
use open_shen_resources::{
    NewActivityActionType, NewActivityType, SpiceStageRow, TypeName, WatcherTriggerType,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::SpiceDetailBin;
use crate::record::{read_detail, write_detail};
use crate::vintage::day_index;

/// 3.4's `ITEM_LIMIT_ACTIVITY_SPICE`.
const SPICE_LIMIT: ItemLimitType = ItemLimitType(2602);

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: open_due_stages,
    on_login: open_due_stages,
    on_daily_refresh: open_due_stages_and_send,
    detail,
    ..ActivityKind::base(NewActivityType::Spice)
};

/// Official `openStage` for each id of an `OPEN_SPICE_STAGE` exec; a rowless id stops the rest.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]) {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().spice.stages;
    let mut detail = read_detail::<SpiceDetailBin>(world, player, activity).unwrap_or_default();
    for &stage_id in stages {
        let Some(row) = rows.get(stage_id) else {
            write_detail(world, player, activity, &detail);
            return debug!("spice stage {stage_id} has no row, the exec stops there");
        };
        open(&mut detail, row);
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

fn open(detail: &mut SpiceDetailBin, row: &SpiceStageRow) {
    if let Err(at) = detail.open_stages.binary_search(&row.id) {
        detail.open_stages.insert(at, row.id);
        detail.fetter_limit_times = detail.fetter_limit_times.max(row.fetter_inc_cnt_limit);
    }
}

/// Stand-in for an activity whose conds carry no `OPEN_SPICE_STAGE`: the row's open day.
fn open_due_stages(world: &mut World, player: Entity, activity: ActivityId) {
    open_due(world, player, activity);
}

fn open_due_stages_and_send(world: &mut World, player: Entity, activity: ActivityId) {
    if open_due(world, player, activity) {
        send_info(world, player, activity);
    }
}

/// True when a stage opened.
fn open_due(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    if has_open_exec(world, activity) {
        return false;
    }
    let data = world.resource::<GameData>().0.clone();
    let day = day_index(world, player, activity);
    let mut detail = read_detail::<SpiceDetailBin>(world, player, activity).unwrap_or_default();
    let opened_before = detail.open_stages.len();
    for row in data.activity().spice.stages.iter() {
        if row.open_day_index <= day {
            open(&mut detail, row);
        }
    }
    if detail.open_stages.len() == opened_before {
        return false;
    }

    write_detail(world, player, activity, &detail);
    true
}

fn has_open_exec(world: &World, activity: ActivityId) -> bool {
    let data = &world.resource::<GameData>().0;
    let conds = &data.activity().conds;
    let opens = TypeName::Known(NewActivityActionType::OpenSpiceStage);
    let cond_ids = world.resource::<ActivityIndex>().activity_conds(activity);

    cond_ids.iter().any(|cond| {
        let row = conds.get(cond.0);
        row.is_some_and(|row| row.meet_exec.iter().any(|exec| exec.exec_type == opens))
    })
}

/// Official `onSpiceActivityFinishMakeSpiceReq`: a success pays the stage's materials for a spice.
pub fn finish_make_spice(
    world: &mut World,
    player: Entity,
    stage_id: u32,
    is_success: bool,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Spice);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().spice;
    let mut detail = read_detail::<SpiceDetailBin>(world, player, activity).unwrap_or_default();
    let Some(row) = tables.stages.get(stage_id) else {
        debug!("spice stage {stage_id} has no row");
        return Err(Retcode::FAIL);
    };
    if !detail.open_stages.contains(&stage_id) {
        return Err(Retcode::FAIL);
    }
    if !is_success {
        report(
            world,
            player,
            WatcherTriggerType::SpiceMakeFormulaTimes,
            stage_id,
        );
        return Ok(());
    }

    if row.material_id_list.len() != row.material_num_list.len() {
        return Err(Retcode::FAIL);
    }
    let materials = row.material_id_list.iter().zip(&row.material_num_list);
    let cost = materials
        .map(|(&item, &count)| ItemCount {
            item: ItemId(item),
            count,
        })
        .collect();
    let reason = ActionReasonType::SPICE_ACTIVITY_MAKE_SPICE;
    let token = item::check_cost(world, player, &Cost(cost), reason)
        .map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    let Some(spice) = tables.spice_of(activity.0) else {
        debug!("spice activity {activity:?} has no spice row");
        return Err(Retcode::FAIL);
    };
    let made = [ItemCount {
        item: ItemId(spice.spice_id),
        count: 1,
    }];
    let grant_reason = ActionReason::limited(reason, SPICE_LIMIT);
    item::check_grant(world, player, &made, grant_reason).map_err(|code| Retcode(code.0))?;

    item::pay(world, token);
    item::grant(world, player, &made, grant_reason);
    *detail.success_times.entry(stage_id).or_default() += 1;
    write_detail(world, player, activity, &detail);
    report(
        world,
        player,
        WatcherTriggerType::SpiceMakeFormulaTimes,
        stage_id,
    );
    report(
        world,
        player,
        WatcherTriggerType::SpiceMakeFormulaSuccessfulTimes,
        stage_id,
    );

    Ok(())
}

/// Official `SpiceMakeFormula(Successful)TimesWatcher`: `param[0]` the stage.
fn report(world: &mut World, player: Entity, kind: WatcherTriggerType, stage_id: u32) {
    watcher::report_with(world, player, kind, &stage_id, stage_step);
}

fn stage_step(config: &WatcherConfig, stage_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*stage_id)).then_some(Step::Add(1))
}

pub(crate) fn on_finish_make_spice(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SpiceActivityFinishMakeSpiceReq,
) -> SpiceActivityFinishMakeSpiceRsp {
    let made = finish_make_spice(world, ctx.player, req.stage_id, req.is_success);
    let retcode = made.err().unwrap_or(Retcode::SUCC);
    // Official echoes them only once it found an opening spice activity.
    let opening = retcode != Retcode::ACTIVITY_CLOSE;

    SpiceActivityFinishMakeSpiceRsp {
        retcode: retcode.0,
        stage_id: if opening { req.stage_id } else { 0 },
        is_success: opening && req.is_success,
        ..SpiceActivityFinishMakeSpiceRsp::default()
    }
}

/// Official `toClient`: every stage row, closed until opened; food giving is not built.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let stored = read_detail::<SpiceDetailBin>(world, player, activity).unwrap_or_default();
    let data = &world.resource::<GameData>().0;
    let stage = |row: &SpiceStageRow| SpiceStageData {
        stage_id: row.id,
        is_open: stored.open_stages.contains(&row.id),
        success_times: stored.success_times.get(&row.id).copied().unwrap_or(0),
        ..SpiceStageData::default()
    };
    let stages = data.activity().spice.stages.iter();

    Some(Detail::SpiceInfo(SpiceActivityDetailInfo {
        spice_stage_data_list: stages.map(stage).collect(),
        increase_avatar_fetter_limit_times: stored.fetter_limit_times,
        ..SpiceActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondExec, ActivityCondItem, ActivityCondRow, ActivityWatcherRow, ItemTables,
        MaterialRow, NewActivityCondType, NewActivityRow, ResourcePack, SpiceRow, SpiceTables,
        Table, TriggerConfig,
    };
    use open_shen_types::{ItemType, UnixMillis};

    use super::*;
    use crate::testing::*;

    const SPICE: u32 = 5125;
    const SPICE_ITEM: ItemId = ItemId(141_115);
    const HERB: ItemId = ItemId(100_022);
    /// Opens on day 1 and takes two `HERB`s.
    const FIRST_STAGE: u32 = 1;
    /// Opens on day 3.
    const LATE_STAGE: u32 = 2;
    const MAKE_WATCHER: u32 = 15_125_001;
    const SUCCESS_WATCHER: u32 = 15_125_011;

    fn stage(id: u32, open_day_index: u32, fetter_inc_cnt_limit: u32) -> SpiceStageRow {
        SpiceStageRow {
            id,
            material_id_list: vec![HERB.0],
            material_num_list: vec![2],
            fetter_inc_cnt_limit,
            open_day_index,
        }
    }

    fn watcher(id: u32, trigger: WatcherTriggerType) -> ActivityWatcherRow {
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = FIRST_STAGE.to_string().into();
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

    /// `exec_opened`: a cond of the activity opens `LATE_STAGE` by exec, so no day opens a stage.
    fn pack(exec_opened: bool) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        let exec_cond = 5_125_003;
        activities.push(NewActivityRow {
            activity_id: SPICE,
            activity_type: TypeName::Known(NewActivityType::Spice),
            watchers: vec![MAKE_WATCHER, SUCCESS_WATCHER],
            cond_group: if exec_opened {
                vec![exec_cond]
            } else {
                Vec::new()
            },
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut conds: Vec<ActivityCondRow> = tables.conds.iter().cloned().collect();
        conds.push(ActivityCondRow {
            cond_id: exec_cond,
            items: vec![ActivityCondItem {
                cond_type: TypeName::Known(NewActivityCondType::DaysGreatEqual),
                params: vec!["30".into()],
            }],
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(NewActivityActionType::OpenSpiceStage),
                param: vec![LATE_STAGE.to_string()],
            }],
            ..ActivityCondRow::default()
        });
        tables.conds = Table::from_rows("conds", conds).unwrap();
        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        watchers.push(watcher(
            MAKE_WATCHER,
            WatcherTriggerType::SpiceMakeFormulaTimes,
        ));
        watchers.push(watcher(
            SUCCESS_WATCHER,
            WatcherTriggerType::SpiceMakeFormulaSuccessfulTimes,
        ));
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        let spice = SpiceRow {
            id: 2,
            activity_id: SPICE,
            spice_id: SPICE_ITEM.0,
        };
        tables.spice = SpiceTables {
            spices: Table::from_rows("spices", vec![spice]).unwrap(),
            stages: Table::from_rows(
                "stages",
                vec![stage(FIRST_STAGE, 1, 3), stage(LATE_STAGE, 3, 6)],
            )
            .unwrap(),
        };

        let material = |id| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit: 999,
            ..MaterialRow::default()
        };
        let items = item_tables();
        let materials = vec![material(SPICE_ITEM), material(HERB)];
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            ..items
        });
        pack
    }

    fn give_herbs(harness: &mut Harness, count: u32) {
        let herbs = [ItemCount { item: HERB, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &herbs, reason);
    }

    fn make(
        harness: &mut Harness,
        stage_id: u32,
        is_success: bool,
    ) -> SpiceActivityFinishMakeSpiceRsp {
        let req = SpiceActivityFinishMakeSpiceReq {
            stage_id,
            is_success,
            ..SpiceActivityFinishMakeSpiceReq::default()
        };
        harness.request(req.into())
    }

    fn stages(detail: &SpiceActivityDetailInfo) -> Vec<(u32, bool, u32)> {
        let stage = |data: &SpiceStageData| (data.stage_id, data.is_open, data.success_times);
        detail.spice_stage_data_list.iter().map(stage).collect()
    }

    fn sent_detail(harness: &mut Harness) -> Option<SpiceActivityDetailInfo> {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        infos.iter().rev().find_map(|notify| {
            match notify.activity_info.as_ref()?.detail.as_ref()? {
                Detail::SpiceInfo(detail) => Some(detail.clone()),
                _ => None,
            }
        })
    }

    fn current_detail(harness: &Harness) -> SpiceActivityDetailInfo {
        let Some(Detail::SpiceInfo(detail)) =
            detail(&harness.world, harness.player, ActivityId(SPICE))
        else {
            panic!("no spice detail");
        };
        detail
    }

    #[test]
    fn without_an_open_exec_a_stage_opens_on_its_day_and_raises_the_fetter_limit() {
        let mut harness = Harness::open_in(SPICE, pack(false));

        let first = current_detail(&harness);
        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 1));
        let later = sent_detail(&mut harness).unwrap();

        assert_eq!(
            stages(&first),
            [(FIRST_STAGE, true, 0), (LATE_STAGE, false, 0)]
        );
        assert_eq!(first.increase_avatar_fetter_limit_times, 3);
        assert_eq!(
            stages(&later),
            [(FIRST_STAGE, true, 0), (LATE_STAGE, true, 0)]
        );
        assert_eq!(later.increase_avatar_fetter_limit_times, 6);
    }

    #[test]
    fn an_open_exec_opens_its_stages_and_no_day_does() {
        let mut harness = Harness::open_in(SPICE, pack(true));
        let player = harness.player;

        let before = current_detail(&harness);
        open_stages(
            &mut harness.world,
            player,
            ActivityId(SPICE),
            &[LATE_STAGE, 404, FIRST_STAGE],
        );
        let opened = sent_detail(&mut harness);

        assert_eq!(
            stages(&before),
            [(FIRST_STAGE, false, 0), (LATE_STAGE, false, 0)]
        );
        assert!(opened.is_none());
        assert_eq!(
            stages(&current_detail(&harness)),
            [(FIRST_STAGE, false, 0), (LATE_STAGE, true, 0)]
        );
    }

    #[test]
    fn a_successful_make_pays_the_materials_for_one_spice_and_moves_both_watchers() {
        let mut harness = Harness::open_in(SPICE, pack(false));
        give_herbs(&mut harness, 3);

        let made = make(&mut harness, FIRST_STAGE, true);
        let short = make(&mut harness, FIRST_STAGE, true);

        assert_eq!(
            (made.retcode, made.stage_id, made.is_success),
            (0, FIRST_STAGE, true)
        );
        assert_eq!(short.retcode, Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!((harness.count(HERB), harness.count(SPICE_ITEM)), (1, 1));
        assert_eq!(stages(&current_detail(&harness))[0], (FIRST_STAGE, true, 1));
        assert_eq!(harness.watcher_cur(MAKE_WATCHER), 1);
        assert_eq!(harness.watcher_cur(SUCCESS_WATCHER), 1);
    }

    #[test]
    fn a_failed_make_pays_nothing_and_moves_only_the_make_watcher() {
        let mut harness = Harness::open_in(SPICE, pack(false));
        give_herbs(&mut harness, 2);

        let failed = make(&mut harness, FIRST_STAGE, false);

        assert_eq!(failed.retcode, 0);
        assert_eq!((harness.count(HERB), harness.count(SPICE_ITEM)), (2, 0));
        assert_eq!(harness.watcher_cur(MAKE_WATCHER), 1);
        assert_eq!(harness.watcher_cur(SUCCESS_WATCHER), 0);
    }

    #[test]
    fn a_closed_stage_a_rowless_stage_or_a_closed_activity_is_refused() {
        let mut harness = Harness::open_in(SPICE, pack(false));
        let mut closed = Harness::open_in(BANNER, pack(false));
        give_herbs(&mut harness, 2);

        let late = make(&mut harness, LATE_STAGE, true);
        let rowless = make(&mut harness, 404, true);
        let shut = make(&mut closed, FIRST_STAGE, true);

        assert_eq!(late.retcode, Retcode::FAIL.0);
        assert_eq!(rowless.retcode, Retcode::FAIL.0);
        assert_eq!(
            (shut.retcode, shut.stage_id),
            (Retcode::ACTIVITY_CLOSE.0, 0)
        );
        assert_eq!(harness.count(HERB), 2);
    }
}
