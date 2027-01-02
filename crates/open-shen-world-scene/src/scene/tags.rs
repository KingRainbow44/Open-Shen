use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    LevelTagDataNotify, SceneChangeTagReq, SceneChangeTagRsp, SceneDataNotify,
};
use open_shen_resources::{LevelTagRow, SceneRow, SceneTables};
use open_shen_types::{QuestId, Retcode, SceneId, SceneType, TalkId, Vec3};
use tracing::debug;

use crate::area::broadcast_world_scene_list;
use crate::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use crate::error::SceneError;
use crate::events::{LevelTagChanged, SceneTagChanged};
use crate::ids::{LevelTagId, SceneTagId};
use crate::movement::location::PlayerLocation;
use crate::scene::level_config::notified_level_configs;
use crate::scene::{players_in_scene, scene_entity};
use crate::world::{OwnedWorld, WorldState, owned_world, owned_world_mut};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagOp {
    Add,
    Remove,
    Reload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTagOp {
    pub tag: SceneTagId,
    pub op: TagOp,
}

/// The player's own big world's tag ops by scene, carried by its presence save into other worlds.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnWorldTags(pub BTreeMap<SceneId, Vec<SceneTagOp>>);

/// The owned world's tag ops where `player` owns one here, else the copy it was loaded with.
pub(crate) fn own_world_tags(world: &World, player: Entity) -> OwnWorldTags {
    let Some(owned) = world.get::<OwnedWorld>(player) else {
        return world
            .get::<OwnWorldTags>(player)
            .cloned()
            .unwrap_or_default();
    };
    let scenes = owned.scenes.iter().filter(|(scene_id, scene)| {
        !scene.tag_ops.is_empty() && !is_transient_dungeon(world, **scene_id)
    });

    OwnWorldTags(
        scenes
            .map(|(scene_id, scene)| (*scene_id, scene.tag_ops.clone()))
            .collect(),
    )
}

/// `isDefaultValid` rows with the owner's ops applied, ascending.
///
/// `cond` is ignored here.
pub fn active_scene_tags(world: &World, scene_id: SceneId) -> Vec<SceneTagId> {
    let ops = owned_world(world)
        .and_then(|owned| owned.scenes.get(&scene_id))
        .map_or(&[][..], |scene| &scene.tag_ops[..]);
    scene_tags_with(world, scene_id, ops)
}

/// The `isDefaultValid` rows of `scene_id` with `ops` applied, ascending.
pub(crate) fn scene_tags_with(
    world: &World,
    scene_id: SceneId,
    ops: &[SceneTagOp],
) -> Vec<SceneTagId> {
    let data = &world.resource::<GameData>().0;
    let defaults: Vec<SceneTagId> = data
        .scene()
        .scene_tags
        .iter()
        .filter(|row| row.scene_id == scene_id && row.is_default_valid)
        .map(|row| SceneTagId(row.id))
        .collect();

    apply_tag_ops(&defaults, ops)
}

/// Pure: `defaults` with `ops` applied in order, ascending.
pub fn apply_tag_ops(defaults: &[SceneTagId], ops: &[SceneTagOp]) -> Vec<SceneTagId> {
    let mut active: BTreeSet<SceneTagId> = defaults.iter().copied().collect();
    for op in ops {
        match op.op {
            TagOp::Add => {
                active.insert(op.tag);
            }
            TagOp::Remove => {
                active.remove(&op.tag);
            }
            TagOp::Reload if defaults.contains(&op.tag) => {
                active.insert(op.tag);
            }
            TagOp::Reload => {
                active.remove(&op.tag);
            }
        }
    }

    active.into_iter().collect()
}

/// Keeps one op per tag.
///
/// `Reload` only drops the earlier one, so the default applies again.
pub fn record_tag_op(ops: &mut Vec<SceneTagOp>, op: SceneTagOp) {
    ops.retain(|earlier| earlier.tag != op.tag);
    if op.op != TagOp::Reload {
        ops.push(op);
    }
}

/// World, room, a created persistent dungeon or the owner's own.
pub fn scene_tags_reachable(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.scene().scenes.get(scene_id) else {
        return false;
    };

    match row.scene_type {
        SceneType::World | SceneType::Room => true,
        SceneType::Dungeon if row.is_transient_dungeon() => owner_scene_id(world) == Some(scene_id),
        SceneType::Dungeon => {
            owned_world(world).is_some_and(|owned| owned.scenes.contains_key(&scene_id))
        }
        _ => false,
    }
}

fn owner_scene_id(world: &World) -> Option<SceneId> {
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(owner)?;

    world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id)
}

/// A transient dungeon's tags live on the instance, so they end with it.
pub fn take_instance_tags(world: &mut World, scene_id: SceneId) -> Option<Vec<SceneTagOp>> {
    if !is_transient_dungeon(world, scene_id) {
        return None;
    }
    let mut owned = owned_world_mut(world)?;
    let scene = owned.scenes.get_mut(&scene_id)?;

    Some(std::mem::take(&mut scene.tag_ops))
}

pub(crate) fn is_transient_dungeon(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .scenes
        .get(scene_id)
        .is_some_and(SceneRow::is_transient_dungeon)
}

/// Sets a scene tag for the `SetSceneTag` intent.
///
/// `UnreachableTags` per `scene_tags_reachable`, `ForeignTag` per row.
pub fn set_scene_tag(
    world: &mut World,
    scene_id: SceneId,
    op: SceneTagOp,
) -> Result<(), SceneError> {
    if !scene_tags_reachable(world, scene_id) {
        return Err(SceneError::UnreachableTags(scene_id));
    }

    let data = &world.resource::<GameData>().0;
    let belongs = data
        .scene()
        .scene_tags
        .get(op.tag.0)
        .is_some_and(|row| row.scene_id == scene_id);
    if !belongs {
        return Err(SceneError::ForeignTag { scene: scene_id, tag: op.tag });
    }

    apply_scene_tag_ops(world, &[(scene_id, op)], None);

    Ok(())
}

pub type RunsQuestTalkFn = fn(&World, Entity, QuestId, TalkId) -> bool;

/// Does the player run the quest, with the talk one of its parent's when it isn't 0?
///
/// script-player-quest installs it. Unset reads as no.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct QuestTalkHook(pub Option<RunsQuestTalkFn>);

/// Adds or removes a tag of the owner's own world for the client.
///
/// 7.2 doesn't name the reply, so the gate drops it.
pub(crate) fn on_change_scene_tag(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneChangeTagReq,
) -> SceneChangeTagRsp {
    let retcode = match change_scene_tag(world, ctx, &req) {
        Ok(()) => Retcode::SUCC,
        Err(error) => {
            debug!("{} scene tag change {req:?} refused: {error}", ctx.uid);
            error.retcode()
        }
    };

    SceneChangeTagRsp { retcode: retcode.0, ..SceneChangeTagRsp::default() }
}

fn change_scene_tag(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &SceneChangeTagReq,
) -> Result<(), SceneError> {
    if world.resource::<WorldState>().owner != ctx.uid {
        return Err(SceneError::NotSceneOwner(ctx.uid));
    }

    let (quest, talk) = (QuestId(req.quest_id), TalkId(req.talk_id));
    let runs = world
        .get_resource::<QuestTalkHook>()
        .and_then(|hook| hook.0)
        .is_some_and(|runs| runs(world, ctx.player, quest, talk));
    if !runs {
        return Err(SceneError::QuestNotRunning { quest, talk });
    }

    let tag = SceneTagId(req.scene_tag_id);
    let tags = &world.resource::<GameData>().0.scene().scene_tags;
    let Some(row) = tags.get(tag.0) else {
        return Err(SceneError::UnknownTag(tag));
    };

    let scene_id = row.scene_id;
    let op = if req.is_add {
        TagOp::Add
    } else {
        TagOp::Remove
    };

    set_scene_tag(world, scene_id, SceneTagOp { tag, op })
}

/// The changed tags, then each untouched subgroup's initial tag.
pub fn current_level_tags(world: &World) -> Vec<LevelTagId> {
    let tables = world.resource::<GameData>().0.scene();
    let mut current: Vec<LevelTagId> = owned_world(world)
        .map(|owned| owned.level_tags.iter().copied().collect())
        .unwrap_or_default();
    let changed: BTreeSet<(u32, usize)> = current
        .iter()
        .filter_map(|tag| tables.level_tag_subgroup(tag.0))
        .collect();
    let initial: BTreeSet<u32> = tables
        .level_tag_groups
        .iter()
        .flat_map(|row| row.initial_level_tag_id_list.iter().copied())
        .collect();

    for tag in initial {
        let subgroup = tables.level_tag_subgroup(tag);
        if subgroup.is_none_or(|subgroup| !changed.contains(&subgroup)) {
            current.push(LevelTagId(tag));
        }
    }

    current
}

/// The n-th scene player's reload spot, the last past the end.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainJump {
    pub positions: Vec<Vec3>,
    pub rot: Vec3,
}

/// Its subgroup's tag gives way.
///
/// A tag in no series drops none.
pub fn change_level_tag(
    world: &mut World,
    scene_id: SceneId,
    tag: LevelTagId,
) -> Result<(), SceneError> {
    change_level_tag_jumping(world, scene_id, tag, None)
}

/// Changes a level tag, optionally with a terrain jump.
///
/// A `jump` reloads `scene_id` when the tag changes a scene tag there.
pub fn change_level_tag_jumping(
    world: &mut World,
    scene_id: SceneId,
    tag: LevelTagId,
    jump: Option<&TerrainJump>,
) -> Result<(), SceneError> {
    // Step 1: Validate the tag against the scene and the world.
    let data = world.resource::<GameData>().0.clone();
    let tables = data.scene();
    let foreign = SceneError::ForeignLevelTag { scene: scene_id, tag };
    let row = tables
        .level_tags
        .get(tag.0)
        .filter(|row| row.scene_id == scene_id)
        .ok_or(foreign)?;
    let subgroup = tables.level_tag_subgroup(tag.0);

    if owned_world(world).is_none() {
        debug!("level tag {tag:?} with the owner away, ignored");
        return Ok(());
    }

    let current = current_level_tags(world);
    if current.contains(&tag) {
        return Err(SceneError::LevelTagActive(tag));
    }

    // Step 2: Work out which tags give way and which scene tags change.
    let removed: Vec<LevelTagId> = current
        .into_iter()
        .filter(|active| subgroup.is_some() && tables.level_tag_subgroup(active.0) == subgroup)
        .collect();
    let ops = level_tag_scene_ops(tables, tag, row);

    // Step 3: Apply them to the owned world.
    let mut owned = owned_world_mut(world).expect("the owned world was read above");
    for old in &removed {
        owned.level_tags.remove(old);
    }

    owned.level_tags.insert(tag);

    apply_scene_tag_ops(world, &ops, jump.map(|jump| (scene_id, jump)));

    // Step 4: Tell the world and the listeners.
    notify_level_tags(world);

    let changed = LevelTagChanged {
        scene_id,
        removed,
        added: tag,
        load_groups: row.load_dynamic_group_list.clone(),
    };

    emit(world, changed);

    Ok(())
}

/// The scene tag ops a level tag sets and clears, with the scene each belongs to.
fn level_tag_scene_ops(
    tables: &SceneTables,
    tag: LevelTagId,
    row: &LevelTagRow,
) -> Vec<(SceneId, SceneTagOp)> {
    let added = row
        .add_scene_tag_id_list
        .iter()
        .map(|&tag| scene_tag_op(tag, TagOp::Add));
    let dropped = row
        .remove_scene_tag_id_list
        .iter()
        .map(|&tag| scene_tag_op(tag, TagOp::Remove));

    added
        .chain(dropped)
        .filter_map(|op| {
            let scene = tables.scene_tags.get(op.tag.0).map(|row| row.scene_id);
            if scene.is_none() {
                debug!(
                    "level tag {tag:?} names scene tag {:?}, which has no row",
                    op.tag
                );
            }
            scene.map(|scene| (scene, op))
        })
        .collect()
}

fn notify_level_tags(world: &mut World) {
    let notify = LevelTagDataNotify {
        level_tag_id_list: current_level_tags(world)
            .into_iter()
            .map(|tag| tag.0)
            .collect(),
        ..LevelTagDataNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);
}

fn scene_tag_op(tag: u32, op: TagOp) -> SceneTagOp {
    SceneTagOp { tag: SceneTagId(tag), op }
}

/// Records the ops, then one `SceneDataNotify` per scene touched and one world scene list.
fn apply_scene_tag_ops(
    world: &mut World,
    ops: &[(SceneId, SceneTagOp)],
    jump: Option<(SceneId, &TerrainJump)>,
) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("scene tag ops {ops:?} with the owner away, ignored");
        return;
    };

    for (scene_id, op) in ops {
        let scene = owned.scenes.entry(*scene_id).or_default();
        record_tag_op(&mut scene.tag_ops, *op);
    }

    let scenes: BTreeSet<SceneId> = ops.iter().map(|(scene_id, _)| *scene_id).collect();
    for scene_id in &scenes {
        let Some(scene) = scene_entity(world, *scene_id) else {
            continue;
        };

        let jump = jump.filter(|(jump_scene, _)| jump_scene == scene_id);
        if jump.is_some() || loads_terrain(world, *scene_id, ops) {
            reload_terrain(world, scene, jump.map(|(_, jump)| jump));
        }

        let tags: Vec<u32> = active_scene_tags(world, *scene_id)
            .into_iter()
            .map(|tag| tag.0)
            .collect();
        retag_queued_entries(world, *scene_id, &tags);

        let notify = SceneDataNotify {
            map_layer_info: crate::area::world_map_layers(world, *scene_id),
            scene_tag_id_list: tags,
            level_config_name_list: notified_level_configs(world, scene),
            ..SceneDataNotify::default()
        };

        send(
            world,
            Recipient::Players(players_in_scene(world, scene)),
            notify,
        );
    }

    // The list is broadcast only for a `SCENE_WORLD` scene.
    let rows = &world.resource::<GameData>().0.scene().scenes;
    let world_scene = scenes.iter().any(|scene_id| {
        let row = rows.get(*scene_id);
        row.is_some_and(|row| row.scene_type == SceneType::World)
    });

    if world_scene && world.resource::<WorldOwner>().kind == WorldKind::Big {
        broadcast_world_scene_list(world, None);
    }

    for &(scene_id, op) in ops {
        let changed = SceneTagChanged { scene_id, tag: op.tag, op: op.op };
        emit(world, changed);
    }
}

/// The client loads a scene by its entry notify's tags, later ones don't change its look.
fn retag_queued_entries(world: &mut World, scene_id: SceneId, tags: &[u32]) {
    for packet in world.resource_mut::<Outbox>().packets_mut() {
        if let Packet::PlayerEnterSceneNotify(entry) = packet
            && entry.scene_id == scene_id.0
        {
            entry.scene_tag_id_list = tags.to_vec();
        }
    }
}

/// One op on a tag without `isSkipLoading` reloads the scene.
fn loads_terrain(world: &World, scene_id: SceneId, ops: &[(SceneId, SceneTagOp)]) -> bool {
    let tags = &world.resource::<GameData>().0.scene().scene_tags;
    ops.iter()
        .filter(|(scene, _)| *scene == scene_id)
        .filter_map(|(_, op)| tags.get(op.tag.0))
        .any(|row| !row.is_skip_loading)
}

/// Each player jumps in place, or to its `jump` spot.
pub fn reload_terrain(world: &mut World, scene: Entity, jump: Option<&TerrainJump>) {
    let mut index = 0;
    for uid in players_in_scene(world, scene) {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };

        let Some(presence) = world.get::<ScenePresence>(player).copied() else {
            continue;
        };

        let location = world
            .get::<PlayerLocation>(player)
            .copied()
            .unwrap_or_default();
        let spot = jump.and_then(|jump| {
            let spots = &jump.positions;
            spots.get(index).or(spots.last()).copied()
        });

        index += 1;
        let pos = spot.unwrap_or(location.pos);
        let rot = jump.map_or(location.rot, |jump| jump.rot);
        let dest = TransferDest::Pos { scene_id: presence.scene_id, pos, rot: Some(rot) };

        if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::ReloadTerrain) {
            debug!(
                "{uid} keeps the old terrain of {}: {retcode:?}",
                presence.scene_id
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Command;
    use open_shen_proto::game::{
        EnterType, PlayerEnterSceneNotify, PlayerWorldSceneInfoListNotify,
    };
    use open_shen_types::{GroupId, Uid, Vec3};

    use super::*;
    use crate::enter::Entering;
    use crate::events::WorldSceneListSent;
    use crate::kind::SceneKind;
    use crate::scene::despawn_scene;
    use crate::testing;
    use crate::world::OwnedScene;

    fn op(tag: u32, op: TagOp) -> SceneTagOp {
        SceneTagOp { tag: SceneTagId(tag), op }
    }

    #[test]
    fn apply_tag_ops_applies_ops_in_order_over_defaults() {
        let defaults = [SceneTagId(7), SceneTagId(3)];
        let ops = [
            op(5, TagOp::Add),
            op(3, TagOp::Remove),
            op(9, TagOp::Add),
            op(9, TagOp::Remove),
        ];
        assert_eq!(
            apply_tag_ops(&defaults, &ops),
            [SceneTagId(5), SceneTagId(7)]
        );
    }

    #[test]
    fn active_scene_tags_are_every_default_with_the_owner_ops() {
        let mut harness = crate::testing::harness();
        harness.entered_owner();
        assert_eq!(
            active_scene_tags(&harness.world, SceneId(3)),
            [testing::DEFAULT_TAG, testing::COND_TAG]
        );

        let mut owned = crate::world::owned_world_mut(&mut harness.world).unwrap();
        let scene = owned.scenes.entry(SceneId(3)).or_default();
        scene.tag_ops.push(op(testing::OPTIONAL_TAG.0, TagOp::Add));
        scene
            .tag_ops
            .push(op(testing::DEFAULT_TAG.0, TagOp::Remove));

        assert_eq!(
            active_scene_tags(&harness.world, SceneId(3)),
            [testing::COND_TAG, testing::OPTIONAL_TAG]
        );
    }

    #[test]
    fn a_reload_op_restores_the_default() {
        let defaults = [SceneTagId(3)];
        let mut ops = Vec::new();
        record_tag_op(&mut ops, op(3, TagOp::Remove));
        record_tag_op(&mut ops, op(4, TagOp::Add));
        assert_eq!(apply_tag_ops(&defaults, &ops), [SceneTagId(4)]);

        record_tag_op(&mut ops, op(3, TagOp::Reload));
        assert_eq!(ops, [op(4, TagOp::Add)]);
        assert_eq!(
            apply_tag_ops(&defaults, &ops),
            [SceneTagId(3), SceneTagId(4)]
        );
        record_tag_op(&mut ops, op(4, TagOp::Remove));
        assert_eq!(ops, [op(4, TagOp::Remove)]);
    }

    #[test]
    fn a_tag_of_another_scene_is_refused() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let add = |tag: SceneTagId| op(tag.0, TagOp::Add);

        for tag in [testing::LOCKED_WORLD_TAG, SceneTagId(999)] {
            let refused = set_scene_tag(&mut harness.world, SceneId(3), add(tag));
            assert!(matches!(refused, Err(SceneError::ForeignTag { .. })));
        }

        harness.settle();
        assert!(harness.events::<SceneTagChanged>().is_empty());
        let refused = change_level_tag(&mut harness.world, testing::LOCKED_WORLD, testing::NIGHT);
        assert!(matches!(refused, Err(SceneError::ForeignLevelTag { .. })));
    }

    #[test]
    fn a_transient_dungeons_tags_need_the_owner_inside_and_end_with_the_instance() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let added = op(testing::DUNGEON_TAG.0, TagOp::Add);

        let away = set_scene_tag(&mut harness.world, testing::DUNGEON, added);
        assert!(matches!(away, Err(SceneError::UnreachableTags(_))));
        assert!(!scene_tags_reachable(&harness.world, testing::DUNGEON));
        assert!(scene_tags_reachable(&harness.world, testing::LOCKED_WORLD));
        assert!(!scene_tags_reachable(&harness.world, testing::HOME));

        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        harness.join(owner, dungeon);
        assert!(scene_tags_reachable(&harness.world, testing::DUNGEON));
        set_scene_tag(&mut harness.world, testing::DUNGEON, added).unwrap();
        assert_eq!(
            active_scene_tags(&harness.world, testing::DUNGEON),
            [testing::DUNGEON_TAG]
        );

        despawn_scene(&mut harness.world, dungeon);

        assert!(active_scene_tags(&harness.world, testing::DUNGEON).is_empty());
    }

    #[test]
    fn a_dungeon_scene_tag_sends_no_scene_list() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        harness.join(owner, dungeon);
        harness.settle();
        harness.clear_sent();

        let added = op(testing::DUNGEON_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, testing::DUNGEON, added).unwrap();
        harness.settle();

        assert_eq!(harness.sent::<SceneDataNotify>().len(), 1);
        assert!(harness.sent::<PlayerWorldSceneInfoListNotify>().is_empty());
        assert!(harness.events::<WorldSceneListSent>().is_empty());
    }

    #[test]
    fn a_persistent_dungeons_tags_need_it_created_in_this_world() {
        let mut harness = testing::harness();
        harness.entered_owner();

        assert!(!scene_tags_reachable(
            &harness.world,
            testing::PERSISTENT_DUNGEON
        ));
        let mut owned = owned_world_mut(&mut harness.world).unwrap();
        owned
            .scenes
            .insert(testing::PERSISTENT_DUNGEON, OwnedScene::default());

        assert!(scene_tags_reachable(
            &harness.world,
            testing::PERSISTENT_DUNGEON
        ));
    }

    #[test]
    fn setting_a_scene_tag_notifies_the_scene_and_the_world() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.clear_sent();

        let added = op(testing::OPTIONAL_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        let all = [
            testing::DEFAULT_TAG.0,
            testing::COND_TAG.0,
            testing::OPTIONAL_TAG.0,
        ];
        let data = harness.sent::<SceneDataNotify>();
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].0, Recipient::Players(vec![harness.owner]));
        assert_eq!(data[0].1.scene_tag_id_list, all);
        let lists = harness.sent::<PlayerWorldSceneInfoListNotify>();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].0, Recipient::World { except: None });
        assert_eq!(lists[0].1.info_list[0].scene_tag_id_list, all);
        harness.settle();
        let handed = WorldSceneListSent { owner: harness.owner, list: lists[0].1.clone() };
        assert_eq!(harness.events::<WorldSceneListSent>(), [handed]);
        assert_eq!(
            harness.events::<SceneTagChanged>(),
            [SceneTagChanged {
                scene_id: SceneId(3),
                tag: testing::OPTIONAL_TAG,
                op: TagOp::Add,
            }]
        );
    }

    /// A restarted dungeon loads its groups again only after the entry notify is built.
    #[test]
    fn an_entry_notify_not_sent_yet_takes_the_tags_its_scene_got_since() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();
        let again = TransferDest::Born { scene_id: SceneId(3) };
        begin_transfer(&mut harness.world, owner, again, TransferReason::Gm).unwrap();

        let added = op(testing::OPTIONAL_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        let entries = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(entries.len(), 1);
        let tags = &entries[0].1.scene_tag_id_list;
        assert!(tags.contains(&testing::OPTIONAL_TAG.0));
    }

    #[test]
    fn an_entry_notify_into_another_scene_keeps_that_scenes_tags() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };
        begin_transfer(&mut harness.world, owner, dungeon, TransferReason::Gm).unwrap();

        let added = op(testing::OPTIONAL_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        let entries = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(entries.len(), 1);
        let tags = &entries[0].1.scene_tag_id_list;
        assert!(!tags.contains(&testing::OPTIONAL_TAG.0));
    }

    #[test]
    fn changing_the_level_tag_applies_only_the_new_tags_scene_tags() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let tags = |world: &World| active_scene_tags(world, SceneId(3));

        change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT).unwrap();
        assert_eq!(
            tags(&harness.world),
            [testing::COND_TAG, testing::OPTIONAL_TAG]
        );
        harness.clear_sent();

        change_level_tag(&mut harness.world, SceneId(3), testing::DAY).unwrap();

        assert_eq!(tags(&harness.world), [testing::OPTIONAL_TAG]);
        let owned = owned_world(&harness.world).unwrap();
        assert_eq!(owned.level_tags, [testing::DAY].into());
        let levels = harness.sent::<LevelTagDataNotify>();
        assert_eq!(levels.len(), 1);
        assert_eq!(levels[0].0, Recipient::World { except: None });
        assert_eq!(
            levels[0].1.level_tag_id_list,
            [testing::DAY.0, testing::CLEAR.0]
        );
        assert_eq!(harness.sent::<SceneDataNotify>().len(), 1);
        harness.settle();
        let changed = harness.events::<LevelTagChanged>();
        assert_eq!(
            changed.last(),
            Some(&LevelTagChanged {
                scene_id: SceneId(3),
                removed: vec![testing::NIGHT],
                added: testing::DAY,
                load_groups: vec![GroupId(133_003_001)],
            })
        );
    }

    #[test]
    fn a_loading_tag_jumps_each_scene_player_in_place() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        let scene = harness.big_world();
        harness.join(guest, scene);
        let guest_at = PlayerLocation {
            pos: Vec3::new(5.0, 6.0, 7.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
            ..PlayerLocation::default()
        };

        harness.world.entity_mut(guest).insert(guest_at);
        let owner_at = *harness.world.get::<PlayerLocation>(owner).unwrap();
        harness.clear_sent();

        let added = op(testing::LOADING_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        for (player, at) in [(owner, owner_at), (guest, guest_at)] {
            let entering = harness.world.get::<Entering>(player).unwrap();
            assert_eq!(entering.reason, TransferReason::ReloadTerrain);
            assert_eq!(entering.enter_type, EnterType::ENTER_GOTO);
            let dest = entering.dest;
            assert_eq!(
                (dest.scene_id, dest.pos, dest.rot),
                (SceneId(3), at.pos, at.rot)
            );
        }

        let sent = harness.world.resource_mut::<Outbox>().take();
        let kinds: Vec<_> = sent.iter().map(|out| out.packet.kind()).collect();
        let last_enter = kinds
            .iter()
            .rposition(|kind| *kind == PlayerEnterSceneNotify::KIND);
        let data = kinds.iter().position(|kind| *kind == SceneDataNotify::KIND);
        assert!(last_enter.unwrap() < data.unwrap(), "{kinds:?}");
    }

    #[test]
    fn a_level_tag_jump_puts_each_scene_player_on_its_spot_with_the_rot() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let scene = harness.big_world();
        for uid in [20, 30] {
            let guest = harness.add_player(Uid(uid));
            harness.join(guest, scene);
        }

        let jump = TerrainJump {
            positions: vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)],
            rot: Vec3::new(0.0, -82.0, 0.0),
        };

        change_level_tag_jumping(&mut harness.world, SceneId(3), testing::NIGHT, Some(&jump))
            .unwrap();

        let uids = players_in_scene(&harness.world, scene);
        assert_eq!(uids.len(), 3);
        let spots = [jump.positions[0], jump.positions[1], jump.positions[1]];
        for (uid, spot) in uids.into_iter().zip(spots) {
            let player = harness.player(uid);
            let entering = harness.world.get::<Entering>(player).unwrap();
            assert_eq!(entering.reason, TransferReason::ReloadTerrain);
            let dest = entering.dest;
            assert_eq!(
                (dest.scene_id, dest.pos, dest.rot),
                (SceneId(3), spot, jump.rot)
            );
        }
    }

    #[test]
    fn a_skip_loading_tag_reloads_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        let added = op(testing::OPTIONAL_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        assert!(harness.world.get::<Entering>(owner).is_none());
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());
    }

    #[test]
    fn a_player_already_entering_is_not_reloaded() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let point = TransferDest::Point { scene_id: SceneId(3), point_id: testing::WAYPOINT };
        crate::enter::begin_transfer(&mut harness.world, owner, point, TransferReason::TransPoint)
            .unwrap();
        harness.clear_sent();

        let added = op(testing::LOADING_TAG.0, TagOp::Add);
        set_scene_tag(&mut harness.world, SceneId(3), added).unwrap();

        let entering = harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.reason, TransferReason::TransPoint);
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());
        assert_eq!(harness.sent::<SceneDataNotify>().len(), 1);
    }

    #[test]
    fn a_level_tag_change_leaves_the_other_series_alone() {
        let mut harness = testing::harness();
        harness.entered_owner();
        change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT).unwrap();
        harness.clear_sent();

        change_level_tag(&mut harness.world, SceneId(3), testing::RAIN).unwrap();

        let owned = owned_world(&harness.world).unwrap();
        assert_eq!(owned.level_tags, [testing::NIGHT, testing::RAIN].into());
        let levels = harness.sent::<LevelTagDataNotify>();
        let both = [testing::NIGHT.0, testing::RAIN.0];
        assert_eq!(levels[0].1.level_tag_id_list, both);
        harness.settle();
        let changed = harness.events::<LevelTagChanged>();
        assert_eq!(changed.last().unwrap().removed, [testing::CLEAR]);
    }

    #[test]
    fn an_initial_level_tag_is_current_until_its_subgroup_changes() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let initial = [testing::DAY, testing::CLEAR];
        assert_eq!(current_level_tags(&harness.world), initial);

        let again = change_level_tag(&mut harness.world, SceneId(3), testing::DAY);
        assert!(matches!(again, Err(SceneError::LevelTagActive(_))));
        change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT).unwrap();

        let current = [testing::NIGHT, testing::CLEAR];
        assert_eq!(current_level_tags(&harness.world), current);
        harness.settle();
        let changed = harness.events::<LevelTagChanged>();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].removed, [testing::DAY]);
    }

    #[test]
    fn a_level_tag_in_no_series_applies_and_leaves_the_others_alone() {
        let mut harness = testing::harness();
        harness.entered_owner();
        change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT).unwrap();

        change_level_tag(&mut harness.world, SceneId(3), testing::SERIESLESS).unwrap();

        let owned = owned_world(&harness.world).unwrap();
        assert_eq!(
            owned.level_tags,
            [testing::NIGHT, testing::SERIESLESS].into()
        );
        let current = [testing::NIGHT, testing::SERIESLESS, testing::CLEAR];
        assert_eq!(current_level_tags(&harness.world), current);
        let tags = active_scene_tags(&harness.world, SceneId(3));
        assert_eq!(tags, [testing::OPTIONAL_TAG]);
        harness.settle();
        let changed = harness.events::<LevelTagChanged>();
        assert!(changed.last().unwrap().removed.is_empty());
    }

    #[test]
    fn an_active_level_tag_is_refused() {
        let mut harness = testing::harness();
        harness.entered_owner();
        change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT).unwrap();

        let again = change_level_tag(&mut harness.world, SceneId(3), testing::NIGHT);

        assert!(matches!(again, Err(SceneError::LevelTagActive(_))));
        harness.settle();
        assert_eq!(harness.events::<LevelTagChanged>().len(), 1);
    }

    const RUNNING: QuestId = QuestId(90101);

    fn change_req(tag: SceneTagId, is_add: bool) -> SceneChangeTagReq {
        SceneChangeTagReq {
            quest_id: RUNNING.0,
            scene_tag_id: tag.0,
            is_add,
            ..Default::default()
        }
    }

    /// The owner runs `RUNNING`, every talk its own.
    fn runs_quest(harness: &mut testing::Harness) {
        let hook = QuestTalkHook(Some(|_, _, quest, _| quest == RUNNING));
        harness.world.insert_resource(hook);
    }

    #[test]
    fn a_client_tag_add_notifies_the_scene_with_the_tag() {
        let mut harness = testing::harness();
        harness.entered_owner();
        runs_quest(&mut harness);
        harness.clear_sent();
        let ctx = harness.ctx(testing::OWNER);

        let req = change_req(testing::OPTIONAL_TAG, true);
        let rsp = on_change_scene_tag(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let data = harness.sent::<SceneDataNotify>();
        assert_eq!(data.len(), 1);
        assert!(
            data[0]
                .1
                .scene_tag_id_list
                .contains(&testing::OPTIONAL_TAG.0)
        );
    }

    #[test]
    fn a_client_tag_remove_drops_a_default_tag() {
        let mut harness = testing::harness();
        harness.entered_owner();
        runs_quest(&mut harness);
        let ctx = harness.ctx(testing::OWNER);

        let req = change_req(testing::DEFAULT_TAG, false);
        let rsp = on_change_scene_tag(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let tags = active_scene_tags(&harness.world, SceneId(3));
        assert!(!tags.contains(&testing::DEFAULT_TAG));
    }

    #[test]
    fn a_client_change_of_a_tag_with_no_row_is_not_found_config() {
        let mut harness = testing::harness();
        harness.entered_owner();
        runs_quest(&mut harness);
        let ctx = harness.ctx(testing::OWNER);

        let req = change_req(SceneTagId(999), true);
        let rsp = on_change_scene_tag(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::NOT_FOUND_CONFIG.0);
        harness.settle();
        assert!(harness.events::<SceneTagChanged>().is_empty());
    }

    #[test]
    fn a_change_naming_a_quest_the_owner_does_not_run_changes_nothing() {
        let mut harness = testing::harness();
        harness.entered_owner();
        runs_quest(&mut harness);
        let ctx = harness.ctx(testing::OWNER);

        let req = SceneChangeTagReq {
            quest_id: 4242,
            ..change_req(testing::OPTIONAL_TAG, true)
        };
        let rsp = on_change_scene_tag(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let tags = active_scene_tags(&harness.world, SceneId(3));
        assert!(!tags.contains(&testing::OPTIONAL_TAG));
    }

    #[test]
    fn a_guest_cannot_change_the_hosts_tags() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.add_player(Uid(2));
        let ctx = harness.ctx(Uid(2));

        let req = change_req(testing::OPTIONAL_TAG, true);
        let rsp = on_change_scene_tag(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let tags = active_scene_tags(&harness.world, SceneId(3));
        assert!(!tags.contains(&testing::OPTIONAL_TAG));
    }
}
