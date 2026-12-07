use open_shen_types::{AvatarId, ItemId, QuestId};
use serde::Deserialize;

use crate::table::Row;

/// `AvatarRenameExcelConfigData`: the fields the quest and item rename checks read.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AvatarRenameRow {
    /// Agent reading: holds 1, 3, 4, and `MiscRenameExcelConfigData` keeps its id 2 here too.
    #[serde(rename = "JLOMDPAMHIB")]
    pub id: u32,
    #[serde(rename = "relatedAvatarID")]
    pub related_avatar_id: AvatarId,
    /// 0 on the rows no quest renames.
    #[serde(rename = "renameQuestID")]
    pub rename_quest_id: QuestId,
    #[serde(rename = "renameItemID")]
    pub rename_item_id: ItemId,
    /// The quest that must be finished before the item renames.
    #[serde(rename = "renamePreQuestID")]
    pub rename_pre_quest_id: QuestId,
    /// The server-only mail columns, under the 3.4 names the pack seeds.
    ///
    /// 0 when unseeded.
    #[serde(rename = "auditFailMailId")]
    pub audit_fail_mail_id: u32,
    #[serde(rename = "resetMailId")]
    pub reset_mail_id: u32,
    #[serde(rename = "ipResetMailId")]
    pub ip_reset_mail_id: u32,
}

impl Row for AvatarRenameRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `AvatarInappropriateNameExcelConfigData`: names refused for the listed renames.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AvatarInappropriateNameRow {
    pub id: u32,
    /// Agent reading: 3.4 keyed the list by avatar.
    ///
    /// 7.2 lists the rename ids 1, 3, 4.
    #[serde(rename = "KELOEBMDMIL")]
    pub rename_ids: Vec<u32>,
    /// One spelling per client language.
    #[serde(rename = "JLDGDNFODEF")]
    pub names: Vec<String>,
}

impl Row for AvatarInappropriateNameRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_row_reads_its_scrambled_id_avatar_quests_and_item() {
        let json = r#"{"AABBBNMLENK": [1, 2], "JLOMDPAMHIB": 1, "relatedAvatarID": 10000075,
            "renameItemID": 1301, "renamePreQuestID": 303205, "renameQuestID": 303202}"#;

        let row: AvatarRenameRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1);
        assert_eq!(row.related_avatar_id, AvatarId(10000075));
        assert_eq!(row.rename_quest_id, QuestId(303202));
        assert_eq!(row.rename_item_id, ItemId(1301));
        assert_eq!(row.rename_pre_quest_id, QuestId(303205));
    }

    #[test]
    fn a_rename_row_without_a_quest_reads_quest_0() {
        let json = r#"{"JLOMDPAMHIB": 3, "relatedAvatarID": 10000117}"#;

        let row: AvatarRenameRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.rename_quest_id, QuestId(0));
        assert_eq!(row.audit_fail_mail_id, 0);
    }

    #[test]
    fn a_seeded_rename_row_reads_its_three_mails() {
        let json = r#"{"JLOMDPAMHIB": 1, "auditFailMailId": 90, "ipResetMailId": 99,
            "relatedAvatarID": 10000075, "resetMailId": 89}"#;

        let row: AvatarRenameRow = serde_json::from_str(json).unwrap();

        let mails = (
            row.audit_fail_mail_id,
            row.reset_mail_id,
            row.ip_reset_mail_id,
        );
        assert_eq!(mails, (90, 89, 99));
    }

    #[test]
    fn an_inappropriate_name_row_reads_its_renames_and_names() {
        let json = r#"{"JLDGDNFODEF": ["Jester", "丑角"], "KELOEBMDMIL": [1, 3, 4], "id": 1}"#;

        let row: AvatarInappropriateNameRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1);
        assert_eq!(row.rename_ids, [1, 3, 4]);
        assert_eq!(row.names, ["Jester", "丑角"]);
    }
}
