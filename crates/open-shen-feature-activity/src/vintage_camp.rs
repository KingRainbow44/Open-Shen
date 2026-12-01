//! Official `VintageActivity`'s camp challenges, cut to their group link bundles.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    VintageCampChallengeLevelData, VintageCampChallengeStageData,
    VintageCampGroupBundleRegisterNotify,
};
use open_shen_resources::{ResourcePack, VintageCampRow, WatcherTriggerType};
use open_shen_types::UnixMillis;
use tracing::debug;

use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::VintageDetailBin;
use crate::record::{read_detail, write_detail};
use crate::vintage::{day_index, insert_sorted};

/// A stage's `openOrder` 1 camp, the one its opening registers.
const FIRST_LEVEL: u32 = 1;

/// Official opens a stage and its first camp by server-only execs (079); here on its `openDay`.
pub(crate) fn open_due_camps(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return false;
    };
    if detail.is_content_closed {
        return false;
    }

    let day = day_index(world, player, activity);
    let data = world.resource::<GameData>().0.clone();
    let due = data.activity().vintage_camps.iter().filter(|camp| {
        let stage = camp.open_stage_id;
        let open = detail.open_camp_stages.contains(&stage);
        camp.open_order == FIRST_LEVEL && day > 0 && stage_open_day(&data, stage) <= day && !open
    });
    let opened: Vec<&VintageCampRow> = due.collect();
    if opened.is_empty() {
        return false;
    }

    for camp in &opened {
        insert_sorted(&mut detail.open_camp_stages, camp.open_stage_id);
        insert_sorted(&mut detail.open_camps, camp.id);
    }
    write_detail(world, player, activity, &detail);
    for camp in opened {
        group_bundle::register(world, player, activity, camp.group_bundle_id);
    }

    true
}

/// Official `onGroupBundleFinishEvent`: camps finish in turn, each opening the next of its stage.
pub(crate) fn on_bundle_finished(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    bundle_id: u32,
) {
    let data = world.resource::<GameData>().0.clone();
    let mut camps = data.activity().vintage_camps.iter();
    let Some(camp) = camps.find(|camp| camp.group_bundle_id == bundle_id) else {
        return;
    };
    let Some(mut detail) = read_detail::<VintageDetailBin>(world, player, activity) else {
        return;
    };

    let stage = camp.open_stage_id;
    let open = detail.open_camp_stages.contains(&stage) && detail.open_camps.contains(&camp.id);
    if !open || camp.open_order > highest_finished(&data, &detail, stage) + 1 {
        debug!(
            "vintage {activity:?}: camp {} finished out of turn, ignored",
            camp.id
        );
        return;
    }

    insert_sorted(&mut detail.finished_camps, camp.id);
    let next = camp_at(&data, stage, camp.open_order + 1);
    if let Some(next) = next {
        insert_sorted(&mut detail.open_camps, next.id);
    }
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::VintageFinishCamp;
    watcher::report_with(world, player, kind, &camp.id, finish_camp_step);

    // Official's stage finish notify, for a camp with no next, has no base command id.
    if let Some(next) = next
        && group_bundle::register(world, player, activity, next.group_bundle_id)
    {
        let told = VintageCampGroupBundleRegisterNotify {
            group_bundle_id: next.group_bundle_id,
            ..VintageCampGroupBundleRegisterNotify::default()
        };
        crate::send_to(world, player, told);
    }

    send_info(world, player, activity);
}

/// Official `VintageFinishCampWatcher`: `param[0]` the camp row id.
fn finish_camp_step(config: &WatcherConfig, camp_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*camp_id)).then_some(Step::Add(1))
}

/// Official `VintageCampChallengeStageData::toClient` of every stage of the rows.
pub(crate) fn stage_map(
    data: &ResourcePack,
    detail: &VintageDetailBin,
    begin: UnixMillis,
    rules: DailyRules,
) -> BTreeMap<u32, VintageCampChallengeStageData> {
    let mut stages: BTreeMap<u32, VintageCampChallengeStageData> = BTreeMap::new();
    for camp in data.activity().vintage_camps.iter() {
        let stage_id = camp.open_stage_id;
        let stage = stages
            .entry(stage_id)
            .or_insert_with(|| VintageCampChallengeStageData {
                stage_id,
                is_open: detail.open_camp_stages.contains(&stage_id),
                max_finished_level: highest_finished(data, detail, stage_id),
                open_time: begin_secs_by_open_day(stage_open_day(data, stage_id), begin, rules),
                ..VintageCampChallengeStageData::default()
            });
        let level = VintageCampChallengeLevelData {
            level_id: camp.id,
            stage_id,
            is_open: detail.open_camps.contains(&camp.id),
            is_finish: detail.finished_camps.contains(&camp.id),
            ..VintageCampChallengeLevelData::default()
        };
        stage.camp_level_map.insert(camp.open_order, level);
    }

    for stage in stages.values_mut() {
        stage.is_finish = stage.camp_level_map.values().all(|level| level.is_finish);
    }

    stages
}

fn stage_camps(data: &ResourcePack, stage: u32) -> impl Iterator<Item = &VintageCampRow> {
    let camps = data.activity().vintage_camps.iter();
    camps.filter(move |camp| camp.open_stage_id == stage)
}

/// Every 7.2 stage's camps share one `openDay`; 1 for a stage without rows.
fn stage_open_day(data: &ResourcePack, stage: u32) -> u32 {
    let days = stage_camps(data, stage).map(|camp| camp.open_day);
    days.min().unwrap_or(1)
}

fn camp_at(data: &ResourcePack, stage: u32, order: u32) -> Option<&VintageCampRow> {
    stage_camps(data, stage).find(|camp| camp.open_order == order)
}

/// The stage's `max_finished_level`: its highest finished `openOrder`, 0 before the first.
fn highest_finished(data: &ResourcePack, detail: &VintageDetailBin, stage: u32) -> u32 {
    let camps = stage_camps(data, stage);
    let finished = camps.filter(|camp| detail.finished_camps.contains(&camp.id));
    finished.map(|camp| camp.open_order).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_proto::game::{ActivityInfoNotify, VintageCampGroupBundleRegisterNotify};

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn state(harness: &Harness) -> VintageDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(VINTAGE)).unwrap()
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn info_sent(harness: &mut Harness) -> bool {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent = infos
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref());
        sent.map(|info| info.activity_id).any(|id| id == VINTAGE)
    }

    #[test]
    fn a_camp_stage_opens_on_its_open_day_with_its_first_camp_registered() {
        let mut harness = Harness::open(VINTAGE);
        let [first, _, late] = VINTAGE_CAMP_BUNDLES;

        assert_eq!(state(&harness).open_camp_stages, [1]);
        assert_eq!(state(&harness).open_camps, [1]);
        assert_eq!(harness.registered_bundles(), [first]);

        day(&mut harness, 3);
        assert_eq!(state(&harness).open_camp_stages, [1, 2]);
        assert_eq!(state(&harness).open_camps, [1, 3]);
        assert_eq!(harness.registered_bundles(), [first, late]);
        assert!(info_sent(&mut harness));
    }

    #[test]
    fn finishing_a_camp_opens_and_registers_the_next_one() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second, _] = VINTAGE_CAMP_BUNDLES;

        harness.finish_bundle(VINTAGE, first);

        assert_eq!(state(&harness).finished_camps, [1]);
        assert_eq!(state(&harness).open_camps, [1, 2]);
        assert_eq!(harness.registered_bundles(), [first, second]);
        assert!(info_sent(&mut harness));
    }

    #[test]
    fn a_registered_next_camp_is_told_to_the_client_once() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second, _] = VINTAGE_CAMP_BUNDLES;
        let told = |harness: &mut Harness| {
            let sent = harness.sent_of::<VintageCampGroupBundleRegisterNotify>();
            sent.iter()
                .map(|notify| notify.group_bundle_id)
                .collect::<Vec<_>>()
        };

        harness.finish_bundle(VINTAGE, first);
        assert_eq!(told(&mut harness), [second]);
        harness.finish_bundle(VINTAGE, first);
        assert!(told(&mut harness).is_empty());
        harness.finish_bundle(VINTAGE, second);

        assert!(told(&mut harness).is_empty());
    }

    #[test]
    fn a_finished_camp_moves_its_finish_camp_watcher() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second, _] = VINTAGE_CAMP_BUNDLES;
        let cur = |harness: &Harness| harness.watcher_cur(VINTAGE_CAMP_WATCHER);

        harness.finish_bundle(VINTAGE, second);
        harness.finish_bundle(VINTAGE, first);
        assert_eq!(cur(&harness), 0);
        harness.finish_bundle(VINTAGE, second);
        assert_eq!(cur(&harness), 1);
        harness.finish_bundle(VINTAGE, second);

        assert_eq!(cur(&harness), 2);
    }

    #[test]
    fn a_camp_out_of_turn_or_of_a_closed_stage_is_ignored() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second, late] = VINTAGE_CAMP_BUNDLES;

        harness.finish_bundle(VINTAGE, second);
        harness.finish_bundle(VINTAGE, late);
        harness.finish_bundle(VINTAGE, NO_CAMP_BUNDLE);

        assert!(state(&harness).finished_camps.is_empty());
        assert_eq!(harness.registered_bundles(), [first]);
        assert!(!info_sent(&mut harness));
    }

    #[test]
    fn a_finished_camp_finishing_again_is_taken() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second, _] = VINTAGE_CAMP_BUNDLES;
        harness.finish_bundle(VINTAGE, first);
        harness.sent();

        harness.finish_bundle(VINTAGE, first);

        assert_eq!(state(&harness).finished_camps, [1]);
        assert_eq!(harness.registered_bundles(), [first, second]);
        assert!(info_sent(&mut harness));
    }

    #[test]
    fn the_detail_lists_every_camp_stage_and_level() {
        let mut harness = Harness::open(VINTAGE);
        harness.finish_bundle(VINTAGE, VINTAGE_CAMP_BUNDLES[0]);
        harness.finish_bundle(VINTAGE, VINTAGE_CAMP_BUNDLES[1]);

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));
        let Some(Detail::VintageInfo(detail)) = info.unwrap().detail else {
            panic!("no vintage detail");
        };

        let begin = u32::try_from(BEGIN.as_secs()).unwrap();
        let first = &detail.camp_stage_map[&1];
        let first_state = (first.stage_id, first.is_open, first.is_finish);
        assert_eq!(first_state, (1, true, true));
        assert_eq!((first.max_finished_level, first.open_time), (2, begin));
        let level = &first.camp_level_map[&2];
        let level_state = (
            level.level_id,
            level.stage_id,
            level.is_open,
            level.is_finish,
        );
        assert_eq!(level_state, (2, 1, true, true));
        let late = &detail.camp_stage_map[&2];
        let late_state = (late.stage_id, late.is_open, late.is_finish);
        assert_eq!(late_state, (2, false, false));
        assert_eq!(
            (late.max_finished_level, late.open_time),
            (0, begin + 2 * 86_400)
        );
        assert_eq!(late.camp_level_map[&1].level_id, 3);
        assert!(!late.camp_level_map[&1].is_open);
    }
}
