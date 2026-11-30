use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{EntityId, Vec2, Vec3};

use crate::aoi::cell::{Cell, CellRect, cell_of};
use crate::aoi::vision::{LEVELS, Visibility, VisionLevel, VisionSpec, VisionTable};

/// Official `lobby_room_id`: room 0 is placed here, so the client's room 1 shares it.
pub const LOBBY_ROOM: u32 = 1;

/// The room an entity is placed in when it spawns, official create params' `room_id`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnRoom(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SightMode {
    Grid,
    Room,
}

/// Where a viewer looks from: its eye cell in each level grid, or its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eye {
    Grid { cells: [Cell; LEVELS] },
    Room(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Cell(Cell),
    Room(u32),
    /// `Always`, `Hidden` and `WithOwner` entities, and ranged ones without a vision table.
    Unplaced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub id: EntityId,
    pub visibility: Visibility,
    pub at: Slot,
}

/// On every scene entity: what is placed where, by vision level or by room.
#[derive(Component, Debug)]
pub struct SceneSight {
    index: SightIndex,
    placed: HashMap<Entity, Placement>,
    always: Vec<Entity>,
    followers: HashMap<Entity, Vec<Entity>>,
    /// Group members with a non-zero vision type; kept across a re-place, dropped on `remove`.
    group_vision: HashMap<Entity, u32>,
}

#[derive(Debug)]
enum SightIndex {
    Grid {
        origin: Vec2,
        /// None without a `VisionTable`: ranged entities are then never seen.
        levels: Option<Box<[LevelGrid; LEVELS]>>,
    },
    /// The lobby holds everything not moved yet; `room_of` covers unlisted entities too.
    Room {
        rooms: HashMap<u32, Vec<Entity>>,
        room_of: HashMap<Entity, u32>,
    },
}

#[derive(Debug)]
struct LevelGrid {
    spec: VisionSpec,
    cells: HashMap<Cell, Vec<Entity>>,
}

impl SceneSight {
    pub fn new(mode: SightMode, origin: Vec2, table: Option<&VisionTable>) -> Self {
        let index = match mode {
            SightMode::Grid => SightIndex::Grid {
                origin,
                levels: table.map(|table| {
                    Box::new(VisionLevel::ALL.map(|level| LevelGrid {
                        spec: table.get(level),
                        cells: HashMap::new(),
                    }))
                }),
            },
            SightMode::Room => SightIndex::Room {
                rooms: HashMap::new(),
                room_of: HashMap::new(),
            },
        };
        Self {
            index,
            placed: HashMap::new(),
            always: Vec::new(),
            followers: HashMap::new(),
            group_vision: HashMap::new(),
        }
    }

    pub(crate) fn set_group_vision_type(&mut self, entity: Entity, vision_type: u32) {
        self.group_vision.insert(entity, vision_type);
    }

    /// 0 for an entity outside any vision type group.
    pub fn group_vision_type(&self, entity: Entity) -> u32 {
        self.group_vision.get(&entity).copied().unwrap_or_default()
    }

    /// Re-places an entity already placed, so a visibility change is one call.
    pub fn place(&mut self, entity: Entity, id: EntityId, visibility: Visibility, pos: Vec3) {
        self.unplace(entity);
        let at = match visibility {
            Visibility::Always => {
                self.always.push(entity);
                Slot::Unplaced
            }
            Visibility::WithOwner(owner) => {
                self.followers.entry(owner).or_default().push(entity);
                Slot::Unplaced
            }
            Visibility::Hidden => Slot::Unplaced,
            ranged => self.list(entity, ranged.level(), pos),
        };
        self.placed.insert(entity, Placement { id, visibility, at });
    }

    /// Leaving the scene: the entity's room is forgotten too.
    pub fn remove(&mut self, entity: Entity) -> Option<Placement> {
        self.group_vision.remove(&entity);
        if let SightIndex::Room { room_of, .. } = &mut self.index {
            room_of.remove(&entity);
        }
        self.unplace(entity)
    }

    fn unplace(&mut self, entity: Entity) -> Option<Placement> {
        let placement = self.placed.remove(&entity)?;
        self.unlist_slot(entity, placement);
        match placement.visibility {
            Visibility::Always => unlist(&mut self.always, entity),
            Visibility::WithOwner(owner) => {
                if let Some(members) = self.followers.get_mut(&owner) {
                    unlist(members, entity);
                    if members.is_empty() {
                        self.followers.remove(&owner);
                    }
                }
            }
            _ => {}
        }
        Some(placement)
    }

    /// The old and new slot when it changed; None while it stays in its cell or room.
    pub fn relocate(&mut self, entity: Entity, pos: Vec3) -> Option<(Slot, Slot)> {
        let placement = *self.placed.get(&entity)?;
        let Slot::Cell(old) = placement.at else {
            return None;
        };
        let SightIndex::Grid {
            origin,
            levels: Some(levels),
        } = &self.index
        else {
            return None;
        };
        let level = placement.visibility.level()?;
        let new = level_cell(levels, *origin, level, pos);
        if new == old {
            return None;
        }
        self.unlist_slot(entity, placement);
        let at = self.list(entity, Some(level), pos);
        self.placed.get_mut(&entity)?.at = at;
        Some((placement.at, at))
    }

    /// Room sight only; any entity's room is kept, so an avatar's room can be an eye.
    pub fn move_room(&mut self, entity: Entity, room: u32) -> Option<(Slot, Slot)> {
        let SightIndex::Room { room_of, .. } = &mut self.index else {
            return None;
        };
        let room = lobby_or(room);
        room_of.insert(entity, room);
        let placement = *self.placed.get(&entity)?;
        let Slot::Room(old) = placement.at else {
            return None;
        };
        if old == room {
            return None;
        }
        self.unlist_slot(entity, placement);
        let at = self.list(entity, placement.visibility.level(), Vec3::ZERO);
        self.placed.get_mut(&entity)?.at = at;
        Some((placement.at, at))
    }

    /// Adds a ranged entity to its cell or room list; Unplaced without a vision table.
    fn list(&mut self, entity: Entity, level: Option<VisionLevel>, pos: Vec3) -> Slot {
        match &mut self.index {
            SightIndex::Grid {
                origin,
                levels: Some(levels),
            } => {
                let Some(level) = level else {
                    return Slot::Unplaced;
                };
                let cell = level_cell(levels, *origin, level, pos);
                levels[level.index()]
                    .cells
                    .entry(cell)
                    .or_default()
                    .push(entity);
                Slot::Cell(cell)
            }
            SightIndex::Grid { levels: None, .. } => Slot::Unplaced,
            SightIndex::Room { rooms, room_of } => {
                let room = room_of.get(&entity).copied().unwrap_or(LOBBY_ROOM);
                rooms.entry(room).or_default().push(entity);
                Slot::Room(room)
            }
        }
    }

    fn unlist_slot(&mut self, entity: Entity, placement: Placement) {
        match (&mut self.index, placement.at, placement.visibility.level()) {
            (
                SightIndex::Grid {
                    levels: Some(levels),
                    ..
                },
                Slot::Cell(cell),
                Some(level),
            ) => {
                let grid = &mut levels[level.index()];
                if let Some(list) = grid.cells.get_mut(&cell) {
                    unlist(list, entity);
                    if list.is_empty() {
                        grid.cells.remove(&cell);
                    }
                }
            }
            (SightIndex::Room { rooms, .. }, Slot::Room(room), _) => {
                if let Some(list) = rooms.get_mut(&room) {
                    unlist(list, entity);
                }
            }
            _ => {}
        }
    }

    /// Official `Entity::getRoomId`: 0 in a grid scene, the lobby for an entity never moved.
    pub fn room(&self, entity: Entity) -> u32 {
        match &self.index {
            SightIndex::Grid { .. } => 0,
            SightIndex::Room { room_of, .. } => room_of.get(&entity).copied().unwrap_or(LOBBY_ROOM),
        }
    }

    pub fn placement(&self, entity: Entity) -> Option<&Placement> {
        self.placed.get(&entity)
    }

    pub fn mode(&self) -> SightMode {
        match self.index {
            SightIndex::Grid { .. } => SightMode::Grid,
            SightIndex::Room { .. } => SightMode::Room,
        }
    }

    /// The eye of a viewer whose eye entity is `entity` standing at `pos`.
    pub fn eye(&self, entity: Entity, pos: Vec3) -> Eye {
        match &self.index {
            SightIndex::Grid { origin, levels } => {
                let cells = match levels {
                    Some(levels) => {
                        VisionLevel::ALL.map(|level| level_cell(levels, *origin, level, pos))
                    }
                    None => [Cell::default(); LEVELS],
                };
                Eye::Grid { cells }
            }
            SightIndex::Room { room_of, .. } => {
                Eye::Room(room_of.get(&entity).copied().unwrap_or(LOBBY_ROOM))
            }
        }
    }

    /// Every placed entity a viewer with `eye` could see, before the per-player filter.
    pub fn candidates(&self, eye: Option<&Eye>) -> Vec<Entity> {
        let mut found = Vec::new();
        match (&self.index, eye) {
            (
                SightIndex::Grid {
                    levels: Some(levels),
                    ..
                },
                Some(Eye::Grid { cells }),
            ) => {
                for level in VisionLevel::ALL {
                    let grid = &levels[level.index()];
                    let around = CellRect::around(cells[level.index()], grid.spec.radius_cells());
                    for cell in around.cells() {
                        if let Some(listed) = grid.cells.get(&cell) {
                            found.extend(listed.iter().copied());
                        }
                    }
                }
            }
            (SightIndex::Room { rooms, .. }, Some(Eye::Room(room))) => {
                if let Some(listed) = rooms.get(room) {
                    found.extend(listed.iter().copied());
                }
            }
            _ => {}
        }
        found.extend(self.always.iter().copied());
        let owners = found.len();
        for at in 0..owners {
            if let Some(members) = self.followers.get(&found[at]) {
                found.extend(members.iter().copied());
            }
        }
        found
    }

    pub(crate) fn followers_of(&self, owner: Entity) -> &[Entity] {
        self.followers
            .get(&owner)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// `slot` lies within `level`'s sight square around `eye`, or in the eye's room.
    pub(crate) fn in_range(&self, eye: &Eye, slot: Slot, level: VisionLevel) -> bool {
        match (&self.index, eye, slot) {
            (
                SightIndex::Grid {
                    levels: Some(levels),
                    ..
                },
                Eye::Grid { cells },
                Slot::Cell(cell),
            ) => {
                let radius = levels[level.index()].spec.radius_cells();
                CellRect::around(cells[level.index()], radius).contains(cell)
            }
            (SightIndex::Room { .. }, Eye::Room(eye_room), Slot::Room(room)) => *eye_room == room,
            _ => false,
        }
    }
}

fn level_cell(levels: &[LevelGrid; LEVELS], origin: Vec2, level: VisionLevel, pos: Vec3) -> Cell {
    cell_of(pos, origin, levels[level.index()].spec.grid_width_m)
}

fn lobby_or(room: u32) -> u32 {
    if room == 0 { LOBBY_ROOM } else { room }
}

fn unlist(list: &mut Vec<Entity>, entity: Entity) {
    if let Some(at) = list.iter().position(|listed| *listed == entity) {
        list.swap_remove(at);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityCategory, Uid};

    use super::*;
    use crate::aoi::vision::tests::seed_table;

    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count).map(|_| world.spawn_empty().id()).collect()
    }

    fn id(index: u32) -> EntityId {
        EntityId::new(EntityCategory::Monster, index).unwrap()
    }

    fn grid() -> SceneSight {
        SceneSight::new(SightMode::Grid, Vec2::new(0.0, 0.0), Some(&seed_table()))
    }

    fn at(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    #[test]
    fn an_entity_lives_only_in_its_own_level_grid() {
        let mut sight = grid();
        let [near, remote] = entities(2)[..] else {
            unreachable!()
        };
        sight.place(
            near,
            id(1),
            Visibility::Range(VisionLevel::Nearby),
            at(30.0, 30.0),
        );
        sight.place(
            remote,
            id(2),
            Visibility::Range(VisionLevel::Remote),
            at(30.0, 30.0),
        );

        let eye_far = sight.eye(near, at(30.0 + 20.0 * 3.0, 30.0));
        assert_eq!(sight.candidates(Some(&eye_far)), [remote]);
        let eye_near = sight.eye(near, at(50.0, 30.0));
        assert_eq!(sight.candidates(Some(&eye_near)), [remote, near]);
        assert_eq!(
            sight.placement(near).unwrap().at,
            Slot::Cell(Cell { x: 1, z: 1 })
        );
        assert_eq!(
            sight.placement(remote).unwrap().at,
            Slot::Cell(Cell { x: 0, z: 0 })
        );
    }

    #[test]
    fn relocate_inside_a_cell_reports_nothing() {
        let mut sight = grid();
        let monster = entities(1)[0];
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(1.0, 1.0),
        );
        assert_eq!(sight.relocate(monster, at(19.5, 19.5)), None);
        assert_eq!(
            sight.placement(monster).unwrap().at,
            Slot::Cell(Cell::default())
        );
    }

    #[test]
    fn relocate_across_a_cell_reports_both_slots() {
        let mut sight = grid();
        let monster = entities(1)[0];
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(1.0, 1.0),
        );
        assert_eq!(
            sight.relocate(monster, at(-1.0, 41.0)),
            Some((
                Slot::Cell(Cell::default()),
                Slot::Cell(Cell { x: -1, z: 2 })
            ))
        );
        let eye = sight.eye(monster, at(-1.0, 41.0));
        assert_eq!(sight.candidates(Some(&eye)), [monster]);
    }

    #[test]
    fn removing_an_entity_clears_its_cell() {
        let mut sight = grid();
        let [monster, avatar] = entities(2)[..] else {
            unreachable!()
        };
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(1.0, 1.0),
        );
        sight.place(avatar, id(2), Visibility::Always, at(1.0, 1.0));
        let eye = sight.eye(avatar, at(1.0, 1.0));
        assert_eq!(sight.candidates(Some(&eye)), [monster, avatar]);

        assert_eq!(sight.remove(monster).unwrap().id, id(1));
        assert_eq!(sight.remove(avatar).unwrap().at, Slot::Unplaced);
        assert!(sight.candidates(Some(&eye)).is_empty());
        assert_eq!(sight.remove(monster), None);
    }

    #[test]
    fn room_sight_sees_only_the_same_room() {
        let mut sight = SceneSight::new(SightMode::Room, Vec2::default(), None);
        let [avatar, chair, lamp, guest] = entities(4)[..] else {
            unreachable!()
        };
        let range = Visibility::Range(VisionLevel::Normal);
        sight.place(avatar, id(1), Visibility::Always, at(0.0, 0.0));
        sight.place(chair, id(2), range, at(500.0, 0.0));
        sight.place(lamp, id(3), range, at(0.0, 0.0));
        sight.place(
            guest,
            id(4),
            Visibility::OwnerOnly {
                uid: Uid(2),
                level: VisionLevel::Normal,
            },
            at(0.0, 0.0),
        );
        assert_eq!(
            sight.move_room(lamp, 2),
            Some((Slot::Room(LOBBY_ROOM), Slot::Room(2)))
        );
        assert_eq!(sight.move_room(lamp, 2), None);

        let hall = sight.eye(avatar, at(0.0, 0.0));
        assert_eq!(hall, Eye::Room(LOBBY_ROOM));
        assert_eq!(sight.candidates(Some(&hall)), [chair, guest, avatar]);
        assert_eq!(sight.move_room(avatar, 2), None);
        let study = sight.eye(avatar, at(0.0, 0.0));
        assert_eq!(study, Eye::Room(2));
        assert_eq!(sight.candidates(Some(&study)), [lamp, avatar]);
    }

    #[test]
    fn a_removed_entity_forgets_its_room_but_a_replaced_one_keeps_it() {
        let mut sight = SceneSight::new(SightMode::Room, Vec2::default(), None);
        let avatar = entities(1)[0];
        sight.place(avatar, id(1), Visibility::Always, at(0.0, 0.0));
        sight.move_room(avatar, 2);

        sight.place(avatar, id(1), Visibility::Hidden, at(0.0, 0.0));
        assert_eq!(sight.eye(avatar, at(0.0, 0.0)), Eye::Room(2));

        sight.remove(avatar);
        sight.place(avatar, id(1), Visibility::Always, at(0.0, 0.0));
        assert_eq!(sight.eye(avatar, at(0.0, 0.0)), Eye::Room(LOBBY_ROOM));
    }

    #[test]
    fn room_zero_and_room_one_are_both_the_lobby() {
        let mut sight = SceneSight::new(SightMode::Room, Vec2::default(), None);
        let [avatar, lyre, stool] = entities(3)[..] else {
            unreachable!()
        };
        let range = Visibility::Range(VisionLevel::Normal);
        sight.place(avatar, id(1), Visibility::Always, at(0.0, 0.0));
        sight.place(lyre, id(2), range, at(0.0, 5.0));
        sight.place(stool, id(3), range, at(0.0, 5.0));

        assert_eq!(sight.move_room(lyre, LOBBY_ROOM), None);
        assert_eq!(sight.move_room(stool, 0), None);
        assert_eq!(sight.placement(stool).unwrap().at, Slot::Room(LOBBY_ROOM));

        let lobby = sight.eye(avatar, at(0.0, 0.0));
        assert_eq!(lobby, Eye::Room(LOBBY_ROOM));
        assert_eq!(sight.candidates(Some(&lobby)), [lyre, stool, avatar]);
    }

    #[test]
    fn sight_group_members_follow_their_owner_into_the_candidates() {
        let mut sight = grid();
        let [monster, shield, avatar] = entities(3)[..] else {
            unreachable!()
        };
        sight.place(avatar, id(3), Visibility::Always, at(0.0, 0.0));
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(1.0, 1.0),
        );
        sight.place(shield, id(2), Visibility::WithOwner(monster), at(1.0, 1.0));
        let eye = sight.eye(avatar, at(1.0, 1.0));
        assert_eq!(sight.candidates(Some(&eye)), [monster, avatar, shield]);
        let away = sight.eye(avatar, at(500.0, 1.0));
        assert_eq!(sight.candidates(Some(&away)), [avatar]);
    }

    #[test]
    fn without_a_vision_table_ranged_entities_are_never_candidates() {
        let mut sight = SceneSight::new(SightMode::Grid, Vec2::default(), None);
        let [monster, avatar] = entities(2)[..] else {
            unreachable!()
        };
        sight.place(
            monster,
            id(1),
            Visibility::Range(VisionLevel::Normal),
            at(1.0, 1.0),
        );
        sight.place(avatar, id(2), Visibility::Always, at(1.0, 1.0));
        assert_eq!(sight.placement(monster).unwrap().at, Slot::Unplaced);
        let eye = sight.eye(avatar, at(1.0, 1.0));
        assert_eq!(sight.candidates(Some(&eye)), [avatar]);
    }
}
