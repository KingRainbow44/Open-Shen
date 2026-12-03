//! Official `CrystalLinkActivity`: two teams through one level, their buffs, kills and settle.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, mirror, mirror::SnapshotKind};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::dungeon_settle_notify::Detail as SettleDetail;
use open_shen_proto::game::{
    CrystalLinkActivityDetailInfo, CrystalLinkAvatarInfo, CrystalLinkBuffInfo,
    CrystalLinkDungeonAvatarInfo, CrystalLinkDungeonInfoNotify, CrystalLinkDungeonSettleInfo,
    CrystalLinkEnterDungeonReq, CrystalLinkLevelInfo, CrystalLinkTeamInfo,
};
use open_shen_resources::{
    ActivityDayExec, CrystalLinkBuffRow, CrystalLinkLevelRow, CrystalLinkTables,
    NewActivityActionType, NewActivityType, ResourcePack, TypeName, WatcherTriggerType,
};
use open_shen_types::{AvatarId, DungeonId, Guid, LifeState, Retcode};
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{
    CrystalLinkAvatarBin, CrystalLinkBuffBin, CrystalLinkDetailBin, CrystalLinkLevelBin,
    CrystalLinkTeamBin,
};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_login,
    on_daily_refresh,
    detail,
    ..ActivityKind::base(NewActivityType::CrystalLink)
};

const OPEN_LEVEL: TypeName<NewActivityActionType> =
    TypeName::Known(NewActivityActionType::OpenCrystalLinkLevel);
/// Official `verifyClientTeamInfo`: exactly two teams of one to four.
const TEAM_COUNT: usize = 2;
const MAX_TEAM_AVATARS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrystalLinkMember {
    /// A trial's `TrialAvatarExcelConfigData` id, else the formal avatar's guid.
    pub avatar_id: u64,
    pub is_trial: bool,
    /// The dungeon-only copy, `Guid(0)` until the dungeon makes it.
    pub in_dungeon_guid: Guid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrystalLinkBuff {
    pub cond_buff_id: u32,
    pub effect_buff_id: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrystalLinkTeam {
    pub avatars: Vec<CrystalLinkMember>,
    pub buffs: Vec<CrystalLinkBuff>,
}

/// Official `CrystalLinkDungeonContext` with the teams official keeps on the level record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrystalLinkRun {
    pub level_id: u32,
    pub schedule_id: u32,
    pub difficulty_id: u32,
    /// Official `is_upper_part`: the first team is fighting.
    pub upper_part: bool,
    pub init_gallery_progress: u32,
    pub teams: Vec<CrystalLinkTeam>,
    /// Official `is_has_add_buff_vec`, by team.
    pub buffs_added: [bool; TEAM_COUNT],
    pub scores: [u32; TEAM_COUNT],
    pub normal_kills: [u32; TEAM_COUNT],
    pub elite_kills: [u32; TEAM_COUNT],
}

impl CrystalLinkRun {
    /// Official `cur_team_index`.
    pub fn team_index(&self) -> usize {
        usize::from(!self.upper_part)
    }

    pub fn team(&self) -> Option<&CrystalLinkTeam> {
        self.teams.get(self.team_index())
    }

    pub fn total_score(&self) -> u32 {
        sum(&self.scores)
    }

    /// Official `onMonsterKilled` past its lookups: the fighting team scores; the new total back.
    pub fn add_kill(&mut self, score: u32, elite: bool) -> u32 {
        let index = self.team_index();
        self.scores[index] = self.scores[index].saturating_add(score);
        let kills = match elite {
            true => &mut self.elite_kills[index],
            false => &mut self.normal_kills[index],
        };
        *kills = kills.saturating_add(1);

        self.total_score()
    }

    /// Official `forceSetUpDungeonTeam`'s context change, `team_id` from 1; `None` past the teams.
    pub fn switch_team(&mut self, team_id: u32, init_gallery_progress: u32) -> Option<usize> {
        let index = team_id.checked_sub(1)?;
        let index = usize::try_from(index).ok()?;
        if index >= self.teams.len() || self.team_index() >= self.teams.len() {
            return None;
        }

        self.upper_part = index == 0;
        self.init_gallery_progress = init_gallery_progress;
        Some(index)
    }

    /// Every made copy of both teams, official `in_dungeon_avatar_guid_vec`.
    pub fn in_dungeon_guids(&self) -> Vec<Guid> {
        let members = self.teams.iter().flat_map(|team| &team.avatars);

        members
            .map(|member| member.in_dungeon_guid)
            .filter(|guid| *guid != Guid(0))
            .collect()
    }
}

/// Asks the game to field `team_id` of the owner's crystal link run, as Lua's team set-up does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetUpCrystalLinkTeam {
    pub player: Entity,
    pub scene: Entity,
    pub team_id: u32,
    pub init_gallery_progress: u32,
}

impl Intent for SetUpCrystalLinkTeam {}

/// Official `onPreStart`: a closed record of each of the schedule's levels; then the due opens.
fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(schedule) = schedule_of(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let levels = data.activity().crystal_link.schedule_levels(schedule);
    let level = |row: &CrystalLinkLevelRow| CrystalLinkLevelBin {
        level_id: row.level_id,
        ..CrystalLinkLevelBin::default()
    };

    let detail = CrystalLinkDetailBin {
        levels: levels.map(level).collect(),
        ..CrystalLinkDetailBin::default()
    };
    write_detail(world, player, activity, &detail);
    open_due_levels(world, player, activity);
}

/// Official `checkAndRecallDungeonAvatars`: copies a logout left behind go.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let recalled = mirror::remove_kind(world, player, SnapshotKind::CRYSTAL_LINK);
    if recalled > 0 {
        debug!("activity {activity:?}: {recalled} crystal link copies recalled at login");
    }
    open_due_levels(world, player, activity);
}

fn on_daily_refresh(world: &mut World, player: Entity, activity: ActivityId) {
    if open_due_levels(world, player, activity) {
        send_info(world, player, activity);
    }
}

/// Official `openLevel` by the day execs; true when a level opened.
fn open_due_levels(world: &mut World, player: Entity, activity: ActivityId) -> bool {
    let Some(mut detail) = read_detail::<CrystalLinkDetailBin>(world, player, activity) else {
        return false;
    };
    let day = schedule_of(world, player, activity)
        .and_then(|schedule| schedule_day_index(world, ActivityScheduleId(schedule)))
        .unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let execs = data.activity().day_execs.get(activity.0);
    let levels = &data.activity().crystal_link.levels;

    let mut opened = false;
    for record in detail.levels.iter_mut().filter(|record| !record.is_open) {
        let Some(row) = levels.get(record.level_id) else {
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

/// The day an `OPEN_CRYSTAL_LINK_LEVEL` exec opens `level`; without one its `openDay` (079).
fn open_day(execs: &[ActivityDayExec], level: &CrystalLinkLevelRow) -> u32 {
    let opens_level = |exec: &&ActivityDayExec| {
        let param = exec.param.first().map(|param| param.trim().parse());
        exec.exec_type == OPEN_LEVEL && param == Some(Ok(level.level_id))
    };
    let opening = execs.iter().filter(opens_level);

    opening
        .map(|exec| exec.open_day)
        .min()
        .unwrap_or(level.open_day)
}

fn schedule_of(world: &World, player: Entity, activity: ActivityId) -> Option<u32> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    Some(record.schedule_id.0)
}

/// Official `toClient`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let detail = read_detail::<CrystalLinkDetailBin>(world, player, activity)?;
    let level = |level: &CrystalLinkLevelBin| CrystalLinkLevelInfo {
        level_id: level.level_id,
        is_open: level.is_open,
        best_score: level.best_score,
        team_info_list: level.teams.iter().map(team_info).collect(),
        ..CrystalLinkLevelInfo::default()
    };

    Some(Detail::CrystalLinkInfo(CrystalLinkActivityDetailInfo {
        level_info_list: detail.levels.iter().map(level).collect(),
        difficulty_id: detail.difficulty_id,
        ..CrystalLinkActivityDetailInfo::default()
    }))
}

fn team_info(team: &CrystalLinkTeamBin) -> CrystalLinkTeamInfo {
    let avatar = |avatar: &CrystalLinkAvatarBin| CrystalLinkAvatarInfo {
        avatar_id: avatar.avatar_id,
        is_trial: avatar.is_trial,
        ..CrystalLinkAvatarInfo::default()
    };
    let buff = |buff: &CrystalLinkBuffBin| CrystalLinkBuffInfo {
        cond_buff_id: buff.cond_buff_id,
        effect_buff_id: buff.effect_buff_id,
        ..CrystalLinkBuffInfo::default()
    };

    CrystalLinkTeamInfo {
        avatar_info_list: team.avatars.iter().map(avatar).collect(),
        buff_info_list: team.buffs.iter().map(buff).collect(),
        ..CrystalLinkTeamInfo::default()
    }
}

/// Official `enterCrystalLinkDungeon`'s checks once the seam saw an own, single world.
pub fn start_crystal_link(
    world: &World,
    player: Entity,
    req: &CrystalLinkEnterDungeonReq,
) -> Result<DungeonStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::CrystalLink);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<CrystalLinkDetailBin>(world, player, activity).unwrap_or_default();
    let mut records = detail.levels.iter();
    if !records.any(|record| record.level_id == req.level_id && record.is_open) {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().crystal_link;
    let difficulty = tables.difficulty(schedule.0, req.difficulty_id);
    let difficulty = difficulty.ok_or(Retcode::FAIL)?;
    let teams: Vec<CrystalLinkTeam> = req.team_info_list.iter().map(team_of).collect();
    let level = tables.levels.get(req.level_id);
    verify_teams(&data, level, &teams, &formal_avatars(world, player))?;
    let level = level.ok_or(Retcode::FAIL)?;

    Ok(DungeonStart {
        dungeon_id: DungeonId(level.dungeon_id),
        context: ActivityDungeon::CrystalLink(CrystalLinkRun {
            level_id: req.level_id,
            schedule_id: schedule.0,
            difficulty_id: req.difficulty_id,
            upper_part: true,
            teams,
            ..CrystalLinkRun::default()
        }),
        revise_level: Some(difficulty.dungeon_level),
    })
}

/// Official `CrystalLinkTeamData::fromClient`.
fn team_of(info: &CrystalLinkTeamInfo) -> CrystalLinkTeam {
    let member = |info: &CrystalLinkAvatarInfo| CrystalLinkMember {
        avatar_id: info.avatar_id,
        is_trial: info.is_trial,
        in_dungeon_guid: Guid(0),
    };
    let buff = |info: &CrystalLinkBuffInfo| CrystalLinkBuff {
        cond_buff_id: info.cond_buff_id,
        effect_buff_id: info.effect_buff_id,
    };

    CrystalLinkTeam {
        avatars: info.avatar_info_list.iter().map(member).collect(),
        buffs: info.buff_info_list.iter().map(buff).collect(),
    }
}

/// The player's formal avatars by guid.
pub(crate) fn formal_avatars(world: &World, player: Entity) -> BTreeMap<u64, AvatarId> {
    let guid_of = |avatar_id: AvatarId| {
        let avatar = avatar::by_id(world, player, avatar_id)?;
        Some((world.get::<ObjectGuid>(avatar)?.0.0, avatar_id))
    };

    avatar::ids(world, player)
        .into_iter()
        .filter_map(guid_of)
        .collect()
}

/// Official `verifyClientTeamInfo`; every refusal is `FAIL`.
pub(crate) fn verify_teams(
    data: &ResourcePack,
    level: Option<&CrystalLinkLevelRow>,
    teams: &[CrystalLinkTeam],
    formal: &BTreeMap<u64, AvatarId>,
) -> Result<(), Retcode> {
    if teams.len() != TEAM_COUNT {
        return Err(Retcode::FAIL);
    }
    let level = level.ok_or(Retcode::FAIL)?;
    let mut avatar_ids = BTreeSet::new();
    for team in teams {
        if team.avatars.is_empty() || team.avatars.len() > MAX_TEAM_AVATARS {
            return Err(Retcode::FAIL);
        }
        for member in &team.avatars {
            let avatar_id = match member.is_trial {
                true => trial_avatar_id(data, level, member.avatar_id),
                false => formal.get(&member.avatar_id).copied(),
            };
            let avatar_id = avatar_id.ok_or(Retcode::FAIL)?;
            if !avatar_ids.insert(avatar_id) {
                return Err(Retcode::FAIL);
            }
        }

        let mut conds = BTreeSet::new();
        for buff in &team.buffs {
            let offered = level.cond_buff_id_list.contains(&buff.cond_buff_id)
                && level.effect_buff_id_list.contains(&buff.effect_buff_id);
            if !conds.insert(buff.cond_buff_id) || !offered {
                return Err(Retcode::FAIL);
            }
        }
    }

    Ok(())
}

/// The base avatar of a trial the level lends.
fn trial_avatar_id(data: &ResourcePack, level: &CrystalLinkLevelRow, id: u64) -> Option<AvatarId> {
    let id = u32::try_from(id).ok()?;
    if !level.trial_avatar_list.contains(&id) {
        return None;
    }
    let trial = data.avatar().trials.get(id)?;

    Some(trial.avatar_id())
}

/// Official `enterCrystalLinkDungeon` once entered: the level's teams and the difficulty kept.
pub(crate) fn remember_entry(world: &mut World, player: Entity, run: &CrystalLinkRun) {
    let Some((activity, _)) = opening_of_type(world, player, NewActivityType::CrystalLink) else {
        return;
    };
    let Some(mut detail) = read_detail::<CrystalLinkDetailBin>(world, player, activity) else {
        return;
    };
    let mut records = detail.levels.iter_mut();
    if let Some(record) = records.find(|record| record.level_id == run.level_id) {
        record.teams = run.teams.iter().map(team_bin).collect();
    }

    detail.difficulty_id = run.difficulty_id;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

fn team_bin(team: &CrystalLinkTeam) -> CrystalLinkTeamBin {
    let avatar = |member: &CrystalLinkMember| CrystalLinkAvatarBin {
        avatar_id: member.avatar_id,
        is_trial: member.is_trial,
        ..CrystalLinkAvatarBin::default()
    };
    let buff = |buff: &CrystalLinkBuff| CrystalLinkBuffBin {
        cond_buff_id: buff.cond_buff_id,
        effect_buff_id: buff.effect_buff_id,
        ..CrystalLinkBuffBin::default()
    };

    CrystalLinkTeamBin {
        avatars: team.avatars.iter().map(avatar).collect(),
        buffs: team.buffs.iter().map(buff).collect(),
        ..CrystalLinkTeamBin::default()
    }
}

/// What a team's buffs add: the pack's groups, and for a group it lacks the row's ability.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamBuffs {
    pub groups: Vec<String>,
    pub abilities: Vec<String>,
}

/// Official `fillAbilityGroupVec`: each buff's cond group, each effect group once.
pub fn team_buffs(
    tables: &CrystalLinkTables,
    team: &CrystalLinkTeam,
    is_group: impl Fn(&str) -> bool,
) -> TeamBuffs {
    let mut buffs = TeamBuffs::default();
    let mut add = |row: &CrystalLinkBuffRow| {
        if is_group(&row.ability_group_name) {
            buffs.groups.push(row.ability_group_name.clone());
        } else if !row.ability_name.is_empty() {
            buffs.abilities.push(row.ability_name.clone());
        }
    };
    let named = |row: &&CrystalLinkBuffRow| !row.ability_group_name.is_empty();
    let mut effects = BTreeSet::new();
    for buff in &team.buffs {
        let Some(cond) = tables.cond_buffs.get(buff.cond_buff_id).filter(named) else {
            continue;
        };
        add(cond);
        if !effects.insert(buff.effect_buff_id) {
            continue;
        }

        if let Some(effect) = tables.effect_buffs.get(buff.effect_buff_id).filter(named) {
            add(effect);
        }
    }

    buffs
}

/// The team's made copies that are alive, a copy not yet on the field counting as alive.
pub fn alive_guids(world: &World, player: Entity, team: &CrystalLinkTeam) -> Vec<Guid> {
    let alive = |guid: &Guid| {
        let copy = avatar::by_guid_with_trials(world, player, *guid);
        copy.is_some_and(|copy| avatar::life_state(world, copy) == LifeState::Alive)
    };
    let guids = team.avatars.iter().map(|member| member.in_dungeon_guid);

    guids.filter(alive).collect()
}

/// Official `onMonsterKilled`'s lookup: the normal map, then the elite one, times the ratio.
pub fn kill_score(param: &[String], ratio: f32, monster_id: u32) -> Option<(u32, bool)> {
    let score_in = |slot: usize| {
        let map = param.get(slot)?;
        monster_score(map, monster_id)
    };
    let scaled = |score: u32| (score as f32 * ratio) as u32;

    match score_in(0) {
        Some(score) => Some((scaled(score), false)),
        None => score_in(1).map(|score| (scaled(score), true)),
    }
}

/// A gallery param's `id:score,...` map read for one monster.
fn monster_score(map: &str, monster_id: u32) -> Option<u32> {
    let mut pairs = map.split(',').filter_map(|pair| pair.split_once(':'));
    let (_, score) = pairs.find(|(id, _)| id.trim().parse() == Ok(monster_id))?;

    score.trim().parse().ok()
}

/// Official `CrystalLinkGallery::updatePlayerScore`'s kill: the new total, `None` if unscored.
pub fn kill(
    world: &mut World,
    scene: Entity,
    gallery_param: &[String],
    monster_id: u32,
) -> Result<Option<u32>, Retcode> {
    let Some(ActivityDungeon::CrystalLink(run)) = world.get::<ActivityDungeon>(scene) else {
        return Err(Retcode::FAIL);
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().crystal_link;
    let difficulty = tables.difficulty(run.schedule_id, run.difficulty_id);
    let ratio = difficulty.ok_or(Retcode::FAIL)?.score_ratio;
    let Some((score, elite)) = kill_score(gallery_param, ratio, monster_id) else {
        debug!("crystal link kill of monster {monster_id} has no score");
        return Ok(None);
    };

    let Some(mut context) = world.get_mut::<ActivityDungeon>(scene) else {
        return Err(Retcode::FAIL);
    };
    let ActivityDungeon::CrystalLink(run) = &mut *context else {
        return Err(Retcode::FAIL);
    };
    Ok(Some(run.add_kill(score, elite)).filter(|&total| total != 0))
}

/// Official `onDungeonSettle`, on any result: the best kept, the watchers moved, the info resent.
pub fn settle_dungeon(
    world: &mut World,
    player: Entity,
    run: &CrystalLinkRun,
) -> Option<SettleDetail> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::CrystalLink)?;
    let mut detail = read_detail::<CrystalLinkDetailBin>(world, player, activity)?;
    let mut records = detail.levels.iter_mut();
    let record = records.find(|record| record.level_id == run.level_id)?;
    let final_score = run.total_score();
    let is_new_record = record.best_score < final_score;
    if is_new_record {
        record.best_score = final_score;
    }
    let reached = (run.level_id, record.best_score);
    let bests: Vec<u32> = detail.levels.iter().map(|level| level.best_score).collect();
    let total_best = sum(&bests);
    write_detail(world, player, activity, &detail);

    let level_kind = WatcherTriggerType::CrystalLinkLevelScoreReach;
    watcher::report_with(world, player, level_kind, &reached, level_score_step);
    let total_kind = WatcherTriggerType::CrystalLinkTotalMaxScoreReach;
    watcher::report_with(world, player, total_kind, &total_best, |_, total| {
        Some(Step::Set(*total))
    });
    send_info(world, player, activity);

    Some(SettleDetail::CrystalLinkSettleInfo(
        CrystalLinkDungeonSettleInfo {
            level_id: run.level_id,
            difficulty_id: run.difficulty_id,
            final_score,
            is_new_record,
            kill_normal_monster_num: sum(&run.normal_kills),
            kill_elite_monster_num: sum(&run.elite_kills),
            ..CrystalLinkDungeonSettleInfo::default()
        },
    ))
}

/// Official `CrystalLinkLevelScoreReachWatcher`: `param[0]` the level, `param[1]` the score.
fn level_score_step(config: &WatcherConfig, &(level_id, best): &(u32, u32)) -> Option<Step> {
    let reached =
        config.param(0) == Some(level_id) && config.param(1).is_some_and(|target| best >= target);

    reached.then_some(Step::Add(1))
}

/// Official `CrystalLinkDungeonInfoNotify` of the fighting team.
pub fn dungeon_info(run: &CrystalLinkRun) -> CrystalLinkDungeonInfoNotify {
    let team = run.team().cloned().unwrap_or_default();
    let avatar = |member: &CrystalLinkMember| CrystalLinkDungeonAvatarInfo {
        avatar_guid: member.in_dungeon_guid.0,
        is_trial: member.is_trial,
        ..CrystalLinkDungeonAvatarInfo::default()
    };
    let buff = |buff: &CrystalLinkBuff| CrystalLinkBuffInfo {
        cond_buff_id: buff.cond_buff_id,
        effect_buff_id: buff.effect_buff_id,
        ..CrystalLinkBuffInfo::default()
    };

    CrystalLinkDungeonInfoNotify {
        level_id: run.level_id,
        difficulty_id: run.difficulty_id,
        is_upper_part: run.upper_part,
        init_gallery_progress: if run.upper_part {
            0
        } else {
            run.init_gallery_progress
        },
        dungeon_avatar_info_list: team.avatars.iter().map(avatar).collect(),
        buff_info_list: team.buffs.iter().map(buff).collect(),
        ..CrystalLinkDungeonInfoNotify::default()
    }
}

/// Official `forceSetUpDungeonTeam`'s reads before the switch: the open level's run, a live copy.
pub fn team_set_up_check(
    world: &World,
    owner: Entity,
    scene: Entity,
    team_id: u32,
) -> Result<(), Retcode> {
    let Some(ActivityDungeon::CrystalLink(run)) = world.get::<ActivityDungeon>(scene) else {
        return Err(Retcode::FAIL);
    };
    let opening = opening_of_type(world, owner, NewActivityType::CrystalLink);
    let (activity, _) = opening.ok_or(Retcode::FAIL)?;
    let detail = read_detail::<CrystalLinkDetailBin>(world, owner, activity).unwrap_or_default();
    let mut records = detail.levels.iter();
    if !records.any(|record| record.level_id == run.level_id && record.is_open) {
        return Err(Retcode::FAIL);
    }

    let mut probe = run.clone();
    let index = probe.switch_team(team_id, 0).ok_or(Retcode::FAIL)?;
    if alive_guids(world, owner, &probe.teams[index]).is_empty() {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

fn sum(values: &[u32]) -> u32 {
    values
        .iter()
        .fold(0, |total, value| total.saturating_add(*value))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::WorldAvatarView;
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn member(avatar_id: u64, is_trial: bool) -> CrystalLinkMember {
        CrystalLinkMember {
            avatar_id,
            is_trial,
            in_dungeon_guid: Guid(0),
        }
    }

    fn buff(cond_buff_id: u32, effect_buff_id: u32) -> CrystalLinkBuff {
        CrystalLinkBuff {
            cond_buff_id,
            effect_buff_id,
        }
    }

    fn team(avatars: &[CrystalLinkMember], buffs: &[CrystalLinkBuff]) -> CrystalLinkTeam {
        CrystalLinkTeam {
            avatars: avatars.to_vec(),
            buffs: buffs.to_vec(),
        }
    }

    fn two_teams() -> Vec<CrystalLinkTeam> {
        let [first_trial, second_trial] = CRYSTAL_TRIALS;
        vec![
            team(&[member(first_trial.into(), true)], &[buff(1, 4)]),
            team(
                &[
                    member(second_trial.into(), true),
                    member(FORMAL_GUID, false),
                ],
                &[],
            ),
        ]
    }

    fn verify(teams: &[CrystalLinkTeam]) -> Result<(), Retcode> {
        let data = test_pack();
        let level = data.activity().crystal_link.levels.get(CRYSTAL_LEVEL);
        let formal = BTreeMap::from([(FORMAL_GUID, CRYSTAL_FORMAL_AVATAR)]);
        verify_teams(&data, level, teams, &formal)
    }

    #[test]
    fn two_teams_of_lent_trials_formal_avatars_and_offered_buffs_pass() {
        assert_eq!(verify(&two_teams()), Ok(()));
    }

    #[test]
    fn a_team_count_size_or_unknown_avatar_is_refused() {
        let mut one_team = two_teams();
        one_team.pop();
        let mut empty = two_teams();
        empty[1].avatars.clear();
        let mut five = two_teams();
        five[0].avatars = (0..5).map(|guid| member(guid, false)).collect();
        let mut stranger = two_teams();
        stranger[0].avatars.push(member(FORMAL_GUID + 1, false));
        let mut unlent = two_teams();
        unlent[0].avatars[0].avatar_id = 1003;

        for teams in [one_team, empty, five, stranger, unlent] {
            assert_eq!(verify(&teams), Err(Retcode::FAIL), "{teams:?}");
        }
    }

    #[test]
    fn an_avatar_in_both_teams_or_a_repeated_or_unoffered_buff_is_refused() {
        let mut twice = two_teams();
        let shared = twice[0].avatars[0];
        twice[1].avatars.push(shared);
        let mut repeated = two_teams();
        repeated[0].buffs.push(buff(1, 5));
        let mut unoffered_cond = two_teams();
        unoffered_cond[0].buffs = vec![buff(9, 4)];
        let mut unoffered_effect = two_teams();
        unoffered_effect[0].buffs = vec![buff(1, 9)];

        for teams in [twice, repeated, unoffered_cond, unoffered_effect] {
            assert_eq!(verify(&teams), Err(Retcode::FAIL), "{teams:?}");
        }
    }

    #[test]
    fn a_team_adds_each_cond_group_and_each_effect_group_once() {
        let data = test_pack();
        let tables = &data.activity().crystal_link;
        let shared = team(&[], &[buff(1, 4), buff(2, 4), buff(99, 5)]);

        let buffs = team_buffs(tables, &shared, |_| true);

        assert_eq!(
            buffs.groups,
            [
                CRYSTAL_COND_GROUPS[0],
                CRYSTAL_EFFECT_GROUP,
                CRYSTAL_COND_GROUPS[1]
            ]
        );
        assert!(buffs.abilities.is_empty());
    }

    #[test]
    fn a_group_the_pack_lacks_adds_its_rows_ability_instead() {
        let data = test_pack();
        let tables = &data.activity().crystal_link;
        let shared = team(&[], &[buff(1, 4), buff(2, 4)]);
        let is_group = |name: &str| name != CRYSTAL_COND_GROUPS[1];

        let buffs = team_buffs(tables, &shared, is_group);

        assert_eq!(buffs.groups, [CRYSTAL_COND_GROUPS[0], CRYSTAL_EFFECT_GROUP]);
        assert_eq!(buffs.abilities, [CRYSTAL_COND_GROUPS[1]]);
    }

    /// Dead while it carries `Dead`, as the game's life read.
    #[derive(Component)]
    struct Dead;

    fn copy_team(harness: &mut Harness) -> (CrystalLinkTeam, Entity) {
        harness.obtain_avatar(EXPEDITION_AVATARS[0], 1);
        let world = &mut harness.world;
        let avatar = avatar::by_id(world, harness.player, EXPEDITION_AVATARS[0]).unwrap();
        let guid = world.get::<ObjectGuid>(avatar).unwrap().0;
        world.insert_resource(WorldAvatarView {
            life_state: Some(|world, avatar| world.get::<Dead>(avatar).map(|_| LifeState::Dead)),
            ..WorldAvatarView::default()
        });
        let copy = CrystalLinkMember {
            in_dungeon_guid: guid,
            ..member(guid.0, false)
        };
        let unmade = member(0, true);

        (team(&[copy, unmade], &[]), avatar)
    }

    #[test]
    fn only_a_made_living_copy_counts_as_alive() {
        let mut harness = Harness::open(CRYSTAL_LINK);
        let (team, avatar) = copy_team(&mut harness);
        let copy = team.avatars[0].in_dungeon_guid;

        assert_eq!(alive_guids(&harness.world, harness.player, &team), [copy]);
        harness.world.entity_mut(avatar).insert(Dead);
        assert!(alive_guids(&harness.world, harness.player, &team).is_empty());
    }

    #[test]
    fn a_team_set_up_refuses_an_all_dead_team() {
        let mut harness = Harness::open(CRYSTAL_LINK);
        let (alive, avatar) = copy_team(&mut harness);
        let run = CrystalLinkRun {
            level_id: CRYSTAL_LEVEL,
            upper_part: true,
            teams: vec![CrystalLinkTeam::default(), alive],
            ..CrystalLinkRun::default()
        };
        let scene = harness.world.spawn(ActivityDungeon::CrystalLink(run)).id();
        let check = |harness: &Harness, team_id| {
            team_set_up_check(&harness.world, harness.player, scene, team_id)
        };

        assert_eq!(check(&harness, 2), Ok(()));
        assert_eq!(check(&harness, 1), Err(Retcode::FAIL));
        harness.world.entity_mut(avatar).insert(Dead);
        assert_eq!(check(&harness, 2), Err(Retcode::FAIL));
    }

    #[test]
    fn the_login_recalls_only_the_crystal_link_copies() {
        let mut harness = Harness::open(CRYSTAL_LINK);
        harness.obtain_avatar(EXPEDITION_AVATARS[0], 1);
        let world = &mut harness.world;
        let avatar = avatar::by_id(world, harness.player, EXPEDITION_AVATARS[0]).unwrap();
        let guid = world.get::<ObjectGuid>(avatar).unwrap().0;
        let copy = mirror::snapshot(world, harness.player, guid, SnapshotKind::CRYSTAL_LINK);
        let other = mirror::snapshot(world, harness.player, guid, SnapshotKind::ROGUE_ACTIVITY);

        harness.login();

        let held = |guid| mirror::by_guid(&harness.world, harness.player, guid).is_some();
        assert!(!held(copy.unwrap()));
        assert!(held(other.unwrap()));
    }

    #[test]
    fn the_crystal_link_ending_leaves_another_kinds_shared_kind_copy_alone() {
        let mut harness = Harness::open(CRYSTAL_LINK);
        harness.obtain_avatar(EXPEDITION_AVATARS[0], 1);
        let world = &mut harness.world;
        let avatar = avatar::by_id(world, harness.player, EXPEDITION_AVATARS[0]).unwrap();
        let guid = world.get::<ObjectGuid>(avatar).unwrap().0;
        let shared = mirror::snapshot(world, harness.player, guid, SnapshotKind::CRYSTAL_LINK);

        harness.advance_to(UnixMillis(BEGIN.0 + 30 * DAY_MS));

        let phase = harness.record(CRYSTAL_LINK).phase;
        assert_eq!(phase, crate::record::ActivityPhase::Settled);
        assert!(mirror::by_guid(&harness.world, harness.player, shared.unwrap()).is_some());
    }

    #[test]
    fn a_kill_scores_from_the_normal_then_the_elite_map_times_the_ratio() {
        let param = ["21010701:3,21010601:2".to_owned(), "21020201:11".to_owned()];

        assert_eq!(kill_score(&param, 4.0, 21010601), Some((8, false)));
        assert_eq!(kill_score(&param, 2.5, 21010701), Some((7, false)));
        assert_eq!(kill_score(&param, 4.0, 21020201), Some((44, true)));
        assert_eq!(kill_score(&param, 4.0, 1), None);
        assert_eq!(kill_score(&[], 4.0, 21010601), None);
    }

    #[test]
    fn kills_count_for_the_fighting_team_and_a_switch_moves_to_the_other() {
        let mut run = CrystalLinkRun {
            upper_part: true,
            teams: two_teams(),
            ..CrystalLinkRun::default()
        };

        assert_eq!(run.add_kill(10, false), 10);
        assert_eq!(run.switch_team(2, 50), Some(1));
        assert_eq!(run.add_kill(20, true), 30);
        assert_eq!(
            (run.scores, run.normal_kills, run.elite_kills),
            ([10, 20], [1, 0], [0, 1])
        );
        assert_eq!((run.upper_part, run.init_gallery_progress), (false, 50));
        assert_eq!(run.switch_team(0, 0), None);
        assert_eq!(run.switch_team(3, 0), None);
        assert!(!run.upper_part);
    }

    #[test]
    fn a_level_opens_by_its_exec_day_or_else_its_open_day() {
        let row = |level_id, open_day| CrystalLinkLevelRow {
            level_id,
            open_day,
            ..CrystalLinkLevelRow::default()
        };
        let exec = |open_day, level: &str| ActivityDayExec {
            activity_id: CRYSTAL_LINK,
            open_day,
            exec_type: OPEN_LEVEL,
            param: vec![level.to_owned()],
        };
        let execs = [exec(3, "1"), exec(2, "1"), exec(1, "x")];

        assert_eq!(open_day(&execs, &row(1, 5)), 2);
        assert_eq!(open_day(&execs, &row(2, 4)), 4);
    }

    #[test]
    fn the_start_lists_the_schedules_levels_open_from_their_day() {
        let mut harness = Harness::open(CRYSTAL_LINK);

        let detail = read_detail::<CrystalLinkDetailBin>(
            &harness.world,
            harness.player,
            ActivityId(CRYSTAL_LINK),
        );
        let levels: Vec<(u32, bool)> = detail
            .unwrap()
            .levels
            .iter()
            .map(|level| (level.level_id, level.is_open))
            .collect();
        assert_eq!(levels, [(CRYSTAL_LEVEL, true), (CRYSTAL_LATE_LEVEL, false)]);

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let Some(Detail::CrystalLinkInfo(info)) = infos
            .last()
            .and_then(|notify| notify.activity_info.clone()?.detail)
        else {
            panic!("no crystal link info in {infos:?}");
        };
        let open: Vec<bool> = info
            .level_info_list
            .iter()
            .map(|level| level.is_open)
            .collect();
        assert_eq!(open, [true, true]);
    }

    fn enter_req(level_id: u32, difficulty_id: u32) -> CrystalLinkEnterDungeonReq {
        let info = |team: &CrystalLinkTeam| {
            let bin = team_bin(team);
            team_info(&bin)
        };
        CrystalLinkEnterDungeonReq {
            level_id,
            difficulty_id,
            team_info_list: two_teams_held().iter().map(info).collect(),
            ..CrystalLinkEnterDungeonReq::default()
        }
    }

    fn two_teams_held() -> Vec<CrystalLinkTeam> {
        let [first_trial, second_trial] = CRYSTAL_TRIALS;
        vec![
            team(&[member(first_trial.into(), true)], &[buff(1, 4)]),
            team(&[member(second_trial.into(), true)], &[buff(2, 5)]),
        ]
    }

    #[test]
    fn an_entry_needs_an_open_level_and_the_schedules_difficulty() {
        let harness = Harness::open(CRYSTAL_LINK);
        let start = |req| start_crystal_link(&harness.world, harness.player, &req);

        let started = start(enter_req(CRYSTAL_LEVEL, CRYSTAL_DIFFICULTY)).unwrap();
        assert_eq!(started.dungeon_id, CRYSTAL_DUNGEON);
        assert_eq!(started.revise_level, Some(CRYSTAL_DUNGEON_LEVEL));
        let ActivityDungeon::CrystalLink(run) = started.context else {
            panic!("not a crystal link run");
        };
        assert_eq!(
            (run.level_id, run.upper_part, run.teams.len()),
            (CRYSTAL_LEVEL, true, 2)
        );

        assert_eq!(
            start(enter_req(CRYSTAL_LATE_LEVEL, CRYSTAL_DIFFICULTY)).unwrap_err(),
            Retcode::FAIL
        );
        assert_eq!(
            start(enter_req(CRYSTAL_LEVEL, 9)).unwrap_err(),
            Retcode::FAIL
        );
        let closed = Harness::new();
        let req = enter_req(CRYSTAL_LEVEL, CRYSTAL_DIFFICULTY);
        assert_eq!(
            start_crystal_link(&closed.world, closed.player, &req).unwrap_err(),
            Retcode::ACTIVITY_CLOSE
        );
    }

    #[test]
    fn the_settle_keeps_the_best_moves_the_watchers_and_lists_the_kills() {
        let mut harness = Harness::open(CRYSTAL_LINK);
        let mut run = CrystalLinkRun {
            level_id: CRYSTAL_LEVEL,
            upper_part: true,
            teams: two_teams_held(),
            ..CrystalLinkRun::default()
        };
        remember_entry(&mut harness.world, harness.player, &run);
        run.add_kill(300, false);
        run.switch_team(2, 0);
        run.add_kill(300, true);

        let settle = |harness: &mut Harness, run: &CrystalLinkRun| {
            let detail = settle_dungeon(&mut harness.world, harness.player, run);
            harness.settle();
            match detail {
                Some(SettleDetail::CrystalLinkSettleInfo(info)) => info,
                other => panic!("no crystal link settle: {other:?}"),
            }
        };
        let first = settle(&mut harness, &run);
        assert_eq!((first.final_score, first.is_new_record), (600, true));
        assert_eq!(
            (first.kill_normal_monster_num, first.kill_elite_monster_num),
            (1, 1)
        );
        assert_eq!(harness.watcher_cur(CRYSTAL_LEVEL_WATCHER), 1);
        assert_eq!(harness.watcher_cur(CRYSTAL_TOTAL_WATCHER), 600);

        run.scores = [100, 0];
        let lower = settle(&mut harness, &run);
        assert_eq!((lower.final_score, lower.is_new_record), (100, false));
        assert_eq!(harness.watcher_cur(CRYSTAL_LEVEL_WATCHER), 1);
        assert_eq!(harness.watcher_cur(CRYSTAL_TOTAL_WATCHER), 600);
        let detail = read_detail::<CrystalLinkDetailBin>(
            &harness.world,
            harness.player,
            ActivityId(CRYSTAL_LINK),
        )
        .unwrap();
        assert_eq!(detail.levels[0].best_score, 600);
        assert_eq!(detail.levels[0].teams.len(), 2);
    }
}
