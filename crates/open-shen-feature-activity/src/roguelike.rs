//! Official `RoguelikeDungeonActivity` without its dungeon runtime: stages, runes and the detail.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    EquipRoguelikeRuneReq, EquipRoguelikeRuneRsp, RogueStageInfo,
    RoguelikeDungeonActivityDetailInfo,
};
use open_shen_resources::{NewActivityActionType, NewActivityType, RogueStageRow};
use open_shen_types::Retcode;
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::RoguelikeDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_exec,
    detail,
    ..ActivityKind::base(NewActivityType::RoguelikeDungeon)
};

/// Official `MAX_EQUIPPED_RUNE_SIZE`.
const MAX_EQUIPPED_RUNES: usize = 3;

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    unlock_default_runes(world, player, activity);
    send_info(world, player, activity);
}

fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    unlock_default_runes(world, player, activity);
    catch_up(world, player, activity);
}

/// A record whose conds were met before their execs were known opens and closes what they name.
fn catch_up(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stages = &data.activity().roguelike.stages;

    let mut changed = false;
    for action in met_actions(world, player, activity) {
        match action {
            CondAction::OpenRoguelikeStage(stage_id) if stages.contains(stage_id) => {
                if let Err(at) = detail.open_stages.binary_search(&stage_id) {
                    detail.open_stages.insert(at, stage_id);
                    changed = true;
                }
            }
            CondAction::Kind(NewActivityActionType::CloseRoguelikeDungeonContent) => {
                changed |= !detail.is_content_closed;
                detail.is_content_closed = true;
            }
            _ => {}
        }
    }

    if changed {
        write_detail(world, player, activity, &detail);
    }
}

/// Official `execAction`'s `CLOSE_ROGUELIKE_DUNGEON_CONTENT`: its own flag, the info every time.
fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseRoguelikeDungeonContent {
        return false;
    }

    if let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) {
        detail.is_content_closed = true;
        write_detail(world, player, activity, &detail);
        send_info(world, player, activity);
    }
    true
}

/// Official `updateUnlockRuneVec` with `getDefaultUnlockRuneVec`, at the start and each login.
fn unlock_default_runes(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let defaults = data.activity().roguelike.default_runes().into_iter();
    let locked: Vec<u32> = defaults
        .filter(|rune| detail.runes.binary_search(rune).is_err())
        .collect();
    if locked.is_empty() {
        return;
    }

    detail.runes.extend(locked);
    detail.runes.sort_unstable();
    write_detail(world, player, activity, &detail);
}

/// Official `execAction`'s `OPEN_ROGUELIKE_DUNGEON_STAGE`: a stage with a row, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage_id: u32) {
    let Some(mut detail) = read_detail::<RoguelikeDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    if !data.activity().roguelike.stages.contains(stage_id) {
        return debug!("roguelike {activity:?}: no stage {stage_id} to open");
    }
    let Err(at) = detail.open_stages.binary_search(&stage_id) else {
        return;
    };

    detail.open_stages.insert(at, stage_id);
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `equipRoguelikeRune`; no stage is ever in combat without the dungeon runtime.
pub fn equip_runes(world: &mut World, player: Entity, runes: &[u32]) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::RoguelikeDungeon)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED);
    }
    if runes.len() > MAX_EQUIPPED_RUNES {
        return Err(Retcode::FAIL);
    }
    let mut picked = BTreeSet::new();
    let unlocked = |rune: &u32| detail.runes.binary_search(rune).is_ok();
    if !runes
        .iter()
        .all(|&rune| unlocked(&rune) && picked.insert(rune))
    {
        return Err(Retcode::FAIL);
    }

    detail.equipped_runes = runes.to_vec();
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
    Ok(())
}

/// Official `onEquipRoguelikeRuneReq`; the 7.2 client has no command id for it.
pub(crate) fn on_equip_rune(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EquipRoguelikeRuneReq,
) -> EquipRoguelikeRuneRsp {
    let equipped = equip_runes(world, ctx.player, &req.rune_list);
    if let Err(retcode) = equipped {
        debug!("{} cannot equip roguelike runes: {retcode:?}", ctx.uid);
    }

    EquipRoguelikeRuneRsp {
        retcode: equipped.err().unwrap_or(Retcode::SUCC).0,
        rune_list: if equipped.is_ok() {
            req.rune_list
        } else {
            Vec::new()
        },
        ..EquipRoguelikeRuneRsp::default()
    }
}

/// Official `toClient` without the runtime: no shikigami, no stage in combat, no revise level.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<RoguelikeDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;
    let stage = |row: &RogueStageRow| RogueStageInfo {
        stage_id: row.stage_id,
        is_open: saved.open_stages.binary_search(&row.stage_id).is_ok(),
        ..RogueStageInfo::default()
    };
    let close_day = tables.content_days(activity.0) + 1;
    let rules = *world.resource::<DailyRules>();

    Some(Detail::RoguelikeDungeonInfo(
        RoguelikeDungeonActivityDetailInfo {
            stage_list: tables.stages.iter().map(stage).collect(),
            is_content_closed: saved.is_content_closed,
            content_close_time: begin_secs_by_open_day(close_day, record.begin, rules),
            rune_list: saved.runes,
            equipped_rune_list: saved.equipped_runes,
            ..RoguelikeDungeonActivityDetailInfo::default()
        },
    ))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityEntryRow, ActivityTables, NewActivityRow, ResourcePack, RogueStageRow,
        RoguelikeRuneRow, RoguelikeTables, Table, TypeName,
    };

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const ROGUELIKE: u32 = 2008;
    const CONTENT_DAYS: u32 = 18;

    fn pack() -> ResourcePack {
        pack_with(|_| {})
    }

    fn pack_with(edit: impl FnOnce(&mut ActivityTables)) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ROGUELIKE,
            activity_type: TypeName::Known(NewActivityType::RoguelikeDungeon),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let rune = |id, is_default_unlock| RoguelikeRuneRow {
            id,
            is_default_unlock,
            default_use_count: 3,
        };
        let stage = |stage_id| RogueStageRow {
            stage_id,
            ..RogueStageRow::default()
        };
        let stages = vec![stage(1), stage(2)];
        let runes = vec![
            rune(101, true),
            rune(102, true),
            rune(103, true),
            rune(104, true),
            rune(201, false),
        ];
        let entry = ActivityEntryRow {
            id: ROGUELIKE,
            duration: CONTENT_DAYS,
        };
        tables.roguelike = RoguelikeTables {
            stages: Table::from_rows("stages", stages).unwrap(),
            runes: Table::from_rows("runes", runes).unwrap(),
            entries: Table::from_rows("entries", vec![entry]).unwrap(),
            ..RoguelikeTables::default()
        };
        edit(&mut tables);

        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn roguelike_detail(harness: &Harness) -> RoguelikeDungeonActivityDetailInfo {
        let info = activity_info(&harness.world, harness.player, ActivityId(ROGUELIKE));
        let Some(Detail::RoguelikeDungeonInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no roguelike detail");
        };
        detail
    }

    fn open(harness: &mut Harness, stage_id: u32) {
        let player = harness.player;
        open_stage(&mut harness.world, player, ActivityId(ROGUELIKE), stage_id);
    }

    fn equip(harness: &mut Harness, runes: &[u32]) -> Result<(), Retcode> {
        let player = harness.player;
        equip_runes(&mut harness.world, player, runes)
    }

    fn close_content(harness: &mut Harness) -> bool {
        let player = harness.player;
        let close = NewActivityActionType::CloseRoguelikeDungeonContent;
        on_exec(&mut harness.world, player, ActivityId(ROGUELIKE), close)
    }

    #[test]
    fn the_start_unlocks_the_default_runes_and_the_detail_lists_every_stage() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        let detail = roguelike_detail(&harness);
        assert_eq!(detail.rune_list, [101, 102, 103, 104]);
        assert!(detail.equipped_rune_list.is_empty());
        assert!(detail.shikigami_list.is_empty());
        let stages: Vec<(u32, bool)> = detail
            .stage_list
            .iter()
            .map(|s| (s.stage_id, s.is_open))
            .collect();
        assert_eq!(stages, [(1, false), (2, false)]);
        assert!(!detail.is_content_closed);
        let rules = *harness.world.resource::<DailyRules>();
        let close = begin_secs_by_open_day(CONTENT_DAYS + 1, BEGIN, rules);
        assert_eq!(detail.content_close_time, close);

        harness.relog();
        assert_eq!(roguelike_detail(&harness).rune_list, [101, 102, 103, 104]);
    }

    #[test]
    fn the_open_exec_opens_a_stage_with_a_row_and_sends_the_info() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        open(&mut harness, 404);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        open(&mut harness, 2);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);

        let detail = roguelike_detail(&harness);
        let open: Vec<bool> = detail.stage_list.iter().map(|s| s.is_open).collect();
        assert_eq!(open, [false, true]);
    }

    #[test]
    fn up_to_three_unlocked_distinct_runes_are_equipped_in_order() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        assert_eq!(equip(&mut harness, &[103, 101]), Ok(()));
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert_eq!(roguelike_detail(&harness).equipped_rune_list, [103, 101]);

        assert_eq!(
            equip(&mut harness, &[101, 102, 103, 104]),
            Err(Retcode::FAIL)
        );
        assert_eq!(equip(&mut harness, &[101, 201]), Err(Retcode::FAIL));
        assert_eq!(equip(&mut harness, &[102, 102]), Err(Retcode::FAIL));
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert_eq!(roguelike_detail(&harness).equipped_rune_list, [103, 101]);

        assert_eq!(equip(&mut harness, &[]), Ok(()));
        assert!(roguelike_detail(&harness).equipped_rune_list.is_empty());
    }

    #[test]
    fn equipping_needs_the_opening_activity_and_its_open_content() {
        let mut closed = Harness::new();
        assert_eq!(equip(&mut closed, &[101]), Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open_in(ROGUELIKE, pack());
        assert!(close_content(&mut harness));
        let refused = equip(&mut harness, &[101]);
        assert_eq!(refused, Err(Retcode::ROGUELIKE_ACTIVITY_CONTENT_CLOSED));
        assert!(roguelike_detail(&harness).is_content_closed);
    }

    #[test]
    fn the_close_exec_sets_its_own_flag_and_resends_the_info_each_time() {
        let mut harness = Harness::open_in(ROGUELIKE, pack());

        assert!(close_content(&mut harness));
        assert!(close_content(&mut harness));

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 2);
        let info = activity_info(&harness.world, harness.player, ActivityId(ROGUELIKE)).unwrap();
        assert!(!info.is_common_content_closed);
        assert!(roguelike_detail(&harness).is_content_closed);
        let other = NewActivityActionType::CloseChessContent;
        let player = harness.player;
        assert!(!on_exec(
            &mut harness.world,
            player,
            ActivityId(ROGUELIKE),
            other
        ));
    }

    #[test]
    fn a_record_whose_stage_and_close_execs_were_skipped_catches_up_on_login() {
        let stage_two = cond_exec(NewActivityActionType::OpenRoguelikeDungeonStage, 2, None);
        let close = kind_exec(NewActivityActionType::CloseRoguelikeDungeonContent);
        let pack = pack_with(|tables| {
            add_day_one_cond(tables, ROGUELIKE, 2_008_001, vec![stage_two, close]);
        });
        let mut harness = Harness::open_in(ROGUELIKE, pack);
        let live = roguelike_detail(&harness);
        let as_skipped_execs = |world: &mut World, player: Entity| {
            let activity = ActivityId(ROGUELIKE);
            let mut detail = read_detail::<RoguelikeDetailBin>(world, player, activity).unwrap();
            detail.open_stages.clear();
            detail.is_content_closed = false;
            write_detail(world, player, activity, &detail);
        };

        harness.relog_with(as_skipped_execs);

        let caught_up = roguelike_detail(&harness);
        for detail in [live, caught_up] {
            let open: Vec<bool> = detail.stage_list.iter().map(|s| s.is_open).collect();
            assert_eq!(open, [false, true]);
            assert!(detail.is_content_closed);
        }
    }
}
