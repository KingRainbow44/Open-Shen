//! Realm layouts: the stored arrangement of every module used and the current one.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HomeAvatarCostumeChangeNotify;
use open_shen_resources::HomeTables;
use open_shen_types::{AvatarId, ItemId, Retcode, SceneId, Uid};
use open_shen_world_scene::enter::TransferReason;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::scene::{despawn_scene, players_in_scene, scene_entity};
use tracing::debug;

use crate::arrangement::{SceneArrangement, arrangement_changed};
use crate::comfort::module_comfort;
use crate::error::HomeError;
use crate::events::{HomeComfortChanged, ModuleComfort};
use crate::frames::{HomeCustomFurniture, sync_custom};
use crate::marks::send_mark_points;
use crate::root::{HomeLevel, HomeUnlocks, home_root, owner_of_root};
use crate::scenes::LiveScenes;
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
    /// The exterior and the room its main house opens, from `HomeworldDefaultSave`, first used.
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

        let exterior = &module.scenes[&module.exterior];
        let room = house_room(tables, exterior).unwrap_or(row.default_room_scene_id);
        module.add_default_scene(tables, room, outdoor)?;
        module.room_scene = room;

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

    /// The 7.2 rows of realms 1 and 2 name a default room their exterior's main house does not open.
    pub(crate) fn follow_house(
        &mut self,
        tables: &HomeTables,
        outdoor: u32,
    ) -> Result<(), HomeError> {
        let exterior = self.scenes.get(&self.exterior);
        let Some(room) = exterior.and_then(|exterior| house_room(tables, exterior)) else {
            return Ok(());
        };
        if room == self.room_scene {
            return Ok(());
        }
        self.change_room(tables, room, outdoor)
    }

    /// Official `changeRoomScene`: the old room's arrangement goes, the new one starts default.
    pub(crate) fn change_room(
        &mut self,
        tables: &HomeTables,
        room: SceneId,
        outdoor: u32,
    ) -> Result<(), HomeError> {
        let old = self.room_scene;
        self.add_default_scene(tables, room, outdoor)?;
        if old != room {
            self.scenes.remove(&old);
        }
        self.room_scene = room;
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

    /// Official `HomeModuleData::modifyHomeAvatarCostume`: every placed copy of `avatar` wears it.
    pub(crate) fn wear_costume(&mut self, avatar: AvatarId, costume_id: u32) {
        let blocks = self
            .scenes
            .values_mut()
            .flat_map(|scene| scene.blocks.values_mut());
        let npcs = blocks.flat_map(|block| &mut block.npcs);
        for npc in npcs.filter(|npc| npc.avatar_id == avatar) {
            npc.costume_id = costume_id;
        }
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

/// The room the exterior's main house opens, when that room has a default save.
fn house_room(tables: &HomeTables, exterior: &SceneArrangement) -> Option<SceneId> {
    let house = exterior.main_house?;
    let room = tables.furniture.get(house.furniture_id)?.room_scene_id;
    tables.default_saves.contains_key(&room).then_some(room)
}

pub fn current_module(world: &World) -> Option<&ModuleState> {
    let modules = world.get::<HomeModules>(home_root(world)?)?;
    modules.modules.get(&modules.current?)
}

/// Official `notifyHomeAvatarCostumeChange` in the owner's home; both notifies go to everyone in it.
pub fn change_companion_costume(world: &mut World, avatar: AvatarId, costume_id: u32) {
    let root = home_root(world);
    let modules = root.and_then(|root| world.get_mut::<HomeModules>(root));
    if let Some(mut modules) = modules
        && let Some(current) = modules.current
        && let Some(module) = modules.modules.get_mut(&current)
    {
        module.wear_costume(avatar, costume_id);
    }

    let notify = HomeAvatarCostumeChangeNotify {
        avatar_id: avatar.0,
        costume_id,
        ..HomeAvatarCostumeChangeNotify::default()
    };
    send(world, Recipient::World { except: None }, notify);

    send_mark_points(world, Recipient::World { except: None });
}

/// Official `modifyHomeAvatarCostume` over a map: the current module's companions, no notify.
pub fn dress_companions(world: &mut World, worn: &BTreeMap<AvatarId, u32>) {
    let root = home_root(world);
    let Some(mut modules) = root.and_then(|root| world.get_mut::<HomeModules>(root)) else {
        return;
    };
    let current = modules.current;
    let Some(module) = current.and_then(|current| modules.modules.get_mut(&current)) else {
        return;
    };

    for (&avatar, &costume_id) in worn {
        module.wear_costume(avatar, costume_id);
    }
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
    announce_current(world);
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

    let old = world.get::<LiveScenes>(root).copied();
    select_module(world, root, module_id)?;
    if let Err(error) = crate::scenes::spawn_live(world) {
        debug!("home module {module_id} chosen without live scenes: {error}");
    }
    announce_current(world);
    crate::scenes::send_to_exterior(world, uid, TransferReason::ChangeHomeModule);
    // The owner still stands in the old exterior until the transfer ends; `on_left_scene` waits.
    for scene in old.into_iter().flat_map(|live| [live.exterior, live.room]) {
        drop_if_unused(world, scene);
    }

    Ok(())
}

pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    if home_root(world).is_none() {
        return;
    }
    if let Some(scene) = scene_entity(world, left.scene_id) {
        drop_if_unused(world, scene);
    }
}

/// An old module's scene goes once nobody stands in it, so its groups start fresh next time.
pub(crate) fn drop_if_unused(world: &mut World, scene: Entity) {
    let live = home_root(world).and_then(|root| world.get::<LiveScenes>(root).copied());
    if live.is_some_and(|live| live.exterior == scene || live.room == scene) {
        return;
    }
    if world.get_entity(scene).is_err() || !players_in_scene(world, scene).is_empty() {
        return;
    }
    despawn_scene(world, scene);
}

/// The new current module's live scenes and comfort, for 075's snapshot.
fn announce_current(world: &mut World) {
    let Some(module) = current_module(world).cloned() else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let owner = owner_of_root(world);
    let level = home_root(world)
        .and_then(|root| world.get::<HomeLevel>(root))
        .map_or(1, |level| level.level);

    let comfort = module_comfort(data.home(), &module, level);
    for scene in module.live_scenes() {
        if let Some(arrangement) = module.scenes.get(&scene) {
            let changed = arrangement_changed(owner, &module, arrangement, &comfort);
            emit(world, changed);
        }
    }
    let modules = vec![ModuleComfort {
        module_id: module.module_id,
        comfort: comfort.total,
    }];
    emit(world, HomeComfortChanged { owner, modules });
}

/// Makes `module_id` current, building it and its custom pieces from default saves once.
fn select_module(world: &mut World, root: Entity, module_id: u32) -> Result<(), HomeError> {
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);
    let mut modules = world
        .get_mut::<HomeModules>(root)
        .expect("the home root holds HomeModules");
    let created = match modules.modules.entry(module_id) {
        Entry::Vacant(entry) => {
            let module = ModuleState::new(data.home(), module_id, level)?;
            Some(entry.insert(module).clone())
        }
        Entry::Occupied(_) => None,
    };
    modules.current = Some(module_id);

    let Some(module) = created else {
        return Ok(());
    };
    let mut entity = world.entity_mut(root);
    if let Some(mut custom) = entity.get_mut::<HomeCustomFurniture>() {
        for arrangement in module.scenes.values() {
            sync_custom(&mut custom, data.home(), module_id, arrangement);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::scene::get_or_spawn_scene;

    use open_shen_resources::{HomeModuleRow, Table};

    use open_shen_proto::game::home_mark_point_furniture_data::Extra;
    use open_shen_proto::game::{HomeAvatarCostumeChangeNotify, HomeMarkPointNotify};

    use super::*;
    use crate::arrangement::PlacedNpc;
    use crate::events::HomeArrangementChanged;
    use crate::testing::{
        COMPANION, EXTERIOR, GUEST, OTHER_ROOM, OWNER, ROOM, SECOND_COMPANION, SECOND_EXTERIOR,
        drain_events, live_world, tables, world,
    };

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
    fn a_new_module_starts_in_the_room_its_main_house_opens() {
        let mut tables = tables();
        let mut rows: Vec<HomeModuleRow> = tables.modules.iter().cloned().collect();
        rows[0].default_room_scene_id = OTHER_ROOM;
        tables.modules = Table::from_rows("modules", rows).unwrap();

        let module = ModuleState::new(&tables, 1, 1).unwrap();

        assert_eq!(module.live_scenes(), [EXTERIOR, ROOM]);
        assert!(module.scenes.contains_key(&ROOM));
    }

    #[test]
    fn a_stored_room_other_than_the_main_houses_follows_the_house() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        module.change_room(&tables, OTHER_ROOM, 1).unwrap();

        module.follow_house(&tables, 1).unwrap();

        assert_eq!(module.live_scenes(), [EXTERIOR, ROOM]);
        assert_eq!(
            module.scenes.keys().copied().collect::<Vec<_>>(),
            [EXTERIOR, ROOM]
        );
    }

    #[test]
    fn a_room_change_replaces_the_old_room_with_the_new_ones_default() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        module.scenes.get_mut(&ROOM).unwrap().bgm_id = 7;

        module.change_room(&tables, OTHER_ROOM, 1).unwrap();

        assert_eq!(module.live_scenes(), [EXTERIOR, OTHER_ROOM]);
        assert_eq!(
            module.scenes.keys().copied().collect::<Vec<_>>(),
            [EXTERIOR, OTHER_ROOM]
        );
        let exterior_guids: Vec<u32> = module.scenes[&EXTERIOR]
            .all_furniture()
            .map(|piece| piece.guid)
            .collect();
        let room = &module.scenes[&OTHER_ROOM];
        assert!(
            room.all_furniture()
                .all(|piece| !exterior_guids.contains(&piece.guid))
        );
        assert_eq!(room.doors.len(), 1);
        assert!(matches!(
            module.change_room(&tables, SceneId(2299), 1),
            Err(HomeError::NoDefaultSave(2299))
        ));
        assert_eq!(module.room_scene, OTHER_ROOM);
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
    fn changing_module_despawns_the_old_scenes_it_does_not_reuse() {
        let mut world = live_world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let old = *world.get::<LiveScenes>(root).unwrap();
        world
            .get_mut::<HomeUnlocks>(root)
            .unwrap()
            .modules
            .insert(2);

        change_module(&mut world, OWNER, 2).unwrap();

        let live = *world.get::<LiveScenes>(root).unwrap();
        assert!(world.get_entity(old.exterior).is_err());
        assert_eq!(scene_entity(&world, EXTERIOR), None);
        assert_eq!(live.room, old.room);
        assert_eq!(scene_entity(&world, SECOND_EXTERIOR), Some(live.exterior));
    }

    #[test]
    fn an_old_scene_goes_when_its_last_player_leaves_it() {
        let mut world = live_world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeUnlocks>(root)
            .unwrap()
            .modules
            .insert(2);
        change_module(&mut world, OWNER, 2).unwrap();
        let old = get_or_spawn_scene(&mut world, EXTERIOR).unwrap();
        let live = world.get::<LiveScenes>(root).unwrap().exterior;

        on_left_scene(&mut world, &left(SECOND_EXTERIOR));
        on_left_scene(&mut world, &left(EXTERIOR));

        assert!(world.get_entity(old).is_err());
        assert!(world.get_entity(live).is_ok());
    }

    fn left(scene_id: SceneId) -> LeftScene {
        LeftScene {
            uid: OWNER,
            scene_id,
        }
    }

    #[test]
    fn choosing_or_changing_a_module_announces_its_live_scenes() {
        let mut world = world();

        choose_first_module(&mut world, 1).unwrap();
        let first = drain_events::<HomeArrangementChanged>(&mut world);
        let root = home_root(&world).unwrap();
        world
            .get_mut::<HomeUnlocks>(root)
            .unwrap()
            .modules
            .insert(2);
        change_module(&mut world, OWNER, 2).unwrap();
        let second = drain_events::<HomeArrangementChanged>(&mut world);

        let scenes = |events: &[HomeArrangementChanged]| {
            let scenes = events.iter().map(|event| (event.module_id, event.scene_id));
            scenes.collect::<Vec<_>>()
        };
        assert_eq!(scenes(&first), [(1, EXTERIOR), (1, ROOM)]);
        assert_eq!(scenes(&second), [(2, SECOND_EXTERIOR), (2, ROOM)]);
        assert!(first.iter().all(|event| event.owner == OWNER));
    }

    #[test]
    fn choosing_a_module_announces_its_comfort() {
        let mut world = world();

        choose_first_module(&mut world, 1).unwrap();

        let [comfort] = drain_events::<HomeComfortChanged>(&mut world)
            .try_into()
            .unwrap();
        assert_eq!(comfort.owner, OWNER);
        assert_eq!(comfort.modules.len(), 1);
        assert_eq!(comfort.modules[0].module_id, 1);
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

    fn place(module: &mut ModuleState, scene: SceneId, avatar_id: AvatarId, costume_id: u32) {
        let arrangement = module.scenes.get_mut(&scene).unwrap();
        let block = arrangement.blocks.values_mut().next().unwrap();
        block.npcs.push(PlacedNpc {
            avatar_id,
            costume_id,
            ..PlacedNpc::default()
        });
    }

    fn costumes(module: &ModuleState) -> Vec<(AvatarId, u32)> {
        let scenes = module
            .scenes
            .values()
            .flat_map(|scene| scene.blocks.values());
        let npcs = scenes.flat_map(|block| &block.npcs);
        npcs.map(|npc| (npc.avatar_id, npc.costume_id)).collect()
    }

    #[test]
    fn wearing_a_costume_dresses_every_placed_copy_of_that_avatar_only() {
        let mut module = ModuleState::new(&tables(), 1, 1).unwrap();
        place(&mut module, EXTERIOR, COMPANION, 0);
        place(&mut module, EXTERIOR, SECOND_COMPANION, 3);
        place(&mut module, ROOM, COMPANION, 0);

        module.wear_costume(COMPANION, 7);

        let expected = [(COMPANION, 7), (SECOND_COMPANION, 3), (COMPANION, 7)];
        assert_eq!(costumes(&module), expected);
    }

    #[test]
    fn dressing_the_companions_sets_each_listed_avatars_costume_and_sends_nothing() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let module = modules.modules.get_mut(&1).unwrap();
        place(module, EXTERIOR, COMPANION, 0);
        place(module, ROOM, SECOND_COMPANION, 3);
        world.resource_mut::<Outbox>().take();

        dress_companions(&mut world, &BTreeMap::from([(COMPANION, 7)]));

        let expected = [(COMPANION, 7), (SECOND_COMPANION, 3)];
        assert_eq!(costumes(current_module(&world).unwrap()), expected);
        assert!(world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn a_companion_costume_change_tells_the_home_then_resends_the_map_to_everyone() {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        place(modules.modules.get_mut(&1).unwrap(), EXTERIOR, COMPANION, 0);
        world.resource_mut::<Outbox>().take();

        change_companion_costume(&mut world, COMPANION, 7);

        assert_eq!(costumes(current_module(&world).unwrap()), [(COMPANION, 7)]);
        let sent = world.resource_mut::<Outbox>().take();
        let [told, map] = sent.as_slice() else {
            panic!("the notify and the map expected: {sent:?}");
        };
        let everyone = Recipient::World { except: None };
        assert_eq!((&told.to, &map.to), (&everyone, &everyone));
        let told = HomeAvatarCostumeChangeNotify::try_from(told.packet.clone()).unwrap();
        assert_eq!((told.avatar_id, told.costume_id), (COMPANION.0, 7));
        let map = HomeMarkPointNotify::try_from(map.packet.clone()).unwrap();
        let mut marks = map
            .mark_point_data_list
            .iter()
            .flat_map(|scene| &scene.furniture_list);
        let npc = marks.find_map(|mark| match &mark.extra {
            Some(Extra::NpcData(npc)) => Some((npc.avatar_id, npc.costume_id)),
            _ => None,
        });
        assert_eq!(npc, Some((COMPANION.0, 7)));
    }
}
