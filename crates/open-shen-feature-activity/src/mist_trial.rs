//! Official `MistTrialActivity`: its levels, the entry checks and the gallery settle record.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::mirror::SnapshotKind;
use open_shen_player_core::avatar::{self, TrialAvatar, TrialGrant, TrialId, trial};
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::mist_trial_select_avatar_and_enter_dungeon_req::{
    SelectAvatarIndex, select_avatar_index::Detail as Pick,
};
use open_shen_proto::game::{
    AvatarType, MistTrialActivityDetailInfo, MistTrialBestAvatar, MistTrialLevelData,
    MistTrialSelectAvatarAndEnterDungeonReq, MistTrialSettleNotify,
};
use open_shen_resources::{
    ActivityCondRow, ActivityMistTrialLevelRow, ExhibitionServerTrigger, NewActivityActionType,
    NewActivityType, ResourcePack, TypeName, WatcherTriggerType,
};
use open_shen_types::{AvatarId, DungeonId, Guid, Retcode, Uid};
use tracing::warn;

use crate::calendar::schedule_day_index;
use crate::cond_exec::{CondAction, met_actions};
use crate::dungeon_context::{ActivityDungeon, DungeonStart, opening_of_type};
use crate::exhibition;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::index::ActivityIndex;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{MistTrialBestAvatarBin, MistTrialDetailBin, MistTrialLevelBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::send_to;

/// Official's select avatar vec size limit, a team's four.
const MAX_PICKS: usize = 4;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    on_daily_refresh: send_info,
    detail,
    lends: Some(SnapshotKind::MIST_TRIAL_ACTIVITY),
    ..ActivityKind::base(NewActivityType::Misttrial)
};

/// Official `MistTrialSelectAvatarIndex`, in request order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MistTrialPick {
    /// An `ActivityMistTrialAvatarDataExcelConfigData` id.
    Trial(u32),
    Formal(Guid),
}

/// What the dungeon lends for one pick: a trial avatar, or a mirror of a formal one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MistTrialLend {
    Trial(TrialId),
    Formal(Guid),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MistTrialSettle {
    /// Official `GALLERY_STOP_LUA_INTERRUPT_SUCCESS`.
    pub success: bool,
    pub duration_s: u32,
    /// The lent team, as the settle notify shows it.
    pub team: Vec<MistTrialBestAvatar>,
    /// Official `getMistTrialStrongestBlow`, from the dungeon's fight statistics.
    pub strongest_blow: u32,
    /// The avatar that dealt it, none when it is no longer held.
    pub best_hit: Option<MistTrialBestAvatar>,
    /// Official `getMistTrialDamageBeared`.
    pub damage_borne: u32,
    pub burst_count: u32,
    /// Official `getMistTrialElementReactionCount`, by reaction code.
    pub reaction_counts: BTreeMap<u32, u32>,
}

/// Official `MistTrialStatUpdateEvent`: one stat of a mist trial dungeon moved for the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatDelta {
    pub dungeon: DungeonId,
    pub stat_id: u32,
    pub delta: u32,
}

/// Official `FinishMistTrialDungeonEvent`: a won dungeon and the player's stat values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedWithStats {
    pub dungeon: DungeonId,
    pub stats: BTreeMap<u32, u32>,
}

/// Official `OrderingType`, `FINISH_DUNGEON_WITH_MIST_TRIAL_STAT`'s `param[3]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StatOrdering {
    Less,
    Equal,
    Greater,
    LessOrEqual,
    GreaterOrEqual,
}

impl StatOrdering {
    fn from_code(code: u32) -> Option<Self> {
        let ordering = match code {
            0 => Self::Less,
            1 => Self::Equal,
            2 => Self::Greater,
            3 => Self::LessOrEqual,
            4 => Self::GreaterOrEqual,
            _ => return None,
        };
        Some(ordering)
    }

    /// Whether `value` stands this way to the watcher's `target`.
    fn holds(self, value: u32, target: u32) -> bool {
        match self {
            Self::Less => value < target,
            Self::Equal => value == target,
            Self::Greater => value > target,
            Self::LessOrEqual => value <= target,
            Self::GreaterOrEqual => value >= target,
        }
    }
}

/// Official `success_times == 1`: a first win replaces every held best.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Win {
    First,
    Repeat,
}

/// Official `is_shortest_duration` and the best hit's test: which bests a win replaces.
#[derive(Clone, Copy, Debug)]
struct Beaten {
    shortest: bool,
    strongest_blow: bool,
}

/// The player's avatars a pick reads.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    pub formal: BTreeMap<Guid, AvatarId>,
    /// Avatar ids of trial avatars lent for anything but the mist trial.
    pub foreign_trials: BTreeSet<AvatarId>,
}

/// Official `findOpenningActivity<MistTrialActivity>`: an opening `MISTTRIAL` record's schedule.
pub fn opening_schedule(world: &World, player: Entity) -> Option<ActivityScheduleId> {
    let activities = world.get::<Activities>(player)?;
    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let is_mist_trial = |id: u32| {
        data.activity()
            .activities
            .get(id)
            .is_some_and(|row| row.activity_type.known() == Some(NewActivityType::Misttrial))
    };

    activities
        .iter()
        .find(|(id, record)| record.is_opening(now) && is_mist_trial(id.0))
        .map(|(_, record)| record.schedule_id)
}

/// Official `findLevelIdByScheduleIdAndDungeonId`, then the level row by its id.
pub fn level(
    data: &ResourcePack,
    schedule: ActivityScheduleId,
    dungeon: DungeonId,
) -> Option<&ActivityMistTrialLevelRow> {
    data.activity()
        .mist_trial_levels
        .iter()
        .find(|row| row.schedule_id == schedule.0 && row.dungeon_id == dungeon)
}

/// Official `onMistTrialSelectAvatarAndEnterDungeonReq`'s checks; `owner` is the world's.
pub fn start_mist_trial(
    world: &World,
    player: Entity,
    owner: Uid,
    req: &MistTrialSelectAvatarAndEnterDungeonReq,
) -> Result<DungeonStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Misttrial);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let data = world.resource::<GameData>().0.clone();
    let level = data.activity().mist_trial_levels.get(req.trial_id);
    let level = level.filter(|level| level.schedule_id == schedule.0);
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let opened = opened_levels(world, player, activity);
    let level = level
        .filter(|level| is_open(level, day, opened.as_deref()))
        .ok_or(Retcode::FAIL)?;

    let picks = picks_of(req)?;
    let lends = check_picks(&data, level, &picks, &held(world, player))?;
    Ok(DungeonStart {
        dungeon_id: level.dungeon_id,
        context: ActivityDungeon::MistTrial {
            level_id: level.id,
            lends,
        },
        revise_level: None,
    })
}

/// Official `isTrialLevelOpen`; `None` (no level execs) lets the row's `openDay` stand in.
fn is_open(level: &ActivityMistTrialLevelRow, day: u32, opened: Option<&[u32]>) -> bool {
    match opened {
        Some(opened) => opened.contains(&level.id),
        None => day >= level.open_day,
    }
}

/// The levels the exec opened, `None` when no cond of the activity carries the exec.
fn opened_levels(world: &World, player: Entity, activity: ActivityId) -> Option<Vec<u32>> {
    let data = world.resource::<GameData>().0.clone();
    let conds = world.resource::<ActivityIndex>().activity_conds(activity);
    let rows = conds
        .iter()
        .filter_map(|cond| data.activity().conds.get(cond.0));
    if !carries_level_exec(rows) {
        return None;
    }

    let detail = read_detail::<MistTrialDetailBin>(world, player, activity);
    Some(
        detail
            .map(|detail| detail.opened_levels)
            .unwrap_or_default(),
    )
}

fn carries_level_exec<'a>(rows: impl IntoIterator<Item = &'a ActivityCondRow>) -> bool {
    let mut execs = rows
        .into_iter()
        .flat_map(|row| row.meet_exec.iter().chain(&row.expire_exec));
    let level_exec = TypeName::Known(NewActivityActionType::OpenMistTrialDungeonChallenge);

    execs.any(|exec| exec.exec_type == level_exec)
}

/// Official `OPEN_MIST_TRIAL_DUNGEON_CHALLENGE`: `openLevel` each, then the info; a foreign stops.
pub(crate) fn open_levels(world: &mut World, player: Entity, activity: ActivityId, levels: &[u32]) {
    let Some(schedule) = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity))
        .map(|record| record.schedule_id)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let mut detail = read_detail::<MistTrialDetailBin>(world, player, activity).unwrap_or_default();

    let opened = open_in_detail(&data, schedule, &mut detail, levels);
    write_detail(world, player, activity, &detail);
    match opened {
        Ok(()) => send_info(world, player, activity),
        Err(level_id) => {
            warn!("activity {activity:?}: mist trial level {level_id} is not of its schedule");
        }
    }
}

/// A record whose level conds were met before their exec was known opens their levels.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(schedule) = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity))
        .map(|record| record.schedule_id)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let mut detail = read_detail::<MistTrialDetailBin>(world, player, activity).unwrap_or_default();
    let before = detail.opened_levels.len();

    for action in met_actions(world, player, activity) {
        if let CondAction::OpenMistTrialLevels(levels) = action {
            // The exec's own run already warned of a foreign level.
            let _ = open_in_detail(&data, schedule, &mut detail, &levels);
        }
    }

    if detail.opened_levels.len() != before {
        write_detail(world, player, activity, &detail);
    }
}

/// Opens `levels` in order, stopping at the first not of `schedule`, which comes back.
fn open_in_detail(
    data: &ResourcePack,
    schedule: ActivityScheduleId,
    detail: &mut MistTrialDetailBin,
    levels: &[u32],
) -> Result<(), u32> {
    for &level_id in levels {
        let row = data.activity().mist_trial_levels.get(level_id);
        if !row.is_some_and(|row| row.schedule_id == schedule.0) {
            return Err(level_id);
        }
        if let Err(at) = detail.opened_levels.binary_search(&level_id) {
            detail.opened_levels.insert(at, level_id);
        }
    }

    Ok(())
}

/// The trial list when it has any, else the index list; an index without a detail is `FAIL`.
fn picks_of(req: &MistTrialSelectAvatarAndEnterDungeonReq) -> Result<Vec<MistTrialPick>, Retcode> {
    if !req.select_trial_avatar_id_list.is_empty() {
        let trials = req.select_trial_avatar_id_list.iter().copied();
        return Ok(trials.map(MistTrialPick::Trial).collect());
    }

    let pick = |index: &SelectAvatarIndex| match index.detail {
        Some(Pick::MistTrialAvatarId(id)) => Ok(MistTrialPick::Trial(id)),
        Some(Pick::FormalAvatarGuid(guid)) => Ok(MistTrialPick::Formal(Guid(guid))),
        None => Err(Retcode::FAIL),
    };
    req.select_avatar_index_list.iter().map(pick).collect()
}

fn held(world: &World, player: Entity) -> Held {
    let guid_of = |avatar_id: AvatarId| {
        let avatar = avatar::by_id(world, player, avatar_id)?;
        Some((world.get::<ObjectGuid>(avatar)?.0, avatar_id))
    };
    let formal = avatar::ids(world, player).into_iter().filter_map(guid_of);
    let foreign = |(_, avatar): (Guid, Entity)| {
        let grant = world.get::<TrialAvatar>(avatar)?.grant;
        let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
        (grant != TrialGrant::MistTrial).then_some(avatar_id)
    };
    let foreign_trials = trial::trial_avatars(world, player)
        .into_iter()
        .filter_map(foreign);

    Held {
        formal: formal.collect(),
        foreign_trials: foreign_trials.collect(),
    }
}

/// The picks' checks after the level's; the lends in pick order.
pub(crate) fn check_picks(
    data: &ResourcePack,
    level: &ActivityMistTrialLevelRow,
    picks: &[MistTrialPick],
    held: &Held,
) -> Result<Vec<MistTrialLend>, Retcode> {
    if picks.is_empty() || picks.len() > MAX_PICKS {
        return Err(Retcode::FAIL);
    }
    let trials = level_trials(data, level);
    let mut taken = BTreeSet::new();

    let lend = |pick: &MistTrialPick| {
        let (lend, avatar_id) = match *pick {
            MistTrialPick::Trial(id) => {
                let (trial_id, avatar_id) = trials.get(&id).copied().ok_or(Retcode::FAIL)?;
                if held.foreign_trials.contains(&avatar_id) {
                    return Err(Retcode::MIST_TRIAL_ALREADY_USING_TRIAL_AVATAR);
                }
                (MistTrialLend::Trial(trial_id), avatar_id)
            }
            MistTrialPick::Formal(guid) => {
                if guid == Guid(0) {
                    return Err(Retcode::FAIL);
                }
                let avatar_id = held.formal.get(&guid).copied();
                let avatar_id = avatar_id.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
                if !trials.values().any(|(_, trial)| *trial == avatar_id) {
                    return Err(Retcode::FAIL);
                }
                (MistTrialLend::Formal(guid), avatar_id)
            }
        };
        if !taken.insert(avatar_id) {
            return Err(Retcode::FAIL);
        }
        Ok(lend)
    };
    picks.iter().map(lend).collect()
}

/// Official `mist_trial_avatar_id_map`: the level's picks of its own schedule with a trial row.
fn level_trials(
    data: &ResourcePack,
    level: &ActivityMistTrialLevelRow,
) -> BTreeMap<u32, (TrialId, AvatarId)> {
    let mist_avatars = &data.activity().mist_trial_avatars;
    let stands_for = |id: &u32| {
        let row = mist_avatars.get(*id)?;
        let row = (row.schedule_id == level.schedule_id).then_some(row)?;
        let trial = data.avatar().trials.get(row.trial_avatar_id)?;
        Some((*id, (TrialId(row.trial_avatar_id), trial.avatar_id())))
    };

    level
        .trial_avatar_id_list
        .iter()
        .filter_map(stands_for)
        .collect()
}

/// Official `settleExhibitonData`'s level record, then `sendMistTrialSettleNotify`.
pub fn gallery_settled(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
    settle: &MistTrialSettle,
) {
    let opening = opening_of_type(world, player, NewActivityType::Misttrial);
    let Some((activity, schedule)) = opening else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(level) = level(&data, schedule, dungeon) else {
        return;
    };

    let detail = read_detail::<MistTrialDetailBin>(world, player, activity);
    let mut detail = detail.unwrap_or_default();
    let record = detail.levels.entry(level.id).or_default();
    if settle.success {
        let now = world.resource::<WallClock>().now();
        if record.first_pass_time == 0 {
            record.first_pass_time = u32::try_from(now.as_secs()).unwrap_or(u32::MAX);
        }
        record.success_times += 1;
        let win = win_of(world, player, level.dungeon_id, record);
        let beaten = settle_exhibitions(world, player, level.dungeon_id, win, record, settle);
        if beaten.shortest {
            record.shortest_success_s = settle.duration_s;
            record.best_avatars = settle.team.iter().map(to_bin).collect();
        }
        if beaten.strongest_blow {
            record.strongest_blow = settle.strongest_blow;
            record.best_hit_avatar = settle.best_hit.as_ref().map(to_bin);
        }
    }
    let notify = MistTrialSettleNotify {
        dungeon_scene_id: level.dungeon_id.0,
        first_pass_time: record.first_pass_time,
        best_avatar_list: record.best_avatars.iter().map(from_bin).collect(),
        best_hit_avatar: Some(best_hit(record.best_hit_avatar.as_ref())),
        ..MistTrialSettleNotify::default()
    };
    if settle.success {
        write_detail(world, player, activity, &detail);
    }

    send_to(world, player, notify);
}

/// Official `success_times == 1`, or a record older than the dungeon's success count, still 0.
fn win_of(world: &World, player: Entity, dungeon: DungeonId, record: &MistTrialLevelBin) -> Win {
    let success = ExhibitionServerTrigger::MistTrialSuccess;
    let unseen = exhibition::server_accumulable_unset(world, player, dungeon.0, success);
    if record.success_times == 1 || unseen {
        Win::First
    } else {
        Win::Repeat
    }
}

/// Official `settleExhibitonData`'s writes; a key naming no id tests against the record instead.
fn settle_exhibitions(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
    win: Win,
    record: &MistTrialLevelBin,
    settle: &MistTrialSettle,
) -> Beaten {
    use ExhibitionServerTrigger as Trigger;
    let param = dungeon.0;
    let first = win == Win::First;
    let held =
        |world: &World, trigger| exhibition::server_replaceable(world, player, param, trigger);

    let shortest = Trigger::MistTrialShortestSuccessTime;
    let held_shortest = held(world, shortest).unwrap_or(record.shortest_success_s);
    let beat_shortest = first || held_shortest > settle.duration_s;
    if beat_shortest {
        exhibition::set_server_replaceable(world, player, param, shortest, settle.duration_s);
    }
    let damage = Trigger::MistTrialLeastTakeDamage;
    if first || held(world, damage).is_some_and(|held| held > settle.damage_borne) {
        exhibition::set_server_replaceable(world, player, param, damage, settle.damage_borne);
    }
    let blow = Trigger::MistTrialStrongestBlow;
    let held_blow = held(world, blow).unwrap_or(record.strongest_blow);
    let beat_blow = first || held_blow < settle.strongest_blow;
    if beat_blow {
        exhibition::set_server_max_replaceable(world, player, param, blow, settle.strongest_blow);
    }

    let bursts = Trigger::MistTrialElementBurstCount;
    let success = Trigger::MistTrialSuccess;
    exhibition::set_server_max_reactions(world, player, param, &settle.reaction_counts);
    exhibition::set_server_max_replaceable(world, player, param, bursts, settle.burst_count);
    exhibition::add_server_accumulable(world, player, param, success, 1);

    Beaten {
        shortest: beat_shortest,
        strongest_blow: beat_blow,
    }
}

/// Official `onMistTrialDungeonSettle`: an open level's try, then a win's stats to the watchers.
pub fn dungeon_settled(
    world: &mut World,
    player: Entity,
    level_id: u32,
    success: bool,
    stats: BTreeMap<u32, u32>,
) {
    let opening = opening_of_type(world, player, NewActivityType::Misttrial);
    let Some((activity, schedule)) = opening else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(level) = data.activity().mist_trial_levels.get(level_id) else {
        return;
    };
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let opened = opened_levels(world, player, activity);
    if level.schedule_id != schedule.0 || !is_open(level, day, opened.as_deref()) {
        return;
    }

    let detail = read_detail::<MistTrialDetailBin>(world, player, activity);
    let mut detail = detail.unwrap_or_default();
    detail.levels.entry(level_id).or_default().try_times += 1;
    write_detail(world, player, activity, &detail);
    if success {
        let kind = WatcherTriggerType::FinishDungeonWithMistTrialStat;
        let finished = FinishedWithStats {
            dungeon: level.dungeon_id,
            stats,
        };
        watcher::report_with(world, player, kind, &finished, finish_stat_step);
    }
}

/// Official `triggerMistTrialStatUpdate` for `DUNGEON_MIST_TRIAL_STAT`.
pub fn report_stat(world: &mut World, player: Entity, delta: StatDelta) {
    let kind = WatcherTriggerType::DungeonMistTrialStat;
    watcher::report_with(world, player, kind, &delta, stat_step);
}

/// Official `MistTrialDungeonStatWatcher`: `param[0]` the dungeon, `param[1]` the stat.
fn stat_step(config: &WatcherConfig, delta: &StatDelta) -> Option<Step> {
    let matches =
        config.param(0) == Some(delta.dungeon.0) && config.param(1) == Some(delta.stat_id);
    matches.then_some(Step::Add(delta.delta))
}

/// Official `FinishDungeonMistTrialStatWatcher`: dungeon, stat, value, then `OrderingType`.
fn finish_stat_step(config: &WatcherConfig, finished: &FinishedWithStats) -> Option<Step> {
    if config.param(0) != Some(finished.dungeon.0) {
        return None;
    }
    let stat_id = config.param(1)?;
    let target = config.param(2)?;
    let ordering = StatOrdering::from_code(config.param(3)?)?;

    let value = finished.stats.get(&stat_id).copied().unwrap_or(0);
    ordering.holds(value, target).then_some(Step::Add(1))
}

fn to_bin(avatar: &MistTrialBestAvatar) -> MistTrialBestAvatarBin {
    MistTrialBestAvatarBin {
        avatar_id: avatar.avatar_id,
        avatar_type: u32::try_from(avatar.avatar_type.0).unwrap_or_default(),
        costume_id: avatar.costume_id,
        ..MistTrialBestAvatarBin::default()
    }
}

fn from_bin(bin: &MistTrialBestAvatarBin) -> MistTrialBestAvatar {
    MistTrialBestAvatar {
        avatar_id: bin.avatar_id,
        avatar_type: AvatarType(i32::try_from(bin.avatar_type).unwrap_or_default()),
        costume_id: bin.costume_id,
        ..MistTrialBestAvatar::default()
    }
}

/// An empty avatar when none is kept, as official always fills the field.
fn best_hit(bin: Option<&MistTrialBestAvatarBin>) -> MistTrialBestAvatar {
    bin.map(from_bin).unwrap_or_default()
}

/// Official `toClient`: every level row of the record's schedule.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let (schedule, begin) = (record.schedule_id, record.begin);
    let records = read_detail::<MistTrialDetailBin>(world, player, activity)?;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let opened = opened_levels(world, player, activity);
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();

    let level_data = |level: &ActivityMistTrialLevelRow| {
        let record = records.levels.get(&level.id);
        MistTrialLevelData {
            level_id: level.id,
            is_open: is_open(level, day, opened.as_deref()),
            open_time: begin_secs_by_open_day(level.open_day, begin, rules),
            first_pass_time: record.map_or(0, |record| record.first_pass_time),
            best_avatar_list: record
                .map(|record| record.best_avatars.iter().map(from_bin).collect())
                .unwrap_or_default(),
            best_hit_avatar: Some(best_hit(
                record.and_then(|record| record.best_hit_avatar.as_ref()),
            )),
            ..MistTrialLevelData::default()
        }
    };
    let levels = data.activity().mist_trial_levels.iter();
    let trial_level_data_list = levels
        .filter(|level| level.schedule_id == schedule.0)
        .map(level_data)
        .collect();

    Some(Detail::MistTrialActivityInfo(MistTrialActivityDetailInfo {
        trial_level_data_list,
        ..MistTrialActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::ActivityCondExec;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::exhibition::{ExhibitionValue, set_server_replaceable, value};
    use crate::ids::ExhibitionId;
    use crate::testing::{
        BANNER, BEGIN, DAY_MS, Harness, MIST_TRIAL, MIST_TRIAL_AVATARS, MIST_TRIAL_BLOW,
        MIST_TRIAL_BURSTS, MIST_TRIAL_DAMAGE, MIST_TRIAL_DUNGEON, MIST_TRIAL_LATE_DUNGEON,
        MIST_TRIAL_LATE_LEVEL, MIST_TRIAL_LEVEL, MIST_TRIAL_NO_TRIAL, MIST_TRIAL_OTHER_SCHEDULE,
        MIST_TRIAL_PICKS, MIST_TRIAL_REACTIONS, MIST_TRIAL_SHORTEST, MIST_TRIAL_SUCCESS,
        MIST_TRIAL_TRIALS, NOW, UID, activity_tables, add_day_one_cond, cond_exec, entry,
        test_pack,
    };

    const FIRST: u32 = MIST_TRIAL_PICKS[0];
    const SECOND: u32 = MIST_TRIAL_PICKS[1];
    const FORMAL: Guid = Guid(5);

    fn req(trial_id: u32, picks: Vec<u32>) -> MistTrialSelectAvatarAndEnterDungeonReq {
        MistTrialSelectAvatarAndEnterDungeonReq {
            trial_id,
            select_trial_avatar_id_list: picks,
            ..MistTrialSelectAvatarAndEnterDungeonReq::default()
        }
    }

    fn start(
        harness: &Harness,
        owner: Uid,
        req: &MistTrialSelectAvatarAndEnterDungeonReq,
    ) -> Result<DungeonStart, Retcode> {
        start_mist_trial(&harness.world, harness.player, owner, req)
    }

    fn levels(harness: &Harness) -> Vec<MistTrialLevelData> {
        let detail = (KIND.detail)(&harness.world, harness.player, ActivityId(MIST_TRIAL));
        let Some(Detail::MistTrialActivityInfo(detail)) = detail else {
            panic!("no mist trial detail");
        };
        detail.trial_level_data_list
    }

    fn best(avatar_id: u32) -> MistTrialBestAvatar {
        MistTrialBestAvatar {
            avatar_id,
            avatar_type: AvatarType::TRIAL,
            ..MistTrialBestAvatar::default()
        }
    }

    fn settle(
        harness: &mut Harness,
        success: bool,
        duration_s: u32,
        team: Vec<MistTrialBestAvatar>,
    ) -> MistTrialSettleNotify {
        let settle = MistTrialSettle {
            success,
            duration_s,
            team,
            ..MistTrialSettle::default()
        };
        let player = harness.player;
        gallery_settled(&mut harness.world, player, MIST_TRIAL_DUNGEON, &settle);
        harness.settle();
        let mut sent = harness.sent_of::<MistTrialSettleNotify>();
        assert_eq!(sent.len(), 1);
        sent.remove(0)
    }

    fn held_formal(avatar: AvatarId) -> Held {
        Held {
            formal: BTreeMap::from([(FORMAL, avatar)]),
            ..Held::default()
        }
    }

    fn check(picks: &[MistTrialPick], held: &Held) -> Result<Vec<MistTrialLend>, Retcode> {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let level = data
            .activity()
            .mist_trial_levels
            .get(MIST_TRIAL_LEVEL)
            .unwrap();
        check_picks(&data, level, picks, held)
    }

    #[test]
    fn opening_schedule_finds_an_opening_mist_trial_record_only() {
        let mut harness = Harness::open(BANNER);
        assert_eq!(opening_schedule(&harness.world, harness.player), None);

        let later = UnixMillis(BEGIN.0 + 40 * DAY_MS);
        let closed = entry(2, MIST_TRIAL, later, UnixMillis(later.0 + DAY_MS));
        harness.apply_next(vec![closed]);
        assert_eq!(opening_schedule(&harness.world, harness.player), None);

        let open = entry(3, MIST_TRIAL, BEGIN, UnixMillis(BEGIN.0 + 30 * DAY_MS));
        harness.apply_next(vec![open]);
        assert_eq!(
            opening_schedule(&harness.world, harness.player),
            Some(ActivityScheduleId(3))
        );
    }

    #[test]
    fn level_reads_the_row_of_the_schedule_and_dungeon() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();

        let found = level(&data, ActivityScheduleId(1), MIST_TRIAL_DUNGEON);
        let other_schedule = level(&data, ActivityScheduleId(3), MIST_TRIAL_DUNGEON);
        let other_dungeon = level(&data, ActivityScheduleId(1), DungeonId(9999));

        assert_eq!(found.map(|row| row.id), Some(MIST_TRIAL_LEVEL));
        assert!(other_schedule.is_none());
        assert!(other_dungeon.is_none());
    }

    #[test]
    fn the_detail_lists_the_schedules_levels_open_from_their_day() {
        let mut harness = Harness::open(MIST_TRIAL);
        let begin_s = u32::try_from(BEGIN.as_secs()).unwrap();
        let late_open_s = begin_s + 2 * 86_400;

        let shown = levels(&harness);
        let summary: Vec<_> = shown
            .iter()
            .map(|level| (level.level_id, level.is_open, level.open_time))
            .collect();
        assert_eq!(
            summary,
            [
                (MIST_TRIAL_LEVEL, true, begin_s),
                (MIST_TRIAL_LATE_LEVEL, false, late_open_s),
            ]
        );
        assert!(shown.iter().all(|level| level.best_hit_avatar.is_some()));

        harness.advance_to(UnixMillis(BEGIN.0 + 2 * DAY_MS + 3_600_000));
        let late = levels(&harness)
            .into_iter()
            .find(|level| level.level_id == MIST_TRIAL_LATE_LEVEL);
        assert!(late.is_some_and(|level| level.is_open));
    }

    #[test]
    fn a_level_opens_by_its_exec_where_the_activity_has_one_else_from_its_day() {
        let data = test_pack();
        let late = data
            .activity()
            .mist_trial_levels
            .get(MIST_TRIAL_LATE_LEVEL)
            .unwrap();

        let by_day = [2, 3].map(|day| is_open(late, day, None));
        let by_exec =
            [&[][..], &[MIST_TRIAL_LATE_LEVEL][..]].map(|opened| is_open(late, 0, Some(opened)));

        assert_eq!(by_day, [false, true]);
        assert_eq!(by_exec, [false, true]);
    }

    #[test]
    fn only_a_cond_carrying_the_level_exec_makes_the_levels_wait_for_it() {
        let exec = |name: NewActivityActionType| ActivityCondExec {
            exec_type: TypeName::Known(name),
            param: vec!["1".to_owned()],
        };
        let with = ActivityCondRow {
            meet_exec: vec![exec(NewActivityActionType::OpenMistTrialDungeonChallenge)],
            ..ActivityCondRow::default()
        };
        let without = ActivityCondRow {
            meet_exec: vec![exec(NewActivityActionType::AcceptQuest)],
            ..ActivityCondRow::default()
        };

        assert!(carries_level_exec([&without, &with]));
        assert!(!carries_level_exec([&without]));
    }

    #[test]
    fn the_level_exec_opens_the_schedules_levels_and_stops_at_a_foreign_one() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, activity) = (harness.player, ActivityId(MIST_TRIAL));

        let foreign = [MIST_TRIAL_LATE_LEVEL, 999, MIST_TRIAL_LEVEL];
        open_levels(&mut harness.world, player, activity, &foreign);
        harness.settle();
        let stopped = harness.sent_of::<ActivityInfoNotify>().len();
        open_levels(&mut harness.world, player, activity, &[MIST_TRIAL_LEVEL]);
        harness.settle();

        let detail = read_detail::<MistTrialDetailBin>(&harness.world, player, activity);
        let opened = detail.unwrap().opened_levels;
        assert_eq!(stopped, 0);
        assert_eq!(opened, [MIST_TRIAL_LEVEL, MIST_TRIAL_LATE_LEVEL]);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
    }

    #[test]
    fn a_record_whose_level_conds_met_before_their_exec_ran_opens_them_on_login() {
        let mut tables = activity_tables();
        let open = cond_exec(
            NewActivityActionType::OpenMistTrialDungeonChallenge,
            MIST_TRIAL_LEVEL,
            Some(MIST_TRIAL_LATE_LEVEL),
        );
        add_day_one_cond(&mut tables, MIST_TRIAL, 5_022_001, vec![open]);
        let mut pack = test_pack();
        pack.set_activity(tables);
        let mut harness = Harness::open_in(MIST_TRIAL, pack);
        let as_skipped_exec = |world: &mut World, player: Entity| {
            let activity = ActivityId(MIST_TRIAL);
            write_detail(world, player, activity, &MistTrialDetailBin::default());
        };

        harness.relog_with(as_skipped_exec);

        let shown = levels(&harness);
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|level| level.is_open));
    }

    #[test]
    fn a_start_refuses_a_closed_activity_another_world_and_a_shut_level() {
        let closed = Harness::new();
        let open = Harness::open(MIST_TRIAL);
        let picks = vec![FIRST];

        let no_activity = start(&closed, UID, &req(MIST_TRIAL_LEVEL, picks.clone()));
        let guest = start(&open, Uid(2), &req(MIST_TRIAL_LEVEL, picks.clone()));
        let shut = start(&open, UID, &req(MIST_TRIAL_LATE_LEVEL, picks.clone()));
        let other_schedule = start(&open, UID, &req(18, picks.clone()));
        let unknown = start(&open, UID, &req(99, picks.clone()));
        let started = start(&open, UID, &req(MIST_TRIAL_LEVEL, picks));

        assert_eq!(no_activity, Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(guest, Err(Retcode::NOT_IN_SELF_SCENE));
        assert_eq!(shut, Err(Retcode::FAIL));
        assert_eq!(other_schedule, Err(Retcode::FAIL));
        assert_eq!(unknown, Err(Retcode::FAIL));
        let lends = vec![MistTrialLend::Trial(TrialId(MIST_TRIAL_TRIALS[0]))];
        let expected = DungeonStart {
            dungeon_id: MIST_TRIAL_DUNGEON,
            context: ActivityDungeon::MistTrial {
                level_id: MIST_TRIAL_LEVEL,
                lends,
            },
            revise_level: None,
        };
        assert_eq!(started, Ok(expected));
    }

    #[test]
    fn a_start_takes_trial_picks_of_the_level_and_formal_picks_they_stand_for() {
        let harness = Harness::open(MIST_TRIAL);
        let index = |detail| SelectAvatarIndex {
            detail: Some(detail),
            ..SelectAvatarIndex::default()
        };
        let both_lists = MistTrialSelectAvatarAndEnterDungeonReq {
            select_avatar_index_list: vec![index(Pick::MistTrialAvatarId(SECOND))],
            ..req(MIST_TRIAL_LEVEL, vec![FIRST])
        };
        let by_index = MistTrialSelectAvatarAndEnterDungeonReq {
            select_avatar_index_list: vec![
                index(Pick::MistTrialAvatarId(SECOND)),
                index(Pick::MistTrialAvatarId(FIRST)),
            ],
            ..req(MIST_TRIAL_LEVEL, Vec::new())
        };
        let [first_trial, second_trial] = MIST_TRIAL_TRIALS.map(TrialId);

        let lends = |start: Result<DungeonStart, Retcode>| match start.map(|start| start.context) {
            Ok(ActivityDungeon::MistTrial { lends, .. }) => lends,
            other => panic!("not a mist trial start: {other:?}"),
        };
        let mixed = [MistTrialPick::Formal(FORMAL), MistTrialPick::Trial(FIRST)];
        let formal = check(&mixed, &held_formal(MIST_TRIAL_AVATARS[1]));

        assert_eq!(
            lends(start(&harness, UID, &both_lists)),
            [MistTrialLend::Trial(first_trial)]
        );
        let in_order = [
            MistTrialLend::Trial(second_trial),
            MistTrialLend::Trial(first_trial),
        ];
        assert_eq!(lends(start(&harness, UID, &by_index)), in_order);
        let lent = vec![
            MistTrialLend::Formal(FORMAL),
            MistTrialLend::Trial(first_trial),
        ];
        assert_eq!(formal, Ok(lent));
    }

    #[test]
    fn a_start_refuses_bad_counts_repeats_and_a_trial_held_for_another_reason() {
        let harness = Harness::open(MIST_TRIAL);
        let [first_avatar, second_avatar] = MIST_TRIAL_AVATARS;
        let none = Held::default();
        let trial = MistTrialPick::Trial;
        let formal = MistTrialPick::Formal;
        let foreign = Held {
            foreign_trials: BTreeSet::from([first_avatar]),
            ..Held::default()
        };
        let no_detail = MistTrialSelectAvatarAndEnterDungeonReq {
            select_avatar_index_list: vec![SelectAvatarIndex::default()],
            ..req(MIST_TRIAL_LEVEL, Vec::new())
        };

        assert_eq!(start(&harness, UID, &no_detail), Err(Retcode::FAIL));
        assert_eq!(check(&[], &none), Err(Retcode::FAIL));
        assert_eq!(check(&[trial(FIRST); 5], &none), Err(Retcode::FAIL));
        assert_eq!(
            check(&[trial(MIST_TRIAL_OTHER_SCHEDULE)], &none),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check(&[trial(MIST_TRIAL_NO_TRIAL)], &none),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            check(&[trial(FIRST), trial(FIRST)], &none),
            Err(Retcode::FAIL)
        );
        let same_avatar = [trial(SECOND), formal(FORMAL)];
        assert_eq!(
            check(&same_avatar, &held_formal(second_avatar)),
            Err(Retcode::FAIL)
        );
        assert_eq!(check(&[formal(Guid(0))], &none), Err(Retcode::FAIL));
        assert_eq!(
            check(&[formal(FORMAL)], &none),
            Err(Retcode::CAN_NOT_FIND_AVATAR)
        );
        let stranger = held_formal(AvatarId(10_000_099));
        assert_eq!(check(&[formal(FORMAL)], &stranger), Err(Retcode::FAIL));
        let already = Err(Retcode::MIST_TRIAL_ALREADY_USING_TRIAL_AVATAR);
        assert_eq!(check(&[trial(FIRST)], &foreign), already);
        assert!(check(&[trial(SECOND)], &foreign).is_ok());
    }

    #[test]
    fn a_won_gallery_records_the_first_pass_and_the_fastest_team() {
        let mut harness = Harness::open(MIST_TRIAL);
        let now_s = u32::try_from(NOW.as_secs()).unwrap();
        let [first_avatar, second_avatar] = MIST_TRIAL_AVATARS.map(|avatar| best(avatar.0));

        settle(&mut harness, true, 120, vec![first_avatar.clone()]);
        harness.advance_to(UnixMillis(NOW.0 + 3_600_000));
        let faster = settle(&mut harness, true, 90, vec![second_avatar.clone()]);
        let slower = settle(&mut harness, true, 150, vec![first_avatar]);
        harness.relog();

        assert_eq!(faster.first_pass_time, now_s);
        assert_eq!(faster.dungeon_scene_id, MIST_TRIAL_DUNGEON.0);
        assert_eq!(
            slower.best_avatar_list,
            std::slice::from_ref(&second_avatar)
        );
        let level = levels(&harness)
            .into_iter()
            .find(|level| level.level_id == MIST_TRIAL_LEVEL);
        let level = level.unwrap();
        assert_eq!(
            (level.first_pass_time, level.best_avatar_list),
            (now_s, vec![second_avatar])
        );
    }

    #[test]
    fn a_lost_gallery_records_nothing_but_still_notifies() {
        let mut harness = Harness::open(MIST_TRIAL);
        let team = vec![best(MIST_TRIAL_AVATARS[0].0)];

        let lost = settle(&mut harness, false, 60, team);

        assert_eq!(lost.dungeon_scene_id, MIST_TRIAL_DUNGEON.0);
        assert_eq!(lost.first_pass_time, 0);
        assert!(lost.best_avatar_list.is_empty());
        let level = levels(&harness)
            .into_iter()
            .find(|level| level.level_id == MIST_TRIAL_LEVEL);
        assert!(
            level.is_some_and(
                |level| level.first_pass_time == 0 && level.best_avatar_list.is_empty()
            )
        );
    }

    fn record(harness: &Harness) -> MistTrialLevelBin {
        let player = harness.player;
        let detail =
            read_detail::<MistTrialDetailBin>(&harness.world, player, ActivityId(MIST_TRIAL));
        let level = detail.and_then(|detail| detail.levels.get(&MIST_TRIAL_LEVEL).cloned());
        level.unwrap_or_default()
    }

    fn blow(harness: &mut Harness, strongest_blow: u32, avatar_id: u32) -> MistTrialSettleNotify {
        let settle = MistTrialSettle {
            success: true,
            duration_s: 100,
            strongest_blow,
            best_hit: Some(best(avatar_id)),
            ..MistTrialSettle::default()
        };
        let player = harness.player;
        gallery_settled(&mut harness.world, player, MIST_TRIAL_DUNGEON, &settle);
        harness.settle();
        harness.sent_of::<MistTrialSettleNotify>().remove(0)
    }

    #[test]
    fn a_win_keeps_the_strongest_blow_and_the_avatar_that_dealt_it() {
        let mut harness = Harness::open(MIST_TRIAL);
        let [first, second] = MIST_TRIAL_AVATARS.map(|avatar| avatar.0);

        let opening = blow(&mut harness, 900, first);
        blow(&mut harness, 1200, second);
        let weaker = blow(&mut harness, 1000, first);
        harness.relog();

        assert_eq!(opening.best_hit_avatar, Some(best(first)));
        assert_eq!(weaker.best_hit_avatar, Some(best(second)));
        let kept = record(&harness);
        assert_eq!((kept.success_times, kept.strongest_blow), (3, 1200));
        let level = levels(&harness)
            .into_iter()
            .find(|level| level.level_id == MIST_TRIAL_LEVEL)
            .unwrap();
        assert_eq!(level.best_hit_avatar, Some(best(second)));
    }

    fn settle_with(harness: &mut Harness, settle: &MistTrialSettle) {
        let player = harness.player;
        gallery_settled(&mut harness.world, player, MIST_TRIAL_DUNGEON, settle);
        harness.settle();
    }

    fn exhibition(harness: &Harness, id: u32) -> ExhibitionValue {
        value(&harness.world, harness.player, ExhibitionId(id))
    }

    /// Shortest time, least damage, strongest blow, bursts, then reactions.
    fn kept_bests(harness: &Harness) -> [u32; 5] {
        let ids = [
            MIST_TRIAL_SHORTEST,
            MIST_TRIAL_DAMAGE,
            MIST_TRIAL_BLOW,
            MIST_TRIAL_BURSTS,
            MIST_TRIAL_REACTIONS,
        ];
        ids.map(|id| exhibition(harness, id).replaceable)
    }

    #[test]
    fn a_won_gallery_writes_the_dungeons_server_keys_as_official() {
        let mut harness = Harness::open(MIST_TRIAL);
        let (player, dungeon) = (harness.player, MIST_TRIAL_DUNGEON.0);
        let first = MistTrialSettle {
            success: true,
            duration_s: 120,
            damage_borne: 300,
            strongest_blow: 900,
            burst_count: 4,
            reaction_counts: BTreeMap::from([(2, 3), (7, 1), (8, 5)]),
            ..MistTrialSettle::default()
        };
        let worse = MistTrialSettle {
            duration_s: 150,
            damage_borne: 500,
            strongest_blow: 500,
            burst_count: 2,
            reaction_counts: BTreeMap::from([(2, 1)]),
            ..first.clone()
        };
        let better = MistTrialSettle {
            duration_s: 90,
            damage_borne: 100,
            strongest_blow: 1500,
            burst_count: 6,
            reaction_counts: BTreeMap::from([(7, 9)]),
            ..first.clone()
        };
        let world = &mut harness.world;
        let shortest = ExhibitionServerTrigger::MistTrialShortestSuccessTime;
        let damage = ExhibitionServerTrigger::MistTrialLeastTakeDamage;
        set_server_replaceable(world, player, dungeon, shortest, 50);
        set_server_replaceable(world, player, dungeon, damage, 10);

        settle_with(&mut harness, &first);
        settle_with(&mut harness, &worse);
        assert_eq!(kept_bests(&harness), [120, 300, 900, 4, 4]);

        settle_with(&mut harness, &better);
        assert_eq!(kept_bests(&harness), [90, 100, 1500, 6, 9]);
        let success = exhibition(&harness, MIST_TRIAL_SUCCESS);
        assert_eq!((success.replaceable, success.accumulable), (0, 3));
    }

    #[test]
    fn a_lost_gallery_writes_no_exhibition() {
        let mut harness = Harness::open(MIST_TRIAL);
        let lost = MistTrialSettle {
            duration_s: 60,
            damage_borne: 20,
            strongest_blow: 700,
            burst_count: 3,
            reaction_counts: BTreeMap::from([(2, 4)]),
            ..MistTrialSettle::default()
        };

        settle_with(&mut harness, &lost);

        assert_eq!(kept_bests(&harness), [0; 5]);
        let success = exhibition(&harness, MIST_TRIAL_SUCCESS);
        assert_eq!(success, ExhibitionValue::default());
    }

    #[test]
    fn the_team_follows_the_held_exhibition_and_the_best_hit_the_record_without_rows() {
        let mut harness = Harness::open(MIST_TRIAL);
        let player = harness.player;
        let [first, second] = MIST_TRIAL_AVATARS.map(|avatar| best(avatar.0));
        let win = |duration_s, strongest_blow, avatar: &MistTrialBestAvatar| MistTrialSettle {
            success: true,
            duration_s,
            team: vec![avatar.clone()],
            strongest_blow,
            best_hit: Some(avatar.clone()),
            ..MistTrialSettle::default()
        };

        let wins = [
            win(120, 900, &first),
            win(90, 1200, &second),
            win(150, 1000, &first),
        ];
        for settle in &wins {
            gallery_settled(&mut harness.world, player, MIST_TRIAL_LATE_DUNGEON, settle);
        }
        harness.settle();

        let last = harness.sent_of::<MistTrialSettleNotify>().pop().unwrap();
        assert_eq!(last.best_avatar_list, [first]);
        assert_eq!(last.best_hit_avatar, Some(second));
    }

    #[test]
    fn a_record_older_than_its_exhibitions_counts_the_next_win_first() {
        let mut harness = Harness::open(MIST_TRIAL);
        let player = harness.player;
        let [first, second] = MIST_TRIAL_AVATARS.map(|avatar| best(avatar.0));
        let older = MistTrialLevelBin {
            success_times: 2,
            shortest_success_s: 60,
            strongest_blow: 2000,
            best_avatars: vec![to_bin(&first)],
            ..MistTrialLevelBin::default()
        };
        let mut detail = MistTrialDetailBin::default();
        detail.levels.insert(MIST_TRIAL_LEVEL, older);
        write_detail(&mut harness.world, player, ActivityId(MIST_TRIAL), &detail);
        let slower = MistTrialSettle {
            success: true,
            duration_s: 120,
            damage_borne: 300,
            strongest_blow: 900,
            team: vec![second.clone()],
            ..MistTrialSettle::default()
        };

        settle_with(&mut harness, &slower);

        assert_eq!(kept_bests(&harness)[..3], [120, 300, 900]);
        let notify = harness.sent_of::<MistTrialSettleNotify>().pop().unwrap();
        assert_eq!(notify.best_avatar_list, [second]);
    }

    #[test]
    fn a_first_win_in_no_time_stays_the_fastest() {
        let mut harness = Harness::open(MIST_TRIAL);
        let [first_avatar, second_avatar] = MIST_TRIAL_AVATARS.map(|avatar| best(avatar.0));

        settle(&mut harness, true, 0, vec![first_avatar.clone()]);
        let later = settle(&mut harness, true, 30, vec![second_avatar]);

        assert_eq!(later.best_avatar_list, [first_avatar]);
    }

    #[test]
    fn every_settled_run_of_an_open_level_counts_a_try() {
        let mut harness = Harness::open(MIST_TRIAL);
        let player = harness.player;
        let stats = BTreeMap::from([(1, 5)]);

        dungeon_settled(
            &mut harness.world,
            player,
            MIST_TRIAL_LEVEL,
            false,
            stats.clone(),
        );
        dungeon_settled(
            &mut harness.world,
            player,
            MIST_TRIAL_LEVEL,
            true,
            stats.clone(),
        );
        dungeon_settled(
            &mut harness.world,
            player,
            MIST_TRIAL_LATE_LEVEL,
            true,
            stats,
        );
        harness.relog();

        assert_eq!(record(&harness).try_times, 2);
        let player = harness.player;
        let late =
            read_detail::<MistTrialDetailBin>(&harness.world, player, ActivityId(MIST_TRIAL));
        assert!(late.is_some_and(|detail| !detail.levels.contains_key(&MIST_TRIAL_LATE_LEVEL)));
    }

    fn watcher(trigger: WatcherTriggerType, params: [&str; 4]) -> WatcherConfig {
        let mut slots: [Box<str>; 5] = Default::default();
        for (slot, param) in slots.iter_mut().zip(params) {
            *slot = param.into();
        }
        WatcherConfig {
            trigger: open_shen_resources::TypeName::Known(trigger),
            params: slots,
            progress: 1,
        }
    }

    #[test]
    fn the_stat_watcher_adds_its_dungeon_and_stats_delta() {
        let config = watcher(
            WatcherTriggerType::DungeonMistTrialStat,
            ["7100", "3", "", ""],
        );
        let delta = |dungeon: u32, stat_id: u32| StatDelta {
            dungeon: DungeonId(dungeon),
            stat_id,
            delta: 4,
        };

        assert_eq!(stat_step(&config, &delta(7100, 3)), Some(Step::Add(4)));
        assert_eq!(stat_step(&config, &delta(7100, 2)), None);
        assert_eq!(stat_step(&config, &delta(7101, 3)), None);
    }

    #[test]
    fn the_finish_watcher_compares_the_stat_by_its_ordering() {
        let finished = FinishedWithStats {
            dungeon: DungeonId(7105),
            stats: BTreeMap::from([(10, 5), (11, 40)]),
        };
        let step = |params| {
            let config = watcher(WatcherTriggerType::FinishDungeonWithMistTrialStat, params);
            finish_stat_step(&config, &finished)
        };

        assert_eq!(step(["7105", "10", "5", "4"]), Some(Step::Add(1)));
        assert_eq!(step(["7105", "11", "40", "3"]), Some(Step::Add(1)));
        assert_eq!(step(["7105", "11", "40", "0"]), None);
        assert_eq!(step(["7105", "12", "1", "0"]), Some(Step::Add(1)));
        assert_eq!(step(["7105", "10", "5", "9"]), None);
        assert_eq!(step(["7104", "10", "5", "4"]), None);
    }

    #[test]
    fn each_ordering_compares_as_official() {
        use StatOrdering as O;
        let held = |ordering: O| [4, 5, 6].map(|value| ordering.holds(value, 5));

        assert_eq!(held(O::Less), [true, false, false]);
        assert_eq!(held(O::Equal), [false, true, false]);
        assert_eq!(held(O::Greater), [false, false, true]);
        assert_eq!(held(O::LessOrEqual), [true, true, false]);
        assert_eq!(held(O::GreaterOrEqual), [false, true, true]);
    }
}
