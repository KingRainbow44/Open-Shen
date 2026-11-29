use std::collections::HashMap;

use open_shen_types::{DropId, ItemLimitType};
use serde::Deserialize;

use crate::error::PackError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(transparent)]
pub struct DropSubfieldId(pub u32);

/// Official `DropSubfieldExcelConfig`; `sourceType` is the drop's item limit type, 0 if absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DropSubfieldRow {
    pub id: DropSubfieldId,
    pub max_level: u32,
    pub drop_id: DropId,
    #[serde(default)]
    pub source_type: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum SubfieldEntityType {
    Monster,
    Gadget,
}

/// Official `EntityDropSubfieldExcelConfig`; `entityId` is a gadget or monster id by `entityType`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EntitySubfieldRow {
    pub entity_type: SubfieldEntityType,
    pub entity_id: u32,
    pub max_count: u32,
    pub subfields: Vec<SubfieldEntry>,
}

/// `{"name": "Ore_Dig", "dropSubfieldId": 101}`; the name is the client's `subfieldName`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubfieldEntry {
    pub name: String,
    pub drop_subfield_id: DropSubfieldId,
}

impl EntitySubfieldRow {
    /// The first entry of that name, as official walks the list.
    pub fn subfield(&self, name: &str) -> Option<DropSubfieldId> {
        self.subfields
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.drop_subfield_id)
    }
}

/// `Server/DropSubfield.json` and `Server/EntityDropSubfield.json`; empty when both are absent.
#[derive(Debug, Default)]
pub struct SubfieldDrops {
    bands: HashMap<DropSubfieldId, Vec<DropSubfieldRow>>,
    entities: HashMap<(SubfieldEntityType, u32), EntitySubfieldRow>,
}

impl SubfieldDrops {
    /// Official `rewriteEntityDropSubfieldExcelConfig`: an entity listed twice fails the load.
    pub fn from_rows(
        entity_path: &str,
        drops: Vec<DropSubfieldRow>,
        entities: Vec<EntitySubfieldRow>,
    ) -> Result<Self, PackError> {
        let mut bands: HashMap<DropSubfieldId, Vec<DropSubfieldRow>> = HashMap::new();
        for drop in drops {
            bands.entry(drop.id).or_default().push(drop);
        }
        for rows in bands.values_mut() {
            rows.sort_by_key(|drop| drop.max_level);
        }

        let mut by_entity = HashMap::with_capacity(entities.len());
        for (row, entity) in entities.into_iter().enumerate() {
            let key = (entity.entity_type, entity.entity_id);
            if by_entity.insert(key, entity).is_some() {
                return Err(PackError::DuplicateKey {
                    path: entity_path.to_owned(),
                    row,
                    key: format!("{:?} {}", key.0, key.1),
                });
            }
        }

        Ok(Self {
            bands,
            entities: by_entity,
        })
    }

    pub fn entity(&self, kind: SubfieldEntityType, id: u32) -> Option<&EntitySubfieldRow> {
        self.entities.get(&(kind, id))
    }

    /// Official `findSubfieldDropIdAndItemLimit`: the lowest `maxLevel` band holding `level`.
    pub fn drop_id(&self, id: DropSubfieldId, level: u32) -> Option<(DropId, ItemLimitType)> {
        self.bands
            .get(&id)?
            .iter()
            .find(|drop| level <= drop.max_level)
            .map(|drop| (drop.drop_id, ItemLimitType(drop.source_type)))
    }

    pub fn len(&self) -> usize {
        self.bands.values().map(Vec::len).sum::<usize>() + self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bands.is_empty() && self.entities.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/EntityDropSubfield.json";

    fn drops(json: &str) -> Vec<DropSubfieldRow> {
        serde_json::from_str(json).unwrap()
    }

    fn entities(json: &str) -> Vec<EntitySubfieldRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_subfield_drop_takes_the_lowest_band_at_or_above_the_level() {
        let bands = drops(
            r#"[{"id": 101, "maxLevel": 1000, "dropId": 21000401, "sourceType": 18},
                {"id": 101, "maxLevel": 40, "dropId": 21000400, "sourceType": 25},
                {"id": 104, "maxLevel": 1000, "dropId": 21000700}]"#,
        );
        let subfields = SubfieldDrops::from_rows(PATH, bands, Vec::new()).unwrap();

        let id = DropSubfieldId(101);
        let daily = Some((DropId(21000400), ItemLimitType(25)));
        assert_eq!(subfields.drop_id(id, 1), daily);
        assert_eq!(subfields.drop_id(id, 40), daily);
        let oneoff = Some((DropId(21000401), ItemLimitType(18)));
        assert_eq!(subfields.drop_id(id, 41), oneoff);
        let untyped = Some((DropId(21000700), ItemLimitType::NONE));
        assert_eq!(subfields.drop_id(DropSubfieldId(104), 1), untyped);
        assert_eq!(subfields.drop_id(id, 1001), None);
        assert_eq!(subfields.drop_id(DropSubfieldId(102), 1), None);
        assert_eq!(subfields.len(), 3);
    }

    #[test]
    fn an_entity_row_is_found_by_kind_and_id() {
        let rows = entities(
            r#"[{"entityType": "Gadget", "entityId": 70520001, "maxCount": 1,
                 "subfields": [{"name": "Ore_Dig", "dropSubfieldId": 101},
                               {"name": "Ore_Dig", "dropSubfieldId": 999}]},
                {"entityType": "Monster", "entityId": 70520001, "maxCount": 3,
                 "subfields": [{"name": "MoraDrop", "dropSubfieldId": 140}]}]"#,
        );
        let subfields = SubfieldDrops::from_rows(PATH, Vec::new(), rows).unwrap();

        let ore = subfields
            .entity(SubfieldEntityType::Gadget, 70520001)
            .unwrap();
        assert_eq!(ore.max_count, 1);
        assert_eq!(ore.subfield("Ore_Dig"), Some(DropSubfieldId(101)));
        assert_eq!(ore.subfield("ore_dig"), None);
        let monster = subfields
            .entity(SubfieldEntityType::Monster, 70520001)
            .unwrap();
        assert_eq!(monster.subfield("MoraDrop"), Some(DropSubfieldId(140)));
        assert!(
            subfields
                .entity(SubfieldEntityType::Gadget, 70520002)
                .is_none()
        );
    }

    #[test]
    fn an_entity_listed_twice_fails_the_load() {
        let twice = entities(
            r#"[{"entityType": "Gadget", "entityId": 1, "maxCount": 1, "subfields": []},
                {"entityType": "Gadget", "entityId": 1, "maxCount": 2, "subfields": []}]"#,
        );
        let error = SubfieldDrops::from_rows(PATH, Vec::new(), twice).unwrap_err();
        assert!(
            matches!(&error, PackError::DuplicateKey { path, row: 1, .. } if path == PATH),
            "{error}"
        );
    }
}
