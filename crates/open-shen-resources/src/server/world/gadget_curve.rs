use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::excel::gadget::snezhnaya_train::curve_points;
use crate::table::Row;

/// `Server/GadgetCurves.json`: a level curve a script sends a gadget along.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GadgetCurvePathRow {
    pub scene_id: SceneId,
    /// Only its scene's own: other scenes use the same number for another curve.
    pub curve_id: u32,
    #[serde(deserialize_with = "curve_points")]
    pub points: Vec<Vec3>,
    /// Metres a second at each point, empty for a curve that leaves it to the ride.
    #[serde(default)]
    pub speeds: Vec<f32>,
}

impl Row for GadgetCurvePathRow {
    type Key = (SceneId, u32);

    fn key(&self) -> (SceneId, u32) {
        (self.scene_id, self.curve_id)
    }
}
