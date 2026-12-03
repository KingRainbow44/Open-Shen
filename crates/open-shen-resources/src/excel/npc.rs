use open_shen_types::NpcId;
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NpcRow {
    pub id: NpcId,
    /// The `NpcFirstMetExcelConfigData` id `MeetNpcReq` records; 0 for none.
    pub first_met_id: u32,
    /// Official `getNpcOccupiedQuest`: a daily NPC a random step holds is occupied anywhere.
    pub is_daily: bool,
}

impl Row for NpcRow {
    type Key = NpcId;
    fn key(&self) -> NpcId {
        self.id
    }
}

/// `{"avatarID": 10000003, "id": 3, "subQuestIdList": [35802, 48606]}`; the server reads the id.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct NpcFirstMetRow {
    pub id: u32,
}

impl Row for NpcFirstMetRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `checkConfig`: an NPC naming a first meeting the table lacks fails the load.
pub(crate) fn check_first_mets(
    path: &str,
    npcs: &[NpcRow],
    first_mets: &Table<NpcFirstMetRow>,
) -> Result<(), PackError> {
    let mut named = npcs.iter().filter(|npc| npc.first_met_id != 0);
    let Some(npc) = named.find(|npc| !first_mets.contains(npc.first_met_id)) else {
        return Ok(());
    };

    Err(PackError::Entry {
        path: path.to_owned(),
        key: npc.id.0.to_string(),
        message: format!("first meeting {} has no row", npc.first_met_id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_npc_row_reads_its_id_and_daily_flag() {
        let rows: Vec<NpcRow> = serde_json::from_str(
            r#"[{"campID": 2001, "id": 1, "jsonName": "StandOnly", "uniqueBodyId": 1},
                {"id": 93, "isDaily": true}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), NpcId(1));
        assert_eq!((rows[0].is_daily, rows[1].is_daily), (false, true));
    }

    #[test]
    fn an_npc_naming_a_first_meeting_needs_its_row() {
        let npcs: Vec<NpcRow> = serde_json::from_str(
            r#"[{"firstMetId": 14, "id": 501}, {"id": 502}, {"firstMetId": 39, "id": 503}]"#,
        )
        .unwrap();
        let rows = |json| Table::from_rows("first mets", serde_json::from_str(json).unwrap());
        let both = rows(r#"[{"avatarID": 10000014, "id": 14}, {"id": 39}]"#).unwrap();
        let one = rows(r#"[{"id": 14, "subQuestIdList": [39602]}]"#).unwrap();

        assert_eq!(npcs[0].first_met_id, 14);
        assert!(check_first_mets("npcs", &npcs, &both).is_ok());
        let error = check_first_mets("npcs", &npcs, &one).unwrap_err();
        assert!(
            matches!(&error, PackError::Entry { key, .. } if key == "503"),
            "{error}"
        );
    }
}
