//! Official `GadgetPlayComp` with its one play, `GadgetCruciblePlay`, from a `crucible_config`.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{CrucibleConfig, ScriptEvent};
use open_shen_proto::Command;
use open_shen_proto::game::{
    GadgetCrucibleInfo, GadgetPlayDataNotify, GadgetPlayInfo, GadgetPlayStartNotify,
    GadgetPlayStopNotify, GadgetPlayUidInfo, GadgetPlayUidOpNotify, MpPlayRewardInfo,
    SceneEntityInfo, gadget_play_info, scene_entity_info,
};
use open_shen_resources::ConstValues;
use open_shen_types::{ElementType, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::{InScene, entity_id_order};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::warn;

use crate::error::PlayError;
use crate::gadget::now_s;

/// Official `GadgetCruciblePlay::getPlayType`.
const CRUCIBLE_PLAY_TYPE: u32 = 1;

/// Slot 0 official `mp_play_crucible_score_param_`, slot 1 its `element_name_vec_`.
const CRUCIBLE_CONFIG: &str = "CONST_VALUE_CRUCIBLE_CONFIG";

/// Official `calculateBattleInfo` reads a player's balls of an element under this suffix.
const BALL_SUFFIX: &str = "_ball";

/// A running play's timers, cancelled when it stops.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PlayTimers {
    cd: Option<TimerId>,
    stop: Option<TimerId>,
}

/// Official `GadgetCruciblePlay`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GadgetPlay {
    pub duration_s: u32,
    pub start_cd_s: u32,
    /// Starts at 0; the play wins when its progress reaches the last.
    pub progress_stage: Vec<u32>,
    pub mp_play_id: u32,
    pub progress: u32,
    /// Unix seconds, 0 while not started.
    pub start_time: u32,
    /// Official `uid_value_map_`, kept until the play stops.
    pub uid_values: BTreeMap<Uid, BTreeMap<String, u32>>,
    timers: PlayTimers,
}

/// A play's stage moved; script-world-gadget runs the controller's `OnPlayStageChange`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetPlayStageChanged {
    pub gadget: Entity,
    pub old_stage: u32,
    pub cur_stage: u32,
    pub final_stage: u32,
}

impl Event for GadgetPlayStageChanged {}

/// The scene owner's open mp play of an id with its prepare end, official `findMpPlayPtr`.
#[derive(Resource, Clone, Copy)]
pub struct MpPlayRead(pub fn(&World, Entity, u32) -> Option<u32>);

/// Official `MpPlayRewardComp`: the reward gadget of an mp play's win, its appear kept current.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MpPlayRewardPoint {
    pub mp_play_id: u32,
    pub info: MpPlayRewardInfo,
}

/// Official `onBattleStart`, `calculateBattleInfo`'s watcher pass and `onBattleStop`, by scene.
#[derive(Resource, Clone, Copy)]
pub struct MpPlayBattleHooks {
    pub start: fn(&mut World, Entity, u32),
    /// Feeds the battle's crucible events and answers each player's title.
    pub scored: fn(&mut World, Entity, u32, &BattleInfo) -> BTreeMap<Uid, BattleTitle>,
    pub stop: fn(&mut World, Entity, MpPlayBattleEnd),
    /// Official `onPlayerJoin` of a player entering the world mid-battle.
    pub join: fn(&mut World, Uid, u32),
    /// Official `onPlayerExit` of a player leaving the world mid-battle.
    pub exit: fn(&mut World, Uid, u32),
}

/// Official `MpPlayBattleResult`; `team_score` is official `score`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MpPlayBattleEnd {
    pub mp_play_id: u32,
    pub is_win: bool,
    pub cost_time: u32,
    pub team_score: u32,
    /// Official `uid_score_map`, every world player's element score.
    pub uid_scores: BTreeMap<Uid, u32>,
}

/// Official `CONST_VALUE_CRUCIBLE_CONFIG`; a test world without the row scores nothing.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct CrucibleScoring {
    /// A battle scores the seconds of this budget it left unused.
    pub score_budget_s: u32,
    /// The uid value keys an element score sums, `Fire` to `AntiFire` on 7.2.
    pub element_names: Vec<String>,
}

/// What official `calculateBattleInfo` works out at a stop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BattleInfo {
    /// Official `uid_score_map_`: the sum of a player's element values, 0 without any.
    pub uid_scores: BTreeMap<Uid, u32>,
    /// The first player with the highest nonzero element score.
    pub max_score: Option<(Uid, u32)>,
    /// Each player's nonzero `<element>_ball` values, official `CrucibleSubmitBall`.
    pub balls: Vec<SubmittedBalls>,
    /// The first player with the most balls, if any submitted one.
    pub max_ball: Option<(Uid, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubmittedBalls {
    pub uid: Uid,
    pub element: ElementType,
    pub num: u32,
}

/// A player's settle title, official `uid_watcher_map_`, with what its watcher counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattleTitle {
    pub watcher_id: u32,
    pub trigger: TitleTrigger,
}

/// Official `calculateBattleInfo` shows a value only for these two triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleTrigger {
    MaxScore,
    MaxBall,
    Other,
}

impl CrucibleScoring {
    pub fn from_const_values(values: &ConstValues) -> Self {
        let names = values
            .get(CRUCIBLE_CONFIG)
            .and_then(|slots| slots.get(1))
            .map(|names| {
                let names = names.split(',').filter(|name| !name.is_empty());
                names.map(str::to_owned).collect()
            })
            .unwrap_or_default();

        Self {
            score_budget_s: values.u32(CRUCIBLE_CONFIG).unwrap_or(0),
            element_names: names,
        }
    }

    /// Official `getBattleScore`: the budget less the cost, 0 past the budget.
    pub fn battle_score(&self, cost_time: u32) -> u32 {
        self.score_budget_s.saturating_sub(cost_time)
    }

    /// Official `calculateBattleInfo`'s scores and balls over the play's uid values.
    pub fn battle_info(
        &self,
        uid_values: &BTreeMap<Uid, BTreeMap<String, u32>>,
        players: &[Uid],
    ) -> BattleInfo {
        let mut info = BattleInfo::default();
        for &uid in players {
            let score = uid_values
                .get(&uid)
                .map_or(0, |values| self.element_score(values));
            info.uid_scores.insert(uid, score);
            if score > info.max_score.map_or(0, |(_, top)| top) {
                info.max_score = Some((uid, score));
            }
        }

        for &uid in players {
            let balls = self.balls(uid, uid_values.get(&uid));
            let count = balls
                .iter()
                .fold(0u32, |sum, ball| sum.saturating_add(ball.num));
            info.balls.extend(balls);
            if count > info.max_ball.map_or(0, |(_, top)| top) {
                info.max_ball = Some((uid, count));
            }
        }

        info
    }

    fn element_score(&self, values: &BTreeMap<String, u32>) -> u32 {
        let named = self
            .element_names
            .iter()
            .filter_map(|name| values.get(name));
        named.fold(0, |sum, value| sum.saturating_add(*value))
    }

    /// Official skips a name that reads as no `ElementType`.
    fn balls(&self, uid: Uid, values: Option<&BTreeMap<String, u32>>) -> Vec<SubmittedBalls> {
        let mut balls = Vec::new();
        for name in &self.element_names {
            let element = ElementType::from_excel_name(name);
            if element == ElementType::Unknown {
                continue;
            }
            let key = format!("{name}{BALL_SUFFIX}");
            let num = values
                .and_then(|values| values.get(&key))
                .copied()
                .unwrap_or(0);
            if num != 0 {
                balls.push(SubmittedBalls { uid, element, num });
            }
        }

        balls
    }
}

impl BattleInfo {
    /// Official `uid_watcher_value_map_`: the top value behind a player's title, else 0.
    pub fn title_score(&self, uid: Uid, title: Option<&BattleTitle>) -> u32 {
        let top = match title.map(|title| title.trigger) {
            Some(TitleTrigger::MaxScore) => self.max_score,
            Some(TitleTrigger::MaxBall) => self.max_ball,
            Some(TitleTrigger::Other) | None => None,
        };

        top.filter(|&(holder, _)| holder == uid)
            .map_or(0, |(_, value)| value)
    }
}

/// Official title pass: each watcher, in priority order, goes to the first untitled finisher.
pub fn assign_titles(
    watchers: &[u32],
    players: &[Uid],
    finished: impl Fn(Uid, u32) -> bool,
) -> BTreeMap<Uid, u32> {
    let mut untitled = players.to_vec();
    let mut titles = BTreeMap::new();
    for &watcher in watchers {
        if untitled.is_empty() {
            break;
        }
        if let Some(index) = untitled.iter().position(|&uid| finished(uid, watcher)) {
            titles.insert(untitled.remove(index), watcher);
        }
    }

    titles
}

impl GadgetPlay {
    /// Official `initCrucible`: a duration, two stages or more, the first 0; else no play.
    pub fn from_config(config: &CrucibleConfig) -> Option<Self> {
        let valid = config.duration_s != 0
            && config.progress_stage.len() > 1
            && config.progress_stage.first() == Some(&0);
        if !valid {
            return None;
        }

        Some(Self {
            duration_s: config.duration_s,
            start_cd_s: config.start_cd_s,
            progress_stage: config.progress_stage.clone(),
            mp_play_id: config.mp_play_id,
            ..Self::default()
        })
    }

    pub fn is_started(&self) -> bool {
        self.start_time != 0
    }

    /// Official `getCurStage`: the last stage whose threshold the progress reached.
    pub fn stage(&self) -> u32 {
        let reached = self
            .progress_stage
            .iter()
            .skip(1)
            .take_while(|&&threshold| self.progress >= threshold)
            .count();
        u32::try_from(reached).unwrap_or(u32::MAX)
    }

    /// Official `getCurStageBeginProgress`.
    pub fn stage_begin(&self) -> u32 {
        let stage = usize::try_from(self.stage()).unwrap_or(usize::MAX);
        self.progress_stage.get(stage).copied().unwrap_or_default()
    }

    fn last_stage_progress(&self) -> u32 {
        self.progress_stage.last().copied().unwrap_or_default()
    }

    fn info(&self, prepare_end_time: u32) -> GadgetPlayInfo {
        let crucible = GadgetCrucibleInfo {
            mp_play_id: self.mp_play_id,
            prepare_end_time,
            ..GadgetCrucibleInfo::default()
        };

        GadgetPlayInfo {
            play_type: CRUCIBLE_PLAY_TYPE,
            duration: self.duration_s,
            progress_stage_list: self.progress_stage.clone(),
            start_cd: self.start_cd_s,
            start_time: self.start_time,
            progress: self.progress,
            play_info: Some(gadget_play_info::PlayInfo::CrucibleInfo(crucible)),
            ..GadgetPlayInfo::default()
        }
    }

    fn final_stage(&self) -> u32 {
        u32::try_from(self.progress_stage.len().saturating_sub(1)).unwrap_or(u32::MAX)
    }
}

/// Official `GadgetPlayComp::initByConfig`; a script gadget with a crucible config gets its play.
pub(crate) fn attach(world: &mut World, gadget: Entity, config: Option<&CrucibleConfig>) {
    let Some(config) = config else {
        return;
    };
    match GadgetPlay::from_config(config) {
        Some(play) => {
            world.entity_mut(gadget).insert(play);
        }
        // Official fails the whole gadget's creation here; the gadget still spawns.
        None => warn!("gadget {gadget}: crucible config {config:?} is invalid, no gadget play"),
    }
}

/// Official `GadgetPlayComp::startPlay`.
pub fn start(world: &mut World, gadget: Entity) -> Result<(), PlayError> {
    let held = play(world, gadget)?;
    if held.is_started() {
        return Err(PlayError::Started(gadget));
    }
    let (start_cd_s, duration_s, mp_play_id) = (held.start_cd_s, held.duration_s, held.mp_play_id);
    if open_mp_play(world, gadget, mp_play_id).is_none() {
        return Err(PlayError::MpPlayClosed(mp_play_id));
    }

    let cd = match start_cd_s {
        0 => None,
        delay => schedule_play_timer(world, gadget, delay, on_start_cd_over),
    };
    let stop_delay_s = duration_s.saturating_add(start_cd_s);
    let stop = schedule_play_timer(world, gadget, stop_delay_s, on_time_up);
    let start_time = now_s(world);
    let mut held = world
        .get_mut::<GadgetPlay>(gadget)
        .ok_or(PlayError::NoPlay(gadget))?;
    held.start_time = start_time;
    held.progress = 0;
    held.timers = PlayTimers { cd, stop };

    let notify = |entity_id| GadgetPlayStartNotify {
        entity_id,
        start_time,
        play_type: CRUCIBLE_PLAY_TYPE,
        ..GadgetPlayStartNotify::default()
    };
    notify_viewers(world, gadget, notify);
    raise_play_event(world, gadget, EventType::GadgetPlayStart, 0);

    if let Some((hooks, scene)) = battle_hooks(world, gadget) {
        (hooks.start)(world, scene, mp_play_id);
    }

    Ok(())
}

/// Official `GadgetPlayComp::stopPlay`, a loss.
pub fn stop(world: &mut World, gadget: Entity) -> Result<(), PlayError> {
    if !play(world, gadget)?.is_started() {
        return Err(PlayError::NotStarted(gadget));
    }

    finish(world, gadget, Outcome::Lost);
    Ok(())
}

/// Official `GadgetPlayComp::addProgress`: a negative amount takes progress away.
pub fn add_progress(world: &mut World, gadget: Entity, amount: i32) -> Result<(), PlayError> {
    if !play(world, gadget)?.is_started() {
        return Err(PlayError::NotStarted(gadget));
    }
    if amount == 0 {
        return Ok(());
    }

    let mut held = world
        .get_mut::<GadgetPlay>(gadget)
        .ok_or(PlayError::NoPlay(gadget))?;
    let old_stage = held.stage();
    let last = held.last_stage_progress();
    let change = amount.unsigned_abs();
    held.progress = if amount < 0 {
        held.progress.saturating_sub(change)
    } else {
        held.progress.saturating_add(change).min(last)
    };
    let won = amount > 0 && held.progress == last;
    let (cur_stage, final_stage, progress) = (held.stage(), held.final_stage(), held.progress);

    // Official runs `OnPlayStageChange` inline; the event runs it once this call returns.
    if cur_stage != old_stage {
        let changed = GadgetPlayStageChanged {
            gadget,
            old_stage,
            cur_stage,
            final_stage,
        };
        emit(world, changed);
    }
    let notify = |entity_id| GadgetPlayDataNotify {
        progress,
        play_type: CRUCIBLE_PLAY_TYPE,
        entity_id,
        ..GadgetPlayDataNotify::default()
    };
    notify_viewers(world, gadget, notify);
    if won {
        finish(world, gadget, Outcome::Won);
    }

    Ok(())
}

/// Official `getUidValue`: 0 for a value never set.
pub fn uid_value(world: &World, gadget: Entity, uid: Uid, key: &str) -> Result<u32, PlayError> {
    let value = play(world, gadget)?
        .uid_values
        .get(&uid)
        .and_then(|values| values.get(key))
        .copied()
        .unwrap_or_default();
    in_int32(value)
}

/// Official `setUidValue`, on a stopped play too.
pub fn set_uid_value(
    world: &mut World,
    gadget: Entity,
    uid: Uid,
    key: &str,
    value: u32,
) -> Result<(), PlayError> {
    let value = in_int32(value)?;
    let mut held = world
        .get_mut::<GadgetPlay>(gadget)
        .ok_or(PlayError::NoPlay(gadget))?;

    held.uid_values
        .entry(uid)
        .or_default()
        .insert(key.to_owned(), value);
    Ok(())
}

/// Official's value bound: the int32 a script reads back.
fn in_int32(value: u32) -> Result<u32, PlayError> {
    match i32::try_from(value) {
        Ok(_) => Ok(value),
        Err(_) => Err(PlayError::ValueTooLarge(value)),
    }
}

/// What `GadgetPlayUidOp` tells the gadget's viewers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UidOp {
    pub uids: Vec<u32>,
    pub op: u32,
    pub param_str: String,
    pub params: Vec<u32>,
}

/// Official `notifyUidOp`: `GadgetPlayUidOpNotify` to the viewers, on a stopped play too.
pub fn notify_uid_op(world: &mut World, gadget: Entity, op: UidOp) -> Result<(), PlayError> {
    play(world, gadget)?;
    if op.uids.is_empty() {
        return Err(PlayError::NoUids);
    }

    let notify = |entity_id| GadgetPlayUidOpNotify {
        param_str: op.param_str.clone(),
        uid_list: op.uids.clone(),
        param_list: op.params.clone(),
        op: op.op,
        entity_id,
        play_type: CRUCIBLE_PLAY_TYPE,
        ..GadgetPlayUidOpNotify::default()
    };
    notify_viewers(world, gadget, notify);
    Ok(())
}

pub fn play(world: &World, gadget: Entity) -> Result<&GadgetPlay, PlayError> {
    world
        .get::<GadgetPlay>(gadget)
        .ok_or(PlayError::NoPlay(gadget))
}

/// 039's `InfoHooks::entity`: official `toClient`'s `play_info`.
pub(crate) fn play_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(held) = world.get::<GadgetPlay>(entity) else {
        return;
    };
    let Some(scene_entity_info::Entity::Gadget(gadget)) = &mut info.entity else {
        return;
    };

    let prepare_end_time = open_mp_play(world, entity, held.mp_play_id).unwrap_or_default();
    gadget.play_info = Some(held.info(prepare_end_time));
}

/// 039's `InfoHooks::leaving`: official `onBeforeLeaveScene` stops a running play as a loss.
pub(crate) fn on_leaving(world: &mut World, gadget: Entity) {
    lose_if_started(world, gadget);
}

fn lose_if_started(world: &mut World, gadget: Entity) {
    let started = world
        .get::<GadgetPlay>(gadget)
        .is_some_and(GadgetPlay::is_started);
    if started {
        finish(world, gadget, Outcome::Lost);
    }
}

/// Official `onWorldPlayerChangeEvent` on entering: the player joins each started play halfway.
pub(crate) fn on_player_spawned(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let Some(hooks) = world.get_resource::<MpPlayBattleHooks>().copied() else {
        return;
    };

    for (_, mp_play_id) in started_plays(world) {
        (hooks.join)(world, uid, mp_play_id);
    }
}

/// Official `onWorldPlayerChangeEvent` on leaving; the owner leaving also loses each play.
pub(crate) fn on_player_leaving(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let hooks = world.get_resource::<MpPlayBattleHooks>().copied();

    for (gadget, mp_play_id) in started_plays(world) {
        if let Some(mut held) = world.get_mut::<GadgetPlay>(gadget) {
            held.uid_values.remove(&uid);
        }
        if let Some(hooks) = hooks {
            (hooks.exit)(world, uid, mp_play_id);
        }
    }

    // Official destroys the world with its owner (`PlayerWorld::onLogout`); ours stays loaded.
    if uid == world.resource::<WorldState>().owner {
        for (gadget, _) in started_plays(world) {
            finish(world, gadget, Outcome::Lost);
        }
    }
}

/// Official `onWorldMpModeChangeEvent`: a world no longer multiplayer loses each started play.
pub fn on_quit_mp_mode(world: &mut World) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        return;
    }

    for (gadget, _) in started_plays(world) {
        finish(world, gadget, Outcome::Lost);
    }
}

/// The world's started plays with their mp play, in entity id order.
fn started_plays(world: &mut World) -> Vec<(Entity, u32)> {
    let mut plays = world.query::<(Entity, &GadgetPlay)>();
    let mut started: Vec<(Entity, u32)> = plays
        .iter(world)
        .filter(|(_, held)| held.is_started())
        .map(|(gadget, held)| (gadget, held.mp_play_id))
        .collect();
    started.sort_unstable_by_key(|&(gadget, _)| entity_id_order(world, gadget));

    started
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Won,
    Lost,
}

/// Official `GadgetPlayBase::stop` with the crucible's `getBattleScore` and `calculateBattleInfo`.
fn finish(world: &mut World, gadget: Entity, outcome: Outcome) {
    let Some(held) = world.get::<GadgetPlay>(gadget) else {
        return;
    };
    let now = now_s(world);
    let began = held.start_time.saturating_add(held.start_cd_s);
    // Official keeps the whole duration when the play stops inside its countdown.
    let cost_time = if now > began {
        now - began
    } else {
        held.duration_s
    };
    let timers = held.timers;
    let mp_play_id = held.mp_play_id;
    let is_win = outcome == Outcome::Won;

    let players = world_players(world);
    let fallback = CrucibleScoring::default();
    let scoring = world.get_resource::<CrucibleScoring>().unwrap_or(&fallback);
    let team_score = scoring.battle_score(cost_time);
    let info = scoring.battle_info(&held.uid_values, &players);
    let hooks = battle_hooks(world, gadget);
    let titles = match hooks {
        Some((hooks, scene)) => (hooks.scored)(world, scene, mp_play_id, &info),
        None => BTreeMap::new(),
    };

    let uid_info_list = uid_infos(&players, &info, &titles);
    let notify = |entity_id| GadgetPlayStopNotify {
        uid_info_list: uid_info_list.clone(),
        play_type: CRUCIBLE_PLAY_TYPE,
        entity_id,
        is_win,
        cost_time,
        score: team_score,
        ..GadgetPlayStopNotify::default()
    };
    notify_viewers(world, gadget, notify);

    if let Some((hooks, scene)) = hooks {
        let end = MpPlayBattleEnd {
            mp_play_id,
            is_win,
            cost_time,
            team_score,
            uid_scores: info.uid_scores,
        };
        (hooks.stop)(world, scene, end);
    }

    if let Some(mut held) = world.get_mut::<GadgetPlay>(gadget) {
        held.start_time = 0;
        held.progress = 0;
        held.uid_values.clear();
        held.timers = PlayTimers::default();
    }
    for timer in [timers.cd, timers.stop].into_iter().flatten() {
        cancel(world, timer);
    }
    raise_play_event(world, gadget, EventType::GadgetPlayStop, is_win.into());
}

/// Official `getPlayerVec`: the world's players, here by uid.
fn world_players(world: &World) -> Vec<Uid> {
    world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect()
}

/// Official `GadgetCruciblePlay::fillPlayerInfo`; no nickname or picture.
fn uid_infos(
    players: &[Uid],
    info: &BattleInfo,
    titles: &BTreeMap<Uid, BattleTitle>,
) -> Vec<GadgetPlayUidInfo> {
    let uid_info = |&uid: &Uid| {
        let title = titles.get(&uid);
        GadgetPlayUidInfo {
            uid: uid.0,
            score: info.title_score(uid, title),
            battle_watcher_id: title.map_or(0, |title| title.watcher_id),
            ..GadgetPlayUidInfo::default()
        }
    };

    players.iter().map(uid_info).collect()
}

fn battle_hooks(world: &World, gadget: Entity) -> Option<(MpPlayBattleHooks, Entity)> {
    let scene = world.get::<InScene>(gadget)?.scene;
    let hooks = world.get_resource::<MpPlayBattleHooks>()?;
    Some((*hooks, scene))
}

fn open_mp_play(world: &World, gadget: Entity, mp_play_id: u32) -> Option<u32> {
    let scene = world.get::<InScene>(gadget)?.scene;
    let read = world.get_resource::<MpPlayRead>()?;
    (read.0)(world, scene, mp_play_id)
}

fn schedule_play_timer(
    world: &mut World,
    gadget: Entity,
    delay_s: u32,
    callback: TimerFn,
) -> Option<TimerId> {
    let timer = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(delay_s.into()),
        repeat: Repeat::Once,
        owner: gadget,
        callback,
        payload: 0,
    };
    schedule(world, timer)
        .inspect_err(|error| warn!("gadget play timer of {gadget} not started: {error}"))
        .ok()
}

/// Official `onCdTimer`: the countdown is over and the play runs.
fn on_start_cd_over(world: &mut World, fired: Fired) {
    raise_play_event(world, fired.owner, EventType::GadgetPlayStartCd, 0);
}

/// Official `onStopTimer`: the duration ran out, a loss.
fn on_time_up(world: &mut World, fired: Fired) {
    lose_if_started(world, fired.owner);
}

/// Official's play events: the play type, the gadget's config id, then `param3`.
fn raise_play_event(world: &mut World, gadget: Entity, kind: EventType, param3: i64) {
    let Some(from) = world.get::<FromGroup>(gadget).copied() else {
        return;
    };
    let evt = ScriptEvent {
        param1: CRUCIBLE_PLAY_TYPE.into(),
        param2: from.config_id.0.into(),
        param3,
        source_eid: world.get::<InScene>(gadget).map(|in_scene| in_scene.id),
        source_name: from.config_id.0.to_string(),
        ..ScriptEvent::default()
    };

    raise(
        world,
        GroupEvent::new(kind, GroupTarget::Group(from.group), evt),
    );
}

fn notify_viewers<M: Command>(world: &mut World, gadget: Entity, notify: impl FnOnce(u32) -> M) {
    let Some(entity_id) = world.get::<InScene>(gadget).map(|in_scene| in_scene.id) else {
        return;
    };
    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    send(world, Recipient::Players(viewers), notify(entity_id.raw()));
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneEntityAppearNotify, scene_entity_info};
    use open_shen_resources::ConstValueRow;
    use open_shen_types::Vec3;
    use open_shen_world_group::load::{UnloadReason, unload_group};
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::testing::{GUEST, Harness, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const PREPARE_END: u32 = 1_700_000_100;

    /// Group 7's gadget 1 with a crucible of 900 s after a 3 s countdown, each play event logged.
    fn source() -> String {
        let trigger = |id: u32, event: &str| {
            format!(
                "{{ config_id = {id}, name = \"{event}\", event = EventType.EVENT_{event}, \
                   source = \"\", action = \"action_log\", trigger_count = 0 }}"
            )
        };
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, crucible_config = {{ \
               duration = 900, start_cd = 3, progress_stage = {{ 0, 300, 3300 }}, \
               mp_play_id = 33 }} }} }}\n\
             triggers = {{ {}, {}, {} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"GADGET_PLAY_START\", \
               \"GADGET_PLAY_START_CD\", \"GADGET_PLAY_STOP\" }}, rand_weight = 100 }} }}\n\
             function action_log(context, evt) Record(context, evt.type .. \" \" .. \
               evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param3 .. \" \" .. \
               evt.source_name) end\n",
            trigger(11, "GADGET_PLAY_START"),
            trigger(12, "GADGET_PLAY_START_CD"),
            trigger(13, "GADGET_PLAY_STOP"),
        )
    }

    fn open_mp_play_33(_: &World, _: Entity, mp_play_id: u32) -> Option<u32> {
        (mp_play_id == 33).then_some(PREPARE_END)
    }

    /// The owner viewing group 7's crucible gadget, with nothing sent or logged yet.
    fn crucible_world(mp_play: Option<MpPlayRead>) -> (Harness, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        if let Some(read) = mp_play {
            harness.world.insert_resource(read);
        }
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).expect("in suite 1");
        harness.log();
        harness.sent_kinds();
        (harness, gadget)
    }

    fn started() -> (Harness, Entity) {
        let (mut harness, gadget) = crucible_world(Some(MpPlayRead(open_mp_play_33)));
        start(&mut harness.world, gadget).unwrap();
        harness.settle();
        harness.log();
        harness.sent_kinds();
        (harness, gadget)
    }

    fn stops(harness: &mut Harness) -> Vec<(bool, u32)> {
        let sent = harness.sent::<GadgetPlayStopNotify>();
        sent.into_iter()
            .map(|(_, notify)| (notify.is_win, notify.cost_time))
            .collect()
    }

    fn crucible(duration_s: u32, start_cd_s: u32, progress_stage: &[u32]) -> CrucibleConfig {
        CrucibleConfig {
            duration_s,
            start_cd_s,
            progress_stage: progress_stage.to_vec(),
            mp_play_id: 12,
        }
    }

    #[test]
    fn a_play_needs_a_duration_and_two_stages_from_zero() {
        let valid = GadgetPlay::from_config(&crucible(240, 5, &[0, 400, 1600])).unwrap();

        assert_eq!(
            (valid.duration_s, valid.start_cd_s, valid.mp_play_id),
            (240, 5, 12)
        );
        assert_eq!(valid.progress_stage, [0, 400, 1600]);
        assert_eq!(GadgetPlay::from_config(&crucible(0, 5, &[0, 400])), None);
        assert_eq!(GadgetPlay::from_config(&crucible(240, 5, &[0])), None);
        assert_eq!(GadgetPlay::from_config(&crucible(240, 5, &[1, 400])), None);
    }

    #[test]
    fn the_stage_is_the_last_threshold_reached_and_its_begin_that_threshold() {
        let mut play = GadgetPlay::from_config(&crucible(240, 5, &[0, 400, 1600])).unwrap();
        let at = |play: &mut GadgetPlay, progress| {
            play.progress = progress;
            (play.stage(), play.stage_begin())
        };

        assert_eq!(at(&mut play, 0), (0, 0));
        assert_eq!(at(&mut play, 399), (0, 0));
        assert_eq!(at(&mut play, 400), (1, 400));
        assert_eq!(at(&mut play, 1599), (1, 400));
        assert_eq!(at(&mut play, 1600), (2, 1600));
    }

    #[test]
    fn a_crucible_gadget_appears_with_its_play_info_and_the_open_mp_plays_prepare_end() {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        harness.world.insert_resource(MpPlayRead(open_mp_play_33));
        let scene = harness.big_world();

        harness.enter(OWNER, scene, AT);

        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find_map(|info| match &info.entity {
                Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.play_info.clone(),
                _ => None,
            })
            .expect("the crucible gadget's play info");
        let crucible = GadgetCrucibleInfo {
            mp_play_id: 33,
            prepare_end_time: PREPARE_END,
            ..GadgetCrucibleInfo::default()
        };
        let expected = GadgetPlayInfo {
            play_type: 1,
            duration: 900,
            progress_stage_list: vec![0, 300, 3300],
            start_cd: 3,
            play_info: Some(gadget_play_info::PlayInfo::CrucibleInfo(crucible)),
            ..GadgetPlayInfo::default()
        };
        assert_eq!(info, expected);
    }

    #[test]
    fn a_start_without_the_open_mp_play_is_refused_and_tells_no_one() {
        let (mut harness, gadget) = crucible_world(None);

        let refused = start(&mut harness.world, gadget);
        harness.settle();

        assert_eq!(refused, Err(PlayError::MpPlayClosed(33)));
        assert!(harness.sent_kinds().is_empty());
        assert!(harness.log().is_empty());
        assert!(!play(&harness.world, gadget).unwrap().is_started());
    }

    #[test]
    fn a_start_tells_the_viewers_raises_the_start_and_the_countdown_end() {
        let (mut harness, gadget) = crucible_world(Some(MpPlayRead(open_mp_play_33)));
        let now = now_s(&harness.world);

        start(&mut harness.world, gadget).unwrap();
        harness.settle();
        let again = start(&mut harness.world, gadget);

        let started = harness.sent::<GadgetPlayStartNotify>();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!((started[0].1.start_time, started[0].1.play_type), (now, 1));
        assert_eq!(harness.log(), ["7 41 1 1 0 1"]);
        assert_eq!(again, Err(PlayError::Started(gadget)));
        harness.advance(Duration::from_secs(2));
        assert!(harness.log().is_empty());
        harness.advance(Duration::from_secs(1));
        assert_eq!(harness.log(), ["7 42 1 1 0 1"]);
    }

    #[test]
    fn progress_tells_the_viewers_and_reaching_the_last_stage_wins() {
        let (mut harness, gadget) = started();
        harness.advance(Duration::from_secs(10));
        harness.log();

        add_progress(&mut harness.world, gadget, 299).unwrap();
        add_progress(&mut harness.world, gadget, 1).unwrap();
        harness.settle();
        let data: Vec<u32> = harness
            .sent::<GadgetPlayDataNotify>()
            .into_iter()
            .map(|(_, notify)| notify.progress)
            .collect();
        assert_eq!(data, [299, 300]);
        let changed = GadgetPlayStageChanged {
            gadget,
            old_stage: 0,
            cur_stage: 1,
            final_stage: 2,
        };
        assert_eq!(harness.events::<GadgetPlayStageChanged>(), [changed]);

        add_progress(&mut harness.world, gadget, 10_000).unwrap();
        harness.settle();

        assert_eq!(stops(&mut harness), [(true, 7)]);
        assert_eq!(harness.log(), ["7 43 1 1 1 1"]);
        let held = play(&harness.world, gadget).unwrap();
        assert_eq!((held.start_time, held.progress), (0, 0));
        let not_started = add_progress(&mut harness.world, gadget, 1);
        assert_eq!(not_started, Err(PlayError::NotStarted(gadget)));
    }

    #[test]
    fn taking_progress_away_stops_at_zero_and_never_wins() {
        let (mut harness, gadget) = started();
        add_progress(&mut harness.world, gadget, 400).unwrap();

        add_progress(&mut harness.world, gadget, -1000).unwrap();
        harness.settle();

        let held = play(&harness.world, gadget).unwrap();
        assert_eq!((held.progress, held.stage()), (0, 0));
        assert!(held.is_started());
        assert!(stops(&mut harness).is_empty());
    }

    #[derive(Resource, Default)]
    struct Battles(Vec<String>);

    const TOP_SCORER_WATCHER: u32 = 2_010_103;

    fn battle_hooks() -> MpPlayBattleHooks {
        fn log(world: &mut World, line: String) {
            world.get_resource_or_init::<Battles>().0.push(line);
        }

        MpPlayBattleHooks {
            start: |world, _, play_id| log(world, format!("start {play_id}")),
            scored: |world, _, play_id, info| {
                log(world, format!("scored {play_id} {:?}", info.max_score));
                let title = BattleTitle {
                    watcher_id: TOP_SCORER_WATCHER,
                    trigger: TitleTrigger::MaxScore,
                };
                BTreeMap::from([(OWNER, title)])
            },
            stop: |world, _, end| log(world, format!("{end:?}")),
            join: |world, uid, play_id| log(world, format!("join {} {play_id}", uid.0)),
            exit: |world, uid, play_id| log(world, format!("exit {} {play_id}", uid.0)),
        }
    }

    #[test]
    fn a_player_entering_mid_battle_joins_it_and_one_leaving_loses_its_values_and_exits() {
        let (mut harness, gadget) = crucible_world(Some(MpPlayRead(open_mp_play_33)));
        harness.world.insert_resource(battle_hooks());
        harness.add_guest();

        start(&mut harness.world, gadget).unwrap();
        set_uid_value(&mut harness.world, gadget, GUEST, "Fire", 5).unwrap();
        set_uid_value(&mut harness.world, gadget, OWNER, "Fire", 7).unwrap();
        harness.log_out_saved(GUEST);
        let values_left = play(&harness.world, gadget).unwrap().uid_values.clone();
        harness.add_guest();

        let battles = &harness.world.resource::<Battles>().0;
        assert_eq!(battles, &["start 33", "exit 2 33", "join 2 33"]);
        assert_eq!(values_left, values(&[(OWNER, "Fire", 7)]));
    }

    #[test]
    fn a_guest_leaving_keeps_the_started_play_and_the_owner_leaving_loses_it() {
        let (mut harness, gadget) = started();
        harness.add_guest();

        let guest = harness.player(GUEST);
        on_player_leaving(&mut harness.world, guest);
        assert!(play(&harness.world, gadget).unwrap().is_started());
        let owner = harness.player(OWNER);
        on_player_leaving(&mut harness.world, owner);

        assert!(!play(&harness.world, gadget).unwrap().is_started());
    }

    #[test]
    fn a_world_turning_single_loses_its_started_play_and_a_multiplayer_one_keeps_it() {
        let (mut harness, gadget) = started();

        set_mode(&mut harness.world, WorldMode::Multi);
        on_quit_mp_mode(&mut harness.world);
        harness.settle();
        assert!(stops(&mut harness).is_empty());
        set_mode(&mut harness.world, WorldMode::Single);
        on_quit_mp_mode(&mut harness.world);
        harness.settle();

        assert_eq!(stops(&mut harness), [(false, 900)]);
        assert!(!play(&harness.world, gadget).unwrap().is_started());
    }

    fn scoring(budget_s: u32, names: &[&str]) -> CrucibleScoring {
        CrucibleScoring {
            score_budget_s: budget_s,
            element_names: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn a_start_and_its_stop_reach_the_mp_play_battle_with_its_scores() {
        let (mut harness, gadget) = crucible_world(Some(MpPlayRead(open_mp_play_33)));
        harness.world.insert_resource(battle_hooks());
        harness
            .world
            .insert_resource(scoring(900, &["Fire", "Water"]));

        start(&mut harness.world, gadget).unwrap();
        set_uid_value(&mut harness.world, gadget, OWNER, "Fire", 30).unwrap();
        set_uid_value(&mut harness.world, gadget, OWNER, "Water", 10).unwrap();
        harness.advance(Duration::from_secs(13));
        add_progress(&mut harness.world, gadget, 3300).unwrap();

        let end = MpPlayBattleEnd {
            mp_play_id: 33,
            is_win: true,
            cost_time: 10,
            team_score: 890,
            uid_scores: BTreeMap::from([(OWNER, 40)]),
        };
        let scored = format!("scored 33 {:?}", Some((OWNER, 40)));
        let battles = &harness.world.resource::<Battles>().0;
        assert_eq!(
            battles,
            &["start 33".to_owned(), scored, format!("{end:?}")]
        );
        let sent = harness.sent::<GadgetPlayStopNotify>();
        let notify = &sent[0].1;
        let owner = GadgetPlayUidInfo {
            uid: OWNER.0,
            score: 40,
            battle_watcher_id: TOP_SCORER_WATCHER,
            ..GadgetPlayUidInfo::default()
        };
        assert_eq!(
            (notify.score, notify.uid_info_list.clone()),
            (890, vec![owner])
        );
    }

    #[test]
    fn crucible_scoring_reads_its_budget_and_element_names() {
        let row = |value: &[&str]| ConstValueRow {
            name: CRUCIBLE_CONFIG.to_owned(),
            value: value.iter().map(|slot| (*slot).to_owned()).collect(),
        };
        let values = |rows| ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap();

        let read = CrucibleScoring::from_const_values(&values(vec![row(&[
            "900",
            "Fire,Water,AntiFire",
            "",
        ])]));
        let missing = CrucibleScoring::from_const_values(&values(Vec::new()));

        assert_eq!(read, scoring(900, &["Fire", "Water", "AntiFire"]));
        assert_eq!(missing, CrucibleScoring::default());
    }

    #[test]
    fn the_battle_score_is_the_budget_left_and_nothing_past_it() {
        let scoring = scoring(900, &[]);

        assert_eq!(scoring.battle_score(240), 660);
        assert_eq!(scoring.battle_score(900), 0);
        assert_eq!(scoring.battle_score(901), 0);
    }

    fn values(entries: &[(Uid, &str, u32)]) -> BTreeMap<Uid, BTreeMap<String, u32>> {
        let mut values: BTreeMap<Uid, BTreeMap<String, u32>> = BTreeMap::new();
        for &(uid, key, value) in entries {
            values.entry(uid).or_default().insert(key.to_owned(), value);
        }
        values
    }

    #[test]
    fn element_scores_sum_the_named_values_and_the_first_highest_tops_them() {
        let scoring = scoring(900, &["Fire", "Water"]);
        let third = Uid(3);
        let values = values(&[
            (OWNER, "Fire", 5),
            (OWNER, "Water", 3),
            (OWNER, "Fire_ball", 7),
            (GUEST, "Fire", 8),
            (GUEST, "Rock", 50),
        ]);

        let info = scoring.battle_info(&values, &[OWNER, GUEST, third]);

        let scores = BTreeMap::from([(OWNER, 8), (GUEST, 8), (third, 0)]);
        assert_eq!(info.uid_scores, scores);
        assert_eq!(info.max_score, Some((OWNER, 8)));
    }

    #[test]
    fn balls_list_each_nonzero_element_ball_and_the_most_balls_top_them() {
        let scoring = scoring(900, &["Fire", "Water", "Bogus"]);
        let values = values(&[
            (OWNER, "Fire_ball", 2),
            (OWNER, "Water_ball", 0),
            (GUEST, "Water_ball", 3),
            (GUEST, "Bogus_ball", 9),
        ]);

        let info = scoring.battle_info(&values, &[OWNER, GUEST]);

        let ball = |uid, element, num| SubmittedBalls { uid, element, num };
        let balls = [
            ball(OWNER, ElementType::Fire, 2),
            ball(GUEST, ElementType::Water, 3),
        ];
        assert_eq!(info.balls, balls);
        assert_eq!(info.max_ball, Some((GUEST, 3)));
        assert_eq!(info.max_score, None);
    }

    #[test]
    fn titles_go_in_watcher_order_to_the_first_finisher_without_one() {
        let third = Uid(3);
        let done = [(OWNER, 10), (GUEST, 10), (OWNER, 11), (third, 12)];

        let titles = assign_titles(&[10, 11, 12], &[OWNER, GUEST, third], |uid, id| {
            done.contains(&(uid, id))
        });

        assert_eq!(titles, BTreeMap::from([(OWNER, 10), (third, 12)]));
    }

    #[test]
    fn a_title_shows_its_top_value_only_to_the_player_holding_it() {
        let info = BattleInfo {
            max_score: Some((OWNER, 50)),
            max_ball: Some((GUEST, 4)),
            ..BattleInfo::default()
        };
        let title = |trigger| BattleTitle {
            watcher_id: 1,
            trigger,
        };

        assert_eq!(
            info.title_score(OWNER, Some(&title(TitleTrigger::MaxScore))),
            50
        );
        assert_eq!(
            info.title_score(GUEST, Some(&title(TitleTrigger::MaxScore))),
            0
        );
        assert_eq!(
            info.title_score(GUEST, Some(&title(TitleTrigger::MaxBall))),
            4
        );
        assert_eq!(
            info.title_score(OWNER, Some(&title(TitleTrigger::Other))),
            0
        );
        assert_eq!(info.title_score(OWNER, None), 0);
    }

    #[test]
    fn the_duration_running_out_after_the_countdown_is_a_loss() {
        let (mut harness, gadget) = started();

        harness.advance(Duration::from_secs(902));
        assert!(stops(&mut harness).is_empty());
        harness.advance(Duration::from_secs(1));

        assert_eq!(stops(&mut harness), [(false, 900)]);
        assert!(!play(&harness.world, gadget).unwrap().is_started());
    }

    #[test]
    fn a_stop_inside_the_countdown_costs_the_whole_duration_and_no_countdown_end_follows() {
        let (mut harness, gadget) = started();

        stop(&mut harness.world, gadget).unwrap();
        harness.settle();
        harness.advance(Duration::from_secs(5));

        assert_eq!(stops(&mut harness), [(false, 900)]);
        assert_eq!(harness.log(), ["7 43 1 1 0 1"]);
        assert_eq!(
            stop(&mut harness.world, gadget),
            Err(PlayError::NotStarted(gadget))
        );
    }

    #[test]
    fn uid_values_are_kept_on_a_stopped_play_and_dropped_at_a_stop() {
        let (mut harness, gadget) = crucible_world(Some(MpPlayRead(open_mp_play_33)));
        let world = &mut harness.world;

        set_uid_value(world, gadget, OWNER, "Fire", 5).unwrap();
        let too_large = set_uid_value(world, gadget, OWNER, "Fire", 1 << 31);

        assert_eq!(uid_value(world, gadget, OWNER, "Fire"), Ok(5));
        assert_eq!(uid_value(world, gadget, OWNER, "Water"), Ok(0));
        assert_eq!(uid_value(world, gadget, GUEST, "Fire"), Ok(0));
        assert_eq!(too_large, Err(PlayError::ValueTooLarge(1 << 31)));
        start(world, gadget).unwrap();
        stop(world, gadget).unwrap();
        assert_eq!(uid_value(world, gadget, OWNER, "Fire"), Ok(0));
    }

    #[test]
    fn a_uid_op_tells_the_viewers_and_an_empty_uid_list_is_refused() {
        let (mut harness, gadget) = crucible_world(None);
        let op = UidOp {
            uids: vec![OWNER.0],
            op: 1,
            param_str: "clear_energy".to_owned(),
            params: vec![3],
        };

        notify_uid_op(&mut harness.world, gadget, op.clone()).unwrap();
        let empty = UidOp {
            uids: Vec::new(),
            ..op
        };
        let refused = notify_uid_op(&mut harness.world, gadget, empty);

        let sent = harness.sent::<GadgetPlayUidOpNotify>();
        assert_eq!(sent.len(), 1);
        let notify = &sent[0].1;
        assert_eq!(
            (notify.uid_list.clone(), notify.op, notify.play_type),
            (vec![OWNER.0], 1, 1)
        );
        assert_eq!(
            (notify.param_str.as_str(), notify.param_list.clone()),
            ("clear_energy", vec![3])
        );
        assert_eq!(refused, Err(PlayError::NoUids));
    }

    #[test]
    fn a_running_play_whose_gadget_leaves_stops_as_a_loss() {
        let (mut harness, gadget) = started();
        let group = harness.world.get::<FromGroup>(gadget).unwrap().group;

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        assert_eq!(stops(&mut harness), [(false, 900)]);
    }
}
