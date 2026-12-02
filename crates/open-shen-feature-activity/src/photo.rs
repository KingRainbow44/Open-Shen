//! Official `PhotoActivity` without its view and finish requests: positions, their cond, the close.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_quest::intent::GroupUnload;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{PhotoActivityDetailInfo, PhotoPosData};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, PhotoPosRow, TypeName,
};
use open_shen_types::Vec3;
use tracing::debug;

use crate::cond_exec::{self, CondAction};
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{PhotoDetailBin, PhotoPosBin};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_pre_start: lay_out_positions,
    on_settle: close_content,
    on_login: lay_out_held,
    on_daily_refresh: refresh_info,
    content_closed,
    cond: finish_pos_cond,
    detail,
    ..ActivityKind::base(NewActivityType::Photo)
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhotoChange {
    Open,
    Close,
}

/// Official `onPreStart`: the positions whose watchers the row lists stand in for its photo row's.
fn lay_out_positions(world: &mut World, player: Entity, activity: ActivityId) {
    if !opens_positions(world, activity) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.activity().activities.get(activity.0) else {
        return;
    };
    let rows = data.activity().photo.positions.iter();
    let listed = rows.filter(|position| row.watchers.contains(&position.watcher_id));
    let positions: Vec<(u32, PhotoPosBin)> = listed
        .map(|position| (position.id, PhotoPosBin::default()))
        .collect();
    if positions.is_empty() {
        debug!("photo activity {activity:?} lists no position's watcher");
    }

    let saved = PhotoDetailBin {
        positions: positions.into_iter().collect(),
        ..PhotoDetailBin::default()
    };
    write_detail(world, player, activity, &saved);
}

/// Not official: a record opened before positions were saved gets them, and the opens met since.
fn lay_out_held(world: &mut World, player: Entity, activity: ActivityId) {
    let held = read_detail::<PhotoDetailBin>(world, player, activity);
    if held.is_none_or(|saved| !saved.positions.is_empty()) {
        return;
    }

    lay_out_positions(world, player, activity);
    for action in cond_exec::met_actions(world, player, activity) {
        if let CondAction::PhotoPositions(positions, PhotoChange::Open) = action {
            open_positions(world, player, activity, &positions);
        }
    }
}

/// 3.4's photo kind; a later activity whose conds open no position (5350) runs as the base.
fn opens_positions(world: &World, activity: ActivityId) -> bool {
    cond_exec::any_meet(world, activity, opens)
}

fn opens(action: &CondAction) -> bool {
    matches!(action, CondAction::PhotoPositions(_, PhotoChange::Open))
}

/// `OPEN_PHOTO_POS_ID` opens each position, `CLOSE_PHOTO_POS_ID` drops its held bundle.
pub(crate) fn change_positions(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    positions: &[u32],
    change: PhotoChange,
) {
    match change {
        PhotoChange::Open => open_positions(world, player, activity, positions),
        PhotoChange::Close => close_positions(world, player, activity, positions),
    }
}

fn open_positions(world: &mut World, player: Entity, activity: ActivityId, positions: &[u32]) {
    let Some(mut saved) = read_detail::<PhotoDetailBin>(world, player, activity) else {
        return;
    };
    for &position in positions {
        let Some(held) = saved.positions.get_mut(&position) else {
            // Official returns here: the opens before it stay, and no info goes out.
            write_detail(world, player, activity, &saved);
            return debug!("photo position {position} is not the record's, the exec stops there");
        };
        held.is_open = true;
    }

    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `unregisterBundleByPos` for each, its failures skipped; the positions stay open.
fn close_positions(world: &mut World, player: Entity, activity: ActivityId, positions: &[u32]) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().photo.positions;
    let bundles: Vec<u32> = positions
        .iter()
        .filter_map(|&position| rows.get(position).map(|row| row.group_link_id))
        .collect();

    cond_exec::unregister_bundles(world, uid, player, &bundles, GroupUnload::Now);
    send_info(world, player, activity);
}

/// Official `closeContent`, at settle: once, and every bundle of the schedule unloads.
fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    if !opens_positions(world, activity) {
        return;
    }

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let Some(mut saved) = read_detail::<PhotoDetailBin>(world, player, activity) else {
        return;
    };
    if saved.is_content_closed {
        return;
    }

    saved.is_content_closed = true;
    write_detail(world, player, activity, &saved);
    cond_exec::unregister_activity_bundles(world, uid, player, activity, GroupUnload::Now);
}

fn refresh_info(world: &mut World, player: Entity, activity: ActivityId) {
    if opens_positions(world, activity) {
        send_info(world, player, activity);
    }
}

fn content_closed(world: &World, player: Entity, activity: ActivityId) -> bool {
    let saved = read_detail::<PhotoDetailBin>(world, player, activity);
    saved.is_some_and(|saved| saved.is_content_closed)
}

/// Official `checkCondIsMeet`'s `FINISH_PHOTO_POS_ID`: every listed position held and finished.
fn finish_pos_cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let finish_pos = TypeName::Known(NewActivityCondType::FinishPhotoPosId);
    if item.cond_type != finish_pos || !opens_positions(world, activity) {
        return None;
    }

    let saved = read_detail::<PhotoDetailBin>(world, player, activity).unwrap_or_default();
    let finished = |position: u32| {
        saved
            .positions
            .get(&position)
            .is_some_and(|held| held.is_finish)
    };
    let mut positions = item.params.iter().map(|param| param.trim().parse::<u32>());
    Some(!item.params.is_empty() && positions.all(|position| position.is_ok_and(finished)))
}

/// Official `toClient`: each position with its open time and its bundle's hint group as center.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    if !opens_positions(world, activity) {
        return None;
    }

    let saved = read_detail::<PhotoDetailBin>(world, player, activity)?;
    let begin = world.get::<Activities>(player)?.get(activity)?.begin;
    let rules = *world.resource::<DailyRules>();
    let hint_pos = group_bundle::reads(world).hint_pos;
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().photo.positions;

    let mut ids: Vec<u32> = saved.positions.keys().copied().collect();
    ids.sort_unstable();
    let shown = |id: u32| {
        let held = saved.positions.get(&id)?;
        let Some(row) = rows.get(id) else {
            debug!("photo position {id} has no row, left out of the detail");
            return None;
        };
        let open_time = begin_secs_by_open_day(row.open_day, begin, rules);
        Some(position_data(
            row,
            held,
            open_time,
            hint_pos(world, row.group_link_id),
        ))
    };
    let photo_pos_data_list = ids.into_iter().filter_map(shown).collect();

    Some(Detail::PhotoInfo(PhotoActivityDetailInfo {
        photo_pos_data_list,
        is_content_closed: saved.is_content_closed,
        ..PhotoActivityDetailInfo::default()
    }))
}

fn position_data(
    row: &PhotoPosRow,
    held: &PhotoPosBin,
    open_time: u32,
    center: Option<Vec3>,
) -> PhotoPosData {
    PhotoPosData {
        pos_id: row.id,
        is_open: held.is_open,
        is_view: held.is_view,
        open_time,
        center: center.map(to_vector),
        ..PhotoPosData::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, NewActivityActionType, NewActivityRow, ResourcePack,
        Table,
    };

    use super::*;
    use crate::group_bundle::UnregisterActivityBundles;
    use crate::testing::*;

    const PHOTO: u32 = 5108;
    /// Position 15's group link bundle.
    const BUNDLE: u32 = 51_080_101;
    const CENTER: Vec3 = Vec3::new(10.0, 200.0, -30.0);
    /// 5350's shape: its conds register its positions' bundles and open none.
    const LATER: u32 = 5350;

    fn photo_row(activity_id: u32, watchers: Vec<u32>) -> NewActivityRow {
        NewActivityRow {
            activity_id,
            activity_type: TypeName::Known(NewActivityType::Photo),
            watchers,
            ..NewActivityRow::default()
        }
    }

    fn day_cond(
        cond_id: u32,
        day: &str,
        action: NewActivityActionType,
        param: &str,
    ) -> ActivityCondRow {
        ActivityCondRow {
            cond_id,
            items: vec![cond_item(NewActivityCondType::DaysGreatEqual, &[day])],
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(action),
                param: param.split(',').map(str::to_owned).collect(),
            }],
            ..ActivityCondRow::default()
        }
    }

    fn pack() -> ResourcePack {
        pack_opening_on("7")
    }

    /// 5108's day `day` cond opens positions 15 and 16.
    fn pack_opening_on(day: &str) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(photo_row(PHOTO, vec![15_108_001, 15_108_002, 15_108_003]));
        activities.push(photo_row(LATER, vec![15_350_001]));
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let open = NewActivityActionType::OpenPhotoPosId;
        add_cond(&mut tables, PHOTO, day_cond(5_108_001, day, open, "15,16"));
        let register = NewActivityActionType::RegisterGroupBundle;
        add_cond(
            &mut tables,
            LATER,
            day_cond(5_350_013, "1", register, "53500101"),
        );
        let position = |id, group_link_id, open_day, watcher_id| PhotoPosRow {
            id,
            group_link_id,
            open_day,
            watcher_id,
        };
        let positions = vec![
            position(1, 50_680_101, 1, 15_068_001),
            position(15, BUNDLE, 1, 15_108_001),
            position(16, 51_080_102, 2, 15_108_002),
            position(17, 51_080_103, 2, 15_108_003),
            position(81, 53_500_101, 1, 15_350_001),
        ];
        tables.photo.positions = Table::from_rows("photo positions", positions).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn open_photo() -> Harness {
        let mut harness = Harness::open_in(PHOTO, pack());
        harness
            .world
            .resource_mut::<Caught>()
            .hint_places
            .insert(BUNDLE, CENTER);
        harness
    }

    fn positions(harness: &Harness) -> Vec<PhotoPosData> {
        let Some(Detail::PhotoInfo(info)) =
            detail(&harness.world, harness.player, ActivityId(PHOTO))
        else {
            panic!("no photo detail");
        };
        info.photo_pos_data_list
    }

    fn change(harness: &mut Harness, positions: &[u32], change: PhotoChange) {
        let player = harness.player;
        change_positions(
            &mut harness.world,
            player,
            ActivityId(PHOTO),
            positions,
            change,
        );
        harness.settle();
    }

    fn finish(harness: &mut Harness, positions: &[u32]) {
        let player = harness.player;
        let activity = ActivityId(PHOTO);
        let mut detail = read_detail::<PhotoDetailBin>(&harness.world, player, activity).unwrap();
        for position in positions {
            detail.positions.get_mut(position).unwrap().is_finish = true;
        }
        write_detail(&mut harness.world, player, activity, &detail);
    }

    fn holds(harness: &Harness, params: &[&str]) -> Option<bool> {
        let item = cond_item(NewActivityCondType::FinishPhotoPosId, params);
        finish_pos_cond(&harness.world, harness.player, ActivityId(PHOTO), &item)
    }

    #[test]
    fn a_new_record_holds_the_closed_positions_whose_watchers_its_row_lists() {
        let harness = open_photo();

        let rules = *harness.world.resource::<DailyRules>();
        let open_time = |open_day| begin_secs_by_open_day(open_day, BEGIN, rules);
        let shown = |data: &PhotoPosData| (data.pos_id, data.is_open, data.open_time);
        let listed: Vec<_> = positions(&harness).iter().map(shown).collect();
        assert_eq!(
            listed,
            [
                (15, false, open_time(1)),
                (16, false, open_time(2)),
                (17, false, open_time(2))
            ]
        );
        assert_eq!(positions(&harness)[0].center, Some(to_vector(CENTER)));
        assert_eq!(positions(&harness)[1].center, None);
    }

    #[test]
    fn the_open_exec_opens_its_positions_and_resends_the_info() {
        let mut harness = open_photo();

        change(&mut harness, &[15, 16], PhotoChange::Open);

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        let open: Vec<bool> = positions(&harness)
            .iter()
            .map(|data| data.is_open)
            .collect();
        assert_eq!(open, [true, true, false]);
    }

    #[test]
    fn an_unheld_position_stops_the_open_exec_without_an_info() {
        let mut harness = open_photo();

        change(&mut harness, &[15, 1, 16], PhotoChange::Open);

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        let open: Vec<bool> = positions(&harness)
            .iter()
            .map(|data| data.is_open)
            .collect();
        assert_eq!(open, [true, false, false]);
    }

    #[test]
    fn the_close_exec_unloads_the_held_bundles_of_its_positions() {
        let mut harness = open_photo();
        harness.world.resource_mut::<Caught>().held = BTreeSet::from([BUNDLE]);
        change(&mut harness, &[15, 16], PhotoChange::Open);
        harness.sent();

        change(&mut harness, &[15, 16], PhotoChange::Close);

        let dropped = harness.caught().unregistered_bundles.iter();
        let dropped: Vec<_> = dropped
            .map(|intent| (intent.bundle_id, intent.force))
            .collect();
        assert_eq!(dropped, [(BUNDLE, true)]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert!(positions(&harness)[0].is_open);
    }

    #[test]
    fn the_finish_cond_needs_every_listed_position_held_and_finished() {
        let mut harness = open_photo();
        finish(&mut harness, &[15]);
        let one_of_two = holds(&harness, &["15", "16"]);
        finish(&mut harness, &[16]);

        assert_eq!(one_of_two, Some(false));
        assert_eq!(holds(&harness, &["15", "16"]), Some(true));
        assert_eq!(holds(&harness, &["15", "1"]), Some(false));
        assert_eq!(holds(&harness, &[]), Some(false));
    }

    #[test]
    fn the_settle_closes_the_content_once_and_unloads_the_schedules_bundles() {
        let mut harness = open_photo();
        let player = harness.player;

        close_content(&mut harness.world, player, ActivityId(PHOTO));
        close_content(&mut harness.world, player, ActivityId(PHOTO));
        harness.settle();

        let expected = UnregisterActivityBundles {
            uid: UID,
            activity_id: PHOTO,
            schedule_id: 1,
            force: true,
        };
        assert_eq!(harness.caught().activity_bundle_drops, [expected]);
        assert!(content_closed(&harness.world, player, ActivityId(PHOTO)));
    }

    #[test]
    fn a_photo_activity_whose_conds_open_no_position_runs_as_the_base() {
        let mut harness = Harness::open_in(LATER, pack());
        let (player, activity) = (harness.player, ActivityId(LATER));

        (KIND.on_daily_refresh)(&mut harness.world, player, activity);
        close_content(&mut harness.world, player, activity);
        harness.settle();

        assert!(detail(&harness.world, player, activity).is_none());
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert!(harness.caught().activity_bundle_drops.is_empty());
        assert!(!content_closed(&harness.world, player, activity));
    }

    #[test]
    fn a_record_held_from_before_its_layout_gets_its_positions_and_met_opens_at_login() {
        let mut harness = Harness::open_in(PHOTO, pack_opening_on("1"));
        harness.clear_detail(PHOTO);

        harness.relog();

        let shown = |data: &PhotoPosData| (data.pos_id, data.is_open);
        let listed: Vec<_> = positions(&harness).iter().map(shown).collect();
        assert_eq!(listed, [(15, true), (16, true), (17, false)]);
    }
}
