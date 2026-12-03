//! Official `buildCellEntities`' doors and operators of the running roguelike level.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::RogueCellState;
use open_shen_resources::{
    RogueCellType, RogueDungeonCellRow, RogueGadgetDir, RogueGadgetState, RogueGadgetType,
    RoguelikeTables,
};
use open_shen_types::{Uid, Vec3};

use crate::proto::{RoguelikeCellBin, RoguelikeStageBin};
use crate::roguelike_card::is_spring_banned;
use crate::roguelike_cell::running_level;
use crate::roguelike_run::roguelike_detail;

const NONE: u32 = RogueCellState::NONE.0 as u32;
const BATTLE: u32 = RogueCellState::BATTLE.0 as u32;
const SUCCESS: u32 = RogueCellState::SUCCESS.0 as u32;
const FINISH: u32 = RogueCellState::FINISH.0 as u32;

/// A room changed state or the spring ban moved: the seam brings the level's gadgets in line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoguelikeRoomsChanged {
    pub uid: Uid,
}

impl Event for RoguelikeRoomsChanged {}

/// One door or operator of a room, in the gadget state its room's state asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomGadget {
    pub cell_id: u32,
    pub kind: RogueGadgetType,
    /// A door's side of its room; `None` for an operator.
    pub dir: Option<RogueGadgetDir>,
    pub gadget_id: u32,
    pub pos: Vec3,
    pub rot: Vec3,
    pub state: u32,
    /// Official `RoguelikeOperatorComp`; `None` for a door.
    pub operator: Option<RoomOperator>,
}

/// Official `RoguelikeOperatorComp::toClient`'s room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomOperator {
    pub cell_config_id: u32,
    pub cell_id: u32,
    pub cell_type: u32,
    pub cell_state: u32,
}

/// Every door and operator of the player's running level; empty outside one.
pub fn room_gadgets(world: &World, player: Entity) -> Vec<RoomGadget> {
    let Some((_, detail)) = roguelike_detail(world, player) else {
        return Vec::new();
    };
    let Some(stage) = running_level(&detail.stages) else {
        return Vec::new();
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().roguelike;

    layout(tables, stage, is_spring_banned(tables, stage))
}

/// Init, boss and chest rooms build nothing, as official skips them.
fn layout(tables: &RoguelikeTables, stage: &RoguelikeStageBin, banned: bool) -> Vec<RoomGadget> {
    let mut gadgets = Vec::new();
    for cell in &stage.cells {
        let Some(row) = tables.cell(stage.dungeon_id, cell.cell_id) else {
            continue;
        };
        let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
        if matches!(
            kind,
            RogueCellType::Init | RogueCellType::Boss | RogueCellType::Chest
        ) {
            continue;
        }
        gadgets.extend(doors(tables, stage, row, cell, kind));
        gadgets.extend(operators(tables, row, cell, kind, banned));
    }
    gadgets
}

/// A side with no room gets a door turned around and shut; a side whose room is not built, none.
fn doors(
    tables: &RoguelikeTables,
    stage: &RoguelikeStageBin,
    row: &RogueDungeonCellRow,
    cell: &RoguelikeCellBin,
    kind: RogueCellType,
) -> Vec<RoomGadget> {
    let Some(door) = tables.gadget(RogueGadgetType::Door) else {
        return Vec::new();
    };
    let mut doors = Vec::new();
    for dir in RogueGadgetDir::ALL {
        let mut rot = Vec3::new(0.0, tables.gadget_rot(dir), 0.0);
        let state = match tables.neighbour(row, dir) {
            None => {
                rot.y += 180.0;
                RogueGadgetState::DoorClose
            }
            Some(adj_id) => {
                let Some(adj) = stage.cells.iter().find(|adj| adj.cell_id == adj_id) else {
                    continue;
                };
                door_state(cell, kind, adj)
            }
        };
        doors.push(RoomGadget {
            cell_id: cell.cell_id,
            kind: RogueGadgetType::Door,
            dir: Some(dir),
            gadget_id: door.gadget_id,
            pos: door_pos(row, dir),
            rot,
            state: door.state(state),
            operator: None,
        });
    }
    doors
}

/// Official `buildCellEntities`' open or shut door between two built rooms.
fn door_state(
    cell: &RoguelikeCellBin,
    kind: RogueCellType,
    adj: &RoguelikeCellBin,
) -> RogueGadgetState {
    if adj.cell_type == RogueCellType::Init.code() {
        return RogueGadgetState::DoorOpen;
    }
    let shut = match kind {
        RogueCellType::Elite | RogueCellType::Normal => match cell.state {
            BATTLE | SUCCESS => true,
            NONE => !is_finished(adj),
            _ => false,
        },
        RogueCellType::Store | RogueCellType::Spring | RogueCellType::Chest => {
            !is_finished(cell) && !is_finished(adj)
        }
        _ => false,
    };

    if shut {
        RogueGadgetState::DoorClose
    } else {
        RogueGadgetState::DoorOpen
    }
}

/// Official `getCellDoorPosition`: the door's side of the room's centre, raised by `doorDeltaY`.
fn door_pos(row: &RogueDungeonCellRow, dir: RogueGadgetDir) -> Vec3 {
    let mut pos = centre(row);
    let offset = row.door_offset;
    match dir {
        RogueGadgetDir::Right => pos.z += offset,
        RogueGadgetDir::Left => pos.z -= offset,
        RogueGadgetDir::Up => pos.x -= offset,
        RogueGadgetDir::Down => pos.x += offset,
    }
    pos.y += row.door_delta_y;
    pos
}

/// A spring's reveal is forbidden while springs are banned, unless it was already used.
fn operators(
    tables: &RoguelikeTables,
    row: &RogueDungeonCellRow,
    cell: &RoguelikeCellBin,
    kind: RogueCellType,
    banned: bool,
) -> Vec<RoomGadget> {
    let state = cell_gadget_state(kind, cell.state);
    let kinds: &[(RogueGadgetType, RogueGadgetState)] = match kind {
        RogueCellType::Spring if banned && cell.state != FINISH => &[
            (
                RogueGadgetType::SpringOperatorReveal,
                RogueGadgetState::OperatorForbid,
            ),
            (RogueGadgetType::SpringOperatorSwitch, state),
        ],
        RogueCellType::Spring => &[
            (RogueGadgetType::SpringOperatorReveal, state),
            (RogueGadgetType::SpringOperatorSwitch, state),
        ],
        RogueCellType::Normal => &[(RogueGadgetType::NormalOperator, state)],
        RogueCellType::Elite => &[(RogueGadgetType::EliteOperator, state)],
        RogueCellType::Store => &[(RogueGadgetType::SpringStore, state)],
        _ => &[],
    };
    let operator = RoomOperator {
        cell_config_id: row.id,
        cell_id: cell.cell_id,
        cell_type: cell.cell_type,
        cell_state: cell.state,
    };

    let gadget = |&(gadget_kind, gadget_state): &(RogueGadgetType, RogueGadgetState)| {
        let gadget_row = tables.gadget(gadget_kind)?;
        Some(RoomGadget {
            cell_id: cell.cell_id,
            kind: gadget_kind,
            dir: None,
            gadget_id: gadget_row.gadget_id,
            pos: centre(row),
            rot: Vec3::default(),
            state: gadget_row.state(gadget_state),
            operator: Some(operator),
        })
    };
    kinds.iter().filter_map(gadget).collect()
}

/// Official `getCellGadgetStateByCellState`; an unlisted pair reads `DOOR_OPEN`, as official's.
fn cell_gadget_state(kind: RogueCellType, state: u32) -> RogueGadgetState {
    match kind {
        RogueCellType::Spring | RogueCellType::Store => match state {
            NONE => RogueGadgetState::OperatorDefault,
            SUCCESS => RogueGadgetState::OperatorFinishChallenge,
            FINISH => RogueGadgetState::OperatorAfterUse,
            _ => RogueGadgetState::DoorOpen,
        },
        RogueCellType::Elite | RogueCellType::Normal => match state {
            NONE => RogueGadgetState::OperatorDefault,
            BATTLE => RogueGadgetState::OperatorInChallenge,
            SUCCESS => RogueGadgetState::OperatorFinishChallenge,
            _ => RogueGadgetState::OperatorAfterUse,
        },
        _ => RogueGadgetState::DoorOpen,
    }
}

/// Official `RogueCell::isCellFinish`: a combat room once `FINISH`, any other once won.
fn is_finished(cell: &RoguelikeCellBin) -> bool {
    let kind = RogueCellType::from_code(cell.cell_type).unwrap_or_default();
    match kind {
        RogueCellType::Elite | RogueCellType::Normal | RogueCellType::Boss => cell.state == FINISH,
        _ => matches!(cell.state, SUCCESS | FINISH),
    }
}

fn centre(row: &RogueDungeonCellRow) -> Vec3 {
    let at = |index: usize| row.cell_center_pos.get(index).copied().unwrap_or(0.0);
    Vec3::new(at(0), at(1), at(2))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{RogueGadgetRotRow, RogueGadgetRow, RogueGadgetStateValue, Table};

    use super::*;

    const DUNGEON: u32 = 3017;
    const INIT: u32 = 1;
    const SPRING: u32 = 2;
    const NORMAL: u32 = 3;
    const OPEN: u32 = 201;
    const SHUT: u32 = 0;

    fn tables() -> RoguelikeTables {
        let cell = |cell_id, adjacency: &[u32], map: [u32; 2], z: f32| RogueDungeonCellRow {
            id: cell_id + 100,
            dungeon_id: DUNGEON,
            cell_id,
            adjacency_cell_list: adjacency.to_vec(),
            cell_center_pos: vec![0.0, 0.0, z],
            door_offset: 20.0,
            door_delta_y: 0.5,
            map_coordinate: map.to_vec(),
            ..RogueDungeonCellRow::default()
        };
        let cells = vec![
            cell(INIT, &[SPRING], [1, 1], 80.0),
            cell(SPRING, &[INIT, NORMAL], [2, 1], 160.0),
            cell(NORMAL, &[SPRING], [2, 2], 240.0),
        ];
        let state = |state, value| RogueGadgetStateValue { state, value };
        let gadget = |id, gadget_type, states| RogueGadgetRow {
            id,
            gadget_id: 70_310_000 + id,
            gadget_type,
            states,
        };
        let operator = vec![
            state(RogueGadgetState::OperatorDefault, 0),
            state(RogueGadgetState::OperatorInChallenge, 201),
            state(RogueGadgetState::OperatorFinishChallenge, 203),
            state(RogueGadgetState::OperatorAfterUse, 204),
        ];
        let mut reveal = operator.clone();
        reveal.push(state(RogueGadgetState::OperatorForbid, 202));
        let gadgets = vec![
            gadget(
                1,
                RogueGadgetType::Door,
                vec![
                    state(RogueGadgetState::DoorOpen, OPEN),
                    state(RogueGadgetState::DoorClose, SHUT),
                ],
            ),
            gadget(2, RogueGadgetType::NormalOperator, operator),
            gadget(4, RogueGadgetType::SpringOperatorReveal, reveal),
            gadget(5, RogueGadgetType::SpringOperatorSwitch, Vec::new()),
        ];
        let rot = |id, dir, rot| RogueGadgetRotRow { id, dir, rot };
        let rots = vec![
            rot(1, RogueGadgetDir::Up, 90.0),
            rot(2, RogueGadgetDir::Down, 270.0),
            rot(3, RogueGadgetDir::Left, 0.0),
            rot(4, RogueGadgetDir::Right, 180.0),
        ];

        RoguelikeTables {
            cells: Table::from_rows("cells", cells).unwrap(),
            gadgets: Table::from_rows("gadgets", gadgets).unwrap(),
            gadget_rots: Table::from_rows("rots", rots).unwrap(),
            ..RoguelikeTables::default()
        }
    }

    fn stage(spring: u32, normal: u32) -> RoguelikeStageBin {
        let cell = |cell_id, kind: RogueCellType, state| RoguelikeCellBin {
            cell_id,
            cell_type: kind.code(),
            state,
            ..RoguelikeCellBin::default()
        };
        RoguelikeStageBin {
            dungeon_id: DUNGEON,
            cells: vec![
                cell(INIT, RogueCellType::Init, NONE),
                cell(SPRING, RogueCellType::Spring, spring),
                cell(NORMAL, RogueCellType::Normal, normal),
            ],
            ..RoguelikeStageBin::default()
        }
    }

    fn door(gadgets: &[RoomGadget], cell_id: u32, dir: RogueGadgetDir) -> &RoomGadget {
        let mut doors = gadgets.iter();
        doors
            .find(|gadget| gadget.cell_id == cell_id && gadget.dir == Some(dir))
            .unwrap()
    }

    fn operator(gadgets: &[RoomGadget], kind: RogueGadgetType) -> &RoomGadget {
        gadgets.iter().find(|gadget| gadget.kind == kind).unwrap()
    }

    #[test]
    fn a_spring_room_gets_four_doors_and_its_two_operators() {
        let gadgets = layout(&tables(), &stage(NONE, NONE), false);

        assert!(gadgets.iter().all(|gadget| gadget.cell_id != INIT));
        let spring: Vec<&RoomGadget> = gadgets
            .iter()
            .filter(|gadget| gadget.cell_id == SPRING)
            .collect();
        assert_eq!(spring.len(), 6);
        let left = door(&gadgets, SPRING, RogueGadgetDir::Left);
        assert_eq!((left.gadget_id, left.state), (70_310_001, OPEN));
        assert_eq!(left.pos, Vec3::new(0.0, 0.5, 140.0));
        assert_eq!(left.rot, Vec3::new(0.0, 0.0, 0.0));
        let up = door(&gadgets, SPRING, RogueGadgetDir::Up);
        assert_eq!((up.state, up.rot.y), (SHUT, 270.0));
        assert_eq!(up.pos, Vec3::new(-20.0, 0.5, 160.0));
        assert_eq!(door(&gadgets, SPRING, RogueGadgetDir::Down).state, SHUT);
        let reveal = operator(&gadgets, RogueGadgetType::SpringOperatorReveal);
        assert_eq!((reveal.state, reveal.pos), (0, Vec3::new(0.0, 0.0, 160.0)));
        let room = RoomOperator {
            cell_config_id: 102,
            cell_id: SPRING,
            cell_type: RogueCellType::Spring.code(),
            cell_state: NONE,
        };
        assert_eq!(reveal.operator, Some(room));
        let switch = operator(&gadgets, RogueGadgetType::SpringOperatorSwitch);
        assert_eq!((switch.gadget_id, switch.state), (70_310_005, 0));
    }

    #[test]
    fn a_used_spring_opens_its_doors_and_a_ban_forbids_only_an_unused_one() {
        let used = layout(&tables(), &stage(FINISH, NONE), false);
        assert_eq!(door(&used, SPRING, RogueGadgetDir::Down).state, OPEN);
        assert_eq!(door(&used, NORMAL, RogueGadgetDir::Up).state, OPEN);
        let reveal = operator(&used, RogueGadgetType::SpringOperatorReveal);
        assert_eq!(reveal.state, 204);

        let banned = layout(&tables(), &stage(NONE, NONE), true);
        let reveal = operator(&banned, RogueGadgetType::SpringOperatorReveal);
        assert_eq!(reveal.state, 202);
        let used_banned = layout(&tables(), &stage(FINISH, NONE), true);
        let reveal = operator(&used_banned, RogueGadgetType::SpringOperatorReveal);
        assert_eq!(reveal.state, 204);
    }

    #[test]
    fn a_fought_room_shuts_its_doors_until_it_finishes() {
        let fighting = layout(&tables(), &stage(FINISH, BATTLE), false);
        assert_eq!(door(&fighting, NORMAL, RogueGadgetDir::Up).state, SHUT);
        let challenge = operator(&fighting, RogueGadgetType::NormalOperator);
        assert_eq!(challenge.state, 201);
        let won = layout(&tables(), &stage(FINISH, SUCCESS), false);
        assert_eq!(door(&won, NORMAL, RogueGadgetDir::Up).state, SHUT);

        let finished = layout(&tables(), &stage(NONE, FINISH), false);
        assert_eq!(door(&finished, NORMAL, RogueGadgetDir::Up).state, OPEN);
        assert_eq!(door(&finished, SPRING, RogueGadgetDir::Down).state, OPEN);
        let used = operator(&finished, RogueGadgetType::NormalOperator);
        assert_eq!(used.state, 204);
    }
}
