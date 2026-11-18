use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, GroupId};
use tracing::warn;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::{Group, GroupIndex, GroupKey, GroupMembers, MemberKind};
use crate::load::{UnloadReason, unload_group};
use crate::persist::DeadGroups;
use crate::spawn::{RemoveMode, SpawnSource, remove_member, spawn_member};

pub fn find_group(world: &World, scene: Entity, group: GroupId) -> Option<Entity> {
    world
        .resource::<GroupIndex>()
        .get(GroupKey { scene, group })
}

pub fn member(world: &World, group: Entity, kind: MemberKind, config: ConfigId) -> Option<Entity> {
    world.get::<GroupMembers>(group)?.get(kind, config)
}

/// `ScriptLib.CreateMonster` and `CreateGadget`; an existing member is returned as it is.
pub fn spawn_by_config(
    world: &mut World,
    group: Entity,
    kind: MemberKind,
    config: ConfigId,
) -> Result<Entity, GroupError> {
    if let Some(existing) = member(world, group, kind, config) {
        return Ok(existing);
    }
    let held = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let script = held.script.clone();
    let (scene, group_id) = (held.key.scene, held.key.group);
    let vision_type = held.entry.vision_type.unwrap_or_default();
    let no_config = GroupError::NoSuchConfig {
        group: group_id,
        config,
    };
    let (level, source) = match kind {
        MemberKind::Monster => script
            .monsters
            .iter()
            .find(|monster| monster.config_id == config)
            .map(|monster| (monster.level, SpawnSource::Monster(monster))),
        MemberKind::Gadget => script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == config)
            .map(|gadget| (gadget.level, SpawnSource::Gadget(gadget))),
        MemberKind::Npc => script
            .npcs
            .iter()
            .find(|npc| npc.config_id == config)
            .map(|npc| (0, SpawnSource::Npc(npc))),
        MemberKind::Region => script
            .regions
            .iter()
            .find(|region| region.config_id == config)
            .map(|region| (0, SpawnSource::Region(region))),
    }
    .ok_or(no_config)?;
    spawn_member(world, scene, group, group_id, level, vision_type, source)
}

/// `ScriptLib.RemoveEntityByConfigId` and `KillEntityByConfigId`.
pub fn remove_by_config(
    world: &mut World,
    group: Entity,
    kind: MemberKind,
    config: ConfigId,
    mode: RemoveMode,
) -> bool {
    let Some(entity) = member(world, group, kind, config) else {
        return false;
    };
    remove_member(world, entity, mode);
    true
}

/// 032's `NotifyGroupLua` and `EVENT_LUA_NOTIFY`: the event type rides in `evt.event_type`.
pub fn notify_lua(world: &mut World, target: GroupTarget, evt: ScriptEvent) {
    let Some(kind) = EventType::from_code(evt.event_type) else {
        warn!("notify_lua with unknown event type {}", evt.event_type);
        return;
    };
    raise(world, GroupEvent::new(kind, target, evt));
}

/// Official `SetGroupDead`: never valid again in this world, saved on the owner.
pub fn set_group_dead(world: &mut World, scene: Entity, group: GroupId) {
    let Some(scene_id) = world
        .get::<open_shen_world_scene::scene::SceneRoot>(scene)
        .map(|root| root.id)
    else {
        return;
    };
    let owner = world.resource::<WorldOwner>().uid;
    if let Some(player) = world.resource::<PlayerIndex>().get(owner) {
        let mut dead = world.get::<DeadGroups>(player).cloned().unwrap_or_default();
        dead.0.entry(scene_id).or_default().insert(group);
        world.entity_mut(player).insert(dead);
    }
    if let Some(loaded) = find_group(world, scene, group) {
        unload_group(world, loaded, UnloadReason::Dead);
    }
}
