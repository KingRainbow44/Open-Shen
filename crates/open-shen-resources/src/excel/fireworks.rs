use open_shen_types::ItemId;
use serde::Deserialize;

/// `FireworksReformParamType`, numbered as the client's enum of the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum FireworksReformParam {
    #[default]
    #[serde(rename = "FIREWORKS_REFORM_PARAM_NONE")]
    None,
    #[serde(rename = "FIREWORKS_REFORM_PARAM_COLOR")]
    Color,
    #[serde(rename = "FIREWORKS_REFORM_PARAM_HEIGHT")]
    Height,
    #[serde(rename = "FIREWORKS_REFORM_PARAM_SIZE")]
    Size,
    #[serde(rename = "FIREWORKS_REFORM_PARAM_DENSITY")]
    Density,
    #[serde(rename = "FIREWORKS_REFORM_PARAM_ROTATION")]
    Rotation,
    #[serde(other)]
    Other,
}

/// `FireworksLaunchParamType`; the dump spells the interval kinds `INTEVAL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum FireworksLaunchParam {
    #[default]
    #[serde(rename = "FIREWORKS_LAUNCH_PARAM_NONE")]
    None,
    #[serde(rename = "FIREWORKS_LAUNCH_PARAM_REPEAT")]
    Repeat,
    #[serde(rename = "FIREWORKS_LAUNCH_PARAM_INTEVAL")]
    Interval,
    #[serde(rename = "FIREWORKS_LAUNCH_PARAM_DELAY")]
    Delay,
    #[serde(rename = "FIREWORKS_LAUNCH_PARAM_ROUND_INTEVAL")]
    RoundInterval,
    #[serde(other)]
    Other,
}

/// One `reformParamList` entry: a free value in `valueRange`, else pinned to `standardValue`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FireworksReformRow {
    #[serde(rename = "type")]
    pub kind: FireworksReformParam,
    pub is_can_reform: bool,
    /// Min and max; absent on a param that cannot be reformed.
    pub value_range: Vec<i32>,
    pub standard_value: i32,
}

/// `FireworksExcelConfigData`: the params a fireworks material may be reformed in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FireworksRow {
    #[serde(rename = "materialID")]
    pub material: ItemId,
    pub reform_param_list: Vec<FireworksReformRow>,
}

impl FireworksRow {
    /// Official `removeEmptyElement`: a `None` entry is no param.
    pub fn params(&self) -> impl Iterator<Item = &FireworksReformRow> {
        let params = self.reform_param_list.iter();
        params.filter(|param| param.kind != FireworksReformParam::None)
    }
}

/// `FireworksLaunchExcelConfigData`: one launch param and its `adjustRange`, min and max.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FireworksLaunchRow {
    pub launch_param_type: FireworksLaunchParam,
    pub adjust_range: Vec<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fireworks_row_reads_its_free_and_pinned_params() {
        let json = r#"{"materialID": 223001, "fireworksType": "SphericalFireworks",
            "reformParamList": [
                {"isCanReform": true, "standardValue": 230,
                 "type": "FIREWORKS_REFORM_PARAM_COLOR", "valueRange": [50, 410]},
                {"standardValue": 360, "type": "FIREWORKS_REFORM_PARAM_ROTATION"},
                {}]}"#;

        let row: FireworksRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.material, ItemId(223001));
        let params: Vec<_> = row.params().collect();
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].kind, FireworksReformParam::Color);
        assert_eq!(params[0].value_range, [50, 410]);
        assert!(params[0].is_can_reform && !params[1].is_can_reform);
        assert_eq!(params[1].standard_value, 360);
    }

    #[test]
    fn a_launch_row_reads_the_dumps_interval_spelling() {
        let json = r#"{"adjustRange": [20, 50], "adjustStep": 5, "defaultValue": 30,
            "launchParamType": "FIREWORKS_LAUNCH_PARAM_INTEVAL"}"#;

        let row: FireworksLaunchRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.launch_param_type, FireworksLaunchParam::Interval);
        assert_eq!(row.adjust_range, [20, 50]);
    }
}
