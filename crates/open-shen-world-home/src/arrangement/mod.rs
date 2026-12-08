//! A scene's home arrangement: client and default-save forms, edit mode, frame contents.

pub mod comfort;
pub mod defaults;
pub mod edit;
pub mod frames;
pub mod validate;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    HomeAnimalData, HomeBlockArrangementInfo, HomeBlockDotPattern, HomeBlockFieldData,
    HomeBlockPlaceInfo, HomeBlockSubFieldData, HomeFurnitureCustomSuiteData, HomeFurnitureData,
    HomeFurnitureGroupData, HomeFurnitureSuiteData, HomeNpcData, HomeSceneArrangementInfo, Vector,
};
use open_shen_resources::{DefaultArrangement, DefaultFurniture, HomeTables};
use open_shen_types::{AvatarId, GroupId, ItemId, Retcode, SceneId, Uid, UnixMillis, Vec3};

use crate::{
    arrangement::comfort::{ModuleComfortInfo, SceneComfort, module_comfort},
    arrangement::edit::EditState,
    arrangement::frames::{
        CustomChange, HomeCustomFurniture, HomePictureFrames, notify_custom_change, sync_custom,
        sync_frames,
    },
    error::HomeError,
    events::{HomeArrangementChanged, HomeComfortChanged, ModuleComfort},
    groups::records::HomeGroupRecords,
    module::HomeModules,
    module::ModuleState,
    plant::{HomeFields, sync_fields},
    root::HomeLevel,
    scenes::LiveScenes,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneArrangement {
    pub scene_id: SceneId,
    pub blocks: BTreeMap<u32, BlockArrangement>,
    /// `is_set_born_pos` with the born pose.
    pub born: Option<Pose>,
    pub djinn_pos: Vec3,
    pub main_house: Option<Furniture>,
    pub doors: Vec<Furniture>,
    pub stairs: Vec<Furniture>,
    pub bgm_id: u32,
    pub tmp_version: u32,
    pub block_places: Vec<Pose>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockArrangement {
    pub block_id: u32,
    pub unlocked: bool,
    /// Fixed pieces: their position may change, their count and surface types may not.
    pub persistent: Vec<Furniture>,
    pub deployed: Vec<Furniture>,
    pub suites: Vec<FurnitureSuite>,
    pub custom_suites: Vec<CustomSuite>,
    pub groups: Vec<FurnitureGroup>,
    pub npcs: Vec<PlacedNpc>,
    pub animals: Vec<PlacedAnimal>,
    pub fields: Vec<PlacedField>,
    /// Config spots for the weekend merchant, never sent or the client spawns a Tubby on each.
    pub weekend_djinn: Vec<Pose>,
    pub dot_patterns: Vec<DotPattern>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Furniture {
    pub furniture_id: ItemId,
    pub pose: Pose,
    /// The client's `parent_furniture_index`, kept as sent and never checked.
    pub parent: i32,
    pub guid: u32,
    pub version: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FurnitureSuite {
    pub suite_id: u32,
    pub guid: u32,
    pub pos: Vec3,
    /// Indices into the block's `deployed`.
    pub included: Vec<i32>,
    pub allow_summon: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomSuite {
    pub guid: u32,
    pub pos: Vec3,
    pub included: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FurnitureGroup {
    /// Index into the block's `deployed` of the group's root piece.
    pub group_furniture_index: u32,
    pub virtual_furniture: Vec<Furniture>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacedNpc {
    pub avatar_id: AvatarId,
    pub pose: Pose,
    pub costume_id: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacedAnimal {
    pub furniture_id: ItemId,
    pub pose: Pose,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedField {
    pub guid: u32,
    pub furniture_id: ItemId,
    pub pose: Pose,
    pub sub_fields: Vec<Pose>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DotPattern {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl SceneArrangement {
    /// The client's `comfort_value` fields are dropped, as comfort is always recomputed.
    pub fn from_client(info: &HomeSceneArrangementInfo) -> Self {
        let blocks = info
            .block_arrangement_info_list
            .iter()
            .map(|block| (block.block_id, BlockArrangement::from_client(block)))
            .collect();
        let born = info.is_set_born_pos.then(|| Pose {
            pos: vector(info.born_pos.as_ref()),
            rot: vector(info.born_rot.as_ref()),
        });

        Self {
            scene_id: SceneId(info.scene_id),
            blocks,
            born,
            djinn_pos: vector(info.djinn_pos.as_ref()),
            main_house: info
                .main_house
                .as_ref()
                .filter(|house| house.furniture_id != 0)
                .map(Furniture::from_client),
            doors: info.door_list.iter().map(Furniture::from_client).collect(),
            stairs: info.stair_list.iter().map(Furniture::from_client).collect(),
            bgm_id: info.bgm_id,
            tmp_version: info.tmp_version,
            block_places: info
                .block_place_pos_list
                .iter()
                .map(|place| Pose {
                    pos: vector(place.pos.as_ref()),
                    rot: vector(place.rot.as_ref()),
                })
                .collect(),
        }
    }

    pub fn to_client(&self, comfort: &SceneComfort) -> HomeSceneArrangementInfo {
        let blocks = self
            .blocks
            .values()
            .map(|block| {
                let block_comfort = comfort.blocks.get(&block.block_id).copied().unwrap_or(0);
                block.to_client(block_comfort)
            })
            .collect();
        let born = self.born.unwrap_or_default();

        HomeSceneArrangementInfo {
            block_arrangement_info_list: blocks,
            born_pos: Some(to_vector(born.pos)),
            born_rot: Some(to_vector(born.rot)),
            djinn_pos: Some(to_vector(self.djinn_pos)),
            main_house: self.main_house.as_ref().map(Furniture::client_data),
            stair_list: self.stairs.iter().map(Furniture::client_data).collect(),
            door_list: self.doors.iter().map(Furniture::client_data).collect(),
            bgm_id: self.bgm_id,
            comfort_value: comfort.total,
            tmp_version: self.tmp_version,
            scene_id: self.scene_id.0,
            is_set_born_pos: self.born.is_some(),
            block_place_pos_list: self
                .block_places
                .iter()
                .map(|place| HomeBlockPlaceInfo {
                    rot: Some(to_vector(place.rot)),
                    pos: Some(to_vector(place.pos)),
                    ..HomeBlockPlaceInfo::default()
                })
                .collect(),
            ..HomeSceneArrangementInfo::default()
        }
    }

    /// An exterior block unlocks up to the level's outdoor count.
    pub fn from_default(
        scene_id: SceneId,
        save: &DefaultArrangement,
        exterior: bool,
        outdoor_unlocked: u32,
        first_guid: u32,
    ) -> Self {
        let blocks = default_blocks(save, exterior, outdoor_unlocked);

        let mut arrangement = Self {
            scene_id,
            blocks,
            born: save
                .is_set_born_pos
                .then_some(Pose { pos: save.born_pos, rot: save.born_rot }),
            djinn_pos: save.djinn_pos,
            main_house: (save.main_house.furniture_id.0 != 0)
                .then(|| Furniture::from_default(&save.main_house)),
            doors: save.door_list.iter().map(Furniture::from_default).collect(),
            stairs: save
                .stair_list
                .iter()
                .map(Furniture::from_default)
                .collect(),
            bgm_id: 0,
            tmp_version: save.tmp_version,
            block_places: Vec::new(),
        };

        arrangement.assign_guids(first_guid);

        arrangement
    }

    /// The 7.2 client saves only the blocks it sends.
    ///
    /// The rest keep `current`'s arrangement.
    pub fn keep_unsent_blocks(&mut self, current: &SceneArrangement) {
        for (id, block) in &current.blocks {
            self.blocks.entry(*id).or_insert_with(|| block.clone());
        }
    }

    /// Default saves carry no guids.
    ///
    /// Every piece gets the next one from `first`.
    fn assign_guids(&mut self, first: u32) {
        let mut next = first;
        let mut take = |furniture: &mut Furniture| {
            furniture.guid = next;
            next += 1;
        };

        for block in self.blocks.values_mut() {
            block.persistent.iter_mut().for_each(&mut take);
            block.deployed.iter_mut().for_each(&mut take);
        }

        if let Some(house) = &mut self.main_house {
            take(house);
        }

        self.doors.iter_mut().for_each(&mut take);
        self.stairs.iter_mut().for_each(&mut take);
    }

    /// Doors and stairs once per id, then every piece.
    pub fn arrange_counts(&self) -> BTreeMap<ItemId, u32> {
        let mut counts: BTreeMap<ItemId, u32> = self
            .doors
            .iter()
            .chain(&self.stairs)
            .map(|piece| (piece.furniture_id, 1))
            .collect();
        for block in self.blocks.values() {
            for piece in block.persistent.iter().chain(&block.deployed) {
                *counts.entry(piece.furniture_id).or_default() += 1;
            }
        }

        counts
    }

    /// Every furniture piece of the scene: persistent, deployed, virtual, house, doors, stairs.
    pub fn all_furniture(&self) -> impl Iterator<Item = &Furniture> {
        let blocks = self.blocks.values().flat_map(|block| {
            let virtual_pieces = block
                .groups
                .iter()
                .flat_map(|group| group.virtual_furniture.iter());
            block
                .persistent
                .iter()
                .chain(&block.deployed)
                .chain(virtual_pieces)
        });
        blocks
            .chain(self.main_house.iter())
            .chain(&self.doors)
            .chain(&self.stairs)
    }

    pub fn placed_avatars(&self) -> Vec<AvatarId> {
        self.blocks
            .values()
            .flat_map(|block| block.npcs.iter().map(|npc| npc.avatar_id))
            .collect()
    }

    pub fn unlocked_blocks(&self) -> Vec<u32> {
        self.blocks
            .values()
            .filter(|block| block.unlocked)
            .map(|block| block.block_id)
            .collect()
    }

    /// The field placed with `guid`, with its block.
    pub fn field(&self, guid: u32) -> Option<(u32, &PlacedField)> {
        self.blocks.values().find_map(|block| {
            block
                .fields
                .iter()
                .find(|field| field.guid == guid)
                .map(|field| (block.block_id, field))
        })
    }
}

/// The default save's blocks by id, an exterior one unlocked only up to `outdoor_unlocked`.
fn default_blocks(
    save: &DefaultArrangement,
    exterior: bool,
    outdoor_unlocked: u32,
) -> BTreeMap<u32, BlockArrangement> {
    let mut blocks = BTreeMap::new();
    for block in &save.block_arrangement_info_list {
        let unlocked = !exterior || block.block_id <= outdoor_unlocked;
        let arrangement = BlockArrangement {
            block_id: block.block_id,
            unlocked,
            persistent: block
                .persistent_furniture_list
                .iter()
                .map(Furniture::from_default)
                .collect(),
            deployed: block
                .deploy_furniture_list
                .iter()
                .map(Furniture::from_default)
                .collect(),
            weekend_djinn: block
                .weekend_djinn_info_list
                .iter()
                .map(|djinn| Pose { pos: djinn.pos, rot: djinn.rot })
                .collect(),
            ..BlockArrangement::default()
        };
        blocks.insert(block.block_id, arrangement);
    }

    blocks
}

impl BlockArrangement {
    fn from_client(block: &HomeBlockArrangementInfo) -> Self {
        Self {
            block_id: block.block_id,
            unlocked: block.is_unlocked,
            persistent: furniture_list(&block.persistent_furniture_list),
            deployed: furniture_list(&block.deploy_furniture_list),
            suites: block
                .furniture_suite_list
                .iter()
                .map(suite_from_client)
                .collect(),
            custom_suites: block
                .furniture_custom_suite_list
                .iter()
                .map(custom_suite_from_client)
                .collect(),
            groups: block
                .furniture_group_list
                .iter()
                .map(group_from_client)
                .collect(),
            npcs: block.deploy_npc_list.iter().map(npc_from_client).collect(),
            animals: block
                .deploy_animal_list
                .iter()
                .map(animal_from_client)
                .collect(),
            fields: block.field_list.iter().map(field_from_client).collect(),
            weekend_djinn: Vec::new(),
            dot_patterns: block
                .dot_pattern_list
                .iter()
                .map(pattern_from_client)
                .collect(),
        }
    }

    fn to_client(&self, comfort: u32) -> HomeBlockArrangementInfo {
        HomeBlockArrangementInfo {
            furniture_group_list: self.groups.iter().map(group_to_client).collect(),
            persistent_furniture_list: self.persistent.iter().map(Furniture::client_data).collect(),
            furniture_suite_list: self.suites.iter().map(suite_to_client).collect(),
            deploy_npc_list: self.npcs.iter().map(npc_to_client).collect(),
            dot_pattern_list: self.dot_patterns.iter().map(pattern_to_client).collect(),
            furniture_custom_suite_list: self
                .custom_suites
                .iter()
                .map(custom_suite_to_client)
                .collect(),
            deploy_furniture_list: self.deployed.iter().map(Furniture::client_data).collect(),
            deploy_animal_list: self.animals.iter().map(animal_to_client).collect(),
            field_list: self.fields.iter().map(field_to_client).collect(),
            comfort_value: comfort,
            block_id: self.block_id,
            is_unlocked: self.unlocked,
            ..HomeBlockArrangementInfo::default()
        }
    }

    /// Drops each group without its config's unit count, root piece too, back to the bag.
    pub(crate) fn drop_unmatched_groups(&mut self, tables: &HomeTables) {
        let mut roots: Vec<u32> = self
            .groups
            .iter()
            .filter(|group| self.lacks_its_units(tables, group))
            .map(|group| group.group_furniture_index)
            .collect();
        roots.sort_unstable();
        roots.dedup();

        for root in roots.into_iter().rev() {
            self.remove_deployed(root);
        }
    }

    fn lacks_its_units(&self, tables: &HomeTables, group: &FurnitureGroup) -> bool {
        let Some(root) = self.deployed.get(group.group_furniture_index as usize) else {
            return false;
        };
        tables
            .furniture_groups
            .get(&root.furniture_id)
            .is_some_and(|config| group.virtual_furniture.len() != config.units.len())
    }

    /// Removes `deployed[index]` and renumbers the indexes into `deployed`.
    ///
    /// `parent` stays as sent.
    pub(crate) fn remove_deployed(&mut self, index: u32) {
        self.deployed.remove(index as usize);

        self.groups
            .retain(|group| group.group_furniture_index != index);
        for group in &mut self.groups {
            if group.group_furniture_index > index {
                group.group_furniture_index -= 1;
            }
        }

        let suites = self.suites.iter_mut().map(|suite| &mut suite.included);
        let custom = self
            .custom_suites
            .iter_mut()
            .map(|suite| &mut suite.included);

        for included in suites.chain(custom) {
            renumber(included, index);
        }
    }
}

impl Furniture {
    fn from_client(data: &HomeFurnitureData) -> Self {
        Self {
            furniture_id: ItemId(data.furniture_id),
            pose: pose(data.spawn_pos.as_ref(), data.spawn_rot.as_ref()),
            parent: data.parent_furniture_index,
            guid: data.guid,
            version: data.version,
        }
    }

    fn client_data(&self) -> HomeFurnitureData {
        HomeFurnitureData {
            spawn_pos: Some(to_vector(self.pose.pos)),
            spawn_rot: Some(to_vector(self.pose.rot)),
            parent_furniture_index: self.parent,
            furniture_id: self.furniture_id.0,
            version: self.version,
            guid: self.guid,
            ..HomeFurnitureData::default()
        }
    }

    fn from_default(data: &DefaultFurniture) -> Self {
        Self {
            furniture_id: data.furniture_id,
            pose: Pose { pos: data.spawn_pos, rot: data.spawn_rot },
            parent: data.parent_furniture_index,
            guid: 0,
            version: 0,
        }
    }
}

/// Stores a validated arrangement in the current module and respawns it if live.
pub fn apply(world: &mut World, proposed: SceneArrangement) -> Result<(), HomeError> {
    let root = crate::root::home_root(world).ok_or(HomeError::NotHome)?;
    let now = world.resource::<WallClock>().now();
    let owner = world.resource::<WorldOwner>().uid;
    let scene_id = proposed.scene_id;

    let stored = store_arrangement(world, root, owner, proposed)?;
    sync_root_state(world, root, now, &stored);

    crate::plant::on_arranged(world);
    crate::fish::on_arranged(world);

    if stored.new_house {
        respawn_new_room(world, root);
    } else {
        crate::shop::check_refresh(world, now);
        crate::scenes::spawn::respawn(world, scene_id);
    }

    for event in stored.changed {
        emit(world, event);
    }

    if stored.comfort_after != stored.comfort_before {
        let modules = vec![ModuleComfort {
            module_id: stored.module_id,
            comfort: stored.comfort_after,
        }];
        emit(world, HomeComfortChanged { owner, modules });
    }

    Ok(())
}

/// What `store_arrangement` leaves for the steps after it.
struct Stored {
    module_id: u32,
    moved: Vec<GroupId>,
    new_house: bool,
    synced: Vec<SceneArrangement>,
    changed: Vec<HomeArrangementChanged>,
    comfort_before: u32,
    comfort_after: u32,
}

/// Swaps the proposed scene into the current module, changing the room for a new house.
fn store_arrangement(
    world: &mut World,
    root: Entity,
    owner: Uid,
    mut proposed: SceneArrangement,
) -> Result<Stored, HomeError> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);
    let scene_id = proposed.scene_id;

    let mut modules = world
        .get_mut::<HomeModules>(root)
        .ok_or(HomeError::NotHome)?;
    let module_id = modules.current.ok_or(HomeError::Refused(Retcode::FAIL))?;
    let module = modules
        .modules
        .get_mut(&module_id)
        .ok_or(HomeError::UnknownModule(module_id))?;
    let comfort_before = module_comfort(tables, module, level).total;
    let current = module
        .scenes
        .get(&scene_id)
        .ok_or(HomeError::Refused(Retcode::HOME_CLIENT_PARAM_INVALID))?;
    keep_server_block_state(&mut proposed, current);

    let moved = crate::groups::moved_groups(&tables.furniture_groups, current, &proposed);
    let new_house = proposed
        .main_house
        .map(|house| house.furniture_id)
        .filter(|house| current.main_house.map(|old| old.furniture_id) != Some(*house));

    let (next, synced) = swap_in(tables, module, level, proposed, new_house)?;
    *module = next;

    let comfort_after = module_comfort(tables, module, level);
    // A new house empties the old room and fills the new one, so feature-home drops stale suites.
    let changed: Vec<_> = synced
        .iter()
        .map(|scene| arrangement_changed(owner, module, scene, &comfort_after))
        .collect();

    Ok(Stored {
        module_id,
        moved,
        new_house: new_house.is_some(),
        synced,
        changed,
        comfort_before,
        comfort_after: comfort_after.total,
    })
}

/// The server owns a block's unlock flag and weekend djinn, so the client's copy is dropped.
fn keep_server_block_state(proposed: &mut SceneArrangement, current: &SceneArrangement) {
    for (id, block) in &mut proposed.blocks {
        let before = current.blocks.get(id);
        block.unlocked = before.is_some_and(|before| before.unlocked);
        block.weekend_djinn = before.map_or_else(Vec::new, |before| before.weekend_djinn.clone());
    }
}

/// The module with the proposed scene in, and the scenes the client must be sent again.
fn swap_in(
    tables: &HomeTables,
    module: &ModuleState,
    level: u32,
    proposed: SceneArrangement,
    new_house: Option<ItemId>,
) -> Result<(ModuleState, Vec<SceneArrangement>), HomeError> {
    let mut next = module.clone();
    next.scenes.insert(proposed.scene_id, proposed.clone());
    let old_room = next.room_scene;
    let mut synced = vec![proposed];
    if let Some(house) = new_house {
        let room = tables
            .furniture
            .get(house)
            .map_or(SceneId(0), |row| row.room_scene_id);
        let outdoor = tables
            .levels
            .get(level)
            .map_or(0, |row| row.outdoor_unlock_block_count);
        next.change_room(tables, room, outdoor)?;
        synced.push(SceneArrangement { scene_id: old_room, ..SceneArrangement::default() });
        synced.push(next.scenes[&room].clone());
    }

    Ok((next, synced))
}

/// Stamps the edit time, drops the moved groups' records and syncs the root's furniture state.
fn sync_root_state(world: &mut World, root: Entity, now: UnixMillis, stored: &Stored) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();

    let mut entity = world.entity_mut(root);
    if let Some(mut state) = entity.get_mut::<EditState>() {
        state.last_update = Some(now);
    }

    if let Some(mut records) = entity.get_mut::<HomeGroupRecords>() {
        records.0.retain(|group, _| !stored.moved.contains(group));
    }

    let mut custom_change = CustomChange::default();
    for arrangement in &stored.synced {
        if let Some(mut fields) = entity.get_mut::<HomeFields>() {
            sync_fields(&mut fields, tables, stored.module_id, arrangement);
        }

        if let Some(mut frames) = entity.get_mut::<HomePictureFrames>() {
            sync_frames(&mut frames, tables, stored.module_id, arrangement);
        }

        if let Some(mut custom) = entity.get_mut::<HomeCustomFurniture>() {
            custom_change.merge(sync_custom(
                &mut custom,
                tables,
                stored.module_id,
                arrangement,
            ));
        }
    }

    if !custom_change.is_empty() {
        notify_custom_change(world, &custom_change);
    }
}

/// What feature-home copies after `scene` of `module` changed or became current.
pub(crate) fn arrangement_changed(
    owner: Uid,
    module: &ModuleState,
    scene: &SceneArrangement,
    comfort: &ModuleComfortInfo,
) -> HomeArrangementChanged {
    HomeArrangementChanged {
        owner,
        module_id: module.module_id,
        scene_id: scene.scene_id,
        furniture_counts: module.arrange_counts(),
        placed_avatars: module.placed_avatars(),
        suites_with_avatar: scene
            .blocks
            .values()
            .flat_map(|block| &block.suites)
            .filter(|suite| suite.allow_summon)
            .map(|suite| (suite.suite_id, suite.guid))
            .collect(),
        unlocked_blocks: scene.unlocked_blocks(),
        room_scene: module.room_scene,
        block_comfort: comfort.exterior_blocks.clone(),
        room_comfort: comfort.room,
    }
}

/// The new room spawns and the old one goes.
fn respawn_new_room(world: &mut World, root: Entity) {
    let old = world.get::<LiveScenes>(root).copied();
    if let Err(error) = crate::scenes::spawn_live(world) {
        tracing::debug!("home room changed without live scenes: {error}");
    }

    if let Some(old) = old {
        crate::module::drop_if_unused(world, old.room);
    }
}

fn furniture_list(list: &[HomeFurnitureData]) -> Vec<Furniture> {
    list.iter().map(Furniture::from_client).collect()
}

fn suite_from_client(suite: &HomeFurnitureSuiteData) -> FurnitureSuite {
    FurnitureSuite {
        suite_id: suite.suite_id,
        guid: suite.guid,
        pos: vector(suite.spawn_pos.as_ref()),
        included: suite.included_furniture_index_list.clone(),
        allow_summon: suite.is_allow_summon,
    }
}

fn suite_to_client(suite: &FurnitureSuite) -> HomeFurnitureSuiteData {
    HomeFurnitureSuiteData {
        included_furniture_index_list: suite.included.clone(),
        spawn_pos: Some(to_vector(suite.pos)),
        guid: suite.guid,
        is_allow_summon: suite.allow_summon,
        suite_id: suite.suite_id,
        ..HomeFurnitureSuiteData::default()
    }
}

fn custom_suite_from_client(suite: &HomeFurnitureCustomSuiteData) -> CustomSuite {
    CustomSuite {
        guid: suite.guid,
        pos: vector(suite.spawn_pos.as_ref()),
        included: suite.included_furniture_index_list.clone(),
    }
}

fn custom_suite_to_client(suite: &CustomSuite) -> HomeFurnitureCustomSuiteData {
    HomeFurnitureCustomSuiteData {
        spawn_pos: Some(to_vector(suite.pos)),
        included_furniture_index_list: suite.included.clone(),
        guid: suite.guid,
        ..HomeFurnitureCustomSuiteData::default()
    }
}

fn group_from_client(group: &HomeFurnitureGroupData) -> FurnitureGroup {
    FurnitureGroup {
        group_furniture_index: group.group_furniture_index,
        virtual_furniture: furniture_list(&group.virtual_furniture_list),
    }
}

fn group_to_client(group: &FurnitureGroup) -> HomeFurnitureGroupData {
    HomeFurnitureGroupData {
        virtual_furniture_list: group
            .virtual_furniture
            .iter()
            .map(Furniture::client_data)
            .collect(),
        group_furniture_index: group.group_furniture_index,
        ..HomeFurnitureGroupData::default()
    }
}

fn npc_from_client(npc: &HomeNpcData) -> PlacedNpc {
    PlacedNpc {
        avatar_id: AvatarId(npc.avatar_id),
        pose: pose(npc.spawn_pos.as_ref(), npc.spawn_rot.as_ref()),
        costume_id: npc.costume_id,
    }
}

fn npc_to_client(npc: &PlacedNpc) -> HomeNpcData {
    HomeNpcData {
        spawn_rot: Some(to_vector(npc.pose.rot)),
        spawn_pos: Some(to_vector(npc.pose.pos)),
        avatar_id: npc.avatar_id.0,
        costume_id: npc.costume_id,
        ..HomeNpcData::default()
    }
}

fn animal_from_client(animal: &HomeAnimalData) -> PlacedAnimal {
    PlacedAnimal {
        furniture_id: ItemId(animal.furniture_id),
        pose: pose(animal.spawn_pos.as_ref(), animal.spawn_rot.as_ref()),
    }
}

fn animal_to_client(animal: &PlacedAnimal) -> HomeAnimalData {
    HomeAnimalData {
        spawn_pos: Some(to_vector(animal.pose.pos)),
        spawn_rot: Some(to_vector(animal.pose.rot)),
        furniture_id: animal.furniture_id.0,
        ..HomeAnimalData::default()
    }
}

fn pattern_from_client(pattern: &HomeBlockDotPattern) -> DotPattern {
    DotPattern {
        data: pattern.data.to_vec(),
        width: pattern.width,
        height: pattern.height,
    }
}

fn pattern_to_client(pattern: &DotPattern) -> HomeBlockDotPattern {
    HomeBlockDotPattern {
        data: pattern.data.clone(),
        width: pattern.width,
        height: pattern.height,
        ..HomeBlockDotPattern::default()
    }
}

fn field_from_client(field: &HomeBlockFieldData) -> PlacedField {
    PlacedField {
        guid: field.guid,
        furniture_id: ItemId(field.furniture_id),
        pose: pose(field.pos.as_ref(), field.rot.as_ref()),
        sub_fields: field
            .sub_field_list
            .iter()
            .map(|sub| pose(sub.pos.as_ref(), sub.rot.as_ref()))
            .collect(),
    }
}

fn field_to_client(field: &PlacedField) -> HomeBlockFieldData {
    HomeBlockFieldData {
        sub_field_list: field
            .sub_fields
            .iter()
            .map(|sub| HomeBlockSubFieldData {
                pos: Some(to_vector(sub.pos)),
                rot: Some(to_vector(sub.rot)),
                ..HomeBlockSubFieldData::default()
            })
            .collect(),
        rot: Some(to_vector(field.pose.rot)),
        pos: Some(to_vector(field.pose.pos)),
        furniture_id: field.furniture_id.0,
        guid: field.guid,
        ..HomeBlockFieldData::default()
    }
}

fn vector(vector: Option<&Vector>) -> Vec3 {
    vector.map(from_vector).unwrap_or_default()
}

/// Drops `removed` from a suite's piece indexes and moves the later ones down by one.
fn renumber(included: &mut Vec<i32>, removed: u32) {
    let removed = i64::from(removed);
    included.retain(|index| i64::from(*index) != removed);

    for index in included.iter_mut() {
        if i64::from(*index) > removed {
            *index -= 1;
        }
    }
}

fn pose(pos: Option<&Vector>, rot: Option<&Vector>) -> Pose {
    Pose { pos: vector(pos), rot: vector(rot) }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        HomeGetArrangementInfoRsp, HomeUpdateArrangementInfoReq, WeekendDjinnInfo,
    };
    use open_shen_proto::{MessageKind, Version};
    use open_shen_resources::{DefaultBlock, DefaultDjinn};

    use super::*;
    use crate::testing::{
        CAT, CHAIR, DOOR, EXTERIOR, FIELD, GROUP_PIECE, MAIN_HOUSE, STAIR, TABLE, UNIT, sample,
    };

    #[test]
    fn a_client_arrangement_round_trips_except_comfort_and_weekend_djinn() {
        let mut arrangement = sample();
        let comfort = SceneComfort { blocks: BTreeMap::from([(1, 500)]), total: 900 };
        let mut info = arrangement.to_client(&comfort);
        assert_eq!(info.comfort_value, 900);
        assert_eq!(info.block_arrangement_info_list[0].comfort_value, 500);

        info.comfort_value = 12345;
        info.block_arrangement_info_list[0].comfort_value = 777;

        let block = arrangement.blocks.get_mut(&1).unwrap();
        block.weekend_djinn.clear();
        assert_eq!(SceneArrangement::from_client(&info), arrangement);
    }

    #[test]
    fn weekend_djinn_spots_never_cross_the_wire() {
        let arrangement = sample();
        assert!(!arrangement.blocks[&1].weekend_djinn.is_empty());

        let mut info = arrangement.to_client(&SceneComfort::default());
        let block = &mut info.block_arrangement_info_list[0];
        assert!(block.weekend_djinn_info_list.is_empty());

        block.weekend_djinn_info_list = vec![WeekendDjinnInfo::default()];
        let read = SceneArrangement::from_client(&info);
        assert!(read.blocks[&1].weekend_djinn.is_empty());
    }

    #[test]
    fn a_7_2_group_save_keeps_its_virtual_pieces_through_the_v72_codec() {
        // The 'On the Pulse' save's three units at 11, as the 7.2 client sent them.
        let unit = |y: u8, z: u8, guid: u8, id: u8| {
            let pos = [
                0x0D, 0x80, 0xB5, 0x55, 0x44, 0x15, 0xD2, 0x13, y, 0x43, 0x1D, 0x8B, 0xCB, z, 0x43,
            ];
            let ids = [
                0x38, guid, 0x9E, 0xB5, 0x5F, 0x50, id, 0xFA, 0x16, 0x58, 0x02,
            ];

            [&[0x5A, 0x1E, 0x12, 0x00, 0x1A, 0x0F][..], &pos, &ids].concat()
        };

        let body = [
            &[0x52, 0x68, 0x7A, 0x66, 0x1A, 0x62, 0x20, 0x19][..],
            &unit(0x9F, 0x18, 0x8A, 0xD8),
            &unit(0x9F, 0x00, 0x8B, 0xD9),
            &unit(0xA5, 0x00, 0x8C, 0xDA),
            &[0x20, 0x01],
        ]
        .concat();

        let cmd_id = Version::V72
            .cmd_id(MessageKind::HomeUpdateArrangementInfoReq)
            .unwrap();
        let req =
            HomeUpdateArrangementInfoReq::try_from(Version::V72.decode(cmd_id, &body).unwrap())
                .unwrap();
        let info = req.scene_arrangement_info.unwrap();

        let arrangement = SceneArrangement::from_client(&info);
        let units: Vec<ItemId> = arrangement.blocks[&1].groups[0]
            .virtual_furniture
            .iter()
            .map(|unit| unit.furniture_id)
            .collect();
        assert_eq!(units, [ItemId(376_152), ItemId(376_153), ItemId(376_154)]);

        let rsp = HomeGetArrangementInfoRsp {
            scene_arrangement_info_list: vec![arrangement.to_client(&SceneComfort::default())],
            ..HomeGetArrangementInfoRsp::default()
        };

        let mut out = Vec::new();
        let rsp_id = Version::V72.encode(&rsp.into(), &mut out).unwrap();
        let sent = HomeGetArrangementInfoRsp::try_from(Version::V72.decode(rsp_id, &out).unwrap())
            .unwrap();
        let block = &sent.scene_arrangement_info_list[0].block_arrangement_info_list[0];
        assert_eq!(
            block.furniture_group_list,
            info.block_arrangement_info_list[0].furniture_group_list
        );
    }

    #[test]
    fn arrange_counts_take_each_door_and_stair_id_once_and_every_placed_piece() {
        let mut arrangement = sample();
        arrangement.doors.push(arrangement.doors[0]);

        let counts = arrangement.arrange_counts();

        assert_eq!(counts[&TABLE], 2);
        assert_eq!(counts[&MAIN_HOUSE], 1);
        assert_eq!(counts[&DOOR], 1);
        assert_eq!(counts[&STAIR], 1);
        assert_eq!(counts[&CAT], 1);
        assert_eq!(counts[&FIELD], 1);
        assert_eq!(counts.get(&ItemId(376102)), None);
    }

    #[test]
    fn a_default_save_unlocks_exterior_blocks_up_to_the_outdoor_count_and_numbers_guids() {
        let block = |block_id| DefaultBlock {
            block_id,
            deploy_furniture_list: vec![DefaultFurniture {
                furniture_id: ItemId(3750102),
                ..DefaultFurniture::default()
            }],
            weekend_djinn_info_list: vec![DefaultDjinn::default()],
            ..DefaultBlock::default()
        };

        let save = DefaultArrangement {
            block_arrangement_info_list: vec![block(1), block(2)],
            is_set_born_pos: true,
            tmp_version: 2,
            ..DefaultArrangement::default()
        };

        let exterior = SceneArrangement::from_default(SceneId(2001), &save, true, 1, 5);
        let room = SceneArrangement::from_default(SceneId(2201), &save, false, 1, 1);

        assert_eq!(exterior.unlocked_blocks(), [1]);
        assert_eq!(room.unlocked_blocks(), [1, 2]);
        assert!(exterior.main_house.is_none());
        let guids: Vec<u32> = exterior.all_furniture().map(|piece| piece.guid).collect();
        assert_eq!(guids, [5, 6]);
        assert_eq!(exterior.tmp_version, 2);
        assert!(exterior.born.is_some());
    }

    #[test]
    fn applying_keeps_block_unlocks_and_the_clients_version() {
        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        let current = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        let mut proposed = current.clone();
        proposed
            .blocks
            .values_mut()
            .for_each(|block| block.unlocked = true);
        proposed.tmp_version = 9;

        apply(&mut world, proposed).unwrap();

        let stored = &crate::module::current_module(&world).unwrap().scenes[&EXTERIOR];
        assert_eq!(stored.unlocked_blocks(), current.unlocked_blocks());
        assert_eq!(stored.tmp_version, 9);
        assert!(!world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn applying_drops_the_record_of_a_group_whose_root_piece_changed_guid() {
        use crate::groups::records::{GroupRecord, HomeGroupRecords};
        use crate::testing::{EXTERIOR, RACING_GROUP, STAKE_GROUP, piece};

        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        let mut placed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        let block = placed.blocks.values_mut().next().unwrap();
        block.deployed.push(piece(GROUP_PIECE, 50));
        block.groups = vec![FurnitureGroup {
            group_furniture_index: (block.deployed.len() - 1) as u32,
            virtual_furniture: Vec::new(),
        }];

        apply(&mut world, placed.clone()).unwrap();
        let root = crate::root::home_root(&world).unwrap();
        let kept = [
            (RACING_GROUP, GroupRecord::Racing(Vec::new())),
            (STAKE_GROUP, GroupRecord::Stake(Default::default())),
        ];
        world.entity_mut(root).insert(HomeGroupRecords(kept.into()));
        let mut regrown = placed.clone();
        let block = regrown.blocks.values_mut().next().unwrap();
        block.deployed.last_mut().unwrap().guid = 51;

        apply(&mut world, placed).unwrap();
        let unchanged = world.get::<HomeGroupRecords>(root).unwrap().0.len();
        apply(&mut world, regrown).unwrap();

        let records = world.get::<HomeGroupRecords>(root).unwrap();
        assert_eq!(unchanged, 2);
        assert_eq!(records.0.keys().copied().collect::<Vec<_>>(), [STAKE_GROUP]);
    }

    #[test]
    fn applying_a_client_arrangement_keeps_the_configs_weekend_djinn_spots() {
        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        let current = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        let mut proposed = current.clone();
        proposed
            .blocks
            .values_mut()
            .for_each(|block| block.weekend_djinn.clear());

        apply(&mut world, proposed).unwrap();

        let stored = &crate::module::current_module(&world).unwrap().scenes[&EXTERIOR];
        let spots = |scene: &SceneArrangement| -> Vec<Pose> {
            let blocks = scene.blocks.values();
            blocks
                .flat_map(|block| &block.weekend_djinn)
                .copied()
                .collect()
        };

        assert!(!spots(&current).is_empty());
        assert_eq!(spots(stored), spots(&current));
    }

    #[test]
    fn a_field_placed_by_a_save_reaches_the_owner_in_a_plant_notify() {
        use open_shen_proto::game::HomePlantInfoNotify;

        use crate::testing::{EXTERIOR, OWNER};

        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        spawn_player(&mut world, OWNER).unwrap();
        world.resource_mut::<Outbox>().take();
        let mut proposed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        let field = PlacedField {
            guid: 90,
            furniture_id: FIELD,
            pose: Pose::default(),
            sub_fields: vec![Pose::default(); 4],
        };

        proposed.blocks.get_mut(&1).unwrap().fields = vec![field];

        apply(&mut world, proposed).unwrap();

        let sent = world.resource_mut::<Outbox>().take();
        let notify = sent
            .into_iter()
            .filter(|entry| entry.to == Recipient::Player(OWNER))
            .find_map(|entry| HomePlantInfoNotify::try_from(entry.packet).ok())
            .expect("a plant notify to the owner");
        let guids: Vec<u32> = notify
            .field_list
            .iter()
            .map(|field| field.field_guid)
            .collect();
        assert_eq!(guids, [90]);
    }

    #[test]
    fn a_new_main_house_swaps_the_live_room_for_its_own() {
        use crate::scenes::LiveScenes;
        use crate::testing::{EXTERIOR, OTHER_HOUSE, OTHER_ROOM, ROOM, live_world, piece};
        use open_shen_world_scene::scene::scene_entity;

        let mut world = live_world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        let root = crate::root::home_root(&world).unwrap();
        let old = *world.get::<LiveScenes>(root).unwrap();
        let mut proposed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        proposed.blocks.get_mut(&1).unwrap().deployed = vec![piece(OTHER_HOUSE, 50)];
        proposed.main_house = Some(piece(OTHER_HOUSE, 50));

        apply(&mut world, proposed).unwrap();

        let module = crate::module::current_module(&world).unwrap();
        assert_eq!(module.room_scene, OTHER_ROOM);
        assert!(!module.scenes.contains_key(&ROOM));
        let live = *world.get::<LiveScenes>(root).unwrap();
        assert_eq!(live.exterior, old.exterior);
        assert_eq!(scene_entity(&world, OTHER_ROOM), Some(live.room));
        assert!(world.get_entity(old.room).is_err());
    }

    #[test]
    fn each_arrangement_change_carries_the_modules_room_and_comfort_parts() {
        use crate::testing::{EXTERIOR, OTHER_HOUSE, OTHER_ROOM, drain_events, piece, tables};

        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        drain_events::<HomeArrangementChanged>(&mut world);
        let mut proposed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        let deployed = vec![piece(OTHER_HOUSE, 50), piece(TABLE, 51)];
        proposed.blocks.get_mut(&1).unwrap().deployed = deployed;
        proposed.main_house = Some(piece(OTHER_HOUSE, 50));

        apply(&mut world, proposed).unwrap();

        let module = crate::module::current_module(&world).unwrap();
        let comfort = module_comfort(&tables(), module, 1);
        let changed = drain_events::<HomeArrangementChanged>(&mut world);
        assert!(comfort.exterior_blocks.iter().any(|&block| block > 0));
        assert_eq!(changed.len(), 3);

        for event in &changed {
            assert_eq!(event.room_scene, OTHER_ROOM);
            assert_eq!(event.block_comfort, comfort.exterior_blocks);
            assert_eq!(event.room_comfort, comfort.room);
        }
    }

    #[test]
    fn a_new_main_house_reports_the_new_room_and_empties_the_old_one() {
        use crate::testing::{EXTERIOR, OTHER_HOUSE, OTHER_ROOM, ROOM, drain_events, piece};

        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        drain_events::<HomeArrangementChanged>(&mut world);
        let mut proposed = crate::module::current_module(&world).unwrap().scenes[&EXTERIOR].clone();
        proposed.blocks.get_mut(&1).unwrap().deployed = vec![piece(OTHER_HOUSE, 50)];
        proposed.main_house = Some(piece(OTHER_HOUSE, 50));

        apply(&mut world, proposed).unwrap();

        let changed = drain_events::<HomeArrangementChanged>(&mut world);
        let scenes: Vec<SceneId> = changed.iter().map(|event| event.scene_id).collect();
        assert_eq!(scenes, [EXTERIOR, ROOM, OTHER_ROOM]);
        assert!(changed[1].suites_with_avatar.is_empty());
    }

    /// `TABLE`, `GROUP_PIECE`, `TABLE`, `CHAIR`, with suites and groups naming both sides.
    fn indexed_block() -> BlockArrangement {
        use crate::testing::piece;

        BlockArrangement {
            block_id: 1,
            deployed: vec![
                piece(TABLE, 2),
                piece(GROUP_PIECE, 50),
                piece(TABLE, 3),
                piece(CHAIR, 4),
            ],
            suites: vec![FurnitureSuite {
                included: vec![0, 1, 2],
                ..FurnitureSuite::default()
            }],
            custom_suites: vec![CustomSuite { included: vec![3], ..CustomSuite::default() }],
            groups: vec![
                FurnitureGroup {
                    group_furniture_index: 1,
                    virtual_furniture: Vec::new(),
                },
                FurnitureGroup {
                    group_furniture_index: 3,
                    virtual_furniture: vec![piece(UNIT, 51)],
                },
            ],
            ..BlockArrangement::default()
        }
    }

    #[test]
    fn removing_a_deployed_piece_renumbers_the_blocks_indexes() {
        use crate::testing::piece;

        let mut block = indexed_block();

        block.remove_deployed(1);

        let ids: Vec<ItemId> = block
            .deployed
            .iter()
            .map(|piece| piece.furniture_id)
            .collect();
        assert_eq!(ids, [TABLE, TABLE, CHAIR]);
        assert!(block.deployed.iter().all(|piece| piece.parent == 1));
        assert_eq!(block.suites[0].included, [0, 1]);
        assert_eq!(block.custom_suites[0].included, [2]);
        assert_eq!(
            block.groups,
            [FurnitureGroup {
                group_furniture_index: 2,
                virtual_furniture: vec![piece(UNIT, 51)],
            }]
        );
    }

    #[test]
    fn a_group_short_of_its_configs_units_is_dropped_with_its_piece() {
        use crate::testing::tables;

        let mut block = indexed_block();
        let mut expected = indexed_block();
        expected.remove_deployed(1);

        block.drop_unmatched_groups(&tables());

        assert_eq!(block, expected);
    }

    #[test]
    fn a_group_without_a_config_or_with_its_units_is_kept() {
        use crate::testing::{piece, tables};

        let mut block = indexed_block();
        block.groups[0].virtual_furniture = vec![piece(UNIT, 52)];
        block.groups[1].virtual_furniture.clear();
        let expected = block.clone();

        block.drop_unmatched_groups(&tables());

        assert_eq!(block, expected);
    }
}
