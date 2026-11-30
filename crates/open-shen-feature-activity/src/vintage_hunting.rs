//! Official `VintageActivity`'s hunting stages: their opening, the start's checks and quest count.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::VintageHuntingStageData;
use open_shen_resources::{NewActivityType, ResourcePack, VintageHuntingRow};
use open_shen_types::{PointId, Retcode, UnixMillis};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::VintageDetailBin;
use crate::quest_content::update_quest_content;
use crate::record::{read_detail, write_detail};

/// What the world half needs to transfer the player and start the stage's gallery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HuntingStart {
    pub stage_id: u32,
    pub gallery_id: u32,
    /// The transfer point in scene 3, official `getVintageHuntingTransferPosAndRot`.
    pub point_id: PointId,
}

/// Official `execAction`'s `OPEN_VINTAGE_HUNTING_STAGE`: each `openHuntingStage`, then the info.
pub(crate) fn open_stages(world: &mut World, player: Entity, activity: ActivityId, stages: &[u32]) {
    let data = world.resource::<GameData>().0.clone();
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return;
    };
    for &stage_id in stages {
        if !data.activity().vintage_hunts.contains(stage_id) {
            debug!("vintage {activity:?}: no hunting stage {stage_id}, the open exec stops");
            write_detail(world, player, activity, &detail);
            return;
        }
        let open = &mut detail.open_hunting_stages;
        if let Err(at) = open.binary_search(&stage_id) {
            open.insert(at, stage_id);
        }
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onVintageHuntingStartGalleryReq`'s activity checks; the scene ones are the caller's.
pub fn start_hunting(
    world: &World,
    player: Entity,
    stage_id: u32,
) -> Result<HuntingStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Vintage);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let data = &world.resource::<GameData>().0;
    let row = data.activity().vintage_hunts.get(stage_id);
    let row = row.ok_or(Retcode::FAIL)?;
    let open = detail.open_hunting_stages.binary_search(&stage_id).is_ok();
    if detail.is_content_closed || !open {
        return Err(Retcode::FAIL);
    }

    Ok(HuntingStart {
        stage_id,
        gallery_id: row.gallery_id,
        point_id: row.point_id,
    })
}

/// Official `onPostEnterSceneEvent` once its gallery started: the stage's quest trigger counts.
pub fn hunting_gallery_started(world: &mut World, player: Entity, stage_id: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::Vintage) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().vintage_hunts.get(stage_id) else {
        debug!("vintage {activity:?}: no hunting stage {stage_id}, nothing counted");
        return;
    };

    update_quest_content(world, player, activity, row.quest_trigger_id);
}

/// Official `toClient`'s hunting map: every stage row, open from the exec, by stage id.
pub(crate) fn stage_map(
    data: &ResourcePack,
    detail: &VintageDetailBin,
    begin: UnixMillis,
    rules: DailyRules,
) -> BTreeMap<u32, VintageHuntingStageData> {
    let rows = data.activity().vintage_hunts.iter();
    let stage = |row: &VintageHuntingRow| VintageHuntingStageData {
        stage_id: row.id,
        is_open: detail.open_hunting_stages.binary_search(&row.id).is_ok(),
        open_time: begin_secs_by_open_day(row.open_day, begin, rules),
        ..VintageHuntingStageData::default()
    };

    rows.map(|row| (row.id, stage(row))).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn open(harness: &mut Harness, stages: &[u32]) {
        let player = harness.player;
        open_stages(&mut harness.world, player, ActivityId(VINTAGE), stages);
        harness.settle();
    }

    fn opened(harness: &Harness) -> Vec<u32> {
        let detail =
            read_detail::<VintageDetailBin>(&harness.world, harness.player, ActivityId(VINTAGE));
        detail.unwrap_or_default().open_hunting_stages
    }

    #[test]
    fn the_open_exec_opens_each_listed_stage_and_resends_the_info() {
        let mut harness = Harness::open(VINTAGE);

        open(&mut harness, &[HUNTING_LATE_STAGE, HUNTING_STAGE]);
        open(&mut harness, &[HUNTING_STAGE]);

        assert_eq!(opened(&harness), [HUNTING_STAGE, HUNTING_LATE_STAGE]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 2);
    }

    #[test]
    fn the_open_exec_stops_at_a_stage_without_a_row_and_sends_nothing() {
        let mut harness = Harness::open(VINTAGE);

        open(&mut harness, &[HUNTING_STAGE, 404, HUNTING_LATE_STAGE]);

        assert_eq!(opened(&harness), [HUNTING_STAGE]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 0);
    }

    #[test]
    fn start_hunting_names_the_gallery_and_point_of_an_open_stage() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);

        let start = start_hunting(&harness.world, harness.player, HUNTING_STAGE);

        let expected = HuntingStart {
            stage_id: HUNTING_STAGE,
            gallery_id: HUNTING_GALLERY,
            point_id: HUNTING_POINT,
        };
        assert_eq!(start, Ok(expected));
    }

    #[test]
    fn start_hunting_is_refused_closed_or_unopened() {
        let closed = Harness::new();
        let refused = start_hunting(&closed.world, closed.player, HUNTING_STAGE);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);
        let start = |stage_id| start_hunting(&harness.world, harness.player, stage_id);
        assert_eq!(start(HUNTING_LATE_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(404), Err(Retcode::FAIL));
    }

    #[test]
    fn a_started_hunting_gallery_counts_its_quest_trigger_each_time() {
        let mut harness = Harness::open(VINTAGE);
        let player = harness.player;

        hunting_gallery_started(&mut harness.world, player, HUNTING_STAGE);
        hunting_gallery_started(&mut harness.world, player, HUNTING_STAGE);
        hunting_gallery_started(&mut harness.world, player, 404);
        harness.settle();

        let counts = harness.record(VINTAGE).quest_contents;
        assert_eq!(counts, BTreeMap::from([(HUNTING_TRIGGER, 2)]));
        assert_eq!(harness.caught().trigger_updates.len(), 2);
        let mut closed = Harness::new();
        let player = closed.player;
        hunting_gallery_started(&mut closed.world, player, HUNTING_STAGE);
        closed.settle();
        assert!(closed.caught().trigger_updates.is_empty());
    }

    #[test]
    fn the_detail_lists_every_hunting_stage() {
        let mut harness = Harness::open(VINTAGE);
        open(&mut harness, &[HUNTING_STAGE]);

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));

        let Some(Detail::VintageInfo(detail)) = info.unwrap().detail else {
            panic!("no vintage detail");
        };
        let stages: Vec<_> = detail
            .hunting_stage_map
            .values()
            .map(|stage| {
                (
                    stage.stage_id,
                    stage.is_open,
                    stage.is_finish,
                    stage.record_value,
                )
            })
            .collect();
        let expected = [
            (HUNTING_STAGE, true, false, 0),
            (HUNTING_LATE_STAGE, false, false, 0),
        ];
        assert_eq!(stages, expected);
        let map = &detail.hunting_stage_map;
        assert!(map[&HUNTING_STAGE].open_time < map[&HUNTING_LATE_STAGE].open_time);
    }
}
