//! Official `CharAmusementMultistagePlay` and the `CharAmusementDungeonContext` it reads.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::multistage_play_info::Detail;
use open_shen_proto::game::{CharAmusementAvatarInfo, CharAmusementInfo, MultistagePlayInfo};
use open_shen_resources::CharAmusementTables;
use open_shen_types::{SceneId, Uid};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::find_group;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::{LeftScene, TransferFinished};
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use tracing::warn;

use super::{MultistagePlay, SceneMultistagePlays};
use crate::error::PlayError;
use crate::events::{CharAmusementEnded, CharAmusementTeamSwitch};
use crate::gallery::StopReason;

/// Official `data::MultistageStageType` codes the kind reads.
pub const IDLE: u32 = 3;
pub const GALLERY: u32 = 11;
pub const PREVIEW: u32 = 12;

/// Official `CharAmusementTrialAvatarInfo`: `TrialAvatarExcelConfigData` ids for one player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrialSlot {
    pub trial_ids: Vec<u32>,
    pub created: bool,
}

/// Official `CharAmusementDungeonContext`, on the dungeon's scene from its entry.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct CharAmusementContext {
    pub stage_id: u32,
    pub level_ids: Vec<u32>,
    pub level_index: usize,
    /// One per team uid.
    pub slots: BTreeMap<Uid, TrialSlot>,
    /// Official `match_id`, set by `onGeneralMatchSucc` alone; 0 for a draft or GM entry.
    pub match_id: u32,
    assigned: bool,
}

impl CharAmusementContext {
    /// Official `init` without a GM list; a random stage's pool is server-only.
    pub fn new(tables: &CharAmusementTables, stage_id: u32, team: &BTreeSet<Uid>) -> Option<Self> {
        let stage = tables.stages.get(stage_id)?;
        if stage.level_list.is_empty() {
            return None;
        }
        Some(Self {
            stage_id,
            level_ids: stage.level_list.clone(),
            level_index: 0,
            slots: team
                .iter()
                .map(|uid| (*uid, TrialSlot::default()))
                .collect(),
            match_id: 0,
            assigned: false,
        })
    }

    /// Official `checkAndSetNextLevel`.
    pub fn next_level(&mut self) -> bool {
        let next = self.level_index + 1;
        if next >= self.level_ids.len() {
            return false;
        }
        self.level_index = next;
        self.assigned = false;
        true
    }

    /// Official `randomAssignTrialAvatar`: once per level.
    pub fn assign_trial_avatars(
        &mut self,
        tables: &CharAmusementTables,
        rng: &mut WorldRng,
    ) -> bool {
        if self.assigned {
            return false;
        }
        let level = self.level_ids.get(self.level_index);
        let Some(level) = level.and_then(|id| tables.levels.get(*id)) else {
            return false;
        };
        let trials = &level.trial_avatar_list;
        if trials.is_empty() {
            return false;
        }
        self.assigned = true;
        if self.slots.len() == 1 {
            for slot in self.slots.values_mut() {
                *slot = TrialSlot {
                    trial_ids: trials.clone(),
                    created: false,
                };
            }
            return true;
        }
        let mut pending: Vec<Uid> = self.slots.keys().copied().collect();
        for trial in trials.iter().cycle().take(pending.len()) {
            let bound = u32::try_from(pending.len()).unwrap_or(u32::MAX);
            let uid = pending.remove(rng.below(bound) as usize);
            let slot = TrialSlot {
                trial_ids: vec![*trial],
                created: false,
            };
            self.slots.insert(uid, slot);
        }
        true
    }
}

/// The context for the dungeon's team, its first level's trial avatars assigned.
pub fn insert_context(world: &mut World, scene: Entity, stage_id: u32) -> bool {
    let Some(team) = world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.team.clone())
    else {
        return false;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().char_amusement;
    let Some(mut context) = CharAmusementContext::new(tables, stage_id, &team) else {
        return false;
    };
    if !context.assign_trial_avatars(tables, &mut world.resource_mut::<WorldRng>()) {
        return false;
    }
    world.entity_mut(scene).insert(context);
    true
}

#[derive(Component, Clone, Debug, Default)]
pub struct CharAmusementPlay {
    pub team: BTreeSet<Uid>,
    pub stage_id: u32,
    pub level_ids: Vec<u32>,
    pub gallery_ids: Vec<u32>,
    pub preview_index: u32,
    pub gallery_index: u32,
    pub cost_times_s: Vec<u32>,
    pub score: u32,
    /// Avatar ids of each uid's trial avatars.
    pub avatars: BTreeMap<Uid, Vec<u32>>,
    /// The last gallery stop's; official reads it only for its logs.
    pub stop_reason: StopReason,
    /// Official `match_id_`, the context's.
    pub match_id: u32,
    preview_entered: BTreeSet<Uid>,
}

/// Official `updatePlayerAvatarVecByDungeonContext`.
fn avatars_of(world: &World, context: &CharAmusementContext) -> BTreeMap<Uid, Vec<u32>> {
    let data = world.resource::<GameData>().0.clone();
    let trials = &data.avatar().trials;
    let avatar_ids = |slot: &TrialSlot| {
        let rows = slot.trial_ids.iter().filter_map(|id| trials.get(*id));
        rows.map(|row| row.avatar_id().0).collect()
    };
    context
        .slots
        .iter()
        .map(|(uid, slot)| (*uid, avatar_ids(slot)))
        .collect()
}

fn scene_of(world: &World, play: Entity) -> Option<Entity> {
    world.get::<MultistagePlay>(play).map(|held| held.scene)
}

/// Official `initByDungeonContext`; without a context the play stays empty.
pub(super) fn init(world: &mut World, play: Entity) {
    let context = scene_of(world, play).and_then(|scene| world.get::<CharAmusementContext>(scene));
    let mut held = CharAmusementPlay::default();
    if let Some(context) = context.cloned() {
        let data = world.resource::<GameData>().0.clone();
        let levels = &data.activity().char_amusement.levels;
        held.gallery_ids = (context.level_ids.iter())
            .filter_map(|id| levels.get(*id).map(|row| row.gallery_id))
            .collect();
        held.avatars = avatars_of(world, &context);
        // The slots are the dungeon's team, official `getTeamUidSet`.
        held.team = context.slots.keys().copied().collect();
        held.level_ids = context.level_ids;
        held.stage_id = context.stage_id;
        held.match_id = context.match_id;
    }
    world.entity_mut(play).insert(held);
}

/// Official `initStage`; only the two counted stages read their table.
pub(super) fn init_stage(
    world: &mut World,
    play: Entity,
    stage_type: u32,
    params: &BTreeMap<String, u32>,
) -> Result<(), PlayError> {
    let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) else {
        return Ok(());
    };
    let (key, index) = match stage_type {
        PREVIEW => ("preview_stage_index", &mut held.preview_index),
        GALLERY => ("gallery_stage_index", &mut held.gallery_index),
        _ => return Ok(()),
    };
    *index += 1;
    let Some(given) = params.get(key) else {
        return Err(PlayError::MultistageRefused("no stage index in the table"));
    };
    if *given != *index {
        warn!("char amusement {key} {given} is not the counted {index}");
    }
    Ok(())
}

pub(super) fn on_stage_start(world: &mut World, play: Entity) {
    let Some(stage_type) = world
        .get::<MultistagePlay>(play)
        .map(|held| held.stage_type)
    else {
        return;
    };
    let Some(preview_index) = world
        .get::<CharAmusementPlay>(play)
        .map(|held| held.preview_index)
    else {
        return;
    };
    match stage_type {
        PREVIEW if preview_index != 1 => next_preview_level(world, play),
        GALLERY => {
            if let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) {
                held.score = 0;
                held.stop_reason = StopReason::None;
            }
        }
        _ => {}
    }
}

/// Official `onPreviewStageStart`: the context moves on only when the level gets its avatars.
fn next_preview_level(world: &mut World, play: Entity) {
    let Some(scene) = scene_of(world, play) else {
        return;
    };
    let Some(mut context) = world.get::<CharAmusementContext>(scene).cloned() else {
        return;
    };
    let team = world
        .get::<CharAmusementPlay>(play)
        .map(|held| held.team.clone())
        .unwrap_or_default();
    context.slots.retain(|uid, _| team.contains(uid));
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().char_amusement;
    if !context.next_level() {
        return;
    }
    if !context.assign_trial_avatars(tables, &mut world.resource_mut::<WorldRng>()) {
        return;
    }
    let avatars = avatars_of(world, &context);
    world.entity_mut(scene).insert(context);
    if let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) {
        held.avatars = avatars;
    }
}

pub(super) fn on_stage_end(world: &mut World, play: Entity) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (stage_type, scene, begin_s) = (stage.stage_type, stage.scene, stage.begin_s);
    let now_s = crate::gallery::scene_s(world, scene);
    let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) else {
        return;
    };
    match stage_type {
        PREVIEW => held.preview_entered.clear(),
        GALLERY if begin_s <= now_s => held.cost_times_s.push(now_s - begin_s),
        _ => {}
    }
}

pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let Some(held) = world.get::<CharAmusementPlay>(play) else {
        return;
    };
    let level = held.preview_index.checked_sub(1);
    let level_id = level.and_then(|index| held.level_ids.get(index as usize));
    let avatar_info_list = (held.avatars.iter())
        .map(|(uid, avatar_ids)| CharAmusementAvatarInfo {
            uid: uid.0,
            avatar_id_list: avatar_ids.clone(),
            ..CharAmusementAvatarInfo::default()
        })
        .collect();
    let detail = CharAmusementInfo {
        preview_stage_index: held.preview_index,
        total_cost_time: held.cost_times_s.iter().sum(),
        level_id: level_id.copied().unwrap_or(0),
        avatar_info_list,
        stage_id: held.stage_id,
        ..CharAmusementInfo::default()
    };
    info.detail = Some(Detail::CharAmusementInfo(detail));
}

pub fn gallery_ids(world: &World, play: Entity) -> Option<Vec<u32>> {
    world
        .get::<CharAmusementPlay>(play)
        .map(|held| held.gallery_ids.clone())
}

/// Official `addGalleryScore`.
pub fn add_score(world: &mut World, play: Entity, score: u32) -> bool {
    let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) else {
        return false;
    };
    held.score = held.score.saturating_add(score);
    true
}

/// Official `onEnd`: each scene player's activity hears the stage, the result and the cost.
pub(super) fn on_end(world: &mut World, play: Entity, success: bool) {
    let (Some(scene), Some(held)) = (scene_of(world, play), world.get::<CharAmusementPlay>(play))
    else {
        return;
    };
    let stage_id = held.stage_id;
    let cost_time_s: u32 = if success {
        held.cost_times_s.iter().sum()
    } else {
        0
    };

    for uid in players_in_scene(world, scene) {
        let ended = CharAmusementEnded {
            uid,
            stage_id,
            success,
            cost_time_s,
        };
        emit(world, ended);
    }
}

/// Official `CharAmusementCommonGallery::onStop`: the scene's first char amusement play.
pub(crate) fn on_gallery_stop(world: &mut World, scene: Entity, reason: StopReason) {
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return;
    };
    let first = plays
        .0
        .values()
        .copied()
        .find(|play| world.get::<CharAmusementPlay>(*play).is_some());
    if let Some(mut held) = first.and_then(|play| world.get_mut::<CharAmusementPlay>(play)) {
        held.stop_reason = reason;
    }
}

/// Official `switchTeam`; past its checks the seam lends each team uid's trial avatars.
pub fn switch_team(world: &mut World, play: Entity, preview_index: u32) -> Result<(), PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return refused("no play");
    };
    let Some(held) = world.get::<CharAmusementPlay>(play) else {
        return refused("not a char amusement play");
    };
    if held.preview_index != preview_index || stage.stage_type != PREVIEW || preview_index == 1 {
        return refused("not the running preview stage past the first");
    }
    if world.get::<CharAmusementContext>(stage.scene).is_none() {
        return refused("no dungeon context");
    }

    let switched = CharAmusementTeamSwitch {
        scene: stage.scene,
        uids: held.team.iter().copied().collect(),
    };
    emit(world, switched);
    Ok(())
}

fn char_amusement_plays(world: &World, scene_id: SceneId) -> Vec<Entity> {
    let Some(scene) = scene_entity(world, scene_id) else {
        return Vec::new();
    };
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return Vec::new();
    };
    plays
        .0
        .values()
        .copied()
        .filter(|play| world.get::<CharAmusementPlay>(*play).is_some())
        .collect()
}

/// Official `tryTriggerAllPlayerEnterEvent`.
fn try_all_entered(world: &mut World, play: Entity) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let Some(held) = world.get::<CharAmusementPlay>(play) else {
        return;
    };
    if stage.stage_type != PREVIEW || held.preview_entered != held.team {
        return;
    }
    let Some(group) = find_group(world, stage.scene, stage.group) else {
        return;
    };
    let evt = ScriptEvent {
        param1: stage.play_index.into(),
        param2: stage.stage_type.into(),
        source_name: stage.stage_name.clone(),
        ..ScriptEvent::default()
    };
    let kind = EventType::CharAmusementDungeonAllPlayerEnter;
    raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

/// Official `onPostEnterScene`, a same-scene transfer included.
pub(crate) fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    for play in char_amusement_plays(world, event.scene_id) {
        let stage_type = world
            .get::<MultistagePlay>(play)
            .map(|held| held.stage_type);
        let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) else {
            continue;
        };
        if !held.team.contains(&event.uid) {
            continue;
        }
        if stage_type == Some(PREVIEW) && held.preview_entered.insert(event.uid) {
            try_all_entered(world, play);
        }
        super::notify_player(world, play, event.uid);
    }
}

/// Official `onLeaveScene`'s `doMatchPunish`: a matched play's leaver is banned while one stays.
pub fn force_quit_match(world: &World, player: Entity) -> Option<u32> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let scene_id = world.get::<ScenePresence>(player)?.scene_id;

    char_amusement_plays(world, scene_id)
        .into_iter()
        .filter_map(|play| world.get::<CharAmusementPlay>(play))
        .find(|held| held.match_id != 0 && held.team.iter().any(|other| *other != uid))
        .map(|held| held.match_id)
}

/// Official `onLeaveScene`.
pub(crate) fn on_left_scene(world: &mut World, event: &LeftScene) {
    for play in char_amusement_plays(world, event.scene_id) {
        let stage_type = world
            .get::<MultistagePlay>(play)
            .map(|held| held.stage_type);
        let Some(mut held) = world.get_mut::<CharAmusementPlay>(play) else {
            continue;
        };
        held.team.remove(&event.uid);
        held.avatars.remove(&event.uid);
        let had_entered = held.preview_entered.remove(&event.uid);
        let others_entered = !held.preview_entered.is_empty();
        if stage_type == Some(PREVIEW) && others_entered && !had_entered {
            try_all_entered(world, play);
        }
        super::notify_stage(world, play);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::MultistagePlayInfoNotify;
    use open_shen_world_dungeon::DungeonDef;

    use super::*;
    use crate::multistage::{self, MultistagePlay};
    use crate::testing::*;

    fn tables() -> CharAmusementTables {
        char_amusement()
    }

    #[test]
    fn a_context_takes_the_stage_levels_and_refuses_a_random_stage() {
        let team = BTreeSet::from([OWNER, GUEST]);

        let context = CharAmusementContext::new(&tables(), 1, &team).unwrap();

        assert_eq!((context.stage_id, context.level_index), (1, 0));
        assert_eq!(context.level_ids, [9, 11, 13]);
        assert_eq!(
            context.slots.keys().copied().collect::<Vec<_>>(),
            [OWNER, GUEST]
        );
        assert!(CharAmusementContext::new(&tables(), 5, &team).is_none());
        assert!(CharAmusementContext::new(&tables(), 2, &team).is_none());
    }

    #[test]
    fn a_lone_player_gets_every_trial_avatar_once_per_level() {
        let mut context =
            CharAmusementContext::new(&tables(), 1, &BTreeSet::from([OWNER])).unwrap();
        let mut rng = WorldRng::from_seed(7);

        assert!(context.assign_trial_avatars(&tables(), &mut rng));
        assert!(!context.assign_trial_avatars(&tables(), &mut rng));

        assert_eq!(context.slots[&OWNER].trial_ids, [6003, 6044]);
        assert!(context.next_level());
        assert!(context.assign_trial_avatars(&tables(), &mut rng));
        assert_eq!(context.slots[&OWNER].trial_ids, [6035]);
        assert!(context.next_level());
        assert!(!context.assign_trial_avatars(&tables(), &mut rng));
        assert!(!context.next_level());
    }

    #[test]
    fn team_players_each_get_one_trial_avatar_cycling_the_list() {
        let team = BTreeSet::from([OWNER, GUEST, Uid(3)]);
        let mut context = CharAmusementContext::new(&tables(), 1, &team).unwrap();

        assert!(context.assign_trial_avatars(&tables(), &mut WorldRng::from_seed(7)));

        let mut given: Vec<Vec<u32>> = context
            .slots
            .values()
            .map(|slot| slot.trial_ids.clone())
            .collect();
        given.sort();
        assert_eq!(given, [vec![6003], vec![6003], vec![6044]]);
    }

    fn harness_with_context() -> (Harness, Entity) {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let mut context =
            CharAmusementContext::new(&tables(), 1, &BTreeSet::from([OWNER])).unwrap();
        context.assign_trial_avatars(&tables(), &mut WorldRng::from_seed(7));
        harness.world.entity_mut(scene).insert(context);
        let play = multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            7,
            BTreeSet::from([OWNER]),
            &BTreeMap::new(),
        )
        .unwrap();
        harness.drain();
        harness.sequence();
        (harness, play)
    }

    fn preview(index: u32) -> BTreeMap<String, u32> {
        BTreeMap::from([("preview_stage_index".to_owned(), index)])
    }

    #[test]
    fn the_play_takes_the_context_levels_galleries_and_avatars() {
        let (harness, play) = harness_with_context();

        let held = harness.world.get::<CharAmusementPlay>(play).unwrap();
        assert_eq!(held.level_ids, [9, 11, 13]);
        assert_eq!(
            gallery_ids(&harness.world, play).unwrap(),
            [28009, 28011, 28013]
        );
        assert_eq!(held.avatars[&OWNER], [10000003, 10000044]);
        assert_eq!(held.team, BTreeSet::from([OWNER]));
    }

    #[test]
    fn a_play_without_a_context_starts_empty() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        let uids = BTreeSet::from([OWNER]);
        let play = multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            7,
            uids,
            &BTreeMap::new(),
        )
        .unwrap();

        assert_eq!(gallery_ids(&harness.world, play), Some(Vec::new()));
    }

    #[test]
    fn a_counted_stage_needs_its_index_and_the_info_fills_from_it() {
        let (mut harness, play) = harness_with_context();
        let world = &mut harness.world;

        let missing =
            multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_1", &BTreeMap::new());
        assert!(missing.is_err());
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_2", &preview(2)).unwrap();
        harness.settle();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let info = sent.last().unwrap().1.info.clone().unwrap();
        let Some(Detail::CharAmusementInfo(detail)) = info.detail else {
            panic!("no char amusement info");
        };
        assert_eq!(
            (detail.preview_stage_index, detail.level_id, detail.stage_id),
            (2, 11, 1)
        );
        assert_eq!(detail.avatar_info_list[0].uid, OWNER.0);
    }

    #[test]
    fn a_later_preview_moves_the_context_to_its_next_level() {
        let (mut harness, play) = harness_with_context();
        let world = &mut harness.world;

        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_1", &preview(1)).unwrap();
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_2", &preview(2)).unwrap();

        let scene = scene_entity(world, BIG_WORLD).unwrap();
        let context = world.get::<CharAmusementContext>(scene).unwrap();
        assert_eq!(context.level_index, 1);
        assert_eq!(context.slots[&OWNER].trial_ids, [6035]);
        let held = world.get::<CharAmusementPlay>(play).unwrap();
        assert_eq!(held.avatars[&OWNER], [10000035]);
    }

    #[test]
    fn a_gallery_stage_counts_its_cost_time_and_resets_the_score() {
        let (mut harness, play) = harness_with_context();
        let gallery = BTreeMap::from([("gallery_stage_index".to_owned(), 1)]);
        add_score(&mut harness.world, play, 4);
        multistage::start_stage(
            &mut harness.world,
            play,
            0,
            GALLERY,
            "PlayStage_1",
            &gallery,
        )
        .unwrap();
        add_score(&mut harness.world, play, 3);

        harness.advance(std::time::Duration::from_secs(9));
        multistage::end_stage(&mut harness.world, play, true);

        let held = harness.world.get::<CharAmusementPlay>(play).unwrap();
        assert_eq!((held.cost_times_s.clone(), held.score), (vec![9], 3));
    }

    fn gallery_stage_of_nine_seconds(harness: &mut Harness, play: Entity) {
        let gallery = BTreeMap::from([("gallery_stage_index".to_owned(), 1)]);
        let world = &mut harness.world;
        multistage::start_stage(world, play, 0, GALLERY, "PlayStage_1", &gallery).unwrap();
        harness.advance(std::time::Duration::from_secs(9));
    }

    #[test]
    fn a_won_play_tells_each_scene_player_the_stage_and_its_summed_cost_time() {
        let (mut harness, play) = harness_with_context();
        gallery_stage_of_nine_seconds(&mut harness, play);

        multistage::end(&mut harness.world, play, true);
        harness.settle();

        let ended = CharAmusementEnded {
            uid: OWNER,
            stage_id: 1,
            success: true,
            cost_time_s: 9,
        };
        assert_eq!(harness.events::<CharAmusementEnded>(), [ended]);
    }

    #[test]
    fn a_lost_play_reports_no_cost_time() {
        let (mut harness, play) = harness_with_context();
        gallery_stage_of_nine_seconds(&mut harness, play);

        multistage::end(&mut harness.world, play, false);
        harness.settle();

        let ended = CharAmusementEnded {
            uid: OWNER,
            stage_id: 1,
            success: false,
            cost_time_s: 0,
        };
        assert_eq!(harness.events::<CharAmusementEnded>(), [ended]);
    }

    #[test]
    fn the_team_entering_a_preview_raises_the_all_enter_event() {
        let (mut harness, play) = harness_with_context();
        multistage::start_stage(
            &mut harness.world,
            play,
            40,
            PREVIEW,
            "WaitStage_1",
            &preview(1),
        )
        .unwrap();
        harness.settle();
        harness.sequence();
        harness.drain();

        harness.transfer(OWNER, BIG_WORLD);

        let lines = harness.sequence();
        assert!(lines.contains(&"9 stage 3201 1 12 0 WaitStage_1".to_owned()));
        let sent = harness.sent::<MultistagePlayInfoNotify>();
        assert!(sent.iter().any(|(to, _)| *to == Recipient::Player(OWNER)));
    }

    fn matched_play(harness: &mut Harness, match_id: u32) -> Entity {
        harness.add_guest();
        harness.load_control_group();
        let scene = harness.scene();
        let team = BTreeSet::from([OWNER, GUEST]);
        let mut context = CharAmusementContext::new(&tables(), 1, &team).unwrap();
        context.match_id = match_id;
        harness.world.entity_mut(scene).insert(context);
        let world = &mut harness.world;

        multistage::init(world, scene, CONTROL_GROUP, 1, 7, team, &BTreeMap::new()).unwrap()
    }

    #[test]
    fn a_matched_play_bans_a_leaver_while_a_teammate_stays() {
        let mut harness = Harness::new();
        let play = matched_play(&mut harness, 1004);
        let owner = harness.player(OWNER);
        assert_eq!(force_quit_match(&harness.world, owner), Some(1004));

        let mut held = harness.world.get_mut::<CharAmusementPlay>(play).unwrap();
        held.team.remove(&GUEST);

        assert_eq!(force_quit_match(&harness.world, owner), None);
    }

    #[test]
    fn an_unmatched_play_bans_nobody() {
        let mut harness = Harness::new();
        matched_play(&mut harness, 0);

        let owner = harness.player(OWNER);
        assert_eq!(force_quit_match(&harness.world, owner), None);
    }

    #[test]
    fn a_context_whose_first_level_lends_nothing_is_not_inserted() {
        let mut harness = Harness::new();
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut dungeon = DungeonScene::new(def, OWNER, None);
        dungeon.team = BTreeSet::from([OWNER]);
        harness.world.entity_mut(scene).insert(dungeon);

        let empty = insert_context(&mut harness.world, scene, NO_TRIAL_STAGE);
        let missing = harness.world.get::<CharAmusementContext>(scene).is_none();
        let lent = insert_context(&mut harness.world, scene, 1);

        assert!(!empty && missing);
        assert!(lent);
        let context = harness.world.get::<CharAmusementContext>(scene).unwrap();
        assert_eq!(context.slots[&OWNER].trial_ids, [6003, 6044]);
    }

    #[test]
    fn switch_team_asks_the_seam_to_lend_the_play_team() {
        let (mut harness, play) = harness_with_context();
        let world = &mut harness.world;
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_1", &preview(1)).unwrap();
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_2", &preview(2)).unwrap();

        switch_team(world, play, 2).unwrap();
        harness.settle();

        let scene = harness.scene();
        let switched = harness.events::<CharAmusementTeamSwitch>();
        assert_eq!(switched.len(), 1);
        assert_eq!(
            (switched[0].scene, switched[0].uids.clone()),
            (scene, vec![OWNER])
        );
    }

    #[test]
    fn switch_team_needs_its_preview_stage_past_the_first_and_a_context() {
        let (mut harness, play) = harness_with_context();
        let world = &mut harness.world;
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_1", &preview(1)).unwrap();
        assert!(switch_team(world, play, 1).is_err());
        multistage::start_stage(world, play, 40, PREVIEW, "WaitStage_2", &preview(2)).unwrap();
        assert!(switch_team(world, play, 3).is_err());
        assert!(switch_team(world, play, 2).is_ok());
        multistage::start_stage(world, play, 12, IDLE, "IdleStage_2", &BTreeMap::new()).unwrap();
        assert!(switch_team(world, play, 2).is_err());

        let stage = world.get::<MultistagePlay>(play).unwrap().stage_type;
        assert_eq!(stage, IDLE);
    }
}
