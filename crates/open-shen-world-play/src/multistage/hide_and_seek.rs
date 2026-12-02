//! Official `HideAndSeekMultistagePlay`, started by the scene half of `initHideAndSeekPlay`.

use std::collections::{BTreeMap, BTreeSet};
use std::iter;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::multistage_play_info::Detail;
use open_shen_proto::game::{
    HideAndSeekPlayerBattleInfo, HideAndSeekPlayerReadyNotify, HideAndSeekPlayerSetAvatarNotify,
    HideAndSeekStageInfo, HideAndSeekStageType, HideAndSeekV4PlayerBattleInfo,
    HideAndSeekV4StageInfo, MultistagePlayInfo,
};
use open_shen_resources::{HideAndSeekCamp, HideAndSeekSlot, HideAndSeekTables};
use open_shen_types::{ConfigId, GroupId, SceneId, Uid};
use open_shen_world_group::dynamic::{Unload, register_dynamic_group, unregister_dynamic_group};
use open_shen_world_group::find_or_load_group;
use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene, scene_entity};
use open_shen_world_scene::team::{SingleAvatarMode, grow_field};
use tracing::warn;

use super::{MultistageKind, MultistagePlay, SceneMultistagePlays, char_amusement};
use crate::error::PlayError;
use crate::events::{Disappearance, HideAndSeekDisappeared, HideAndSeekEnded, HideAndSeekEntered};
use crate::gallery::{self, GalleryId, StopReason};

/// Official `proto::HideAndSeekStageType`; a new play sits at `Game` until its first stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideAndSeekStage {
    Prepare = 0,
    Pick = 1,
    Game = 2,
    Hide = 3,
    Seek = 4,
    Settle = 5,
}

impl HideAndSeekStage {
    /// Official `initStage`'s step; none past `Settle`.
    const fn next(self) -> Option<Self> {
        match self {
            Self::Game => Some(Self::Prepare),
            Self::Prepare => Some(Self::Pick),
            Self::Pick => Some(Self::Hide),
            Self::Hide => Some(Self::Seek),
            Self::Seek => Some(Self::Settle),
            Self::Settle => None,
        }
    }

    /// Its `durationList` slot; `Game` has none.
    const fn duration_slot(self) -> Option<usize> {
        match self {
            Self::Prepare => Some(0),
            Self::Pick => Some(1),
            Self::Hide => Some(2),
            Self::Seek => Some(3),
            Self::Settle => Some(4),
            Self::Game => None,
        }
    }

    /// The 7.2 client's v4 stage type; it has no hide stage, so hide shows as the seek.
    const fn v4_stage_type(self) -> u32 {
        match self {
            Self::Game | Self::Prepare => 36,
            Self::Pick => 37,
            Self::Hide | Self::Seek => 38,
            Self::Settle => 39,
        }
    }
}

/// The 7.2 client's `MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK_V4`: its pick page reads nothing else.
const V4_PLAY_TYPE: u32 = 16;

/// Official `onSetHideAndSeekReady`: what is left of the stage once every player is ready.
const READY_CUT_S: u32 = 5;

/// The gate's name for the 7.2 manifest, the one client whose page reads only the v4 info.
const V72_PROTOCOL: &str = "v72";

/// Which hide and seek info a client reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InfoShape {
    V4,
    /// Official 3.4 `hide_and_seek_info` under play type 3.
    Classic,
}

impl InfoShape {
    /// A session the gate named another version reads the 3.4 info; an unnamed one is 7.2's.
    pub(super) fn of(world: &World, uid: Uid) -> Self {
        let player = world.resource::<PlayerIndex>().get(uid);
        let version = player.and_then(|player| world.get::<ProtocolVersion>(player));
        match version {
            Some(named) if !named.0.is_empty() && named.0 != V72_PROTOCOL => Self::Classic,
            _ => Self::V4,
        }
    }
}

/// Official `hunter_slot_skill_map_` and `hider_slot_skill_map_`, in `PERSONAL` slot order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickedSkills {
    pub hunter: [Option<u32>; 3],
    pub prey: [Option<u32>; 3],
}

impl PickedSkills {
    pub fn camp(&self, camp: HideAndSeekCamp) -> Option<&[Option<u32>; 3]> {
        match camp {
            HideAndSeekCamp::Hunter => Some(&self.hunter),
            HideAndSeekCamp::Prey => Some(&self.prey),
            _ => None,
        }
    }

    fn camp_mut(&mut self, camp: HideAndSeekCamp) -> Option<&mut [Option<u32>; 3]> {
        match camp {
            HideAndSeekCamp::Hunter => Some(&mut self.hunter),
            HideAndSeekCamp::Prey => Some(&mut self.prey),
            _ => None,
        }
    }

    /// Official's merge: each slot `picked` names replaces the held one.
    fn take(&mut self, picked: Self) {
        let slots = self.hunter.iter_mut().chain(&mut self.prey);
        for (held, new) in slots.zip(picked.hunter.into_iter().chain(picked.prey)) {
            if new.is_some() {
                *held = new;
            }
        }
    }

    /// Each slot's held skill, else the v4 table's default, else 0.
    fn shown(&self, tables: &HideAndSeekTables, camp: HideAndSeekCamp) -> Vec<u32> {
        let held = self.camp(camp).copied().unwrap_or_default();
        let slots = held.into_iter().zip(HideAndSeekSlot::PERSONAL);
        slots
            .map(|(held, slot)| held.or_else(|| tables.v4_default_skill(camp, slot)))
            .map(|skill| skill.unwrap_or(0))
            .collect()
    }
}

/// What official `initHideAndSeekPlay` hands `createPlay`; only a match id records the score.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HideAndSeekStart {
    pub map_id: u32,
    pub activity_id: u32,
    /// Registers the map's group, as official's world owner does.
    pub owner: Uid,
    pub hunter: Uid,
    pub players: BTreeSet<Uid>,
    /// The general match a matched start came from, 0 for any other start.
    pub match_id: u32,
}

#[derive(Component, Clone, Debug)]
pub struct HideAndSeekPlay {
    pub map_id: u32,
    pub gallery_id: GalleryId,
    pub activity_id: u32,
    pub hunter: Uid,
    /// Born order: the hunter takes transport point 0, the hiders 1.. in uid order.
    pub hiders: BTreeMap<Uid, u32>,
    /// Official `enter_uid_set_`: players whose transfer into the scene finished.
    pub entered: BTreeSet<Uid>,
    pub stage: HideAndSeekStage,
    /// Official `ready_uid_set_`.
    pub ready: BTreeSet<Uid>,
    /// 7.2 v4 skill ids; custom, official keeps them in each player's activity.
    pub skills: BTreeMap<Uid, PickedSkills>,
    /// Official `match_id_`, from the start.
    pub match_id: u32,
    /// Official `punish_uid_set_`: each banned once per play.
    pub punished: BTreeSet<Uid>,
    /// Official `seek_start_time_`, unix seconds; 0 before the seek.
    seek_start_s: u32,
    /// Official `player_disconnect_map_`: unix seconds of each unreturned disconnect.
    disconnected: BTreeMap<Uid, u32>,
    /// Official `player_disappear_map_`: seconds of the seek each returned player missed.
    away_s: BTreeMap<Uid, u32>,
    /// Seconds of the prepare, pick, hide, seek and settle stages.
    durations: [u32; 5],
    /// Config ids of the map group's born points, the hunter's first.
    transport_points: Vec<u32>,
    owner: Uid,
}

impl HideAndSeekPlay {
    /// Official `is_record_score_`, which no GM start here asks for.
    pub fn records_score(&self) -> bool {
        self.match_id != 0
    }

    /// Official `getPreyUidvec`.
    pub fn prey_uids(&self) -> Vec<Uid> {
        self.entered
            .iter()
            .copied()
            .filter(|uid| *uid != self.hunter)
            .collect()
    }

    /// Official `getPlayerCamp`.
    pub fn camp(&self, uid: Uid) -> Option<HideAndSeekCamp> {
        if uid == self.hunter {
            Some(HideAndSeekCamp::Hunter)
        } else if self.hiders.contains_key(&uid) {
            Some(HideAndSeekCamp::Prey)
        } else {
            None
        }
    }

    /// Official `updatePlayerDisappear`: the seek time a returning player missed.
    fn count_away(&mut self, uid: Uid, now_s: u32) {
        let Some(since_s) = self.disconnected.remove(&uid) else {
            return;
        };
        if self.seek_start_s == 0 {
            return;
        }

        let missed_s = now_s.saturating_sub(since_s.max(self.seek_start_s));
        let away_s = self.away_s.entry(uid).or_default();
        *away_s = away_s.saturating_add(missed_s);
    }

    fn born_index(&self, uid: Uid) -> Option<u32> {
        if uid == self.hunter {
            Some(0)
        } else {
            self.hiders.get(&uid).copied()
        }
    }
}

/// Official `initHideAndSeekPlay` from the group registration on, then its first stage.
pub fn start(
    world: &mut World,
    play_index: u32,
    start: HideAndSeekStart,
) -> Result<Entity, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let map = data
        .activity()
        .hide_and_seek
        .maps
        .get(start.map_id)
        .ok_or(PlayError::MultistageRefused("unknown hide and seek map"))?;
    let scene = scene_entity(world, map.scene_id).ok_or(PlayError::MultistageRefused(
        "hide and seek scene not spawned",
    ))?;
    if !(2..=4).contains(&start.players.len()) {
        return Err(PlayError::MultistageRefused(
            "hide and seek takes 2 to 4 players",
        ));
    }
    let (scene_id, group) = (map.scene_id, map.group_id);
    if register_dynamic_group(world, start.owner, scene_id, group, 1).is_err() {
        return Err(PlayError::MultistageRefused(
            "hide and seek group not registered",
        ));
    }
    let made = spawn_play(world, scene, play_index, &start, map);
    if made.is_err() {
        unregister_dynamic_group(world, start.owner, scene_id, group, Unload::Now);
    }
    made
}

fn spawn_play(
    world: &mut World,
    scene: Entity,
    play_index: u32,
    start: &HideAndSeekStart,
    map: &open_shen_resources::HideAndSeekMapRow,
) -> Result<Entity, PlayError> {
    let group = map.group_id;
    if find_or_load_group(world, scene, group).is_none() {
        return Err(PlayError::MultistageRefused(
            "hide and seek group not loaded",
        ));
    }
    let durations: [u32; 5] = map
        .duration_list
        .as_slice()
        .try_into()
        .map_err(|_| PlayError::MultistageRefused("hide and seek map needs five durations"))?;
    if !start.players.contains(&start.hunter) {
        return Err(PlayError::MultistageRefused("hunter is not a player"));
    }
    super::claim_key(world, scene, group, play_index, &start.players)?;
    let kind = MultistageKind::HideAndSeek;
    let play = super::spawn(world, scene, group, play_index, kind, start.players.clone());
    let hiders = start
        .players
        .iter()
        .filter(|uid| **uid != start.hunter)
        .zip(1..)
        .map(|(uid, born)| (*uid, born))
        .collect();
    world.entity_mut(play).insert(HideAndSeekPlay {
        map_id: map.id,
        gallery_id: GalleryId(map.gallery_id),
        activity_id: start.activity_id,
        hunter: start.hunter,
        hiders,
        entered: BTreeSet::new(),
        stage: HideAndSeekStage::Game,
        ready: BTreeSet::new(),
        skills: BTreeMap::new(),
        match_id: start.match_id,
        punished: BTreeSet::new(),
        seek_start_s: 0,
        disconnected: BTreeMap::new(),
        away_s: BTreeMap::new(),
        durations,
        transport_points: map.transport_point_list.clone(),
        owner: start.owner,
    });
    enter_single_avatar(world);
    let idle = char_amusement::IDLE;
    if let Err(error) = super::start_stage(world, play, 0, idle, "", &BTreeMap::new()) {
        super::drop_play(world, play);
        return Err(error);
    }
    Ok(play)
}

/// Official `setSceneTeamSingeAvatar(true)`: each player's next entry fields one avatar.
fn enter_single_avatar(world: &mut World) {
    world.insert_resource(SingleAvatarMode(true));
}

/// Official `setSceneTeamSingeAvatar(false)`; custom: fields grow back, no end transfer is built.
fn leave_single_avatar(world: &mut World) {
    world.insert_resource(SingleAvatarMode(false));
    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        let team = world
            .get::<ActiveTeam>(player)
            .map(|team| team.avatars.clone())
            .unwrap_or_default();
        grow_field(world, player, &team);
    }
}

/// Official `findPlay<HideAndSeekMultistagePlay>(group, play_index)`.
pub fn find(world: &World, scene: Entity, group: GroupId, play_index: u32) -> Option<Entity> {
    super::find(world, scene, group, play_index)
        .filter(|play| world.get::<HideAndSeekPlay>(*play).is_some())
}

/// The scene's play running `gallery_id`, official's gallery-held group and play index lookup.
pub(crate) fn of_gallery(world: &World, scene: Entity, gallery_id: GalleryId) -> Option<Entity> {
    let plays = world.get::<SceneMultistagePlays>(scene)?;
    plays.0.values().copied().find(|play| {
        world
            .get::<HideAndSeekPlay>(*play)
            .is_some_and(|held| held.gallery_id == gallery_id)
    })
}

/// Official `onSelectHideAndSeekAvatar`'s check: an avatar is picked only in the pick stage.
pub fn picking(world: &World, play: Entity) -> bool {
    world
        .get::<HideAndSeekPlay>(play)
        .is_some_and(|held| held.stage == HideAndSeekStage::Pick)
}

/// Official `onSelectHideAndSeekAvatar`'s notify, once the team holds the picked avatar.
pub fn set_avatar(world: &mut World, play: Entity, uid: Uid, avatar_id: u32, costume_id: u32) {
    let Some(scene) = world.get::<MultistagePlay>(play).map(|base| base.scene) else {
        return;
    };
    let notify = HideAndSeekPlayerSetAvatarNotify {
        avatar_id,
        uid: uid.0,
        costume_id,
        ..HideAndSeekPlayerSetAvatarNotify::default()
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

/// Official `onSetHideAndSeekReady`: the scene hears each new ready, the last cuts the stage.
pub fn set_ready(world: &mut World, play: Entity, uid: Uid) -> Result<(), PlayError> {
    let base = world
        .get::<MultistagePlay>(play)
        .ok_or(PlayError::MultistageRefused("no play"))?;
    if !base.players.contains(&uid) {
        return Err(PlayError::MultistageRefused(
            "not in the hide and seek play",
        ));
    }
    let (scene, players) = (base.scene, base.players.len());

    let mut held = world
        .get_mut::<HideAndSeekPlay>(play)
        .ok_or(PlayError::MultistageRefused("no hide and seek play"))?;
    if !held.ready.insert(uid) {
        return Ok(());
    }
    let all_ready = held.ready.len() == players;
    let notify = HideAndSeekPlayerReadyNotify {
        uid_list: held.ready.iter().map(|uid| uid.0).collect(),
        ..HideAndSeekPlayerReadyNotify::default()
    };

    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
    if all_ready {
        cut_stage(world, play, scene);
    }

    Ok(())
}

/// Official `onHideAndSeekSelectSkillReq` on 7.2 v4 ids: the hunter's three, then the hider's.
pub fn select_skills(
    world: &mut World,
    play: Entity,
    uid: Uid,
    skill_ids: &[u32],
) -> Result<Vec<u32>, PlayError> {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().hide_and_seek;
    let picked = sort_picks(tables, skill_ids)?;

    let mut held = world
        .get_mut::<HideAndSeekPlay>(play)
        .ok_or(PlayError::MultistageRefused("no hide and seek play"))?;
    if held.camp(uid).is_none() {
        return Err(PlayError::MultistageRefused(
            "not in the hide and seek play",
        ));
    }
    let skills = held.skills.entry(uid).or_default();
    skills.take(picked);
    let skills = *skills;

    super::notify_stage(world, play);

    let mut answer = skills.shown(tables, HideAndSeekCamp::Hunter);
    answer.extend(skills.shown(tables, HideAndSeekCamp::Prey));
    Ok(answer)
}

/// Official's sort into each camp's slots; another camp's skill is skipped.
fn sort_picks(tables: &HideAndSeekTables, skill_ids: &[u32]) -> Result<PickedSkills, PlayError> {
    let mut picked = PickedSkills::default();
    for &id in skill_ids {
        let skill = tables
            .v4_skills
            .get(id)
            .ok_or(PlayError::MultistageRefused("unknown hide and seek skill"))?;
        let slot = HideAndSeekSlot::PERSONAL
            .iter()
            .position(|slot| *slot == skill.skill_sub_category);
        let (Some(slots), Some(slot)) = (picked.camp_mut(skill.skill_category), slot) else {
            continue;
        };
        if slots[slot].replace(id).is_some() {
            return Err(PlayError::MultistageRefused(
                "two hide and seek skills for one slot",
            ));
        }
    }

    Ok(picked)
}

/// The stage ends `READY_CUT_S` from now unless it would end sooner anyway.
fn cut_stage(world: &mut World, play: Entity, scene: Entity) {
    let now_s = gallery::scene_s(world, scene);
    let Some(base) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let cut_s = now_s.saturating_sub(base.begin_s) + READY_CUT_S;
    if base.duration_s <= cut_s {
        return;
    }

    super::rewrite_stage_time(world, play, READY_CUT_S);
    if let Some(mut base) = world.get_mut::<MultistagePlay>(play) {
        base.duration_s = cut_s;
    }
    super::notify_stage(world, play);
}

/// Official `initStage`: the next own stage, with its map duration.
pub(super) fn init_stage(
    world: &mut World,
    play: Entity,
    duration_s: &mut u32,
) -> Result<(), PlayError> {
    let mut held = world
        .get_mut::<HideAndSeekPlay>(play)
        .ok_or(PlayError::MultistageRefused("no hide and seek play"))?;
    let next = held.stage.next().ok_or(PlayError::MultistageRefused(
        "hide and seek is past its settle",
    ))?;
    held.stage = next;
    if let Some(slot) = next.duration_slot() {
        *duration_s = held.durations[slot];
    }
    Ok(())
}

pub(super) fn stage_code(world: &World, play: Entity) -> Option<u32> {
    world
        .get::<HideAndSeekPlay>(play)
        .map(|held| held.stage as u32)
}

/// Official `onStageStart`.
pub(super) fn on_stage_start(world: &mut World, play: Entity) {
    let Some(held) = world.get::<HideAndSeekPlay>(play).cloned() else {
        return;
    };
    let Some(base) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (scene, group, players) = (base.scene, base.group, base.players.clone());
    match held.stage {
        HideAndSeekStage::Prepare => {
            for uid in players {
                transfer_to_born(world, scene, group, &held, uid);
            }
        }
        HideAndSeekStage::Hide => {
            let players = players.into_iter().collect();
            if let Err(error) = gallery::start_for(world, scene, held.gallery_id, players) {
                warn!(
                    "hide and seek gallery {} not started: {error}",
                    held.gallery_id.0
                );
            }
        }
        HideAndSeekStage::Seek => {
            let now_s = now_s(world);
            if let Some(mut held) = world.get_mut::<HideAndSeekPlay>(play) {
                held.seek_start_s = now_s;
            }
        }
        _ => {}
    }
}

/// Official `transferPlayer`: to the group point at `transportPointList[born index]`.
fn transfer_to_born(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    held: &HideAndSeekPlay,
    uid: Uid,
) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        warn!("hide and seek player {uid} is not in the world, not moved");
        return;
    };
    let point = held
        .born_index(uid)
        .and_then(|born| held.transport_points.get(born as usize))
        .and_then(|config| gallery::revive::point(world, scene, group, ConfigId(*config)));
    let (Some((pos, rot)), Some(scene_id)) = (point, scene_id_of(world, scene)) else {
        warn!("hide and seek born point of {uid} not found, not moved");
        return;
    };
    let dest = TransferDest::Pos {
        scene_id,
        pos,
        rot: Some(rot),
    };
    if let Err(code) = begin_transfer(world, player, dest, TransferReason::HideAndSeek) {
        warn!("hide and seek transfer of {uid} refused: {code:?}");
    }
}

fn scene_id_of(world: &World, scene: Entity) -> Option<SceneId> {
    world.get::<SceneRoot>(scene).map(|root| root.id)
}

/// Official `onStageEnd`: only a success moves on.
pub(super) fn on_stage_end(world: &mut World, play: Entity, success: bool) {
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    if !success {
        return;
    }
    let can_continue = held.entered.len() > 1 && held.entered.contains(&held.hunter);
    let stage = held.stage;
    match stage {
        HideAndSeekStage::Hide if !can_continue => super::end(world, play, false),
        HideAndSeekStage::Prepare | HideAndSeekStage::Pick | HideAndSeekStage::Hide => {
            next_stage(world, play);
        }
        HideAndSeekStage::Seek => {
            report_disappeared(world, play);
            stop_gallery(world, play);
            next_stage(world, play);
        }
        HideAndSeekStage::Settle => super::end(world, play, true),
        HideAndSeekStage::Game => {}
    }
}

fn next_stage(world: &mut World, play: Entity) {
    let idle = char_amusement::IDLE;
    if let Err(error) = super::start_stage(world, play, 0, idle, "", &BTreeMap::new()) {
        warn!("hide and seek stage not started: {error}");
    }
}

/// Official `tryEndHideAndSeekGallery`.
fn stop_gallery(world: &mut World, play: Entity) {
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    let Some(scene) = world.get::<MultistagePlay>(play).map(|base| base.scene) else {
        return;
    };
    if let Some(running) = gallery::find(world, scene, held.gallery_id) {
        gallery::stop(world, running, StopReason::None, false);
    }
}

/// Official `onEnd`.
pub(super) fn on_end(world: &mut World, play: Entity) {
    stop_gallery(world, play);
    leave_single_avatar(world);
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    let owner = held.owner;
    let Some(base) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (scene, group, play_index) = (base.scene, base.group, base.play_index);
    if let Some(scene_id) = scene_id_of(world, scene) {
        unregister_dynamic_group(world, owner, scene_id, group, Unload::Now);
    }
    emit(world, HideAndSeekEnded { owner, play_index });
}

/// Custom: official `onGroupRemove` only calls `onClear`; this also frees the owner's activity.
pub(super) fn on_drop(world: &mut World, play: Entity) {
    let Some(owner) = world.get::<HideAndSeekPlay>(play).map(|held| held.owner) else {
        return;
    };
    let Some(play_index) = world
        .get::<MultistagePlay>(play)
        .map(|base| base.play_index)
    else {
        return;
    };

    leave_single_avatar(world);
    emit(world, HideAndSeekEnded { owner, play_index });
}

/// Official `toClient`; the 7.2 client reads the v4 info with its own play and stage types.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo, shape: InfoShape) {
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    let battle_info_map = battle_info_map(world, play, held, shape);
    if shape == InfoShape::Classic {
        let detail = HideAndSeekStageInfo {
            stage_type: HideAndSeekStageType(held.stage as i32),
            hunter_uid: held.hunter.0,
            hider_uid_list: held.hiders.keys().map(|uid| uid.0).collect(),
            map_id: held.map_id,
            is_record_score: held.records_score(),
            battle_info_map: battle_info_map
                .into_iter()
                .map(|(uid, info)| (uid, classic_battle_info(info)))
                .collect(),
            ..HideAndSeekStageInfo::default()
        };
        info.detail = Some(Detail::HideAndSeekInfo(detail));
        return;
    }

    let detail = HideAndSeekV4StageInfo {
        hunter_uid: held.hunter.0,
        hider_uid_list: held.hiders.keys().map(|uid| uid.0).collect(),
        map_id: held.map_id,
        is_record_score: held.records_score(),
        battle_info_map,
        ..HideAndSeekV4StageInfo::default()
    };
    info.play_type = V4_PLAY_TYPE;
    info.stage_type = held.stage.v4_stage_type();
    info.detail = Some(Detail::HideAndSeekV4Info(detail));
}

/// Official `fillInBattleInfo`: the hunter's, then each hider's; empty for one off the scene.
fn battle_info_map(
    world: &World,
    play: Entity,
    held: &HideAndSeekPlay,
    shape: InfoShape,
) -> BTreeMap<u32, HideAndSeekV4PlayerBattleInfo> {
    let on_scene = world
        .get::<MultistagePlay>(play)
        .map(|base| players_in_scene(world, base.scene))
        .unwrap_or_default();
    let camps = iter::once((held.hunter, HideAndSeekCamp::Hunter))
        .chain(held.hiders.keys().map(|uid| (*uid, HideAndSeekCamp::Prey)));

    let mut infos = BTreeMap::new();
    for (uid, camp) in camps {
        let info = if on_scene.contains(&uid) {
            battle_info(world, held, uid, camp, shape)
        } else {
            HideAndSeekV4PlayerBattleInfo::default()
        };
        infos.insert(uid.0, info);
    }

    infos
}

/// Official `fill{Hunter,Hider}BattleInfo`; the 3.4 info shows each slot's 3.4 default.
fn battle_info(
    world: &World,
    held: &HideAndSeekPlay,
    uid: Uid,
    camp: HideAndSeekCamp,
    shape: InfoShape,
) -> HideAndSeekV4PlayerBattleInfo {
    let player = world.resource::<PlayerIndex>().get(uid);
    let team = player.and_then(|player| world.get::<ActiveTeam>(player));
    let Some(avatar) = team.map(|team| team.current) else {
        return HideAndSeekV4PlayerBattleInfo::default();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().hide_and_seek;
    let skill_list = match shape {
        InfoShape::V4 => {
            let picked = held.skills.get(&uid).copied().unwrap_or_default();
            picked.shown(tables, camp)
        }
        InfoShape::Classic => HideAndSeekSlot::PERSONAL
            .map(|slot| {
                tables
                    .default_skill(held.activity_id, camp, slot)
                    .unwrap_or(0)
            })
            .to_vec(),
    };

    HideAndSeekV4PlayerBattleInfo {
        skill_list,
        avatar_id: world
            .get::<Avatar>(avatar)
            .map_or(0, |held| held.avatar_id.0),
        costume_id: world
            .get::<AvatarSceneInfo>(avatar)
            .map_or(0, |shown| shown.0.costume_id),
        is_ready: held.ready.contains(&uid),
        ..HideAndSeekV4PlayerBattleInfo::default()
    }
}

fn classic_battle_info(info: HideAndSeekV4PlayerBattleInfo) -> HideAndSeekPlayerBattleInfo {
    HideAndSeekPlayerBattleInfo {
        skill_list: info.skill_list,
        avatar_id: info.avatar_id,
        is_ready: info.is_ready,
        costume_id: info.costume_id,
        ..HideAndSeekPlayerBattleInfo::default()
    }
}

/// Official `LeaveWorldReason` past `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveWorldReason {
    Logout,
    BackMyWorld,
    KickByOwner,
}

/// Official `onPlayerLeaveWorld`'s `tryPunishQuitPlayer`: whom an entered player's leave bans.
pub fn quit_punish(world: &mut World, uid: Uid, reason: LeaveWorldReason) -> Option<(Uid, u32)> {
    let mut plays = world.query::<(Entity, &HideAndSeekPlay)>();
    let (play, held) = plays
        .iter(world)
        .find(|(_, held)| held.entered.contains(&uid))?;
    if !held.records_score() || held.punished.contains(&held.owner) {
        return None;
    }

    let target = match reason {
        LeaveWorldReason::KickByOwner => held.owner,
        LeaveWorldReason::Logout | LeaveWorldReason::BackMyWorld => uid,
    };
    let match_id = held.match_id;
    // Official marks the target punished only once `findOnlinePlayer` finds it.
    world.resource::<PlayerIndex>().get(target)?;

    let mut held = world.get_mut::<HideAndSeekPlay>(play)?;
    held.punished.insert(target).then_some((target, match_id))
}

/// Official `onPlayerDisconnect`: the time a play's player lost its connection.
pub fn on_disconnect(world: &mut World, uid: Uid) {
    let now_s = now_s(world);
    let mut plays = world.query::<&mut HideAndSeekPlay>();
    for mut held in plays.iter_mut(world) {
        if held.camp(uid).is_some() {
            held.disconnected.insert(uid, now_s);
        }
    }
}

fn now_s(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.0 / 1000).unwrap_or(u32::MAX)
}

/// Official `doPlayerDisappearPunish`'s pick of a matched play; the game seam bans them.
fn report_disappeared(world: &mut World, play: Entity) {
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    let Some(base) = world.get::<MultistagePlay>(play) else {
        return;
    };
    if !held.records_score() {
        return;
    }

    let on_scene = players_in_scene(world, base.scene);
    let mut players = Vec::new();
    for uid in &base.players {
        if !on_scene.contains(uid) || held.punished.contains(uid) {
            continue;
        }
        if held.disconnected.contains_key(uid) {
            players.push((*uid, Disappearance::Disconnected));
            continue;
        }
        match held.away_s.get(uid) {
            Some(&secs) if secs > 0 => players.push((*uid, Disappearance::Away { secs })),
            _ => {}
        }
    }
    if players.is_empty() {
        return;
    }

    let disappeared = HideAndSeekDisappeared {
        activity_id: held.activity_id,
        match_id: held.match_id,
        players,
    };
    emit(world, disappeared);
}

/// Official `onPostEnterScene`, a same-scene transfer included.
pub(crate) fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return;
    };
    let plays: Vec<Entity> = plays.0.values().copied().collect();
    let now_s = now_s(world);
    for play in plays {
        let Some(mut held) = world.get_mut::<HideAndSeekPlay>(play) else {
            continue;
        };
        let Some(camp) = held.camp(event.uid) else {
            continue;
        };
        held.count_away(event.uid, now_s);
        if held.entered.contains(&event.uid) {
            super::notify_stage(world, play);
            continue;
        }
        if matches!(held.stage, HideAndSeekStage::Hide | HideAndSeekStage::Seek) {
            warn!(
                "hide and seek player {} entered late, not counted",
                event.uid
            );
            continue;
        }
        held.entered.insert(event.uid);
        let entered = HideAndSeekEntered {
            uid: event.uid,
            activity_id: held.activity_id,
            camp,
        };
        emit(world, entered);
        super::notify_stage(world, play);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::multistage_play_info::Detail;
    use open_shen_proto::game::{
        HideAndSeekPlayerReadyNotify, HideAndSeekPlayerSetAvatarNotify,
        HideAndSeekV4PlayerBattleInfo, MultistagePlayEndNotify, MultistagePlayInfoNotify,
    };
    use open_shen_world_group::dynamic::DynamicGroups;
    use open_shen_world_group::find_group;
    use open_shen_world_group::load::{UnloadReason, unload_group};

    use super::*;
    use crate::events::{HideAndSeekEnded, HideAndSeekEntered};
    use crate::gallery::{self, Gallery, GalleryStage};
    use crate::multistage::{self, MultistagePlay};
    use crate::testing::*;

    const THIRD: Uid = Uid(3);

    fn round(hunter: Uid, players: &[Uid]) -> HideAndSeekStart {
        HideAndSeekStart {
            map_id: HIDE_MAP,
            activity_id: 5111,
            owner: OWNER,
            hunter,
            players: players.iter().copied().collect(),
            match_id: 0,
        }
    }

    fn single_avatar(harness: &Harness) -> bool {
        let mode = harness.world.get_resource::<SingleAvatarMode>();
        mode.is_some_and(|mode| mode.0)
    }

    fn held(harness: &Harness, play: Entity) -> HideAndSeekPlay {
        harness.world.get::<HideAndSeekPlay>(play).unwrap().clone()
    }

    fn last_info(harness: &mut Harness) -> MultistagePlayInfo {
        let sent = harness.sent::<MultistagePlayInfoNotify>();
        sent.last().unwrap().1.info.clone().unwrap()
    }

    /// Group 9 neither registered nor loaded: official's forced unload.
    fn assert_group_released(harness: &Harness) {
        let scene = harness.scene();
        let dynamic = harness.world.resource::<DynamicGroups>();
        assert!(!dynamic.holds(BIG_WORLD, CONTROL_GROUP));
        assert_eq!(find_group(&harness.world, scene, CONTROL_GROUP), None);
    }

    fn stage_lines(harness: &mut Harness) -> Vec<String> {
        let lines = harness.sequence();
        lines
            .into_iter()
            .filter(|line| line.contains("stage"))
            .collect()
    }

    #[test]
    fn start_refuses_an_unknown_map_too_few_players_or_a_hunter_outside_them() {
        let mut harness = Harness::with_dynamic_control_group();
        let world = &mut harness.world;

        let unknown = HideAndSeekStart {
            map_id: 1,
            ..round(OWNER, &[OWNER, GUEST])
        };
        assert!(start(world, 1, unknown).is_err());
        assert!(start(world, 1, round(OWNER, &[OWNER])).is_err());
        let five = [OWNER, GUEST, THIRD, Uid(4), Uid(5)];
        assert!(start(world, 1, round(OWNER, &five)).is_err());
        assert!(start(world, 1, round(THIRD, &[OWNER, GUEST])).is_err());
        harness.settle();
        let scene = harness.scene();
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), None);
        assert_group_released(&harness);
        assert!(!single_avatar(&harness));
    }

    #[test]
    fn a_matched_start_keeps_its_match_id_on_the_play() {
        let mut harness = Harness::new();
        let matched = HideAndSeekStart {
            match_id: 1001,
            ..round(GUEST, &[OWNER, GUEST])
        };

        let play = start(&mut harness.world, 1, matched).unwrap();

        assert_eq!(held(&harness, play).match_id, 1001);
    }

    fn matched_round(harness: &mut Harness) {
        harness.add_guest();
        let matched = HideAndSeekStart {
            match_id: 1001,
            ..round(OWNER, &[OWNER, GUEST, THIRD])
        };
        start(&mut harness.world, 1, matched).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
    }

    #[test]
    fn a_matched_play_bans_an_entered_leaver_once() {
        let mut harness = Harness::new();
        matched_round(&mut harness);
        let world = &mut harness.world;

        assert_eq!(quit_punish(world, THIRD, LeaveWorldReason::Logout), None);
        let back = quit_punish(world, GUEST, LeaveWorldReason::BackMyWorld);
        let again = quit_punish(world, GUEST, LeaveWorldReason::Logout);

        assert_eq!((back, again), (Some((GUEST, 1001)), None));
        let owner = quit_punish(world, OWNER, LeaveWorldReason::Logout);
        assert_eq!(owner, Some((OWNER, 1001)));
    }

    #[test]
    fn an_owner_s_kick_bans_the_owner_and_then_no_other_leaver() {
        let mut harness = Harness::new();
        matched_round(&mut harness);
        let world = &mut harness.world;

        let kick = quit_punish(world, GUEST, LeaveWorldReason::KickByOwner);
        let after = quit_punish(world, GUEST, LeaveWorldReason::Logout);

        assert_eq!((kick, after), (Some((OWNER, 1001)), None));
    }

    #[test]
    fn a_ban_target_gone_from_the_world_is_not_marked_punished() {
        let mut harness = Harness::new();
        matched_round(&mut harness);
        harness.leave(OWNER);
        let world = &mut harness.world;

        let kick = quit_punish(world, GUEST, LeaveWorldReason::KickByOwner);
        let logout = quit_punish(world, GUEST, LeaveWorldReason::Logout);

        assert_eq!((kick, logout), (None, Some((GUEST, 1001))));
    }

    #[test]
    fn an_unmatched_play_bans_nobody_and_shows_no_score() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);

        let leave = quit_punish(&mut harness.world, GUEST, LeaveWorldReason::Logout);

        assert_eq!(leave, None);
        assert!(!held(&harness, play).records_score());
    }

    /// A matched round of the owner hunting the guest, run to its seek.
    fn matched_seek(harness: &mut Harness) {
        harness.add_guest();
        let matched = HideAndSeekStart {
            match_id: 1001,
            ..round(OWNER, &[OWNER, GUEST])
        };
        start(&mut harness.world, 1, matched).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.advance(Duration::from_secs(10 + 70 + 40));
    }

    fn disconnect(harness: &mut Harness, uid: Uid) {
        on_disconnect(&mut harness.world, uid);
        harness.settle();
    }

    fn reconnect(harness: &mut Harness, uid: Uid) {
        harness.transfer(uid, BIG_WORLD);
    }

    #[test]
    fn a_matched_settle_lists_the_still_disconnected_and_the_seek_time_the_returned_missed() {
        let mut harness = Harness::new();
        matched_seek(&mut harness);

        harness.advance(Duration::from_secs(30));
        disconnect(&mut harness, GUEST);
        harness.advance(Duration::from_secs(70));
        reconnect(&mut harness, GUEST);
        disconnect(&mut harness, OWNER);
        harness.advance(Duration::from_secs(140));

        let disappeared = HideAndSeekDisappeared {
            activity_id: 5111,
            match_id: 1001,
            players: vec![
                (OWNER, Disappearance::Disconnected),
                (GUEST, Disappearance::Away { secs: 70 }),
            ],
        };
        assert_eq!(harness.events::<HideAndSeekDisappeared>(), [disappeared]);
    }

    #[test]
    fn a_disconnect_before_the_seek_misses_only_the_seek_and_one_back_before_it_nothing() {
        let mut harness = Harness::new();
        harness.add_guest();
        let matched = HideAndSeekStart {
            match_id: 1001,
            ..round(OWNER, &[OWNER, GUEST])
        };
        start(&mut harness.world, 1, matched).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        disconnect(&mut harness, OWNER);
        harness.advance(Duration::from_secs(10));
        reconnect(&mut harness, OWNER);
        disconnect(&mut harness, GUEST);

        harness.advance(Duration::from_secs(70 + 40 + 20));
        reconnect(&mut harness, GUEST);
        harness.advance(Duration::from_secs(220));

        let disappeared = HideAndSeekDisappeared {
            activity_id: 5111,
            match_id: 1001,
            players: vec![(GUEST, Disappearance::Away { secs: 20 })],
        };
        assert_eq!(harness.events::<HideAndSeekDisappeared>(), [disappeared]);
    }

    #[test]
    fn an_unmatched_or_banned_players_settle_lists_nobody() {
        let mut harness = Harness::new();
        harness.add_guest();
        start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.advance(Duration::from_secs(10 + 70 + 40));
        disconnect(&mut harness, GUEST);
        harness.advance(Duration::from_secs(240));
        assert!(harness.events::<HideAndSeekDisappeared>().is_empty());

        let mut banned = Harness::new();
        matched_seek(&mut banned);
        disconnect(&mut banned, GUEST);
        quit_punish(&mut banned.world, GUEST, LeaveWorldReason::Logout);
        banned.advance(Duration::from_secs(240));

        assert!(banned.events::<HideAndSeekDisappeared>().is_empty());
    }

    #[test]
    fn a_start_takes_born_order_and_opens_the_prepare_stage_moving_each_player_in_the_world() {
        let mut harness = Harness::new();
        harness.drain();
        harness.sequence();

        let play = start(&mut harness.world, 1, round(GUEST, &[OWNER, GUEST, THIRD])).unwrap();
        harness.settle();

        let scene = harness.scene();
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), Some(play));
        assert_eq!(
            multistage::find(&harness.world, scene, CONTROL_GROUP, 2),
            None
        );
        let held = held(&harness, play);
        assert_eq!(held.stage, HideAndSeekStage::Prepare);
        assert_eq!(held.hunter, GUEST);
        assert_eq!(held.hiders, BTreeMap::from([(OWNER, 1), (THIRD, 2)]));
        assert_eq!(held.gallery_id, HIDE_GALLERY);
        assert_eq!(held.match_id, 0);
        let base = harness.world.get::<MultistagePlay>(play).unwrap();
        assert_eq!((base.kind.code(), base.duration_s), (3, 10));
        let info = last_info(&mut harness);
        assert_eq!((info.play_type, info.stage_type), (16, 36));
        let Some(Detail::HideAndSeekV4Info(detail)) = info.detail else {
            panic!("a hide and seek play fills the v4 info");
        };
        assert_eq!(detail.hunter_uid, GUEST.0);
        assert_eq!(
            (detail.map_id, detail.hider_uid_list),
            (HIDE_MAP, vec![1, 3])
        );
        assert_eq!(stage_lines(&mut harness), ["9 stage 78 1 0 0 "]);
        let entering = harness.entering(OWNER).expect("the owner is moved");
        assert_eq!(entering.dest.pos, BORN_POINTS[1]);
    }

    #[test]
    fn the_info_carries_each_players_battle_info_and_an_empty_one_off_the_scene() {
        let mut harness = Harness::new();
        harness.add_guest();
        let guest = harness.player(GUEST);
        let avatar = harness.world.get::<ActiveTeam>(guest).unwrap().current;
        let mut shown = harness.world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
        shown.0.costume_id = 201;

        start(&mut harness.world, 1, round(GUEST, &[OWNER, GUEST, THIRD])).unwrap();
        harness.settle();

        let info = last_info(&mut harness);
        let Some(Detail::HideAndSeekV4Info(detail)) = info.detail else {
            panic!("a hide and seek play fills the v4 info");
        };
        let hunter = HideAndSeekV4PlayerBattleInfo {
            skill_list: V4_HUNTER_SKILLS.to_vec(),
            avatar_id: 10000001,
            costume_id: 201,
            ..HideAndSeekV4PlayerBattleInfo::default()
        };
        let hider = HideAndSeekV4PlayerBattleInfo {
            skill_list: V4_PREY_SKILLS.to_vec(),
            avatar_id: 10000001,
            ..HideAndSeekV4PlayerBattleInfo::default()
        };
        let expected = BTreeMap::from([
            (OWNER.0, hider),
            (GUEST.0, hunter),
            (THIRD.0, HideAndSeekV4PlayerBattleInfo::default()),
        ]);
        assert_eq!(detail.battle_info_map, expected);
    }

    #[test]
    fn a_lua_init_still_refuses_the_hide_and_seek_type() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();

        let made = multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            3,
            BTreeSet::from([OWNER, GUEST]),
            &BTreeMap::new(),
        );

        assert!(matches!(made, Err(PlayError::MultistageKind(3))));
    }

    #[test]
    fn prey_are_the_entered_players_but_the_hunter_and_camps_follow_identity() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(GUEST, &[OWNER, GUEST, THIRD])).unwrap();
        harness.settle();
        assert!(held(&harness, play).prey_uids().is_empty());

        harness.arrive(OWNER);
        harness.arrive(GUEST);

        let held = held(&harness, play);
        assert_eq!(held.entered, BTreeSet::from([OWNER, GUEST]));
        assert_eq!(held.prey_uids(), [OWNER]);
        assert_eq!(held.camp(GUEST), Some(HideAndSeekCamp::Hunter));
        assert_eq!(held.camp(OWNER), Some(HideAndSeekCamp::Prey));
        assert_eq!(held.camp(THIRD), Some(HideAndSeekCamp::Prey));
        assert_eq!(held.camp(Uid(9)), None);
    }

    #[test]
    fn a_full_round_runs_every_stage_on_its_timer_then_ends_the_play() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.drain();
        harness.sequence();
        let scene = harness.scene();

        harness.advance(Duration::from_secs(10));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Pick);
        assert_eq!(
            stage_lines(&mut harness),
            ["9 stage 78 1 1 0 ", "9 stage 63 1 1 1 "]
        );

        harness.advance(Duration::from_secs(70));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Hide);
        let started = harness.events::<crate::GalleryStarted>();
        assert_eq!(started.last().unwrap().gallery_id, HIDE_GALLERY);
        assert_eq!(started.last().unwrap().players, [OWNER, GUEST]);

        harness.advance(Duration::from_secs(40));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Seek);
        harness.sequence();

        harness.advance(Duration::from_secs(240));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Settle);
        let gallery = gallery::find(&harness.world, scene, HIDE_GALLERY);
        let stopped = gallery.and_then(|gallery| harness.world.get::<Gallery>(gallery));
        assert!(stopped.is_none_or(|held| matches!(held.stage, GalleryStage::Stopped(_))));
        assert!(stage_lines(&mut harness).contains(&"9 stage 63 1 5 1 ".to_owned()));

        harness.advance(Duration::from_secs(20));
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), None);
        assert_eq!(harness.sent::<MultistagePlayEndNotify>().len(), 1);
        assert_eq!(
            harness.events::<HideAndSeekEnded>(),
            [HideAndSeekEnded {
                owner: OWNER,
                play_index: 1,
            }]
        );
    }

    #[test]
    fn the_hide_stage_ends_the_play_when_too_few_players_entered() {
        let mut harness = Harness::with_dynamic_control_group();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, THIRD])).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        harness.advance(Duration::from_secs(10 + 70 + 40));

        let scene = harness.scene();
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 1), None);
        assert!(harness.world.get_entity(play).is_err());
        assert_eq!(harness.events::<HideAndSeekEnded>().len(), 1);
        assert_group_released(&harness);
    }

    /// Group 9 still registered and loaded: official's `onGroupRemove` only clears the play.
    fn assert_group_held(harness: &Harness) {
        let scene = harness.scene();
        let dynamic = harness.world.resource::<DynamicGroups>();
        assert!(dynamic.holds(BIG_WORLD, CONTROL_GROUP));
        assert!(find_group(&harness.world, scene, CONTROL_GROUP).is_some());
    }

    /// Unloads and loads group 9 again, so a play on it is dropped.
    fn reload_control_group(harness: &mut Harness) {
        let group = harness.load_control_group();
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        harness.load_control_group();
    }

    #[test]
    fn a_removed_group_s_play_is_dropped_at_once_leaving_the_group() {
        let mut harness = Harness::with_dynamic_control_group();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();

        reload_control_group(&mut harness);

        assert!(harness.world.get_entity(play).is_err());
        let ended = HideAndSeekEnded {
            owner: OWNER,
            play_index: 1,
        };
        assert_eq!(harness.events::<HideAndSeekEnded>(), [ended]);
        assert_group_held(&harness);
        assert!(!single_avatar(&harness));
    }

    #[test]
    fn a_new_play_on_a_removed_group_s_map_is_left_alone() {
        let mut harness = Harness::with_dynamic_control_group();
        let removed = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        reload_control_group(&mut harness);
        harness.advance(Duration::from_secs(5));
        let play = start(&mut harness.world, 2, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();

        harness.advance(Duration::from_secs(5));

        assert!(harness.world.get_entity(removed).is_err());
        let scene = harness.scene();
        assert_eq!(find(&harness.world, scene, CONTROL_GROUP, 2), Some(play));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Prepare);
        let ended = harness.events::<HideAndSeekEnded>();
        assert!(ended.iter().all(|ended| ended.play_index == 1));
        assert_group_held(&harness);
    }

    #[test]
    fn an_entered_player_entering_again_sends_each_scene_player_the_info() {
        let mut harness = Harness::new();
        harness.add_guest();
        start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.drain();

        harness.transfer(OWNER, BIG_WORLD);

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let recipients: Vec<Recipient> = sent.into_iter().map(|(to, _)| to).collect();
        assert_eq!(recipients.len(), 2);
        assert!(recipients.contains(&Recipient::Player(OWNER)));
        assert!(recipients.contains(&Recipient::Player(GUEST)));
    }

    #[test]
    fn a_late_entry_during_the_seek_is_not_counted() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.advance(Duration::from_secs(10 + 70 + 40));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Seek);
        harness
            .world
            .get_mut::<HideAndSeekPlay>(play)
            .unwrap()
            .entered
            .remove(&GUEST);

        harness.transfer(GUEST, BIG_WORLD);

        assert_eq!(held(&harness, play).entered, BTreeSet::from([OWNER]));
    }

    #[test]
    fn each_players_first_entry_reports_its_camp_once() {
        let mut harness = Harness::new();
        harness.add_guest();
        start(&mut harness.world, 1, round(GUEST, &[OWNER, GUEST])).unwrap();
        harness.settle();

        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.transfer(OWNER, BIG_WORLD);

        let entered = |uid, camp| HideAndSeekEntered {
            uid,
            activity_id: 5111,
            camp,
        };
        assert_eq!(
            harness.events::<HideAndSeekEntered>(),
            [
                entered(OWNER, HideAndSeekCamp::Prey),
                entered(GUEST, HideAndSeekCamp::Hunter),
            ]
        );
    }

    #[test]
    fn every_player_fields_one_avatar_from_the_start_to_the_end() {
        let mut harness = Harness::new();
        assert!(!single_avatar(&harness));

        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        assert!(single_avatar(&harness));

        multistage::end(&mut harness.world, play, false);
        harness.settle();
        assert!(!single_avatar(&harness));
    }

    fn v4_detail(info: MultistagePlayInfo) -> HideAndSeekV4StageInfo {
        let Some(Detail::HideAndSeekV4Info(detail)) = info.detail else {
            panic!("a hide and seek play fills the v4 info");
        };
        detail
    }

    /// Both players in the world and entered, the play in its pick stage, the outbox drained.
    fn picking_round(harness: &mut Harness) -> Entity {
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.arrive(GUEST);
        harness.advance(Duration::from_secs(10));
        assert_eq!(held(harness, play).stage, HideAndSeekStage::Pick);
        harness.drain();
        play
    }

    #[test]
    fn each_own_stage_shows_as_a_7_2_v4_stage_type() {
        use HideAndSeekStage::*;

        let shown = [Game, Prepare, Pick, Hide, Seek, Settle].map(HideAndSeekStage::v4_stage_type);

        assert_eq!(shown, [36, 36, 37, 38, 38, 39]);
    }

    #[test]
    fn the_v4_codes_match_the_7_2_client_codes() {
        let code = |family: &str, name: &str| {
            let mut codes = open_shen_proto::client_codes("v72").iter();
            let found = codes.find(|code| code.family == family && code.name == name);
            found.map(|code| code.code)
        };
        let stage = |name| code("multistage_stage_type", name);

        assert_eq!(
            code(
                "multistage_play_type",
                "MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK_V4"
            ),
            Some(V4_PLAY_TYPE)
        );
        assert_eq!(
            stage("MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_PREPARE"),
            Some(HideAndSeekStage::Prepare.v4_stage_type())
        );
        assert_eq!(
            stage("MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_PICK"),
            Some(HideAndSeekStage::Pick.v4_stage_type())
        );
        assert_eq!(
            stage("MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_SEEK"),
            Some(HideAndSeekStage::Seek.v4_stage_type())
        );
        assert_eq!(
            stage("MULTISTAGE_STAGE_HIDE_AND_SEEK_V4_SETTLE"),
            Some(HideAndSeekStage::Settle.v4_stage_type())
        );
    }

    #[test]
    fn a_ready_player_is_told_to_the_scene_once_and_shown_ready() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        set_ready(&mut harness.world, play, GUEST).unwrap();
        set_ready(&mut harness.world, play, GUEST).unwrap();
        harness.settle();

        let ready = harness.sent::<HideAndSeekPlayerReadyNotify>();
        assert_eq!(ready.len(), 1);
        let scene = harness.scene();
        let everyone = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(ready[0].0, everyone);
        assert_eq!(ready[0].1.uid_list, [GUEST.0]);
        harness.drain();
        set_ready(&mut harness.world, play, OWNER).unwrap();
        harness.settle();
        let detail = v4_detail(last_info(&mut harness));
        assert!(detail.battle_info_map.values().all(|info| info.is_ready));
    }

    #[test]
    fn a_ready_from_outside_the_play_is_refused() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        let refused = set_ready(&mut harness.world, play, THIRD);

        assert!(refused.is_err());
        assert!(held(&harness, play).ready.is_empty());
        assert!(harness.sent::<HideAndSeekPlayerReadyNotify>().is_empty());
    }

    #[test]
    fn the_last_ready_cuts_the_stage_to_five_seconds_from_now() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);
        harness.advance(Duration::from_secs(3));

        set_ready(&mut harness.world, play, OWNER).unwrap();
        set_ready(&mut harness.world, play, GUEST).unwrap();
        harness.settle();

        let info = last_info(&mut harness);
        assert_eq!(info.duration, 3 + 5);
        harness.advance(Duration::from_secs(4));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Pick);
        harness.advance(Duration::from_secs(1));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Hide);
    }

    #[test]
    fn a_ready_cut_never_lengthens_the_stage() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);
        harness.advance(Duration::from_secs(67));

        set_ready(&mut harness.world, play, OWNER).unwrap();
        set_ready(&mut harness.world, play, GUEST).unwrap();
        harness.settle();

        let base = harness.world.get::<MultistagePlay>(play).unwrap();
        assert_eq!(base.duration_s, 70);
        harness.advance(Duration::from_secs(3));
        assert_eq!(held(&harness, play).stage, HideAndSeekStage::Hide);
    }

    #[test]
    fn an_avatar_is_picked_only_in_the_pick_stage() {
        let mut harness = Harness::new();
        harness.add_guest();
        let play = start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        assert!(!picking(&harness.world, play));

        harness.advance(Duration::from_secs(10));
        assert!(picking(&harness.world, play));

        harness.advance(Duration::from_secs(70));
        assert!(!picking(&harness.world, play));
    }

    #[test]
    fn a_set_avatar_tells_the_scene_the_uid_avatar_and_costume() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        set_avatar(&mut harness.world, play, GUEST, 10000002, 7);
        harness.settle();

        let sent = harness.sent::<HideAndSeekPlayerSetAvatarNotify>();
        let scene = harness.scene();
        let everyone = Recipient::Scene {
            scene,
            except: None,
        };
        let expected = HideAndSeekPlayerSetAvatarNotify {
            uid: GUEST.0,
            avatar_id: 10000002,
            costume_id: 7,
            ..HideAndSeekPlayerSetAvatarNotify::default()
        };
        assert_eq!(sent, [(everyone, expected)]);
    }

    #[test]
    fn a_skill_pick_fills_each_camps_slots_and_answers_held_or_default() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        let answered = select_skills(&mut harness.world, play, GUEST, &[3, 9]);

        assert_eq!(answered.unwrap(), [3, 4, 6, 9, 10, 11]);
        let picked = PickedSkills {
            hunter: [Some(3), None, None],
            prey: [Some(9), None, None],
        };
        assert_eq!(
            held(&harness, play).skills,
            BTreeMap::from([(GUEST, picked)])
        );
    }

    #[test]
    fn a_skill_pick_keeps_slots_it_does_not_name() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        select_skills(&mut harness.world, play, GUEST, &[3]).unwrap();
        let answered = select_skills(&mut harness.world, play, GUEST, &[7]);

        assert_eq!(answered.unwrap(), [3, 4, 7, 8, 10, 11]);
    }

    #[test]
    fn an_unknown_skill_or_a_second_skill_for_a_slot_is_refused() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);
        let world = &mut harness.world;

        let unknown = select_skills(world, play, GUEST, &[3, 99]);
        let doubled = select_skills(world, play, GUEST, &[1, 3]);
        let untouched = select_skills(world, play, GUEST, &[]);

        assert!(unknown.is_err());
        assert!(doubled.is_err());
        assert_eq!(untouched.unwrap(), [2, 4, 6, 8, 10, 11]);
    }

    #[test]
    fn a_skill_pick_from_outside_the_play_is_refused() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        let refused = select_skills(&mut harness.world, play, THIRD, &[3]);

        assert!(refused.is_err());
        assert!(held(&harness, play).skills.is_empty());
    }

    #[test]
    fn a_skill_pick_shows_in_the_v4_battle_info_and_tells_the_scene() {
        let mut harness = Harness::new();
        let play = picking_round(&mut harness);

        select_skills(&mut harness.world, play, GUEST, &[3, 9]).unwrap();
        select_skills(&mut harness.world, play, OWNER, &[5, 9]).unwrap();
        harness.settle();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        assert_eq!(sent.len(), 4);
        let detail = v4_detail(sent.last().unwrap().1.info.clone().unwrap());
        let skills = |uid: Uid| detail.battle_info_map[&uid.0].skill_list.clone();
        assert_eq!(skills(OWNER), [2, 4, 5]);
        assert_eq!(skills(GUEST), [9, 10, 11]);
    }

    #[test]
    fn an_older_client_reads_the_3_4_info_and_a_7_2_client_the_v4_info() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let owner = harness.player(OWNER);
        let named = |name: &str| ProtocolVersion(name.to_owned());
        harness.world.entity_mut(owner).insert(named("v72"));
        harness.world.entity_mut(guest).insert(named("v70"));

        start(&mut harness.world, 1, round(GUEST, &[OWNER, GUEST])).unwrap();
        harness.settle();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let to = |uid| {
            let found = sent.iter().find(|(to, _)| *to == Recipient::Player(uid));
            found.unwrap().1.info.clone().unwrap()
        };
        let (newer, older) = (to(OWNER), to(GUEST));
        assert_eq!((newer.play_type, newer.stage_type), (16, 36));
        assert!(matches!(newer.detail, Some(Detail::HideAndSeekV4Info(_))));
        assert_eq!(
            (older.play_type, older.stage_type),
            (3, char_amusement::IDLE)
        );
        let Some(Detail::HideAndSeekInfo(detail)) = older.detail else {
            panic!("an older client reads the 3.4 info");
        };
        assert_eq!(detail.stage_type, HideAndSeekStageType(0));
        assert_eq!((detail.hunter_uid, detail.map_id), (GUEST.0, HIDE_MAP));
        assert_eq!(detail.hider_uid_list, [OWNER.0]);
        let hunter = &detail.battle_info_map[&GUEST.0];
        assert_eq!(hunter.skill_list, HUNTER_SKILLS);
        assert_eq!(hunter.avatar_id, 10000001);
        assert_eq!(detail.battle_info_map[&OWNER.0].skill_list, PREY_SKILLS);
    }
}
