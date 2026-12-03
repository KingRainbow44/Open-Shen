use std::collections::BTreeMap;
use std::io::ErrorKind;

use open_shen_types::SceneId;
use serde::Deserialize;
use serde::de::value::StrDeserializer;
use tracing::warn;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

const REGIONAL_PLAY_OVERLAY: &str = "Server/ConfigRegionalPlay.json";

/// Official `RegionalPlayType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum RegionalPlayType {
    MichiaeMatsuri,
    LightStone,
    DeathZone,
    DirtyWater,
    MoonFatigue,
}

/// Official `RegionalPlayVarType`; scripts and the light stone name a var by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum RegionalPlayVarType {
    MichiaeMatsuriDarkPressure,
    MichiaeMatsuriCrystalEnergy,
    LightStoneEnergy,
    DeathZoneBaseErosion,
    DeathZoneExtraErosion,
    DirtyWaterErosion,
    MoonFatigueValue,
}

impl RegionalPlayVarType {
    pub const ALL: [Self; 7] = [
        Self::MichiaeMatsuriDarkPressure,
        Self::MichiaeMatsuriCrystalEnergy,
        Self::LightStoneEnergy,
        Self::DeathZoneBaseErosion,
        Self::DeathZoneExtraErosion,
        Self::DirtyWaterErosion,
        Self::MoonFatigueValue,
    ];

    pub const fn id(self) -> u32 {
        match self {
            Self::MichiaeMatsuriDarkPressure => 2500,
            Self::MichiaeMatsuriCrystalEnergy => 2501,
            Self::LightStoneEnergy => 2600,
            Self::DeathZoneBaseErosion => 3000,
            Self::DeathZoneExtraErosion => 3001,
            Self::DirtyWaterErosion => 4100,
            Self::MoonFatigueValue => 6700,
        }
    }

    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|var| var.id() == id)
    }

    /// Official `enumStrToVal`, as ability actions and item uses name a var.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = StrDeserializer::<serde::de::value::Error>::new(name);
        Self::deserialize(name).ok()
    }
}

/// Official `ConfigRegionalPlayVarData`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionalPlayVar {
    pub var_type: RegionalPlayVarType,
    #[serde(default)]
    pub init_value: f32,
    #[serde(default)]
    pub is_can_be_reset_after_respawn: bool,
}

/// Official `ConfigRegionalPlayBase` with the subclass fields the server reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionalPlayConfig {
    /// The play's key in the file.
    #[serde(skip)]
    pub name: String,
    pub play_type: RegionalPlayType,
    /// 0 binds no scene.
    #[serde(default)]
    pub bind_scene: SceneId,
    #[serde(default)]
    pub ability_group_name_list: Vec<String>,
    #[serde(default)]
    pub is_team: bool,
    #[serde(default)]
    pub var_list: Vec<RegionalPlayVar>,
    /// Michiae Matsuri's offering, whose level picks the crystal energy limit.
    #[serde(default, rename = "offeringID")]
    pub offering_id: u32,
    #[serde(flatten)]
    pub sgvs: PlaySgvNames,
}

/// The team entity's SGVs a play sets, by subclass; an empty name sets nothing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PlaySgvNames {
    /// Official base `playStatusSGV`: 1 in the region, 0 out; no 3.4 or 7.2 play names one.
    #[serde(default, rename = "playStatusSGV")]
    pub play_status: String,
    #[serde(default, rename = "darkPressureSGV")]
    pub dark_pressure: String,
    #[serde(default, rename = "crystalEnergySGV")]
    pub crystal_energy: String,
    #[serde(default, rename = "crystalLevelSGV")]
    pub crystal_level: String,
    /// The light stone's.
    #[serde(default, rename = "energySGV")]
    pub energy: String,
    #[serde(default, rename = "levelSGV")]
    pub level: String,
}

/// Official `regional_play/ConfigRegionalPlay.json`, read as `Server/ConfigRegionalPlay.json`.
#[derive(Debug, Default)]
pub struct RegionalPlayConfigs(Vec<RegionalPlayConfig>);

impl RegionalPlayConfigs {
    pub fn get(&self, name: &str) -> Option<&RegionalPlayConfig> {
        self.0.iter().find(|play| play.name == name)
    }

    /// Official `findRegionalPlayNameBySceneId`.
    pub fn of_scene(&self, scene: SceneId) -> Option<&RegionalPlayConfig> {
        let bound = |play: &&RegionalPlayConfig| play.bind_scene != SceneId(0);
        self.0
            .iter()
            .filter(bound)
            .find(|play| play.bind_scene == scene)
    }

    /// Official `findRegionalPlayVarJsonConfig`: the play owning the var, and its row.
    pub fn of_var(
        &self,
        var: RegionalPlayVarType,
    ) -> Option<(&RegionalPlayConfig, &RegionalPlayVar)> {
        self.0.iter().find_map(|play| {
            let row = play.var_list.iter().find(|row| row.var_type == var)?;
            Some((play, row))
        })
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Official `rewriteRegionalPlayConfig`: a scene or var type two plays claim fails the load.
    pub fn new(path: &str, plays: BTreeMap<String, RegionalPlayConfig>) -> Result<Self, PackError> {
        let mut checked: Vec<RegionalPlayConfig> = Vec::with_capacity(plays.len());
        for (row, (name, mut play)) in plays.into_iter().enumerate() {
            play.name = name;
            if let Some(message) = claimed_twice(&checked, &play) {
                let path = path.to_owned();
                return Err(PackError::Invalid { path, row, message });
            }
            checked.push(play);
        }

        Ok(Self(checked))
    }
}

fn claimed_twice(checked: &[RegionalPlayConfig], play: &RegionalPlayConfig) -> Option<String> {
    let scene = play.bind_scene;
    let binding = checked
        .iter()
        .find(|held| scene != SceneId(0) && held.bind_scene == scene);
    if let Some(held) = binding {
        let (first, second) = (&held.name, &play.name);
        return Some(format!(
            "scene {} is bound by plays {first} and {second}",
            scene.0
        ));
    }

    for row in &play.var_list {
        let var = row.var_type;
        let owner = checked
            .iter()
            .find(|held| held.var_list.iter().any(|held| held.var_type == var));
        if let Some(held) = owner {
            let (first, second) = (&held.name, &play.name);
            return Some(format!("var type {var:?} is in plays {first} and {second}"));
        }
    }

    None
}

/// The optional overlay; absent, no play is ever created, as official without its config.
pub(crate) fn read_regional_plays(pack: &PackDir) -> Result<RegionalPlayConfigs, PackError> {
    match read_json(pack, REGIONAL_PLAY_OVERLAY) {
        Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {
            warn!("{REGIONAL_PLAY_OVERLAY}: optional config is absent, loading it empty");
            Ok(RegionalPlayConfigs::default())
        }
        read => RegionalPlayConfigs::new(REGIONAL_PLAY_OVERLAY, read?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ConfigRegionalPlay.json";

    /// The live pack's file, official 3.4's three plays.
    const OFFICIAL: &str = r#"{
        "MichiaeMatsuri": {"$type": "ConfigRegionalPlayMichiaeMatsuri",
            "playType": "MichiaeMatsuri", "bindScene": 7, "offeringID": 4,
            "maxDarkPressureValue": 100,
            "abilityGroupNameList": ["DynamicAbility_MichiaeMatsuri_Pressure"], "isTeam": true,
            "darkPressureSGV": "SGV_MichiaeMatsuri_DarkPressure",
            "crystalEnergySGV": "SGV_MichiaeMatsuri_CrystalEnergy",
            "crystalLevelSGV": "SGV_MichiaeMatsuri_CrystalLevel",
            "varList": [{"varType": "MichiaeMatsuriDarkPressure"},
                {"varType": "MichiaeMatsuriCrystalEnergy", "initValue": 300}]},
        "LightStone": {"$type": "ConfigRegionalPlayLightStone", "playType": "LightStone",
            "bindScene": 6, "energySGV": "SGV_Light_Stone_Energy",
            "levelSGV": "SGV_Light_Stone_Level",
            "abilityGroupNameList": ["DynamicAbility_LightStone_TriggerLine"], "isTeam": true,
            "varList": [{"varType": "LightStoneEnergy"}]},
        "DeathZone": {"$type": "ConfigRegionalPlayDeathZone", "playType": "DeathZone",
            "modeType": "REGIONAL_PLAY_MODE_DELAY", "bindScene": 0,
            "bindPolygonType": "DeathZone", "abilityGroupNameList": ["DeathZone_AbilityGroup"],
            "isTeam": true, "varList": [{"varType": "DeathZoneBaseErosion"},
                {"varType": "DeathZoneExtraErosion", "isCanBeResetAfterRespawn": true}]}
    }"#;

    fn plays(json: &str) -> Result<RegionalPlayConfigs, PackError> {
        RegionalPlayConfigs::new(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_var_is_found_by_its_official_name_and_an_unknown_name_is_none() {
        let energy = RegionalPlayVarType::from_name("LightStoneEnergy");
        let crystal = RegionalPlayVarType::from_name("MichiaeMatsuriCrystalEnergy");
        let moon_fatigue = RegionalPlayVarType::from_name("MoonFatigueValue");
        let dirty_water = RegionalPlayVarType::from_name("DirtyWaterErosion");

        assert_eq!(energy, Some(RegionalPlayVarType::LightStoneEnergy));
        assert_eq!(
            crystal,
            Some(RegionalPlayVarType::MichiaeMatsuriCrystalEnergy)
        );
        assert_eq!(moon_fatigue, Some(RegionalPlayVarType::MoonFatigueValue));
        assert_eq!(dirty_water, Some(RegionalPlayVarType::DirtyWaterErosion));
        assert_eq!(RegionalPlayVarType::from_name("Unknown"), None);
        assert_eq!(RegionalPlayVarType::from_name(""), None);
    }

    #[test]
    fn the_official_plays_read_their_sgv_names() {
        let plays = plays(OFFICIAL).unwrap();

        let michiae = &plays.get("MichiaeMatsuri").unwrap().sgvs;
        let light_stone = &plays.get("LightStone").unwrap().sgvs;
        let death_zone = &plays.get("DeathZone").unwrap().sgvs;

        assert_eq!(michiae.dark_pressure, "SGV_MichiaeMatsuri_DarkPressure");
        assert_eq!(michiae.crystal_energy, "SGV_MichiaeMatsuri_CrystalEnergy");
        assert_eq!(michiae.crystal_level, "SGV_MichiaeMatsuri_CrystalLevel");
        assert_eq!(
            (light_stone.energy.as_str(), light_stone.level.as_str()),
            ("SGV_Light_Stone_Energy", "SGV_Light_Stone_Level")
        );
        assert_eq!(death_zone, &PlaySgvNames::default());
    }

    #[test]
    fn the_official_plays_read_their_scene_vars_and_ability_groups() {
        let plays = plays(OFFICIAL).unwrap();

        let michiae = plays.of_scene(SceneId(7)).unwrap();
        assert_eq!(michiae.name, "MichiaeMatsuri");
        assert_eq!(michiae.play_type, RegionalPlayType::MichiaeMatsuri);
        assert_eq!(michiae.offering_id, 4);
        assert_eq!(
            michiae.ability_group_name_list,
            ["DynamicAbility_MichiaeMatsuri_Pressure"]
        );
        assert!(michiae.is_team);
        let crystal = &michiae.var_list[1];
        assert_eq!((crystal.var_type.id(), crystal.init_value), (2501, 300.0));
        assert_eq!(plays.of_scene(SceneId(6)).unwrap().name, "LightStone");
        assert!(plays.of_scene(SceneId(0)).is_none());
    }

    #[test]
    fn a_var_finds_its_play_and_row() {
        let plays = plays(OFFICIAL).unwrap();

        let extra = RegionalPlayVarType::from_id(3001).unwrap();
        let (play, row) = plays.of_var(extra).unwrap();

        assert_eq!(play.name, "DeathZone");
        assert!(row.is_can_be_reset_after_respawn);
        assert_eq!(row.init_value, 0.0);
        assert_eq!(RegionalPlayVarType::from_id(2502), None);
    }

    #[test]
    fn a_var_type_two_plays_list_fails_the_load() {
        let json = r#"{"A": {"playType": "LightStone", "varList": [{"varType": "LightStoneEnergy"}]},
            "B": {"playType": "LightStone", "varList": [{"varType": "LightStoneEnergy"}]}}"#;

        let error = plays(json).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ConfigRegionalPlay.json: row 1: var type LightStoneEnergy is in plays A and B"
        );
    }

    #[test]
    fn a_scene_two_plays_bind_fails_the_load() {
        let json = r#"{"A": {"playType": "LightStone", "bindScene": 6},
            "B": {"playType": "MichiaeMatsuri", "bindScene": 6}}"#;

        let error = plays(json).unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ConfigRegionalPlay.json: row 1: scene 6 is bound by plays A and B"
        );
    }

    #[test]
    fn the_newer_plays_read_their_type_and_var_ids() {
        let json = r#"{
            "DirtyWater": {"$type": "ConfigRegionalPlayDirtyWater", "playType": "DirtyWater",
                "varList": [{"varType": "DirtyWaterErosion"}]},
            "MoonFatigue": {"$type": "ConfigRegionalPlayMoonFatigue", "playType": "MoonFatigue",
                "varList": [{"varType": "MoonFatigueValue"}]}
        }"#;

        let plays = plays(json).unwrap();

        let dirty_water = plays.get("DirtyWater").unwrap();
        let moon_fatigue = plays.get("MoonFatigue").unwrap();
        assert_eq!(dirty_water.play_type, RegionalPlayType::DirtyWater);
        assert_eq!(moon_fatigue.play_type, RegionalPlayType::MoonFatigue);
        assert_eq!(dirty_water.var_list[0].var_type.id(), 4100);
        assert_eq!(moon_fatigue.var_list[0].var_type.id(), 6700);
        assert_eq!(
            RegionalPlayVarType::from_id(6700),
            Some(RegionalPlayVarType::MoonFatigueValue)
        );
        assert!(plays.of_scene(SceneId(0)).is_none());
    }

    #[test]
    fn an_unknown_play_type_is_refused() {
        let json = r#"{"A": {"playType": "Unknown"}}"#;

        let read = serde_json::from_str::<BTreeMap<String, RegionalPlayConfig>>(json);

        assert!(read.is_err());
    }

    #[test]
    fn an_unknown_var_type_is_refused() {
        let json = r#"{"A": {"playType": "LightStone", "varList": [{"varType": "Unknown"}]}}"#;

        let read = serde_json::from_str::<BTreeMap<String, RegionalPlayConfig>>(json);

        assert!(read.is_err());
    }
}
