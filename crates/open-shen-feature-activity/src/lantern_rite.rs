//! Official `LanternRiteActivity`'s Lua-use value and its salvage stages' group link bundles.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::salvage_challenge_info::ChallengeDetail;
use open_shen_proto::game::{
    LanternProjectionInfo, LanternRiteActivityDetailInfo, LanternRiteDoFireworksReformReq,
    LanternRiteDoFireworksReformRsp, LanternRiteFireworksInfo, SalvageBundleChallengeInfo,
    SalvageChallengeInfo, SalvageScoreChallengeInfo, SalvageStageInfo, UpdateSalvageBundleMarkReq,
    UpdateSalvageBundleMarkRsp,
};
use open_shen_resources::{
    ActivityCondItem, NewActivityActionType, NewActivityCondType, NewActivityType, ResourcePack,
    SalvageChallengeRow, SalvagePlayType, SalvageStageRow, TypeName,
};
use open_shen_types::{Retcode, Uid, Vec3};
use tracing::debug;

use crate::cond::{eval_group, with_ctx};
use crate::dungeon_context::opening_of_type;
use crate::group_bundle::{self, UnregisterGroupBundle};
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
    on_exec,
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

/// Official `doFireworksReform`; with no base start request the reform is always the reset one.
pub(crate) fn on_do_fireworks_reform(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LanternRiteDoFireworksReformReq,
) -> LanternRiteDoFireworksReformRsp {
    let Some(activity) = opening_lantern_rite(world, ctx.player) else {
        return LanternRiteDoFireworksReformRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..LanternRiteDoFireworksReformRsp::default()
        };
    };
    if is_content_closed(world, ctx.player, activity) {
        return LanternRiteDoFireworksReformRsp {
            retcode: Retcode::LANTERN_RITE_FIREWORKS_CONTENT_CLOSED.0,
            ..LanternRiteDoFireworksReformRsp::default()
        };
    }

    let reset_ids = req.stage_id == 0 && req.challenge_id == 0;
    let retcode = match reset_ids {
        true => Retcode::LANTERN_RITE_FIREWORKS_REFORM_SKILL_LOCK,
        false => Retcode::LANTERN_RITE_FIREWORKS_REFORM_PARAM_ERROR,
    };
    debug!(
        "{} cannot reform fireworks with none started: {retcode:?}",
        ctx.uid
    );

    LanternRiteDoFireworksReformRsp {
        stage_id: req.stage_id,
        challenge_id: req.challenge_id,
        retcode: retcode.0,
        ..LanternRiteDoFireworksReformRsp::default()
    }
}

/// Official `clientRequestUpdateSalvageBundleMark`: only a land or sea mark moves.
pub(crate) fn on_update_bundle_mark(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UpdateSalvageBundleMarkReq,
) -> UpdateSalvageBundleMarkRsp {
    let Some(activity) = opening_lantern_rite(world, ctx.player) else {
        return UpdateSalvageBundleMarkRsp {
            retcode: Retcode::ACTIVITY_CLOSE.0,
            ..UpdateSalvageBundleMarkRsp::default()
        };
    };

    let marked = [SalvagePlayType::Land, SalvagePlayType::Sea];
    let play_type = marked
        .into_iter()
        .find(|kind| kind.code() == req.challenge_type);
    let retcode = match play_type {
        _ if is_content_closed(world, ctx.player, activity) => Retcode::ACTIVITY_CLOSE,
        Some(play_type) => {
            track_nearest(world, ctx.player, activity, req.stage_id, &[play_type]);
            Retcode::SUCC
        }
        None => {
            debug!(
                "lantern rite {activity:?}: no mark for challenge type {}",
                req.challenge_type
            );
            Retcode::FAIL
        }
    };

    UpdateSalvageBundleMarkRsp {
        challenge_type: req.challenge_type,
        stage_id: req.stage_id,
        retcode: retcode.0,
        ..UpdateSalvageBundleMarkRsp::default()
    }
}

/// Official marks right after its registers; 069 runs ours from the queue, so this follows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarkOpenedStage {
    uid: Uid,
    activity: ActivityId,
    stage_id: u32,
}

impl Intent for MarkOpenedStage {}

pub(crate) fn mark_opened_stage(world: &mut World, intent: MarkOpenedStage) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let marked = [SalvagePlayType::Land, SalvagePlayType::Sea];
    track_nearest(world, player, intent.activity, intent.stage_id, &marked);
}

/// Official `updateSalveBundleTrackingMark`: each type's nearest held, unfinished bundle.
fn track_nearest(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    stage_id: u32,
    play_types: &[SalvagePlayType],
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(stage) = data.activity().salvage.stages.get(stage_id) else {
        debug!("lantern rite {activity:?}: no salvage stage {stage_id} to mark");
        return;
    };
    let Some(mut detail) = read_detail::<LanternRiteDetailBin>(world, player, activity) else {
        return;
    };
    let open = detail.open_salvage_stages.contains(&stage_id);
    if !open || is_finished(stage, &detail) {
        debug!("lantern rite {activity:?}: stage {stage_id} not open or finished, no mark");
        return;
    }
    let reads = group_bundle::reads(world);
    let Some(from) = (reads.player_pos)(world, player) else {
        debug!("lantern rite {activity:?}: no world to measure the marks from");
        return;
    };

    for &play_type in play_types {
        let bundles = match play_type {
            SalvagePlayType::Land => &stage.land_group_link_list,
            SalvagePlayType::Sea => &stage.sea_group_link_list,
            _ => continue,
        };
        let nearest = nearest_bundle(world, player, activity, bundles, from);
        let code = play_type.code();
        let old = detail.tracking_bundles.get(&code).copied();
        let old = old.filter(|old| bundles.contains(old));
        if let Some(old) = old.filter(|&old| (reads.is_registered)(world, player, old)) {
            group_bundle::show_mark(world, player, old, false);
            detail.tracking_bundles.remove(&code);
        }
        if let Some(bundle) = nearest {
            group_bundle::show_mark(world, player, bundle, true);
            detail.tracking_bundles.insert(code, bundle);
        }
    }
    write_detail(world, player, activity, &detail);
}

/// Official measures on the plane and keeps the first of equally near bundles.
fn nearest_bundle(
    world: &World,
    player: Entity,
    activity: ActivityId,
    bundles: &[u32],
    from: Vec3,
) -> Option<u32> {
    let reads = group_bundle::reads(world);
    let open = |bundle: u32| {
        (reads.is_registered)(world, player, bundle)
            && !(reads.is_finished)(world, player, activity.0, bundle)
    };
    let placed = bundles
        .iter()
        .filter(|&&bundle| open(bundle))
        .filter_map(|&bundle| {
            let Some(pos) = (reads.hint_pos)(world, bundle) else {
                debug!("lantern rite {activity:?}: bundle {bundle} has no hint group place");
                return None;
            };
            Some((bundle, (pos.x - from.x).hypot(pos.z - from.z)))
        });

    placed
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(bundle, _)| bundle)
}

/// Official `clearSalvageBundleMark`: hides each tracked bundle still held.
fn clear_marks(world: &mut World, player: Entity, detail: &mut LanternRiteDetailBin) {
    let reads = group_bundle::reads(world);
    for bundle in std::mem::take(&mut detail.tracking_bundles).into_values() {
        if (reads.is_registered)(world, player, bundle) {
            group_bundle::show_mark(world, player, bundle, false);
        }
    }
}

fn on_exec(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    action: NewActivityActionType,
) -> bool {
    if action != NewActivityActionType::CloseLanternRiteContent {
        return false;
    }
    close_content(world, player, activity);
    true
}

/// Official `closeContent`, once; its vehicle recycle is not built.
fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<LanternRiteDetailBin>(world, player, activity) else {
        return;
    };
    if detail.is_content_closed {
        debug!("lantern rite {activity:?}: the content is already closed");
        return;
    }

    detail.is_content_closed = true;
    write_detail(world, player, activity, &detail);

    unregister_salvage_bundles(world, player);
    send_info(world, player, activity);
}

/// Official `unregisterSalvageGroupBundle`: each stage's held land, sea and challenge bundles.
fn unregister_salvage_bundles(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let is_registered = group_bundle::reads(world).is_registered;

    for stage in data.activity().salvage.stages.iter() {
        let land = stage.land_group_link_list.iter().copied();
        let sea = stage.sea_group_link_list.iter().copied();
        let challenges = challenges(&data, stage).into_iter();
        let links = challenges.map(|row| row.group_link_id);
        for bundle_id in land.chain(sea).chain(links) {
            if is_registered(world, player, bundle_id) {
                let unregister = UnregisterGroupBundle {
                    uid,
                    bundle_id,
                    force: true,
                };
                request(world, unregister);
            }
        }
    }
}

fn is_content_closed(world: &World, player: Entity, activity: ActivityId) -> bool {
    let detail = read_detail::<LanternRiteDetailBin>(world, player, activity);
    detail.is_some_and(|detail| detail.is_content_closed)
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
        if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
            let stage_id = stage.stage_id;
            request(
                world,
                MarkOpenedStage {
                    uid,
                    activity,
                    stage_id,
                },
            );
        }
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
    if detail.is_content_closed {
        debug!("lantern rite {activity:?}: bundle {bundle_id} finished after the close, ignored");
        return;
    }
    if !detail.open_salvage_stages.contains(&stage.stage_id) {
        debug!("lantern rite {activity:?}: bundle {bundle_id} of a closed stage, ignored");
        return;
    }
    if detail.finished_salvage_bundles.contains(&bundle_id) {
        debug!("lantern rite {activity:?}: bundle {bundle_id} finished again, ignored");
        return;
    }

    insert_sorted(&mut detail.finished_salvage_bundles, bundle_id);
    if is_finished(stage, &detail) {
        clear_marks(world, player, &mut detail);
        write_detail(world, player, activity, &detail);
        register_stage(world, player, activity, &data, stage, &detail);
        // Opened before the one send below; the recheck after this hook then sends nothing more.
        open_due_stages(world, player, activity);
    } else {
        write_detail(world, player, activity, &detail);
        let play_type = match stage.land_group_link_list.contains(&bundle_id) {
            true => SalvagePlayType::Land,
            false => SalvagePlayType::Sea,
        };
        track_nearest(world, player, activity, stage.stage_id, &[play_type]);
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
            is_content_closed: detail.is_content_closed,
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

    const NEAR: Vec3 = Vec3::new(10.0, 0.0, 5.0);
    const FAR: Vec3 = Vec3::new(100.0, 0.0, 0.0);

    /// The player stands high above the origin; the marks measure on the plane only.
    fn place(harness: &mut Harness, hints: &[(u32, Vec3)]) {
        let mut caught = harness.world.resource_mut::<Caught>();
        caught.hint_places.extend(hints.iter().copied());
        caught.player_pos = Some(Vec3::new(0.0, 500.0, 0.0));
    }

    fn marks(harness: &Harness) -> Vec<(u32, bool)> {
        let marks = harness.caught().bundle_marks.iter();
        marks.map(|mark| (mark.bundle_id, mark.shown)).collect()
    }

    fn tracking(harness: &Harness) -> Vec<(u32, u32)> {
        let tracking = state(harness).tracking_bundles;
        let mut pairs: Vec<(u32, u32)> = tracking.into_iter().collect();
        pairs.sort_unstable();
        pairs
    }

    fn mark(
        harness: &mut Harness,
        stage_id: u32,
        challenge_type: u32,
    ) -> UpdateSalvageBundleMarkRsp {
        let req = UpdateSalvageBundleMarkReq {
            stage_id,
            challenge_type,
            ..UpdateSalvageBundleMarkReq::default()
        };
        harness.request(req.into())
    }

    fn reform(
        harness: &mut Harness,
        stage_id: u32,
        challenge_id: u32,
    ) -> LanternRiteDoFireworksReformRsp {
        let req = LanternRiteDoFireworksReformReq {
            stage_id,
            challenge_id,
            skill_id: 1,
            factor_id: 1,
            ..LanternRiteDoFireworksReformReq::default()
        };
        harness.request(req.into())
    }

    #[test]
    fn a_reform_with_none_started_is_refused_with_officials_reset_checks() {
        let mut harness = Harness::open(LANTERN);

        let other = reform(&mut harness, 1, 101);
        let reset = reform(&mut harness, 0, 0);

        let answer =
            |rsp: &LanternRiteDoFireworksReformRsp| (rsp.retcode, rsp.stage_id, rsp.challenge_id);
        let param = Retcode::LANTERN_RITE_FIREWORKS_REFORM_PARAM_ERROR.0;
        assert_eq!(answer(&other), (param, 1, 101));
        let skill = Retcode::LANTERN_RITE_FIREWORKS_REFORM_SKILL_LOCK.0;
        assert_eq!(answer(&reset), (skill, 0, 0));
    }

    #[test]
    fn a_reform_without_a_lantern_rite_answers_activity_close() {
        let mut harness = Harness::open(BANNER);

        let rsp = reform(&mut harness, 1, 101);

        assert_eq!(rsp.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!((rsp.stage_id, rsp.challenge_id), (0, 0));
    }

    fn close(harness: &mut Harness) -> bool {
        let (world, player) = (&mut harness.world, harness.player);
        let action = NewActivityActionType::CloseLanternRiteContent;
        let ran = on_exec(world, player, ActivityId(LANTERN), action);
        harness.settle();
        ran
    }

    #[test]
    fn a_reform_with_the_content_closed_answers_content_closed_with_no_echo() {
        let mut harness = Harness::open(LANTERN);
        close(&mut harness);

        let rsp = reform(&mut harness, 1, 101);

        let closed = Retcode::LANTERN_RITE_FIREWORKS_CONTENT_CLOSED.0;
        assert_eq!(
            (rsp.retcode, rsp.stage_id, rsp.challenge_id),
            (closed, 0, 0)
        );
    }

    #[test]
    fn the_close_exec_unregisters_the_held_salvage_bundles_once_and_resends_the_info() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        let [.., boss] = SALVAGE_CHALLENGES;
        unlock_stage_one(&mut harness);
        harness.sent();

        assert!(close(&mut harness));
        let unregistered = harness.unregistered_bundles();
        let mut forced = harness.caught().unregistered_bundles.iter();
        let forced = forced.all(|intent| intent.force);
        let sent = infos_sent(&mut harness);
        close(&mut harness);

        assert_eq!(unregistered, [first_land, second_land, SALVAGE_SEA, boss]);
        assert!(forced);
        assert_eq!(sent, 1);
        assert_eq!(harness.unregistered_bundles().len(), 4);
        assert!(!info_sent(&mut harness));
        assert!(state(&harness).is_content_closed);
        let info = activity_info(&harness.world, harness.player, ActivityId(LANTERN));
        let Some(Detail::LanternRiteActivityInfo(detail)) = info.unwrap().detail else {
            panic!("no lantern rite detail");
        };
        assert!(detail.is_content_closed);
    }

    #[test]
    fn a_closed_content_ignores_a_finished_bundle_and_a_mark_request_moves_nothing() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        place(&mut harness, &[(first_land, NEAR), (second_land, FAR)]);
        unlock_stage_one(&mut harness);
        close(&mut harness);
        let marks_before = marks(&harness);

        harness.finish_bundle(LANTERN, first_land);
        let rsp = mark(&mut harness, 1, 1);

        assert!(state(&harness).finished_salvage_bundles.is_empty());
        let close = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!(
            (rsp.retcode, rsp.stage_id, rsp.challenge_type),
            (close, 1, 1)
        );
        assert_eq!(marks(&harness), marks_before);
    }

    #[test]
    fn an_opened_stage_marks_its_nearest_land_and_sea_bundles_by_plane_distance() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        place(
            &mut harness,
            &[(first_land, NEAR), (second_land, FAR), (SALVAGE_SEA, FAR)],
        );

        unlock_stage_one(&mut harness);

        assert_eq!(marks(&harness), [(first_land, true), (SALVAGE_SEA, true)]);
        assert_eq!(tracking(&harness), [(1, first_land), (2, SALVAGE_SEA)]);
    }

    #[test]
    fn a_finished_marked_bundle_moves_its_mark_and_a_finished_stage_clears_them() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        place(
            &mut harness,
            &[(first_land, NEAR), (second_land, FAR), (SALVAGE_SEA, FAR)],
        );
        unlock_stage_one(&mut harness);

        finish(&mut harness, &[first_land]);
        assert_eq!(marks(&harness)[2..], [(second_land, true)]);
        assert_eq!(tracking(&harness), [(1, second_land), (2, SALVAGE_SEA)]);

        finish(&mut harness, &[second_land, SALVAGE_SEA]);
        assert_eq!(marks(&harness).len(), 3);
        assert!(tracking(&harness).is_empty());
    }

    #[test]
    fn a_mark_request_moves_a_land_or_sea_mark_and_refuses_another_type() {
        let mut harness = Harness::open(LANTERN);
        let [first_land, second_land, _] = SALVAGE_LAND;
        place(&mut harness, &[(first_land, FAR), (second_land, NEAR)]);
        unlock_stage_one(&mut harness);
        assert_eq!(marks(&harness), [(second_land, true)]);
        let moved = [(first_land, NEAR), (second_land, FAR), (SALVAGE_SEA, NEAR)];
        place(&mut harness, &moved);

        let land = mark(&mut harness, 1, 1);
        let carriage = mark(&mut harness, 1, 3);
        let closed_stage = mark(&mut harness, 2, 2);

        let answer =
            |rsp: &UpdateSalvageBundleMarkRsp| (rsp.retcode, rsp.stage_id, rsp.challenge_type);
        assert_eq!(answer(&land), (0, 1, 1));
        assert_eq!(answer(&carriage), (Retcode::FAIL.0, 1, 3));
        assert_eq!(answer(&closed_stage), (0, 2, 2));
        let expected = [
            (second_land, true),
            (second_land, false),
            (first_land, true),
        ];
        assert_eq!(marks(&harness), expected);
        assert_eq!(tracking(&harness), [(1, first_land)]);
    }

    #[test]
    fn a_mark_request_without_a_lantern_rite_answers_activity_close() {
        let mut harness = Harness::open(BANNER);

        let rsp = mark(&mut harness, 1, 1);

        assert_eq!(rsp.retcode, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!((rsp.stage_id, rsp.challenge_type), (0, 0));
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
