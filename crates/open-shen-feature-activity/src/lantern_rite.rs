//! Official `LanternRiteActivity`'s Lua-use value and its salvage stages' group link bundles.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::salvage_challenge_info::ChallengeDetail;
use open_shen_proto::game::{
    LanternProjectionInfo, LanternRiteActivityDetailInfo, LanternRiteFireworksInfo,
    SalvageBundleChallengeInfo, SalvageChallengeInfo, SalvageScoreChallengeInfo, SalvageStageInfo,
};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, ResourcePack, SalvageChallengeRow,
    SalvagePlayType, SalvageStageRow, TypeName,
};
use tracing::debug;

use crate::cond::{eval_group, with_ctx};
use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::LanternRiteDetailBin;
use crate::record::{Activities, read_detail, write_detail};
use crate::vintage::insert_sorted;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_settle: forget,
    on_login,
    on_daily_refresh: open_and_send,
    on_conds_rechecked: open_and_send,
    on_group_bundle_finished: on_bundle_finished,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::SeaLamp24)
};

const CHALLENGE_TYPES: [SalvagePlayType; 3] = [
    SalvagePlayType::Carriage,
    SalvagePlayType::Escort,
    SalvagePlayType::Boss,
];

/// Official `lua_use_val_`: never saved, so a relog reads 0 as official's fresh activity does.
#[derive(Component, Clone, Debug, Default)]
pub struct LuaUseValues(BTreeMap<ActivityId, u32>);

/// Official `findOpenningActivity<LanternRiteActivity>`.
pub fn opening_lantern_rite(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::SeaLamp24).map(|(activity, _)| activity)
}

pub fn lua_use_value(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let values = world.get::<LuaUseValues>(player);
    values
        .and_then(|values| values.0.get(&activity).copied())
        .unwrap_or(0)
}

pub fn set_lua_use_value(world: &mut World, player: Entity, activity: ActivityId, value: u32) {
    let Ok(mut entity) = world.get_entity_mut(player) else {
        return;
    };
    let mut values = entity.entry::<LuaUseValues>().or_default();
    values.get_mut().0.insert(activity, value);
}

fn forget(world: &mut World, player: Entity, activity: ActivityId) {
    if let Some(mut values) = world.get_mut::<LuaUseValues>(player) {
        values.0.remove(&activity);
    }
}

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    forget(world, player, activity);
    open_due_stages(world, player, activity);
}

fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    open_due_stages(world, player, activity);
}

fn open_and_send(world: &mut World, player: Entity, activity: ActivityId) {
    if open_due_stages(world, player, activity) {
        send_info(world, player, activity);
    }
}

/// Official opens a stage by a server-only exec; here once its `unlockCondId` cond holds.
fn open_due_stages(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut detail) = read_detail::<LanternRiteDetailBin>(world, player, activity) else {
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let mut due: Vec<&SalvageStageRow> = Vec::new();
    for stage in data.activity().salvage.stages.iter() {
        let open = detail.open_salvage_stages.contains(&stage.stage_id);
        if !open && unlock_holds(world, player, activity, &data, stage.unlock_cond_id) {
            due.push(stage);
        }
    }
    if due.is_empty() {
        return false;
    }

    for stage in &due {
        insert_sorted(&mut detail.open_salvage_stages, stage.stage_id);
    }
    write_detail(world, player, activity, &detail);
    for stage in due {
        register_stage(world, player, activity, &data, stage, &detail);
    }

    true
}

/// The cond row evaluated as the base evaluates one; 7.2's cond group never lists it.
fn unlock_holds(
    world: &World,
    player: Entity,
    activity: ActivityId,
    data: &ResourcePack,
    cond_id: u32,
) -> bool {
    let Some(row) = data.activity().conds.get(cond_id) else {
        return false;
    };
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(record) = record else {
        return false;
    };
    let hook = |item: &ActivityCondItem| cond(world, player, activity, item);

    with_ctx(world, player, activity, record, |ctx| {
        eval_group(row, ctx, &hook)
    })
}

/// Official `tryRegisterSalvageStageBundle`: land, sea, then each unlocked challenge's bundle.
fn register_stage(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    data: &ResourcePack,
    stage: &SalvageStageRow,
    detail: &LanternRiteDetailBin,
) {
    let land = stage.land_group_link_list.iter();
    for &bundle in land.chain(&stage.sea_group_link_list) {
        group_bundle::register(world, player, activity, bundle);
    }

    let finished = is_finished(stage, detail);
    for challenge in challenges(data, stage) {
        if is_unlocked(challenge.play_type, finished) {
            group_bundle::register(world, player, activity, challenge.group_link_id);
        }
    }
}

/// Official `onGroupBundleFinishEvent`: a land or sea bundle of an open stage, recorded once.
fn on_bundle_finished(world: &mut World, player: Entity, activity: ActivityId, bundle_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(stage) = data.activity().salvage.bundle_stage(bundle_id) else {
        return;
    };
    let Some(mut detail) = read_detail::<LanternRiteDetailBin>(world, player, activity) else {
        return;
    };
    if !detail.open_salvage_stages.contains(&stage.stage_id) {
        debug!("lantern rite {activity:?}: bundle {bundle_id} of a closed stage, ignored");
        return;
    }
    if detail.finished_salvage_bundles.contains(&bundle_id) {
        debug!("lantern rite {activity:?}: bundle {bundle_id} finished again, ignored");
        return;
    }

    insert_sorted(&mut detail.finished_salvage_bundles, bundle_id);
    write_detail(world, player, activity, &detail);
    if is_finished(stage, &detail) {
        register_stage(world, player, activity, &data, stage, &detail);
        // Opened before the one send below; the recheck after this hook then sends nothing more.
        open_due_stages(world, player, activity);
    }

    send_info(world, player, activity);
}

/// Official `NEW_ACTIVITY_COND_FINISH_SALVAGE_STAGE`: param 0's stage finished.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    if item.cond_type != TypeName::Known(NewActivityCondType::FinishSalvageStage) {
        return None;
    }

    let detail = read_detail::<LanternRiteDetailBin>(world, player, activity).unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let stage_id = item.param(0).and_then(|stage| u32::try_from(stage).ok());
    let stage = stage_id.and_then(|stage| data.activity().salvage.stages.get(stage));

    Some(stage.is_some_and(|stage| is_finished(stage, &detail)))
}

/// Official `updateSalvageChallengeUnlock`'s check, so a stage with neither list reads finished.
fn is_finished(stage: &SalvageStageRow, detail: &LanternRiteDetailBin) -> bool {
    let land = stage.land_group_link_list.iter();
    let mut bundles = land.chain(&stage.sea_group_link_list);
    bundles.all(|bundle| detail.finished_salvage_bundles.contains(bundle))
}

/// Official unlocks a stage's score challenges, carriage and escort, once the stage finishes.
fn is_unlocked(play_type: SalvagePlayType, stage_finished: bool) -> bool {
    let score = matches!(
        play_type,
        SalvagePlayType::Carriage | SalvagePlayType::Escort
    );
    stage_finished || !score
}

/// The stage's challenge rows in official's map order: by play type, list order within one.
fn challenges<'a>(data: &'a ResourcePack, stage: &SalvageStageRow) -> Vec<&'a SalvageChallengeRow> {
    let table = &data.activity().salvage.challenges;
    let mut rows = Vec::new();
    for &id in &stage.salvage_challenge_id_list {
        match table.get(id) {
            Some(row) if CHALLENGE_TYPES.contains(&row.play_type) => rows.push(row),
            _ => debug!("salvage challenge {id}: no carriage, escort or boss row"),
        }
    }
    rows.sort_by_key(|row| row.play_type.code());

    rows
}

/// Official `LanternRiteActivity::toClient`'s salvage half; projection and fireworks go empty.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<LanternRiteDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let stages = data.activity().salvage.stages.iter();
    let stage_info_list = stages.map(|stage| stage_info(&data, &detail, stage));

    Some(Detail::LanternRiteActivityInfo(
        LanternRiteActivityDetailInfo {
            projection_info: Some(LanternProjectionInfo::default()),
            fireworks_info: Some(LanternRiteFireworksInfo::default()),
            stage_info_list: stage_info_list.collect(),
            ..LanternRiteActivityDetailInfo::default()
        },
    ))
}

/// Official `LanternSalvageStage::toClient`: land, sea, then the challenges in map order.
fn stage_info(
    data: &ResourcePack,
    detail: &LanternRiteDetailBin,
    stage: &SalvageStageRow,
) -> SalvageStageInfo {
    let land = bundle_info(SalvagePlayType::Land, &stage.land_group_link_list, detail);
    let sea = bundle_info(SalvagePlayType::Sea, &stage.sea_group_link_list, detail);
    let mut challenge_info_list: Vec<SalvageChallengeInfo> = land.into_iter().chain(sea).collect();
    let finished = is_finished(stage, detail);
    for challenge in challenges(data, stage) {
        challenge_info_list.push(challenge_info(challenge, finished));
    }

    SalvageStageInfo {
        stage_id: stage.stage_id,
        is_open: detail.open_salvage_stages.contains(&stage.stage_id),
        challenge_info_list,
        ..SalvageStageInfo::default()
    }
}

/// Official `SalvageBundleChallenge::toClient`; a stage without the list has no such challenge.
fn bundle_info(
    play_type: SalvagePlayType,
    bundles: &[u32],
    detail: &LanternRiteDetailBin,
) -> Option<SalvageChallengeInfo> {
    if bundles.is_empty() {
        return None;
    }

    let finished = detail.finished_salvage_bundles.iter().copied();
    let bundle_info = SalvageBundleChallengeInfo {
        finished_bundle_list: finished.filter(|id| bundles.contains(id)).collect(),
        ..SalvageBundleChallengeInfo::default()
    };

    Some(SalvageChallengeInfo {
        challenge_type: play_type.code(),
        is_unlock: true,
        challenge_detail: Some(ChallengeDetail::BundleInfo(bundle_info)),
        ..SalvageChallengeInfo::default()
    })
}

/// Official `SalvageScoreChallenge` and `SalvageBossChallenge::toClient`; no gallery sets a score.
fn challenge_info(challenge: &SalvageChallengeRow, stage_finished: bool) -> SalvageChallengeInfo {
    let challenge_detail = if challenge.play_type == SalvagePlayType::Boss {
        ChallengeDetail::BossChallengeId(challenge.id)
    } else {
        ChallengeDetail::ScoreChallengeInfo(SalvageScoreChallengeInfo {
            salvage_challenge_id: challenge.id,
            ..SalvageScoreChallengeInfo::default()
        })
    };
    SalvageChallengeInfo {
        challenge_type: challenge.play_type.code(),
        is_unlock: is_unlocked(challenge.play_type, stage_finished),
        challenge_detail: Some(challenge_detail),
        ..SalvageChallengeInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_quest::state::QuestBook;
    use open_shen_player_quest::vars::set_global_var;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    fn set(harness: &mut Harness, value: u32) {
        let player = harness.player;
        set_lua_use_value(&mut harness.world, player, ActivityId(LANTERN), value);
    }

    fn value(harness: &Harness) -> u32 {
        lua_use_value(&harness.world, harness.player, ActivityId(LANTERN))
    }

    fn state(harness: &Harness) -> LanternRiteDetailBin {
        read_detail(&harness.world, harness.player, ActivityId(LANTERN)).unwrap()
    }

    fn day(harness: &mut Harness, day: u64) {
        harness.advance_to(UnixMillis(BEGIN.0 + (day - 1) * DAY_MS + 3_600_000));
    }

    fn infos_sent(harness: &mut Harness) -> usize {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent = infos
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref());
        sent.filter(|info| info.activity_id == LANTERN).count()
    }

    fn info_sent(harness: &mut Harness) -> bool {
        infos_sent(harness) > 0
    }

    /// Stage 1's unlock cond reads quest global var `VAR_KEY` at 1.
    fn unlock_stage_one(harness: &mut Harness) {
        let player = harness.player;
        let mut entity = harness.world.entity_mut(player);
        entity.insert(QuestBook::default());

        set_global_var(&mut harness.world, player, VAR_KEY, 1);
        harness.settle();
    }

    fn finish(harness: &mut Harness, bundles: &[u32]) {
        for &bundle in bundles {
            harness.finish_bundle(LANTERN, bundle);
        }
    }

    #[test]
    fn the_lua_use_value_reads_zero_until_set_and_is_never_saved() {
        let mut harness = Harness::open(LANTERN);
        let opening = opening_lantern_rite(&harness.world, harness.player);
        assert_eq!(opening, Some(ActivityId(LANTERN)));
        assert_eq!(value(&harness), 0);

        set(&mut harness, 1);
        assert_eq!(value(&harness), 1);

        harness.relog();
        assert_eq!(value(&harness), 0);
    }

    #[test]
    fn a_new_schedule_starts_the_lua_use_value_at_zero() {
        let mut harness = Harness::open(LANTERN);
        set(&mut harness, 1);

        harness.apply_next(vec![month(2, LANTERN)]);

        assert_eq!(value(&harness), 0);
        let banner = Harness::open(BANNER);
        assert_eq!(opening_lantern_rite(&banner.world, banner.player), None);
    }

    #[test]
    fn a_salvage_stage_opens_once_its_unlock_cond_holds_with_its_bundles_registered() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        let [.., boss] = SALVAGE_CHALLENGES;
        assert_eq!(state(&harness).open_salvage_stages, [3]);
        assert_eq!(harness.registered_bundles(), [boss]);

        unlock_stage_one(&mut harness);

        assert_eq!(state(&harness).open_salvage_stages, [1, 3]);
        let registered = [boss, first_land, second_land, SALVAGE_SEA];
        assert_eq!(harness.registered_bundles(), registered);
        assert!(info_sent(&mut harness));
    }

    #[test]
    fn finishing_a_stages_land_and_sea_bundles_registers_its_challenges_and_opens_the_next() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, late_land] = SALVAGE_LAND;
        let [carriage, escort, _] = SALVAGE_CHALLENGES;
        unlock_stage_one(&mut harness);
        day(&mut harness, 3);
        assert_eq!(state(&harness).open_salvage_stages, [1, 3]);

        finish(&mut harness, &[first_land, second_land]);
        assert!(!harness.registered_bundles().contains(&carriage));
        harness.sent();

        finish(&mut harness, &[SALVAGE_SEA]);
        assert_eq!(state(&harness).open_salvage_stages, [1, 2, 3]);
        assert_eq!(infos_sent(&mut harness), 1);
        let registered = harness.registered_bundles();
        assert_eq!(registered[4..], [carriage, late_land]);

        finish(&mut harness, &[late_land]);
        assert_eq!(harness.registered_bundles().last(), Some(&escort));
    }

    #[test]
    fn a_bundle_of_a_closed_stage_or_finished_twice_is_ignored() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, _, late_land] = SALVAGE_LAND;
        unlock_stage_one(&mut harness);
        harness.sent();

        finish(&mut harness, &[late_land]);
        assert!(state(&harness).finished_salvage_bundles.is_empty());
        assert!(!info_sent(&mut harness));

        finish(&mut harness, &[first_land]);
        assert!(info_sent(&mut harness));
        finish(&mut harness, &[first_land]);
        assert_eq!(state(&harness).finished_salvage_bundles, [first_land]);
        assert!(!info_sent(&mut harness));
    }

    #[test]
    fn the_detail_lists_every_salvage_stage_with_its_challenges() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, ..] = SALVAGE_LAND;
        unlock_stage_one(&mut harness);
        finish(&mut harness, &[first_land]);

        let info = activity_info(&harness.world, harness.player, ActivityId(LANTERN));
        let Some(Detail::LanternRiteActivityInfo(detail)) = info.unwrap().detail else {
            panic!("no lantern rite detail");
        };

        let stages = &detail.stage_info_list;
        let opens: Vec<(u32, bool)> = stages.iter().map(|s| (s.stage_id, s.is_open)).collect();
        assert_eq!(opens, [(1, true), (2, false), (3, true)]);
        let shape = |stage: &SalvageStageInfo| -> Vec<(u32, bool)> {
            let list = stage.challenge_info_list.iter();
            list.map(|c| (c.challenge_type, c.is_unlock)).collect()
        };
        assert_eq!(shape(&stages[0]), [(1, true), (2, true), (3, false)]);
        assert_eq!(shape(&stages[1]), [(1, true), (4, false)]);
        assert_eq!(shape(&stages[2]), [(5, true)]);
        let first = &stages[0].challenge_info_list;
        let Some(ChallengeDetail::BundleInfo(land)) = &first[0].challenge_detail else {
            panic!("no land bundle info");
        };
        assert_eq!(land.finished_bundle_list, [first_land]);
        let Some(ChallengeDetail::ScoreChallengeInfo(score)) = &first[2].challenge_detail else {
            panic!("no carriage score info");
        };
        assert_eq!((score.salvage_challenge_id, score.max_score), (1, 0));
        let boss = &stages[2].challenge_info_list[0].challenge_detail;
        assert_eq!(boss, &Some(ChallengeDetail::BossChallengeId(3)));
        assert!(detail.projection_info.is_some() && detail.fireworks_info.is_some());
    }
}
