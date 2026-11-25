//! Official `fillHomeMarkPointNotify`: what the realm map marks in every scene of a module.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::home_mark_point_furniture_data::Extra;
use open_shen_proto::game::{
    HomeMarkPointFurnitureData, HomeMarkPointNPCData, HomeMarkPointNotify, HomeMarkPointSceneData,
    HomeMarkPointSuiteData,
};
use open_shen_resources::HomeTables;
use open_shen_types::{ItemId, SceneId, SceneType, Vec3};
use open_shen_world_scene::scene::SceneLayouts;

use crate::arrangement::{BlockArrangement, Furniture, SceneArrangement};
use crate::groups::{absolute, turn};
use crate::module::{ModuleState, current_module};

const SUITE_FURNITURE: &str = "CONST_VALUE_HOME_SUITE_FURNITURE_ID";
const TELEPORT_POINT: &str = "TeleportPoint";
const PAIMON: &str = "Paimon";

/// The 7.2 client's `specialFurnitureType` numbers; 3.4 numbers its first eighteen the same.
const SPECIAL_TYPES: [&str; 20] = [
    "NormalFurnitrue",
    "BlockDependent",
    "FarmField",
    TELEPORT_POINT,
    "Fishpond",
    "NPC",
    "Apartment",
    "FurnitureSuite",
    PAIMON,
    "Fish",
    "CustomBaseFurnitrue",
    "CustomNodeFurnitrue",
    "VirtualFurnitrue",
    "GroupFurnitrue",
    "CoopPictureFrame",
    "ChangeBgmFurniture",
    "ServerGadget",
    "Fishtank",
    "LavaFish",
    "LavaFishpond",
];

/// One `HomeMarkPointSceneData` per scene of `module`; `safe_point` answers only exteriors.
pub fn mark_points(
    tables: &HomeTables,
    suite_furniture: ItemId,
    module: &ModuleState,
    safe_point: impl Fn(SceneId) -> Option<Vec3>,
) -> HomeMarkPointNotify {
    let marker = Marker {
        tables,
        suite_furniture,
    };
    let scenes = module.scenes.values().map(|scene| HomeMarkPointSceneData {
        furniture_list: marker.scene(scene),
        safe_point_pos: safe_point(scene.scene_id).map(to_vector),
        teapot_spirit_pos: Some(to_vector(scene.djinn_pos)),
        scene_id: scene.scene_id.0,
        module_id: module.module_id,
        ..HomeMarkPointSceneData::default()
    });

    HomeMarkPointNotify {
        mark_point_data_list: scenes.collect(),
        ..HomeMarkPointNotify::default()
    }
}

/// The current module's notify to `to`; nothing outside a home or before a first module.
pub fn send_mark_points(world: &mut World, to: Recipient) {
    let data = world.resource::<GameData>().0.clone();
    let layouts = world
        .get_resource::<SceneLayouts>()
        .map(|layouts| layouts.0.clone());
    let suite_furniture = data.item().const_values.u32(SUITE_FURNITURE).unwrap_or(0);
    let safe_point = |scene_id| {
        let row = data.scene().scenes.get(scene_id)?;
        let exterior = row.scene_type == SceneType::HomeWorld;
        let layout = layouts.as_ref()?.get(&scene_id)?;
        exterior.then_some(layout.born_pos)
    };

    let Some(module) = current_module(world) else {
        return;
    };
    let notify = mark_points(data.home(), ItemId(suite_furniture), module, safe_point);
    send(world, to, notify);
}

struct Marker<'a> {
    tables: &'a HomeTables,
    suite_furniture: ItemId,
}

impl Marker<'_> {
    /// Official order: companions, fields, suites, open teleports by guid, house, Paimon pieces.
    fn scene(&self, scene: &SceneArrangement) -> Vec<HomeMarkPointFurnitureData> {
        let centers = self.tables.block_centers.get(&scene.scene_id);
        let blocks = || {
            scene.blocks.values().map(move |block| {
                let center = centers.and_then(|centers| centers.get(&block.block_id));
                (block, move |piece: &Furniture| absolute(center, piece.pose))
            })
        };

        let mut marks: Vec<_> = blocks().flat_map(|(block, _)| self.placed(block)).collect();

        let mut teleports = BTreeMap::new();
        for (block, pose_of) in blocks().filter(|(block, _)| block.unlocked) {
            for piece in self.deployed(block, TELEPORT_POINT) {
                let pose = pose_of(piece);
                let offset = self.tables.transfer_offsets.get(&piece.furniture_id);
                let pos = pose.pos + turn(pose.rot, offset.copied().unwrap_or_default());
                teleports.insert(piece.guid, self.mark(piece.guid, piece.furniture_id, pos));
            }
        }
        marks.extend(teleports.into_values());

        if let Some(house) = &scene.main_house {
            marks.push(self.mark(house.guid, house.furniture_id, house.pose.pos));
        }

        for (block, pose_of) in blocks() {
            for piece in self.deployed(block, PAIMON) {
                let pos = pose_of(piece).pos;
                marks.push(self.mark(piece.guid, piece.furniture_id, pos));
            }
        }

        marks
    }

    fn placed(&self, block: &BlockArrangement) -> Vec<HomeMarkPointFurnitureData> {
        let npcs = block.npcs.iter().map(|npc| {
            let row = self.tables.npcs.get(npc.avatar_id);
            let furniture_id = row.map_or(ItemId(0), |row| row.furniture_id);
            let data = HomeMarkPointNPCData {
                avatar_id: npc.avatar_id.0,
                costume_id: npc.costume_id,
                ..HomeMarkPointNPCData::default()
            };
            HomeMarkPointFurnitureData {
                extra: Some(Extra::NpcData(data)),
                ..self.mark(0, furniture_id, npc.pose.pos)
            }
        });
        let fields = block
            .fields
            .iter()
            .map(|field| self.mark(field.guid, field.furniture_id, field.pose.pos));
        let suites = block.suites.iter().map(|suite| {
            let data = HomeMarkPointSuiteData {
                suite_id: suite.suite_id,
                ..HomeMarkPointSuiteData::default()
            };
            HomeMarkPointFurnitureData {
                extra: Some(Extra::SuiteData(data)),
                ..self.mark(suite.guid, self.suite_furniture, suite.pos)
            }
        });

        npcs.chain(fields).chain(suites).collect()
    }

    fn deployed<'b>(
        &self,
        block: &'b BlockArrangement,
        special: &'static str,
    ) -> impl Iterator<Item = &'b Furniture> {
        block.deployed.iter().filter(move |piece| {
            let row = self.tables.furniture.get(piece.furniture_id);
            row.is_some_and(|row| row.special_furniture_type == special)
        })
    }

    fn mark(&self, guid: u32, furniture_id: ItemId, pos: Vec3) -> HomeMarkPointFurnitureData {
        let row = self.tables.furniture.get(furniture_id);
        let special = row.and_then(|row| {
            let mut names = SPECIAL_TYPES.iter();
            names.position(|name| *name == row.special_furniture_type)
        });

        HomeMarkPointFurnitureData {
            guid,
            furniture_id: furniture_id.0,
            furniture_type: special.map_or(0, |n| u32::try_from(n).unwrap_or(0)),
            pos: Some(to_vector(pos)),
            ..HomeMarkPointFurnitureData::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use open_shen_proto::game::Vector;
    use open_shen_resources::{HomeBlockCenter, HomeFurnitureRow, HomeNpcRow, Table};
    use open_shen_types::{AvatarId, NpcId};

    use super::*;
    use crate::arrangement::{
        BlockArrangement, Furniture, FurnitureSuite, PlacedField, PlacedNpc, Pose,
    };
    use crate::testing::{
        COMPANION, COMPANION_FURNITURE, EXTERIOR, FIELD, MAIN_HOUSE, ROOM, TABLE, piece,
    };

    const TELEPORT: ItemId = ItemId(373501);
    const PAIMON: ItemId = ItemId(368134);
    const SUITE_FURNITURE: ItemId = ItemId(377101);
    const OFFSET: Vec3 = Vec3::new(0.0, 0.0, 2.0);

    fn tables() -> HomeTables {
        let row = |id: ItemId, special: &str| HomeFurnitureRow {
            id,
            special_furniture_type: special.to_owned(),
            ..HomeFurnitureRow::default()
        };
        let furniture = vec![
            row(TELEPORT, "TeleportPoint"),
            row(PAIMON, "Paimon"),
            row(SUITE_FURNITURE, "FurnitureSuite"),
            row(COMPANION_FURNITURE, "NPC"),
            row(FIELD, "FarmField"),
            row(MAIN_HOUSE, "Apartment"),
            row(TABLE, ""),
        ];
        let npc = HomeNpcRow {
            avatar_id: COMPANION,
            furniture_id: COMPANION_FURNITURE,
            npc_id: NpcId(9047),
            talk_ids: Vec::new(),
        };

        HomeTables {
            furniture: Table::from_rows("furniture", furniture).unwrap(),
            npcs: Table::from_rows("npcs", vec![npc]).unwrap(),
            transfer_offsets: HashMap::from([(TELEPORT, OFFSET)]),
            ..HomeTables::default()
        }
    }

    fn at(id: ItemId, guid: u32, pos: Vec3, rot: Vec3) -> Furniture {
        Furniture {
            pose: Pose { pos, rot },
            ..piece(id, guid)
        }
    }

    fn module(scenes: Vec<SceneArrangement>) -> ModuleState {
        ModuleState {
            module_id: 3,
            exterior: EXTERIOR,
            room_scene: ROOM,
            scenes: scenes
                .into_iter()
                .map(|scene| (scene.scene_id, scene))
                .collect(),
        }
    }

    fn one_scene(notify: &HomeMarkPointNotify) -> &HomeMarkPointSceneData {
        let [scene] = notify.mark_point_data_list.as_slice() else {
            panic!("one scene expected: {notify:?}");
        };
        scene
    }

    fn near(a: Option<&Vector>, b: Vec3) -> bool {
        a.map(from_vector).unwrap().distance(b) < 1e-4
    }

    #[test]
    fn a_scene_lists_companions_fields_suites_then_open_teleports_by_guid_the_house_and_paimon() {
        let open = BlockArrangement {
            block_id: 1,
            unlocked: true,
            deployed: vec![
                piece(PAIMON, 20),
                piece(TELEPORT, 31),
                piece(TELEPORT, 30),
                piece(TABLE, 2),
            ],
            npcs: vec![PlacedNpc {
                avatar_id: COMPANION,
                pose: Pose::default(),
                costume_id: 7,
            }],
            fields: vec![PlacedField {
                guid: 5,
                furniture_id: FIELD,
                ..PlacedField::default()
            }],
            suites: vec![FurnitureSuite {
                suite_id: 1001,
                guid: 6,
                pos: Vec3::new(5.0, 0.0, 5.0),
                ..FurnitureSuite::default()
            }],
            ..BlockArrangement::default()
        };
        let locked = BlockArrangement {
            block_id: 2,
            deployed: vec![piece(TELEPORT, 40), piece(PAIMON, 41)],
            npcs: vec![PlacedNpc {
                avatar_id: AvatarId(10000048),
                ..PlacedNpc::default()
            }],
            ..BlockArrangement::default()
        };
        let scene = SceneArrangement {
            scene_id: EXTERIOR,
            blocks: BTreeMap::from([(1, open), (2, locked)]),
            main_house: Some(piece(MAIN_HOUSE, 8)),
            ..SceneArrangement::default()
        };

        let notify = mark_points(&tables(), SUITE_FURNITURE, &module(vec![scene]), |_| None);

        let list = &one_scene(&notify).furniture_list;
        let ids: Vec<_> = list
            .iter()
            .map(|mark| (mark.guid, mark.furniture_id, mark.furniture_type))
            .collect();
        let expected = [
            (0, COMPANION_FURNITURE.0, 5),
            (5, FIELD.0, 2),
            (6, SUITE_FURNITURE.0, 7),
            (0, 0, 0),
            (30, TELEPORT.0, 3),
            (31, TELEPORT.0, 3),
            (8, MAIN_HOUSE.0, 6),
            (20, PAIMON.0, 8),
            (41, PAIMON.0, 8),
        ];
        assert_eq!(ids, expected);
        let npc = HomeMarkPointNPCData {
            avatar_id: COMPANION.0,
            costume_id: 7,
            ..HomeMarkPointNPCData::default()
        };
        assert_eq!(list[0].extra, Some(Extra::NpcData(npc)));
        let suite = HomeMarkPointSuiteData {
            suite_id: 1001,
            ..HomeMarkPointSuiteData::default()
        };
        assert_eq!(list[2].extra, Some(Extra::SuiteData(suite)));
        assert!(near(list[2].pos.as_ref(), Vec3::new(5.0, 0.0, 5.0)));
        assert_eq!(list[1].extra, None);
    }

    #[test]
    fn deployed_marks_move_by_the_block_centre_and_a_teleport_by_its_turned_offset() {
        let quarter = Vec3::new(0.0, 90.0, 0.0);
        let east = Vec3::new(1.0, 0.0, 0.0);
        let block = BlockArrangement {
            block_id: 1,
            unlocked: true,
            deployed: vec![
                at(TELEPORT, 30, east, quarter),
                at(PAIMON, 20, east, quarter),
            ],
            npcs: vec![PlacedNpc {
                avatar_id: COMPANION,
                pose: Pose {
                    pos: east,
                    rot: quarter,
                },
                costume_id: 0,
            }],
            ..BlockArrangement::default()
        };
        let scene = SceneArrangement {
            scene_id: ROOM,
            blocks: BTreeMap::from([(1, block)]),
            ..SceneArrangement::default()
        };
        let mut tables = tables();
        let centre = HomeBlockCenter {
            pos: Vec3::new(100.0, 0.0, 0.0),
            rot: quarter,
        };
        tables.block_centers = HashMap::from([(ROOM, BTreeMap::from([(1, centre)]))]);

        let notify = mark_points(&tables, SUITE_FURNITURE, &module(vec![scene]), |_| None);

        let list = &one_scene(&notify).furniture_list;
        assert!(near(list[0].pos.as_ref(), east));
        assert!(near(list[1].pos.as_ref(), Vec3::new(102.0, 0.0, -1.0)));
        assert!(near(list[2].pos.as_ref(), Vec3::new(100.0, 0.0, -1.0)));
    }

    #[test]
    fn every_scene_marks_its_teapot_spirit_and_only_the_answered_one_a_safe_point() {
        let scene = |scene_id: SceneId, djinn: f32| SceneArrangement {
            scene_id,
            djinn_pos: Vec3::new(djinn, 0.0, 0.0),
            ..SceneArrangement::default()
        };
        let born = Vec3::new(798.0, 319.0, 108.0);
        let safe_point = |scene_id| (scene_id == EXTERIOR).then_some(born);
        let module = module(vec![scene(ROOM, 2.0), scene(EXTERIOR, 1.0)]);

        let notify = mark_points(&tables(), SUITE_FURNITURE, &module, safe_point);

        let [exterior, room] = notify.mark_point_data_list.as_slice() else {
            panic!("two scenes expected: {notify:?}");
        };
        assert_eq!((exterior.scene_id, exterior.module_id), (EXTERIOR.0, 3));
        assert_eq!((room.scene_id, room.module_id), (ROOM.0, 3));
        assert!(near(exterior.safe_point_pos.as_ref(), born));
        assert_eq!(room.safe_point_pos, None);
        assert!(near(
            exterior.teapot_spirit_pos.as_ref(),
            Vec3::new(1.0, 0.0, 0.0)
        ));
        assert!(near(
            room.teapot_spirit_pos.as_ref(),
            Vec3::new(2.0, 0.0, 0.0)
        ));
    }
}
