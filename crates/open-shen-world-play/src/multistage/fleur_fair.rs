//! Official `FleurFairMultistagePlay`, without its settle notifies or stats.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::multistage_play_info::Detail as InfoDetail;
use open_shen_proto::game::{FleurFairBuffEnergyNotify, InBattleFleurFairInfo, MultistagePlayInfo};
use open_shen_resources::FleurFairDungeonRow;
use open_shen_types::{RewardId, Uid};
use open_shen_world_ability::{GroupTarget, attach_ability_groups, detach_ability_groups};
use open_shen_world_dungeon::{DungeonOutcome, DungeonScene, DungeonSettled};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget as EventTarget, raise};
use open_shen_world_group::find_group;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene, scene_entity};

use super::{MultistagePlay, SceneMultistagePlays, take_ended};
use crate::error::PlayError;
use crate::events::{FleurFairDungeonFinished, FleurFairDungeonWon};

/// Official `data::MultistageStageType` codes of the fleur fair stages.
pub const GALLERY: u32 = 4;
pub const BOSS: u32 = 5;
pub const PREVIEW: u32 = 6;

/// The seam's read of a uid's opening `FLEUR_FAIR` activity id and its latest open section.
#[derive(Resource, Clone, Copy)]
pub struct FleurFairReads {
    pub section: fn(&World, Uid) -> Option<(u32, u32)>,
}

impl Default for FleurFairReads {
    fn default() -> Self {
        Self {
            section: |_, _| None,
        }
    }
}

/// Official `FleurFairDungeonPlayerInfo`, without its group stats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FleurFairPlayer {
    pub energy: u32,
    pub min_energy: u32,
    /// The names the boss stage gives, by the grades the energy reached.
    pub ability_groups: Vec<String>,
    /// Official `ability_group_vec`'s size: every reached grade with a group row, named or not.
    pub buff_num: u32,
}

#[derive(Component, Clone, Debug, Default)]
pub struct FleurFairPlay {
    pub activity_id: u32,
    pub section_id: u32,
    /// One drawn per room, official `gallery_id_vec`.
    pub gallery_ids: Vec<u32>,
    /// By energy grade, the drawn `ActivityAbilityGroupExcelConfigData` index.
    pub ability_groups: BTreeMap<u32, u32>,
    pub initial_energy: u32,
    pub energy_limit: u32,
    pub success_reward_id: u32,
    pub players: BTreeMap<Uid, FleurFairPlayer>,
    /// The dungeon team; a player leaving the scene drops out.
    pub team: BTreeSet<Uid>,
    pub preview_stage_index: u32,
    pub preview_display_duration: u32,
    pub gallery_stage_index: u32,
    pub preview_entered: BTreeSet<Uid>,
    pub gallery_cost_s: u32,
    pub boss_cost_s: u32,
    /// Official fills it only from the GM gallery overrides, not built.
    pub gallery_temp_values: BTreeMap<String, i32>,
}

/// Official `initByParamTable` and the activity's `initDungeonParam`.
pub(super) fn new(
    world: &mut World,
    scene: Entity,
    players: &BTreeSet<Uid>,
) -> Result<FleurFairPlay, PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let present = players_in_scene(world, scene);
    let owner = world.get::<SceneRoot>(scene).map(|root| root.owner);
    let owner = owner.filter(|owner| present.contains(owner));
    let Some(owner) = owner.or_else(|| present.first().copied()) else {
        return refused("no player in the fleur fair scene");
    };
    let reads = world
        .get_resource::<FleurFairReads>()
        .copied()
        .unwrap_or_default();
    let Some((activity_id, section_id)) = (reads.section)(world, owner) else {
        return refused("the scene owner has no opening fleur fair");
    };
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .activity()
        .fleur_fair_dungeons
        .iter()
        .find(|row| row.activity_id == activity_id && row.section_id == section_id);
    let Some(row) = row else {
        return refused("the fleur fair section has no dungeon row");
    };
    if row.gallery_weights.is_empty() || row.ability_groups.is_empty() {
        return refused("the fleur fair section lacks its gallery and ability group columns");
    }
    let Some(dungeon) = world.get::<DungeonScene>(scene) else {
        return refused("fleur fair needs a dungeon scene");
    };
    let team = dungeon.team.clone();
    if !players.iter().all(|uid| present.contains(uid)) {
        return refused("a fleur fair uid is not in the scene");
    }

    let mut rng = world.resource_mut::<WorldRng>();
    let Some(gallery_ids) = draw_galleries(row, &mut rng) else {
        return refused("a fleur fair room drew no gallery");
    };
    let ability_groups = draw_ability_groups(row, &mut rng);

    let player = FleurFairPlayer {
        energy: row.initial_energy,
        min_energy: row.initial_energy,
        ..FleurFairPlayer::default()
    };
    Ok(FleurFairPlay {
        activity_id,
        section_id,
        gallery_ids,
        ability_groups,
        initial_energy: row.initial_energy,
        energy_limit: row.energy_limit,
        success_reward_id: row.success_reward_id,
        players: players.iter().map(|uid| (*uid, player.clone())).collect(),
        team,
        ..FleurFairPlay::default()
    })
}

/// Official `weightSelectOne` per room; none when a room has no weight, as official refuses.
fn draw_galleries(row: &FleurFairDungeonRow, rng: &mut WorldRng) -> Option<Vec<u32>> {
    let mut galleries = Vec::with_capacity(row.gallery_weights.len());
    for room in &row.gallery_weights {
        let items: Vec<(u32, u32)> = room.iter().map(|(id, weight)| (*id, *weight)).collect();
        galleries.push(*rng.pick_weighted(&items)?);
    }

    Some(galleries)
}

/// Official `randomSelect` of one index per grade; the load leaves no pool empty.
fn draw_ability_groups(row: &FleurFairDungeonRow, rng: &mut WorldRng) -> BTreeMap<u32, u32> {
    let mut drawn = BTreeMap::new();
    for (grade, pool) in row.energy_grade_list.iter().zip(&row.ability_groups) {
        let items: Vec<(u32, u32)> = pool.iter().map(|index| (*index, 1)).collect();
        if let Some(index) = rng.pick_weighted(&items) {
            drawn.insert(*grade, *index);
        }
    }

    drawn
}

/// Official `initPreviewStage`, `initGalleryStage` and `initBossStage`.
pub(super) fn init_stage(
    world: &mut World,
    play: Entity,
    stage_type: u32,
    params: &BTreeMap<String, u32>,
) -> Result<(), PlayError> {
    let refused = |why| PlayError::MultistageRefused(why);
    if stage_type == BOSS {
        prepare_ability_groups(world, play);
        return Ok(());
    }
    let mut held = world
        .get_mut::<FleurFairPlay>(play)
        .ok_or(refused("not a fleur fair play"))?;
    match stage_type {
        PREVIEW => {
            let index = params.get("preview_stage_index");
            held.preview_stage_index = *index.ok_or(refused("a preview needs its index"))?;
            let duration = params.get("preview_display_duration");
            let duration = duration.ok_or(refused("a preview needs its display duration"))?;
            held.preview_display_duration = *duration;
        }
        GALLERY => {
            let index = params.get("gallery_stage_index");
            let index = index.ok_or(refused("a gallery stage needs its index"))?;
            held.gallery_stage_index = *index;
            let rooms = 1..=held.gallery_ids.len();
            if !usize::try_from(*index).is_ok_and(|index| rooms.contains(&index)) {
                return Err(refused("the gallery stage index is not a room"));
            }
        }
        _ => {}
    }

    Ok(())
}

/// Official `prepareAbilityGroupToAllPlayer`: each scene player's names for the grades reached.
fn prepare_ability_groups(world: &mut World, play: Entity) {
    let Some(scene) = world.get::<MultistagePlay>(play).map(|held| held.scene) else {
        return;
    };
    let present = players_in_scene(world, scene);
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.activity().ability_groups;
    let Some(mut held) = world.get_mut::<FleurFairPlay>(play) else {
        return;
    };
    let drawn = held.ability_groups.clone();

    for uid in present {
        let player = held.players.entry(uid).or_default();
        let reached = drawn.iter().filter(|(grade, _)| player.energy >= **grade);
        let found: Vec<_> = reached.filter_map(|(_, index)| rows.get(*index)).collect();
        player.buff_num = u32::try_from(found.len()).unwrap_or(u32::MAX);
        player.ability_groups = found
            .iter()
            .filter(|row| !row.ability_group.is_empty())
            .map(|row| row.ability_group.clone())
            .collect();
    }
}

/// Official `onStageStart`; a gallery stage's start only logs.
pub(super) fn on_stage_start(world: &mut World, play: Entity) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (stage_type, scene) = (stage.stage_type, stage.scene);
    match stage_type {
        PREVIEW => {
            let present = players_in_scene(world, scene);
            let Some(mut held) = world.get_mut::<FleurFairPlay>(play) else {
                return;
            };
            if held.preview_stage_index == 0 {
                held.preview_entered.extend(present);
                try_all_entered(world, play);
            }
        }
        BOSS => change_ability_groups(world, play, true),
        _ => {}
    }
}

/// Official `addAbilityGroupToAllPlayer` or `delAbilityGroup` on each scene player.
fn change_ability_groups(world: &mut World, play: Entity, attach: bool) {
    let Some(scene) = world.get::<MultistagePlay>(play).map(|held| held.scene) else {
        return;
    };
    for uid in players_in_scene(world, scene) {
        change_player_groups(world, play, uid, attach);
    }
}

fn change_player_groups(world: &mut World, play: Entity, uid: Uid, attach: bool) {
    let names = world
        .get::<FleurFairPlay>(play)
        .and_then(|held| held.players.get(&uid))
        .map(|player| player.ability_groups.clone())
        .unwrap_or_default();
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let names = names.iter().map(String::as_str);
    if attach {
        attach_ability_groups(world, player, GroupTarget::Avatars, names);
    } else {
        detach_ability_groups(world, player, GroupTarget::Avatars, names);
    }
}

/// Official `tryNotifyGroupAllPlayerEnter`: only in a co-op dungeon, once the whole team is in.
fn try_all_entered(world: &mut World, play: Entity) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let Some(held) = world.get::<FleurFairPlay>(play) else {
        return;
    };
    if stage.stage_type != PREVIEW || !held.team.is_subset(&held.preview_entered) {
        return;
    }
    let co_op = world
        .get::<DungeonScene>(stage.scene)
        .is_some_and(|dungeon| dungeon.multi_player);
    let Some(group) = find_group(world, stage.scene, stage.group).filter(|_| co_op) else {
        return;
    };

    let evt = ScriptEvent {
        param1: stage.play_index.into(),
        param2: stage.stage_type.into(),
        source_name: stage.stage_name.clone(),
        ..ScriptEvent::default()
    };
    let kind = EventType::FleurFairDungeonAllPlayerEnter;
    raise(world, GroupEvent::new(kind, EventTarget::Group(group), evt));
}

/// Official `onStageEnd`; the gallery and boss settle notifies are not sent.
pub(super) fn on_stage_end(world: &mut World, play: Entity) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (stage_type, begin_s) = (stage.stage_type, stage.begin_s);
    let cost_s = crate::gallery::scene_s(world, stage.scene).saturating_sub(begin_s);
    let Some(mut held) = world.get_mut::<FleurFairPlay>(play) else {
        return;
    };

    match stage_type {
        PREVIEW => held.preview_entered.clear(),
        GALLERY => held.gallery_cost_s = held.gallery_cost_s.saturating_add(cost_s),
        BOSS => held.boss_cost_s = cost_s,
        _ => {}
    }
}

/// Official `onEnd`: each scene player loses its groups and gets its finish event.
pub(super) fn on_end(world: &mut World, play: Entity, success: bool) {
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return;
    };
    let (scene, uid_values) = (stage.scene, stage.uid_values.clone());
    let Some(held) = world.get::<FleurFairPlay>(play).cloned() else {
        return;
    };

    for uid in players_in_scene(world, scene) {
        change_player_groups(world, play, uid, false);
        let player = held.players.get(&uid).cloned().unwrap_or_default();
        let finished = FleurFairDungeonFinished {
            uid,
            success,
            gallery_cost_s: held.gallery_cost_s,
            boss_cost_s: held.boss_cost_s,
            min_energy: player.min_energy,
            gallery_ids: held.gallery_ids.clone(),
            uid_values: uid_values.get(&uid).cloned().unwrap_or_default(),
            buff_num: player.buff_num,
        };
        emit(world, finished);
    }

    let ended = EndedFleurFair {
        success_reward_id: held.success_reward_id,
    };
    world.entity_mut(scene).insert(ended);
}

/// The ended play's reward on its scene, for the dungeon settle its end leads to.
#[derive(Component, Clone, Copy, Debug)]
struct EndedFleurFair {
    success_reward_id: u32,
}

/// Official `onDungeonSettle`'s grant: each settled player on a win; the activity check is 062's.
pub(crate) fn on_dungeon_settled(world: &mut World, settled: &DungeonSettled) {
    let ended = take_ended::<EndedFleurFair>(world, settled.scene);
    if settled.result.outcome != DungeonOutcome::Success {
        return;
    }

    let running = fleur_fair_plays(world, settled.scene).into_iter().next();
    let running = running.and_then(|play| world.get::<FleurFairPlay>(play));
    let reward_id = running.map(|held| held.success_reward_id);
    let reward_id = reward_id.or(ended.map(|ended| ended.success_reward_id));
    let Some(reward_id) = reward_id else {
        return;
    };

    for settle in &settled.players {
        let won = FleurFairDungeonWon {
            uid: settle.uid,
            reward_id: RewardId(reward_id),
        };
        emit(world, won);
    }
}

/// Official `toClient`'s `fleur_fair_info`; the 7.2 message (field 1631) has none of its fields.
pub(super) fn fill(world: &World, play: Entity, info: &mut MultistagePlayInfo) {
    let Some(held) = world.get::<FleurFairPlay>(play) else {
        return;
    };

    info.detail = Some(InfoDetail::FleurFairInfo(InBattleFleurFairInfo {
        ability_group_id_list: held.ability_groups.values().copied().collect(),
        gallery_id_list: held.gallery_ids.clone(),
        preview_stage_index: held.preview_stage_index,
        gallery_stage_index: held.gallery_stage_index,
        preview_display_duration: held.preview_display_duration,
        ..InBattleFleurFairInfo::default()
    }));
}

/// 0 for a uid the play does not know.
pub fn energy(world: &World, play: Entity, uid: Uid) -> u32 {
    world
        .get::<FleurFairPlay>(play)
        .and_then(|held| held.players.get(&uid))
        .map_or(0, |player| player.energy)
}

/// Official `addPlayerEnergy`, or `subPlayerEnergy` of the magnitude below 0, floored at 0.
pub fn add_energy(world: &mut World, play: Entity, uid: Uid, delta: i32) {
    let held = energy(world, play, uid);
    let energy = if delta < 0 {
        held.saturating_sub(delta.unsigned_abs())
    } else {
        held.saturating_add(delta.unsigned_abs())
    };

    set_energy(world, play, uid, energy);
}

/// Official `setPlayerEnergy`: capped at the section's limit, told to the player in the scene.
pub fn set_energy(world: &mut World, play: Entity, uid: Uid, energy: u32) {
    let Some(mut held) = world.get_mut::<FleurFairPlay>(play) else {
        return;
    };
    let energy = energy.min(held.energy_limit);
    let player = held.players.entry(uid).or_default();
    player.min_energy = player.min_energy.min(energy);
    player.energy = energy;
    notify_energy(world, play, uid);
}

/// Official `notifyPlayerEnergy`, to the uid only while it is in the play's scene.
fn notify_energy(world: &mut World, play: Entity, uid: Uid) {
    let Some(scene) = world.get::<MultistagePlay>(play).map(|held| held.scene) else {
        return;
    };
    if !players_in_scene(world, scene).contains(&uid) {
        return;
    }

    let notify = FleurFairBuffEnergyNotify {
        energy: energy(world, play, uid),
        ..FleurFairBuffEnergyNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub fn gallery_ids(world: &World, play: Entity) -> Vec<u32> {
    world
        .get::<FleurFairPlay>(play)
        .map(|held| held.gallery_ids.clone())
        .unwrap_or_default()
}

pub fn gallery_temp_value(world: &World, play: Entity, key: &str) -> i32 {
    world
        .get::<FleurFairPlay>(play)
        .and_then(|held| held.gallery_temp_values.get(key).copied())
        .unwrap_or(0)
}

/// Official `onFinishGalleryStageByUid`; its notify has no command to send.
pub fn finish_gallery_stage(world: &World, play: Entity, uid: Uid) -> Result<(), PlayError> {
    let refused = |why| Err(PlayError::MultistageRefused(why));
    let Some(stage) = world.get::<MultistagePlay>(play) else {
        return refused("no play");
    };
    if stage.stage_type != GALLERY {
        return refused("not a fleur fair gallery stage");
    }
    if !players_in_scene(world, stage.scene).contains(&uid) {
        return refused("the uid is not in the fleur fair scene");
    }

    Ok(())
}

/// Official `onPostEnterScene`, a same-scene transfer included.
pub(crate) fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    for play in fleur_fair_plays(world, scene) {
        let stage_type = world
            .get::<MultistagePlay>(play)
            .map(|held| held.stage_type);
        let Some(mut held) = world.get_mut::<FleurFairPlay>(play) else {
            continue;
        };
        let player = FleurFairPlayer {
            energy: held.initial_energy,
            min_energy: held.initial_energy,
            ..FleurFairPlayer::default()
        };
        held.players.entry(event.uid).or_insert(player);
        if stage_type == Some(PREVIEW) && held.preview_entered.insert(event.uid) {
            try_all_entered(world, play);
        }
        notify_energy(world, play, event.uid);
        super::notify_player(world, play, event.uid);
    }
}

/// Official `onLeaveScene`, as a leave hook: a last leaver's scene despawns before any event.
pub(crate) fn on_player_leaving(world: &mut World, player: Entity) {
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    for play in fleur_fair_plays(world, scene) {
        change_player_groups(world, play, uid, false);
        if let Some(mut held) = world.get_mut::<FleurFairPlay>(play) {
            held.team.remove(&uid);
        }
    }
}

fn fleur_fair_plays(world: &World, scene: Entity) -> Vec<Entity> {
    let Some(plays) = world.get::<SceneMultistagePlays>(scene) else {
        return Vec::new();
    };

    plays
        .0
        .values()
        .copied()
        .filter(|play| world.get::<FleurFairPlay>(*play).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::MultistagePlayInfoNotify;
    use open_shen_world_ability::AbilityGroups;
    use open_shen_world_dungeon::{DungeonDef, DungeonOutcome, FailReason, settle};
    use open_shen_world_scene::enter::leave_world;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::events::{FleurFairDungeonFinished, FleurFairDungeonWon};
    use crate::multistage::{self, end_stage, start_stage};
    use crate::testing::*;

    const FLEUR_FAIR: u32 = 2;

    fn reads(harness: &mut Harness) {
        let section = |_: &World, uid| (uid == OWNER).then_some((FLEUR_FAIR_ACTIVITY, 1));
        harness.world.insert_resource(FleurFairReads { section });
    }

    fn make_dungeon(harness: &mut Harness, team: &[Uid]) {
        let scene = harness.scene();
        let def = DungeonDef::resolve(harness.world.resource::<GameData>(), DUNGEON).unwrap();
        let mut instance = DungeonScene::new(def, OWNER, None);
        instance.team = team.iter().copied().collect();
        instance.players = team.to_vec();
        instance.multi_player = team.len() > 1;
        harness.world.entity_mut(scene).insert(instance);
    }

    fn init(harness: &mut Harness, players: &[Uid]) -> Result<Entity, PlayError> {
        let scene = harness.scene();
        multistage::init(
            &mut harness.world,
            scene,
            CONTROL_GROUP,
            1,
            FLEUR_FAIR,
            players.iter().copied().collect(),
            &BTreeMap::new(),
        )
    }

    fn play(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        reads(harness);
        make_dungeon(harness, &[OWNER]);
        let play = init(harness, &[OWNER]).unwrap();
        harness.settle();
        harness.drain();
        harness.sequence();
        play
    }

    fn held(harness: &Harness, play: Entity) -> &FleurFairPlay {
        harness.world.get::<FleurFairPlay>(play).unwrap()
    }

    fn params(pairs: &[(&str, u32)]) -> BTreeMap<String, u32> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value))
            .collect()
    }

    fn avatar_groups(harness: &Harness, uid: Uid) -> BTreeSet<String> {
        let groups = harness.world.get::<AbilityGroups>(harness.player(uid));
        groups
            .map(|groups| groups.held(GroupTarget::Avatars).clone())
            .unwrap_or_default()
    }

    #[test]
    fn init_needs_the_owners_section_a_gallery_per_room_a_dungeon_and_every_uid_in_the_scene() {
        let mut harness = Harness::new();
        harness.load_control_group();

        let no_section = init(&mut harness, &[OWNER]);
        reads(&mut harness);
        let open_world = init(&mut harness, &[OWNER]);
        make_dungeon(&mut harness, &[OWNER]);
        let stranger = init(&mut harness, &[OWNER, Uid(404)]);
        let section = |_: &World, _| Some((FLEUR_FAIR_ACTIVITY, 2));
        harness.world.insert_resource(FleurFairReads { section });
        let weightless_room = init(&mut harness, &[OWNER]);
        reads(&mut harness);
        let made = init(&mut harness, &[OWNER]).unwrap();

        assert!(no_section.is_err() && open_world.is_err() && stranger.is_err());
        assert!(weightless_room.is_err());
        let held = held(&harness, made);
        assert_eq!(
            (held.activity_id, held.section_id),
            (FLEUR_FAIR_ACTIVITY, 1)
        );
        assert_eq!(held.gallery_ids, FLEUR_FAIR_GALLERIES);
        assert_eq!(
            held.ability_groups,
            BTreeMap::from([(100, 13), (200, 19), (300, 18)])
        );
        let player = FleurFairPlayer {
            energy: 100,
            min_energy: 100,
            ..FleurFairPlayer::default()
        };
        assert_eq!(held.players, BTreeMap::from([(OWNER, player)]));
        assert_eq!(held.team, BTreeSet::from([OWNER]));
    }

    #[test]
    fn energy_adds_floors_at_zero_caps_at_the_limit_and_tells_the_player() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;

        add_energy(world, play, OWNER, 50);
        let added = energy(world, play, OWNER);
        add_energy(world, play, OWNER, -500);
        let floored = energy(world, play, OWNER);
        set_energy(world, play, OWNER, 900);

        assert_eq!((added, floored), (150, 0));
        assert_eq!(energy(world, play, OWNER), 500);
        assert_eq!(energy(world, play, Uid(404)), 0);
        assert_eq!(held(&harness, play).players[&OWNER].min_energy, 0);
        let sent = harness.sent::<FleurFairBuffEnergyNotify>();
        let told: Vec<_> = sent
            .iter()
            .map(|(to, notify)| (to.clone(), notify.energy))
            .collect();
        let to_owner = |energy| (Recipient::Player(OWNER), energy);
        assert_eq!(told, [to_owner(150), to_owner(0), to_owner(500)]);
    }

    #[test]
    fn the_preview_keeps_its_index_before_its_duration_and_a_gallery_needs_a_room() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let world = &mut harness.world;
        let preview = params(&[("preview_stage_index", 1), ("preview_display_duration", 5)]);
        let gallery = |index| params(&[("gallery_stage_index", index)]);

        let bare = start_stage(world, play, 30, PREVIEW, "PreviewStage_1", &BTreeMap::new());
        start_stage(world, play, 30, PREVIEW, "PreviewStage_1", &preview).unwrap();
        let index_only = params(&[("preview_stage_index", 4)]);
        let no_duration = start_stage(world, play, 30, PREVIEW, "PreviewStage_2", &index_only);
        let zero = start_stage(world, play, 30, GALLERY, "GalleryStage_1", &gallery(0));
        let past = start_stage(world, play, 30, GALLERY, "GalleryStage_1", &gallery(3));
        start_stage(world, play, 30, GALLERY, "GalleryStage_2", &gallery(2)).unwrap();

        assert!(bare.is_err() && no_duration.is_err() && zero.is_err() && past.is_err());
        let held = held(&harness, play);
        assert_eq!(
            (held.preview_stage_index, held.preview_display_duration),
            (4, 5)
        );
        assert_eq!(held.gallery_stage_index, 2);
    }

    #[test]
    fn the_boss_stage_gives_the_groups_the_energy_reached_and_the_end_takes_them() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        set_energy(&mut harness.world, play, OWNER, 250);

        start_stage(
            &mut harness.world,
            play,
            60,
            BOSS,
            "BossStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        let during = avatar_groups(&harness, OWNER);
        multistage::end(&mut harness.world, play, true);

        let expected = BTreeSet::from([FLEUR_GROUPS[0].to_owned(), FLEUR_GROUPS[1].to_owned()]);
        assert_eq!(during, expected);
        assert!(avatar_groups(&harness, OWNER).is_empty());
    }

    #[test]
    fn a_boss_stage_running_out_fails_and_each_stage_counts_its_seconds() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let gallery = params(&[("gallery_stage_index", 1)]);

        start_stage(
            &mut harness.world,
            play,
            0,
            GALLERY,
            "GalleryStage_1",
            &gallery,
        )
        .unwrap();
        harness.advance(Duration::from_secs(4));
        end_stage(&mut harness.world, play, true);
        start_stage(
            &mut harness.world,
            play,
            5,
            BOSS,
            "BossStage_1",
            &BTreeMap::new(),
        )
        .unwrap();
        harness.settle();
        harness.sequence();
        harness.advance(Duration::from_secs(6));
        end_stage(&mut harness.world, play, true);
        harness.settle();

        assert_eq!(harness.sequence(), ["9 stage 63 1 5 0 BossStage_1"]);
        let held = held(&harness, play);
        assert_eq!(held.gallery_cost_s, 4);
        assert_eq!(held.boss_cost_s, 5);
    }

    #[test]
    fn finishing_a_gallery_stage_needs_that_stage_and_the_player_in_the_scene() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let gallery = params(&[("gallery_stage_index", 1)]);

        let before = finish_gallery_stage(&harness.world, play, OWNER);
        start_stage(
            &mut harness.world,
            play,
            30,
            GALLERY,
            "GalleryStage_1",
            &gallery,
        )
        .unwrap();
        let stranger = finish_gallery_stage(&harness.world, play, Uid(404));

        assert!(before.is_err() && stranger.is_err());
        assert!(finish_gallery_stage(&harness.world, play, OWNER).is_ok());
        assert_eq!(gallery_temp_value(&harness.world, play, "score"), 0);
    }

    #[test]
    fn the_info_carries_the_galleries_groups_and_stage_indexes() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let preview = params(&[("preview_stage_index", 1), ("preview_display_duration", 5)]);

        start_stage(
            &mut harness.world,
            play,
            30,
            PREVIEW,
            "PreviewStage_1",
            &preview,
        )
        .unwrap();

        let sent = harness.sent::<MultistagePlayInfoNotify>();
        let info = sent[0].1.info.clone().unwrap();
        assert_eq!(info.play_type, FLEUR_FAIR);
        let Some(InfoDetail::FleurFairInfo(fleur_fair)) = info.detail else {
            panic!("no fleur_fair_info");
        };
        assert_eq!(fleur_fair.gallery_id_list, FLEUR_FAIR_GALLERIES);
        assert_eq!(fleur_fair.ability_group_id_list, [13, 19, 18]);
        assert_eq!(
            (
                fleur_fair.preview_stage_index,
                fleur_fair.preview_display_duration
            ),
            (1, 5)
        );
        assert_eq!(gallery_ids(&harness.world, play), FLEUR_FAIR_GALLERIES);
    }

    #[test]
    fn the_whole_team_entering_a_co_op_preview_raises_the_all_enter_event() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        reads(&mut harness);
        make_dungeon(&mut harness, &[OWNER, GUEST]);
        let play = init(&mut harness, &[OWNER, GUEST]).unwrap();
        let preview = params(&[("preview_stage_index", 1), ("preview_display_duration", 5)]);
        start_stage(
            &mut harness.world,
            play,
            30,
            PREVIEW,
            "PreviewStage_1",
            &preview,
        )
        .unwrap();
        harness.settle();
        harness.sequence();

        harness.transfer(OWNER, BIG_WORLD);
        let one = harness.sequence();
        harness.transfer(GUEST, BIG_WORLD);

        assert!(one.is_empty());
        assert_eq!(harness.sequence(), ["9 stage 73 1 6 0 PreviewStage_1"]);
    }

    fn boss_stage(harness: &mut Harness, play: Entity) {
        let none = BTreeMap::new();
        start_stage(&mut harness.world, play, 60, BOSS, "BossStage_1", &none).unwrap();
    }

    #[test]
    fn a_player_leaving_mid_boss_drops_from_the_team_and_loses_its_groups() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        reads(&mut harness);
        make_dungeon(&mut harness, &[OWNER, GUEST]);
        let play = init(&mut harness, &[OWNER, GUEST]).unwrap();
        boss_stage(&mut harness, play);
        let guest_during = avatar_groups(&harness, GUEST);

        harness.transfer(GUEST, OTHER_SCENE);

        assert_eq!(guest_during, BTreeSet::from([FLEUR_GROUPS[0].to_owned()]));
        assert!(avatar_groups(&harness, GUEST).is_empty());
        assert_eq!(avatar_groups(&harness, OWNER).len(), 1);
        assert_eq!(held(&harness, play).team, BTreeSet::from([OWNER]));
    }

    #[test]
    fn the_last_player_leaving_mid_boss_loses_its_groups_before_the_scene_goes() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        boss_stage(&mut harness, play);
        let during = avatar_groups(&harness, OWNER);
        let (player, scene) = (harness.player(OWNER), harness.scene());

        leave_world(&mut harness.world, player);
        despawn_scene(&mut harness.world, scene);
        harness.settle();

        assert_eq!(during, BTreeSet::from([FLEUR_GROUPS[0].to_owned()]));
        assert!(avatar_groups(&harness, OWNER).is_empty());
    }

    #[test]
    fn the_end_tells_each_scene_player_its_costs_energy_galleries_values_and_buffs() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        let gallery = params(&[("gallery_stage_index", 1)]);
        start_stage(
            &mut harness.world,
            play,
            0,
            GALLERY,
            "GalleryStage_1",
            &gallery,
        )
        .unwrap();
        harness.advance(Duration::from_secs(4));
        end_stage(&mut harness.world, play, true);
        set_energy(&mut harness.world, play, OWNER, 60);
        set_energy(&mut harness.world, play, OWNER, 300);
        boss_stage(&mut harness, play);
        harness.advance(Duration::from_secs(5));
        multistage::set_uid_value(&mut harness.world, play, OWNER, "watcher_hit_by_floor", 2);

        multistage::end(&mut harness.world, play, true);
        harness.settle();

        let finished = FleurFairDungeonFinished {
            uid: OWNER,
            success: true,
            gallery_cost_s: 4,
            boss_cost_s: 5,
            min_energy: 60,
            gallery_ids: FLEUR_FAIR_GALLERIES.to_vec(),
            uid_values: BTreeMap::from([("watcher_hit_by_floor".to_owned(), 2)]),
            buff_num: 3,
        };
        assert_eq!(harness.events::<FleurFairDungeonFinished>(), [finished]);
    }

    #[test]
    fn a_player_who_missed_the_boss_stage_finishes_with_no_buffs() {
        let mut harness = Harness::new();
        let play = play(&mut harness);

        multistage::end(&mut harness.world, play, false);
        harness.settle();

        let finished = harness.events::<FleurFairDungeonFinished>();
        assert_eq!(finished.len(), 1);
        assert!(!finished[0].success);
        assert_eq!((finished[0].buff_num, finished[0].min_energy), (0, 100));
    }

    #[test]
    fn a_won_dungeon_grants_each_settled_player_the_sections_reward_and_a_loss_none() {
        let mut won = Harness::new();
        let won_play = play(&mut won);
        let mut lost = Harness::new();
        let lost_play = play(&mut lost);

        multistage::end(&mut won.world, won_play, true);
        let scene = won.scene();
        settle(&mut won.world, scene, DungeonOutcome::Success);
        won.settle();
        let scene = lost.scene();
        settle(
            &mut lost.world,
            scene,
            DungeonOutcome::Fail(FailReason::Script),
        );
        multistage::end(&mut lost.world, lost_play, false);
        lost.settle();

        let reward = FleurFairDungeonWon {
            uid: OWNER,
            reward_id: RewardId(FLEUR_FAIR_REWARD),
        };
        assert_eq!(won.events::<FleurFairDungeonWon>(), [reward]);
        assert!(lost.events::<FleurFairDungeonWon>().is_empty());
    }

    #[test]
    fn a_win_while_the_play_runs_grants_the_reward_too() {
        let mut harness = Harness::new();
        play(&mut harness);

        let scene = harness.scene();
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        assert_eq!(harness.events::<FleurFairDungeonWon>().len(), 1);
    }

    #[test]
    fn a_restart_in_place_pays_nothing_from_the_last_runs_play() {
        let mut harness = Harness::new();
        let play = play(&mut harness);
        multistage::end(&mut harness.world, play, true);
        let scene = harness.scene();
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        make_dungeon(&mut harness, &[OWNER]);
        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();

        assert_eq!(harness.events::<FleurFairDungeonWon>().len(), 1);
    }
}
