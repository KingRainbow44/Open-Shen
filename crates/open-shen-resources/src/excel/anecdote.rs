use serde::Deserialize;

use crate::table::Row;

/// `AnecdoteExcelConfigData`: an anecdote the 7.2 client draws once it is sent a state.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnecdoteRow {
    #[serde(alias = "EPKOBMEGGPJ")]
    pub id: u32,
}

impl Row for AnecdoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `AnecdoteAreaExcelConfigData`: an area the anecdote reply can list unlocked.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnecdoteAreaRow {
    pub area_id: u32,
}

impl Row for AnecdoteAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.area_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anecdote_reads_its_scrambled_id() {
        let row = r#"{"ALMEKBFJDIM": [510000101], "EPKOBMEGGPJ": 100001,
            "GFNPFMJFEGA": [9801, 1605], "KGJDBEKMDEE": 1, "PGAPDBFFKAA": 9801}"#;

        let row: AnecdoteRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.key(), 100001);
    }

    #[test]
    fn an_anecdote_area_reads_its_area_id() {
        let row = r#"{"areaId": 2, "areaNameTextMapHash": 3422404573}"#;

        let row: AnecdoteAreaRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.key(), 2);
    }
}
