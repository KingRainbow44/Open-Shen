use serde::Deserialize;

use crate::table::Row;

/// `AranaraCollectionExcelConfigData`.
///
/// `type` is named by the name map, `PHHOGPAAAPH` in the dump.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AranaraCollectionRow {
    pub id: u32,
    #[serde(rename = "type", alias = "PHHOGPAAAPH")]
    pub kind: AranaraCollectionType,
}

impl Row for AranaraCollectionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum AranaraCollectionType {
    #[default]
    #[serde(rename = "ARANARA_COLLECTION_TYPE_NONE")]
    None,
    #[serde(rename = "ARANARA_COLLECTION_TYPE_CATALOG_V1")]
    CatalogV1,
    #[serde(other)]
    Unknown,
}

impl AranaraCollectionType {
    /// The 3.4 value the client's messages carry.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::None => Some(0),
            Self::CatalogV1 => Some(1),
            Self::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_obfuscated_type_field_reads_as_the_collection_type() {
        let named: AranaraCollectionRow =
            serde_json::from_str(r#"{"id": 1, "type": "ARANARA_COLLECTION_TYPE_CATALOG_V1"}"#)
                .unwrap();
        let scrambled: AranaraCollectionRow = serde_json::from_str(
            r#"{"id": 15, "PHHOGPAAAPH": "ARANARA_COLLECTION_TYPE_CATALOG_V1"}"#,
        )
        .unwrap();

        assert_eq!((named.key(), named.kind.code()), (1, Some(1)));
        assert_eq!(scrambled.kind, AranaraCollectionType::CatalogV1);
    }
}
