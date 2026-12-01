//! Official `ChannellerSlabActivity`'s loop dungeons, buffs and tokens; wearing is `slab_buff`.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::{WorldKind, WorldOwner};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, AppliedVirtual};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::{
    ActionReasonType, ChannelerSlabLoopDungeonResultInfo,
    ChannellerSlabLoopDungeonChallengeInfoNotify, ChannellerSlabLoopDungeonSelectConditionReq,
    ChannellerSlabLoopDungeonSelectConditionRsp, ChannellerSlabLoopDungeonTakeFirstPassRewardReq,
    ChannellerSlabLoopDungeonTakeFirstPassRewardRsp, ChannellerSlabLoopDungeonTakeScoreRewardReq,
    ChannellerSlabLoopDungeonTakeScoreRewardRsp,
};
use open_shen_resources::{
    ItemUseOp, NewActivityType, SlabConditionType, SlabTables, WatcherTriggerType, reward,
};
use open_shen_types::{ItemId, ItemLimitType, Retcode};
use tracing::{debug, warn};

use crate::dungeon_context::{ChallengeEnd, DungeonEnd, opening_of_type, start_slab_loop};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::proto::{ChannellerSlabDetailBin, SlabLoopPicksBin};
use crate::record::{read_detail, write_detail};
use crate::slab_buff::{SchemeMode, scheme_buffs};

/// The picks a loop dungeon was entered with, as its context holds them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoopRun<'a> {
    pub(crate) dungeon_index: u32,
    pub(crate) difficulty: u32,
    pub(crate) conditions: &'a [u32],
}

/// Official `getLoopDungeonChallengeScore`; 0 without the difficulty row.
pub(crate) fn loop_score(
    tables: &SlabTables,
    dungeon_index: u32,
    difficulty: u32,
    conditions: &[u32],
) -> u32 {
    let Some(row) = tables.loop_difficulty(dungeon_index, difficulty) else {
        return 0;
    };

    let picks = conditions
        .iter()
        .filter_map(|id| tables.loop_conditions.get(*id));
    // Official sums in f32, which a large enough pick total rounds differently from f64.
    let picked = picks.fold(0.0_f32, |total, pick| total + pick.score as f32);
    let total = row.base_score as f32 + picked;

    (total * row.score_ratio).ceil() as u32
}

/// Official `onSettleLoopDungeonChallenge`: an empty result off the finish challenge.
pub(crate) fn settle_challenge(
    world: &mut World,
    player: Entity,
    run: LoopRun,
    end: ChallengeEnd,
) -> Option<ChannelerSlabLoopDungeonResultInfo> {
    let (activity, schedule) = opening_of_type(world, player, NewActivityType::ChannelerSlab)?;
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let row = slab.loop_difficulty(run.dungeon_index, run.difficulty);
    if row.map(|row| row.finish_challenge_id) != Some(end.index) {
        return Some(ChannelerSlabLoopDungeonResultInfo::default());
    }

    let mut result = ChannelerSlabLoopDungeonResultInfo {
        dungeon_index: run.dungeon_index,
        is_success: end.success,
        ..ChannelerSlabLoopDungeonResultInfo::default()
    };
    if end.success {
        let won = settle_win(world, player, (activity, schedule), run, end);
        result.challenge_score = won.score;
        result.challenge_max_score = won.best;
        result.is_in_time_limit = won.in_time;
    }
    send_info(world, player, activity);

    Some(result)
}

struct LoopWin {
    score: u32,
    best: u32,
    in_time: bool,
}

/// Official's success branch: scores the picks still standing and keeps the dungeon's best.
fn settle_win(
    world: &mut World,
    player: Entity,
    (activity, schedule): (ActivityId, ActivityScheduleId),
    run: LoopRun,
    end: ChallengeEnd,
) -> LoopWin {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let is_limit = |id: &u32| {
        let row = slab.loop_conditions.get(*id);
        row.is_some_and(|row| row.condition_type == SlabConditionType::Limit)
    };
    let in_time = !run.conditions.iter().any(is_limit) || end.in_limit_time > 0;
    let mut kept = run.conditions.to_vec();
    if !in_time {
        kept.retain(|id| slab.loop_conditions.get(*id).is_some() && !is_limit(id));
    }

    let score = loop_score(slab, run.dungeon_index, run.difficulty, &kept);
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.loop_scores.entry(run.dungeon_index).or_default();
    let raised = score > *best;
    if raised {
        *best = score;
    }
    let won = LoopWin {
        score,
        best: *best,
        in_time,
    };
    write_detail(world, player, activity, &saved);

    if raised {
        let total = LoopTotal {
            activity: activity.0,
            schedule: schedule.0,
            total: saved.loop_scores.values().sum(),
        };
        let kind = WatcherTriggerType::ActivityChannellerSlabLoopDungeonTotalScore;
        watcher::report_with(world, player, kind, &total, loop_total_step);
    }

    won
}

/// Official `enterLoopDungeon` after the entry: the difficulty and the dungeon's picks kept.
pub(crate) fn remember_entry(world: &mut World, player: Entity, run: LoopRun) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) else {
        return;
    };
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    saved.last_difficulty = run.difficulty;
    let condition_ids = run.conditions.to_vec();
    let mut held = saved.last_picks.iter_mut();
    match held.find(|picks| picks.dungeon_index == run.dungeon_index) {
        Some(picks) => picks.condition_ids = condition_ids,
        None => saved.last_picks.push(SlabLoopPicksBin {
            dungeon_index: run.dungeon_index,
            condition_ids,
            ..SlabLoopPicksBin::default()
        }),
    }
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
}

/// Official `selectLoopDungeonCondition`: the world hears the picks' score, nothing is kept.
pub(crate) fn on_select_condition(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabLoopDungeonSelectConditionReq,
) -> ChannellerSlabLoopDungeonSelectConditionRsp {
    let selected = select_condition(world, ctx, &req);
    if let Err(retcode) = selected {
        debug!("{} cannot pick slab loop conditions: {retcode:?}", ctx.uid);
    }

    ChannellerSlabLoopDungeonSelectConditionRsp {
        condition_id_list: req.condition_id_list,
        retcode: selected.err().unwrap_or(Retcode::SUCC).0,
        dungeon_index: req.dungeon_index,
        difficulty_id: req.difficulty_id,
        ..ChannellerSlabLoopDungeonSelectConditionRsp::default()
    }
}

fn select_condition(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &ChannellerSlabLoopDungeonSelectConditionReq,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, ctx.player, NewActivityType::ChannelerSlab);
    opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let owner = *world.resource::<WorldOwner>();
    if owner.uid != ctx.uid || owner.kind == WorldKind::Home {
        return Err(Retcode::FAIL);
    }
    let (index, difficulty) = (req.dungeon_index, req.difficulty_id);
    let conditions = req.condition_id_list.clone();
    start_slab_loop(world, ctx.player, index, difficulty, conditions)?;

    let data = world.resource::<GameData>().0.clone();
    let score = loop_score(
        &data.activity().slab,
        index,
        difficulty,
        &req.condition_id_list,
    );
    // Official lists the co-op scheme's buffs whatever the dungeon's mode.
    let notify = ChannellerSlabLoopDungeonChallengeInfoNotify {
        scheme_buff_id_list: scheme_buffs(world, ctx.player, SchemeMode::Mp),
        condition_id_list: req.condition_id_list.clone(),
        dungeon_index: index,
        challenge_score: score,
        difficulty_id: difficulty,
        ..ChannellerSlabLoopDungeonChallengeInfoNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);

    Ok(())
}

/// Official `takeLoopDungeonFirstPassReward`, behind its handler's opening check.
pub(crate) fn on_take_first_pass_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabLoopDungeonTakeFirstPassRewardReq,
) -> ChannellerSlabLoopDungeonTakeFirstPassRewardRsp {
    let taken = take_first_pass_reward(world, ctx.player, req.dungeon_index);
    if let Err(retcode) = taken {
        debug!(
            "{} cannot take a slab first pass reward: {retcode:?}",
            ctx.uid
        );
    }

    ChannellerSlabLoopDungeonTakeFirstPassRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        dungeon_index: req.dungeon_index,
        ..ChannellerSlabLoopDungeonTakeFirstPassRewardRsp::default()
    }
}

fn take_first_pass_reward(
    world: &mut World,
    player: Entity,
    dungeon_index: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let dungeon = data.activity().slab.loop_dungeons.get(dungeon_index);
    let dungeon = dungeon.ok_or(Retcode::FAIL)?;
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    if saved.first_pass_taken.contains(&dungeon_index) {
        return Err(Retcode::CHANNELLER_SLAB_LOOP_DUNGEON_FIRST_PASS_REWARD_HAS_TAKEN);
    }
    if saved
        .loop_scores
        .get(&dungeon_index)
        .is_none_or(|score| *score == 0)
    {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, dungeon.first_pass_reward_id).map_err(|error| {
        warn!("slab loop dungeon {dungeon_index} has no first pass reward: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::CHANNELLER_SLAB_LOOP_DUNGEON_FIRST_PASS_REWARD,
        ItemLimitType::ACTIVITY_CHANNELLER_SLAB,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    let reward_id = dungeon.first_pass_reward_id;
    if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    saved.first_pass_taken.push(dungeon_index);
    saved.first_pass_taken.sort_unstable();
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
    Ok(())
}

/// Official `takeLoopDungeonScoreReward`, behind its handler's opening check.
pub(crate) fn on_take_score_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChannellerSlabLoopDungeonTakeScoreRewardReq,
) -> ChannellerSlabLoopDungeonTakeScoreRewardRsp {
    let taken = take_score_reward(world, ctx.player, req.reward_index);
    if let Err(retcode) = taken {
        debug!("{} cannot take a slab score reward: {retcode:?}", ctx.uid);
    }

    ChannellerSlabLoopDungeonTakeScoreRewardRsp {
        reward_index: req.reward_index,
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        ..ChannellerSlabLoopDungeonTakeScoreRewardRsp::default()
    }
}

/// The loop dungeons' summed bests must reach the reward's grade.
fn take_score_reward(world: &mut World, player: Entity, reward_index: u32) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let Err(at) = saved.taken_score_rewards.binary_search(&reward_index) else {
        return Err(Retcode::CHANNELLER_SLAB_LOOP_DUNGEON_SCORE_REWARD_HAS_TAKEN);
    };
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().slab.loop_rewards.get(reward_index);
    let row = row.ok_or(Retcode::FAIL)?;
    let total = saved
        .loop_scores
        .values()
        .fold(0, |sum: u32, best| sum.saturating_add(*best));
    if total < row.score_grade {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, row.reward_id).map_err(|error| {
        warn!("slab score reward {reward_index} has no reward: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::CHANNELLER_SLAB_LOOP_DUNGEON_SCORE_REWARD,
        ItemLimitType::ACTIVITY_CHANNELLER_SLAB,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    saved.taken_score_rewards.insert(at, reward_index);
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
    Ok(())
}

/// Official `addBuff` from a gained buff material and `addToken` from virtual item 122.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match &event.kind {
        PlayerEventKind::ItemUsed { item, .. } => add_material_buffs(world, event.player, *item),
        PlayerEventKind::ItemsObtained { items, .. } => {
            let token = AppliedVirtual::SlabToken.item_id();
            let tokens = items.iter().filter(|item| item.item_id == token);
            let count = tokens.fold(0, |sum: u32, item| sum.saturating_add(item.count));
            if count > 0 {
                add_tokens(world, event.player, count);
            }
        }
        PlayerEventKind::AvatarObtained { .. } | PlayerEventKind::AvatarLevelUp { .. } => {
            crate::slab_buff::on_avatars_changed(world, event.player);
        }
        _ => {}
    }
}

/// The item is already used, so a bad param only logs, as official.
fn add_material_buffs(world: &mut World, player: Entity, item: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };
    let uses = row.item_use.iter();
    for item_use in uses.filter(|item_use| item_use.use_op == ItemUseOp::AddChannellerSlabBuff) {
        let param = item_use.use_param.first();
        let Some(buff_id) = param.and_then(|param| param.trim().parse::<u32>().ok()) else {
            warn!("item {item} names no slab buff: {param:?}");
            continue;
        };
        add_buff(world, player, buff_id);
    }
}

fn add_buff(world: &mut World, player: Entity, buff_id: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) else {
        debug!("slab buff {buff_id} lost: no channeller slab is open");
        return;
    };
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let Err(at) = saved.buff_ids.binary_search(&buff_id) else {
        debug!("slab buff {buff_id} is already held");
        return;
    };
    saved.buff_ids.insert(at, buff_id);
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
}

/// Official `checkAddVirtualItem` for item 122, run by player-core's `check_grant`.
pub(crate) fn check_tokens(world: &World, player: Entity, count: u32) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let saved = read_detail::<ChannellerSlabDetailBin>(world, player, activity);
    let held = saved.map_or(0, |saved| saved.tokens);
    if held.checked_add(count).is_none() {
        return Err(Retcode::CHANNELLER_SLAB_TOKEN_EXCEED_LIMIT);
    }

    Ok(())
}

/// Official `addToken`; a grant nobody checked drops what `check_tokens` would refuse.
fn add_tokens(world: &mut World, player: Entity, count: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) else {
        debug!("{count} slab tokens lost: no channeller slab is open");
        return;
    };
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let Some(tokens) = saved.tokens.checked_add(count) else {
        warn!("{count} slab tokens refused: {} held", saved.tokens);
        return;
    };
    saved.tokens = tokens;
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
}

/// Official `checkSubToken` for item 122, run by player-core's `check_cost`.
pub(crate) fn check_spend(world: &World, player: Entity, count: u32) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::ChannelerSlab);
    let (activity, _) = opening.ok_or(Retcode::FAIL)?;
    let saved = read_detail::<ChannellerSlabDetailBin>(world, player, activity);
    if saved.map_or(0, |saved| saved.tokens) < count {
        return Err(Retcode::CHANNELLER_SLAB_TOKEN_NOT_ENOUGH);
    }

    Ok(())
}

/// Official `subToken`, run by player-core's `pay` once `check_spend` passed.
pub(crate) fn spend_tokens(world: &mut World, player: Entity, count: u32) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::ChannelerSlab) else {
        warn!("{count} slab tokens paid with no channeller slab open");
        return;
    };
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    saved.tokens = saved.tokens.saturating_sub(count);
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);
}

/// Official `fillActivityCoinInfo`.
pub(crate) fn coins(world: &World, player: Entity, activity: ActivityId) -> BTreeMap<u32, u32> {
    let saved = read_detail::<ChannellerSlabDetailBin>(world, player, activity);
    let tokens = saved.map_or(0, |saved| saved.tokens);

    BTreeMap::from([(AppliedVirtual::SlabToken.item_id().0, tokens)])
}

/// What official's `ChannellerSlabLoopDungeonScoreEvent` carries, with the total it refreshes to.
struct LoopTotal {
    activity: u32,
    schedule: u32,
    total: u32,
}

/// Official `tryCorrectProgress` to the total, once p0 is the activity and p1 its schedule.
fn loop_total_step(config: &WatcherConfig, done: &LoopTotal) -> Option<Step> {
    let params = [config.param(0), config.param(1)];
    let wanted = [Some(done.activity), Some(done.schedule)];
    (params == wanted).then_some(Step::Set(done.total))
}

/// Official `onSettleLoopDungeon`: only a cancelled run's result is filled.
pub(crate) fn settle_dungeon(
    world: &World,
    player: Entity,
    run: LoopRun,
    end: DungeonEnd,
) -> Option<ChannelerSlabLoopDungeonResultInfo> {
    opening_of_type(world, player, NewActivityType::ChannelerSlab)?;
    let mut result = ChannelerSlabLoopDungeonResultInfo::default();
    if end == DungeonEnd::Cancelled {
        result.dungeon_index = run.dungeon_index;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_resources::{SlabLoopDifficultyRow, Table};
    use open_shen_types::{ItemCount, Uid};

    use super::*;
    use crate::testing::*;

    const PICKS: [u32; 2] = [SLAB_LIMIT, SLAB_CONFIG_A];

    fn run(difficulty: u32) -> LoopRun<'static> {
        LoopRun {
            dungeon_index: LOOP_INDEX,
            difficulty,
            conditions: &PICKS,
        }
    }

    fn end(index: u32, success: bool, in_limit_time: i64) -> ChallengeEnd {
        ChallengeEnd {
            index,
            success,
            in_limit_time,
        }
    }

    fn settle(
        harness: &mut Harness,
        difficulty: u32,
        end: ChallengeEnd,
    ) -> Option<ChannelerSlabLoopDungeonResultInfo> {
        let player = harness.player;
        let result = settle_challenge(&mut harness.world, player, run(difficulty), end);
        harness.settle();
        result
    }

    fn scores(result: &ChannelerSlabLoopDungeonResultInfo) -> (u32, bool, u32, u32, bool) {
        (
            result.dungeon_index,
            result.is_success,
            result.challenge_score,
            result.challenge_max_score,
            result.is_in_time_limit,
        )
    }

    fn loop_bests(harness: &mut Harness) -> Vec<Vec<(u32, u32)>> {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let details = infos
            .into_iter()
            .filter_map(|notify| match notify.activity_info?.detail? {
                Detail::ChannelerSlabInfo(detail) => detail.loop_dungeon_stage_info,
                _ => None,
            });
        let best = |stage: open_shen_proto::game::ChannelerSlabLoopDungeonStageInfo| {
            let dungeons = stage.dungeon_info_list.iter();
            dungeons
                .map(|dungeon| (dungeon.dungeon_index, dungeon.score))
                .collect()
        };
        details.map(best).collect()
    }

    #[test]
    fn the_loop_score_is_base_and_picks_times_the_ratio_rounded_up() {
        let pack = test_pack();
        let slab = &pack.activity().slab;
        let score =
            |difficulty, conditions: &[u32]| loop_score(slab, LOOP_INDEX, difficulty, conditions);

        assert_eq!(score(NORMAL, &PICKS), 1238);
        assert_eq!(score(PRIMER, &[404, SLAB_CONFIG_B]), 360);
        assert_eq!(score(PRIMER, &[SLAB_EASED, SLAB_CONFIG_B]), 260);
        assert_eq!(score(HARD, &PICKS), 0);
    }

    #[test]
    fn a_won_loop_challenge_keeps_the_best_and_moves_its_schedules_total_watcher() {
        let mut harness = Harness::open(SLAB);

        let won = settle(&mut harness, NORMAL, end(FINISH_INDEX, true, 1)).unwrap();
        harness.relog();
        let lower = settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1)).unwrap();

        assert_eq!(scores(&won), (LOOP_INDEX, true, 1238, 1238, true));
        assert_eq!(scores(&lower), (LOOP_INDEX, true, 495, 1238, true));
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 1238);
        assert_eq!(harness.watcher_cur(SLAB_OTHER_LOOP_SCORE_WATCHER), 0);
    }

    #[test]
    fn a_win_out_of_time_drops_the_limit_picks() {
        let mut harness = Harness::open(SLAB);

        let won = settle(&mut harness, NORMAL, end(FINISH_INDEX, true, 0)).unwrap();

        assert_eq!(scores(&won), (LOOP_INDEX, true, 863, 863, false));
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 863);
    }

    #[test]
    fn a_loss_resends_the_info_and_scores_nothing() {
        let mut harness = Harness::open(SLAB);

        let lost = settle(&mut harness, NORMAL, end(FINISH_INDEX, false, 1)).unwrap();
        let child = settle(&mut harness, NORMAL, end(202, true, 1)).unwrap();

        assert_eq!(scores(&lost), (LOOP_INDEX, false, 0, 0, false));
        assert_eq!(child, ChannelerSlabLoopDungeonResultInfo::default());
        assert_eq!(loop_bests(&mut harness).len(), 1);
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 0);
        let mut closed = Harness::open(BANNER);
        assert_eq!(
            settle(&mut closed, NORMAL, end(FINISH_INDEX, true, 1)),
            None
        );
    }

    #[test]
    fn the_detail_shows_each_loop_dungeons_best() {
        let mut harness = Harness::open(SLAB);

        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));

        let bests = loop_bests(&mut harness);
        assert_eq!(
            bests.last().unwrap(),
            &[(LOOP_INDEX, 495), (LATE_LOOP_INDEX, 0)]
        );
    }

    #[test]
    fn a_cancelled_loop_run_names_its_dungeon() {
        let harness = Harness::open(SLAB);
        let player = harness.player;

        let cancelled = settle_dungeon(&harness.world, player, run(NORMAL), DungeonEnd::Cancelled);
        let settled = settle_dungeon(&harness.world, player, run(NORMAL), DungeonEnd::Settled);

        assert_eq!(
            scores(&cancelled.unwrap()),
            (LOOP_INDEX, false, 0, 0, false)
        );
        assert_eq!(settled, Some(ChannelerSlabLoopDungeonResultInfo::default()));
    }

    fn saved(harness: &Harness) -> ChannellerSlabDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(SLAB));
        detail.unwrap_or_default()
    }

    fn select(
        harness: &mut Harness,
        difficulty_id: u32,
        condition_id_list: &[u32],
    ) -> ChannellerSlabLoopDungeonSelectConditionRsp {
        let req = ChannellerSlabLoopDungeonSelectConditionReq {
            dungeon_index: LOOP_INDEX,
            difficulty_id,
            condition_id_list: condition_id_list.to_vec(),
            ..ChannellerSlabLoopDungeonSelectConditionReq::default()
        };
        harness.request(req.into())
    }

    fn take_first_pass(harness: &mut Harness, dungeon_index: u32) -> i32 {
        let req = ChannellerSlabLoopDungeonTakeFirstPassRewardReq {
            dungeon_index,
            ..ChannellerSlabLoopDungeonTakeFirstPassRewardReq::default()
        };
        let rsp: ChannellerSlabLoopDungeonTakeFirstPassRewardRsp = harness.request(req.into());
        assert_eq!(rsp.dungeon_index, dungeon_index);
        rsp.retcode
    }

    fn take_score(harness: &mut Harness, reward_index: u32) -> i32 {
        let req = ChannellerSlabLoopDungeonTakeScoreRewardReq {
            reward_index,
            ..ChannellerSlabLoopDungeonTakeScoreRewardReq::default()
        };
        let rsp: ChannellerSlabLoopDungeonTakeScoreRewardRsp = harness.request(req.into());
        assert_eq!(rsp.reward_index, reward_index);
        rsp.retcode
    }

    fn gain(harness: &mut Harness, item: ItemId, count: u32) {
        let items = [ItemCount { item, count }];
        let reason = ActionReason::new(ActionReasonType::GM);
        let player = harness.player;
        item::grant(&mut harness.world, player, &items, reason);
        harness.settle();
    }

    #[test]
    fn an_entry_keeps_the_difficulty_and_the_dungeons_picks() {
        let mut harness = Harness::open(SLAB);
        let player = harness.player;

        remember_entry(&mut harness.world, player, run(NORMAL));
        harness.settle();
        let late = LoopRun {
            dungeon_index: LATE_LOOP_INDEX,
            difficulty: PRIMER,
            conditions: &[SLAB_CONFIG_B],
        };
        remember_entry(&mut harness.world, player, late);
        harness.settle();

        let picks = |dungeon_index, condition_ids: &[u32]| SlabLoopPicksBin {
            dungeon_index,
            condition_ids: condition_ids.to_vec(),
            ..SlabLoopPicksBin::default()
        };
        let detail = saved(&harness);
        assert_eq!(detail.last_difficulty, PRIMER);
        let expected = [
            picks(LOOP_INDEX, &PICKS),
            picks(LATE_LOOP_INDEX, &[SLAB_CONFIG_B]),
        ];
        assert_eq!(detail.last_picks, expected);
        assert_eq!(loop_bests(&mut harness).len(), 2);
    }

    #[test]
    fn a_condition_pick_tells_the_world_its_score_and_saves_nothing() {
        let mut harness = Harness::open(SLAB);

        let rsp = select(&mut harness, NORMAL, &PICKS);

        assert_eq!(rsp.retcode, 0);
        assert_eq!((rsp.dungeon_index, rsp.difficulty_id), (LOOP_INDEX, NORMAL));
        assert_eq!(rsp.condition_id_list, PICKS);
        let told = harness.sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>();
        let expected = ChannellerSlabLoopDungeonChallengeInfoNotify {
            condition_id_list: PICKS.to_vec(),
            dungeon_index: LOOP_INDEX,
            difficulty_id: NORMAL,
            challenge_score: 1238,
            ..ChannellerSlabLoopDungeonChallengeInfoNotify::default()
        };
        assert_eq!(told, [expected]);
        assert_eq!(saved(&harness), ChannellerSlabDetailBin::default());
    }

    #[test]
    fn a_condition_pick_out_of_the_offer_or_without_a_slab_is_refused() {
        let mut harness = Harness::open(SLAB);
        let fail = Retcode::FAIL.0;

        let exclusive = select(&mut harness, NORMAL, &[SLAB_CONFIG_A, SLAB_CONFIG_B]);
        let not_offered = select(&mut harness, NORMAL, &[SLAB_EASED]);
        let no_difficulty = select(&mut harness, HARD, &[SLAB_LIMIT]);
        let mut closed = Harness::new();
        let no_slab = select(&mut closed, NORMAL, &PICKS);

        let retcodes = [exclusive, not_offered, no_difficulty, no_slab].map(|rsp| rsp.retcode);
        assert_eq!(retcodes, [fail, fail, fail, Retcode::ACTIVITY_CLOSE.0]);
        assert!(
            harness
                .sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>()
                .is_empty()
        );
    }

    #[test]
    fn the_first_pass_reward_pays_once_after_a_scored_run() {
        let mut harness = Harness::open(SLAB);
        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));
        harness.sent();

        let taken = take_first_pass(&mut harness, LOOP_INDEX);
        let again = take_first_pass(&mut harness, LOOP_INDEX);

        assert_eq!(taken, 0);
        let has_taken = Retcode::CHANNELLER_SLAB_LOOP_DUNGEON_FIRST_PASS_REWARD_HAS_TAKEN.0;
        assert_eq!(again, has_taken);
        assert_eq!(harness.count(GEM), 10);
        assert_eq!(saved(&harness).first_pass_taken, [LOOP_INDEX]);
        assert_eq!(loop_bests(&mut harness).len(), 1);
    }

    #[test]
    fn the_first_pass_reward_refuses_an_unscored_or_unknown_dungeon() {
        let mut harness = Harness::open(SLAB);
        let fail = Retcode::FAIL.0;

        assert_eq!(take_first_pass(&mut harness, LOOP_INDEX), fail);
        assert_eq!(take_first_pass(&mut harness, 404), fail);
        let mut closed = Harness::new();
        let close = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!(take_first_pass(&mut closed, LOOP_INDEX), close);
        assert_eq!(harness.count(GEM), 0);
    }

    #[test]
    fn a_gained_buff_material_adds_its_buff_once() {
        let mut harness = Harness::open(SLAB);

        gain(&mut harness, SLAB_BUFF_MATERIAL, 1);
        let first = loop_bests(&mut harness).len();
        gain(&mut harness, SLAB_BUFF_MATERIAL, 1);

        assert_eq!(saved(&harness).buff_ids, [SLAB_BUFF]);
        assert_eq!(first, 1);
        assert!(loop_bests(&mut harness).is_empty());
        assert_eq!(harness.count(SLAB_BUFF_MATERIAL), 0);
    }

    #[test]
    fn slab_tokens_add_while_a_slab_is_open() {
        let mut harness = Harness::open(SLAB);
        let token = AppliedVirtual::SlabToken.item_id();

        gain(&mut harness, token, 5);
        gain(&mut harness, token, 2);

        assert_eq!(saved(&harness).tokens, 7);
        let player = harness.player;
        let held = coins(&harness.world, player, ActivityId(SLAB));
        assert_eq!(held, BTreeMap::from([(token.0, 7)]));
    }

    #[test]
    fn a_token_grant_is_refused_up_front_without_a_slab_or_past_the_limit() {
        let token = AppliedVirtual::SlabToken.item_id();
        let check = |harness: &mut Harness, count| {
            let items = [ItemCount { item: token, count }];
            let reason = ActionReason::new(ActionReasonType::GM);
            let player = harness.player;
            let checked = item::check_grant(&mut harness.world, player, &items, reason);
            checked.map_err(|code| code.0)
        };
        let mut closed = Harness::new();
        let mut harness = Harness::open(SLAB);
        gain(&mut harness, token, u32::MAX - 1);

        assert_eq!(check(&mut closed, 5), Err(Retcode::ACTIVITY_CLOSE.0));
        assert_eq!(check(&mut harness, 1), Ok(()));
        let exceed = Retcode::CHANNELLER_SLAB_TOKEN_EXCEED_LIMIT.0;
        assert_eq!(check(&mut harness, 2), Err(exceed));
        assert_eq!(saved(&harness).tokens, u32::MAX - 1);
    }

    #[test]
    fn slab_tokens_spend_only_what_is_held() {
        let token = AppliedVirtual::SlabToken.item_id();
        let spend = |harness: &mut Harness, count| {
            let cost = item::Cost(vec![ItemCount { item: token, count }]);
            let player = harness.player;
            let checked = item::check_cost(&harness.world, player, &cost, ActionReasonType::GM);
            let paid = checked.map(|paid| item::pay(&mut harness.world, paid));
            harness.settle();
            paid.map_err(|code| code.0)
        };
        let mut closed = Harness::new();
        let mut harness = Harness::open(SLAB);
        gain(&mut harness, token, 5);

        let short = spend(&mut harness, 6);
        let paid = spend(&mut harness, 2);
        let no_slab = spend(&mut closed, 1);

        assert_eq!(short, Err(Retcode::CHANNELLER_SLAB_TOKEN_NOT_ENOUGH.0));
        assert_eq!(paid, Ok(()));
        assert_eq!(no_slab, Err(Retcode::FAIL.0));
        assert_eq!(saved(&harness).tokens, 3);
    }

    #[test]
    fn the_score_reward_pays_once_the_bests_reach_its_grade() {
        let mut harness = Harness::open(SLAB);
        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));

        let taken = take_score(&mut harness, SLAB_SCORE_REWARD);
        let again = take_score(&mut harness, SLAB_SCORE_REWARD);
        let short = take_score(&mut harness, SLAB_HIGH_SCORE_REWARD);
        let no_row = take_score(&mut harness, 404);
        let mut closed = Harness::new();
        let no_slab = take_score(&mut closed, SLAB_SCORE_REWARD);

        assert_eq!(taken, 0);
        let has_taken = Retcode::CHANNELLER_SLAB_LOOP_DUNGEON_SCORE_REWARD_HAS_TAKEN.0;
        assert_eq!(
            [again, short, no_row],
            [has_taken, Retcode::FAIL.0, Retcode::FAIL.0]
        );
        assert_eq!(no_slab, Retcode::ACTIVITY_CLOSE.0);
        assert_eq!(harness.count(GEM), 5);
        assert_eq!(saved(&harness).taken_score_rewards, [SLAB_SCORE_REWARD]);
    }

    #[test]
    fn a_condition_pick_lists_the_co_op_schemes_buffs() {
        let mut harness = Harness::open(SLAB);
        let detail = ChannellerSlabDetailBin {
            single_slots: BTreeMap::from([(2, SLAB_GREEN_BUFF)]),
            mp_slots: BTreeMap::from([(1, SLAB_BUFF)]),
            ..ChannellerSlabDetailBin::default()
        };
        let player = harness.player;
        write_detail(&mut harness.world, player, ActivityId(SLAB), &detail);

        select(&mut harness, NORMAL, &PICKS);

        let told = harness.sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>();
        assert_eq!(told[0].scheme_buff_id_list, [SLAB_BUFF]);
    }

    #[test]
    fn a_buff_material_without_a_slab_is_used_up_for_nothing() {
        let mut closed = Harness::new();

        gain(&mut closed, SLAB_BUFF_MATERIAL, 1);

        assert_eq!(closed.count(SLAB_BUFF_MATERIAL), 0);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_buff_material_without_its_buff_row_stays_in_the_bag() {
        let mut harness = Harness::open(SLAB);

        gain(&mut harness, ROWLESS_BUFF_MATERIAL, 1);

        assert_eq!(harness.count(ROWLESS_BUFF_MATERIAL), 1);
        assert!(saved(&harness).buff_ids.is_empty());
    }

    #[test]
    fn a_condition_pick_out_of_the_own_big_world_is_refused() {
        let mut harness = Harness::open(SLAB);
        let fail = Retcode::FAIL.0;

        harness.world.insert_resource(WorldOwner {
            uid: UID,
            kind: WorldKind::Home,
        });
        let home = select(&mut harness, NORMAL, &PICKS);
        harness.world.insert_resource(WorldOwner {
            uid: Uid(UID.0 + 1),
            kind: WorldKind::Big,
        });
        let guest = select(&mut harness, NORMAL, &PICKS);

        assert_eq!([home.retcode, guest.retcode], [fail, fail]);
        assert!(
            harness
                .sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>()
                .is_empty()
        );
    }

    #[test]
    fn a_condition_pick_scoring_nothing_is_refused() {
        let mut tables = activity_tables();
        let rows = tables
            .slab
            .loop_difficulties
            .iter()
            .map(|row| SlabLoopDifficultyRow {
                base_score: 0,
                ..row.clone()
            });
        tables.slab.loop_difficulties = Table::from_rows("difficulties", rows.collect()).unwrap();
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(SLAB, pack);

        let nothing = select(&mut harness, PRIMER, &[]);
        let picked = select(&mut harness, PRIMER, &[SLAB_CONFIG_A]);

        assert_eq!(nothing.retcode, Retcode::FAIL.0);
        assert_eq!(picked.retcode, 0);
        let told = harness.sent_of::<ChannellerSlabLoopDungeonChallengeInfoNotify>();
        assert_eq!(told.len(), 1);
    }
}
