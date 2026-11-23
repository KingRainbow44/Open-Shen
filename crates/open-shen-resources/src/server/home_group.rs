use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;

use open_shen_types::{GroupId, ItemId, SceneId};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::error::PackError;
use crate::excel::home::HomeFurnitureRow;
use crate::json::read_json;
use crate::pack::PackDir;
use crate::table::Table;

const GROUP_DIR: &str = "Server/HomeworldGroup";
const GROUP_FURNITURE: &str = "GroupFurnitrue";
const VIRTUAL_FURNITURE: &str = "VirtualFurnitrue";

/// Official `ConfigHomeworldGroup` as its json holds it; `radius` and `height` may be absent.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GroupFile {
    radius: Option<f32>,
    height: Option<f32>,
    /// `{"2001": 420010001}`, home scene to group.
    #[serde(default)]
    scene_group_map: BTreeMap<SceneId, GroupId>,
    #[serde(default)]
    group_units: Vec<GroupUnit>,
}

/// Official `ConfigHomeworldGroupUnit`; only the two ids are read, as official.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupUnit {
    #[serde(rename = "groupConfigID")]
    group_config_id: u32,
    #[serde(rename = "furnitureID")]
    furniture_id: ItemId,
    #[serde(rename = "position")]
    _position: Option<IgnoredAny>,
    #[serde(rename = "rotation")]
    _rotation: Option<IgnoredAny>,
    #[serde(rename = "parentIndex")]
    _parent_index: Option<IgnoredAny>,
}

/// Official `FurnitureGroupJsonConfig` of one group furniture piece.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeGroupConfig {
    /// `None` skips the plane distance check, `height` the height check.
    pub radius: Option<f32>,
    pub height: Option<f32>,
    pub scene_groups: BTreeMap<SceneId, GroupId>,
    /// Unit furniture id to its group config id.
    pub units: BTreeMap<ItemId, u32>,
}

/// Each `GroupFurnitrue` row's `<jsonName>.json`; a missing file leaves that piece without one.
pub(crate) fn read_home_groups(
    pack: &PackDir,
    furniture: &Table<HomeFurnitureRow>,
) -> Result<HashMap<ItemId, HomeGroupConfig>, Vec<PackError>> {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for row in furniture
        .iter()
        .filter(|row| row.special_furniture_type == GROUP_FURNITURE)
    {
        let path = format!("{GROUP_DIR}/{}.json", row.json_name);
        match read_json::<GroupFile>(pack, &path) {
            Ok(file) => files.push((row.id, path, file)),
            Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {}
            Err(error) => errors.push(error),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    home_groups(furniture, files)
}

/// Official `loadHomeFurnitureGroupConfig` and `checkHomeFurnitureGroupConfig`'s own-data rules.
pub(crate) fn home_groups(
    furniture: &Table<HomeFurnitureRow>,
    files: Vec<(ItemId, String, GroupFile)>,
) -> Result<HashMap<ItemId, HomeGroupConfig>, Vec<PackError>> {
    let mut configs = HashMap::new();
    let mut errors = Vec::new();
    let mut piece_of_group: BTreeMap<GroupId, ItemId> = BTreeMap::new();
    for (piece, path, file) in files {
        let invalid = |key: &str, message: String| PackError::Entry {
            path: path.clone(),
            key: key.to_owned(),
            message,
        };

        for (key, size) in [("radius", file.radius), ("height", file.height)] {
            let Some(size) = size.filter(|size| size.is_nan() || *size <= 0.0) else {
                continue;
            };
            errors.push(invalid(key, format!("{size:?} is not above 0")));
        }

        for group in file.scene_group_map.values() {
            if let Some(first) = piece_of_group.insert(*group, piece) {
                errors.push(invalid(
                    "sceneGroupMap",
                    format!("group {group} also belongs to furniture {first}"),
                ));
            }
        }

        let mut units = BTreeMap::new();
        for unit in &file.group_units {
            let row = furniture.get(unit.furniture_id);
            if row.is_none_or(|row| row.special_furniture_type != VIRTUAL_FURNITURE) {
                let message = format!("furniture {} is not a virtual furniture", unit.furniture_id);
                errors.push(invalid("groupUnits", message));
            }
            if units
                .insert(unit.furniture_id, unit.group_config_id)
                .is_some()
            {
                let message = format!("furniture {} is listed twice", unit.furniture_id);
                errors.push(invalid("groupUnits", message));
            }
        }

        let config = HomeGroupConfig {
            radius: file.radius,
            height: file.height,
            scene_groups: file.scene_group_map,
            units,
        };
        configs.insert(piece, config);
    }

    if errors.is_empty() {
        Ok(configs)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: ItemId = ItemId(376101);
    const OTHER_PIECE: ItemId = ItemId(376111);
    const PATH: &str = "Server/HomeworldGroup/HomeworldGroup_0001.json";

    fn row(id: u32, special: &str) -> HomeFurnitureRow {
        HomeFurnitureRow {
            id: ItemId(id),
            special_furniture_type: special.to_owned(),
            ..HomeFurnitureRow::default()
        }
    }

    fn furniture() -> Table<HomeFurnitureRow> {
        let rows = vec![
            row(376101, GROUP_FURNITURE),
            row(376102, VIRTUAL_FURNITURE),
            row(376103, VIRTUAL_FURNITURE),
            row(376111, GROUP_FURNITURE),
            row(370101, ""),
        ];
        Table::from_rows("furniture", rows).unwrap()
    }

    fn file(json: &str) -> GroupFile {
        serde_json::from_str(json).unwrap()
    }

    fn load(files: Vec<(ItemId, &str)>) -> Result<HashMap<ItemId, HomeGroupConfig>, Vec<String>> {
        let files = files
            .into_iter()
            .map(|(piece, json)| (piece, PATH.to_owned(), file(json)))
            .collect();
        home_groups(&furniture(), files)
            .map_err(|errors| errors.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_config_without_radius_or_height_reads_its_groups_and_units() {
        let json = r#"{"sceneGroupMap": {"2001": 420010001},
            "groupUnits": [{"furnitureID": 376102, "groupConfigID": 1001},
                {"furnitureID": 376103, "groupConfigID": 1002}]}"#;

        let configs = load(vec![(PIECE, json)]).unwrap();

        let expected = HomeGroupConfig {
            radius: None,
            height: None,
            scene_groups: BTreeMap::from([(SceneId(2001), GroupId(420010001))]),
            units: BTreeMap::from([(ItemId(376102), 1001), (ItemId(376103), 1002)]),
        };
        assert_eq!(configs.get(&PIECE), Some(&expected));
    }

    #[test]
    fn the_official_shape_with_unit_poses_reads_radius_and_height() {
        let json = r#"{"radius": 12.5, "height": 4, "sceneGroupMap": {"2001": 420010001,
            "2201": 422010001}, "groupUnits": [{"groupConfigID": 1001, "furnitureID": 376102,
            "position": {"x": 1, "y": 0, "z": 2}, "rotation": {"y": 90}, "parentIndex": -1}]}"#;

        let configs = load(vec![(PIECE, json)]).unwrap();

        let config = &configs[&PIECE];
        assert_eq!((config.radius, config.height), (Some(12.5), Some(4.0)));
        assert_eq!(config.scene_groups.len(), 2);
        assert_eq!(config.units, BTreeMap::from([(ItemId(376102), 1001)]));
    }

    #[test]
    fn a_misspelt_key_is_refused() {
        let top = r#"{"sceneGroupMaps": {}}"#;
        let unit = r#"{"groupUnits": [{"furnitureId": 376102, "groupConfigID": 1001}]}"#;

        assert!(serde_json::from_str::<GroupFile>(top).is_err());
        assert!(serde_json::from_str::<GroupFile>(unit).is_err());
    }

    #[test]
    fn a_size_of_zero_or_below_fails_the_load() {
        let errors = load(vec![(PIECE, r#"{"radius": 0, "height": -1}"#)]).unwrap_err();

        assert_eq!(
            errors,
            [
                format!("{PATH}: radius: 0.0 is not above 0"),
                format!("{PATH}: height: -1.0 is not above 0"),
            ]
        );
    }

    #[test]
    fn a_unit_that_is_not_virtual_furniture_or_listed_twice_fails_the_load() {
        let json = r#"{"groupUnits": [{"furnitureID": 370101, "groupConfigID": 1001},
            {"furnitureID": 376102, "groupConfigID": 1002},
            {"furnitureID": 376102, "groupConfigID": 1003}]}"#;

        let errors = load(vec![(PIECE, json)]).unwrap_err();

        assert_eq!(
            errors,
            [
                format!("{PATH}: groupUnits: furniture 370101 is not a virtual furniture"),
                format!("{PATH}: groupUnits: furniture 376102 is listed twice"),
            ]
        );
    }

    #[test]
    fn a_group_two_pieces_name_fails_the_load() {
        let first = r#"{"sceneGroupMap": {"2001": 420010001}}"#;
        let second = r#"{"sceneGroupMap": {"2002": 420010001}}"#;

        let errors = load(vec![(PIECE, first), (OTHER_PIECE, second)]).unwrap_err();

        assert_eq!(
            errors,
            [format!(
                "{PATH}: sceneGroupMap: group 420010001 also belongs to furniture 376101"
            )]
        );
    }
}
