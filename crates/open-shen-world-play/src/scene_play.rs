//! Official `BaseScenePlayBattle`: a scene play's battle phases, progress, uid values and settle.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    DelScenePlayTeamEntityNotify, ItemParam, ScenePlayBattleInfo, ScenePlayBattleInfoNotify,
    ScenePlayBattleInterruptNotify, ScenePlayBattleResultNotify, ScenePlayBattleSettleRewardInfo,
    ScenePlayBattleUidOpNotify, SyncScenePlayTeamEntityNotify, VisionType,
};
use open_shen_resources::MpPlayGroupRow;
use open_shen_types::{ConfigId, DropId, GadgetId, GroupId, ItemCount, Uid, Vec3};
use open_shen_world_ability::GroupTarget as AbilityTarget;
use open_shen_world_ability::{
    attach_ability_groups, attach_avatar_ability_groups, detach_ability_groups,
    detach_avatar_ability_groups, init_play_team_abilities,
};
use open_shen_world_combat::AvatarDied;
use open_shen_world_dungeon::ReturnPoint;
use open_shen_world_group::api::member;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::load::block_group_script;
use open_shen_world_group::vm::lua_running;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::{
    NearestReborn, ScenePresence, TransferDest, TransferReason, begin_transfer, is_entering,
};
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::location::SavedPresence;
use open_shen_world_scene::movement::place_player;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::team::entities::{
    PlayTeamEntity, play_team_entity_info, spawn_play_team_entity,
};
use open_shen_world_scene::world::{WorldMode, WorldState, notify_mp_mode, set_mode};
use tracing::debug;

use crate::error::PlayError;
use crate::events::{ScenePlayBattleSettled, ScenePlayBattleToggled, SettledPlayer};
use crate::gallery::ability::GroupChange;

/// Official `player_count_timer_ptr_`, started at the init and kept until the clear.
const COUNT_PERIOD: Duration = Duration::from_secs(5);

/// Official `transferPlayersToBornPos` leaves a player this close to the centre in place.
const STAY_RADIUS: f32 = 80.0;

/// Official `MpPlayType` codes whose wins `calcBattleScore` scores: crucible and dragon spine.
const SCORED_PLAY_TYPES: [u32; 2] = [1, 3];

/// Official `ScenePlayBattleType`; scripts read 1 as a lone owner's run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleKind {
    Direct,
    Match,
}

impl BattleKind {
    pub const fn code(self) -> u32 {
        match self {
            Self::Direct => 1,
            Self::Match => 2,
        }
    }
}

/// Official `ScenePlayBattleState`, raised to the play's groups as `param3`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BattleState {
    #[default]
    None,
    Init,
    Prepare,
    Ready,
    Prestart,
    Start,
    Stop,
}

impl BattleState {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Init => 1,
            Self::Prepare => 2,
            Self::Ready => 3,
            Self::Prestart => 4,
            Self::Start => 5,
            Self::Stop => 6,
        }
    }

    pub const fn is_running(self) -> bool {
        !matches!(self, Self::None | Self::Stop)
    }

    /// Official `findNearestRebornPosRot` reads a battle past its init up to its start.
    const fn has_reborn(self) -> bool {
        matches!(
            self,
            Self::Prepare | Self::Ready | Self::Prestart | Self::Start
        )
    }

    /// Official registers the world player observer at the prepare and drops it at the clear.
    const fn watches_players(self) -> bool {
        !matches!(self, Self::None | Self::Init)
    }
}

/// Official `ScenePlayBattleStopReason`, the result event's `param3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleEnd {
    Lose,
    Win,
    Interrupt,
}

impl BattleEnd {
    pub const fn code(self) -> u32 {
        match self {
            Self::Lose => 0,
            Self::Win => 1,
            Self::Interrupt => 2,
        }
    }
}

/// `PrestartScenePlayBattle`'s table; stage thresholds rise strictly from 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BattleParam {
    pub duration: u32,
    pub start_cd: u32,
    pub progress_stages: Vec<u32>,
    pub mode: u32,
}

impl BattleParam {
    /// Official `getCurStage`: the last stage whose threshold `progress` reached, -1 without any.
    pub fn stage(&self, progress: u32) -> i64 {
        if self.progress_stages.is_empty() {
            return -1;
        }
        let below = self.progress_stages[1..]
            .iter()
            .position(|&threshold| progress < threshold);
        let index = below.unwrap_or(self.progress_stages.len() - 1);

        index as i64
    }

    /// Official `getCurStageBeginProgress`: that stage's threshold, -1 without stages.
    pub fn stage_begin(&self, progress: u32) -> i64 {
        match usize::try_from(self.stage(progress)) {
            Ok(index) => i64::from(self.progress_stages[index]),
            Err(_) => -1,
        }
    }

    /// Official `isBattleWin`: the last threshold reached.
    fn is_won(&self, progress: u32) -> bool {
        self.progress_stages
            .last()
            .is_some_and(|&last| progress >= last)
    }
}

/// The owner's scene play a battle runs for, as feature-match's record holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePlayRef {
    pub play_id: u32,
    pub play_type: u32,
    pub entry_id: u32,
}

#[derive(Clone, Debug)]
pub struct ScenePlayBattle {
    pub play: ScenePlayRef,
    pub kind: BattleKind,
    pub owner: Uid,
    pub state: BattleState,
    /// Unix seconds.
    pub prepare_end_s: u64,
    /// Unix seconds; the countdown's end, set at the prestart.
    pub start_s: u64,
    pub progress: u32,
    pub param: BattleParam,
    pub uid_values: BTreeMap<Uid, BTreeMap<String, i64>>,
    /// Official `join_player_map_`: the world's players at the prepare and those entering after.
    pub joined: BTreeSet<Uid>,
    pub team_entity_gadget: GadgetId,
    /// Official `play_team_entity_wtr_map_`: each player's play team entity, kept until the clear.
    pub team_entities: BTreeMap<Uid, Entity>,
    interrupting: bool,
    timers: BattleTimers,
}

#[derive(Clone, Copy, Debug, Default)]
struct BattleTimers {
    count: Option<TimerId>,
    ready: Option<TimerId>,
    start: Option<TimerId>,
    stop: Option<TimerId>,
}

impl ScenePlayBattle {
    /// Official `getUidValue`: 0 for a uid or key never set.
    pub fn uid_value(&self, uid: Uid, key: &str) -> i64 {
        self.uid_values
            .get(&uid)
            .and_then(|values| values.get(key))
            .copied()
            .unwrap_or(0)
    }

    fn info(&self) -> ScenePlayBattleInfo {
        ScenePlayBattleInfo {
            play_type: self.play.play_type,
            play_id: self.play.play_id,
            state: self.state.code(),
            prepare_end_time: whole_seconds(self.prepare_end_s),
            start_time: whole_seconds(self.start_s),
            duration: self.param.duration,
            progress_stage_list: self.param.progress_stages.clone(),
            progress: self.progress,
            mode: self.param.mode,
            r#type: self.kind.code(),
            ..ScenePlayBattleInfo::default()
        }
    }
}

/// On the owner's main world scene, keyed by play id; a cleared battle stays at `None`.
#[derive(Component, Clone, Debug, Default)]
pub struct ScenePlayBattles(pub BTreeMap<u32, ScenePlayBattle>);

/// The game seam's mp play watchers at official `onPlayerJoin` and `onPlayerExit`.
#[derive(Resource, Clone, Copy)]
pub struct BattleWatchers {
    pub join: fn(&mut World, Uid, u32),
    pub exit: fn(&mut World, Uid, u32),
}

impl Default for BattleWatchers {
    fn default() -> Self {
        Self {
            join: |_, _, _| {},
            exit: |_, _, _| {},
        }
    }
}

/// The seam's direct-to-bag grant of a play's drop: what it added, `None` for a refused roll.
#[derive(Resource, Clone, Copy)]
pub struct BattleRewards {
    pub grant: fn(&mut World, Uid, u32, DropId) -> Option<Vec<ItemCount>>,
}

impl Default for BattleRewards {
    fn default() -> Self {
        Self {
            grant: |_, _, _, _| None,
        }
    }
}

/// Official `tryGrantReward`'s drops: a direct-to-bag entry's column at each player's world level.
pub fn direct_rewards(row: &MpPlayGroupRow, levels: &[(Uid, u32)]) -> Vec<(Uid, DropId)> {
    if !row.is_direct_to_bag {
        return Vec::new();
    }

    levels
        .iter()
        .filter_map(|&(uid, level)| row.reward_for(level).map(|reward| (uid, reward.drop_id)))
        .collect()
}

/// Official `transferPlayersToBornPos`'s pick: all when forced, else those away from the centre.
pub fn born_movers(forced: bool, players: &[(Uid, Option<f32>)]) -> Vec<Uid> {
    players
        .iter()
        .filter(|(_, distance)| forced || !distance.is_some_and(|d| d < STAY_RADIUS))
        .map(|&(uid, _)| uid)
        .collect()
}

/// `ScenePlayBattleUidOp`'s arguments past the battle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UidOp {
    pub config_id: ConfigId,
    pub uids: Vec<Uid>,
    pub op: u32,
    pub param_str: String,
    pub params: Vec<u32>,
    pub targets: Vec<u32>,
    pub index: u32,
    pub duration: u32,
}

pub fn battle(world: &World, scene: Entity, play_id: u32) -> Option<&ScenePlayBattle> {
    world.get::<ScenePlayBattles>(scene)?.0.get(&play_id)
}

/// Official `checkHasBattleWithDirectType`, the co-op listing's 1227.
pub fn direct_battle_running(world: &World, scene: Entity) -> bool {
    world.get::<ScenePlayBattles>(scene).is_some_and(|battles| {
        battles
            .0
            .values()
            .any(|battle| battle.state != BattleState::None && battle.kind == BattleKind::Direct)
    })
}

/// Official `BaseScenePlay::enableBattle` and `onBattleInit`: a new battle once the last clears.
pub fn enable(
    world: &mut World,
    scene: Entity,
    play: ScenePlayRef,
    kind: BattleKind,
) -> Result<(), PlayError> {
    let owner = world
        .get::<SceneRoot>(scene)
        .map(|root| root.owner)
        .ok_or(PlayError::NoScenePlayBattle(play.play_id))?;
    let busy =
        battle(world, scene, play.play_id).is_some_and(|held| held.state != BattleState::None);
    if busy {
        return Err(PlayError::ScenePlayBattleState(play.play_id));
    }
    if entry(world, play.entry_id).is_none() {
        return Err(PlayError::UnknownScenePlayEntry(play.entry_id));
    }

    let count = TimerSpec {
        clock: Clock::Wall,
        delay: COUNT_PERIOD,
        repeat: Repeat::Every(COUNT_PERIOD),
        owner: scene,
        callback: on_count_timer,
        payload: play.play_id.into(),
    };
    let timers = BattleTimers {
        count: schedule(world, count).ok(),
        ..BattleTimers::default()
    };
    let battle = ScenePlayBattle {
        play,
        kind,
        owner,
        state: BattleState::Init,
        prepare_end_s: 0,
        start_s: 0,
        progress: 0,
        param: BattleParam::default(),
        uid_values: BTreeMap::new(),
        joined: BTreeSet::new(),
        team_entity_gadget: GadgetId(0),
        team_entities: BTreeMap::new(),
        interrupting: false,
        timers,
    };
    let mut battles = world.entity_mut(scene);
    let mut battles = battles.entry::<ScenePlayBattles>().or_default();
    battles.get_mut().0.insert(play.play_id, battle);
    let forced = world.resource::<WorldState>().mode != WorldMode::Multi;
    if forced {
        set_mode(world, WorldMode::Multi);
        notify_mp_mode(world, Recipient::World { except: None });
    }
    transfer_to_born(world, scene, play, forced);
    toggled(world, owner, play.play_id, true);

    if kind == BattleKind::Direct && in_area(world, scene, play.entry_id, owner) {
        prepare(world, scene, play.play_id);
    }
    Ok(())
}

/// Official `onBattlePrestart`, from Lua once the battle is ready.
pub fn prestart(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    param: BattleParam,
) -> Result<(), PlayError> {
    let state = battle(world, scene, play_id).map(|held| held.state);
    if state != Some(BattleState::Ready) {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    let gadget = battle(world, scene, play_id).map_or(GadgetId(0), |held| held.team_entity_gadget);
    if gadget.0 != 0 {
        let created: Vec<Entity> = players_in_scene(world, scene)
            .into_iter()
            .filter_map(|uid| create_team_entity(world, scene, play_id, uid))
            .collect();
        sync_team_entities(world, scene, &created);
    }

    let start_s = now_s(world) + u64::from(param.start_cd);
    let timer = schedule_once(world, scene, play_id, param.start_cd, on_start_timer);
    with_battle(world, scene, play_id, |held| {
        held.state = BattleState::Prestart;
        held.param = param;
        held.start_s = start_s;
        held.timers.start = timer;
    });

    raise_state(world, scene, play_id);
    broadcast_info(world, scene, play_id);
    Ok(())
}

/// Official `addProgress`: only a started battle that is not being interrupted moves.
pub fn add_progress(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    add: u32,
) -> Result<(), PlayError> {
    let Some(held) = battle(world, scene, play_id) else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    if held.state != BattleState::Start || held.interrupting {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    if add == 0 {
        return Ok(());
    }
    if held.param.progress_stages.is_empty() {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }

    let progress = held.progress.saturating_add(add);
    move_progress(world, scene, play_id, progress);

    let won = battle(world, scene, play_id).is_some_and(|held| held.param.is_won(held.progress));
    if won {
        stop(world, scene, play_id, BattleEnd::Win)?;
    }
    Ok(())
}

/// Official `subProgress`: any state, floored at 0.
pub fn sub_progress(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    sub: u32,
) -> Result<(), PlayError> {
    let Some(held) = battle(world, scene, play_id) else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    if sub == 0 {
        return Ok(());
    }

    let progress = held.progress.saturating_sub(sub);
    move_progress(world, scene, play_id, progress);
    Ok(())
}

/// Official `failBattle`.
pub fn fail(world: &mut World, scene: Entity, play_id: u32) -> Result<(), PlayError> {
    let running = battle(world, scene, play_id).is_some_and(|held| held.state.is_running());
    if !running {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    stop(world, scene, play_id, BattleEnd::Lose)
}

pub fn set_uid_value(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    uid: Uid,
    key: &str,
    value: i64,
) -> Result<(), PlayError> {
    let held = with_battle(world, scene, play_id, |held| {
        let values = held.uid_values.entry(uid).or_default();
        values.insert(key.to_owned(), value);
    });
    held.ok_or(PlayError::NoScenePlayBattle(play_id))
}

/// Official `setPlayTeamEntityGadgetId`: the gadget must be in the pack.
pub fn set_team_entity_gadget(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    gadget: GadgetId,
) -> Result<(), PlayError> {
    let data = world.resource::<GameData>().0.clone();
    if data.gadget().gadgets.get(gadget).is_none() {
        return Err(PlayError::UnknownGadget(gadget));
    }
    let held = with_battle(world, scene, play_id, |held| {
        held.team_entity_gadget = gadget
    });
    held.ok_or(PlayError::NoScenePlayBattle(play_id))
}

/// Official `notifyUidOp`: to the viewers of the group's gadget of that config.
pub fn uid_op(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    group: Entity,
    op: UidOp,
) -> Result<(), PlayError> {
    let Some(held) = battle(world, scene, play_id) else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    let play = held.play;
    let gadget = member(world, group, MemberKind::Gadget, op.config_id);
    let Some((gadget, at)) =
        gadget.and_then(|gadget| Some((gadget, *world.get::<InScene>(gadget)?)))
    else {
        return Err(PlayError::ScenePlayBattleState(play_id));
    };
    if op.uids.is_empty() {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }

    let notify = ScenePlayBattleUidOpNotify {
        play_id: play.play_id,
        play_type: play.play_type,
        entity_id: at.id.raw(),
        uid_list: op.uids.iter().map(|uid| uid.0).collect(),
        op: op.op,
        param_str: op.param_str,
        param_list: op.params,
        param_target_list: op.targets,
        param_index: op.index,
        param_duration: op.duration,
        ..ScenePlayBattleUidOpNotify::default()
    };
    send(world, Recipient::Players(viewers_of(world, gadget)), notify);
    Ok(())
}

/// Official `interruptBattle`; the state is read again after the handlers, which may stop it.
pub fn interrupt(world: &mut World, scene: Entity, play_id: u32) -> Result<(), PlayError> {
    let Some(state) = battle(world, scene, play_id).map(|held| held.state) else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    if !state.is_running() {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    let play = with_battle(world, scene, play_id, |held| {
        held.interrupting = true;
        held.play
    });
    let Some(play) = play else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };

    raise_on_groups(
        world,
        scene,
        play,
        EventType::SceneMpPlayBattleInterrupt,
        state.code(),
    );
    let notify = ScenePlayBattleInterruptNotify {
        play_id,
        play_type: play.play_type,
        interrupt_state: state.code(),
        ..ScenePlayBattleInterruptNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );

    let state = battle(world, scene, play_id).map(|held| held.state);
    let ended = match state {
        Some(BattleState::Ready | BattleState::Prestart | BattleState::Start) => {
            stop(world, scene, play_id, BattleEnd::Interrupt)
        }
        _ => {
            clear(world, scene, play_id);
            Ok(())
        }
    };

    place_owner_at_safe_point(world, scene, play);
    ended
}

/// Official `interruptBattle`'s `setPlayerLocation`: the owner's spot in the scene, wherever it is.
fn place_owner_at_safe_point(world: &mut World, scene: Entity, play: ScenePlayRef) {
    let Some(row) = entry(world, play.entry_id) else {
        return;
    };
    if row.safe_group_id.0 == 0 {
        return;
    }
    let Some((pos, rot)) = group_point(world, row.safe_group_id, row.safe_config_id) else {
        debug!(
            "scene play {}: no safe point to leave the owner at",
            play.play_id
        );
        return;
    };
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(root.owner) else {
        return;
    };
    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == scene);
    if here {
        place_player(world, player, scene, pos, rot);
        return;
    }

    // Official's spot is what a domain quit and a relogin from elsewhere go back to.
    if let Some(mut back) = world.get_mut::<ReturnPoint>(player)
        && back.scene_id == root.id
    {
        back.pos = pos;
        back.rot = rot;
    }
    if let Some(mut saved) = world.get_mut::<SavedPresence>(player)
        && saved.prev_scene == Some(root.id)
    {
        saved.prev_pos = pos;
        saved.prev_rot = rot;
    }
}

/// Official `forcePlayerBackBornPos`, from the client's `ScenePlayOutofRegionNotify`.
pub fn force_back_to_born(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    player: Entity,
) -> Result<(), PlayError> {
    let Some(held) = battle(world, scene, play_id) else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    if matches!(held.state, BattleState::None | BattleState::Init) {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    let play = held.play;
    if is_entering(world, player) || world.get::<Disconnected>(player).is_some() {
        return Err(PlayError::ScenePlayBattleState(play_id));
    }
    let Some(born) = born_point(world, play) else {
        return Err(PlayError::UnknownScenePlayEntry(play.entry_id));
    };

    jump_to_born(world, scene, player, born);
    Ok(())
}

/// Official `onBattleStop`, which checks no state: the settle, the result, then the clear.
pub fn stop(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    end: BattleEnd,
) -> Result<(), PlayError> {
    let now = now_s(world);
    let held = with_battle(world, scene, play_id, |held| {
        held.state = BattleState::Stop;
        held.clone()
    });
    let Some(held) = held else {
        return Err(PlayError::NoScenePlayBattle(play_id));
    };
    refresh_reborn(world, scene);

    let is_win = end == BattleEnd::Win;
    let cost_time = match held.start_s {
        0 => 0,
        start if now > start => whole_seconds(now - start),
        _ => 0,
    };
    let score = score(world, held.play.play_type, is_win, cost_time);
    let players = world_players(world)
        .into_iter()
        .map(|uid| SettledPlayer {
            uid,
            values: held.uid_values.get(&uid).cloned().unwrap_or_default(),
        })
        .collect();
    let settled = ScenePlayBattleSettled {
        owner: held.owner,
        play_id,
        play_type: held.play.play_type,
        is_win,
        cost_time,
        score,
        players,
    };
    emit(world, settled);

    raise_on_groups(
        world,
        scene,
        held.play,
        EventType::SceneMpPlayBattleResult,
        end.code(),
    );
    let settle_reward_info_list = match is_win {
        true => grant_rewards(world, held.play),
        false => Vec::new(),
    };
    let result = ScenePlayBattleResultNotify {
        settle_reward_info_list,
        play_id,
        play_type: held.play.play_type,
        is_win,
        cost_time,
        ..ScenePlayBattleResultNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        result,
    );

    emit(world, ClearQueued { scene, play_id });
    Ok(())
}

/// Official `onBattleStop`'s `tryGrantReward` per world player; a refused roll names nobody.
fn grant_rewards(world: &mut World, play: ScenePlayRef) -> Vec<ScenePlayBattleSettleRewardInfo> {
    let Some(row) = entry(world, play.entry_id) else {
        return Vec::new();
    };
    let levels: Vec<(Uid, u32)> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, player)| {
            (
                uid,
                world.get::<WorldLevel>(player).map_or(0, |level| level.0),
            )
        })
        .collect();
    let grant = world.resource::<BattleRewards>().grant;

    let mut infos = Vec::new();
    for (uid, drop) in direct_rewards(&row, &levels) {
        let Some(items) = grant(world, uid, play.play_id, drop) else {
            debug!(
                "scene play {}: {uid}'s reward drop {drop} was refused",
                play.play_id
            );
            continue;
        };
        let reward_item_list = items
            .iter()
            .map(|item| ItemParam {
                item_id: item.item.0,
                count: item.count,
                ..ItemParam::default()
            })
            .collect();
        infos.push(ScenePlayBattleSettleRewardInfo {
            reward_item_list,
            uid: uid.0,
            ..ScenePlayBattleSettleRewardInfo::default()
        });
    }
    infos
}

/// Official `calcBattleScore`: a scored type's time budget left on a win, else 0.
fn score(world: &World, play_type: u32, is_win: bool, cost_time: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    let row = data.dungeon().mp_play_scores.get(play_type);
    let Some(row) = row.filter(|row| is_win && row.is_calc_score) else {
        return 0;
    };
    if !SCORED_PLAY_TYPES.contains(&play_type) {
        return 0;
    }

    let budget = row.param.first().copied().unwrap_or(0);
    budget.saturating_sub(cost_time)
}

/// Queued behind the settle and any result handler a Lua call queued, as official runs both first.
#[derive(Debug)]
pub(crate) struct ClearQueued {
    scene: Entity,
    play_id: u32,
}

impl Event for ClearQueued {
    fn subject(&self) -> Option<Entity> {
        Some(self.scene)
    }
}

/// Skips a battle enabled again since, which is neither stopping nor interrupting.
pub(crate) fn on_clear_queued(world: &mut World, queued: &ClearQueued) {
    let ending = battle(world, queued.scene, queued.play_id)
        .is_some_and(|held| held.state == BattleState::Stop || held.interrupting);
    if ending {
        clear_now(world, queued.scene, queued.play_id);
    }
}

fn clear(world: &mut World, scene: Entity, play_id: u32) {
    if lua_running(world) {
        emit(world, ClearQueued { scene, play_id });
    } else {
        clear_now(world, scene, play_id);
    }
}

/// Official `onBattleClear`: joined players exit, then a reset that keeps kind, owner and gadget.
fn clear_now(world: &mut World, scene: Entity, play_id: u32) {
    let joined = battle(world, scene, play_id)
        .filter(|held| held.state != BattleState::None)
        .map(|held| held.joined.clone());
    for uid in joined.into_iter().flatten() {
        exit(world, scene, play_id, uid);
    }
    delete_team_entities(world, scene, play_id);

    let cleared = with_battle(world, scene, play_id, |held| {
        if held.state == BattleState::None {
            return None;
        }
        held.state = BattleState::None;
        held.prepare_end_s = 0;
        held.start_s = 0;
        held.progress = 0;
        held.param = BattleParam::default();
        held.uid_values.clear();
        held.interrupting = false;
        Some((held.owner, std::mem::take(&mut held.timers)))
    });

    let Some((owner, timers)) = cleared.flatten() else {
        return;
    };
    refresh_reborn(world, scene);
    for timer in [timers.count, timers.ready, timers.start, timers.stop]
        .into_iter()
        .flatten()
    {
        cancel(world, timer);
    }
    toggled(world, owner, play_id, false);
}

/// Official `onWorldPlayerChangeEvent` on entering; a stopped battle only waits for its clear.
pub(crate) fn on_player_spawned(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    for (scene, play_id, kind, state) in watching_battles(world) {
        if state == BattleState::Stop {
            continue;
        }
        if kind == BattleKind::Direct && world.resource::<PlayerIndex>().len() > 1 {
            if let Err(error) = interrupt(world, scene, play_id) {
                debug!("scene play {play_id}: interrupt on {uid} entering failed: {error}");
            }
            continue;
        }
        let gadget =
            battle(world, scene, play_id).map_or(GadgetId(0), |held| held.team_entity_gadget);
        if matches!(state, BattleState::Prestart | BattleState::Start) && gadget.0 != 0 {
            let created = create_team_entity(world, scene, play_id, uid);
            sync_team_entities(world, scene, created.as_slice());
        }
        join(world, scene, play_id, uid);
    }
}

/// Official `onWorldPlayerChangeEvent` on leaving, which counts the world without the leaver.
pub(crate) fn on_player_leaving(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let staying = world.resource::<PlayerIndex>().len().saturating_sub(1);

    for (scene, play_id, kind, state) in watching_battles(world) {
        if kind == BattleKind::Direct
            && staying > 1
            && state.is_running()
            && let Err(error) = interrupt(world, scene, play_id)
        {
            debug!("scene play {play_id}: interrupt on {uid} leaving failed: {error}");
        }

        let joined = battle(world, scene, play_id).is_some_and(|held| held.joined.contains(&uid));
        if joined {
            exit(world, scene, play_id, uid);
        }
        let team = with_battle(world, scene, play_id, |held| {
            held.team_entities.remove(&uid)
        });
        if let Some(entity) = team.flatten() {
            delete_team_entity(world, scene, entity);
        }
    }
}

/// Official `onWorldMpModeChangeEvent`, observed from the init: a single world interrupts each.
pub fn on_quit_mp_mode(world: &mut World) {
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        return;
    }

    for (scene, play) in running_battles(world) {
        if let Err(error) = interrupt(world, scene, play.play_id) {
            let play_id = play.play_id;
            debug!("scene play {play_id}: interrupt on the world turning single failed: {error}");
        }
    }
}

/// Official `onWorldAvatarDieEvent`, observed from the init: a team wipe goes to the play's groups.
pub(crate) fn on_avatar_died(world: &mut World, event: &AvatarDied) {
    if !event.team_wiped {
        return;
    }

    for (scene, play) in running_battles(world) {
        let evt = ScriptEvent {
            param1: play.play_type.into(),
            param2: play.play_id.into(),
            uid: Some(event.uid),
            ..ScriptEvent::default()
        };
        raise_event(world, scene, play, EventType::SceneMpPlayAllAvatarDie, evt);
    }
}

fn running_battles(world: &mut World) -> Vec<(Entity, ScenePlayRef)> {
    let mut scenes = world.query::<(Entity, &ScenePlayBattles)>();
    let battles = scenes.iter(world).flat_map(|(scene, battles)| {
        let running = battles.0.values().filter(|held| held.state.is_running());
        running.map(move |held| (scene, held.play))
    });

    battles.collect()
}

fn watching_battles(world: &mut World) -> Vec<(Entity, u32, BattleKind, BattleState)> {
    let mut scenes = world.query::<(Entity, &ScenePlayBattles)>();
    let battles = scenes.iter(world).flat_map(|(scene, battles)| {
        let watching = battles
            .0
            .iter()
            .filter(|(_, held)| held.state.watches_players());
        watching.map(move |(&play_id, held)| (scene, play_id, held.kind, held.state))
    });

    battles.collect()
}

/// Official `onPlayerJoin`: the play's watchers, then its ability groups, then the join.
fn join(world: &mut World, scene: Entity, play_id: u32, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let watchers = world.resource::<BattleWatchers>().join;
    watchers(world, uid, play_id);
    change_play_groups(world, player, play_id, GroupChange::Attach);
    with_battle(world, scene, play_id, |held| held.joined.insert(uid));
}

/// Official `onPlayerExit`: the uid values, the watchers, the ability groups, then the join.
fn exit(world: &mut World, scene: Entity, play_id: u32, uid: Uid) {
    with_battle(world, scene, play_id, |held| {
        held.uid_values.remove(&uid);
        held.joined.remove(&uid);
    });
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let watchers = world.resource::<BattleWatchers>().exit;
    watchers(world, uid, play_id);
    change_play_groups(world, player, play_id, GroupChange::Detach);
}

/// The play's named `MpPlayAbilityGroupExcelConfigData` rows, on their avatar or on every one.
fn change_play_groups(world: &mut World, player: Entity, play_id: u32, change: GroupChange) {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.dungeon().mp_play_ability_groups_of(play_id);
    let named = || rows.iter().filter(|row| !row.ability_group_name.is_empty());
    let one = named()
        .filter(|row| row.avatar_id.0 != 0)
        .map(|row| (row.avatar_id, row.ability_group_name.as_str()));
    let every = named()
        .filter(|row| row.avatar_id.0 == 0)
        .map(|row| row.ability_group_name.as_str());

    match change {
        GroupChange::Attach => {
            attach_avatar_ability_groups(world, player, one);
            attach_ability_groups(world, player, AbilityTarget::Avatars, every);
        }
        GroupChange::Detach => {
            detach_avatar_ability_groups(world, player, one);
            detach_ability_groups(world, player, AbilityTarget::Avatars, every);
        }
    }
}

/// Official `createPlayTeamEntity`: the player's live one, else a new one of the battle's gadget.
fn create_team_entity(world: &mut World, scene: Entity, play_id: u32, uid: Uid) -> Option<Entity> {
    let held = battle(world, scene, play_id)?;
    let alive = held
        .team_entities
        .get(&uid)
        .copied()
        .filter(|&entity| world.get::<PlayTeamEntity>(entity).is_some());
    if alive.is_some() {
        return alive;
    }
    let gadget = held.team_entity_gadget;

    let entity = match spawn_play_team_entity(world, scene, uid, gadget) {
        Ok(entity) => entity,
        Err(error) => {
            debug!("scene play {play_id}: no play team entity for {uid}: {error}");
            return None;
        }
    };
    init_play_team_abilities(world, entity, gadget);
    with_battle(world, scene, play_id, |held| {
        held.team_entities.insert(uid, entity)
    });
    Some(entity)
}

/// Official `Scene::notifyPlayTeamEntity`: every player of the scene, nothing for an empty list.
fn sync_team_entities(world: &mut World, scene: Entity, entities: &[Entity]) {
    if entities.is_empty() {
        return;
    }
    let notify = SyncScenePlayTeamEntityNotify {
        entity_info_list: entities
            .iter()
            .filter_map(|&entity| play_team_entity_info(world, entity))
            .collect(),
        scene_id: scene_id(world, scene),
        ..SyncScenePlayTeamEntityNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

/// Official `onBattleClear`'s `delPlayTeamEntity` for each player still holding one.
fn delete_team_entities(world: &mut World, scene: Entity, play_id: u32) {
    let held = with_battle(world, scene, play_id, |held| {
        std::mem::take(&mut held.team_entities)
    });

    for entity in held.into_iter().flat_map(BTreeMap::into_values) {
        delete_team_entity(world, scene, entity);
    }
}

/// Official `Scene::delPlayTeamEntity`: the despawn and its own notify to the scene.
fn delete_team_entity(world: &mut World, scene: Entity, entity: Entity) {
    let Some(id) = world.get::<InScene>(entity).map(|at| at.id.raw()) else {
        return;
    };
    let remove = VisionContext {
        kind: VisionType::REMOVE,
        param: 0,
    };

    despawn_entities(world, &[entity], remove);
    let notify = DelScenePlayTeamEntityNotify {
        del_entity_id_list: vec![id],
        scene_id: scene_id(world, scene),
        ..DelScenePlayTeamEntityNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

fn scene_id(world: &World, scene: Entity) -> u32 {
    world.get::<SceneRoot>(scene).map_or(0, |root| root.id.0)
}

fn toggled(world: &mut World, owner: Uid, play_id: u32, enabled: bool) {
    let toggle = ScenePlayBattleToggled {
        owner,
        play_id,
        enabled,
    };
    emit(world, toggle);
}

/// Official `onBattlePrepare`, which joins every world player after the info.
fn prepare(world: &mut World, scene: Entity, play_id: u32) {
    let Some(held) = battle(world, scene, play_id) else {
        return;
    };
    if held.state != BattleState::Init {
        return;
    }
    let Some(row) = entry(world, held.play.entry_id) else {
        return;
    };
    let single = held.kind == BattleKind::Direct && row.single_prepare_secs != 0;
    let prepare_secs = if single {
        row.single_prepare_secs
    } else {
        row.prepare_secs
    };

    let prepare_end_s = now_s(world) + u64::from(prepare_secs);
    let timer = schedule_once(world, scene, play_id, prepare_secs, on_ready_timer);
    with_battle(world, scene, play_id, |held| {
        held.state = BattleState::Prepare;
        held.prepare_end_s = prepare_end_s;
        held.timers.ready = timer;
    });
    refresh_reborn(world, scene);

    raise_state(world, scene, play_id);
    broadcast_info(world, scene, play_id);
    for uid in world_players(world) {
        join(world, scene, play_id, uid);
    }
}

fn move_progress(world: &mut World, scene: Entity, play_id: u32, progress: u32) {
    let moved = with_battle(world, scene, play_id, |held| {
        let old = held.param.stage(held.progress);
        held.progress = progress;
        (
            held.play,
            old,
            held.param.stage(progress),
            held.param.progress_stages.len(),
        )
    });
    let Some((play, old, current, stages)) = moved else {
        return;
    };

    if old != current {
        let evt = ScriptEvent {
            param1: old,
            param2: current,
            param3: stages as i64 - 1,
            ..ScriptEvent::default()
        };
        raise_event(
            world,
            scene,
            play,
            EventType::SceneMpPlayBattleStageChange,
            evt,
        );
    }
    broadcast_info(world, scene, play_id);
}

fn on_count_timer(world: &mut World, fired: Fired) {
    let (scene, play_id) = (fired.owner, fired.payload as u32);
    let Some(held) = battle(world, scene, play_id).cloned() else {
        return;
    };
    let players = world_players(world);
    if held.kind == BattleKind::Direct && players.len() > 1 {
        if let Err(error) = interrupt(world, scene, play_id) {
            debug!("scene play {play_id}: interrupt on a second player failed: {error}");
        }
        return;
    }

    let inside = players
        .iter()
        .filter(|&&uid| in_area(world, scene, held.play.entry_id, uid))
        .count();
    if held.state != BattleState::Init {
        if inside < players.len() {
            pull_back(world, scene, held.play, &players);
        }
        return;
    }

    let min_players = match held.kind {
        BattleKind::Direct => Some(1),
        BattleKind::Match => {
            let data = &world.resource::<GameData>().0;
            let row = data.dungeon().mp_play_matches.get(play_id);
            row.map(|row| row.min_players)
        }
    };
    if min_players.is_some_and(|min| inside as u32 >= min) {
        prepare(world, scene, play_id);
    }
}

/// Official `onBattleReady`, which raises the state but sends no info.
fn on_ready_timer(world: &mut World, fired: Fired) {
    let (scene, play_id) = (fired.owner, fired.payload as u32);
    let readied = with_battle(world, scene, play_id, |held| {
        held.timers.ready = None;
        if held.state != BattleState::Prepare {
            return false;
        }
        held.state = BattleState::Ready;
        true
    });

    if readied == Some(true) {
        raise_state(world, scene, play_id);
    }
}

/// Official `onBattleStart`: the duration's timer, then the state and the info.
fn on_start_timer(world: &mut World, fired: Fired) {
    let (scene, play_id) = (fired.owner, fired.payload as u32);
    let state = battle(world, scene, play_id).map(|held| held.state);
    if state != Some(BattleState::Prestart) {
        return;
    }
    let duration = battle(world, scene, play_id).map_or(0, |held| held.param.duration);

    let timer = schedule_once(world, scene, play_id, duration, on_stop_timer);
    with_battle(world, scene, play_id, |held| {
        held.state = BattleState::Start;
        held.timers.start = None;
        held.timers.stop = timer;
    });

    raise_state(world, scene, play_id);
    broadcast_info(world, scene, play_id);
}

/// Official `onBattleStopTimer`: time up loses.
fn on_stop_timer(world: &mut World, fired: Fired) {
    let (scene, play_id) = (fired.owner, fired.payload as u32);
    with_battle(world, scene, play_id, |held| held.timers.stop = None);

    if let Err(error) = stop(world, scene, play_id, BattleEnd::Lose) {
        debug!("scene play {play_id}: time up found no battle: {error}");
    }
}

/// Official `isPlayerInBattleArea`: the current avatar in the battle's scene, inside the radius.
fn in_area(world: &World, scene: Entity, entry_id: u32, uid: Uid) -> bool {
    let Some(row) = entry(world, entry_id) else {
        return false;
    };
    let Some(center) = row.center() else {
        return false;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return false;
    };
    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == scene);
    let avatar = current_avatar(world, player).filter(|_| here);
    let pos = avatar.and_then(|avatar| world.get::<Transform>(avatar));

    pos.is_some_and(|pos| pos.pos.distance(center) < row.center_radius as f32)
}

/// Official `transferPlayersToBornPos`, skipping the offline; no born point moves nobody.
fn transfer_to_born(world: &mut World, scene: Entity, play: ScenePlayRef, forced: bool) {
    let Some(born) = born_point(world, play) else {
        debug!("scene play {}: no born point, nobody moves", play.play_id);
        return;
    };
    let center = entry(world, play.entry_id).and_then(|row| row.center());
    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();
    let distances: Vec<(Uid, Option<f32>)> = players
        .iter()
        .map(|&(uid, player)| {
            (
                uid,
                center.and_then(|at| avatar_distance(world, scene, player, at)),
            )
        })
        .collect();

    for uid in born_movers(forced, &distances) {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        let offline = world.get::<Disconnected>(player).is_some();
        if offline || is_entering(world, player) {
            continue;
        }
        jump_to_born(world, scene, player, born);
    }
}

/// Official `onPlayerCountTimer` past the init: those outside, not moving, online, with an avatar.
fn pull_back(world: &mut World, scene: Entity, play: ScenePlayRef, players: &[Uid]) {
    let Some(born) = born_point(world, play) else {
        debug!(
            "scene play {}: no born point to pull players back to",
            play.play_id
        );
        return;
    };

    for &uid in players {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        let away = world.get::<Disconnected>(player).is_some();
        let idle = is_entering(world, player) || away || current_avatar(world, player).is_none();
        if idle || in_area(world, scene, play.entry_id, uid) {
            continue;
        }
        jump_to_born(world, scene, player, born);
    }
}

/// The current avatar's distance to `center` while in the battle's scene.
fn avatar_distance(world: &World, scene: Entity, player: Entity, center: Vec3) -> Option<f32> {
    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == scene);
    let avatar = current_avatar(world, player).filter(|_| here)?;
    let pos = world.get::<Transform>(avatar)?.pos;
    Some(pos.distance(center))
}

/// Official `findNearestRebornPosRot`'s candidates, as the scene's `NearestReborn`.
fn refresh_reborn(world: &mut World, scene: Entity) {
    let entries: Vec<u32> = world
        .get::<ScenePlayBattles>(scene)
        .into_iter()
        .flat_map(|battles| battles.0.values())
        .filter(|held| held.state.has_reborn())
        .map(|held| held.play.entry_id)
        .collect();
    let points: Vec<(Vec3, Vec3)> = entries
        .into_iter()
        .filter_map(|entry_id| {
            let row = entry(world, entry_id)?;
            group_point(world, row.reborn_group_id, row.reborn_config_id)
        })
        .collect();

    let mut scene = world.entity_mut(scene);
    match points.is_empty() {
        true => scene.remove::<NearestReborn>(),
        false => scene.insert(NearestReborn(points)),
    };
}

fn born_point(world: &mut World, play: ScenePlayRef) -> Option<(Vec3, Vec3)> {
    let row = entry(world, play.entry_id)?;
    group_point(world, row.born_group_id, row.born_config_id)
}

/// Official `findPointConfig` on the group's script, found by group id alone.
fn group_point(world: &mut World, group: GroupId, config: ConfigId) -> Option<(Vec3, Vec3)> {
    let script = block_group_script(world, group)?;
    let point = script
        .points
        .iter()
        .find(|point| point.config_id == config)?;
    Some((point.pos, point.rot))
}

fn jump_to_born(world: &mut World, scene: Entity, player: Entity, (pos, rot): (Vec3, Vec3)) {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return;
    };
    let dest = TransferDest::Pos {
        scene_id,
        pos,
        rot: Some(rot),
    };
    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::MpPlay) {
        debug!("scene play born jump refused: {retcode:?}");
    }
}

fn entry(world: &World, entry_id: u32) -> Option<MpPlayGroupRow> {
    let data = &world.resource::<GameData>().0;
    data.dungeon().mp_play_groups.get(entry_id).cloned()
}

fn raise_state(world: &mut World, scene: Entity, play_id: u32) {
    let Some(held) = battle(world, scene, play_id) else {
        return;
    };
    let (play, state) = (held.play, held.state);
    raise_on_groups(
        world,
        scene,
        play,
        EventType::SceneMpPlayBattleState,
        state.code(),
    );
}

/// Official `notifyGroupBattleState` and its kin: type, play and `param3`, the owner as uid.
fn raise_on_groups(
    world: &mut World,
    scene: Entity,
    play: ScenePlayRef,
    kind: EventType,
    param3: u32,
) {
    let evt = ScriptEvent {
        param1: play.play_type.into(),
        param2: play.play_id.into(),
        param3: param3.into(),
        ..ScriptEvent::default()
    };
    raise_event(world, scene, play, kind, evt);
}

/// Official `notifyGroupEvent`: each loaded group of the entry's notify list, owner uid if unset.
fn raise_event(
    world: &mut World,
    scene: Entity,
    play: ScenePlayRef,
    kind: EventType,
    evt: ScriptEvent,
) {
    let Some(row) = entry(world, play.entry_id) else {
        return;
    };
    let owner = world.get::<SceneRoot>(scene).map(|root| root.owner);
    let evt = ScriptEvent {
        uid: evt.uid.or(owner),
        ..evt
    };

    for group_id in row.notify_groups() {
        if let Some(group) = find_or_load_group(world, scene, group_id) {
            raise_now(
                world,
                GroupEvent::new(kind, GroupTarget::Group(group), evt.clone()),
            );
        }
    }
}

/// Official `broadcastBattleInfo`: every player of the scene.
fn broadcast_info(world: &mut World, scene: Entity, play_id: u32) {
    let Some(held) = battle(world, scene, play_id) else {
        return;
    };
    let notify = ScenePlayBattleInfoNotify {
        battle_info: Some(held.info()),
        ..ScenePlayBattleInfoNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
}

fn with_battle<T>(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    change: impl FnOnce(&mut ScenePlayBattle) -> T,
) -> Option<T> {
    let mut battles = world.get_mut::<ScenePlayBattles>(scene)?;
    battles.0.get_mut(&play_id).map(change)
}

fn schedule_once(
    world: &mut World,
    scene: Entity,
    play_id: u32,
    secs: u32,
    callback: TimerFn,
) -> Option<TimerId> {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_secs(secs.into()),
        repeat: Repeat::Once,
        owner: scene,
        callback,
        payload: play_id.into(),
    };
    schedule(world, spec).ok()
}

/// Sorted, so the settle reaches the players in a fixed order.
fn world_players(world: &World) -> Vec<Uid> {
    world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect()
}

fn now_s(world: &World) -> u64 {
    world.resource::<WallClock>().now().0 / 1000
}

fn whole_seconds(secs: u64) -> u32 {
    u32::try_from(secs).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::WorldDataNotify;
    use open_shen_types::AvatarId;
    use open_shen_world_ability::{AbilityGroups, GroupTarget};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene, QuitReason, quit};
    use open_shen_world_scene::location::PlayerLocation;

    use super::*;
    use crate::testing::*;

    const PLAY: ScenePlayRef = ScenePlayRef {
        play_id: SCENE_PLAY,
        play_type: 3,
        entry_id: SCENE_PLAY_ENTRY,
    };

    fn enable_direct(harness: &mut Harness) {
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Direct).unwrap();
        harness.settle();
    }

    fn state(harness: &Harness) -> BattleState {
        battle(&harness.world, harness.scene(), SCENE_PLAY)
            .unwrap()
            .state
    }

    fn param(duration: u32, start_cd: u32) -> BattleParam {
        BattleParam {
            duration,
            start_cd,
            progress_stages: vec![0, 100, 200],
            mode: 0,
        }
    }

    /// A direct battle readied after its single prepare, prestarted and counted down.
    fn started(harness: &mut Harness) {
        harness.load_control_group();
        enable_direct(harness);
        harness.advance(SINGLE_PREPARE);
        let scene = harness.scene();
        prestart(&mut harness.world, scene, SCENE_PLAY, param(60, 3)).unwrap();
        harness.advance(Duration::from_secs(3));
        harness.sequence();
        harness.drain();
    }

    fn play_lines(harness: &mut Harness) -> Vec<String> {
        harness
            .sequence()
            .into_iter()
            .filter(|line| line.contains("play "))
            .collect()
    }

    #[test]
    fn a_stage_is_the_last_threshold_reached_and_none_without_thresholds() {
        let staged = param(0, 0);

        assert_eq!(
            [0, 99, 100, 199, 200, 500].map(|progress| staged.stage(progress)),
            [0, 0, 1, 1, 2, 2]
        );
        assert_eq!(
            [50, 150, 250].map(|progress| staged.stage_begin(progress)),
            [0, 100, 200]
        );
        assert_eq!(BattleParam::default().stage(10), -1);
        assert_eq!(BattleParam::default().stage_begin(10), -1);
        assert!(staged.is_won(200) && !staged.is_won(199));
    }

    #[test]
    fn a_direct_battle_with_its_owner_inside_prepares_at_once_and_readies_after_the_single_prepare()
    {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.sequence();

        enable_direct(&mut harness);

        assert_eq!(state(&harness), BattleState::Prepare);
        assert_eq!(play_lines(&mut harness), ["9 play 49 3 2 2 1"]);
        let infos = harness.sent::<ScenePlayBattleInfoNotify>();
        let info = infos[0].1.battle_info.clone().unwrap();
        assert_eq!((info.state, info.r#type, info.play_id), (2, 1, SCENE_PLAY));
        harness.advance(SINGLE_PREPARE);
        assert_eq!(state(&harness), BattleState::Ready);
        assert_eq!(play_lines(&mut harness), ["9 play 49 3 2 3 1"]);
    }

    #[test]
    fn a_matched_battle_waits_in_init_until_the_count_finds_its_minimum_inside() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();

        harness.advance(COUNT_PERIOD);
        assert_eq!(state(&harness), BattleState::Init);
        harness.add_guest();
        harness.advance(COUNT_PERIOD);

        assert_eq!(state(&harness), BattleState::Prepare);
    }

    #[test]
    fn a_world_turning_single_interrupts_a_running_battle_and_a_multiplayer_one_keeps_it() {
        let mut harness = Harness::new();
        started(&mut harness);

        on_quit_mp_mode(&mut harness.world);
        harness.settle();
        assert_eq!(state(&harness), BattleState::Start);
        set_mode(&mut harness.world, WorldMode::Single);
        on_quit_mp_mode(&mut harness.world);
        harness.settle();

        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(
            play_lines(&mut harness),
            ["9 play 54 3 2 5 1", "9 play 51 3 2 2 1"]
        );
        let interrupts = harness.sent::<ScenePlayBattleInterruptNotify>();
        let states: Vec<u32> = interrupts
            .iter()
            .map(|(_, sent)| sent.interrupt_state)
            .collect();
        assert_eq!(states, [5]);
    }

    #[test]
    fn a_wiped_team_tells_a_battle_s_groups_from_the_init_with_the_dead_player_s_uid() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        harness.add_guest();
        harness.sequence();

        harness.wipe_team(GUEST);

        assert_eq!(state(&harness), BattleState::Init);
        assert_eq!(
            play_lines(&mut harness),
            [format!("9 play 59 3 {SCENE_PLAY} 0 {}", GUEST.0)]
        );
    }

    #[test]
    fn a_wiped_team_leaves_a_started_battle_running_for_its_groups_to_decide() {
        let mut harness = Harness::new();
        started(&mut harness);

        harness.wipe_team(OWNER);

        assert_eq!(state(&harness), BattleState::Start);
        assert_eq!(
            play_lines(&mut harness),
            [format!("9 play 59 3 {SCENE_PLAY} 0 {}", OWNER.0)]
        );
    }

    #[test]
    fn a_wiped_team_tells_a_stopped_battle_nothing() {
        let mut harness = Harness::new();
        started(&mut harness);
        let scene = harness.scene();
        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        harness.sequence();

        let died = harness.kill_team(OWNER);
        on_avatar_died(&mut harness.world, &died);

        assert_eq!(state(&harness), BattleState::Stop);
        assert!(play_lines(&mut harness).is_empty());
    }

    #[test]
    fn a_death_before_the_team_s_last_tells_a_battle_nothing() {
        let mut harness = Harness::new();
        started(&mut harness);

        let died = AvatarDied {
            team_wiped: false,
            ..harness.kill_team(OWNER)
        };
        on_avatar_died(&mut harness.world, &died);

        assert!(play_lines(&mut harness).is_empty());
    }

    #[test]
    fn a_world_turning_single_leaves_a_stopped_battle_to_its_clear() {
        let mut harness = Harness::new();
        started(&mut harness);
        let scene = harness.scene();
        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Win).unwrap();

        set_mode(&mut harness.world, WorldMode::Single);
        on_quit_mp_mode(&mut harness.world);
        assert!(harness.sent::<ScenePlayBattleInterruptNotify>().is_empty());
        harness.settle();

        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(harness.events::<ScenePlayBattleSettled>().len(), 1);
    }

    #[test]
    fn a_world_turning_single_leaves_a_cleared_battle_alone() {
        let mut harness = Harness::new();
        harness.load_control_group();
        enable_direct(&mut harness);
        let scene = harness.scene();
        interrupt(&mut harness.world, scene, SCENE_PLAY).unwrap();
        harness.settle();
        harness.drain();

        set_mode(&mut harness.world, WorldMode::Single);
        on_quit_mp_mode(&mut harness.world);
        harness.settle();

        assert_eq!(state(&harness), BattleState::None);
        assert!(harness.sent::<ScenePlayBattleInterruptNotify>().is_empty());
    }

    #[test]
    fn a_direct_battle_is_interrupted_as_a_second_player_enters_the_world() {
        let mut harness = Harness::new();
        harness.load_control_group();
        enable_direct(&mut harness);
        harness.sequence();

        harness.add_guest();
        harness.settle();

        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(play_lines(&mut harness), ["9 play 54 3 2 2 1"]);
        let interrupts = harness.sent::<ScenePlayBattleInterruptNotify>();
        assert_eq!(interrupts[0].1.interrupt_state, 2);
        assert!(harness.events::<ScenePlayBattleSettled>().is_empty());
        let toggles = harness.events::<ScenePlayBattleToggled>();
        let enabled: Vec<bool> = toggles.iter().map(|toggle| toggle.enabled).collect();
        assert_eq!(enabled, [true, false]);
        assert_eq!((toggles[1].owner, toggles[1].play_id), (OWNER, SCENE_PLAY));
    }

    #[test]
    fn a_second_enable_is_refused_while_a_battle_runs() {
        let mut harness = Harness::new();
        enable_direct(&mut harness);
        let scene = harness.scene();

        let again = enable(&mut harness.world, scene, PLAY, BattleKind::Direct);

        assert!(matches!(again, Err(PlayError::ScenePlayBattleState(_))));
    }

    #[test]
    fn prestart_needs_a_ready_battle_then_starts_after_its_countdown_and_time_up_loses() {
        let mut harness = Harness::new();
        harness.load_control_group();
        enable_direct(&mut harness);
        let scene = harness.scene();
        let early = prestart(&mut harness.world, scene, SCENE_PLAY, param(10, 3));
        assert!(early.is_err());
        harness.advance(SINGLE_PREPARE);
        harness.sequence();

        prestart(&mut harness.world, scene, SCENE_PLAY, param(10, 3)).unwrap();
        harness.advance(Duration::from_secs(3));
        assert_eq!(state(&harness), BattleState::Start);
        harness.advance(Duration::from_secs(10));

        assert_eq!(
            play_lines(&mut harness),
            [
                "9 play 49 3 2 4 1",
                "9 play 49 3 2 5 1",
                "9 play 51 3 2 0 1"
            ]
        );
        assert_eq!(state(&harness), BattleState::None);
        let settled = harness.events::<ScenePlayBattleSettled>();
        assert_eq!((settled[0].is_win, settled[0].cost_time), (false, 10));
        let results = harness.sent::<ScenePlayBattleResultNotify>();
        assert_eq!((results[0].1.is_win, results[0].1.cost_time), (false, 10));
    }

    #[test]
    fn progress_moves_the_stage_and_reaching_the_last_threshold_wins_with_the_time_left_as_score() {
        let mut harness = Harness::new();
        started(&mut harness);
        let scene = harness.scene();
        harness.advance(Duration::from_secs(20));

        add_progress(&mut harness.world, scene, SCENE_PLAY, 150).unwrap();
        harness.settle();
        assert_eq!(
            battle(&harness.world, scene, SCENE_PLAY).unwrap().progress,
            150
        );
        add_progress(&mut harness.world, scene, SCENE_PLAY, 60).unwrap();
        harness.settle();

        assert_eq!(
            play_lines(&mut harness),
            [
                "9 play 50 0 1 2 1",
                "9 play 50 1 2 2 1",
                "9 play 51 3 2 1 1"
            ]
        );
        let settled = harness.events::<ScenePlayBattleSettled>();
        assert_eq!(
            (settled[0].is_win, settled[0].cost_time, settled[0].score),
            (true, 20, 580)
        );
        assert_eq!(settled[0].players[0].uid, OWNER);
    }

    #[test]
    fn progress_is_refused_outside_the_start_and_a_sub_floors_at_zero_in_any_state() {
        let mut harness = Harness::new();
        enable_direct(&mut harness);
        let scene = harness.scene();

        let refused = add_progress(&mut harness.world, scene, SCENE_PLAY, 10);
        sub_progress(&mut harness.world, scene, SCENE_PLAY, 10).unwrap();

        assert!(refused.is_err());
        assert_eq!(
            battle(&harness.world, scene, SCENE_PLAY).unwrap().progress,
            0
        );
        assert!(add_progress(&mut harness.world, scene, 99, 10).is_err());
    }

    #[test]
    fn uid_values_read_zero_until_set_and_reach_the_settle_then_clear_with_the_battle() {
        let mut harness = Harness::new();
        started(&mut harness);
        let scene = harness.scene();

        set_uid_value(&mut harness.world, scene, SCENE_PLAY, OWNER, "kills", 3).unwrap();
        let held = battle(&harness.world, scene, SCENE_PLAY).unwrap();
        assert_eq!(
            (
                held.uid_value(OWNER, "kills"),
                held.uid_value(OWNER, "other")
            ),
            (3, 0)
        );
        fail(&mut harness.world, scene, SCENE_PLAY).unwrap();
        harness.settle();

        let settled = harness.events::<ScenePlayBattleSettled>();
        assert_eq!(settled[0].players[0].values["kills"], 3);
        assert_eq!(
            battle(&harness.world, scene, SCENE_PLAY)
                .unwrap()
                .uid_value(OWNER, "kills"),
            0
        );
        assert!(fail(&mut harness.world, scene, SCENE_PLAY).is_err());
    }

    #[test]
    fn an_interrupt_after_the_ready_settles_the_battle_as_interrupted() {
        let mut harness = Harness::new();
        started(&mut harness);
        let scene = harness.scene();

        interrupt(&mut harness.world, scene, SCENE_PLAY).unwrap();
        harness.settle();

        assert_eq!(
            play_lines(&mut harness),
            ["9 play 54 3 2 5 1", "9 play 51 3 2 2 1"]
        );
        assert_eq!(harness.events::<ScenePlayBattleSettled>().len(), 1);
        assert!(interrupt(&mut harness.world, scene, SCENE_PLAY).is_err());
    }

    #[test]
    fn the_team_entity_gadget_must_be_in_the_pack_and_a_direct_battle_counts_for_the_listing() {
        let mut harness = Harness::new();
        enable_direct(&mut harness);
        let scene = harness.scene();

        let unknown = set_team_entity_gadget(&mut harness.world, scene, SCENE_PLAY, GadgetId(1));
        set_team_entity_gadget(&mut harness.world, scene, SCENE_PLAY, SEAL_GADGET).unwrap();

        assert!(unknown.is_err());
        assert_eq!(
            battle(&harness.world, scene, SCENE_PLAY)
                .unwrap()
                .team_entity_gadget,
            SEAL_GADGET
        );
        assert!(direct_battle_running(&harness.world, scene));
    }

    #[test]
    fn a_uid_op_reaches_the_viewers_of_the_groups_gadget_and_needs_uids() {
        let mut harness = Harness::new();
        let group = harness.load_control_group();
        enable_direct(&mut harness);
        let scene = harness.scene();
        let op = UidOp {
            config_id: SEAL_CONFIG,
            uids: vec![OWNER],
            op: 0,
            param_str: "random_buff_aster".to_owned(),
            index: 6,
            ..UidOp::default()
        };
        let empty = UidOp {
            uids: Vec::new(),
            ..op.clone()
        };

        uid_op(&mut harness.world, scene, SCENE_PLAY, group, op).unwrap();
        let refused = uid_op(&mut harness.world, scene, SCENE_PLAY, group, empty);

        assert!(refused.is_err());
        let sent = harness.sent::<ScenePlayBattleUidOpNotify>();
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(
            (sent[0].1.uid_list.clone(), sent[0].1.param_index),
            (vec![OWNER.0], 6)
        );
    }

    /// Each hook call as a sequence line.
    fn record_watchers(harness: &mut Harness) {
        fn line(world: &mut World, line: String) {
            world.resource_mut::<Sequence>().0.push(line);
        }
        let watchers = BattleWatchers {
            join: |world, uid, play_id| line(world, format!("join {} {play_id}", uid.0)),
            exit: |world, uid, play_id| line(world, format!("exit {} {play_id}", uid.0)),
        };
        harness.world.insert_resource(watchers);
    }

    fn watcher_lines(harness: &mut Harness) -> Vec<String> {
        harness
            .sequence()
            .into_iter()
            .filter(|line| line.starts_with("join") || line.starts_with("exit"))
            .collect()
    }

    /// The play's groups `uid` holds: on every avatar, and on the test avatar alone.
    fn play_groups(harness: &Harness, uid: Uid) -> (Vec<String>, Vec<String>) {
        let Some(groups) = harness.world.get::<AbilityGroups>(harness.player(uid)) else {
            return (Vec::new(), Vec::new());
        };
        let every = groups.held(GroupTarget::Avatars).iter().cloned().collect();
        let avatar = groups.held_for(AvatarId(10000001));
        let avatar = avatar.into_iter().flatten().cloned().collect();

        (every, avatar)
    }

    fn joined(harness: &Harness) -> Vec<Uid> {
        let held = battle(&harness.world, harness.scene(), SCENE_PLAY).unwrap();
        held.joined.iter().copied().collect()
    }

    #[test]
    fn the_prepare_joins_the_world_s_players_to_the_play_s_watchers_and_named_ability_groups() {
        let mut harness = Harness::new();
        harness.load_control_group();
        record_watchers(&mut harness);

        enable_direct(&mut harness);

        assert_eq!(joined(&harness), [OWNER]);
        assert_eq!(watcher_lines(&mut harness), ["join 1 2"]);
        let (every, avatar) = play_groups(&harness, OWNER);
        assert_eq!(
            (every, avatar),
            (
                vec![MP_PLAY_GROUP.to_owned()],
                vec![MP_PLAY_AVATAR_GROUP.to_owned()]
            )
        );
    }

    #[test]
    fn a_player_entering_after_the_prepare_joins_and_one_leaving_exits_with_its_uid_values() {
        let mut harness = Harness::new();
        harness.load_control_group();
        record_watchers(&mut harness);
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        prepare(&mut harness.world, scene, SCENE_PLAY);
        harness.settle();
        harness.sequence();

        harness.add_guest();
        harness.settle();
        set_uid_value(&mut harness.world, scene, SCENE_PLAY, GUEST, "kills", 3).unwrap();
        let guest = harness.player(GUEST);
        assert_eq!(joined(&harness), [OWNER, GUEST]);
        assert_eq!(play_groups(&harness, GUEST).0, [MP_PLAY_GROUP]);
        harness.leave(GUEST);

        assert_eq!(watcher_lines(&mut harness), ["join 2 2", "exit 2 2"]);
        assert_eq!(joined(&harness), [OWNER]);
        let held = battle(&harness.world, scene, SCENE_PLAY).unwrap();
        assert!(!held.uid_values.contains_key(&GUEST));
        assert!(harness.world.get_entity(guest).is_err());
    }

    #[test]
    fn a_player_entering_before_the_prepare_is_joined_by_the_prepare_alone() {
        let mut harness = Harness::new();
        harness.load_control_group();
        record_watchers(&mut harness);
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        harness.settle();

        harness.add_guest();
        harness.settle();
        assert!(joined(&harness).is_empty());
        prepare(&mut harness.world, scene, SCENE_PLAY);
        harness.settle();

        assert_eq!(joined(&harness), [OWNER, GUEST]);
        assert_eq!(watcher_lines(&mut harness), ["join 1 2", "join 2 2"]);
    }

    #[test]
    fn a_stop_outside_lua_queues_the_clear_behind_the_settle() {
        let mut harness = Harness::new();
        record_watchers(&mut harness);
        started(&mut harness);
        let scene = harness.scene();

        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Win).unwrap();
        assert_eq!(state(&harness), BattleState::Stop);
        assert_eq!(joined(&harness), [OWNER]);
        harness.settle();

        assert_eq!(harness.events::<ScenePlayBattleSettled>().len(), 1);
        assert_eq!(watcher_lines(&mut harness), ["exit 1 2"]);
        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(play_groups(&harness, OWNER), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_player_leaving_while_the_clear_is_queued_still_exits() {
        let mut harness = Harness::new();
        harness.load_control_group();
        record_watchers(&mut harness);
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        prepare(&mut harness.world, scene, SCENE_PLAY);
        harness.add_guest();
        harness.sequence();

        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        harness.leave(GUEST);

        assert_eq!(watcher_lines(&mut harness), ["exit 2 2", "exit 1 2"]);
        assert_eq!(state(&harness), BattleState::None);
    }

    #[test]
    fn a_leave_interrupts_a_direct_battle_only_while_two_players_stay() {
        const THIRD: Uid = Uid(3);
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        harness.add_guest_as(THIRD);
        enable_direct(&mut harness);
        harness.sequence();

        harness.leave(THIRD);
        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(play_lines(&mut harness), ["9 play 54 3 2 2 1"]);
    }

    #[test]
    fn a_leave_from_a_direct_battle_of_two_exits_without_an_interrupt() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        enable_direct(&mut harness);
        harness.sequence();

        harness.leave(GUEST);

        assert_eq!(state(&harness), BattleState::Prepare);
        assert_eq!(joined(&harness), [OWNER]);
        assert!(harness.sent::<ScenePlayBattleInterruptNotify>().is_empty());
    }

    /// Grants one item named for the drop, as many as the uid, so each player's line differs.
    fn record_rewards(harness: &mut Harness) {
        let rewards = BattleRewards {
            grant: |_, uid, _, drop| {
                let item = ItemCount {
                    item: open_shen_types::ItemId(drop.0),
                    count: uid.0,
                };
                Some(vec![item])
            },
        };
        harness.world.insert_resource(rewards);
    }

    fn reward_lines(harness: &mut Harness) -> Vec<(u32, Vec<(u32, u32)>)> {
        let results = harness.sent::<ScenePlayBattleResultNotify>();
        results[0]
            .1
            .settle_reward_info_list
            .iter()
            .map(|info| {
                let items = info.reward_item_list.iter();
                (
                    info.uid,
                    items.map(|item| (item.item_id, item.count)).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn direct_rewards_take_each_player_s_world_level_column_and_skip_one_past_the_columns() {
        let data = entry(&Harness::new().world, SCENE_PLAY_ENTRY).unwrap();
        let levels = [(OWNER, 0), (GUEST, 2), (Uid(3), 9)];

        let rewards = direct_rewards(&data, &levels);

        assert_eq!(
            rewards,
            [
                (OWNER, DropId(SCENE_PLAY_DROPS[0])),
                (GUEST, DropId(SCENE_PLAY_DROPS[2]))
            ]
        );
        let in_gadget = MpPlayGroupRow {
            is_direct_to_bag: false,
            ..data
        };
        assert!(direct_rewards(&in_gadget, &levels).is_empty());
    }

    #[test]
    fn a_win_grants_each_world_player_its_own_column_into_the_result_and_a_loss_grants_nothing() {
        let mut harness = Harness::new();
        harness.load_control_group();
        record_rewards(&mut harness);
        let guest = harness.add_guest();
        harness.world.entity_mut(guest).insert(WorldLevel(1));
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        prepare(&mut harness.world, scene, SCENE_PLAY);

        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Win).unwrap();
        harness.settle();

        assert_eq!(
            reward_lines(&mut harness),
            [
                (OWNER.0, vec![(SCENE_PLAY_DROPS[0], OWNER.0)]),
                (GUEST.0, vec![(SCENE_PLAY_DROPS[1], GUEST.0)])
            ]
        );
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        assert!(reward_lines(&mut harness).is_empty());
    }

    /// A matched battle prepared by hand, readied and prestarted with the seal as its team gadget.
    fn prestarted_match(harness: &mut Harness) {
        harness.load_control_group();
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        prepare(&mut harness.world, scene, SCENE_PLAY);
        set_team_entity_gadget(&mut harness.world, scene, SCENE_PLAY, SEAL_GADGET).unwrap();
        harness.advance(Duration::from_secs(20));
        prestart(&mut harness.world, scene, SCENE_PLAY, param(60, 3)).unwrap();
    }

    /// Non-empty team entity syncs and their recipients; each entry burst sends an empty one too.
    fn team_syncs(harness: &mut Harness) -> Vec<(Recipient, Vec<(u32, u32)>)> {
        let syncs = harness.sent::<SyncScenePlayTeamEntityNotify>().into_iter();
        let lines = syncs.map(|(to, notify)| {
            let infos = notify.entity_info_list.iter();
            let line: Vec<(u32, u32)> = infos
                .map(|info| (info.player_uid, info.gadget_config_id))
                .collect();
            (to, line)
        });
        lines.filter(|(_, line)| !line.is_empty()).collect()
    }

    fn team_lines(harness: &mut Harness) -> Vec<Vec<(u32, u32)>> {
        let syncs = team_syncs(harness).into_iter();
        syncs.map(|(_, line)| line).collect()
    }

    /// Each `DelScenePlayTeamEntityNotify`'s scene id and entity ids.
    fn deleted_ids(harness: &mut Harness) -> Vec<(u32, Vec<u32>)> {
        let deleted = harness.sent::<DelScenePlayTeamEntityNotify>().into_iter();
        deleted
            .map(|(_, notify)| (notify.scene_id, notify.del_entity_id_list))
            .collect()
    }

    fn team_entity_of(harness: &Harness, uid: Uid) -> (Entity, u32) {
        let held = battle(&harness.world, harness.scene(), SCENE_PLAY).unwrap();
        let entity = held.team_entities[&uid];
        let id = harness.world.get::<InScene>(entity).unwrap().id.raw();
        (entity, id)
    }

    #[test]
    fn a_prestart_gives_each_scene_player_a_play_team_entity_that_the_clear_deletes() {
        let mut harness = Harness::new();
        harness.add_guest();
        prestarted_match(&mut harness);
        let scene = harness.scene();

        assert_eq!(
            team_lines(&mut harness),
            [vec![(OWNER.0, SEAL_GADGET.0), (GUEST.0, SEAL_GADGET.0)]]
        );
        let (owner_entity, owner_id) = team_entity_of(&harness, OWNER);
        let (guest_entity, guest_id) = team_entity_of(&harness, GUEST);
        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        harness.settle();

        let big_world = BIG_WORLD.0;
        assert_eq!(
            deleted_ids(&mut harness),
            [(big_world, vec![owner_id]), (big_world, vec![guest_id])]
        );
        assert!(harness.world.get::<PlayTeamEntity>(owner_entity).is_none());
        assert!(harness.world.get::<PlayTeamEntity>(guest_entity).is_none());
        let held = battle(&harness.world, scene, SCENE_PLAY).unwrap();
        assert!(held.team_entities.is_empty());
    }

    #[test]
    fn a_player_entering_after_the_prestart_gets_its_own_play_team_entity() {
        let mut harness = Harness::new();
        prestarted_match(&mut harness);
        team_lines(&mut harness);

        harness.add_guest();
        harness.settle();

        let scene = harness.scene();
        let both = vec![(OWNER.0, SEAL_GADGET.0), (GUEST.0, SEAL_GADGET.0)];
        let syncs = team_syncs(&mut harness);
        let created = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(
            syncs.first(),
            Some(&(created, vec![(GUEST.0, SEAL_GADGET.0)]))
        );
        let burst = Recipient::Players(vec![OWNER, GUEST]);
        assert_eq!(
            syncs.last(),
            Some(&(burst, both)),
            "the guest's entry burst lists both to every scene player"
        );
    }

    #[test]
    fn a_domain_trip_mid_battle_keeps_the_play_team_entity_and_deletes_nothing() {
        let mut harness = Harness::new();
        harness.add_guest();
        prestarted_match(&mut harness);
        let scene = harness.scene();
        let (guest_entity, _) = team_entity_of(&harness, GUEST);
        harness.drain();

        harness.transfer(GUEST, OTHER_SCENE);
        harness.transfer(GUEST, BIG_WORLD);

        assert!(deleted_ids(&mut harness).is_empty());
        let at = harness
            .world
            .get::<InScene>(guest_entity)
            .map(|at| at.scene);
        assert_eq!(at, Some(scene));
        let both = vec![(OWNER.0, SEAL_GADGET.0), (GUEST.0, SEAL_GADGET.0)];
        assert_eq!(team_lines(&mut harness).last(), Some(&both));
    }

    #[test]
    fn a_world_leave_deletes_the_leaver_s_play_team_entity_and_the_clear_the_rest() {
        let mut harness = Harness::new();
        harness.add_guest();
        prestarted_match(&mut harness);
        let scene = harness.scene();
        let (owner_entity, owner_id) = team_entity_of(&harness, OWNER);
        let (guest_entity, guest_id) = team_entity_of(&harness, GUEST);
        harness.drain();

        harness.leave(GUEST);

        let big_world = BIG_WORLD.0;
        assert_eq!(deleted_ids(&mut harness), [(big_world, vec![guest_id])]);
        assert!(harness.world.get::<PlayTeamEntity>(guest_entity).is_none());
        assert!(harness.world.get::<PlayTeamEntity>(owner_entity).is_some());
        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        harness.settle();
        assert_eq!(deleted_ids(&mut harness), [(big_world, vec![owner_id])]);
    }

    #[test]
    fn a_prestart_without_a_team_gadget_creates_no_play_team_entity() {
        let mut harness = Harness::new();
        started(&mut harness);

        assert!(team_lines(&mut harness).is_empty());
    }

    #[test]
    fn born_movers_are_everyone_when_forced_else_those_eighty_metres_out_or_away() {
        let players = [(OWNER, Some(10.0)), (GUEST, Some(80.0)), (Uid(3), None)];

        assert_eq!(born_movers(true, &players), [OWNER, GUEST, Uid(3)]);
        assert_eq!(born_movers(false, &players), [GUEST, Uid(3)]);
    }

    const MOVING: ScenePlayRef = ScenePlayRef {
        play_id: MOVING_PLAY,
        play_type: 3,
        entry_id: MOVING_PLAY,
    };

    /// Where `uid`'s transfer in progress lands it, and why.
    fn landing(harness: &Harness, uid: Uid) -> Option<(Vec3, TransferReason)> {
        let entering = harness.entering(uid)?;
        Some((entering.dest.pos, entering.reason))
    }

    #[test]
    fn a_single_player_enable_turns_the_world_to_co_op_and_moves_the_owner_to_the_born_point() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.drain();
        let scene = harness.scene();

        enable(&mut harness.world, scene, MOVING, BattleKind::Match).unwrap();

        let mode = harness.world.resource::<WorldState>().mode;
        assert_eq!(mode, WorldMode::Multi);
        let notified = harness.sent::<WorldDataNotify>();
        assert_eq!(notified.len(), 1);
        assert_eq!(notified[0].0, Recipient::World { except: None });
        let born = BORN_POINTS[0];
        assert_eq!(
            landing(&harness, OWNER),
            Some((born, TransferReason::MpPlay))
        );
    }

    #[test]
    fn a_forced_born_move_skips_a_disconnected_player() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let guest = harness.add_guest();
        harness.world.entity_mut(guest).insert(Disconnected);
        set_mode(&mut harness.world, WorldMode::Single);
        let scene = harness.scene();

        enable(&mut harness.world, scene, MOVING, BattleKind::Match).unwrap();

        assert!(landing(&harness, OWNER).is_some());
        assert_eq!(landing(&harness, GUEST), None);
    }

    #[test]
    fn an_owner_in_a_domain_at_the_interrupt_leaves_it_for_the_safe_point() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();
        enable(&mut harness.world, scene, MOVING, BattleKind::Match).unwrap();
        harness.transfer(OWNER, OTHER_SCENE);
        let owner = harness.player(OWNER);
        let domain = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        harness
            .world
            .entity_mut(domain)
            .insert(DungeonScene::new(def, OWNER, None));
        let entrance = Vec3::new(9.0, 9.0, 9.0);
        let back = ReturnPoint {
            scene_id: BIG_WORLD,
            pos: entrance,
            rot: Vec3::ZERO,
        };
        let saved = SavedPresence {
            prev_scene: Some(BIG_WORLD),
            prev_pos: entrance,
            ..SavedPresence::default()
        };
        harness.world.entity_mut(owner).insert((back, saved));

        interrupt(&mut harness.world, scene, MOVING_PLAY).unwrap();
        let here = harness.world.get::<PlayerLocation>(owner).map(|at| at.pos);
        quit(&mut harness.world, owner, QuitReason::Client).unwrap();

        assert_ne!(here, Some(REVIVE_POS));
        assert_eq!(
            landing(&harness, OWNER),
            Some((REVIVE_POS, TransferReason::DungeonQuit))
        );
        let saved = harness.world.get::<SavedPresence>(owner).unwrap();
        assert_eq!((saved.prev_pos, saved.prev_rot), (REVIVE_POS, REVIVE_ROT));
    }

    fn reborn(harness: &Harness) -> Option<NearestReborn> {
        harness.world.get::<NearestReborn>(harness.scene()).cloned()
    }

    fn entry_reborn() -> Option<NearestReborn> {
        let point = (BORN_POINTS[1], Vec3::new(0.0, 90.0, 0.0));
        Some(NearestReborn(vec![point]))
    }

    #[test]
    fn a_battle_s_reborn_point_holds_from_the_prepare_until_the_stop() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        enable(&mut harness.world, scene, PLAY, BattleKind::Match).unwrap();
        assert_eq!(reborn(&harness), None);

        harness.add_guest();
        harness.advance(COUNT_PERIOD);
        assert_eq!(state(&harness), BattleState::Prepare);
        assert_eq!(reborn(&harness), entry_reborn());

        stop(&mut harness.world, scene, SCENE_PLAY, BattleEnd::Lose).unwrap();
        assert_eq!(reborn(&harness), None);
    }

    #[test]
    fn an_interrupt_in_the_prepare_takes_the_reborn_point_with_the_clear() {
        let mut harness = Harness::new();
        harness.load_control_group();
        enable_direct(&mut harness);
        assert_eq!(reborn(&harness), entry_reborn());

        harness.add_guest();
        harness.settle();

        assert_eq!(state(&harness), BattleState::None);
        assert_eq!(reborn(&harness), None);
    }
}
