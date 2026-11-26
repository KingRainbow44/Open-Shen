use open_shen_ecs::prelude::*;
use open_shen_types::{EntityId, GroupId};
use open_shen_world_group::group::{Group, GroupLife};
use open_shen_world_group::{find_group, find_or_load_group};
use open_shen_world_scene::ids::{InScene, entity_by_id};

use crate::error::ScriptError;
use crate::frame::{CallFrame, FrameSource};

/// What a binding gets: the world lent by the running call, and that call's frame.
pub struct ScriptCx<'w> {
    pub world: &'w mut World,
    pub frame: CallFrame,
}

impl ScriptCx<'_> {
    /// The gadget of a controller call, while it still exists.
    pub fn context_gadget(&self) -> Result<Entity, ScriptError> {
        match self.frame.source {
            FrameSource::Gadget(gadget) if self.world.get_entity(gadget).is_ok() => Ok(gadget),
            _ => Err(ScriptError::NoContextGadget),
        }
    }

    /// The monster of a controller call, while it still exists.
    pub fn context_monster(&self) -> Result<Entity, ScriptError> {
        match self.frame.source {
            FrameSource::Monster(monster) if self.world.get_entity(monster).is_ok() => Ok(monster),
            _ => Err(ScriptError::NoContextMonster),
        }
    }

    pub fn group(&self) -> Result<Entity, ScriptError> {
        self.frame
            .group
            .ok_or(ScriptError::NoGroup(self.frame.group_id))
    }

    /// Group id 0 is the frame's group, as official `findGroup` callers treat it.
    pub fn group_or_own(&self, group_id: GroupId) -> Result<Entity, ScriptError> {
        if group_id.0 == 0 {
            return self.group();
        }
        self.group_in_scene(group_id)
    }

    /// A loaded group of the frame's scene.
    pub fn group_in_scene(&self, group_id: GroupId) -> Result<Entity, ScriptError> {
        find_group(self.world, self.frame.scene, group_id).ok_or(ScriptError::NoGroup(group_id))
    }

    /// An entity of the frame's scene by the neutral id a script holds.
    pub fn scene_entity(&self, id: EntityId) -> Option<Entity> {
        entity_by_id(self.world, self.frame.scene, id)
    }

    pub fn entity_id(&self, entity: Entity) -> Option<EntityId> {
        self.world
            .get::<InScene>(entity)
            .map(|in_scene| in_scene.id)
    }

    /// `group_or_own` through official `Scene::findGroup`, which loads a registered group.
    pub fn load_group_or_own(&mut self, group_id: GroupId) -> Result<Entity, ScriptError> {
        if group_id.0 == 0 {
            return self.group();
        }
        self.load_group_in_scene(group_id)
    }

    /// Official `Scene::findGroup`: a group of the frame's scene, loaded first if registered.
    pub fn load_group_in_scene(&mut self, group_id: GroupId) -> Result<Entity, ScriptError> {
        find_or_load_group(self.world, self.frame.scene, group_id)
            .ok_or(ScriptError::NoGroup(group_id))
    }

    /// Official `getActiveGroup`: loaded and not unloading, never loaded here; 0 is the frame's.
    pub fn active_group(&self, group_id: GroupId) -> Result<Entity, ScriptError> {
        if group_id.0 == 0 {
            return self.group();
        }
        find_group(self.world, self.frame.scene, group_id)
            .filter(|group| {
                self.world
                    .get::<Group>(*group)
                    .is_some_and(|held| held.life == GroupLife::Active)
            })
            .ok_or(ScriptError::NoGroup(group_id))
    }
}
