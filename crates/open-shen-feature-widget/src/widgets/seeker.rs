//! The treasure compass: what one use looks for, and the marks it puts on the map.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    SeekerDetectorData, SeekerDetectorDataNotify, SeekerDetectorKey, SeekerDetectorMark,
    SeekerDetectorRemoveReq, SeekerDetectorRemoveRsp,
};
use open_shen_resources::{SeekerSearch, WidgetRow};
use open_shen_types::{ConfigId, GroupId, Retcode, SceneId, Vec3};

use crate::cooldown::{self, UseOutcome};
use crate::send_to;
use crate::use_plan::WidgetUsePlan;

/// One area's search at the offering level the player has there.
#[derive(Clone, Debug, PartialEq)]
pub struct CompassSearch {
    pub area: u32,
    /// `WidgetSeekerRow` ids.
    pub seekers: Vec<u32>,
    /// In metres on the plane, `None` for the whole area.
    pub reach: Option<u32>,
    pub most: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompassMark {
    pub seeker: u32,
    pub group: GroupId,
    pub config: ConfigId,
    pub hidden: bool,
    pub pos: Vec3,
}

/// `None` where the compass does not work: another region, or an offering still too low.
pub fn search_in(
    row: &WidgetRow,
    area: u32,
    offering_level: impl Fn(u32) -> u32,
) -> Option<CompassSearch> {
    let reached = row
        .seeker_levels
        .iter()
        .filter(|level| level.area_id == area && offering_level(level.offering_id) >= level.level);
    let best = reached.max_by_key(|level| level.level)?;

    let (reach, most) = match best.search_type {
        SeekerSearch::SingleSearch => (Some(row.seeker_single_reach), 1),
        SeekerSearch::RangeSearch => (Some(row.seeker_range_reach), row.seeker_range_marks),
        SeekerSearch::GlobalSearch => (None, row.seeker_area_marks),
        SeekerSearch::Unknown => return None,
    };

    Some(CompassSearch {
        area,
        seekers: best.seekers.clone(),
        reach,
        most: most as usize,
    })
}

/// The nearest targets first, as many as the search allows.
///
/// `still_there` reads group saves, so only the targets a search gets to are asked.
pub fn nearest<T>(
    from: Vec3,
    search: &CompassSearch,
    found: Vec<(CompassMark, T)>,
    still_there: impl Fn(&CompassMark, &T) -> bool,
) -> Vec<CompassMark> {
    let distance = |mark: &CompassMark| from.xz().distance(mark.pos.xz());
    let in_reach = |mark: &CompassMark| {
        search
            .reach
            .is_none_or(|reach| distance(mark) <= reach as f32)
    };

    let mut near: Vec<_> = found
        .into_iter()
        .filter(|(mark, _)| in_reach(mark))
        .collect();
    near.sort_by(|(lhs, _), (rhs, _)| distance(lhs).total_cmp(&distance(rhs)));

    near.into_iter()
        .filter(|(mark, target)| still_there(mark, target))
        .map(|(mark, _)| mark)
        .take(search.most)
        .collect()
}

/// Sent before the use's reply, which the client answers by looking at the marks it has.
pub fn finish_use(
    world: &mut World,
    player: Entity,
    plan: &WidgetUsePlan,
    scene: SceneId,
    marks: &[CompassMark],
) {
    let data = SeekerDetectorData {
        config_list: marks.iter().map(mark_proto).collect(),
        ..SeekerDetectorData::default()
    };
    let notify = SeekerDetectorDataNotify {
        material_id: plan.material.0,
        scene_id: scene.0,
        seeker_detector_data_list: Some(data),
        ..SeekerDetectorDataNotify::default()
    };
    send_to(world, player, notify);

    let outcome = if marks.is_empty() {
        UseOutcome::Fail
    } else {
        UseOutcome::Success
    };
    cooldown::start_and_notify(world, player, plan.group, outcome);
}

fn mark_proto(mark: &CompassMark) -> SeekerDetectorMark {
    let key = SeekerDetectorKey {
        group_id: mark.group.0,
        config_id: mark.config.0,
        is_chest_hidden: mark.hidden,
        ..SeekerDetectorKey::default()
    };

    SeekerDetectorMark {
        mark_pos: Some(to_vector(mark.pos)),
        key: Some(key),
        widget_seeker_id: mark.seeker,
        ..SeekerDetectorMark::default()
    }
}

/// The client names the marks it is done with and drops each one we list back.
pub(crate) fn on_remove_marks(
    _: &mut World,
    _: &HandlerCtx,
    req: SeekerDetectorRemoveReq,
) -> SeekerDetectorRemoveRsp {
    SeekerDetectorRemoveRsp {
        retcode: Retcode::SUCC.0,
        material_id: req.material_id,
        key_list: req.key_list,
        ..SeekerDetectorRemoveRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::SeekerLevelRow;

    use super::*;

    const AREA: u32 = 70;
    const OFFERING: u32 = 10;

    /// 7.3's Luna Treasure Compass levels for area 70.
    fn compass() -> WidgetRow {
        let level = |level, search_type, seekers: &[u32]| SeekerLevelRow {
            area_id: AREA,
            offering_id: OFFERING,
            level,
            search_type,
            seekers: seekers.to_vec(),
        };

        WidgetRow {
            seeker_levels: vec![
                level(1, SeekerSearch::SingleSearch, &[1, 2, 3]),
                level(3, SeekerSearch::RangeSearch, &[1, 2, 3, 4]),
                level(5, SeekerSearch::GlobalSearch, &[1, 2, 3, 4, 5, 6]),
            ],
            seeker_single_reach: 200,
            seeker_range_reach: 200,
            seeker_range_marks: 10,
            seeker_area_marks: 50,
            ..WidgetRow::default()
        }
    }

    fn mark(config: u32, x: f32) -> CompassMark {
        CompassMark {
            seeker: 2,
            group: GroupId(7),
            config: ConfigId(config),
            hidden: false,
            pos: Vec3::new(x, 500.0, 0.0),
        }
    }

    #[test]
    fn the_offering_level_decides_the_search() {
        let at = |level| search_in(&compass(), AREA, |_| level);

        assert_eq!(at(0), None);
        assert_eq!(at(2).unwrap().most, 1);
        assert_eq!(at(3).unwrap().seekers, [1, 2, 3, 4]);
        let whole_area = at(9).unwrap();
        assert_eq!((whole_area.reach, whole_area.most), (None, 50));
    }

    #[test]
    fn a_compass_finds_nothing_outside_its_region() {
        assert_eq!(search_in(&compass(), 1, |_| 9), None);
    }

    /// The targets in `gone` are no longer there.
    fn marked(level: u32, found: &[(u32, f32)], gone: &[u32]) -> Vec<u32> {
        let search = search_in(&compass(), AREA, |_| level).unwrap();
        let found = found.iter().map(|&(config, x)| (mark(config, x), config));
        let marks = nearest(Vec3::ZERO, &search, found.collect(), |_, config| {
            !gone.contains(config)
        });

        marks.iter().map(|mark| mark.config.0).collect()
    }

    #[test]
    fn a_first_level_use_marks_the_nearest_target_in_reach_only() {
        let found = [(1, 180.0), (2, 90.0), (3, 201.0)];

        assert_eq!(marked(1, &found, &[]), [2]);
        assert_eq!(marked(1, &found, &[2]), [1]);
        assert!(marked(1, &found, &[1, 2]).is_empty());
    }

    #[test]
    fn an_area_search_marks_past_the_reach_nearest_first() {
        assert_eq!(marked(5, &[(1, 3000.0), (2, 90.0)], &[]), [2, 1]);
    }
}
