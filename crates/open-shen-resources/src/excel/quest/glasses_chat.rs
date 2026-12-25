//! Tables of the chat on the glasses' page: a topic's messages and the answers between them.

use serde::Deserialize;

use crate::table::{Row, Table};

/// `TpsGlassesChatMessageExcelConfigData`: the message a topic shows at one of its steps.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct GlassesMessageRow {
    #[serde(alias = "HIHJJIJICEB")]
    pub id: u32,
    #[serde(alias = "LIMPCKBFAHI")]
    pub topic: u32,
    #[serde(alias = "DCOEBJBKIJE")]
    pub step: u32,
}

/// `TpsGlassesChatOptionExcelConfigData`: an answer the player may give.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct GlassesOptionRow {
    #[serde(alias = "CLFOPANLKEA")]
    pub id: u32,
    #[serde(alias = "LIMPCKBFAHI")]
    pub topic: u32,
    /// The topic's step that asks for it, which has no message.
    #[serde(alias = "KDCLMOFEAON")]
    pub step: u32,
}

/// Empty in a pack older than Snezhnaya.
#[derive(Debug, Default)]
pub struct GlassesChatTables {
    pub messages: Table<GlassesMessageRow>,
    pub options: Table<GlassesOptionRow>,
}

impl GlassesChatTables {
    /// The step of a topic's last message, `None` for a topic without any.
    pub fn last_step(&self, topic: u32) -> Option<u32> {
        let messages = self.messages.iter().filter(|row| row.topic == topic);
        messages.map(|row| row.step).max()
    }
}

impl Row for GlassesMessageRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for GlassesOptionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_ends_at_its_last_message() {
        let messages = r#"[{"DCOEBJBKIJE": 1, "HIHJJIJICEB": 5001, "KCGCGDJOOFG": 2, "LIMPCKBFAHI": 5},
            {"DCOEBJBKIJE": 8, "HIHJJIJICEB": 5008, "IBCCGOMHMGO": 5002, "LIMPCKBFAHI": 5},
            {"DCOEBJBKIJE": 1, "HIHJJIJICEB": 7001, "LIMPCKBFAHI": 7}]"#;
        let option =
            r#"{"CLFOPANLKEA": 5002, "KCGCGDJOOFG": 3, "KDCLMOFEAON": 2, "LIMPCKBFAHI": 5}"#;
        let messages: Vec<GlassesMessageRow> = serde_json::from_str(messages).unwrap();
        let option: GlassesOptionRow = serde_json::from_str(option).unwrap();
        let chat = GlassesChatTables {
            messages: Table::from_rows("messages", messages).unwrap(),
            ..GlassesChatTables::default()
        };

        assert_eq!(
            [5, 7, 1].map(|topic| chat.last_step(topic)),
            [Some(8), Some(1), None]
        );
        assert_eq!((option.id, option.topic, option.step), (5002, 5, 2));
    }
}
