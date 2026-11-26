//! Official `HideAndSeekMultistagePlay`, started by the scene half of `initHideAndSeekPlay`.

use std::collections::{BTreeMap, BTreeSet};
use std::iter;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::multistage_play_info::Detail;
use open_shen_proto::game::{
    HideAndSeekPlayerBattleInfo, HideAndSeekStageInfo, HideAndSeekStageType, MultistagePlayInfo,
};
use open_shen_resources::{HideAndSeekCamp, HideAndSeekSlot};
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
use crate::events::{HideAndSeekEnded, HideAndSeekEntered};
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
}

/// What official `initHideAndSeekPlay` hands `createPlay`; `is_record_score` is always false.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HideAndSeekStart {
    pub map_id: u32,
    pub activity_id: u32,
    /// Registers the map's group, as official's world owner does.
    pub owner: Uid,
    pub hunter: Uid,
    pub players: BTreeSet<Uid>,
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
    /// Seconds of the prepare, pick, hide, seek and settle stages.
    durations: [u32; 5],
    /// Config ids of the map group's born points, the hunter's first.
    transport_points: Vec<u32>,
    owner: Uid,
}

impl HideAndSeekPlay {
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
        grow_field(world, player);
    }
}

/// Official `findPlay<HideAndSeekMultistagePlay>(group, play_index)`.
pub fn find(world: &World, scene: Entity, group: GroupId, play_index: u32) -> Option<Entity> {
    super::find(world, scene, group, play_index)
        .filter(|play| world.get::<HideAndSeekPlay>(*play).is_some())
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

/// Official `toClient`'s `hide_and_seek_info`.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let Some(held) = world.get::<HideAndSeekPlay>(play) else {
        return;
    };
    let detail = HideAndSeekStageInfo {
        stage_type: HideAndSeekStageType(held.stage as i32),
        hunter_uid: held.hunter.0,
        hider_uid_list: held.hiders.keys().map(|uid| uid.0).collect(),
        map_id: held.map_id,
        is_record_score: false,
        battle_info_map: battle_info_map(world, play, held),
        ..HideAndSeekStageInfo::default()
    };
    info.detail = Some(Detail::HideAndSeekInfo(detail));
}

/// Official `fillInBattleInfo`: the hunter's, then each hider's; empty for one off the scene.
fn battle_info_map(
    world: &World,
    play: Entity,
    held: &HideAndSeekPlay,
) -> BTreeMap<u32, HideAndSeekPlayerBattleInfo> {
    let on_scene = world
        .get::<MultistagePlay>(play)
        .map(|base| players_in_scene(world, base.scene))
        .unwrap_or_default();
    let camps = iter::once((held.hunter, HideAndSeekCamp::Hunter))
        .chain(held.hiders.keys().map(|uid| (*uid, HideAndSeekCamp::Prey)));

    let mut infos = BTreeMap::new();
    for (uid, camp) in camps {
        let info = if on_scene.contains(&uid) {
            battle_info(world, held.activity_id, uid, camp)
        } else {
            HideAndSeekPlayerBattleInfo::default()
        };
        infos.insert(uid.0, info);
    }

    infos
}

/// Official `fill{Hunter,Hider}BattleInfo`; no skill is ever selected, so each slot's default.
fn battle_info(
    world: &World,
    activity_id: u32,
    uid: Uid,
    camp: HideAndSeekCamp,
) -> HideAndSeekPlayerBattleInfo {
    let player = world.resource::<PlayerIndex>().get(uid);
    let team = player.and_then(|player| world.get::<ActiveTeam>(player));
    let Some(avatar) = team.map(|team| team.current) else {
        return HideAndSeekPlayerBattleInfo::default();
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().hide_and_seek;
    let skill = |slot| tables.default_skill(activity_id, camp, slot).unwrap_or(0);

    HideAndSeekPlayerBattleInfo {
        skill_list: HideAndSeekSlot::PERSONAL.map(skill).to_vec(),
        avatar_id: world
            .get::<Avatar>(avatar)
            .map_or(0, |held| held.avatar_id.0),
        costume_id: world
            .get::<AvatarSceneInfo>(avatar)
            .map_or(0, |shown| shown.0.costume_id),
        ..HideAndSeekPlayerBattleInfo::default()
    }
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
    for play in plays {
        let Some(mut held) = world.get_mut::<HideAndSeekPlay>(play) else {
            continue;
        };
        let Some(camp) = held.camp(event.uid) else {
            continue;
        };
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
        HideAndSeekPlayerBattleInfo, HideAndSeekStageType, MultistagePlayEndNotify,
        MultistagePlayInfoNotify,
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
        let base = harness.world.get::<MultistagePlay>(play).unwrap();
        assert_eq!((base.kind.code(), base.duration_s), (3, 10));
        let info = last_info(&mut harness);
        let Some(Detail::HideAndSeekInfo(detail)) = info.detail else {
            panic!("a hide and seek play fills its own info");
        };
        assert_eq!(detail.stage_type, HideAndSeekStageType::PREPARE);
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
        let Some(Detail::HideAndSeekInfo(detail)) = info.detail else {
            panic!("a hide and seek play fills its own info");
        };
        let hunter = HideAndSeekPlayerBattleInfo {
            skill_list: HUNTER_SKILLS.to_vec(),
            avatar_id: 10000001,
            costume_id: 201,
            ..HideAndSeekPlayerBattleInfo::default()
        };
        let hider = HideAndSeekPlayerBattleInfo {
            skill_list: PREY_SKILLS.to_vec(),
            avatar_id: 10000001,
            ..HideAndSeekPlayerBattleInfo::default()
        };
        let expected = BTreeMap::from([
            (OWNER.0, hider),
            (GUEST.0, hunter),
            (THIRD.0, HideAndSeekPlayerBattleInfo::default()),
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
    fn an_entered_player_entering_again_sends_the_scene_the_info() {
        let mut harness = Harness::new();
        start(&mut harness.world, 1, round(OWNER, &[OWNER, GUEST])).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        harness.drain();

        harness.transfer(OWNER, BIG_WORLD);

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let scene = harness.scene();
        let recipient = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(sent.last().unwrap().0, recipient);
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
}
