//! The 7.2 Snezhnaya train tables: the player train and the station trains' tracks.

use std::collections::HashSet;

use open_shen_types::{ConfigId, GadgetId, GroupId, SceneId, Vec3};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use tracing::warn;

use crate::table::{Row, Table};

/// `SnezhnayaTrainOverallExcelConfigData`, one row.
///
/// Only the player train column is read.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SnezhnayaTrainOverallRow {
    #[serde(rename = "BGMHJLBLCMI")]
    pub player_train_gadget_id: GadgetId,
}

impl Row for SnezhnayaTrainOverallRow {
    type Key = GadgetId;

    fn key(&self) -> GadgetId {
        self.player_train_gadget_id
    }
}

/// `SnezhnayaTrainTrackExcelConfigData`: a station train's gadget and the curves it runs.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SnezhnayaTrainTrackRow {
    pub id: u32,
    pub gadget_id: GadgetId,
    pub scene_id: SceneId,
    pub speed: f32,
    /// `SnezhnayaTrackToCurveConfigData` ids, in run order.
    #[serde(rename = "BPGBCFOKNJA")]
    pub curve_ids: Vec<u32>,
}

impl Row for SnezhnayaTrainTrackRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `SnezhnayaTrackToCurveConfigData`: one curve's route ids, `"371200008,371200038"` in 7.2.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SnezhnayaTrackCurveRow {
    pub id: u32,
    #[serde(rename = "FOBELMAOAFE", deserialize_with = "route_ids")]
    pub route_ids: Vec<u32>,
    /// The first route for a train that comes through without a stop, 0 for none.
    #[serde(rename = "HLIFGDIHGPG")]
    pub first_through: u32,
    /// The last route for a train that goes on without a stop, 0 for none.
    #[serde(rename = "BDHCHLGODGH")]
    pub last_through: u32,
}

impl SnezhnayaTrackCurveRow {
    /// The full speed twin of a route at the leg's start or end.
    fn through(&self, route_id: u32) -> Option<u32> {
        let twin = if self.route_ids.first() == Some(&route_id) {
            self.first_through
        } else if self.route_ids.last() == Some(&route_id) {
            self.last_through
        } else {
            0
        };

        (twin != 0).then_some(twin)
    }
}

impl Row for SnezhnayaTrackCurveRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

fn route_ids<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let joined = String::deserialize(deserializer)?;
    joined
        .split(',')
        .filter(|id| !id.trim().is_empty())
        .map(|id| id.trim().parse().map_err(D::Error::custom))
        .collect()
}

/// The 7.2 client's `ConfigCurve` a train state's `route_id` names: its `_groupID` and point `pos`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SnezhnayaTrainPathRow {
    pub id: u32,
    pub scene_id: SceneId,
    #[serde(deserialize_with = "curve_points")]
    pub points: Vec<Vec3>,
}

impl Row for SnezhnayaTrainPathRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `SnezhnayaTrainStationMapConfigData`: a station of the train map and its curves.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SnezhnayaTrainStationRow {
    pub id: u32,
    pub scene_id: SceneId,
    /// The curve a called train waits on beside the line, 0 for none.
    #[serde(rename = "NNCEPHDKLGI")]
    pub siding: u32,
    /// The curves that end at the station, with a stop or at full speed.
    #[serde(rename = "IGOEMLAHOFH")]
    pub arrival_curves: Vec<u32>,
}

impl Row for SnezhnayaTrainStationRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `Server/SnezhnayaTrainRide.json`: where a group's train goes.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnezhnayaTrainRideRow {
    pub group_id: GroupId,
    pub config_id: ConfigId,
    /// `SnezhnayaTrackToCurveConfigData` ids, in run order.
    pub legs: Vec<u32>,
}

impl Row for SnezhnayaTrainRideRow {
    type Key = (GroupId, ConfigId);

    fn key(&self) -> (GroupId, ConfigId) {
        (self.group_id, self.config_id)
    }
}

/// The server global value that shows a figure in the player's train.
///
/// Quests number twelve decorations 1 to 6 and 13 to 18, and none names one in between.
pub fn train_figure_key(figure: u32) -> Option<String> {
    let decoration = match figure {
        1..=6 => figure,
        13..=18 => figure - 6,
        _ => return None,
    };

    Some(format!("SGV_TrainCollection_{decoration:02}"))
}

/// `Vec3` takes any key, so a mistyped one would read as a silent 0.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CurvePoint {
    x: f32,
    y: f32,
    z: f32,
}

pub(crate) fn curve_points<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Vec3>, D::Error> {
    let points = Vec::<CurvePoint>::deserialize(deserializer)?;

    Ok(points
        .into_iter()
        .map(|point| Vec3::new(point.x, point.y, point.z))
        .collect())
}

/// Keeps the first row of a repeated curve id with a warning, so the rest still load.
pub(crate) fn first_paths(
    path: &str,
    rows: Vec<SnezhnayaTrainPathRow>,
) -> Vec<SnezhnayaTrainPathRow> {
    let mut seen = HashSet::new();

    rows.into_iter()
        .enumerate()
        .filter(|(index, row)| {
            let first = seen.insert(row.id);
            if !first {
                warn!("{path}: row {index}: repeated curve {} dropped", row.id);
            }

            first
        })
        .map(|(_, row)| row)
        .collect()
}

/// All optional: a pack before 7.0 has no train, and only some packs carry its paths.
#[derive(Debug, Default)]
pub struct SnezhnayaTrainTables {
    pub overall: Table<SnezhnayaTrainOverallRow>,
    pub tracks: Table<SnezhnayaTrainTrackRow>,
    pub curves: Table<SnezhnayaTrackCurveRow>,
    pub paths: Table<SnezhnayaTrainPathRow>,
    pub rides: Table<SnezhnayaTrainRideRow>,
    pub stations: Table<SnezhnayaTrainStationRow>,
}

impl SnezhnayaTrainTables {
    /// The gadget a player's call brings.
    ///
    /// None without the overall table.
    pub fn player_train(&self) -> Option<GadgetId> {
        self.overall
            .iter()
            .next()
            .map(|row| row.player_train_gadget_id)
    }

    /// The track whose station train is `gadget_id` in `scene`.
    pub fn track_of(&self, scene: SceneId, gadget_id: GadgetId) -> Option<&SnezhnayaTrainTrackRow> {
        self.tracks
            .iter()
            .find(|track| track.scene_id == scene && track.gadget_id == gadget_id)
    }

    /// One route line per curve of the track, in its order.
    ///
    /// None when a curve is missing.
    pub fn route_lines(&self, track: &SnezhnayaTrainTrackRow) -> Option<Vec<Vec<u32>>> {
        self.legs(&track.curve_ids)
    }

    /// Each leg's route ids, in `leg_ids`' order.
    ///
    /// None when a leg is missing.
    pub fn legs(&self, leg_ids: &[u32]) -> Option<Vec<Vec<u32>>> {
        leg_ids
            .iter()
            .map(|&id| self.curves.get(id).map(|curve| curve.route_ids.clone()))
            .collect()
    }

    /// The full speed twin of a route that slows for a station, else the route itself.
    pub fn through(&self, route_id: u32) -> u32 {
        self.curves
            .iter()
            .find_map(|leg| leg.through(route_id))
            .unwrap_or(route_id)
    }

    /// The station a curve ends at or that has it as its siding.
    pub fn station_on(&self, scene: SceneId, curve: u32) -> Option<&SnezhnayaTrainStationRow> {
        let mut stations = self.stations.iter().filter(|row| row.scene_id == scene);

        stations.find(|row| row.arrival_curves.contains(&curve) || row.siding == curve)
    }

    /// The points of the curve `route_id` names in `scene`.
    ///
    /// None when the pack lacks it there.
    pub fn path_in(&self, scene: SceneId, route_id: u32) -> Option<&[Vec3]> {
        let path = self.paths.get(route_id)?;

        (path.scene_id == scene).then_some(path.points.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrainTrackExcelConfigData.json";
    const CURVE_EXCEL: &str = "ExcelBinOutput/SnezhnayaTrackToCurveConfigData.json";

    fn track(id: u32, gadget_id: u32, curve_ids: Vec<u32>) -> SnezhnayaTrainTrackRow {
        SnezhnayaTrainTrackRow {
            id,
            gadget_id: GadgetId(gadget_id),
            scene_id: SceneId(3),
            speed: 16.0,
            curve_ids,
        }
    }

    fn curve(id: u32, route_ids: Vec<u32>) -> SnezhnayaTrackCurveRow {
        SnezhnayaTrackCurveRow { id, route_ids, ..SnezhnayaTrackCurveRow::default() }
    }

    fn tables() -> SnezhnayaTrainTables {
        let tracks = vec![
            track(1, 73094006, vec![2, 1]),
            track(2, 73144074, vec![1, 9]),
        ];
        let curves = vec![curve(1, vec![11, 12]), curve(2, vec![21])];

        SnezhnayaTrainTables {
            tracks: Table::from_rows(TRACK_EXCEL, tracks).unwrap(),
            curves: Table::from_rows(CURVE_EXCEL, curves).unwrap(),
            ..SnezhnayaTrainTables::default()
        }
    }

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let overall = r#"{"BGMHJLBLCMI": 73094085, "LDONOBINDEA": 73144055, "interval": 2}"#;
        let track = r#"{"BPGBCFOKNJA": [6, 7, 4], "MAHAAOCELOE": true, "gadgetId": 73144074,
            "id": 2, "sceneId": 3, "speed": 16.0}"#;
        let curve = r#"{"BDHCHLGODGH": 371200069, "FOBELMAOAFE": "371200008,371200038",
            "HLIFGDIHGPG": 371200068, "id": 1}"#;

        let overall: SnezhnayaTrainOverallRow = serde_json::from_str(overall).unwrap();
        let track: SnezhnayaTrainTrackRow = serde_json::from_str(track).unwrap();
        let curve: SnezhnayaTrackCurveRow = serde_json::from_str(curve).unwrap();

        assert_eq!(overall.player_train_gadget_id, GadgetId(73094085));
        assert_eq!(
            (track.id, track.gadget_id, track.scene_id, track.speed),
            (2, GadgetId(73144074), SceneId(3), 16.0)
        );
        assert_eq!(track.curve_ids, [6, 7, 4]);
        assert_eq!(
            (curve.first_through, curve.last_through),
            (371200068, 371200069)
        );
        assert_eq!((curve.id, curve.route_ids), (1, vec![371200008, 371200038]));
    }

    #[test]
    fn a_train_figure_names_its_decoration_past_the_gap_in_the_numbers() {
        let keys = [1, 6, 7, 12, 14, 18, 19].map(train_figure_key);

        let decoration = |number: &str| Some(format!("SGV_TrainCollection_{number}"));
        assert_eq!(
            keys,
            [
                decoration("01"),
                decoration("06"),
                None,
                None,
                decoration("08"),
                decoration("12"),
                None
            ]
        );
    }

    #[test]
    fn a_ride_row_reads_its_legs_and_refuses_an_unknown_field() {
        let ride = r#"{"groupId": 133712209, "configId": 209001, "legs": [2, 10]}"#;
        let typo = r#"{"groupId": 133712209, "configId": 209001, "legs": [], "speed": 1}"#;

        let row: SnezhnayaTrainRideRow = serde_json::from_str(ride).unwrap();

        assert_eq!(row.key(), (GroupId(133712209), ConfigId(209001)));
        assert_eq!(row.legs, [2, 10]);
        assert!(serde_json::from_str::<SnezhnayaTrainRideRow>(typo).is_err());
    }

    #[test]
    fn a_curve_with_a_bad_route_id_fails_to_read() {
        let curve = r#"{"FOBELMAOAFE": "371200008,x", "id": 1}"#;

        assert!(serde_json::from_str::<SnezhnayaTrackCurveRow>(curve).is_err());
    }

    #[test]
    fn the_player_train_is_the_overall_rows_gadget() {
        let overall = vec![SnezhnayaTrainOverallRow { player_train_gadget_id: GadgetId(73094085) }];
        let tables = SnezhnayaTrainTables {
            overall: Table::from_rows("overall", overall).unwrap(),
            ..SnezhnayaTrainTables::default()
        };

        assert_eq!(tables.player_train(), Some(GadgetId(73094085)));
        assert_eq!(SnezhnayaTrainTables::default().player_train(), None);
    }

    #[test]
    fn a_track_is_found_by_its_gadget_in_its_own_scene_only() {
        let tables = tables();

        let found = tables.track_of(SceneId(3), GadgetId(73144074));
        assert_eq!(found.map(|track| track.id), Some(2));

        assert!(tables.track_of(SceneId(5), GadgetId(73144074)).is_none());
        assert!(tables.track_of(SceneId(3), GadgetId(73094085)).is_none());
    }

    #[test]
    fn a_tracks_route_lines_follow_its_curve_order() {
        let tables = tables();
        let track = tables.tracks.get(1).unwrap();

        assert_eq!(
            tables.route_lines(track),
            Some(vec![vec![21], vec![11, 12]])
        );
    }

    #[test]
    fn only_a_legs_first_and_last_route_have_a_full_speed_twin() {
        let twins = SnezhnayaTrackCurveRow {
            first_through: 91,
            last_through: 93,
            ..curve(1, vec![11, 12, 13])
        };
        let curves = vec![twins, curve(2, vec![21])];
        let tables = SnezhnayaTrainTables {
            curves: Table::from_rows(CURVE_EXCEL, curves).unwrap(),
            ..SnezhnayaTrainTables::default()
        };

        let through = [11, 12, 13, 21, 99].map(|route_id| tables.through(route_id));

        assert_eq!(through, [91, 12, 93, 21, 99]);
    }

    #[test]
    fn a_path_is_found_by_its_route_id_in_its_own_scene_only() {
        let point = |x| Vec3::new(x, 0.0, 0.0);
        let path = SnezhnayaTrainPathRow {
            id: 371200008,
            scene_id: SceneId(3),
            points: vec![point(1.0), point(2.0)],
        };

        let tables = SnezhnayaTrainTables {
            paths: Table::from_rows("paths", vec![path]).unwrap(),
            ..SnezhnayaTrainTables::default()
        };

        let found = tables.path_in(SceneId(3), 371200008);
        assert_eq!(found, Some([point(1.0), point(2.0)].as_slice()));
        assert_eq!(tables.path_in(SceneId(5), 371200008), None);
        assert_eq!(tables.path_in(SceneId(3), 371200038), None);
    }

    #[test]
    fn a_track_naming_a_missing_curve_has_no_route_lines() {
        let tables = tables();
        let track = tables.tracks.get(2).unwrap();

        assert_eq!(tables.route_lines(track), None);
    }
}
