//! The `GCG_PVE` kind's detail: each challenge's best win, kept by feature-gcg.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{GCGPVEDetailInfo, GCGPVELevelDataInfo};
use open_shen_resources::NewActivityType;

use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::record::Activities;

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::GcgPve)
};

/// The seam's answer; until it installs one no challenge has a best.
#[derive(Resource, Clone, Copy)]
pub struct GcgPveReads {
    /// The best win of each challenge of the schedule.
    pub level_data: fn(&World, Entity, ActivityScheduleId) -> Vec<GCGPVELevelDataInfo>,
}

impl Default for GcgPveReads {
    fn default() -> Self {
        Self {
            level_data: |_, _, _| Vec::new(),
        }
    }
}

/// Resends the opening `GCG_PVE` record, after a win kept a new best.
pub fn best_kept(world: &mut World, player: Entity) {
    if let Some((activity, _)) = opening_of_type(world, player, NewActivityType::GcgPve) {
        send_info(world, player, activity);
    }
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let reads = world
        .get_resource::<GcgPveReads>()
        .copied()
        .unwrap_or_default();
    let level_data_list = (reads.level_data)(world, player, schedule);
    Some(Detail::GcgPveInfo(GCGPVEDetailInfo {
        level_data_list,
        // 7.2 derives "closed" from false; 3.4's PvE switch is open by default.
        is_gcg_pve_mode_open: true,
        ..GCGPVEDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    /// One best per schedule, so a filter on the wrong schedule shows.
    fn by_schedule(_: &World, _: Entity, schedule: ActivityScheduleId) -> Vec<GCGPVELevelDataInfo> {
        let level = GCGPVELevelDataInfo {
            level_id: 1000 + schedule.0,
            max_score: 2300,
            game_id: 60112,
            affix_list: vec![0, 100_121],
            ..GCGPVELevelDataInfo::default()
        };
        vec![level]
    }

    fn pve_detail(harness: &Harness) -> Option<Detail> {
        let info = activity_info(&harness.world, harness.player, ActivityId(GCG_PVE));
        info.and_then(|info| info.detail)
    }

    #[test]
    fn the_detail_lists_the_bests_the_seam_reads_for_the_record_s_schedule() {
        let mut harness = Harness::open(GCG_PVE);
        let reads = GcgPveReads {
            level_data: by_schedule,
        };
        harness.world.insert_resource(reads);

        let level_data_list = by_schedule(&harness.world, harness.player, ActivityScheduleId(1));
        let detail = GCGPVEDetailInfo {
            level_data_list,
            is_gcg_pve_mode_open: true,
            ..GCGPVEDetailInfo::default()
        };
        assert_eq!(pve_detail(&harness), Some(Detail::GcgPveInfo(detail)));
    }

    #[test]
    fn without_the_seam_the_detail_is_sent_open_with_no_level() {
        let harness = Harness::open(GCG_PVE);
        let empty = GCGPVEDetailInfo {
            is_gcg_pve_mode_open: true,
            ..GCGPVEDetailInfo::default()
        };
        assert_eq!(pve_detail(&harness), Some(Detail::GcgPveInfo(empty)));
    }

    #[test]
    fn a_kept_best_resends_the_opening_record_and_nothing_without_one() {
        let mut harness = Harness::open(GCG_PVE);
        let mut closed = Harness::new();

        best_kept(&mut harness.world, harness.player);
        best_kept(&mut closed.world, closed.player);

        let ids: Vec<_> = harness
            .sent_of::<ActivityInfoNotify>()
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref())
            .map(|info| info.activity_id)
            .collect();
        assert_eq!(ids, [GCG_PVE]);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }
}
