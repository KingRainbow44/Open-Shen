//! Official `SceneMultistagePlayComp` and `SceneMultistagePlay`: plays keyed by group and index.

pub mod char_amusement;
pub mod chess;
pub mod chess_card;
pub mod chess_effect;
pub mod fleur_fair;
pub mod foundation;
pub mod hide_and_seek;
pub mod irodori_chess;
pub mod mechanicus;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    MultistagePlayEndNotify, MultistagePlayFinishStageReq, MultistagePlayFinishStageRsp,
    MultistagePlayInfo, MultistagePlayInfoNotify, MultistagePlayStageEndNotify,
};
use open_shen_resources::MultistageRow;
use open_shen_types::{GroupId, Retcode, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise, raise_now};
use open_shen_world_group::find_group;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::players_in_scene;
use tracing::warn;

use self::hide_and_seek::InfoShape;
use crate::error::PlayError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultistageKind {
    Mechanicus,
    FleurFair,
    Chess,
    CharAmusement,
    IrodoriChess,
    /// Never from Lua: only `hide_and_seek::start` makes one.
    HideAndSeek,
}

impl MultistageKind {
    /// Official `createPlay`'s Lua path also builds type 4, not here.
    pub const fn from_lua_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Mechanicus),
            2 => Some(Self::FleurFair),
            5 => Some(Self::Chess),
            6 => Some(Self::IrodoriChess),
            7 => Some(Self::CharAmusement),
            _ => None,
        }
    }

    /// Official `MultistagePlayType_Name`, the key of `MultistageExcelConfigData`.
    pub const fn type_name(self) -> &'static str {
        match self {
            Self::Mechanicus => "MULTISTAGE_PLAY_TYPE_MECHANICUS",
            Self::FleurFair => "MULTISTAGE_PLAY_TYPE_FLEUR_FAIR",
            Self::HideAndSeek => "MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK",
            Self::Chess => "MULTISTAGE_PLAY_TYPE_CHESS",
            Self::IrodoriChess => "MULTISTAGE_PLAY_TYPE_IRODORI_CHESS",
            Self::CharAmusement => "MULTISTAGE_PLAY_TYPE_CHAR_AMUSEMENT",
        }
    }

    pub const fn code(self) -> u32 {
        match self {
            Self::Mechanicus => 1,
            Self::FleurFair => 2,
            Self::Chess => 5,
            Self::IrodoriChess => 6,
            Self::CharAmusement => 7,
            Self::HideAndSeek => 3,
        }
    }
}

/// On the scene, keyed by group and play index.
#[derive(Component, Clone, Debug, Default)]
pub struct SceneMultistagePlays(pub BTreeMap<(GroupId, u32), Entity>);

#[derive(Component, Clone, Debug)]
pub struct MultistagePlay {
    pub group: GroupId,
    pub play_index: u32,
    pub kind: MultistageKind,
    pub scene: Entity,
    pub players: BTreeSet<Uid>,
    pub stage_type: u32,
    pub stage_name: String,
    /// The scene clock's seconds at the stage start.
    pub begin_s: u32,
    /// Official keeps the last timed stage's duration while a later stage has none.
    pub duration_s: u32,
    stage_ended: bool,
    uid_values: BTreeMap<Uid, BTreeMap<String, i32>>,
    timer: Option<TimerId>,
}

/// On a group a play was keyed under; its despawn is official `onGroupRemove`.
#[derive(Component, Clone, Copy)]
#[component(on_despawn = queue_group_removed)]
struct PlayGroup {
    scene: Entity,
    group: GroupId,
}

/// Official `initPlay`: refused for no uid, a taken key, a type not built or the kind's refusal.
pub fn init(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    play_index: u32,
    kind_code: u32,
    players: BTreeSet<Uid>,
    params: &BTreeMap<String, u32>,
) -> Result<Entity, PlayError> {
    let lists = BTreeMap::new();
    init_with_lists(
        world, scene, group, play_index, kind_code, players, params, &lists,
    )
}

/// `init` with the param table's number lists by key, which only chess reads.
// The Lua param table, split into numbers and number lists.
#[allow(clippy::too_many_arguments)]
pub fn init_with_lists(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    play_index: u32,
    kind_code: u32,
    players: BTreeSet<Uid>,
    params: &BTreeMap<String, u32>,
    lists: &BTreeMap<String, Vec<u32>>,
) -> Result<Entity, PlayError> {
    claim_key(world, scene, group, play_index, &players)?;
    let kind = MultistageKind::from_lua_code(kind_code);
    let kind = kind.ok_or(PlayError::MultistageKind(kind_code))?;
    let mechanicus = match kind {
        MultistageKind::Mechanicus => Some(mechanicus::new(world, scene, &players, params)?),
        _ => None,
    };
    let chess = match kind {
        MultistageKind::Chess => {
            let ban_card_tags = lists
                .get(chess::BAN_CARD_TAGS)
                .map(|tags| tags.iter().copied().collect())
                .unwrap_or_default();
            Some(chess::new(world, scene, &players, params, &ban_card_tags)?)
        }
        _ => None,
    };
    let irodori = match kind {
        MultistageKind::IrodoriChess => Some(irodori_chess::new(world, scene)?),
        _ => None,
    };
    let fleur_fair = match kind {
        MultistageKind::FleurFair => Some(fleur_fair::new(world, scene, &players)?),
        _ => None,
    };

    let play = spawn(world, scene, group, play_index, kind, players);
    if let Some(held) = mechanicus {
        world.entity_mut(play).insert(held);
    }
    if let Some(held) = chess {
        world.entity_mut(play).insert(held);
        chess::on_init(world, play);
    }
    if let Some(held) = irodori {
        world.entity_mut(play).insert(held);
    }
    if let Some(held) = fleur_fair {
        world.entity_mut(play).insert(held);
    }
    if kind == MultistageKind::CharAmusement {
        char_amusement::init(world, play);
    }

    Ok(play)
}

fn claim_key(
    world: &World,
    scene: Entity,
    group: GroupId,
    play_index: u32,
    players: &BTreeSet<Uid>,
) -> Result<(), PlayError> {
    if players.is_empty() {
        return Err(PlayError::NoMultistagePlayers);
    }
    if find(world, scene, group, play_index).is_some() {
        return Err(PlayError::MultistageExists { group, play_index });
    }
    Ok(())
}

fn spawn(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    play_index: u32,
    kind: MultistageKind,
    players: BTreeSet<Uid>,
) -> Entity {
    let play = world
        .spawn(MultistagePlay {
            group,
            play_index,
            kind,
            scene,
            players,
            stage_type: 0,
            stage_name: String::new(),
            begin_s: 0,
            duration_s: 0,
            stage_ended: false,
            uid_values: BTreeMap::new(),
            timer: None,
        })
        .id();
    world
        .entity_mut(scene)
        .entry::<SceneMultistagePlays>()
        .or_default()
        .into_mut()
        .0
        .insert((group, play_index), play);
    if let Some(group_entity) = find_group(world, scene, group) {
        world
            .entity_mut(group_entity)
            .insert(PlayGroup { scene, group });
    }
    play
}

pub fn find(world: &World, scene: Entity, group: GroupId, play_index: u32) -> Option<Entity> {
    let plays = world.get::<SceneMultistagePlays>(scene)?;
    plays.0.get(&(group, play_index)).copied()
}

/// Official `Group::isCanUnloadByMultistage`, negated: a live play keyed under the group holds it.
pub(crate) fn holds_group(world: &World, group: Entity) -> bool {
    let Some(&PlayGroup { scene, group: id }) = world.get::<PlayGroup>(group) else {
        return false;
    };
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return false;
    };
    let keyed = plays.0.range((id, 0)..=(id, u32::MAX));
    let mut kinds = keyed.filter_map(|(_, &play)| held_kind(world, play));
    let data = world.resource::<GameData>().0.clone();

    kinds.any(|kind| kind_holds(&data.dungeon().multistages, kind))
}

/// Official `isPlayCanUnloadMainGroup`, negated; a type without a row holds.
fn kind_holds(rows: &[MultistageRow], kind: MultistageKind) -> bool {
    let row = rows.iter().find(|row| row.play_type == kind.type_name());
    !row.is_some_and(|row| row.is_main_group_can_unload)
}

fn queue_group_removed(mut world: DeferredWorld, context: HookContext) {
    let Some(&PlayGroup { scene, group }) = world.get::<PlayGroup>(context.entity) else {
        return;
    };
    world
        .commands()
        .queue(move |world: &mut World| on_group_removed(world, scene, group));
}

/// Official `onGroupRemove`: the group's plays go with no end and nothing sent.
fn on_group_removed(world: &mut World, scene: Entity, group: GroupId) {
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return;
    };
    let removed: Vec<Entity> = plays
        .0
        .range((group, 0)..=(group, u32::MAX))
        .map(|(_, play)| *play)
        .collect();

    for play in removed {
        drop_play(world, play);
    }
}

/// A play kept on its scene at its end; the settle takes it, as a restart in place keeps the scene.
pub(super) fn take_ended<T: Component>(world: &mut World, scene: Entity) -> Option<T> {
    world.get_entity_mut(scene).ok()?.take::<T>()
}

/// Unkeyed and despawned, its timer cancelled, no notify; hide and seek tells its owner.
pub(super) fn drop_play(world: &mut World, play: Entity) {
    if held_kind(world, play) == Some(MultistageKind::HideAndSeek) {
        hide_and_seek::on_drop(world, play);
    }
    let Some(mut held) = world.get_mut::<MultistagePlay>(play) else {
        return;
    };
    let (scene, key, timer) = (held.scene, (held.group, held.play_index), held.timer.take());
    if let Some(timer) = timer {
        cancel(world, timer);
    }
    if let Some(mut plays) = world.get_mut::<SceneMultistagePlays>(scene) {
        plays.0.remove(&key);
    }
    world.despawn(play);
}

/// Official `startStage`; `params` are the Lua table's whole number values by key.
pub fn start_stage(
    world: &mut World,
    play: Entity,
    duration_s: u32,
    stage_type: u32,
    name: &str,
    params: &BTreeMap<String, u32>,
) -> Result<(), PlayError> {
    let mut held = world
        .get_mut::<MultistagePlay>(play)
        .ok_or(PlayError::MultistageRefused("no play"))?;
    // Official sets these before the kind's init, so a refused stage keeps them.
    held.stage_type = stage_type;
    held.stage_name = name.to_owned();
    let (kind, scene, old_timer) = (held.kind, held.scene, held.timer);
    let mut duration_s = duration_s;
    match kind {
        MultistageKind::Mechanicus | MultistageKind::Chess => {}
        MultistageKind::IrodoriChess => irodori_chess::init_stage(stage_type)?,
        MultistageKind::FleurFair => fleur_fair::init_stage(world, play, stage_type, params)?,
        MultistageKind::CharAmusement => {
            char_amusement::init_stage(world, play, stage_type, params)?;
        }
        MultistageKind::HideAndSeek => hide_and_seek::init_stage(world, play, &mut duration_s)?,
    }
    let timer = if duration_s == 0 {
        old_timer
    } else {
        if let Some(old) = old_timer {
            cancel(world, old);
        }
        schedule_stage_timer(world, play, scene, duration_s)
    };
    let begin_s = crate::gallery::scene_s(world, scene);
    let mut held = world
        .get_mut::<MultistagePlay>(play)
        .expect("checked above");
    if timer.is_some() && duration_s != 0 {
        held.duration_s = duration_s;
    }
    held.timer = timer;
    held.stage_ended = false;
    held.begin_s = begin_s;
    match kind {
        MultistageKind::Mechanicus => mechanicus::on_stage_start(world, play),
        MultistageKind::Chess | MultistageKind::IrodoriChess => {}
        MultistageKind::FleurFair => fleur_fair::on_stage_start(world, play),
        MultistageKind::CharAmusement => char_amusement::on_stage_start(world, play),
        MultistageKind::HideAndSeek => hide_and_seek::on_stage_start(world, play),
    }
    notify_stage(world, play);
    if let Some(stage) = StageEvent::of(world, play) {
        stage.raise(world, EventType::SceneMultistagePlayStageStart, None);
    }
    Ok(())
}

fn schedule_stage_timer(
    world: &mut World,
    play: Entity,
    scene: Entity,
    secs: u32,
) -> Option<TimerId> {
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: Duration::from_secs(secs.into()),
        repeat: Repeat::Once,
        owner: play,
        callback: on_stage_timer,
        payload: play.to_bits(),
    };
    schedule(world, spec)
        .inspect_err(|error| warn!("multistage timer not scheduled, it never fires: {error}"))
        .ok()
}

/// Official `rewriteStageTime`: the stage timer now fires `secs` from now.
fn rewrite_stage_time(world: &mut World, play: Entity, secs: u32) {
    let Some(mut held) = world.get_mut::<MultistagePlay>(play) else {
        return;
    };
    let (scene, old_timer) = (held.scene, held.timer.take());
    if let Some(old) = old_timer {
        cancel(world, old);
    }

    let timer = schedule_stage_timer(world, play, scene, secs);
    if let Some(mut held) = world.get_mut::<MultistagePlay>(play) {
        held.timer = timer;
    }
}

/// Official `onStageEndByTimer`: a success, but a fleur fair boss stage running out fails.
fn on_stage_timer(world: &mut World, fired: Fired) {
    let play = Entity::from_bits(fired.payload);
    if let Some(mut held) = world.get_mut::<MultistagePlay>(play) {
        held.timer = None;
        let boss = held.kind == MultistageKind::FleurFair && held.stage_type == fleur_fair::BOSS;
        end_stage(world, play, !boss);
    }
}

/// Official `endStage`: nothing once the stage ended.
pub fn end_stage(world: &mut World, play: Entity, success: bool) {
    let Some(mut held) = world.get_mut::<MultistagePlay>(play) else {
        return;
    };
    if held.stage_ended {
        return;
    }
    held.stage_ended = true;
    let (kind, scene, group, play_index) = (held.kind, held.scene, held.group, held.play_index);
    if let Some(timer) = held.timer.take() {
        cancel(world, timer);
    }
    let before = StageEvent::of(world, play);
    match kind {
        MultistageKind::Mechanicus => mechanicus::on_stage_end(world, play),
        MultistageKind::Chess => chess::on_stage_end(world, play),
        MultistageKind::IrodoriChess => {}
        MultistageKind::FleurFair => fleur_fair::on_stage_end(world, play),
        MultistageKind::CharAmusement => char_amusement::on_stage_end(world, play),
        MultistageKind::HideAndSeek => hide_and_seek::on_stage_end(world, play, success),
    }
    let notify = MultistagePlayStageEndNotify {
        play_index,
        group_id: group.0,
        ..MultistagePlayStageEndNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
    // A kind's end may move to its next stage or end the play; official raises after either.
    if let Some(stage) = StageEvent::of(world, play).or(before) {
        stage.raise(world, EventType::SceneMultistagePlayStageEnd, Some(success));
    }
}

/// Official `endPlay`: the stage ends, then the play is gone.
pub fn end(world: &mut World, play: Entity, success: bool) {
    end_stage(world, play, success);
    let Some(held) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (kind, scene, group, play_index) = (held.kind, held.scene, held.group, held.play_index);
    match kind {
        MultistageKind::Mechanicus => {
            mechanicus::keep_for_settle(world, play, scene);
            mechanicus::on_end(world, scene, group, play_index, success);
        }
        MultistageKind::IrodoriChess => {
            irodori_chess::on_end(world, play, scene);
            mechanicus::on_end(world, scene, group, play_index, success);
        }
        MultistageKind::Chess => {
            chess::on_end(world, play, scene);
            mechanicus::on_end(world, scene, group, play_index, success);
        }
        MultistageKind::FleurFair => fleur_fair::on_end(world, play, success),
        MultistageKind::CharAmusement => char_amusement::on_end(world, play, success),
        MultistageKind::HideAndSeek => hide_and_seek::on_end(world, play),
    }
    let notify = MultistagePlayEndNotify {
        play_index,
        group_id: group.0,
        ..MultistagePlayEndNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
    if let Some(mut plays) = world.get_mut::<SceneMultistagePlays>(scene) {
        plays.0.remove(&(group, play_index));
    }
    world.despawn(play);
}

/// Official `onMultistagePlayFinishStageReq`: the play's group decides, the stage keeps running.
pub(crate) fn on_finish_stage_req(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MultistagePlayFinishStageReq,
) -> MultistagePlayFinishStageRsp {
    let group = GroupId(req.group_id);
    let retcode = match request_stage_end(world, ctx, group, req.play_index) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    MultistagePlayFinishStageRsp {
        retcode: retcode.0,
        group_id: req.group_id,
        play_index: req.play_index,
        ..MultistagePlayFinishStageRsp::default()
    }
}

/// Official `SceneMultistagePlay::onFinishStageReq`: the raw stage type, handled before the answer.
fn request_stage_end(
    world: &mut World,
    ctx: &HandlerCtx,
    group: GroupId,
    play_index: u32,
) -> Result<(), Retcode> {
    let scene = world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::MULTISTAGE_PLAY_PLAYER_NOT_IN_SCENE)?
        .scene;
    let play = find(world, scene, group, play_index).ok_or(Retcode::MULTISTAGE_PLAY_NOT_FOUND)?;
    let held = world
        .get::<MultistagePlay>(play)
        .ok_or(Retcode::MULTISTAGE_PLAY_NOT_FOUND)?;
    let evt = ScriptEvent {
        param1: play_index.into(),
        param2: held.stage_type.into(),
        uid: Some(ctx.uid),
        source_name: held.stage_name.clone(),
        ..ScriptEvent::default()
    };
    let group = find_group(world, scene, group).ok_or(Retcode::FAIL)?;

    let kind = EventType::SceneMultistagePlayEndStageReq;
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));

    Ok(())
}

fn held_kind(world: &World, play: Entity) -> Option<MultistageKind> {
    world.get::<MultistagePlay>(play).map(|held| held.kind)
}

/// Official `setPlayValue`: only a key a kind registered a setter for.
pub fn set_value(world: &mut World, play: Entity, key: &str, value: u32) -> Result<(), PlayError> {
    match held_kind(world, play) {
        Some(MultistageKind::Mechanicus) => mechanicus::set_value(world, play, key, value),
        Some(MultistageKind::Chess) => chess::set_value(world, play, key, value),
        Some(MultistageKind::IrodoriChess) => irodori_chess::set_value(world, play, key, value),
        Some(_) => Err(PlayError::NoPlayValueSetter(key.to_owned())),
        None => Err(PlayError::MultistageRefused("no play")),
    }
}

/// Official `setPlayValues`: every key is looked up first, so one without a setter sets none.
pub fn set_values(
    world: &mut World,
    play: Entity,
    values: &BTreeMap<String, u32>,
) -> Result<(), PlayError> {
    let kind = held_kind(world, play).ok_or(PlayError::MultistageRefused("no play"))?;
    let keys: &[&str] = match kind {
        MultistageKind::Mechanicus => &mechanicus::VALUE_KEYS,
        MultistageKind::Chess => &chess::VALUE_KEYS,
        MultistageKind::IrodoriChess => &irodori_chess::VALUE_KEYS,
        MultistageKind::FleurFair | MultistageKind::CharAmusement | MultistageKind::HideAndSeek => {
            &[]
        }
    };
    let has_setter = |key: &str| keys.contains(&key);
    if let Some(key) = values.keys().find(|key| !has_setter(key)) {
        return Err(PlayError::NoPlayValueSetter(key.clone()));
    }

    for (key, value) in values {
        set_value(world, play, key, *value)?;
    }

    Ok(())
}

pub fn set_uid_value(world: &mut World, play: Entity, uid: Uid, key: &str, value: i32) {
    if let Some(mut held) = world.get_mut::<MultistagePlay>(play) {
        let values = held.uid_values.entry(uid).or_default();
        values.insert(key.to_owned(), value);
    }
}

/// 0 for a uid or key never set.
pub fn uid_value(world: &World, play: Entity, uid: Uid, key: &str) -> i32 {
    world
        .get::<MultistagePlay>(play)
        .and_then(|held| held.uid_values.get(&uid)?.get(key).copied())
        .unwrap_or(0)
}

/// Refused unless the uid's key was set before.
pub fn add_uid_value(
    world: &mut World,
    play: Entity,
    uid: Uid,
    key: &str,
    delta: i32,
) -> Result<(), PlayError> {
    let mut held = world
        .get_mut::<MultistagePlay>(play)
        .ok_or(PlayError::MultistageRefused("no play"))?;
    let value = held
        .uid_values
        .get_mut(&uid)
        .and_then(|values| values.get_mut(key))
        .ok_or(PlayError::MultistageRefused("uid value never set"))?;
    *value = value.wrapping_add(delta);
    Ok(())
}

/// Official `toClient`; only hide and seek reads `shape`.
fn info(world: &World, play: Entity, shape: InfoShape) -> Option<MultistagePlayInfo> {
    let held = world.get::<MultistagePlay>(play)?;
    let mut info = MultistagePlayInfo {
        play_index: held.play_index,
        group_id: held.group.0,
        stage_type: held.stage_type,
        begin_time: held.begin_s,
        duration: held.duration_s,
        play_type: held.kind.code(),
        ..MultistagePlayInfo::default()
    };
    match held.kind {
        MultistageKind::Mechanicus => mechanicus::fill(world, play, &mut info),
        MultistageKind::Chess => chess::fill(world, play, &mut info),
        MultistageKind::IrodoriChess => irodori_chess::fill(world, play, &mut info),
        MultistageKind::FleurFair => fleur_fair::fill(world, play, &mut info),
        MultistageKind::CharAmusement => char_amusement::fill(world, play, &mut info),
        MultistageKind::HideAndSeek => hide_and_seek::fill(world, play, &mut info, shape),
    }
    Some(info)
}

/// The scene's info; hide and seek's goes to each player in the shape its client reads.
fn notify_stage(world: &mut World, play: Entity) {
    let Some(held) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (scene, kind) = (held.scene, held.kind);
    if kind == MultistageKind::HideAndSeek {
        for uid in players_in_scene(world, scene) {
            notify_player(world, play, uid);
        }
        return;
    }

    if let Some(info) = info(world, play, InfoShape::V4) {
        let notify = MultistagePlayInfoNotify {
            info: Some(info),
            ..MultistagePlayInfoNotify::default()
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
}

fn notify_player(world: &mut World, play: Entity, uid: Uid) {
    let shape = InfoShape::of(world, uid);
    if let Some(info) = info(world, play, shape) {
        let notify = MultistagePlayInfoNotify {
            info: Some(info),
            ..MultistagePlayInfoNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// A stage event's fields, copied so an end that removes the play can still raise it.
struct StageEvent {
    scene: Entity,
    group: GroupId,
    play_index: u32,
    /// Official's virtual `getStageType`: hide and seek answers its own stage.
    stage_type: u32,
    stage_name: String,
}

impl StageEvent {
    fn of(world: &World, play: Entity) -> Option<Self> {
        let held = world.get::<MultistagePlay>(play)?;
        let stage_type = match held.kind {
            MultistageKind::Mechanicus
            | MultistageKind::FleurFair
            | MultistageKind::Chess
            | MultistageKind::IrodoriChess
            | MultistageKind::CharAmusement => held.stage_type,
            MultistageKind::HideAndSeek => hide_and_seek::stage_code(world, play)?,
        };
        Some(Self {
            scene: held.scene,
            group: held.group,
            play_index: held.play_index,
            stage_type,
            stage_name: held.stage_name.clone(),
        })
    }

    /// `param1` the play index, `param2` the stage type, `param3` the success of an end.
    fn raise(self, world: &mut World, kind: EventType, success: Option<bool>) {
        let Some(group) = find_group(world, self.scene, self.group) else {
            return;
        };
        let evt = ScriptEvent {
            param1: self.play_index.into(),
            param2: self.stage_type.into(),
            param3: success.map_or(0, i64::from),
            source_name: self.stage_name,
            ..ScriptEvent::default()
        };
        raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
    }
}

/// 039's `despawning` hook: the scene takes its plays along with no events.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    let Some(plays) = world.get::<SceneMultistagePlays>(scene).cloned() else {
        return;
    };
    for play in plays.0.into_values() {
        let timer = world
            .get_mut::<MultistagePlay>(play)
            .and_then(|mut held| held.timer.take());
        if let Some(timer) = timer {
            cancel(world, timer);
        }
        world.despawn(play);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::load::{UnloadReason, unload_group};

    use super::*;
    use crate::testing::*;

    fn play(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let players = BTreeSet::from([OWNER]);
        init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            7,
            players,
            &BTreeMap::new(),
        )
        .unwrap()
    }

    #[test]
    fn a_live_play_holds_its_group_until_it_is_dropped() {
        let mut harness = Harness::new();
        let held = play(&mut harness);
        let group = harness.load_control_group();
        let other = harness.world.spawn_empty().id();

        let while_live = holds_group(&harness.world, group);
        drop_play(&mut harness.world, held);

        assert!(while_live);
        assert!(!holds_group(&harness.world, group));
        assert!(!holds_group(&harness.world, other));
    }

    #[test]
    fn only_a_row_that_lets_the_main_group_unload_releases_its_type() {
        let row = |play_type: &str, is_main_group_can_unload| MultistageRow {
            play_type: play_type.to_owned(),
            is_main_group_can_unload,
        };
        let rows = [
            row("MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK", false),
            row("MULTISTAGE_PLAY_TYPE_CHESS", true),
        ];

        assert!(kind_holds(&rows, MultistageKind::HideAndSeek));
        assert!(!kind_holds(&rows, MultistageKind::Chess));
        assert!(kind_holds(&rows, MultistageKind::Mechanicus));
    }

    #[test]
    fn init_refuses_no_uid_a_taken_key_and_a_type_not_built() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        let world = &mut harness.world;

        let owner = || BTreeSet::from([OWNER]);
        let params = BTreeMap::new();

        let none = init(world, scene, CONTROL_GROUP, 1, 7, BTreeSet::new(), &params);
        let unbuilt = init(world, scene, CONTROL_GROUP, 1, 4, owner(), &params);
        let made = init(world, scene, CONTROL_GROUP, 1, 7, owner(), &params).unwrap();
        let again = init(world, scene, CONTROL_GROUP, 1, 7, owner(), &params);
        let other = init(world, scene, CONTROL_GROUP, 2, 7, owner(), &params);

        assert!(matches!(none, Err(PlayError::NoMultistagePlayers)));
        assert!(matches!(unbuilt, Err(PlayError::MultistageKind(4))));
        assert!(matches!(again, Err(PlayError::MultistageExists { .. })));
        assert!(other.is_ok());
        assert_eq!(find(world, scene, CONTROL_GROUP, 1), Some(made));
    }

    #[test]
    fn a_stage_start_notifies_the_scene_and_raises_the_group_event() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        harness.drain();
        harness.sequence();

        start_stage(
            &mut harness.world,
            play,
            12,
            3,
            "IdleStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        harness.settle();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        assert_eq!(sent.len(), 1);
        let scene = harness.scene();
        assert_eq!(
            sent[0].0,
            Recipient::Scene {
                scene,
                except: None
            }
        );
        let info = sent[0].1.info.clone().unwrap();
        assert_eq!(
            (
                info.play_index,
                info.group_id,
                info.stage_type,
                info.duration,
                info.play_type
            ),
            (1, CONTROL_GROUP.0, 3, 12, 7)
        );
        assert_eq!(harness.sequence(), ["9 stage 78 1 3 0 IdleStage_1"]);
    }

    fn finish_stage(harness: &mut Harness, group: GroupId, play_index: u32) -> Retcode {
        let req = MultistagePlayFinishStageReq {
            group_id: group.0,
            play_index,
            ..MultistagePlayFinishStageReq::default()
        };
        let rsp: MultistagePlayFinishStageRsp = harness.request(OWNER, req);
        assert_eq!((rsp.group_id, rsp.play_index), (group.0, play_index));
        Retcode(rsp.retcode)
    }

    #[test]
    fn a_finish_stage_request_raises_the_end_stage_req_event_and_keeps_the_stage() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let params = BTreeMap::new();
        start_stage(&mut harness.world, play, 12, 3, "IdleStage_1", &params).unwrap();
        harness.settle();
        harness.drain();
        harness.sequence();

        let retcode = finish_stage(&mut harness, CONTROL_GROUP, 1);

        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(harness.sequence(), ["9 req 64 1 3 1 IdleStage_1"]);
        assert!(harness.sent::<MultistagePlayStageEndNotify>().is_empty());
    }

    #[test]
    fn a_finish_stage_request_for_no_play_answers_not_found() {
        let mut harness = Harness::new();
        play(&mut harness);
        harness.sequence();

        let retcode = finish_stage(&mut harness, CONTROL_GROUP, 2);

        assert_eq!(retcode, Retcode::MULTISTAGE_PLAY_NOT_FOUND);
        assert!(harness.sequence().is_empty());
    }

    #[test]
    fn the_stage_timer_ends_the_stage_as_a_success_once() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        start_stage(
            &mut harness.world,
            play,
            5,
            3,
            "IdleStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        harness.settle();
        harness.drain();
        harness.sequence();

        harness.advance(Duration::from_secs(6));
        end_stage(&mut harness.world, play, false);
        harness.settle();

        assert_eq!(harness.sent::<MultistagePlayStageEndNotify>().len(), 1);
        assert_eq!(harness.sequence(), ["9 stage 63 1 3 1 IdleStage_1"]);
    }

    #[test]
    fn a_later_stage_without_a_duration_keeps_the_last_one() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        start_stage(world, play, 40, 3, "WaitStage_1", &BTreeMap::new()).unwrap();
        end_stage(world, play, true);
        start_stage(world, play, 0, 3, "PlayStage_1", &BTreeMap::new()).unwrap();

        assert_eq!(world.get::<MultistagePlay>(play).unwrap().duration_s, 40);
    }

    #[test]
    fn ending_the_play_ends_its_stage_and_unkeys_it() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        start_stage(
            &mut harness.world,
            play,
            0,
            3,
            "IdleStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        harness.settle();
        harness.drain();
        harness.sequence();

        end(&mut harness.world, play, false);
        harness.settle();

        assert_eq!(harness.sent::<MultistagePlayStageEndNotify>().len(), 1);
        let ended = harness.sent::<MultistagePlayEndNotify>();
        assert_eq!(
            (ended[0].1.play_index, ended[0].1.group_id),
            (1, CONTROL_GROUP.0)
        );
        assert_eq!(harness.sequence(), ["9 stage 63 1 3 0 IdleStage_1"]);
        let scene = harness.scene();
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), None);
        assert!(harness.world.get_entity(play).is_err());
    }

    fn reload_control_group(harness: &mut Harness) {
        let group = harness.load_control_group();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        harness.load_control_group();
    }

    #[test]
    fn a_reloaded_group_s_play_is_gone_and_its_key_free_again() {
        let mut harness = Harness::new();
        let old = play(&mut harness);
        let world = &mut harness.world;
        start_stage(world, old, 5, 3, "IdleStage_1", &BTreeMap::new()).unwrap();
        reload_control_group(&mut harness);
        let scene = harness.scene();
        harness.drain();
        harness.sequence();

        let found = find(&harness.world, scene, CONTROL_GROUP, 1);
        let players = BTreeSet::from([OWNER]);
        let fresh = init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            7,
            players,
            &BTreeMap::new(),
        )
        .unwrap();
        harness.advance(Duration::from_secs(6));

        assert_eq!(found, None);
        assert!(harness.world.get_entity(old).is_err());
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), Some(fresh));
        assert!(harness.sent::<MultistagePlayStageEndNotify>().is_empty());
        assert!(harness.sequence().is_empty());
    }

    #[test]
    fn a_removed_group_takes_its_plays_at_once_with_nothing_sent() {
        let mut harness = Harness::new();
        let removed = play(&mut harness);
        let world = &mut harness.world;
        start_stage(world, removed, 5, 3, "IdleStage_1", &BTreeMap::new()).unwrap();
        let group = harness.load_control_group();
        harness.settle();
        harness.drain();
        harness.sequence();

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        let scene = harness.scene();
        assert!(harness.world.get_entity(removed).is_err());
        assert!(find(&harness.world, scene, CONTROL_GROUP, 1).is_none());
        assert!(harness.sent::<MultistagePlayStageEndNotify>().is_empty());
        assert!(harness.sent::<MultistagePlayEndNotify>().is_empty());
        assert!(harness.sequence().is_empty());
    }

    #[test]
    fn play_values_need_a_setter_and_uid_values_add_only_to_a_set_key() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let keys = BTreeMap::from([("round".to_owned(), 1)]);

        assert!(set_value(world, play, "round", 1).is_err());
        assert!(set_values(world, play, &keys).is_err());
        assert!(set_values(world, play, &BTreeMap::new()).is_ok());
        assert_eq!(uid_value(world, play, OWNER, "coins"), 0);
        assert!(add_uid_value(world, play, OWNER, "coins", 2).is_err());
        set_uid_value(world, play, OWNER, "coins", 3);
        add_uid_value(world, play, OWNER, "coins", -5).unwrap();
        assert_eq!(uid_value(world, play, OWNER, "coins"), -2);
        assert!(add_uid_value(world, play, OWNER, "gems", 1).is_err());
    }
}
