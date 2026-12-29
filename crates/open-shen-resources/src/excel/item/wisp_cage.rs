//! The Crystalfly Trap: what ore runs it, for how long and what it holds then.

use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;

use open_shen_types::{ItemCount, ItemId};

use super::ConstValues;

/// `WispCageExcelConfigData`: the energy one ore gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WispCageRow {
    item_id: ItemId,
    #[serde(rename = "FFLNAHBHCJO", alias = "LJAPDBFJLLI")]
    energy: u32,
}

/// `WispCageDropExcelConfigData`, whose drop row itself no client has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct WispCageDropRow {
    reward_preview_id: u32,
}

/// `RewardPreviewExcelConfigData`, read for the trap alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RewardPreviewRow {
    id: u32,
    preview_items: Vec<PreviewItem>,
}

/// `"15"`, or `"1~3"` for a rolled count. Padding slots are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct PreviewItem {
    id: ItemId,
    count: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WispCageRules {
    pub energy_by_ore: HashMap<ItemId, u32>,
    pub needed_energy: u32,
    pub collect_time: Duration,
    pub rewards: Vec<ItemCount>,
}

impl WispCageRules {
    /// `None` on a pack that lacks any part of it.
    pub(crate) fn from_rows(
        values: &ConstValues,
        ores: Vec<WispCageRow>,
        drops: &[WispCageDropRow],
        previews: &[RewardPreviewRow],
    ) -> Option<Self> {
        let preview = drops.first()?.reward_preview_id;
        let preview = previews.iter().find(|row| row.id == preview)?;
        let rewards: Vec<ItemCount> = preview
            .preview_items
            .iter()
            .filter_map(|item| {
                let count = item.count.parse().ok()?;
                Some(ItemCount { item: item.id, count })
            })
            .collect();
        if ores.is_empty() || rewards.is_empty() {
            return None;
        }

        let collect_time = values.u32("CONST_VALUE_WISP_CAGE_COLLECT_TIME")?;

        Some(Self {
            energy_by_ore: ores
                .into_iter()
                .map(|row| (row.item_id, row.energy))
                .collect(),
            needed_energy: values.u32("CONST_VALUE_WISP_CAGE_STANDARD_DELIVER_VALUE")?,
            collect_time: Duration::from_secs(collect_time.into()),
            rewards,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::item::ConstValueRow;

    fn rows<T: serde::de::DeserializeOwned>(json: &str) -> Vec<T> {
        serde_json::from_str(json).unwrap()
    }

    fn consts() -> ConstValues {
        let row = |name: &str, value: &str| ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        };
        let rows = vec![
            row("CONST_VALUE_WISP_CAGE_STANDARD_DELIVER_VALUE", "300"),
            row("CONST_VALUE_WISP_CAGE_COLLECT_TIME", "604800"),
        ];

        ConstValues::from_rows("consts", rows).unwrap()
    }

    #[test]
    fn the_trap_reads_its_ores_time_and_the_fixed_counts_of_its_preview() {
        let ores = r#"[{"FFLNAHBHCJO": 10, "itemId": 101001},
            {"LJAPDBFJLLI": 20, "itemId": 101002}]"#;
        let drops = rows(r#"[{"dropId": 21210000, "rewardPreviewId": 33441}]"#);
        let previews = rows(
            r#"[{"id": 1021, "previewItems": [{"count": "625", "id": 202}]},
                {"id": 33441, "previewItems": [{"count": "15", "id": 100085}, {},
                    {"count": "1~3", "id": 202}]}]"#,
        );

        let rules = WispCageRules::from_rows(&consts(), rows(ores), &drops, &previews).unwrap();

        let energy = HashMap::from([(ItemId(101001), 10), (ItemId(101002), 20)]);
        assert_eq!(rules.energy_by_ore, energy);
        assert_eq!(rules.needed_energy, 300);
        assert_eq!(rules.collect_time, Duration::from_secs(604_800));
        assert_eq!(
            rules.rewards,
            [ItemCount { item: ItemId(100085), count: 15 }]
        );
    }

    #[test]
    fn a_pack_without_the_trap_has_no_rules() {
        let rules = WispCageRules::from_rows(&consts(), Vec::new(), &[], &[]);
        assert_eq!(rules, None);
    }
}
