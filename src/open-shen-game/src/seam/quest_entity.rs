//! The quest entity requests: create, destroy and the quest NPC destroy, after official 3.4.

use open_shen_ecs::convert::from_vector;
use open_shen_ecs::prelude::*;
use open_shen_lua::{ChunkKey, LuaError, TableReader, Vm};
use open_shen_player_core::item::classify;
use open_shen_player_quest::parent_state;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{
    ActionReasonType, CreateEntityInfo, GadgetBornType, MonsterBornType, QuestCreateEntityReq,
    QuestCreateEntityRsp, QuestDestroyEntityReq, QuestDestroyEntityRsp, QuestDestroyNpcReq,
    QuestDestroyNpcRsp, Retcode, VisionType, create_entity_info,
};
use open_shen_types::{
    BlockId, DropId, EntityId, GadgetId, ItemCount, ItemId, MainQuestId, MonsterId, NpcId, QuestId,
    SceneId, SceneType, Uid, Vec3,
};
use open_shen_world_gadget::chest::set_chest_drop;
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, spawn_gadget};
use open_shen_world_gadget::monster::{MonsterSpawn, spawn_monster};
use open_shen_world_gadget::npc::{NpcSpawn, spawn_npc};
use open_shen_world_gadget::trifle::{DropOrigin, spawn_trifle};
use open_shen_world_group::vm::run_lua_call;
use open_shen_world_scene::aoi::move_room;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

const MISS: VisionContext = VisionContext {
    kind: VisionType::MISS,
    param: 0,
};

/// Official `is_client_created` and `disconnect_destroy_entity_set_`: gone when `creator` leaves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct QuestEntity {
    creator: Uid,
}

/// Official `quest_npc_entity_map_`, keyed by owner, NPC id and parent quest.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct QuestNpc {
    owner: Uid,
    npc: NpcId,
    parent: MainQuestId,
}

/// One `rewind_data` or `quest_data` entry of a share config: what the quest may spawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ShareEntry {
    monsters: Vec<MonsterId>,
    /// Gadget and chest drop id, 0 when the entry names none.
    gadgets: Vec<(GadgetId, u32)>,
    items: Vec<ItemId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Monster(MonsterId),
    Gadget(GadgetId, u32),
    Item(ItemId),
}

impl ShareEntry {
    fn lists(&self, wanted: Wanted) -> bool {
        match wanted {
            Wanted::Monster(id) => self.monsters.contains(&id),
            Wanted::Gadget(id, chest_drop) => self.gadgets.contains(&(id, chest_drop)),
            Wanted::Item(id) => self.items.contains(&id),
        }
    }
}

pub(super) fn register(r: &mut Registrar) {
    r.on_request(create_entity);
    r.on_request(destroy_entity);
    r.on_request(destroy_npc);
    r.on_player(PlayerPhase::Leaving, destroy_created);
}

fn create_entity(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuestCreateEntityReq,
) -> QuestCreateEntityRsp {
    let quest = QuestId(req.quest_id);
    let quest_main = world
        .resource::<GameData>()
        .0
        .quest()
        .subs
        .get(quest)
        .map(|row| row.main);
    let parent = parent_of(quest_main, quest, MainQuestId(req.parent_quest_id));
    let info = req.entity.clone().unwrap_or_default();
    let created = create(world, ctx, &info, quest, parent);
    if let Err(why) = &created {
        debug!(
            "{} quest {quest} parent {parent}: no entity, {why}",
            ctx.uid
        );
    }

    QuestCreateEntityRsp {
        entity: req.entity,
        entity_id: created.as_ref().map_or(0, |id| id.raw()),
        is_rewind: req.is_rewind,
        retcode: created.map_or(Retcode::FAIL, |_| Retcode::SUCC).0,
        quest_id: req.quest_id,
        parent_quest_id: req.parent_quest_id,
        ..QuestCreateEntityRsp::default()
    }
}

/// Official `findParentQuestId`: a nonzero quest names its row's main, 0 when it has no row.
fn parent_of(quest_main: Option<MainQuestId>, quest: QuestId, parent: MainQuestId) -> MainQuestId {
    if quest.0 == 0 {
        return parent;
    }
    quest_main.unwrap_or(MainQuestId(0))
}

/// The scene a request names, or the current dungeon for 0; official `createEntityFromClient`.
fn target_id(requested: SceneId, at: SceneId, at_kind: SceneKind) -> Option<SceneId> {
    if requested.0 != 0 {
        return Some(requested);
    }
    (at_kind == SceneKind::Dungeon).then_some(at)
}

/// A dungeon only while in it; a world or room scene only in the player's own world.
fn reachable(target: SceneId, target_type: SceneType, at: SceneId, own_world: bool) -> bool {
    match target_type {
        SceneType::Dungeon => target == at,
        SceneType::World | SceneType::Room => own_world,
        _ => false,
    }
}

fn listed(entries: &[ShareEntry], wanted: Wanted) -> bool {
    entries.iter().any(|entry| entry.lists(wanted))
}

fn create(
    world: &mut World,
    ctx: &HandlerCtx,
    info: &CreateEntityInfo,
    quest: QuestId,
    parent: MainQuestId,
) -> Result<EntityId, &'static str> {
    let scene = target_scene(world, ctx.uid, ctx.player, SceneId(info.scene_id))?;
    let pos = info.pos.as_ref().map(from_vector).unwrap_or_default();
    let rot = info.rot.as_ref().map(from_vector).unwrap_or_default();

    let Some(kind) = info.entity.clone() else {
        return Err("no entity kind");
    };
    let wanted = match kind {
        create_entity_info::Entity::NpcId(npc) => {
            let npc = create_npc(world, ctx.uid, scene, NpcId(npc), parent, pos, rot)?;
            return finish(world, ctx.uid, npc, info.room_id);
        }
        create_entity_info::Entity::MonsterId(id) => Wanted::Monster(MonsterId(id)),
        create_entity_info::Entity::GadgetId(id) => Wanted::Gadget(GadgetId(id), chest_drop(info)),
        create_entity_info::Entity::ItemId(id) => Wanted::Item(ItemId(id)),
    };

    let entries = share_entries(world, parent, quest).map_err(|error| {
        warn!("quest {quest}: share config of {parent} unreadable: {error}");
        "no share config"
    })?;
    if !listed(&entries, wanted) {
        return Err("not in the share config");
    }
    if parent_state(world, ctx.player, parent) != Some(ParentQuestState::None) {
        return Err("parent not running");
    }

    let born = born_type(info);
    let entity = match wanted {
        Wanted::Monster(monster_id) => {
            let spawn = MonsterSpawn {
                entity: None,
                scene,
                monster_id,
                pos,
                rot,
                level: info.level,
                born: MonsterBornType::DEFAULT,
                script: None,
            };
            spawn_monster(world, spawn).map_err(|_| "monster spawn failed")?
        }
        Wanted::Gadget(gadget_id, chest_drop) => {
            let spawn = GadgetSpawn {
                entity: None,
                scene,
                gadget_id,
                pos,
                rot,
                born,
                state: 0,
                interact: Interactable::Enabled,
                owner: None,
                script: None,
                level: info.level,
            };
            let gadget = spawn_gadget(world, spawn).map_err(|_| "gadget spawn failed")?;
            if chest_drop != 0 {
                set_chest_drop(world, gadget, DropId(chest_drop));
            }
            gadget
        }
        Wanted::Item(item) => {
            let data = world.resource::<GameData>().0.clone();
            if classify(&data, item).is_none() {
                return Err("unknown item");
            }
            let origin = DropOrigin {
                scene,
                pos,
                rot,
                source: EntityId::from_raw(0),
                born,
                owner: ctx.uid,
                reason: ActionReasonType::QUEST_ITEM,
                room: info.room_id,
            };
            let one = ItemCount { item, count: 1 };
            spawn_trifle(world, &origin, one, false, None).ok_or("trifle spawn failed")?
        }
    };

    finish(world, ctx.uid, entity, info.room_id)
}

/// Official passes `room_id` in every param; only a room scene places the entity by it.
fn finish(
    world: &mut World,
    creator: Uid,
    entity: Entity,
    room: u32,
) -> Result<EntityId, &'static str> {
    world.entity_mut(entity).insert(QuestEntity { creator });
    move_room(world, entity, room);

    world
        .get::<InScene>(entity)
        .map(|in_scene| in_scene.id)
        .ok_or("spawned outside a scene")
}

fn target_scene(
    world: &World,
    uid: Uid,
    player: Entity,
    requested: SceneId,
) -> Result<Entity, &'static str> {
    let at = world.get::<ScenePresence>(player).ok_or("not in a scene")?;
    let target = target_id(requested, at.scene_id, at.kind).ok_or("no scene named")?;
    let data = world.resource::<GameData>().0.clone();
    let row = data.scene().scenes.get(target).ok_or("no scene row")?;
    let own_world = world.resource::<WorldState>().owner == uid;
    if !reachable(target, row.scene_type, at.scene_id, own_world) {
        return Err("scene out of reach");
    }
    if target == at.scene_id {
        return Ok(at.scene);
    }
    scene_entity(world, target).ok_or("scene not loaded")
}

/// Official `findNpcEntity` then `createNpc`; respawned rather than moved, the old kept on failure.
fn create_npc(
    world: &mut World,
    owner: Uid,
    scene: Entity,
    npc: NpcId,
    parent: MainQuestId,
    pos: Vec3,
    rot: Vec3,
) -> Result<Entity, &'static str> {
    let old = quest_npc(world, owner, npc, parent);
    let spawn = NpcSpawn {
        entity: None,
        scene,
        npc_id: npc,
        pos,
        rot,
        block_id: BlockId(0),
        parent_quest: parent,
    };
    let entity = spawn_npc(world, spawn).map_err(|_| "npc spawn failed")?;
    world
        .entity_mut(entity)
        .insert(QuestNpc { owner, npc, parent });

    if let Some(old) = old {
        despawn_entities(world, &[old], MISS);
    }

    Ok(entity)
}

fn quest_npc(world: &mut World, owner: Uid, npc: NpcId, parent: MainQuestId) -> Option<Entity> {
    let wanted = QuestNpc { owner, npc, parent };
    let mut npcs = world.query::<(Entity, &QuestNpc)>();
    npcs.iter(world)
        .find(|(_, quest_npc)| **quest_npc == wanted)
        .map(|(entity, _)| entity)
}

fn chest_drop(info: &CreateEntityInfo) -> u32 {
    let Some(create_entity_info::EntityCreateInfo::Gadget(gadget)) = &info.entity_create_info
    else {
        return 0;
    };
    gadget.chest.as_ref().map_or(0, |chest| chest.chest_drop_id)
}

fn born_type(info: &CreateEntityInfo) -> GadgetBornType {
    match &info.entity_create_info {
        Some(create_entity_info::EntityCreateInfo::Gadget(gadget)) => gadget.born_type,
        None => GadgetBornType::NONE,
    }
}

/// `rewind_data` then `quest_data` under the quest, from `Quest/Share/Q<main>ShareConfig.lua`.
fn share_entries(
    world: &mut World,
    main: MainQuestId,
    quest: QuestId,
) -> Result<Vec<ShareEntry>, LuaError> {
    let read = run_lua_call(world, |vm, _| read_share(vm, main, quest));
    read.unwrap_or_else(|error| {
        warn!("quest {quest}: no script VM: {error}");
        Ok(Vec::new())
    })
}

fn read_share(vm: &mut Vm, main: MainQuestId, quest: QuestId) -> Result<Vec<ShareEntry>, LuaError> {
    share_config(vm, main, |root| {
        let mut entries = Vec::new();
        for table in ["rewind_data", "quest_data"] {
            let entry = root
                .child(table)?
                .map(|data| data.child(&quest.to_string()));
            if let Some(entry) = entry.transpose()?.flatten() {
                entries.push(share_entry(&entry)?);
            }
        }
        Ok(entries)
    })
}

/// Reads `Quest/Share/Q<main>ShareConfig.lua`, unloaded again once `read` is done.
pub(super) fn share_config<T>(
    vm: &mut Vm,
    main: MainQuestId,
    read: impl FnOnce(&TableReader) -> Result<T, LuaError>,
) -> Result<T, LuaError> {
    let key = ChunkKey::QuestShare(main);
    let path = format!("Quest/Share/Q{main}ShareConfig.lua");
    let read = vm
        .load_chunk(key.clone(), &path)
        .and_then(|root| read(&root));
    vm.unload(&key);

    read
}

fn share_entry(entry: &TableReader) -> Result<ShareEntry, LuaError> {
    let ids = |key| -> Result<Vec<u32>, LuaError> {
        entry.list(key)?.iter().map(|row| row.req("id")).collect()
    };
    let mut gadgets = Vec::new();
    for row in entry.list("gadgets")? {
        let chest_drop = row.opt("chest_drop_id")?.unwrap_or(0);
        gadgets.push((GadgetId(row.req("id")?), chest_drop));
    }

    Ok(ShareEntry {
        monsters: ids("monsters")?.into_iter().map(MonsterId).collect(),
        gadgets,
        items: ids("items")?.into_iter().map(ItemId).collect(),
    })
}

fn destroy_entity(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuestDestroyEntityReq,
) -> QuestDestroyEntityRsp {
    let destroyed = destroy(
        world,
        ctx,
        SceneId(req.scene_id),
        EntityId::from_raw(req.entity_id),
    );
    if let Err(why) = destroyed {
        debug!("{} destroys entity {}: {why}", ctx.uid, req.entity_id);
    }

    QuestDestroyEntityRsp {
        retcode: destroyed.map_or(Retcode::FAIL, |()| Retcode::SUCC).0,
        scene_id: req.scene_id,
        entity_id: req.entity_id,
        ..QuestDestroyEntityRsp::default()
    }
}

/// Official `destroyEntityFromClient`: the named scene of one's own world, else the current one.
fn destroy(
    world: &mut World,
    ctx: &HandlerCtx,
    scene_id: SceneId,
    id: EntityId,
) -> Result<(), &'static str> {
    let own = world.resource::<WorldState>().owner == ctx.uid;
    let named = own.then(|| scene_entity(world, scene_id)).flatten();
    let current = world.get::<ScenePresence>(ctx.player).map(|at| at.scene);
    let scene = named.or(current).ok_or("no scene")?;
    let entity = entity_by_id(world, scene, id).ok_or("no such entity")?;
    if world.get::<QuestEntity>(entity).is_none() {
        return Err("not created by a client");
    }

    despawn_entities(world, &[entity], MISS);
    Ok(())
}

fn destroy_npc(world: &mut World, ctx: &HandlerCtx, req: QuestDestroyNpcReq) -> QuestDestroyNpcRsp {
    let npc = quest_npc(
        world,
        ctx.uid,
        NpcId(req.npc_id),
        MainQuestId(req.parent_quest_id),
    );
    let retcode = match npc {
        Some(npc) => {
            despawn_entities(world, &[npc], MISS);
            Retcode::SUCC
        }
        None => {
            debug!(
                "{} destroys quest npc {} of {}: none",
                ctx.uid, req.npc_id, req.parent_quest_id
            );
            Retcode::FAIL
        }
    };

    QuestDestroyNpcRsp {
        npc_id: req.npc_id,
        parent_quest_id: req.parent_quest_id,
        retcode: retcode.0,
        ..QuestDestroyNpcRsp::default()
    }
}

/// Official `destroyEntityWhenDisconnect`, run on a held disconnect as well as on leaving.
pub(crate) fn destroy_created(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|id| id.0) else {
        return;
    };

    let mut created = world.query::<(Entity, &QuestEntity)>();
    let gone: Vec<Entity> = created
        .iter(world)
        .filter(|(_, quest)| quest.creator == uid)
        .map(|(entity, _)| entity)
        .collect();

    despawn_entities(world, &gone, MISS);
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAR: ItemId = ItemId(100135);

    #[test]
    fn a_nonzero_quest_names_its_rows_main_and_an_unknown_one_names_none() {
        let given = MainQuestId(1);
        assert_eq!(
            parent_of(Some(MainQuestId(355)), QuestId(35503), given),
            MainQuestId(355)
        );
        assert_eq!(parent_of(None, QuestId(99), given), MainQuestId(0));
        assert_eq!(parent_of(None, QuestId(0), given), given);
    }

    #[test]
    fn scene_zero_names_the_current_dungeon_and_nothing_elsewhere() {
        let dungeon = SceneId(20001);
        assert_eq!(
            target_id(SceneId(0), dungeon, SceneKind::Dungeon),
            Some(dungeon)
        );
        assert_eq!(target_id(SceneId(0), SceneId(3), SceneKind::BigWorld), None);
        assert_eq!(
            target_id(SceneId(3), dungeon, SceneKind::Dungeon),
            Some(SceneId(3))
        );
    }

    #[test]
    fn a_dungeon_is_reachable_only_from_inside_and_a_world_only_when_it_is_ones_own() {
        let dungeon = SceneId(20001);
        assert!(reachable(dungeon, SceneType::Dungeon, dungeon, false));
        assert!(!reachable(dungeon, SceneType::Dungeon, SceneId(3), true));
        assert!(reachable(SceneId(3), SceneType::World, SceneId(3), true));
        assert!(reachable(SceneId(3), SceneType::World, dungeon, true));
        assert!(!reachable(SceneId(3), SceneType::World, SceneId(3), false));
        assert!(reachable(SceneId(1001), SceneType::Room, SceneId(3), true));
        assert!(!reachable(
            SceneId(2000),
            SceneType::HomeWorld,
            SceneId(2000),
            true
        ));
    }

    #[test]
    fn either_share_entry_may_list_the_entity_and_a_gadget_matches_its_chest_drop_too() {
        let rewind = ShareEntry {
            items: vec![TEAR],
            ..ShareEntry::default()
        };
        let quest = ShareEntry {
            monsters: vec![MonsterId(21010101)],
            gadgets: vec![(GadgetId(70710056), 0), (GadgetId(70211111), 1000100)],
            ..ShareEntry::default()
        };
        let both = [rewind, quest];
        assert!(listed(&both, Wanted::Item(TEAR)));
        assert!(listed(&both, Wanted::Monster(MonsterId(21010101))));
        assert!(listed(&both, Wanted::Gadget(GadgetId(70710056), 0)));
        assert!(listed(&both, Wanted::Gadget(GadgetId(70211111), 1000100)));
        assert!(!listed(&both, Wanted::Gadget(GadgetId(70211111), 0)));
        assert!(!listed(&both, Wanted::Item(ItemId(201))));
        assert!(!listed(&[], Wanted::Item(TEAR)));
    }

    #[test]
    fn a_quest_npc_is_found_only_by_its_owner_npc_and_parent() {
        let mut world = World::new();
        let paimon = QuestNpc {
            owner: Uid(1),
            npc: NpcId(1005),
            parent: MainQuestId(351),
        };
        let npc = world.spawn(paimon).id();
        world.spawn(open_shen_world_gadget::Npc {
            npc_id: NpcId(1005),
            block_id: open_shen_types::BlockId(0),
            parent_quest: MainQuestId(351),
        });

        assert_eq!(
            quest_npc(&mut world, Uid(1), NpcId(1005), MainQuestId(351)),
            Some(npc)
        );
        assert_eq!(
            quest_npc(&mut world, Uid(1), NpcId(1005), MainQuestId(352)),
            None
        );
        assert_eq!(
            quest_npc(&mut world, Uid(2), NpcId(1005), MainQuestId(351)),
            None
        );
        assert_eq!(
            quest_npc(&mut world, Uid(1), NpcId(1006), MainQuestId(351)),
            None
        );
    }
}
