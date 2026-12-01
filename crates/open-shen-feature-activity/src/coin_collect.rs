//! Official `CoinCollectActivity`'s levels: their open state and each one's skill choice.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{CoinCollectDetailInfo, CoinCollectLevelData};
use open_shen_resources::{CoinCollectLevelRow, NewActivityType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{CoinCollectDetailBin, CoinCollectLevelBin};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    detail,
    ..ActivityKind::base(NewActivityType::CoinCollect)
};

/// Where the requester stands, which the seam reads from the scene and its galleries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoinCollectPlace {
    NotInScene,
    /// In a running coin collect gallery.
    Playing,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillChoice {
    pub level_id: u32,
    pub skill_no: u32,
}

/// Official `getChooseSkillNoByLevelId`: `onPreStart` seeds each level's first skill, 0 for none.
pub fn chosen_skill(world: &World, player: Entity, level_id: u32) -> Option<u32> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::CoinCollect)?;
    let detail = read_detail::<CoinCollectDetailBin>(world, player, activity)?;
    let data = &world.resource::<GameData>().0;
    let row = data.activity().coin_collect_levels.get(level_id);

    Some(level_state(&detail, level_id, row).last_choose_skill_no)
}

/// Official `chooseCoinCollectSkill`'s checks before the reply echoes the request.
pub fn check_choose(world: &World, player: Entity, place: CoinCollectPlace) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::CoinCollect)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_none_or(|record| record.content_closed) || place != CoinCollectPlace::Free {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The rest of official `chooseCoinCollectSkill`: an open level's listed skill, sent on a change.
pub fn choose_skill(world: &mut World, player: Entity, choice: SkillChoice) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::CoinCollect)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut detail =
        read_detail::<CoinCollectDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().coin_collect_levels.get(choice.level_id);
    if !level_state(&detail, choice.level_id, row).is_level_open {
        return Err(Retcode::FAIL);
    }
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !row.skill_no_list.contains(&choice.skill_no) {
        return Err(Retcode::FAIL);
    }

    let level = level_mut(&mut detail, row);
    if level.last_choose_skill_no == choice.skill_no {
        return Ok(());
    }
    level.last_choose_skill_no = choice.skill_no;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    Ok(())
}

/// Official `execAction`'s `OPEN_COIN_COLLECT_LEVEL`: a level with a row opens, then the info.
pub(crate) fn open_level(world: &mut World, player: Entity, activity: ActivityId, level_id: u32) {
    let Some(mut detail) = read_detail::<CoinCollectDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().coin_collect_levels.get(level_id) else {
        return debug!("coin collect {activity:?}: no level {level_id} to open");
    };

    level_mut(&mut detail, row).is_level_open = true;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// A record whose open conds were met before their execs were known opens their levels.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<CoinCollectDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().coin_collect_levels;

    let mut changed = false;
    for action in met_actions(world, player, activity) {
        let CondAction::OpenCoinCollectLevel(level_id) = action else {
            continue;
        };
        let Some(row) = rows.get(level_id) else {
            continue;
        };
        let level = level_mut(&mut detail, row);
        changed |= !level.is_level_open;
        level.is_level_open = true;
    }

    if changed {
        write_detail(world, player, activity, &detail);
    }
}

/// A level the record never touched reads as `onPreStart` seeded it.
fn level_state(
    detail: &CoinCollectDetailBin,
    level_id: u32,
    row: Option<&CoinCollectLevelRow>,
) -> CoinCollectLevelBin {
    let saved = detail
        .levels
        .iter()
        .find(|level| level.level_id == level_id);
    saved.cloned().unwrap_or_else(|| seeded(level_id, row))
}

fn level_mut<'a>(
    detail: &'a mut CoinCollectDetailBin,
    row: &CoinCollectLevelRow,
) -> &'a mut CoinCollectLevelBin {
    let at = detail
        .levels
        .partition_point(|level| level.level_id < row.id);
    if detail
        .levels
        .get(at)
        .is_none_or(|level| level.level_id != row.id)
    {
        detail.levels.insert(at, seeded(row.id, Some(row)));
    }

    &mut detail.levels[at]
}

fn seeded(level_id: u32, row: Option<&CoinCollectLevelRow>) -> CoinCollectLevelBin {
    let first = row.and_then(|row| row.skill_no_list.first().copied());
    CoinCollectLevelBin {
        level_id,
        is_level_open: false,
        last_choose_skill_no: first.unwrap_or(0),
        ..CoinCollectLevelBin::default()
    }
}

/// Official `toClient`: every level row with its open state and choice; the bests are not kept.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<CoinCollectDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let levels = data.activity().coin_collect_levels.iter().map(|row| {
        let state = level_state(&saved, row.id, Some(row));
        CoinCollectLevelData {
            level_id: row.id,
            is_level_open: state.is_level_open,
            last_choose_skill_no: state.last_choose_skill_no,
            ..CoinCollectLevelData::default()
        }
    });

    Some(Detail::CoinCollectInfo(CoinCollectDetailInfo {
        level_data_list: levels.collect(),
        ..CoinCollectDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::NewActivityActionType;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn open(harness: &mut Harness, level_id: u32) {
        let player = harness.player;
        open_level(
            &mut harness.world,
            player,
            ActivityId(COIN_COLLECT),
            level_id,
        );
    }

    fn choose(harness: &mut Harness, level_id: u32, skill_no: u32) -> Result<(), Retcode> {
        let player = harness.player;
        let choice = SkillChoice { level_id, skill_no };
        choose_skill(&mut harness.world, player, choice)
    }

    fn infos(harness: &mut Harness) -> usize {
        harness.sent_of::<ActivityInfoNotify>().len()
    }

    /// Each listed level as (id, open, choice).
    fn listed(harness: &Harness) -> Vec<(u32, bool, u32)> {
        let info = activity_info(&harness.world, harness.player, ActivityId(COIN_COLLECT));
        let Some(Detail::CoinCollectInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no coin collect detail");
        };
        let levels = detail.level_data_list.iter();
        levels
            .map(|level| {
                (
                    level.level_id,
                    level.is_level_open,
                    level.last_choose_skill_no,
                )
            })
            .collect()
    }

    #[test]
    fn each_level_chooses_its_first_skill_and_one_without_a_skill_0() {
        let harness = Harness::open(COIN_COLLECT);
        let (world, player) = (&harness.world, harness.player);

        assert_eq!(chosen_skill(world, player, 1), Some(3));
        assert_eq!(chosen_skill(world, player, 2), Some(0));
        assert_eq!(chosen_skill(world, player, 7), Some(0));
    }

    #[test]
    fn a_player_without_the_opening_activity_chooses_nothing() {
        let harness = Harness::new();

        assert_eq!(chosen_skill(&harness.world, harness.player, 1), None);
    }

    #[test]
    fn the_open_exec_opens_a_level_with_a_row_and_sends_the_info() {
        let mut harness = Harness::open(COIN_COLLECT);

        open(&mut harness, 404);
        assert_eq!(infos(&mut harness), 0);
        open(&mut harness, 1);

        assert_eq!(infos(&mut harness), 1);
        assert_eq!(listed(&harness), [(1, true, 3), (2, false, 0)]);
    }

    #[test]
    fn a_listed_skill_of_an_open_level_is_kept_and_sent_once() {
        let mut harness = Harness::open(COIN_COLLECT);
        open(&mut harness, 1);
        harness.sent();

        assert_eq!(choose(&mut harness, 1, 1), Ok(()));
        assert_eq!(infos(&mut harness), 1);
        assert_eq!(choose(&mut harness, 1, 1), Ok(()));
        assert_eq!(infos(&mut harness), 0, "an unchanged choice sends nothing");

        harness.relog();
        assert_eq!(chosen_skill(&harness.world, harness.player, 1), Some(1));
        assert_eq!(listed(&harness)[0], (1, true, 1));
    }

    #[test]
    fn a_closed_level_or_an_unlisted_skill_is_refused() {
        let mut harness = Harness::open(COIN_COLLECT);

        assert_eq!(choose(&mut harness, 1, 1), Err(Retcode::FAIL));
        assert_eq!(choose(&mut harness, 404, 1), Err(Retcode::FAIL));
        open(&mut harness, 1);
        assert_eq!(choose(&mut harness, 1, 2), Err(Retcode::FAIL));
        assert_eq!(chosen_skill(&harness.world, harness.player, 1), Some(3));
    }

    #[test]
    fn the_check_needs_the_opening_activity_its_content_and_a_free_player() {
        let closed = Harness::new();
        let refused = check_choose(&closed.world, closed.player, CoinCollectPlace::Free);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open(COIN_COLLECT);
        let (world, player) = (&harness.world, harness.player);
        assert_eq!(check_choose(world, player, CoinCollectPlace::Free), Ok(()));
        let playing = check_choose(world, player, CoinCollectPlace::Playing);
        let away = check_choose(world, player, CoinCollectPlace::NotInScene);
        assert_eq!((playing, away), (Err(Retcode::FAIL), Err(Retcode::FAIL)));

        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities
            .records
            .get_mut(&ActivityId(COIN_COLLECT))
            .unwrap();
        record.content_closed = true;
        let closed = check_choose(&harness.world, harness.player, CoinCollectPlace::Free);
        assert_eq!(closed, Err(Retcode::FAIL));
    }

    #[test]
    fn a_record_whose_level_open_exec_was_skipped_opens_it_on_login() {
        let mut tables = activity_tables();
        let open_first = cond_exec(NewActivityActionType::OpenCoinCollectLevel, 1, None);
        add_day_one_cond(&mut tables, COIN_COLLECT, 5_112_003, vec![open_first]);
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(COIN_COLLECT, pack);
        let live = listed(&harness);
        let as_skipped_exec = |world: &mut World, player: Entity| {
            let activity = ActivityId(COIN_COLLECT);
            write_detail(world, player, activity, &CoinCollectDetailBin::default());
        };

        harness.relog_with(as_skipped_exec);

        assert_eq!(live, [(1, true, 3), (2, false, 0)]);
        assert_eq!(listed(&harness), live);
    }
}
