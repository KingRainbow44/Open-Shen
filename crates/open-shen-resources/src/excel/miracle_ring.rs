//! The miracle ring's deliverable items and the drop of each tag, official `MiracleRingExcelConfigMgr`.

use serde::{Deserialize, Deserializer};

use open_shen_types::{DropId, ItemId};

use crate::table::Row;

/// Official `data::MiracleTag`, by its 3.4 code; the save keeps the code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum MiracleTag {
    #[default]
    #[serde(rename = "TAG_NONE")]
    None,
    #[serde(rename = "TAG_FIRE")]
    Fire,
    #[serde(rename = "TAG_TEST_ONE")]
    TestOne,
    #[serde(rename = "TAG_TEST_TWO")]
    TestTwo,
    #[serde(rename = "TAG_SCOIN")]
    Scoin,
    #[serde(rename = "TAG_AVATAR_EXP")]
    AvatarExp,
    #[serde(rename = "TAG_WEAPON_EXP")]
    WeaponExp,
    #[serde(rename = "TAG_AVATAR_PROMOTE")]
    AvatarPromote,
    #[serde(rename = "TAG_WEAPON_PROMOTE")]
    WeaponPromote,
    #[serde(rename = "TAG_SKILL_BOOK")]
    SkillBook,
}

impl MiracleTag {
    const BY_CODE: [Self; 10] = [
        Self::None,
        Self::Fire,
        Self::TestOne,
        Self::TestTwo,
        Self::Scoin,
        Self::AvatarExp,
        Self::WeaponExp,
        Self::AvatarPromote,
        Self::WeaponPromote,
        Self::SkillBook,
    ];

    pub const fn code(self) -> u32 {
        self as u32
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::BY_CODE.get(code as usize).copied()
    }
}

/// `MiracleRingExcelConfigData`: what one deliverable item is worth and which drops it feeds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MiracleRingRow {
    pub item_id: ItemId,
    /// `TAG_NONE` padding dropped, as official `rewriteMiracleRingTagConfig`.
    #[serde(rename = "miracleTag", deserialize_with = "real_tags")]
    pub tags: Vec<MiracleTag>,
    #[serde(rename = "miracleValue")]
    pub value: u32,
}

/// `MiracleRingDropExcelConfigData`: a tag's drop, the first `dropId` slot as official reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MiracleRingDropRow {
    #[serde(rename = "miracleTag")]
    pub tag: MiracleTag,
    #[serde(rename = "dropId")]
    pub drop_ids: Vec<DropId>,
}

impl MiracleRingDropRow {
    /// Official `rewriteMiracleRingDropConfig` takes slot 0, a zero included.
    pub fn drop_id(&self) -> Option<DropId> {
        self.drop_ids.first().copied()
    }
}

fn real_tags<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<MiracleTag>, D::Error> {
    let mut tags = Vec::<MiracleTag>::deserialize(deserializer)?;
    tags.retain(|tag| *tag != MiracleTag::None);
    Ok(tags)
}

impl Row for MiracleRingRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.item_id
    }
}

impl Row for MiracleRingDropRow {
    type Key = MiracleTag;
    fn key(&self) -> MiracleTag {
        self.tag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_its_real_tags_and_value() {
        let json = r#"{"itemId": 100001, "miracleTag": ["TAG_AVATAR_EXP", "TAG_SKILL_BOOK",
            "TAG_NONE", "TAG_NONE", "TAG_NONE"], "miracleValue": 1}"#;

        let row: MiracleRingRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.item_id, ItemId(100001));
        assert_eq!(row.tags, [MiracleTag::AvatarExp, MiracleTag::SkillBook]);
        assert_eq!(row.value, 1);
    }

    #[test]
    fn a_drop_row_names_its_first_drop() {
        let json = r#"{"dropId": [21200100, 0, 0], "miracleTag": "TAG_SCOIN"}"#;

        let row: MiracleRingDropRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.tag, MiracleTag::Scoin);
        assert_eq!(row.drop_id(), Some(DropId(21200100)));
    }

    #[test]
    fn tag_codes_follow_the_3_4_enum() {
        assert_eq!(MiracleTag::Scoin.code(), 4);
        assert_eq!(MiracleTag::SkillBook.code(), 9);
        assert_eq!(MiracleTag::from_code(7), Some(MiracleTag::AvatarPromote));
        assert_eq!(MiracleTag::from_code(10), None);
    }
}
