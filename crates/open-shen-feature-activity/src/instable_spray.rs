//! Official `InstableSprayActivity` and its gallery's state: stages, the entry, rounds and settle.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::dungeon_settle_notify::Detail as SettleDetail;
use open_shen_proto::game::{
    InstableSprayAvatarInfo, InstableSprayDetailInfo, InstableSprayDungeonSettleInfo,
    InstableSprayEnterDungeonReq, InstableSprayLevelFinishNotify, InstableSprayStageInfo,
    InstableSprayTeamInfo,
};
use open_shen_resources::{
    ActivityCondItem, ActivityDayExec, InstableSprayStageRow, NewActivityActionType,
    NewActivityCondType, NewActivityType, ResourcePack, TypeName, WatcherTriggerType,
};
use open_shen_types::{AvatarId, DungeonId, Guid, Retcode};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::cond::update_conds;
use crate::cond_exec::{CondAction, met_actions};
use crate::crystal_link::{formal_avatars, kill_score};
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{
    InstableSprayAvatarBin, InstableSprayDetailBin, InstableSprayStageBin, InstableSprayTeamBin,
};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_pre_start: lay_out_stages,
    on_start,
    on_login,
    on_daily_refresh,
    cond,
    detail,
    ..ActivityKind::base(NewActivityType::InstableSpray)
};

const OPEN_STAGE: TypeName<NewActivityActionType> =
    TypeName::Known(NewActivityActionType::OpenInstableSprayStage);
const MAX_AVATARS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstableSprayMember {
    /// A trial's `TrialAvatarExcelConfigData` id, else the formal avatar's guid.
    pub avatar_id: u64,
    pub is_trial: bool,
    /// The dungeon-only copy, `Guid(0)` until the dungeon makes it.
    pub in_dungeon_guid: Guid,
}

/// Official `InstableSprayDungeonContext`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstableSprayRun {
    pub stage_id: u32,
    pub difficulty: u32,
    pub avatars: Vec<InstableSprayMember>,
    /// From 0, the index into the stage's `levelIdList`.
    pub round: u32,
    /// Each finished round's score.
    pub scores: Vec<u32>,
    pub need_switch_team: bool,
}

impl InstableSprayRun {
    pub fn in_dungeon_guids(&self) -> Vec<Guid> {
        let guids = self.avatars.iter().map(|member| member.in_dungeon_guid);

        guids.filter(|guid| *guid != Guid(0)).collect()
    }
}

/// Official `BuffInfo`, in scene ms; 0 until a roll sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstableSprayBuffTime {
    pub buff_id: u32,
    pub end_ms: u64,
    pub max_ms: u64,
}

/// Official `InstableSprayGallery`'s cached params and score, on the gallery.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct InstableSprayLevel {
    pub level_id: u32,
    /// The earlier rounds' summed score, shown on top of this round's.
    pub prev_score: u32,
    pub score: u32,
    pub score_ratio: f32,
    pub buffs: Vec<InstableSprayBuffTime>,
}

impl InstableSprayLevel {
    pub fn shown_score(&self) -> u32 {
        self.score.saturating_add(self.prev_score)
    }

    /// Official `updatePlayerScore`'s kill: the shown score, `None` for an unscored monster.
    pub fn add_kill(&mut self, param: &[String], monster_id: u32) -> Option<u32> {
        let (score, _) = kill_score(param, self.score_ratio, monster_id)?;
        if score == 0 {
            return None;
        }

        self.score = self.score.saturating_add(score);
        Some(self.shown_score())
    }

    /// Official `updateBuff`: only a buff of the last roll the level lists; false otherwise.
    pub fn update_buff(&mut self, rolled: &[u32], buff_id: u32, time_s: u32, now_ms: u64) -> bool {
        if !rolled.contains(&buff_id) {
            return false;
        }
        let Some(buff) = self.buffs.iter_mut().find(|buff| buff.buff_id == buff_id) else {
            return false;
        };

        let time_ms = u64::from(time_s) * 1000;
        buff.end_ms = now_ms.saturating_add(time_ms);
        buff.max_ms = time_ms;
        true
    }
}

/// What a round's end leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum RoundEnd {
    Settle,
    Next(InstableSprayLevelFinishNotify),
}

/// Official `onPreStart`: a closed record of every stage.
fn lay_out_stages(world: &mut World, player: Entity, activity: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let stage = |row: &InstableSprayStageRow| InstableSprayStageBin {
        stage_id: row.stage_id,
        ..InstableSprayStageBin::default()
    };

    let detail = InstableSprayDetailBin {
        stages: data
            .activity()
            .instable_spray_stages
            .iter()
            .map(stage)
            .collect(),
        ..InstableSprayDetailBin::default()
    };
    write_detail(world, player, activity, &detail);
}

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    open_due_stages(world, player, activity);
}

/// Official `onLogin`'s recall; not official, a record saved before its stages gets them.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let recalled = mirror::remove_kind(world, player, SnapshotKind::INSTABLE_SPRAY);
    if recalled > 0 {
        debug!("activity {activity:?}: {recalled} instable spray copies recalled at login");
    }

    let held = read_detail::<InstableSprayDetailBin>(world, player, activity);
    if held.is_none_or(|detail| detail.stages.is_empty()) {
        lay_out_stages(world, player, activity);
        for action in met_actions(world, player, activity) {
            if let CondAction::OpenInstableSprayStage(stage) = action {
                open_stage(world, player, activity, stage);
            }
        }
    }
    open_due_stages(world, player, activity);
}

fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    if open_due_stages(world, player, activity) {
        send_info(world, player, activity);
    }
}

/// Official `execAction` for `OPEN_INSTABLE_SPRAY_STAGE`: a closed stage of the record opens.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage: u32) {
    let Some(mut detail) = read_detail::<InstableSprayDetailBin>(world, player, activity) else {
        return;
    };
    let mut records = detail.stages.iter_mut();
    let Some(record) = records.find(|record| record.stage_id == stage && !record.is_open) else {
        return debug!("instable spray stage {stage} is missing or open, not opened");
    };

    record.is_open = true;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// The stages due by their exec day or `openDay`; true when one opened.
fn open_due_stages(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut detail) = read_detail::<InstableSprayDetailBin>(world, player, activity) else {
        return false;
    };
    let schedule = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity))
        .map(|record| record.schedule_id.0);
    let day = schedule
        .and_then(|schedule| schedule_day_index(world, ActivityScheduleId(schedule)))
        .unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let execs = data.activity().day_execs.get(activity.0);
    let rows = &data.activity().instable_spray_stages;

    let mut opened = false;
    for record in detail.stages.iter_mut().filter(|record| !record.is_open) {
        let Some(row) = rows.get(record.stage_id) else {
            continue;
        };
        if day >= open_day(execs, row) {
            record.is_open = true;
            opened = true;
        }
    }
    if opened {
        write_detail(world, player, activity, &detail);
    }
    opened
}

/// The day an `OPEN_INSTABLE_SPRAY_STAGE` exec opens `stage`; without one its `openDay`.
fn open_day(execs: &[ActivityDayExec], stage: &InstableSprayStageRow) -> u32 {
    let opens_stage = |exec: &&ActivityDayExec| {
        let param = exec.param.first().map(|param| param.trim().parse());
        exec.exec_type == OPEN_STAGE && param == Some(Ok(stage.stage_id))
    };
    let opening = execs.iter().filter(opens_stage);

    opening
        .map(|exec| exec.open_day)
        .min()
        .unwrap_or(stage.open_day)
}

/// Official `checkCondIsMeet`'s `FINISH_ANY_INSTABLE_SPRAY_CHALLENGE_STAGE`.
fn cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    let finish_any = TypeName::Known(NewActivityCondType::FinishAnyInstableSprayChallengeStage);
    if item.cond_type != finish_any {
        return None;
    }
    let detail = read_detail::<InstableSprayDetailBin>(world, player, activity).unwrap_or_default();

    Some(detail.stages.iter().any(|stage| stage.is_finished))
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<InstableSprayDetailBin>(world, player, activity)?;
    let avatar = |avatar: &InstableSprayAvatarBin| InstableSprayAvatarInfo {
        avatar_id: avatar.avatar_id,
        is_trial: avatar.is_trial,
        ..InstableSprayAvatarInfo::default()
    };
    let team = |team: &InstableSprayTeamBin| InstableSprayTeamInfo {
        avatar_info_list: team.avatars.iter().map(avatar).collect(),
        ..InstableSprayTeamInfo::default()
    };
    let stage = |stage: &InstableSprayStageBin| InstableSprayStageInfo {
        stage_id: stage.stage_id,
        max_score: stage.max_score,
        is_finished: stage.is_finished,
        team_info_list: stage.teams.iter().map(team).collect(),
        ..InstableSprayStageInfo::default()
    };

    Some(Detail::InstableSprayInfo(InstableSprayDetailInfo {
        stage_info_list: detail.stages.iter().map(stage).collect(),
        ..InstableSprayDetailInfo::default()
    }))
}

/// Official `enterInstableSprayDungeon`'s checks once the seam saw an own, single world.
pub fn start_instable_spray(
    world: &World,
    player: Entity,
    req: &InstableSprayEnterDungeonReq,
) -> Result<DungeonStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::InstableSpray);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let picked = &req.avatar_info_list;
    if picked.is_empty() || picked.len() > MAX_AVATARS {
        return Err(Retcode::FAIL);
    }
    let detail = read_detail::<InstableSprayDetailBin>(world, player, activity).unwrap_or_default();
    let mut records = detail.stages.iter();
    if !records.any(|record| record.stage_id == req.stage_id && record.is_open) {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let avatars: Vec<InstableSprayMember> = picked.iter().map(member_of).collect();
    check_no_repeats(&data, &avatars, &formal_avatars(world, player))?;
    let tables = data.activity();
    let stage = tables.instable_spray_stages.get(req.stage_id);
    let stage = stage.ok_or(Retcode::FAIL)?;
    let difficulty = tables.instable_spray_difficulties.get(req.difficulty);
    let difficulty = difficulty.ok_or(Retcode::FAIL)?;
    let first_level = stage.level_id_list.first().ok_or(Retcode::FAIL)?;
    let first_level = tables.instable_spray_levels.get(*first_level);
    let first_level = first_level.ok_or(Retcode::FAIL)?;
    let lent = |member: &InstableSprayMember| {
        let trial_id = u32::try_from(member.avatar_id).ok();
        !member.is_trial || trial_id.is_some_and(|id| first_level.trail_avatar_list.contains(&id))
    };
    if !avatars.iter().all(lent) {
        return Err(Retcode::FAIL);
    }

    Ok(DungeonStart {
        dungeon_id: DungeonId(stage.dungeon_id),
        context: ActivityDungeon::InstableSpray(InstableSprayRun {
            stage_id: req.stage_id,
            difficulty: req.difficulty,
            avatars,
            ..InstableSprayRun::default()
        }),
        revise_level: Some(difficulty.initial_dungeon_level),
    })
}

fn member_of(info: &InstableSprayAvatarInfo) -> InstableSprayMember {
    InstableSprayMember {
        avatar_id: info.avatar_id,
        is_trial: info.is_trial,
        in_dungeon_guid: Guid(0),
    }
}

/// Official `checkHasDuplicatedAvatar`: a trial counts as its base avatar; unknown ones fail.
fn check_no_repeats(
    data: &ResourcePack,
    avatars: &[InstableSprayMember],
    formal: &BTreeMap<u64, AvatarId>,
) -> Result<(), Retcode> {
    let mut seen = BTreeSet::new();
    for member in avatars {
        let avatar_id = match member.is_trial {
            true => u32::try_from(member.avatar_id)
                .ok()
                .and_then(|id| data.avatar().trials.get(id))
                .map(|trial| trial.avatar_id()),
            false => formal.get(&member.avatar_id).copied(),
        };
        let avatar_id = avatar_id.ok_or(Retcode::FAIL)?;
        if !seen.insert(avatar_id) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(())
}

/// Official `internalEnterDungeon` once entered: `recordSelectedTeamInfo` of round 0.
pub(crate) fn remember_entry(world: &mut World, player: Entity, run: &InstableSprayRun) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::InstableSpray) else {
        return;
    };
    let Some(mut detail) = read_detail::<InstableSprayDetailBin>(world, player, activity) else {
        return;
    };
    let mut records = detail.stages.iter_mut();
    let Some(record) = records.find(|record| record.stage_id == run.stage_id) else {
        return;
    };
    let avatar = |member: &InstableSprayMember| InstableSprayAvatarBin {
        avatar_id: member.avatar_id,
        is_trial: member.is_trial,
        ..InstableSprayAvatarBin::default()
    };

    let team = InstableSprayTeamBin {
        avatars: run.avatars.iter().map(avatar).collect(),
        ..InstableSprayTeamBin::default()
    };
    record.teams = vec![team];
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `InstableSprayGallery::updateCacheParams` and `initBuffState` for the run's round.
pub fn start_level(data: &ResourcePack, run: &InstableSprayRun) -> Option<InstableSprayLevel> {
    let tables = data.activity();
    let stage = tables.instable_spray_stages.get(run.stage_id)?;
    let level_id = *stage.level_id_list.get(usize::try_from(run.round).ok()?)?;
    let level = tables.instable_spray_levels.get(level_id)?;
    let difficulty = tables.instable_spray_difficulties.get(run.difficulty)?;
    let buff = |&buff_id: &u32| InstableSprayBuffTime {
        buff_id,
        ..InstableSprayBuffTime::default()
    };

    Some(InstableSprayLevel {
        level_id,
        prev_score: sum(&run.scores),
        score: 0,
        score_ratio: difficulty.score_ratio,
        buffs: level.buff_id_list.iter().map(buff).collect(),
    })
}

/// Official `buffIdVecToAbilityGroupVec`: none at all when a level buff has no row.
pub fn team_groups(data: &ResourcePack, level_id: u32) -> Vec<String> {
    let tables = data.activity();
    let Some(level) = tables.instable_spray_levels.get(level_id) else {
        return Vec::new();
    };
    let group = |buff_id: &u32| {
        let row = tables.instable_spray_buffs.get(*buff_id)?;
        Some(row.ability_group_name.clone())
    };

    level
        .buff_id_list
        .iter()
        .map(group)
        .collect::<Option<Vec<String>>>()
        .unwrap_or_default()
}

/// Official `onStop` after a success or time up: the round's score kept, then settle or next.
pub fn finish_round(
    data: &ResourcePack,
    run: &mut InstableSprayRun,
    score: u32,
) -> Option<RoundEnd> {
    let stage = data.activity().instable_spray_stages.get(run.stage_id)?;
    run.scores.push(score);
    run.round = run.round.saturating_add(1);
    let next_level = stage.level_id_list.get(usize::try_from(run.round).ok()?);
    let Some(&level_id) = next_level else {
        return Some(RoundEnd::Settle);
    };

    run.need_switch_team = true;
    Some(RoundEnd::Next(InstableSprayLevelFinishNotify {
        stage_id: run.stage_id,
        round: run.round,
        level_id,
        is_need_switch_team: true,
        ..InstableSprayLevelFinishNotify::default()
    }))
}

/// Official `onPostEnterSceneEvent`: the round's level, the black screen skipped.
pub fn entry_notify(
    data: &ResourcePack,
    run: &InstableSprayRun,
) -> Option<InstableSprayLevelFinishNotify> {
    let stage = data.activity().instable_spray_stages.get(run.stage_id)?;
    let level_id = *stage.level_id_list.get(usize::try_from(run.round).ok()?)?;

    Some(InstableSprayLevelFinishNotify {
        stage_id: run.stage_id,
        round: run.round,
        level_id,
        is_skip_black_screen: true,
        is_need_switch_team: run.need_switch_team,
        ..InstableSprayLevelFinishNotify::default()
    })
}

/// Official `onDungeonSettle`, on any result: a success finishes the stage and moves the watcher.
pub fn settle_dungeon(
    world: &mut World,
    player: Entity,
    run: &InstableSprayRun,
    success: bool,
) -> Option<SettleDetail> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::InstableSpray)?;
    let mut detail = read_detail::<InstableSprayDetailBin>(world, player, activity)?;
    let mut records = detail.stages.iter_mut();
    let record = records.find(|record| record.stage_id == run.stage_id)?;
    let total = sum(&run.scores);
    let mut is_new_record = false;
    if success {
        record.is_finished = true;
        is_new_record = total > record.max_score;
        if is_new_record {
            record.max_score = total;
        }
        write_detail(world, player, activity, &detail);

        let kind = WatcherTriggerType::InstableSprayReachScore;
        watcher::report_with(
            world,
            player,
            kind,
            &(run.stage_id, total),
            reach_score_step,
        );
        update_conds(world, player);
    }
    send_info(world, player, activity);

    Some(SettleDetail::InstableSpraySettleInfo(
        InstableSprayDungeonSettleInfo {
            stage_id: run.stage_id,
            difficulty: run.difficulty,
            score_list: run.scores.clone(),
            is_new_record,
            ..InstableSprayDungeonSettleInfo::default()
        },
    ))
}

/// Official `InstableSprayReachScoreWatcher`: `param[0]` the stage, `param[1]` the score.
fn reach_score_step(config: &WatcherConfig, &(stage_id, score): &(u32, u32)) -> Option<Step> {
    let reached =
        config.param(0) == Some(stage_id) && config.param(1).is_some_and(|target| score >= target);

    reached.then_some(Step::Add(1))
}

fn sum(values: &[u32]) -> u32 {
    values
        .iter()
        .fold(0, |total, value| total.saturating_add(*value))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::mirror::MirrorAvatar;
    use open_shen_player_core::basic::guid::next_guid;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::record::ActivityPhase;
    use crate::testing::*;

    fn member(avatar_id: u64, is_trial: bool) -> InstableSprayAvatarInfo {
        InstableSprayAvatarInfo {
            avatar_id,
            is_trial,
            ..InstableSprayAvatarInfo::default()
        }
    }

    fn enter_req(
        stage_id: u32,
        avatars: &[InstableSprayAvatarInfo],
    ) -> InstableSprayEnterDungeonReq {
        InstableSprayEnterDungeonReq {
            stage_id,
            difficulty: SPRAY_DIFFICULTY,
            avatar_info_list: avatars.to_vec(),
            ..InstableSprayEnterDungeonReq::default()
        }
    }

    fn trials() -> Vec<InstableSprayAvatarInfo> {
        MIST_TRIAL_TRIALS
            .iter()
            .map(|&trial| member(trial.into(), true))
            .collect()
    }

    fn stages(harness: &Harness) -> Vec<InstableSprayStageBin> {
        let activity = ActivityId(INSTABLE_SPRAY);
        let detail =
            read_detail::<InstableSprayDetailBin>(&harness.world, harness.player, activity);

        detail.unwrap().stages
    }

    fn run(round: u32, scores: &[u32]) -> InstableSprayRun {
        InstableSprayRun {
            stage_id: SPRAY_STAGE,
            difficulty: SPRAY_DIFFICULTY,
            round,
            scores: scores.to_vec(),
            ..InstableSprayRun::default()
        }
    }

    #[test]
    fn a_stage_opens_by_its_exec_day_or_else_its_open_day() {
        let row = |stage_id, open_day| InstableSprayStageRow {
            stage_id,
            open_day,
            ..InstableSprayStageRow::default()
        };
        let exec = |open_day, stage: &str| ActivityDayExec {
            activity_id: INSTABLE_SPRAY,
            open_day,
            exec_type: OPEN_STAGE,
            param: vec![stage.to_owned()],
        };
        let execs = [exec(3, "1"), exec(2, "1"), exec(1, "x")];

        assert_eq!(open_day(&execs, &row(1, 5)), 2);
        assert_eq!(open_day(&execs, &row(2, 4)), 4);
    }

    #[test]
    fn the_start_lists_every_stage_and_opens_the_first_days() {
        let mut harness = Harness::open(INSTABLE_SPRAY);

        let open: Vec<(u32, bool)> = stages(&harness)
            .iter()
            .map(|stage| (stage.stage_id, stage.is_open))
            .collect();
        assert_eq!(open, [(SPRAY_STAGE, true), (SPRAY_LATE_STAGE, false)]);

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let open: Vec<bool> = stages(&harness).iter().map(|stage| stage.is_open).collect();
        assert_eq!(open, [true, true]);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let Some(Detail::InstableSprayInfo(info)) = infos
            .last()
            .and_then(|notify| notify.activity_info.clone()?.detail)
        else {
            panic!("no instable spray info in {infos:?}");
        };
        let listed: Vec<u32> = info
            .stage_info_list
            .iter()
            .map(|stage| stage.stage_id)
            .collect();
        assert_eq!(listed, [SPRAY_STAGE, SPRAY_LATE_STAGE]);
    }

    #[test]
    fn the_spray_ending_leaves_a_crystal_link_copy_alone() {
        let mut harness = Harness::open(INSTABLE_SPRAY);
        let player = harness.player;
        let guid = next_guid(&mut harness.world, player).unwrap();
        let lent = spawn_object(&mut harness.world, player, guid).unwrap();
        let copy = MirrorAvatar {
            kind: SnapshotKind::CRYSTAL_LINK,
            source: Guid(1),
        };
        harness.world.entity_mut(lent).insert(copy);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));

        assert_eq!(harness.record(INSTABLE_SPRAY).phase, ActivityPhase::Settled);
        assert_eq!(mirror::mirrors(&harness.world, player).len(), 1);
    }

    #[test]
    fn a_cond_exec_opens_its_stage_once() {
        let mut harness = Harness::open(INSTABLE_SPRAY);
        let activity = ActivityId(INSTABLE_SPRAY);

        open_stage(
            &mut harness.world,
            harness.player,
            activity,
            SPRAY_LATE_STAGE,
        );
        open_stage(&mut harness.world, harness.player, activity, 99);

        let open: Vec<bool> = stages(&harness).iter().map(|stage| stage.is_open).collect();
        assert_eq!(open, [true, true]);
    }

    #[test]
    fn an_entry_needs_an_open_stage_a_difficulty_and_avatars_the_level_takes() {
        let harness = Harness::open(INSTABLE_SPRAY);
        let start = |req| start_instable_spray(&harness.world, harness.player, &req);

        let started = start(enter_req(SPRAY_STAGE, &trials())).unwrap();
        assert_eq!(started.dungeon_id, SPRAY_DUNGEON);
        assert_eq!(started.revise_level, Some(SPRAY_DUNGEON_LEVEL));
        let ActivityDungeon::InstableSpray(run) = started.context else {
            panic!("not an instable spray run");
        };
        assert_eq!(
            (run.stage_id, run.round, run.avatars.len()),
            (SPRAY_STAGE, 0, 2)
        );

        let five: Vec<_> = (0..5).map(|guid| member(guid, false)).collect();
        let hard = InstableSprayEnterDungeonReq {
            difficulty: 9,
            ..enter_req(SPRAY_STAGE, &trials())
        };
        for req in [
            enter_req(SPRAY_LATE_STAGE, &trials()),
            enter_req(SPRAY_STAGE, &[]),
            enter_req(SPRAY_STAGE, &five),
            hard,
        ] {
            assert_eq!(start(req.clone()).unwrap_err(), Retcode::FAIL, "{req:?}");
        }

        let closed = Harness::new();
        let req = enter_req(SPRAY_STAGE, &trials());
        assert_eq!(
            start_instable_spray(&closed.world, closed.player, &req).unwrap_err(),
            Retcode::ACTIVITY_CLOSE
        );
    }

    #[test]
    fn an_avatar_picked_twice_or_unknown_is_refused() {
        let mut harness = Harness::open(INSTABLE_SPRAY);
        harness.obtain_avatar(MIST_TRIAL_AVATARS[0], 1);
        let avatar = open_shen_player_core::avatar::by_id(
            &harness.world,
            harness.player,
            MIST_TRIAL_AVATARS[0],
        )
        .unwrap();
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0.0;
        let start = |avatars: &[InstableSprayAvatarInfo]| {
            let req = enter_req(SPRAY_STAGE, avatars);
            start_instable_spray(&harness.world, harness.player, &req).map(|_| ())
        };
        let [first_trial, _] = MIST_TRIAL_TRIALS;

        assert_eq!(start(&[member(guid, false)]), Ok(()));
        let refused = [
            vec![member(first_trial.into(), true), member(guid, false)],
            vec![member(first_trial.into(), true); 2],
            vec![member(guid + 1, false)],
            vec![member(1003, true)],
            vec![member(9999, true)],
        ];
        for avatars in refused {
            assert_eq!(start(&avatars), Err(Retcode::FAIL), "{avatars:?}");
        }
    }

    #[test]
    fn the_level_caches_the_rounds_level_ratio_and_earlier_scores() {
        let data = test_pack();

        let level = start_level(&data, &run(1, &[100, 50])).unwrap();

        assert_eq!(level.level_id, SPRAY_LEVELS[1]);
        assert_eq!((level.prev_score, level.score), (150, 0));
        assert_eq!(level.score_ratio, 2.0);
        let buffs: Vec<u32> = level.buffs.iter().map(|buff| buff.buff_id).collect();
        assert_eq!(buffs, [1, 9]);
        assert!(start_level(&data, &run(3, &[])).is_none());
    }

    #[test]
    fn a_kill_scores_the_normal_then_the_special_map_and_refuses_zero() {
        let param = ["21010701:3,21010601:0".to_owned(), "21020201:11".to_owned()];
        let mut level = InstableSprayLevel {
            prev_score: 100,
            score_ratio: 2.0,
            ..InstableSprayLevel::default()
        };

        assert_eq!(level.add_kill(&param, 21010701), Some(106));
        assert_eq!(level.add_kill(&param, 21020201), Some(128));
        assert_eq!(level.add_kill(&param, 21010601), None);
        assert_eq!(level.add_kill(&param, 1), None);
        assert_eq!(level.score, 28);
    }

    #[test]
    fn only_a_rolled_level_buff_takes_its_time() {
        let mut level = start_level(&test_pack(), &run(0, &[])).unwrap();

        assert!(level.update_buff(&[1, 2], 2, 10, 5_000));
        assert!(!level.update_buff(&[1], 2, 20, 6_000));
        assert!(!level.update_buff(&[7], 7, 20, 6_000));
        let times: Vec<(u32, u64, u64)> = level
            .buffs
            .iter()
            .map(|buff| (buff.buff_id, buff.end_ms, buff.max_ms))
            .collect();
        assert_eq!(times, [(1, 0, 0), (2, 15_000, 10_000)]);
    }

    #[test]
    fn team_groups_need_every_buff_row() {
        let data = test_pack();

        assert_eq!(team_groups(&data, SPRAY_LEVELS[0]), SPRAY_GROUPS);
        assert!(team_groups(&data, SPRAY_LEVELS[1]).is_empty());
        assert!(team_groups(&data, 1).is_empty());
    }

    #[test]
    fn a_round_end_moves_to_the_next_level_and_the_last_settles() {
        let data = test_pack();
        let mut played = run(0, &[]);

        let Some(RoundEnd::Next(next)) = finish_round(&data, &mut played, 40) else {
            panic!("the first round did not move on");
        };
        assert_eq!(
            (next.stage_id, next.round, next.level_id),
            (SPRAY_STAGE, 1, SPRAY_LEVELS[1])
        );
        assert!(next.is_need_switch_team && played.need_switch_team);
        let entry = entry_notify(&data, &played).unwrap();
        assert_eq!((entry.round, entry.level_id), (1, SPRAY_LEVELS[1]));
        assert!(entry.is_skip_black_screen && entry.is_need_switch_team);

        finish_round(&data, &mut played, 50);
        assert_eq!(finish_round(&data, &mut played, 60), Some(RoundEnd::Settle));
        assert_eq!((played.round, played.scores), (3, vec![40, 50, 60]));
    }

    fn settle(
        harness: &mut Harness,
        run: &InstableSprayRun,
        success: bool,
    ) -> InstableSprayDungeonSettleInfo {
        let detail = settle_dungeon(&mut harness.world, harness.player, run, success);
        harness.settle();
        match detail {
            Some(SettleDetail::InstableSpraySettleInfo(info)) => info,
            other => panic!("no instable spray settle: {other:?}"),
        }
    }

    #[test]
    fn the_settle_finishes_the_stage_keeps_the_best_and_moves_the_watcher() {
        let mut harness = Harness::open(INSTABLE_SPRAY);
        let entered = InstableSprayRun {
            avatars: vec![InstableSprayMember {
                avatar_id: MIST_TRIAL_TRIALS[0].into(),
                is_trial: true,
                in_dungeon_guid: Guid(0),
            }],
            ..run(0, &[])
        };
        remember_entry(&mut harness.world, harness.player, &entered);

        let first = settle(&mut harness, &run(3, &[400, 400, 300]), true);
        assert_eq!(
            (first.stage_id, first.difficulty),
            (SPRAY_STAGE, SPRAY_DIFFICULTY)
        );
        assert_eq!(
            (first.score_list.clone(), first.is_new_record),
            (vec![400, 400, 300], true)
        );
        assert_eq!(harness.watcher_cur(SPRAY_WATCHER), 1);

        let lower = settle(&mut harness, &run(3, &[100, 0, 0]), true);
        assert!(!lower.is_new_record);
        let stage = &stages(&harness)[0];
        assert_eq!((stage.is_finished, stage.max_score), (true, 1100));
        assert_eq!(stage.teams[0].avatars.len(), 1);
    }

    #[test]
    fn a_failed_settle_lists_the_scores_and_finishes_nothing() {
        let mut harness = Harness::open(INSTABLE_SPRAY);

        let failed = settle(&mut harness, &run(1, &[2000]), false);

        assert_eq!(
            (failed.score_list, failed.is_new_record),
            (vec![2000], false)
        );
        let stage = &stages(&harness)[0];
        assert_eq!((stage.is_finished, stage.max_score), (false, 0));
        assert_eq!(harness.watcher_cur(SPRAY_WATCHER), 0);
    }

    #[test]
    fn any_finished_stage_meets_the_finish_cond() {
        let mut harness = Harness::open(INSTABLE_SPRAY);
        let item = ActivityCondItem {
            cond_type: TypeName::Known(NewActivityCondType::FinishAnyInstableSprayChallengeStage),
            params: Vec::new(),
        };
        let met = |harness: &Harness| {
            cond(
                &harness.world,
                harness.player,
                ActivityId(INSTABLE_SPRAY),
                &item,
            )
        };

        assert_eq!(met(&harness), Some(false));
        settle(&mut harness, &run(3, &[1, 1, 1]), true);
        assert_eq!(met(&harness), Some(true));
    }
}
