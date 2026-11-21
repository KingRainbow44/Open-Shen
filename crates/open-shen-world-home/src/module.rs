//! Realm layouts: the stored arrangement of every module used and the current one.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::HomeTables;
use open_shen_types::{AvatarId, ItemId, Retcode, SceneId, Uid};
use open_shen_world_scene::enter::TransferReason;
use tracing::debug;

use crate::arrangement::SceneArrangement;
use crate::error::HomeError;
use crate::root::{HomeLevel, HomeUnlocks, home_root};
use crate::visitors::{HomeAction, require, visitors};

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeModules {
    /// `None` until the owner chooses a first module.
    pub current: Option<u32>,
    pub modules: BTreeMap<u32, ModuleState>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModuleState {
    pub module_id: u32,
    /// The module row's `worldSceneId`.
    pub exterior: SceneId,
    /// The chosen interior.
    pub room_scene: SceneId,
    pub scenes: BTreeMap<SceneId, SceneArrangement>,
}

impl ModuleState {
    /// The module's exterior and default room from `HomeworldDefaultSave`, first time used.
    pub fn new(tables: &HomeTables, module_id: u32, home_level: u32) -> Result<Self, HomeError> {
        let row = tables
            .modules
            .get(module_id)
            .ok_or(HomeError::UnknownModule(module_id))?;
        let outdoor = tables
            .levels
            .get(home_level)
            .map_or(0, |level| level.outdoor_unlock_block_count);
        let mut module = Self {
            module_id,
            exterior: row.world_scene_id,
            room_scene: row.default_room_scene_id,
            scenes: BTreeMap::new(),
        };
        module.add_default_scene(tables, row.world_scene_id, outdoor)?;
        module.add_default_scene(tables, row.default_room_scene_id, outdoor)?;
        Ok(module)
    }

    fn add_default_scene(
        &mut self,
        tables: &HomeTables,
        scene: SceneId,
        outdoor: u32,
    ) -> Result<(), HomeError> {
        let save = tables
            .default_saves
            .get(&scene)
            .ok_or(HomeError::NoDefaultSave(scene.0))?;
        let exterior = scene == self.exterior;
        let first_guid = self
            .scenes
            .values()
            .flat_map(SceneArrangement::all_furniture)
            .map(|piece| piece.guid + 1)
            .max()
            .unwrap_or(1);
        let arrangement =
            SceneArrangement::from_default(scene, save, exterior, outdoor, first_guid);
        self.scenes.insert(scene, arrangement);
        Ok(())
    }

    /// The exterior and the current room, the two scenes that are live and count.
    pub fn live_scenes(&self) -> [SceneId; 2] {
        [self.exterior, self.room_scene]
    }

    /// Official `getFurnitureArrangeCountMap`: the exterior's and the current room's counts.
    pub fn arrange_counts(&self) -> BTreeMap<ItemId, u32> {
        let mut counts = BTreeMap::new();
        for scene in self.live_scenes() {
            let Some(arrangement) = self.scenes.get(&scene) else {
                continue;
            };
            for (id, count) in arrangement.arrange_counts() {
                *counts.entry(id).or_default() += count;
            }
        }
        counts
    }

    pub fn placed_avatars(&self) -> Vec<AvatarId> {
        self.scenes
            .values()
            .flat_map(SceneArrangement::placed_avatars)
            .collect()
    }

    /// Official level up: exterior blocks up to the outdoor count of `level` unlock.
    pub(crate) fn unlock_blocks(&mut self, outdoor: u32) {
        let Some(exterior) = self.scenes.get_mut(&self.exterior) else {
            return;
        };
        for block in exterior.blocks.values_mut() {
            if block.block_id <= outdoor {
                block.unlocked = true;
            }
        }
    }
}

pub fn current_module(world: &World) -> Option<&ModuleState> {
    let modules = world.get::<HomeModules>(home_root(world)?)?;
    modules.modules.get(&modules.current?)
}

/// 075's `HomeCreated`: the first module, with its scenes made live.
pub fn choose_first_module(world: &mut World, module_id: u32) -> Result<(), HomeError> {
    let root = home_root(world).ok_or(HomeError::NotHome)?;
    if world
        .get::<HomeModules>(root)
        .is_some_and(|modules| modules.current.is_some())
    {
        return Err(HomeError::Refused(Retcode::FAIL));
    }

    select_module(world, root, module_id)?;
    if let Err(error) = crate::scenes::spawn_live(world) {
        debug!("first home module {module_id} chosen without live scenes: {error}");
    }
    Ok(())
}

/// Owner only, no visitors; the owner goes to the new exterior's born point.
pub fn change_module(world: &mut World, uid: Uid, module_id: u32) -> Result<(), HomeError> {
    require(world, uid, HomeAction::ChangeModule)?;
    if !visitors(world).is_empty() {
        return Err(HomeError::Refused(Retcode::HOME_HAS_GUEST));
    }
    let data = world.resource::<GameData>().0.clone();
    if data.home().modules.get(module_id).is_none() {
        return Err(HomeError::UnknownModule(module_id));
    }
    let root = home_root(world).ok_or(HomeError::NotHome)?;
    let unlocked = world
        .get::<HomeUnlocks>(root)
        .is_some_and(|unlocks| unlocks.modules.contains(&module_id));
    if !unlocked {
        return Err(HomeError::Refused(Retcode::HOME_MODULE_NOT_UNLOCKED));
    }

    select_module(world, root, module_id)?;
    if let Err(error) = crate::scenes::spawn_live(world) {
        debug!("home module {module_id} chosen without live scenes: {error}");
    }
    crate::scenes::send_to_exterior(world, uid, TransferReason::ChangeHomeModule);
    Ok(())
}

/// Makes `module_id` current, creating its state from the default saves the first time.
fn select_module(world: &mut World, root: Entity, module_id: u32) -> Result<(), HomeError> {
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);
    let mut modules = world
        .get_mut::<HomeModules>(root)
        .expect("the home root holds HomeModules");
    if let std::collections::btree_map::Entry::Vacant(entry) = modules.modules.entry(module_id) {
        entry.insert(ModuleState::new(data.home(), module_id, level)?);
    }
    modules.current = Some(module_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{EXTERIOR, GUEST, OWNER, ROOM, SECOND_EXTERIOR, tables, world};

    #[test]
    fn a_new_module_holds_its_exterior_and_default_room() {
        let tables = tables();

        let module = ModuleState::new(&tables, 1, 1).unwrap();

        assert_eq!(module.live_scenes(), [EXTERIOR, ROOM]);
        assert_eq!(module.scenes.len(), 2);
        assert!(matches!(
            ModuleState::new(&tables, 9, 1),
            Err(HomeError::UnknownModule(9))
        ));
    }

    #[test]
    fn default_guids_are_unique_across_the_module() {
        let module = ModuleState::new(&tables(), 1, 1).unwrap();

        let mut guids: Vec<u32> = module
            .scenes
            .values()
            .flat_map(SceneArrangement::all_furniture)
            .map(|piece| piece.guid)
            .collect();
        let count = guids.len();
        guids.sort_unstable();
        guids.dedup();

        assert_eq!(guids.len(), count);
    }

    #[test]
    fn changing_to_a_module_missing_from_home_unlocks_is_refused() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();

        let result = change_module(&mut world, OWNER, 2);

        assert!(matches!(
            result,
            Err(HomeError::Refused(Retcode::HOME_MODULE_NOT_UNLOCKED))
        ));
        assert_eq!(current_module(&world).unwrap().module_id, 1);
    }

    #[test]
    fn changing_module_is_refused_to_a_visitor_and_with_a_visitor_present() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeUnlocks>(root)
            .unwrap()
            .modules
            .insert(2);
        spawn_player(&mut world, GUEST).unwrap();

        assert!(matches!(
            change_module(&mut world, GUEST, 2),
            Err(HomeError::Forbidden { .. })
        ));
        assert!(matches!(
            change_module(&mut world, OWNER, 2),
            Err(HomeError::Refused(Retcode::HOME_HAS_GUEST))
        ));
    }

    #[test]
    fn an_unlocked_module_becomes_current_with_its_default_scenes() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeUnlocks>(root)
            .unwrap()
            .modules
            .insert(2);

        change_module(&mut world, OWNER, 2).unwrap();

        let module = current_module(&world).unwrap();
        assert_eq!(module.module_id, 2);
        assert_eq!(module.exterior, SECOND_EXTERIOR);
    }
}
