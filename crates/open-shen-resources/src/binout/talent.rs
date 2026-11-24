use std::collections::BTreeMap;

use open_shen_types::SkillId;
use serde::Deserialize;
use tracing::debug;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::{Depth, PackDir, join};

const TALENT_DIR: &str = "BinOutput/Talent";

/// Every `BinOutput/Talent/**` open config by name; file names are hashed in 7.2, keys are not.
#[derive(Debug, Default)]
pub struct OpenConfigTable(BTreeMap<String, Vec<TalentMixin>>);

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "$type")]
pub enum TalentMixin {
    #[serde(rename_all = "camelCase")]
    AddAbility {
        #[serde(default)]
        ability_name: String,
    },
    /// The talent half of official `getAbilitySpecial`: `(1 + ratios) * (value + deltas)`.
    #[serde(rename_all = "camelCase")]
    ModifyAbility {
        #[serde(default)]
        ability_name: String,
        /// 7.2-only and unnamed; every value is `Hexenzirkel`, and what it gates is unrecovered.
        #[serde(default, rename = "LFHPNLONGMK")]
        condition: Option<String>,
        #[serde(default)]
        param_special: String,
        #[serde(default)]
        param_delta: TalentArg,
        #[serde(default)]
        param_ratio: TalentArg,
    },
    /// Read only by `ByUnlockTalentParam`, which matches both names exactly.
    #[serde(rename_all = "camelCase")]
    UnlockTalentParam {
        #[serde(default)]
        ability_name: String,
        #[serde(default)]
        talent_param: String,
    },
    #[serde(rename_all = "camelCase")]
    AddTalentExtraLevel {
        #[serde(default)]
        talent_type: TalentType,
        #[serde(default)]
        talent_index: u32,
        #[serde(default)]
        extra_level: u32,
    },
    ModifySkillPoint {
        #[serde(default, rename = "skillID")]
        skill_id: SkillId,
        #[serde(default, rename = "pointDelta")]
        point_delta: i32,
    },
    /// Plain floats, not `TalentArg`: official reads no talent param here.
    #[serde(rename = "ModifySkillCD")]
    ModifySkillCd {
        #[serde(default, rename = "skillID")]
        skill_id: SkillId,
        #[serde(default, rename = "cdDelta")]
        cd_delta: f32,
        #[serde(default, rename = "cdRatio")]
        cd_ratio: f32,
    },
    #[serde(other)]
    Other,
}

/// Official `DynamicArgument`: a number, or `"%n"` and `"-%n"` for the talent's `paramList[n - 1]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TalentArg {
    Number(f32),
    Param(String),
}

impl TalentArg {
    /// Official `evaluateParam`: a malformed index, or one past `params`, is 0.
    pub fn resolve(&self, params: &[f32]) -> f32 {
        let text = match self {
            Self::Number(value) => return *value,
            Self::Param(text) => text,
        };
        let (sign, index) = match text.strip_prefix('-') {
            Some(rest) => (-1.0, rest),
            None => (1.0, text.as_str()),
        };
        let Some(Ok(number)) = index.strip_prefix('%').map(str::parse::<usize>) else {
            return 0.0;
        };

        number
            .checked_sub(1)
            .and_then(|index| params.get(index))
            .map_or(0.0, |param| sign * param)
    }
}

impl Default for TalentArg {
    fn default() -> Self {
        Self::Number(0.0)
    }
}

impl From<f32> for TalentArg {
    fn from(value: f32) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for TalentArg {
    fn from(param: &str) -> Self {
        Self::Param(param.to_owned())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum TalentType {
    #[default]
    AvatarSkill,
    #[serde(other)]
    Other,
}

impl OpenConfigTable {
    /// A name in two files keeps the first in path order.
    pub fn from_files(files: Vec<BTreeMap<String, Vec<TalentMixin>>>) -> Self {
        let mut table = BTreeMap::new();
        for file in files {
            for (name, mixins) in file {
                table.entry(name).or_insert(mixins);
            }
        }

        Self(table)
    }

    pub fn get(&self, name: &str) -> &[TalentMixin] {
        self.0.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        if !pack.exists(TALENT_DIR) {
            debug!("{TALENT_DIR}: not in the pack, no open configs");
            return Ok(Self::default());
        }
        let mut names = pack
            .list(TALENT_DIR, ".json", Depth::All)
            .map_err(|error| vec![error])?;
        names.sort();

        let mut files = Vec::new();
        let mut errors = Vec::new();
        for name in names {
            match read_json(pack, &join(TALENT_DIR, &name)) {
                Ok(file) => files.push(file),
                Err(error) => errors.push(error),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Self::from_files(files))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut-down 7.2 entries of three avatars, and a mixin the server does not run.
    const VALERIY: &str = r#"{
        "Valeriy_Constellation_3": [
            {"$type": "AddTalentExtraLevel", "extraLevel": 3, "talentIndex": 1,
             "talentType": "AvatarSkill"}
        ],
        "Valeriy_Constellation_1": [
            {"$type": "UnlockControllerConditions", "conditionName": "Unlock_Strike3"},
            {"$type": "AddAbility", "abilityName": "Valeriy_Constellation_1"}
        ],
        "Bennett_Constellation_1": [
            {"$type": "UnlockTalentParam", "abilityName": "Avatar_Bennett_ElementalBurst_Gadget",
             "talentParam": "Unlock_AttackUp"},
            {"$type": "ModifyAbility", "abilityName": "Avatar_Bennett_ElementalBurst_Gadget",
             "paramDelta": "%1", "paramSpecial": "AttackUpRatio"},
            {"$type": "ModifyAbility", "abilityName": "Barbara_Eff_WetShiled",
             "paramDelta": 5.0, "paramRatio": "-%2", "paramSpecial": "Max"}
        ],
        "Ganyu_Constellation_2": [
            {"$type": "ModifySkillPoint", "pointDelta": 1, "skillID": 10372}
        ]
    }"#;

    fn file(text: &str) -> BTreeMap<String, Vec<TalentMixin>> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn add_ability_and_modify_skill_point_read_their_fields() {
        let table = OpenConfigTable::from_files(vec![file(VALERIY)]);

        let add = TalentMixin::AddAbility {
            ability_name: "Valeriy_Constellation_1".to_owned(),
        };
        assert_eq!(
            table.get("Valeriy_Constellation_1"),
            [TalentMixin::Other, add]
        );
        let point = TalentMixin::ModifySkillPoint {
            skill_id: SkillId(10372),
            point_delta: 1,
        };
        assert_eq!(table.get("Ganyu_Constellation_2"), [point]);
    }

    #[test]
    fn modify_ability_and_unlock_talent_param_read_their_fields() {
        let table = OpenConfigTable::from_files(vec![file(VALERIY)]);

        let gadget = "Avatar_Bennett_ElementalBurst_Gadget";
        let unlock = TalentMixin::UnlockTalentParam {
            ability_name: gadget.to_owned(),
            talent_param: "Unlock_AttackUp".to_owned(),
        };
        let percent = TalentMixin::ModifyAbility {
            ability_name: gadget.to_owned(),
            condition: None,
            param_special: "AttackUpRatio".to_owned(),
            param_delta: "%1".into(),
            param_ratio: TalentArg::default(),
        };
        let number = TalentMixin::ModifyAbility {
            ability_name: "Barbara_Eff_WetShiled".to_owned(),
            condition: None,
            param_special: "Max".to_owned(),
            param_delta: 5.0.into(),
            param_ratio: "-%2".into(),
        };
        assert_eq!(
            table.get("Bennett_Constellation_1"),
            [unlock, percent, number]
        );
    }

    #[test]
    fn modify_skill_cd_reads_its_skill_and_both_changes() {
        let text = r#"{"Kazuha_Constellation_1": [
            {"$type": "ModifySkillCD", "cdRatio": -0.1, "skillID": 10472},
            {"$type": "ModifySkillCD", "cdDelta": -1.0, "skillID": 10322}
        ]}"#;
        let table = OpenConfigTable::from_files(vec![file(text)]);

        let ratio = TalentMixin::ModifySkillCd {
            skill_id: SkillId(10472),
            cd_delta: 0.0,
            cd_ratio: -0.1,
        };
        let delta = TalentMixin::ModifySkillCd {
            skill_id: SkillId(10322),
            cd_delta: -1.0,
            cd_ratio: 0.0,
        };
        assert_eq!(table.get("Kazuha_Constellation_1"), [ratio, delta]);
    }

    #[test]
    fn a_modify_ability_reads_its_unnamed_7_2_condition() {
        let text = r#"{"Albedo_Constellation_1": [
            {"$type": "ModifyAbility", "LFHPNLONGMK": "Hexenzirkel",
             "abilityName": "Avatar_Albedo_HexenzirkelSkill", "paramDelta": "%3",
             "paramSpecial": "Duration"}
        ]}"#;
        let table = OpenConfigTable::from_files(vec![file(text)]);

        let gated = TalentMixin::ModifyAbility {
            ability_name: "Avatar_Albedo_HexenzirkelSkill".to_owned(),
            condition: Some("Hexenzirkel".to_owned()),
            param_special: "Duration".to_owned(),
            param_delta: "%3".into(),
            param_ratio: TalentArg::default(),
        };
        assert_eq!(table.get("Albedo_Constellation_1"), [gated]);
    }

    #[test]
    fn a_talent_arg_resolves_like_official_evaluate_param() {
        let params = [0.25, 1.5];

        let cases = [
            (TalentArg::from(0.5), 0.5),
            ("%1".into(), 0.25),
            ("-%2".into(), -1.5),
            ("%3".into(), 0.0),
            ("%0".into(), 0.0),
            ("%".into(), 0.0),
            ("-".into(), 0.0),
            ("".into(), 0.0),
            ("1".into(), 0.0),
            ("%x".into(), 0.0),
            ("--%1".into(), 0.0),
            (TalentArg::default(), 0.0),
        ];
        for (arg, expected) in cases {
            assert_eq!(arg.resolve(&params), expected, "{arg:?}");
        }
    }

    #[test]
    fn an_extra_level_mixin_reads_its_index_and_levels() {
        let table = OpenConfigTable::from_files(vec![file(VALERIY)]);

        let third = table.get("Valeriy_Constellation_3");
        let expected = TalentMixin::AddTalentExtraLevel {
            talent_type: TalentType::AvatarSkill,
            talent_index: 1,
            extra_level: 3,
        };
        assert_eq!(third, [expected]);
        assert!(table.get("Valeriy_Constellation_9").is_empty());
    }

    #[test]
    fn a_name_in_two_files_keeps_the_first() {
        let later = r#"{"Valeriy_Constellation_3": []}"#;
        let table = OpenConfigTable::from_files(vec![file(VALERIY), file(later)]);

        assert_eq!(table.len(), 4);
        assert_eq!(table.get("Valeriy_Constellation_3").len(), 1);
    }
}
