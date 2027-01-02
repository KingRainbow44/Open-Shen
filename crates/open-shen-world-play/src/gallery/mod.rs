//! A gallery's start, prepare, stop and progress.

pub mod ability;
pub mod kinds;
pub(crate) mod param;
pub mod progress;
pub(crate) mod revive;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    BuoyantCombatGallerySettleInfo, GalleryInitNotify, GalleryPreStartNotify, GalleryStageType,
    GalleryStartNotify, GalleryStopNotify, GalleryStopReason,
    LuminanceStoneChallengeGallerySettleInfo, SceneGalleryInfo, SceneGalleryInfoNotify,
    SceneGalleryProgressInfo, gallery_start_notify,
};
use open_shen_resources::GalleryRow;
use open_shen_types::{ConfigId, GroupId, Retcode, Uid};
use open_shen_world_combat::AvatarDied;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::error::GroupError;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::dynamic::{
    Unload, register_dynamic_group, unregister_dynamic_group,
};
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene, scene_entity};
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::warn;

use crate::error::PlayError;
use crate::events::{GallerySettled, GalleryStarted};
use crate::gallery::kinds::bounce_conjuring::BounceConjuringSettle;
use crate::gallery::kinds::coin_collect::CoinCollectResult;
use crate::gallery::kinds::electrohercules::ElectroherculesSettle;
use crate::gallery::kinds::irodori_master::MasterSettle;
use crate::gallery::kinds::vintage_hunting::HuntingSettle;
use crate::gallery::kinds::{GalleryKind, ScoreUpdate};
use crate::gallery::progress::{GalleryProgress, ProgressStep, ScoreType};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GalleryId(pub u32);

#[derive(Component, Clone, Debug)]
pub struct Gallery {
    pub id: GalleryId,
    pub kind: GalleryKind,
    pub scene: Entity,
    pub owner: Uid,
    /// The uid set it started for, present or not.
    ///
    /// Only a home gallery drops a guest who leaves.
    pub players: Vec<Uid>,
    /// How many of `players` stood in the scene at the start.
    pub player_count: u32,
    pub stage: GalleryStage,
    /// A home kind's `init` puts its furniture group here.
    pub control_group: GroupId,
    /// The group whose script started it, and hears its lua calls if the row names no control group.
    pub starter: Option<GroupId>,
    pub can_interrupt: bool,
    pub progress: BTreeMap<String, GalleryProgress>,
    pub revive_point: Option<(GroupId, ConfigId)>,
    /// `"<owner uid>-<gallery id>-<unix seconds>-<n>"`, `param_str1` of its group events.
    pub transaction: String,
    duration_s: u32,
    timer: Option<TimerId>,
}

/// Times are the scene clock's seconds, as the client reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryStage {
    Init,
    PreStart { ends_s: u32 },
    Started { start_s: u32, end_s: u32 },
    Stopped(StopReason),
}

impl GalleryStage {
    pub const fn is_running(self) -> bool {
        matches!(self, Self::PreStart { .. } | Self::Started { .. })
    }

    /// 0 until the start, and the kinds' info oneofs carry it.
    pub const fn end_s(self) -> u32 {
        match self {
            Self::Started { end_s, .. } => end_s,
            _ => 0,
        }
    }
}

/// Base `GalleryStopReason`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StopReason {
    #[default]
    None,
    TimeUp,
    ClientInterrupt,
    LuaSuccess,
    LuaFail,
    OwnerLeaveScene,
    InitFailed,
    OtherPlayerEnter,
    AvatarDie,
    Finished,
    FungusAllDie,
    LifeCountZero,
    ActivityClosed,
    LeaveRegionFail,
    HeartBloodUsedOut,
    GuardianStoneDie,
}

impl StopReason {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::TimeUp => 1,
            Self::ClientInterrupt => 2,
            Self::LuaSuccess => 3,
            Self::LuaFail => 4,
            Self::OwnerLeaveScene => 5,
            Self::InitFailed => 6,
            Self::OtherPlayerEnter => 7,
            Self::AvatarDie => 8,
            Self::Finished => 9,
            Self::FungusAllDie => 10,
            Self::LifeCountZero => 11,
            Self::ActivityClosed => 12,
            Self::LeaveRegionFail => 13,
            Self::HeartBloodUsedOut => 14,
            Self::GuardianStoneDie => 15,
        }
    }

    /// Lua `StopGalleryByReason`, and a code outside the proto enum is refused.
    pub const fn from_code(code: u32) -> Option<Self> {
        let reason = match code {
            0 => Self::None,
            1 => Self::TimeUp,
            2 => Self::ClientInterrupt,
            3 => Self::LuaSuccess,
            4 => Self::LuaFail,
            5 => Self::OwnerLeaveScene,
            6 => Self::InitFailed,
            7 => Self::OtherPlayerEnter,
            8 => Self::AvatarDie,
            9 => Self::Finished,
            10 => Self::FungusAllDie,
            11 => Self::LifeCountZero,
            12 => Self::ActivityClosed,
            13 => Self::LeaveRegionFail,
            14 => Self::HeartBloodUsedOut,
            15 => Self::GuardianStoneDie,
            _ => return None,
        };
        Some(reason)
    }
}

/// On the scene entity.
#[derive(Component, Clone, Debug, Default)]
pub struct SceneGalleries(pub BTreeMap<GalleryId, Entity>);

/// On the gallery entity, put there by a kind's `on_start` for the start notify.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct StartDetail(pub gallery_start_notify::Detail);

#[derive(Clone, Debug, PartialEq)]
pub struct GalleryResult {
    pub reason: StopReason,
    pub success: bool,
    /// The kind's final score, or 0 for a kind without one.
    pub score: u32,
    pub duration: Duration,
    pub detail: SettleDetail,
}

/// A kind's settle payload, for the activity's settle notify or the owner's watchers.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum SettleDetail {
    #[default]
    None,
    LuminanceStone(LuminanceStoneChallengeGallerySettleInfo),
    Balloon(PlayerScores),
    Fall(PlayerScores),
    CoinCollect(CoinCollectResult),
    BounceConjuring(BounceConjuringSettle),
    BuoyantCombat(BuoyantCombatGallerySettleInfo),
    Electrohercules(ElectroherculesSettle),
    VintageHunting {
        stage_id: u32,
        settle: HuntingSettle,
    },
    IrodoriMaster(MasterSettle),
}

impl SettleDetail {
    /// 0 for a kind scored per player.
    pub const fn score(&self) -> u32 {
        match self {
            Self::None
            | Self::Balloon(_)
            | Self::Fall(_)
            | Self::CoinCollect(_)
            | Self::Electrohercules(_)
            | Self::VintageHunting { .. }
            | Self::IrodoriMaster(_) => 0,
            Self::LuminanceStone(info) => info.final_score,
            Self::BuoyantCombat(info) => info.final_score,
            Self::BounceConjuring(settle) => settle.total_score,
        }
    }
}

/// The balloon and fall settle events, for the owner's watchers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerScores {
    pub owner: Uid,
    /// The world was single player when the gallery launched.
    pub single: bool,
    /// Every gallery player's final score, 0 for one who never scored.
    pub scores: BTreeMap<Uid, u32>,
}

impl PlayerScores {
    pub(crate) fn of(held: &Gallery, single: bool, score: impl Fn(Uid) -> Option<u32>) -> Self {
        let scores = held.players.iter();
        let scores = scores.map(|uid| (*uid, score(*uid).unwrap_or(0)));

        Self {
            owner: held.owner,
            single,
            scores: scores.collect(),
        }
    }
}

/// Whether the world is single-player, not in co-op.
pub(crate) fn is_single(world: &World) -> bool {
    world.resource::<WorldState>().mode == WorldMode::Single
}

/// Every player of `scene` joins, the scene's owner owns it.
pub fn start(world: &mut World, scene: Entity, id: GalleryId) -> Result<Entity, PlayError> {
    let players = players_in_scene(world, scene);
    start_for(world, scene, id, players)
}

/// Creates and starts the gallery for `players`, who need not stand in `scene`.
pub fn start_for(
    world: &mut World,
    scene: Entity,
    id: GalleryId,
    players: Vec<Uid>,
) -> Result<Entity, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .dungeon()
        .galleries
        .get(id.0)
        .ok_or(PlayError::UnknownGallery(id))?;
    if let Some(gallery) = prepared(world, scene, id) {
        start_prepared(world, gallery, row)?;
        return Ok(gallery);
    }

    let owner = check_world_init(world, scene, row, &players)?;

    launch(world, scene, row, owner, players)
}

/// Set by the play over the gallery's row, whose own prepare only waits for a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GalleryTimes {
    pub prepare_secs: u32,
    /// 0 runs until it is stopped.
    pub duration_secs: u32,
}

/// `start_for` with the prepare and the duration of `times`.
pub fn start_timed(
    world: &mut World,
    scene: Entity,
    id: GalleryId,
    players: Vec<Uid>,
    times: GalleryTimes,
) -> Result<Entity, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .dungeon()
        .galleries
        .get(id.0)
        .ok_or(PlayError::UnknownGallery(id))?;

    let owner = check_world_init(world, scene, row, &players)?;
    let gallery = spawn(world, scene, row, owner, players)?;
    if let Some(mut held) = world.get_mut::<Gallery>(gallery) {
        held.duration_s = times.duration_secs;
    }

    match times.prepare_secs {
        0 => start_now(world, gallery),
        secs => pre_start(world, gallery, secs),
    }

    Ok(gallery)
}

/// Creates the gallery only: it waits for a `start_for` and holds no player.
pub fn prepare_for(
    world: &mut World,
    scene: Entity,
    id: GalleryId,
    players: Vec<Uid>,
) -> Result<Entity, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .dungeon()
        .galleries
        .get(id.0)
        .ok_or(PlayError::UnknownGallery(id))?;

    let owner = check_world_init(world, scene, row, &players)?;

    spawn(world, scene, row, owner, players)
}

/// Takes a gallery away while still prepared, as `launch` does with a refused start.
pub fn discard_prepared(world: &mut World, gallery: Entity) {
    let held = world.get::<Gallery>(gallery);
    if held.is_some_and(|held| held.stage == GalleryStage::Init) {
        remove(world, gallery);
    }
}

/// The checks outside a home, where the scene's owner owns the gallery.
fn check_world_init(
    world: &World,
    scene: Entity,
    row: &GalleryRow,
    players: &[Uid],
) -> Result<Uid, PlayError> {
    let id = GalleryId(row.id);
    let refused = PlayError::GalleryRefused { id, code: Retcode::FAIL };
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return Err(refused);
    };

    if is_home(root.kind) || find(world, scene, id).is_some() {
        return Err(refused);
    }

    if players
        .iter()
        .any(|uid| in_running_gallery(world, scene, *uid))
    {
        return Err(refused);
    }

    if row.scene_id != root.id {
        return Err(refused);
    }

    Ok(root.owner)
}

fn prepared(world: &World, scene: Entity, id: GalleryId) -> Option<Entity> {
    let gallery = find(world, scene, id)?;
    let held = world.get::<Gallery>(gallery)?;

    (held.stage == GalleryStage::Init).then_some(gallery)
}

/// Starts a prepared gallery, which a refused start leaves prepared.
fn start_prepared(world: &mut World, gallery: Entity, row: &GalleryRow) -> Result<(), PlayError> {
    let held = world
        .get::<Gallery>(gallery)
        .expect("prepared looked it up");
    let (scene, players) = (held.scene, held.players.clone());
    if players
        .iter()
        .any(|uid| in_running_gallery(world, scene, *uid))
    {
        return Err(PlayError::GalleryRefused { id: GalleryId(row.id), code: Retcode::FAIL });
    }

    begin(world, gallery, row)
}

/// Refused while any gallery of the home scene runs.
pub fn start_home(
    world: &mut World,
    scene: Entity,
    id: GalleryId,
    players: Vec<Uid>,
    owner: Uid,
) -> Result<Entity, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .dungeon()
        .galleries
        .get(id.0)
        .ok_or(PlayError::UnknownGallery(id))?;
    let refused = PlayError::GalleryRefused { id, code: Retcode::FAIL };
    let home = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| is_home(root.kind));
    let home_kind = GalleryKind::from_name(&row.gallery_type).is_home();
    if !home || !home_kind || any_running(world, scene) {
        return Err(refused);
    }

    if !players.contains(&owner) || !players_in_scene(world, scene).contains(&owner) {
        return Err(refused);
    }

    launch(world, scene, row, owner, players)
}

/// Whether any gallery of the scene started, a prepare included.
pub fn any_running(world: &World, scene: Entity) -> bool {
    let Some(galleries) = world.get::<SceneGalleries>(scene) else {
        return false;
    };
    galleries.0.values().any(|gallery| {
        world
            .get::<Gallery>(*gallery)
            .is_some_and(|held| held.stage.is_running())
    })
}

/// Whether `scene` is a home scene.
const fn is_home(kind: SceneKind) -> bool {
    matches!(kind, SceneKind::HomeWorld | SceneKind::HomeRoom)
}

/// `spawn`, then `begin`.
///
/// A refused start takes the gallery away again.
fn launch(
    world: &mut World,
    scene: Entity,
    row: &GalleryRow,
    owner: Uid,
    players: Vec<Uid>,
) -> Result<Entity, PlayError> {
    let gallery = spawn(world, scene, row, owner, players)?;
    if let Err(error) = begin(world, gallery, row) {
        remove(world, gallery);
        return Err(error);
    }

    Ok(gallery)
}

/// Spawns the gallery, registers its groups, runs the kind's `init`.
fn spawn(
    world: &mut World,
    scene: Entity,
    row: &GalleryRow,
    owner: Uid,
    players: Vec<Uid>,
) -> Result<Entity, PlayError> {
    let id = GalleryId(row.id);
    let refused = |code| PlayError::GalleryRefused { id, code };
    let kind = GalleryKind::from_name(&row.gallery_type);
    let present = players_in_scene(world, scene);
    let player_count = players.iter().filter(|uid| present.contains(uid)).count() as u32;
    let held = Gallery {
        id,
        kind,
        scene,
        owner,
        players,
        player_count,
        stage: GalleryStage::Init,
        control_group: row.control_group_id,
        starter: None,
        can_interrupt: row.can_interrupt_by_client,
        progress: BTreeMap::new(),
        revive_point: revive_point_of(row.revive_point_group_id, row.revive_point_config_id),
        transaction: transaction(world, owner, id),
        duration_s: row.duration_secs,
        timer: None,
    };

    let gallery = world.spawn(held).id();
    let mut scene_entity = world.entity_mut(scene);
    let mut galleries = scene_entity
        .entry::<SceneGalleries>()
        .or_default()
        .into_mut();
    galleries.0.insert(id, gallery);
    if register_groups(world, scene, row, owner).is_err() {
        remove(world, gallery);
        return Err(refused(Retcode::FAIL));
    }

    let def = kinds::def_or_warn(world, kind, &row.gallery_type);
    if let Some(def) = def
        && let Err(code) = (def.init)(world, gallery)
    {
        remove(world, gallery);
        return Err(refused(code));
    }

    Ok(gallery)
}

/// The kind's `can_start`, then the prepare or the start.
fn begin(world: &mut World, gallery: Entity, row: &GalleryRow) -> Result<(), PlayError> {
    let refused = PlayError::GalleryRefused { id: GalleryId(row.id), code: Retcode::FAIL };
    let kind = GalleryKind::from_name(&row.gallery_type);
    let can_start = kinds::def_of(world, kind).and_then(|def| def.can_start);
    if let Some(can_start) = can_start
        && !can_start(world, gallery)
    {
        return Err(refused);
    }

    let alone = world.resource::<WorldState>().mode == WorldMode::Single;
    let prepare = match alone {
        true => row
            .is_enable_single_prepare
            .then_some(row.single_prepare_secs),
        false => row.is_enable_mp_prepare.then_some(row.mp_prepare_secs),
    };

    match prepare {
        None => start_now(world, gallery),
        // A zero prepare time is refused, so the start fails.
        Some(0) => return Err(refused),
        Some(secs) => pre_start(world, gallery, secs),
    }

    Ok(())
}

/// Idempotent stop, with `interrupt` as `EVENT_GALLERY_STOP`'s `param2` picked per caller.
pub fn stop(world: &mut World, gallery: Entity, reason: StopReason, interrupt: bool) {
    let Some(mut held) = world.get_mut::<Gallery>(gallery) else {
        return;
    };

    if matches!(held.stage, GalleryStage::Stopped(_)) {
        return;
    }

    let was = held.stage;
    held.stage = GalleryStage::Stopped(reason);
    let timer = held.timer.take();
    let (id, scene, kind) = (held.id, held.scene, held.kind);
    if let Some(timer) = timer {
        cancel(world, timer);
    }

    let def = kinds::def_of(world, kind);
    if let Some(on_stop) = def.and_then(|def| def.on_stop) {
        on_stop(world, gallery, reason);
    }

    remove_groups(world, gallery, in_scene_or_between(world, gallery));
    let evt = ScriptEvent {
        param1: id.0.into(),
        param2: i64::from(interrupt),
        param3: reason.code().into(),
        param_str1: transaction_of(world, gallery),
        ..ScriptEvent::default()
    };

    // Heard now: `remove` below force-unloads the group.
    raise_on_control_group(world, gallery, EventType::GalleryStop, evt);
    let notify = GalleryStopNotify {
        gallery_id: id.0,
        reason: GalleryStopReason(reason.code() as i32),
        ..GalleryStopNotify::default()
    };

    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        notify,
    );
    emit_settled(world, gallery, was, reason);

    remove(world, gallery);
    revive::refresh(world, scene);
}

/// The groups that hear a gallery's lua calls, of the galleries prepared or running.
///
/// A group that only started its gallery hears no call from another group's entity, `src`.
pub fn control_groups(world: &World, scene: Entity, src: Option<GroupId>) -> BTreeSet<GroupId> {
    let Some(galleries) = world.get::<SceneGalleries>(scene) else {
        return BTreeSet::new();
    };

    galleries
        .0
        .values()
        .filter_map(|gallery| world.get::<Gallery>(*gallery))
        .filter(|held| held.stage == GalleryStage::Init || held.stage.is_running())
        .filter_map(|held| match held.control_group {
            GroupId(0) => held
                .starter
                .filter(|starter| src.is_none_or(|src| src == *starter)),
            group => Some(group),
        })
        .collect()
}

pub fn find(world: &World, scene: Entity, id: GalleryId) -> Option<Entity> {
    world.get::<SceneGalleries>(scene)?.0.get(&id).copied()
}

/// Lua `InitGalleryProgressScore` (`init` 0) and `InitGalleryProgressWithScore`.
pub fn init_progress(
    world: &mut World,
    gallery: Entity,
    key: &str,
    stages: Vec<u32>,
    init: u32,
    ui_form: u32,
    score_type: ScoreType,
) -> Result<(), Retcode> {
    let progress = GalleryProgress::new(key.to_owned(), stages, ui_form, score_type);
    let mut held = world.get_mut::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let Some(progress) = progress.filter(|_| !held.progress.contains_key(key)) else {
        return Err(Retcode::FAIL);
    };

    held.progress.insert(key.to_owned(), progress);

    if init != 0 {
        return set_progress_score(world, gallery, key, init);
    }

    if ui_form != 0 {
        mark_info(world, gallery);
    }

    Ok(())
}

/// Lua `AddGalleryProgressScore`: a negative delta subtracts.
pub fn add_progress_score(
    world: &mut World,
    gallery: Entity,
    key: &str,
    delta: i64,
) -> Result<(), Retcode> {
    change_progress(world, gallery, key, |progress| progress.add(delta))
}

pub fn set_progress_score(
    world: &mut World,
    gallery: Entity,
    key: &str,
    value: u32,
) -> Result<(), Retcode> {
    change_progress(world, gallery, key, |progress| progress.set(value))
}

/// Lua `SetGalleryRevivePoint`.
///
/// The point must be in the loaded group's script `points`.
pub fn set_revive_point(
    world: &mut World,
    gallery: Entity,
    group: GroupId,
    config: ConfigId,
) -> Result<(), Retcode> {
    let scene = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.scene;
    if revive::point(world, scene, group, config).is_none() {
        return Err(Retcode::FAIL);
    }

    let mut held = world.get_mut::<Gallery>(gallery).expect("checked above");
    held.revive_point = Some((group, config));
    revive::refresh(world, scene);

    Ok(())
}

/// Lua `UpdatePlayerGalleryScore`, for a started gallery whose kind keeps a score.
pub fn update_player_score(
    world: &mut World,
    gallery: Entity,
    update: &ScoreUpdate,
) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    if !matches!(held.stage, GalleryStage::Started { .. }) {
        return Err(Retcode::FAIL);
    }

    let def = kinds::def_of(world, held.kind);
    let update_score = def.and_then(|def| def.update_score).ok_or(Retcode::FAIL)?;

    update_score(world, gallery, update)
}

/// The gallery as the client's info message.
pub fn scene_info(world: &World, gallery: Entity) -> Option<SceneGalleryInfo> {
    let held = world.get::<Gallery>(gallery)?;
    let progress_info_list = held
        .progress
        .values()
        .map(|progress| SceneGalleryProgressInfo {
            progress_stage_list: progress.stages().to_vec(),
            key: progress.key.clone(),
            ui_form: progress.ui_form,
            progress: progress.value,
            ..SceneGalleryProgressInfo::default()
        })
        .collect();
    let mut info = SceneGalleryInfo {
        progress_info_list,
        gallery_id: held.id.0,
        player_count: held.player_count,
        owner_uid: held.owner.0,
        ..SceneGalleryInfo::default()
    };

    match held.stage {
        GalleryStage::PreStart { ends_s } => {
            info.stage = GalleryStageType::PRESTART;
            info.pre_start_end_time = ends_s;
        }
        GalleryStage::Started { start_s, end_s } => {
            info.stage = GalleryStageType::START;
            info.start_time = start_s;
            info.end_time = end_s;
        }
        GalleryStage::Init | GalleryStage::Stopped(_) => {}
    }

    if let Some(fill_info) = kinds::def_of(world, held.kind).and_then(|def| def.fill_info) {
        fill_info(world, gallery, &mut info);
    }

    Some(info)
}

/// Queues the gallery's `SceneGalleryInfoNotify` for the end of the settle.
pub fn mark_info(world: &mut World, gallery: Entity) {
    if let Ok(mut entity) = world.get_entity_mut(gallery) {
        entity.insert(InfoPending);
    }
}

/// React schedule, `Phase::World`: one info notify per changed gallery, as Lua scores in bursts.
pub(crate) fn send_info_notifies(
    world: &mut World,
    pending: &mut QueryState<Entity, With<InfoPending>>,
) {
    let galleries: Vec<Entity> = pending.iter(world).collect();
    for gallery in galleries {
        world.entity_mut(gallery).remove::<InfoPending>();
        let Some(info) = scene_info(world, gallery) else {
            continue;
        };

        let notify = SceneGalleryInfoNotify {
            gallery_info: Some(info),
            ..SceneGalleryInfoNotify::default()
        };

        send(
            world,
            Recipient::Players(recipients(world, gallery)),
            notify,
        );
    }
}

/// The gallery's players standing in its scene, the receivers of every gallery notify.
pub fn recipients(world: &World, gallery: Entity) -> Vec<Uid> {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return Vec::new();
    };

    let index = world.resource::<PlayerIndex>();

    held.players
        .iter()
        .copied()
        .filter(|uid| {
            index
                .get(*uid)
                .and_then(|player| world.get::<ScenePresence>(player))
                .is_some_and(|presence| presence.scene == held.scene)
        })
        .collect()
}

/// The gallery's players in its scene or between scenes, whose `LeftScene` may still be queued.
fn in_scene_or_between(world: &World, gallery: Entity) -> Vec<Uid> {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return Vec::new();
    };

    let index = world.resource::<PlayerIndex>();

    held.players
        .iter()
        .copied()
        .filter(|uid| {
            let presence = index
                .get(*uid)
                .and_then(|player| world.get::<ScenePresence>(player));
            presence.is_none_or(|presence| presence.scene == held.scene)
        })
        .collect()
}

/// Checks the caller is one of the gallery's players, else `FAIL`.
pub(crate) fn scoring_player(
    world: &World,
    gallery: Entity,
    update: &ScoreUpdate,
) -> Result<Uid, Retcode> {
    update
        .uid
        .filter(|uid| recipients(world, gallery).contains(uid))
        .ok_or(Retcode::FAIL)
}

/// Running galleries of `scene` that hold `uid`, by id.
pub(crate) fn running_with(world: &World, scene: Entity, uid: Uid) -> Vec<Entity> {
    let Some(galleries) = world.get::<SceneGalleries>(scene) else {
        return Vec::new();
    };
    galleries
        .0
        .values()
        .copied()
        .filter(|gallery| {
            world
                .get::<Gallery>(*gallery)
                .is_some_and(|held| held.stage.is_running() && held.players.contains(&uid))
        })
        .collect()
}

#[derive(Component)]
pub(crate) struct InfoPending;

/// A player plays one gallery of a scene at a time.
pub fn in_running_gallery(world: &World, scene: Entity, uid: Uid) -> bool {
    !running_with(world, scene, uid).is_empty()
}

fn revive_point_of(group: GroupId, config: ConfigId) -> Option<(GroupId, ConfigId)> {
    (group.0 != 0).then_some((group, config))
}

/// A counter per world task.
#[derive(Resource, Default)]
pub(crate) struct TransactionCounter(u32);

fn transaction(world: &mut World, owner: Uid, id: GalleryId) -> String {
    let unix_s = world.resource::<WallClock>().now().0 / 1000;
    let mut counter = world.resource_mut::<TransactionCounter>();
    counter.0 += 1;

    format!("{}-{}-{unix_s}-{}", owner.0, id.0, counter.0)
}

fn transaction_of(world: &World, gallery: Entity) -> String {
    world
        .get::<Gallery>(gallery)
        .map(|held| held.transaction.clone())
        .unwrap_or_default()
}

pub(crate) fn scene_ms(world: &World, scene: Entity) -> u64 {
    world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
}

/// The scene clock's seconds, the times `GalleryStage` holds.
pub fn scene_s(world: &World, scene: Entity) -> u32 {
    let ms = world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms);
    u32::try_from(ms / 1000).unwrap_or(u32::MAX)
}

/// The client ignores the start of a first gallery it was not told to create.
fn send_init(world: &mut World, gallery: Entity) {
    let held = world.get::<Gallery>(gallery).expect("start spawned it");
    let notify = GalleryInitNotify {
        gallery_id: held.id.0,
        ..GalleryInitNotify::default()
    };

    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        notify,
    );
}

fn pre_start(world: &mut World, gallery: Entity, secs: u32) {
    send_init(world, gallery);

    let held = world.get::<Gallery>(gallery).expect("start spawned it");
    let (id, scene) = (held.id, held.scene);
    let ends_s = scene_s(world, scene).saturating_add(secs);
    let timer = schedule_timer(world, gallery, secs, on_prepared);
    let mut held = world.get_mut::<Gallery>(gallery).expect("start spawned it");
    held.timer = timer;
    held.stage = GalleryStage::PreStart { ends_s };

    let evt = ScriptEvent {
        param1: id.0.into(),
        param_str1: transaction_of(world, gallery),
        ..ScriptEvent::default()
    };

    raise_on_control_group(world, gallery, EventType::GalleryPreStart, evt);
    let notify = GalleryPreStartNotify {
        pre_start_end_time: ends_s,
        gallery_id: id.0,
        ..GalleryPreStartNotify::default()
    };

    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        notify,
    );

    revive::refresh(world, scene);
}

fn on_prepared(world: &mut World, fired: Fired) {
    let gallery = Entity::from_bits(fired.payload);
    let Some(mut held) = world.get_mut::<Gallery>(gallery) else {
        return;
    };

    held.timer = None;
    if matches!(held.stage, GalleryStage::PreStart { .. }) {
        start_now(world, gallery);
    }
}

/// Starts the stage now on the scene clock, with no timer for a 0 duration.
fn mark_started(world: &mut World, gallery: Entity, scene: Entity, duration_s: u32) -> (u32, u32) {
    let start_s = scene_s(world, scene);
    let end_s = start_s.saturating_add(duration_s);
    let timer = if duration_s == 0 {
        None
    } else {
        schedule_timer(world, gallery, duration_s, on_time_up)
    };

    let mut held = world.get_mut::<Gallery>(gallery).expect("start spawned it");
    held.timer = timer;
    held.stage = GalleryStage::Started { start_s, end_s };

    (start_s, end_s)
}

/// Starts the gallery now: marks the stage, runs the start hooks and sends the start notify.
fn start_now(world: &mut World, gallery: Entity) {
    let held = world.get::<Gallery>(gallery).expect("start spawned it");
    if held.stage == GalleryStage::Init {
        send_init(world, gallery);
    }

    let held = world.get::<Gallery>(gallery).expect("start spawned it");
    let (id, scene, kind, owner) = (held.id, held.scene, held.kind, held.owner);
    let (players, player_count, duration_s) =
        (held.players.clone(), held.player_count, held.duration_s);
    let (start_s, end_s) = mark_started(world, gallery, scene, duration_s);

    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.dungeon().galleries.get(id.0) {
        ability::add_start_groups(world, gallery, row);
    }

    if let Some(on_start) = kinds::def_of(world, kind).and_then(|def| def.on_start) {
        on_start(world, gallery);
    }

    let started = GalleryStarted {
        scene,
        gallery,
        gallery_id: id,
        owner,
        players: players.clone(),
    };

    emit(world, started);
    let evt = ScriptEvent {
        param1: id.0.into(),
        param_str1: transaction_of(world, gallery),
        ..ScriptEvent::default()
    };

    raise_on_control_group(world, gallery, EventType::GalleryStart, evt);
    let notify = GalleryStartNotify {
        gallery_id: id.0,
        player_count,
        start_time: start_s,
        owner_uid: owner.0,
        end_time: end_s,
        detail: world
            .get::<StartDetail>(gallery)
            .map(|detail| detail.0.clone()),
        ..GalleryStartNotify::default()
    };

    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        notify,
    );
    mark_info(world, gallery);

    revive::refresh(world, scene);
}

fn on_time_up(world: &mut World, fired: Fired) {
    let gallery = Entity::from_bits(fired.payload);
    if let Some(mut held) = world.get_mut::<Gallery>(gallery) {
        held.timer = None;
        stop(world, gallery, StopReason::TimeUp, false);
    }
}

/// On the scene clock.
fn schedule_timer(
    world: &mut World,
    gallery: Entity,
    secs: u32,
    callback: TimerFn,
) -> Option<TimerId> {
    let scene = world.get::<Gallery>(gallery)?.scene;
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: Duration::from_secs(secs.into()),
        repeat: Repeat::Once,
        owner: gallery,
        callback,
        payload: gallery.to_bits(),
    };

    match schedule(world, spec) {
        Ok(timer) => Some(timer),
        Err(error) => {
            warn!("gallery timer not scheduled, it never fires: {error}");
            None
        }
    }
}

/// The row's control group, loaded if registered, hears it now.
pub fn raise_on_control_group(
    world: &mut World,
    gallery: Entity,
    kind: EventType,
    evt: ScriptEvent,
) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };

    let (scene, control_group) = (held.scene, held.control_group);
    // Loads a registered group the players' range has not reached.
    let Some(group) = find_or_load_group(world, scene, control_group) else {
        return;
    };

    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

fn change_progress(
    world: &mut World,
    gallery: Entity,
    key: &str,
    change: impl FnOnce(&mut GalleryProgress) -> Option<ProgressStep>,
) -> Result<(), Retcode> {
    let mut held = world.get_mut::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let owner = held.owner;
    let progress = held.progress.get_mut(key).ok_or(Retcode::FAIL)?;
    let ui_form = progress.ui_form;
    let Some(step) = change(progress) else {
        return Ok(());
    };

    if ui_form != 0 {
        mark_info(world, gallery);
    }

    let evt = ScriptEvent {
        uid: Some(owner),
        source_name: key.to_owned(),
        ..ScriptEvent::default()
    };

    if step.value == 0 {
        raise_on_control_group(world, gallery, EventType::GalleryProgressEmpty, evt.clone());
    } else if step.full {
        raise_on_control_group(world, gallery, EventType::GalleryProgressFull, evt.clone());
    }

    if step.old_stage != step.new_stage {
        let pass = ScriptEvent {
            param1: step.new_stage as i64,
            param2: i64::from(step.new_stage >= step.old_stage),
            param3: step.old_stage as i64,
            ..evt
        };
        raise_on_control_group(world, gallery, EventType::GalleryProgressPass, pass);
    }

    Ok(())
}

/// Settles nothing itself, being the crossing to the activity side.
fn emit_settled(world: &mut World, gallery: Entity, was: GalleryStage, reason: StopReason) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };

    let (id, scene, players) = (held.id, held.scene, held.players.clone());
    let def = kinds::def_of(world, held.kind);
    let detail = def
        .and_then(|def| def.settle_detail)
        .map_or_else(SettleDetail::default, |settle| {
            settle(world, gallery, reason)
        });

    let elapsed_s = match was {
        GalleryStage::Started { start_s, .. } => scene_s(world, scene).saturating_sub(start_s),
        _ => 0,
    };

    let result = GalleryResult {
        reason,
        success: matches!(reason, StopReason::LuaSuccess | StopReason::Finished),
        score: detail.score(),
        duration: Duration::from_secs(elapsed_s.into()),
        detail,
    };

    let index = world.resource::<PlayerIndex>();
    let online: Vec<Uid> = players
        .into_iter()
        .filter(|uid| index.get(*uid).is_some())
        .collect();
    for uid in online {
        let settled = GallerySettled {
            scene,
            gallery,
            gallery_id: id,
            uid,
            result: result.clone(),
        };
        emit(world, settled);
    }
}

/// Removes the ability groups of `uids`.
fn remove_groups(world: &mut World, gallery: Entity, uids: Vec<Uid>) {
    let Some(id) = world.get::<Gallery>(gallery).map(|held| held.id) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.dungeon().galleries.get(id.0) else {
        return;
    };

    for uid in uids {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            ability::remove_all_groups(world, player, row);
        }
    }
}

fn remove(world: &mut World, gallery: Entity) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };

    let (id, scene, owner) = (held.id, held.scene, held.owner);
    if let Some(mut galleries) = world.get_mut::<SceneGalleries>(scene) {
        galleries.0.remove(&id);
    }

    world.despawn(gallery);

    unregister_groups(world, scene, id, owner);
}

/// Registers the row's groups, on a world scene only.
fn register_groups(
    world: &mut World,
    scene: Entity,
    row: &GalleryRow,
    owner: Uid,
) -> Result<(), GroupError> {
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return Ok(());
    };

    if root.kind != SceneKind::BigWorld {
        return Ok(());
    }

    let revise_level = u32::from(!row.is_disable_group_default_revise_level);
    for &group in &row.group_id {
        if let Err(error) = register_dynamic_group(world, owner, root.id, group, revise_level) {
            warn!("gallery {} group {group} not registered: {error}", row.id);
            return Err(error);
        }
    }

    Ok(())
}

/// Unregisters the groups by force.
fn unregister_groups(world: &mut World, scene: Entity, id: GalleryId, owner: Uid) {
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };

    if root.kind != SceneKind::BigWorld {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.dungeon().galleries.get(id.0) else {
        return;
    };

    for &group in &row.group_id {
        unregister_dynamic_group(world, owner, root.id, group, Unload::Now);
    }
}

/// The leave event for any gallery player, a stop for the owner.
pub(crate) fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };

    let dest_id = world
        .resource::<PlayerIndex>()
        .get(event.uid)
        .and_then(|player| world.get::<Entering>(player))
        .map_or(0, |entering| entering.dest.scene_id.0);
    let in_dungeon = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| root.kind == SceneKind::Dungeon);

    for gallery in running_with(world, scene, event.uid) {
        remove_groups(world, gallery, vec![event.uid]);
        let evt = ScriptEvent {
            param1: event.scene_id.0.into(),
            param2: dest_id.into(),
            uid: Some(event.uid),
            ..ScriptEvent::default()
        };

        raise_on_control_group(world, gallery, EventType::GalleryPlayerLeaveScene, evt);
        let owner = world.get::<Gallery>(gallery).map(|held| held.owner);
        if owner == Some(event.uid) && dest_id != event.scene_id.0 && !in_dungeon {
            stop(world, gallery, StopReason::OwnerLeaveScene, true);
        }
    }
}

/// On the host's scene every gallery stops with `None`, interrupted.
pub fn on_quit_mp_mode(world: &mut World, host: Uid) {
    let scene = world
        .resource::<PlayerIndex>()
        .get(host)
        .and_then(|player| world.get::<ScenePresence>(player))
        .map(|presence| presence.scene);
    let Some(galleries) = scene.and_then(|scene| world.get::<SceneGalleries>(scene)) else {
        return;
    };

    for gallery in galleries.0.clone().into_values() {
        stop(world, gallery, StopReason::None, true);
    }
}

/// Calls the kind's death hook, a prepare included, and the base does nothing with it.
pub(crate) fn on_avatar_died(world: &mut World, event: &AvatarDied) {
    for gallery in running_with(world, event.scene, event.uid) {
        let Some(held) = world.get::<Gallery>(gallery) else {
            continue;
        };
        if let Some(on_avatar_died) =
            kinds::def_of(world, held.kind).and_then(|def| def.on_avatar_died)
        {
            on_avatar_died(world, gallery, event.uid);
        }
    }
}

/// Every running gallery of the scene, the player's or not.
pub(crate) fn on_entered_scene(world: &mut World, event: &EnteredScene) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };

    let Some(galleries) = world.get::<SceneGalleries>(scene).cloned() else {
        return;
    };

    for gallery in galleries.0.into_values() {
        let Some(held) = world.get::<Gallery>(gallery) else {
            continue;
        };

        if !held.stage.is_running() {
            continue;
        }

        if let Some(on_player_enter) =
            kinds::def_of(world, held.kind).and_then(|def| def.on_player_enter)
        {
            on_player_enter(world, gallery, event.uid);
        }
    }
}

/// The `despawning` hook: the scene takes its galleries along with no events.
///
/// The last player's queued `LeftScene` finds no scene any more, so their groups come off here.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    let Some(galleries) = world.get::<SceneGalleries>(scene).cloned() else {
        return;
    };

    for gallery in galleries.0.into_values() {
        let timer = world
            .get_mut::<Gallery>(gallery)
            .and_then(|mut held| held.timer.take());
        if let Some(timer) = timer {
            cancel(world, timer);
        }

        let leavers = players_not_elsewhere(world, gallery, scene);
        remove_groups(world, gallery, leavers);
        world.despawn(gallery);
    }
}

/// Without those already in another scene, whose own gallery may hold the same groups.
fn players_not_elsewhere(world: &World, gallery: Entity, scene: Entity) -> Vec<Uid> {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return Vec::new();
    };

    let index = world.resource::<PlayerIndex>();
    let elsewhere = |uid: &Uid| {
        let presence = index
            .get(*uid)
            .and_then(|player| world.get::<ScenePresence>(player));
        presence.is_some_and(|presence| presence.scene != scene)
    };

    held.players
        .iter()
        .copied()
        .filter(|uid| !elsewhere(uid))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::{
        GalleryInitNotify, GalleryPreStartNotify, GalleryStartNotify, GalleryStopNotify,
        SceneGalleryInfoNotify,
    };
    use open_shen_proto::{Command, MessageKind};
    use open_shen_world_group::group::dynamic::DynamicGroups;
    use open_shen_world_scene::enter::ReviveOverride;

    use super::*;
    use crate::gallery::kinds::GalleryKindDef;
    use crate::testing::*;
    use crate::{GallerySettled, GalleryStarted};

    fn started(harness: &mut Harness, id: GalleryId) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, id).unwrap();
        harness.settle();

        gallery
    }

    #[test]
    fn the_control_groups_are_those_of_galleries_at_init_or_running() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        assert!(control_groups(&harness.world, scene, None).is_empty());

        let prepared = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        assert_eq!(
            control_groups(&harness.world, scene, None),
            [CONTROL_GROUP].into()
        );
        discard_prepared(&mut harness.world, prepared);

        let gallery = started(&mut harness, TIMED);
        assert_eq!(
            control_groups(&harness.world, scene, None),
            [CONTROL_GROUP].into()
        );

        stop(
            &mut harness.world,
            gallery,
            StopReason::ClientInterrupt,
            true,
        );
        harness.settle();
        assert!(control_groups(&harness.world, scene, None).is_empty());
    }

    #[test]
    fn a_world_gallery_registers_its_groups_until_it_stops() {
        let mut harness = Harness::with_dynamic_control_group();
        let scene = harness.scene();
        let held = |harness: &Harness| {
            let dynamic = harness.world.resource::<DynamicGroups>();
            dynamic.holds(BIG_WORLD, CONTROL_GROUP)
        };

        let before = held(&harness);

        let gallery = start(&mut harness.world, scene, TIMED).unwrap();
        harness.settle();
        let running = held(&harness);
        stop(
            &mut harness.world,
            gallery,
            StopReason::ClientInterrupt,
            true,
        );
        harness.settle();

        assert_eq!((before, running, held(&harness)), (false, true, false));
    }

    #[test]
    fn a_registered_control_group_beyond_the_owners_range_still_hears_the_start() {
        let mut harness = Harness::with_distant_dynamic_control_group();
        let scene = harness.scene();

        start(&mut harness.world, scene, TIMED).unwrap();
        harness.settle();

        assert_eq!(harness.sequence(), ["9 70 1001 0"]);
    }

    #[test]
    fn the_control_group_hears_the_stop_before_it_unloads() {
        let mut harness = Harness::with_dynamic_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, TIMED).unwrap();
        harness.settle();
        harness.sequence();

        stop(
            &mut harness.world,
            gallery,
            StopReason::ClientInterrupt,
            true,
        );
        harness.settle();

        let lines = harness.sequence();
        let events: Vec<_> = lines.iter().map(|line| &line[..4]).collect();
        assert_eq!(events, ["9 71", "9 30"]);
    }

    #[test]
    fn a_gallery_starts_for_every_scene_player_and_tells_its_control_group() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.sequence();

        let gallery = started(&mut harness, TIMED);

        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!(held.players, [OWNER, GUEST]);
        assert_eq!(held.owner, OWNER);
        assert!(matches!(held.stage, GalleryStage::Started { .. }));
        assert!(held.transaction.starts_with("1-1001-"));
        let notifies = harness.sent::<GalleryStartNotify>();
        assert_eq!(notifies.len(), 1);
        let (to, notify) = &notifies[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER, GUEST]));
        assert_eq!(notify.end_time, notify.start_time + 60);
        assert_eq!((notify.player_count, notify.owner_uid), (2, OWNER.0));
        assert_eq!(harness.sent::<SceneGalleryInfoNotify>().len(), 1);
        assert_eq!(harness.sequence(), ["9 70 1001 0"]);
        let started = harness.events::<GalleryStarted>();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].gallery, gallery);
    }

    #[test]
    fn a_gallery_cannot_start_twice_in_one_scene() {
        let mut harness = Harness::new();
        started(&mut harness, TIMED);
        let scene = harness.scene();

        let again = start(&mut harness.world, scene, TIMED).unwrap_err();

        assert_eq!(again.retcode(), Retcode::FAIL);
    }

    #[test]
    fn a_player_in_one_gallery_cannot_join_another() {
        let mut harness = Harness::new();
        started(&mut harness, TIMED);
        let scene = harness.scene();

        let other = start(&mut harness.world, scene, PREPARED).unwrap_err();

        assert_eq!(other.retcode(), Retcode::FAIL);
    }

    #[test]
    fn a_prepared_gallery_tells_no_one_and_holds_no_player() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.sequence();
        let scene = harness.scene();

        let gallery = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        let again = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap_err();
        let other = start(&mut harness.world, scene, PREPARED);
        harness.settle();

        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!(held.stage, GalleryStage::Init);
        assert_eq!(again.retcode(), Retcode::FAIL);
        assert!(other.is_ok());
        assert!(harness.sent::<GalleryStartNotify>().is_empty());
        let lines = harness.sequence();
        assert!(lines.iter().all(|line| !line.starts_with("9 70 1001")));
    }

    #[test]
    fn a_discarded_prepared_gallery_can_be_prepared_again_and_a_running_one_stays() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let prepared = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();

        discard_prepared(&mut harness.world, prepared);
        let gone = find(&harness.world, scene, TIMED);
        let again = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        discard_prepared(&mut harness.world, again);
        let running = start(&mut harness.world, scene, PREPARED).unwrap();
        discard_prepared(&mut harness.world, running);

        assert!(gone.is_none());
        assert_eq!(find(&harness.world, scene, PREPARED), Some(running));
    }

    #[test]
    fn a_start_runs_the_prepared_gallery_after_the_events_raised_on_it() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.sequence();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        let evt = ScriptEvent { param1: 1001, param2: 2, ..ScriptEvent::default() };
        raise_on_control_group(
            &mut harness.world,
            gallery,
            EventType::SelectDifficulty,
            evt,
        );
        harness.settle();

        let started = start(&mut harness.world, scene, TIMED).unwrap();
        harness.settle();

        assert_eq!(started, gallery);
        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert!(matches!(held.stage, GalleryStage::Started { .. }));
        assert_eq!(held.players, [OWNER]);
        assert_eq!(harness.sent::<GalleryStartNotify>().len(), 1);
        assert_eq!(harness.sequence(), ["9 48 1001 2", "9 70 1001 0"]);
    }

    #[test]
    fn a_prepared_gallery_whose_player_plays_another_stays_prepared() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        let gallery = prepare_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        start(&mut harness.world, scene, PREPARED).unwrap();

        let refused = start(&mut harness.world, scene, TIMED).unwrap_err();

        assert_eq!(refused.retcode(), Retcode::FAIL);
        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!(held.stage, GalleryStage::Init);
    }

    #[test]
    fn a_gallery_started_for_a_uid_set_holds_only_those_players() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.load_control_group();
        harness.drain();
        let scene = harness.scene();
        let absent = Uid(7);

        let gallery = start_for(&mut harness.world, scene, TIMED, vec![GUEST, absent]).unwrap();
        harness.settle();

        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!(
            (held.owner, held.players.clone()),
            (OWNER, vec![GUEST, absent])
        );
        let notifies = harness.sent::<GalleryStartNotify>();
        assert_eq!(notifies[0].0, Recipient::Players(vec![GUEST]));
        assert_eq!(notifies[0].1.player_count, 1);
        assert_eq!(scene_info(&harness.world, gallery).unwrap().player_count, 1);
        assert!(start(&mut harness.world, scene, PREPARED).is_err());
    }

    #[test]
    fn a_uid_set_start_is_refused_when_one_uid_plays_another_gallery() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.load_control_group();
        let scene = harness.scene();
        start_for(&mut harness.world, scene, TIMED, vec![GUEST]).unwrap();

        let refused = start_for(&mut harness.world, scene, PREPARED, vec![OWNER, GUEST]);
        let alone = start_for(&mut harness.world, scene, PREPARED, vec![OWNER]);

        assert_eq!(refused.unwrap_err().retcode(), Retcode::FAIL);
        assert!(alone.is_ok());
    }

    #[test]
    fn a_gallery_in_the_wrong_scene_is_refused() {
        let mut harness = Harness::new();
        let scene = harness.scene();

        let refused = start(&mut harness.world, scene, ELSEWHERE).unwrap_err();

        assert_eq!(refused.retcode(), Retcode::FAIL);
        assert!(find(&harness.world, scene, ELSEWHERE).is_none());
    }

    /// The kinds of the gallery's stage notifies, in the order they were sent.
    fn stage_notifies(harness: &mut Harness) -> Vec<MessageKind> {
        let stages = [
            GalleryInitNotify::KIND,
            GalleryPreStartNotify::KIND,
            GalleryStartNotify::KIND,
        ];

        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.iter()
            .map(|entry| entry.packet.kind())
            .filter(|kind| stages.contains(kind))
            .collect()
    }

    #[test]
    fn the_client_is_told_to_create_a_gallery_before_it_starts() {
        let mut harness = Harness::new();
        started(&mut harness, TIMED);

        let sent = stage_notifies(&mut harness);
        assert_eq!(sent, [GalleryInitNotify::KIND, GalleryStartNotify::KIND]);
    }

    #[test]
    fn a_prepared_gallery_is_created_once_before_its_countdown() {
        let mut harness = Harness::new();
        started(&mut harness, PREPARED);
        let sent = stage_notifies(&mut harness);
        assert_eq!(sent, [GalleryInitNotify::KIND, GalleryPreStartNotify::KIND]);

        harness.advance(Duration::from_secs(10));
        assert_eq!(stage_notifies(&mut harness), [GalleryStartNotify::KIND]);
    }

    #[test]
    fn prestart_moves_to_started_when_its_timer_fires() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, PREPARED);
        let pre = harness.sent::<GalleryPreStartNotify>();
        assert_eq!(pre.len(), 1);
        assert!(harness.sent::<GalleryStartNotify>().is_empty());
        assert_eq!(harness.sequence(), ["9 3300 1002 0"]);

        harness.advance(Duration::from_secs(10));

        let stage = harness.world.get::<Gallery>(gallery).unwrap().stage;
        let GalleryStage::Started { start_s, end_s } = stage else {
            panic!("{stage:?}");
        };

        assert_eq!(start_s, pre[0].1.pre_start_end_time);
        assert_eq!(end_s, start_s);
        assert_eq!(harness.sent::<GalleryStartNotify>().len(), 1);
    }

    #[test]
    fn a_timed_start_prepares_and_runs_for_the_caller_s_times_over_the_row_s() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let times = GalleryTimes { prepare_secs: 5, duration_secs: 120 };
        let scene = harness.scene();
        let gallery = start_timed(&mut harness.world, scene, PREPARED, vec![OWNER], times).unwrap();
        harness.settle();
        assert_eq!(harness.sent::<GalleryPreStartNotify>().len(), 1);

        harness.advance(Duration::from_secs(5));
        let started = harness.sent::<GalleryStartNotify>();
        let ran = started[0].1.end_time - started[0].1.start_time;
        assert_eq!(ran, 120);

        harness.advance(Duration::from_secs(120));
        assert!(harness.world.get_entity(gallery).is_err());
    }

    #[test]
    fn a_co_op_start_does_not_prepare() {
        let mut harness = Harness::new();
        harness.add_guest();

        let gallery = started(&mut harness, PREPARED);

        let stage = harness.world.get::<Gallery>(gallery).unwrap().stage;
        assert!(matches!(stage, GalleryStage::Started { .. }));
    }

    #[test]
    fn a_co_op_start_prepares_for_the_rows_co_op_time() {
        let mut harness = Harness::new();
        harness.add_guest();

        let gallery = started(&mut harness, MP_PREPARED);
        let stage = |harness: &Harness| harness.world.get::<Gallery>(gallery).unwrap().stage;
        let prepared = stage(&harness);

        harness.advance(Duration::from_secs(4));
        let still = stage(&harness);
        harness.advance(Duration::from_secs(1));

        assert!(matches!(prepared, GalleryStage::PreStart { .. }));
        assert_eq!(harness.sent::<GalleryPreStartNotify>().len(), 1);
        assert_eq!(still, prepared);
        assert!(matches!(stage(&harness), GalleryStage::Started { .. }));
    }

    #[test]
    fn a_lone_start_skips_the_co_op_prepare() {
        let mut harness = Harness::new();

        let gallery = started(&mut harness, MP_PREPARED);

        let stage = harness.world.get::<Gallery>(gallery).unwrap().stage;
        assert!(matches!(stage, GalleryStage::Started { .. }));
    }

    #[test]
    fn a_co_op_prepare_without_a_time_refuses_the_start() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.load_control_group();
        let scene = harness.scene();

        let refused = start(&mut harness.world, scene, MP_PREPARED_ZERO);

        assert!(refused.is_err());
    }

    #[test]
    fn the_duration_timer_stops_it_as_time_up() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);
        harness.sequence();

        harness.advance(Duration::from_secs(60));

        assert!(harness.world.get_entity(gallery).is_err());
        let stops = harness.sent::<GalleryStopNotify>();
        assert_eq!(stops[0].1.reason.0, StopReason::TimeUp.code() as i32);
        assert_eq!(harness.sequence(), ["9 71 1001 0"]);
    }

    #[test]
    fn stop_is_idempotent() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);

        stop(&mut harness.world, gallery, StopReason::LuaFail, true);
        stop(&mut harness.world, gallery, StopReason::LuaFail, true);
        harness.settle();

        assert_eq!(harness.sent::<GalleryStopNotify>().len(), 1);
        assert_eq!(harness.events::<GallerySettled>().len(), 1);
        assert!(find(&harness.world, harness.scene(), TIMED).is_none());
    }

    #[test]
    fn the_stop_event_carries_the_callers_interrupt_flag_whatever_the_reason() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);
        harness.sequence();

        stop(&mut harness.world, gallery, StopReason::TimeUp, true);
        harness.settle();

        assert_eq!(harness.sequence(), ["9 71 1001 1"]);
    }

    #[test]
    fn reason_zero_is_none_and_codes_past_the_enum_are_refused() {
        assert_eq!(StopReason::from_code(0), Some(StopReason::None));
        assert_eq!(StopReason::None.code(), 0);
        assert_eq!(StopReason::from_code(16), None);
    }

    #[test]
    fn stopping_emits_one_settled_event_per_player() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = started(&mut harness, TIMED);

        stop(&mut harness.world, gallery, StopReason::LuaSuccess, false);
        harness.settle();

        let settled = harness.events::<GallerySettled>();
        let uids: Vec<Uid> = settled.iter().map(|event| event.uid).collect();
        assert_eq!(uids, [OWNER, GUEST]);
        assert!(settled[0].result.success);
        assert_eq!(settled[0].gallery_id, TIMED);
        assert_eq!(settled[0].gallery, gallery);
    }

    #[test]
    fn the_owner_leaving_the_scene_stops_the_gallery() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);
        harness.sequence();

        harness.transfer(OWNER, OTHER_SCENE);

        assert!(harness.world.get_entity(gallery).is_err());
        let sequence = harness.sequence();
        assert_eq!(sequence[0], "9 120 3 5");
        let stops = harness.sent::<GalleryStopNotify>();
        assert_eq!(
            stops[0].1.reason.0,
            StopReason::OwnerLeaveScene.code() as i32
        );
    }

    #[test]
    fn a_guest_leaving_the_scene_only_raises_the_leave_event() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = started(&mut harness, TIMED);
        harness.sequence();

        harness.transfer(GUEST, OTHER_SCENE);

        assert!(harness.world.get_entity(gallery).is_ok());
        assert_eq!(harness.sequence(), ["9 120 3 5"]);
    }

    #[test]
    fn quitting_multiplayer_stops_every_gallery_of_the_host_scene_as_interrupted() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.load_control_group();
        let scene = harness.scene();
        start_for(&mut harness.world, scene, TIMED, vec![OWNER]).unwrap();
        start_for(&mut harness.world, scene, PREPARED, vec![GUEST]).unwrap();
        harness.settle();
        harness.sequence();

        on_quit_mp_mode(&mut harness.world, OWNER);
        harness.settle();

        assert!(find(&harness.world, scene, TIMED).is_none());
        assert!(find(&harness.world, scene, PREPARED).is_none());
        assert_eq!(harness.sequence(), ["9 71 1001 1", "9 71 1002 1"]);
        let reasons: Vec<i32> = harness
            .sent::<GalleryStopNotify>()
            .into_iter()
            .map(|(_, notify)| notify.reason.0)
            .collect();
        assert_eq!(reasons, [0, 0]);
    }

    #[test]
    fn a_type_without_a_kind_module_runs_on_the_base() {
        let mut harness = Harness::new();

        let gallery = started(&mut harness, TIMED);

        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!(held.kind, GalleryKind::General);
        assert!(matches!(held.stage, GalleryStage::Started { .. }));
    }

    #[test]
    fn a_started_gallery_with_a_revive_point_sets_an_after_last_valid_override() {
        let mut harness = Harness::new();

        started(&mut harness, TIMED);

        let scene = harness.scene();
        let over = *harness.world.get::<ReviveOverride>(scene).unwrap();
        assert_eq!((over.pos, over.rot), (REVIVE_POS, REVIVE_ROT));
        assert_eq!(
            over.slot,
            open_shen_world_scene::enter::ReviveSlot::AfterLastValid
        );
    }

    #[test]
    fn a_preparing_gallery_already_sets_its_revive_point() {
        let mut harness = Harness::new();

        let gallery = started(&mut harness, PREPARED);

        let stage = harness.world.get::<Gallery>(gallery).unwrap().stage;
        assert!(matches!(stage, GalleryStage::PreStart { .. }));
        let scene = harness.scene();
        assert!(harness.world.get::<ReviveOverride>(scene).is_some());
        assert!(any_running(&harness.world, scene));
    }

    #[test]
    fn stop_removes_the_revive_override() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);

        stop(&mut harness.world, gallery, StopReason::LuaSuccess, false);

        assert!(
            harness
                .world
                .get::<ReviveOverride>(harness.scene())
                .is_none()
        );
    }

    #[test]
    fn progress_events_reach_the_control_group_and_coalesce_the_info_notify() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);
        harness.sequence();
        harness.drain();
        let stages = vec![0, 10, 20];
        let world = &mut harness.world;
        init_progress(world, gallery, "score", stages, 0, 1, ScoreType::Degrade).unwrap();

        add_progress_score(&mut harness.world, gallery, "score", 15).unwrap();
        add_progress_score(&mut harness.world, gallery, "score", 10).unwrap();
        harness.settle();

        assert_eq!(harness.sequence(), ["9 79 1 1", "9 81 0 0"]);
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        assert_eq!(infos.len(), 1);
        let info = infos[0].1.gallery_info.clone().unwrap();
        assert_eq!(info.progress_info_list[0].progress, 20);
        assert_eq!(info.progress_info_list[0].progress_stage_list, [0, 10, 20]);
    }

    #[test]
    fn a_second_progress_with_the_same_key_is_refused() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness, TIMED);
        let world = &mut harness.world;
        init_progress(world, gallery, "k", vec![0, 5], 0, 0, ScoreType::Degrade).unwrap();

        let again = init_progress(world, gallery, "k", vec![0, 5], 0, 0, ScoreType::Degrade);

        assert_eq!(again, Err(Retcode::FAIL));
    }

    fn make_home(harness: &mut Harness) {
        let scene = harness.scene();
        harness.world.get_mut::<SceneRoot>(scene).unwrap().kind = SceneKind::HomeWorld;
    }

    fn base_def(kind: GalleryKind) -> GalleryKindDef {
        GalleryKindDef {
            kind,
            init: |_, _| Ok(()),
            can_start: None,
            on_start: None,
            on_stop: None,
            on_player_enter: None,
            fill_info: None,
            settle_detail: None,
            update_score: None,
            on_avatar_died: None,
        }
    }

    #[test]
    fn a_home_gallery_starts_for_the_given_players_with_the_given_owner() {
        let mut harness = Harness::new();
        harness.load_control_group();
        make_home(&mut harness);
        let scene = harness.scene();

        let gallery = start_home(&mut harness.world, scene, HOME, vec![OWNER], OWNER).unwrap();

        let held = harness.world.get::<Gallery>(gallery).unwrap();
        assert_eq!((held.owner, held.players.clone()), (OWNER, vec![OWNER]));
        assert!(matches!(held.stage, GalleryStage::Started { .. }));
    }

    #[test]
    fn a_home_gallery_is_refused_outside_a_home_or_beside_a_running_gallery() {
        let mut harness = Harness::new();
        let scene = harness.scene();

        let outside = start_home(&mut harness.world, scene, HOME, vec![OWNER], OWNER);
        started(&mut harness, TIMED);
        make_home(&mut harness);
        let beside = start_home(&mut harness.world, scene, HOME, vec![OWNER], OWNER);
        let unlisted_owner = start_home(&mut harness.world, scene, HOME, vec![GUEST], OWNER);

        for refused in [outside, beside, unlisted_owner] {
            assert_eq!(refused.unwrap_err().retcode(), Retcode::FAIL);
        }

        assert!(find(&harness.world, scene, HOME).is_none());
        assert!(start(&mut harness.world, scene, PREPARED).is_err());
    }

    #[test]
    fn a_home_start_refuses_a_non_home_kind_and_an_owner_outside_the_players_or_scene() {
        let mut harness = Harness::new();
        harness.load_control_group();
        make_home(&mut harness);
        let scene = harness.scene();
        let stranger = Uid(99);

        let world_kind = start_home(&mut harness.world, scene, TIMED, vec![OWNER], OWNER);
        let unlisted_owner = start_home(&mut harness.world, scene, HOME, vec![GUEST], OWNER);
        let absent_owner = start_home(&mut harness.world, scene, HOME, vec![stranger], stranger);

        for refused in [world_kind, unlisted_owner, absent_owner] {
            assert_eq!(refused.unwrap_err().retcode(), Retcode::FAIL);
        }

        assert!(start_home(&mut harness.world, scene, HOME, vec![OWNER], OWNER).is_ok());
    }

    #[test]
    fn a_missing_gallery_row_is_refused_with_fail() {
        let mut harness = Harness::new();
        let scene = harness.scene();

        let refused = start(&mut harness.world, scene, GalleryId(424242)).unwrap_err();

        assert_eq!(refused.retcode(), Retcode::FAIL);
    }

    #[test]
    fn a_kind_that_cannot_start_refuses_the_start() {
        let mut harness = Harness::new();
        let def = GalleryKindDef {
            can_start: Some(|_, _| false),
            ..base_def(GalleryKind::General)
        };

        kinds::register_gallery_kind(&mut harness.world, def);
        let scene = harness.scene();

        let refused = start(&mut harness.world, scene, TIMED).unwrap_err();

        assert_eq!(refused.retcode(), Retcode::FAIL);
        assert!(find(&harness.world, scene, TIMED).is_none());
    }

    #[test]
    fn a_player_entering_the_scene_reaches_its_running_galleries_kinds() {
        let mut harness = Harness::new();
        let def = GalleryKindDef {
            on_player_enter: Some(|world, gallery, uid| {
                let id = world.get::<Gallery>(gallery).unwrap().id;
                let line = format!("enter {} {}", id.0, uid.0);
                world.resource_mut::<Sequence>().0.push(line);
            }),
            ..base_def(GalleryKind::General)
        };

        kinds::register_gallery_kind(&mut harness.world, def);
        started(&mut harness, TIMED);
        harness.sequence();

        harness.add_guest();

        assert!(harness.sequence().contains(&"enter 1001 2".to_owned()));
    }
}
