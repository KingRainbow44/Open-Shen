//! Home block groups: the groups a scene's group pieces name, posed by the placed pieces.

use std::collections::{BTreeMap, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_resources::{HomeBlockCenter, HomeGroupConfig, HomeTables};
use open_shen_types::{ConfigId, GroupId, ItemId, SceneId, Vec3};
use open_shen_world_group::{GroupOverride, reload_home_groups};

use crate::arrangement::{Furniture, Pose, SceneArrangement};
use crate::module::current_module;
use crate::scenes::live_scene;

/// Official `data::GroupRecordType`, the number `HomeGetGroupRecordRsp.record_type` carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupRecordType {
    #[default]
    None = 0,
    Racing = 1,
    Balloon = 2,
    Stake = 3,
    Seek = 4,
    Explosion = 5,
}

impl GroupRecordType {
    fn from_name(name: &str) -> Self {
        match name {
            "GROUP_RECORD_TYPE_RACING" => Self::Racing,
            "GROUP_RECORD_TYPE_BALLOON" => Self::Balloon,
            "GROUP_RECORD_TYPE_STAKE" => Self::Stake,
            "GROUP_RECORD_TYPE_SEEK" => Self::Seek,
            "GROUP_RECORD_TYPE_EXPLOSION" => Self::Explosion,
            _ => Self::None,
        }
    }
}

/// Official `updateSceneGroups` with `updateHomeGroupData`'s poses: what `arrangement` loads.
pub fn home_groups(
    configs: &HashMap<ItemId, HomeGroupConfig>,
    centers: Option<&BTreeMap<u32, HomeBlockCenter>>,
    arrangement: &SceneArrangement,
) -> BTreeMap<GroupId, GroupOverride> {
    let pose = |named: NamedGroup| {
        let center = centers.and_then(|centers| centers.get(&named.block_id));
        let over = group_override(named.config, center, named.root, named.units);
        (named.id, over)
    };

    named_groups(configs, arrangement).map(pose).collect()
}

/// Official record clear on a save: the groups whose root piece left or changed guid.
pub fn moved_groups(
    configs: &HashMap<ItemId, HomeGroupConfig>,
    before: &SceneArrangement,
    after: &SceneArrangement,
) -> Vec<GroupId> {
    let after = group_guids(configs, after);
    let before = group_guids(configs, before).into_iter();
    let moved = before.filter(|(group, guid)| after.get(group) != Some(guid));

    moved.map(|(group, _)| group).collect()
}

/// A group a placed group piece names in the arrangement's scene.
struct NamedGroup<'a> {
    id: GroupId,
    config: &'a HomeGroupConfig,
    block_id: u32,
    root: &'a Furniture,
    units: &'a [Furniture],
}

/// Official `group_furniture_map_`'s groups, a later block's winning a repeat.
fn named_groups<'a>(
    configs: &'a HashMap<ItemId, HomeGroupConfig>,
    arrangement: &'a SceneArrangement,
) -> impl Iterator<Item = NamedGroup<'a>> {
    arrangement.blocks.values().flat_map(move |block| {
        block.groups.iter().filter_map(move |group| {
            let index = usize::try_from(group.group_furniture_index).ok()?;
            let root = block.deployed.get(index)?;
            let config = configs.get(&root.furniture_id)?;
            let id = *config.scene_groups.get(&arrangement.scene_id)?;

            Some(NamedGroup {
                id,
                config,
                block_id: block.block_id,
                root,
                units: &group.virtual_furniture,
            })
        })
    })
}

fn group_guids(
    configs: &HashMap<ItemId, HomeGroupConfig>,
    arrangement: &SceneArrangement,
) -> BTreeMap<GroupId, u32> {
    let guid = |named: NamedGroup| (named.id, named.root.guid);
    named_groups(configs, arrangement).map(guid).collect()
}

fn group_override(
    config: &HomeGroupConfig,
    center: Option<&HomeBlockCenter>,
    root: &Furniture,
    units: &[Furniture],
) -> GroupOverride {
    let mut members = BTreeMap::new();
    for unit in units {
        let Some(config_id) = config.units.get(&unit.furniture_id) else {
            continue;
        };
        let pose = absolute(center, unit.pose);
        members.insert(ConfigId(*config_id), (pose.pos, pose.rot));
    }

    GroupOverride {
        center: absolute(center, root.pose).pos,
        members,
    }
}

/// Official `updateAbsolutePosition`: the block centre plus the stored position turned by it.
pub(crate) fn absolute(center: Option<&HomeBlockCenter>, pose: Pose) -> Pose {
    let Some(center) = center else {
        return pose;
    };
    Pose {
        pos: center.pos + turn(center.rot, pose.pos),
        rot: pose.rot,
    }
}

/// Unity's `Quaternion.Euler(euler) * v`: degrees, turned about z, then x, then y.
pub(crate) fn turn(euler: Vec3, v: Vec3) -> Vec3 {
    let (sin_z, cos_z) = euler.z.to_radians().sin_cos();
    let (sin_x, cos_x) = euler.x.to_radians().sin_cos();
    let (sin_y, cos_y) = euler.y.to_radians().sin_cos();
    let v = Vec3::new(v.x * cos_z - v.y * sin_z, v.x * sin_z + v.y * cos_z, v.z);
    let v = Vec3::new(v.x, v.y * cos_x - v.z * sin_x, v.y * sin_x + v.z * cos_x);

    Vec3::new(v.x * cos_y + v.z * sin_y, v.y, v.z * cos_y - v.x * sin_y)
}

/// Official `getRecordTypeByGroupId`: the type of the piece whose config names `group`.
pub fn record_type(tables: &HomeTables, group: GroupId) -> GroupRecordType {
    let piece = tables
        .furniture_groups
        .iter()
        .find(|(_, config)| config.scene_groups.values().any(|named| *named == group))
        .map(|(piece, _)| *piece);
    let row = piece.and_then(|piece| tables.furniture.get(piece));
    row.map_or(GroupRecordType::None, |row| {
        GroupRecordType::from_name(&row.group_record_type)
    })
}

/// Official `reloadGroups` for a live scene of the current module, from its arrangement.
pub fn reload(world: &mut World, scene_id: SceneId) {
    let Some(scene) = live_scene(world, scene_id) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let arrangement = current_module(world).and_then(|module| module.scenes.get(&scene_id));
    let centers = tables.block_centers.get(&scene_id);

    let set = arrangement.map_or_else(BTreeMap::new, |arrangement| {
        home_groups(&tables.furniture_groups, centers, arrangement)
    });
    reload_home_groups(world, scene, set);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{HomeFurnitureRow, Table};

    use super::*;
    use crate::arrangement::{BlockArrangement, FurnitureGroup};

    const EXTERIOR: SceneId = SceneId(2001);
    const ROOM: SceneId = SceneId(2201);
    const BALLOON: ItemId = ItemId(376151);
    const BOARD: ItemId = ItemId(376152);
    const AREA: ItemId = ItemId(376153);
    const STRAY: ItemId = ItemId(376199);
    const GROUP: GroupId = GroupId(420010006);

    fn pose(x: f32, z: f32, yaw: f32) -> Pose {
        Pose {
            pos: Vec3::new(x, 318.0, z),
            rot: Vec3::new(0.0, yaw, 0.0),
        }
    }

    fn piece(furniture_id: ItemId, pose: Pose) -> Furniture {
        Furniture {
            furniture_id,
            pose,
            ..Furniture::default()
        }
    }

    fn configs() -> HashMap<ItemId, HomeGroupConfig> {
        let config = HomeGroupConfig {
            scene_groups: BTreeMap::from([(EXTERIOR, GROUP)]),
            units: BTreeMap::from([(BOARD, 6001), (AREA, 6002)]),
            ..HomeGroupConfig::default()
        };
        HashMap::from([(BALLOON, config)])
    }

    fn arrangement(scene_id: SceneId, root_index: u32) -> SceneArrangement {
        let virtual_furniture = vec![
            piece(BOARD, pose(855.0, 150.0, 0.0)),
            piece(AREA, pose(855.0, 128.0, 90.0)),
            piece(STRAY, pose(1.0, 1.0, 0.0)),
        ];
        let block = BlockArrangement {
            block_id: 1,
            deployed: vec![
                piece(ItemId(371201), pose(0.0, 0.0, 0.0)),
                piece(BALLOON, pose(854.6, 125.6, 30.0)),
            ],
            groups: vec![FurnitureGroup {
                group_furniture_index: root_index,
                virtual_furniture,
            }],
            ..BlockArrangement::default()
        };
        SceneArrangement {
            scene_id,
            blocks: BTreeMap::from([(1, block)]),
            ..SceneArrangement::default()
        }
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-3
    }

    #[test]
    fn a_group_piece_names_its_scenes_group_centred_on_the_root() {
        let groups = home_groups(&configs(), None, &arrangement(EXTERIOR, 1));
        assert_eq!(groups.keys().copied().collect::<Vec<_>>(), [GROUP]);
        assert_eq!(groups[&GROUP].center, Vec3::new(854.6, 318.0, 125.6));
    }

    #[test]
    fn each_named_virtual_piece_poses_its_member() {
        let groups = home_groups(&configs(), None, &arrangement(EXTERIOR, 1));

        let members = &groups[&GROUP].members;
        let board = pose(855.0, 150.0, 0.0);
        let area = pose(855.0, 128.0, 90.0);
        assert_eq!(members[&ConfigId(6001)], (board.pos, board.rot));
        assert_eq!(members[&ConfigId(6002)], (area.pos, area.rot));
    }

    #[test]
    fn a_virtual_piece_the_config_does_not_name_is_left_out() {
        let groups = home_groups(&configs(), None, &arrangement(EXTERIOR, 1));
        assert_eq!(groups[&GROUP].members.len(), 2);
    }

    #[test]
    fn a_root_index_past_the_deployed_pieces_names_no_group() {
        let groups = home_groups(&configs(), None, &arrangement(EXTERIOR, 2));
        assert!(groups.is_empty());
    }

    #[test]
    fn a_piece_without_a_config_or_a_group_for_this_scene_names_no_group() {
        let unconfigured = home_groups(&HashMap::new(), None, &arrangement(EXTERIOR, 1));
        let other_scene = home_groups(&configs(), None, &arrangement(ROOM, 1));
        let not_a_group_piece = home_groups(&configs(), None, &arrangement(EXTERIOR, 0));

        assert!(unconfigured.is_empty());
        assert!(other_scene.is_empty());
        assert!(not_a_group_piece.is_empty());
    }

    #[test]
    fn a_block_centre_moves_and_turns_the_poses() {
        let center = HomeBlockCenter {
            pos: Vec3::new(-12.5, 0.0, -5.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };
        let centers = BTreeMap::from([(1, center)]);

        let groups = home_groups(&configs(), Some(&centers), &arrangement(EXTERIOR, 1));

        let group = &groups[&GROUP];
        assert!(close(group.center, Vec3::new(113.1, 318.0, -859.6)));
        let (board_pos, board_rot) = group.members[&ConfigId(6001)];
        assert!(close(board_pos, Vec3::new(137.5, 318.0, -860.0)));
        assert_eq!(board_rot, Vec3::ZERO);
    }

    #[test]
    fn a_group_moves_when_its_root_piece_leaves_or_changes_guid() {
        let before = arrangement(EXTERIOR, 1);
        let mut regrown = before.clone();
        regrown.blocks.get_mut(&1).unwrap().deployed[1].guid = 9;
        let mut shifted = before.clone();
        shifted.blocks.get_mut(&1).unwrap().deployed[1].pose = pose(1.0, 1.0, 0.0);

        let gone = moved_groups(&configs(), &before, &arrangement(EXTERIOR, 0));
        let new_guid = moved_groups(&configs(), &before, &regrown);
        let same_guid = moved_groups(&configs(), &before, &shifted);

        assert_eq!((gone, new_guid), (vec![GROUP], vec![GROUP]));
        assert!(same_guid.is_empty());
    }

    #[test]
    fn the_record_type_is_the_naming_pieces_and_none_for_an_unknown_group() {
        let balloon = HomeFurnitureRow {
            id: BALLOON,
            group_record_type: "GROUP_RECORD_TYPE_BALLOON".to_owned(),
            ..HomeFurnitureRow::default()
        };
        let tables = HomeTables {
            furniture: Table::from_rows("furniture", vec![balloon]).unwrap(),
            furniture_groups: configs(),
            ..HomeTables::default()
        };
        assert_eq!(record_type(&tables, GROUP), GroupRecordType::Balloon);
        assert_eq!(record_type(&tables, GroupId(1)), GroupRecordType::None);
    }
}
