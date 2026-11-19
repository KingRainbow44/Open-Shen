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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "$type")]
pub enum TalentMixin {
    #[serde(rename_all = "camelCase")]
    AddAbility {
        #[serde(default)]
        ability_name: String,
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
    #[serde(other)]
    Other,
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

    /// 7.2's `Valeriy` constellations, cut to two entries, and a mixin the server does not run.
    const VALERIY: &str = r#"{
        "Valeriy_Constellation_3": [
            {"$type": "AddTalentExtraLevel", "extraLevel": 3, "talentIndex": 1,
             "talentType": "AvatarSkill"}
        ],
        "Valeriy_Constellation_1": [
            {"$type": "ModifyAbility", "abilityName": "Valeriy", "paramSpecial": "%1"},
            {"$type": "AddAbility", "abilityName": "Valeriy_Constellation_1"}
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

        assert_eq!(table.len(), 3);
        assert_eq!(table.get("Valeriy_Constellation_3").len(), 1);
    }
}
