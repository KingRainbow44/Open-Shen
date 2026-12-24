pub(crate) mod ability;
pub(crate) mod achievement;
pub(crate) mod activity;
pub(crate) mod avatar;
pub(crate) mod char_master;
pub(crate) mod craft;
pub(crate) mod dungeon;
pub(crate) mod exploration;
pub(crate) mod fireworks;
pub(crate) mod gacha;
pub(crate) mod gadget;
pub(crate) mod gcg;
pub(crate) mod home;
pub(crate) mod item;
pub(crate) mod mail;
pub(crate) mod monster;
pub(crate) mod npc;
pub(crate) mod player;
pub(crate) mod quest;
pub(crate) mod quest_type;
pub(crate) mod reward;
pub(crate) mod role_combat;
pub(crate) mod scene;
pub(crate) mod server_message;
pub(crate) mod shop;
pub(crate) mod tower;
pub(crate) mod watcher;
pub(crate) mod widget_seeker;

use open_shen_types::{ItemCount, ItemId};
use serde::{Deserialize, Deserializer};
use tracing::warn;

/// Counts one field's `Unknown` enum values in a row.
pub(crate) type UnknownField<R> = (&'static str, fn(&R) -> usize);

/// One warn! per field that holds `Unknown` values.
///
/// Returns those fields with their counts.
pub(crate) fn warn_unknown<R>(
    path: &str,
    rows: &[R],
    fields: &[UnknownField<R>],
) -> Vec<(&'static str, usize)> {
    let mut counts = Vec::new();
    for &(field, count) in fields {
        let unknown: usize = rows.iter().map(count).sum();
        if unknown > 0 {
            warn!("{path}: {field}: {unknown} unknown values");
            counts.push((field, unknown));
        }
    }

    counts
}

/// `{"id": 202, "count": 10}`, `itemId` in binout, `ItemId`/`Count` in 7.2 sign-in days. `{}` pads.
#[derive(Default, Deserialize)]
#[serde(default)]
struct IdCount {
    #[serde(alias = "itemId", alias = "ItemId")]
    id: ItemId,
    #[serde(alias = "Count")]
    count: u32,
}

/// An `[{id, count}]` column with its `{}` padding dropped.
pub(crate) fn item_counts<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ItemCount>, D::Error> {
    let entries = Vec::<IdCount>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.id.0 != 0)
        .map(|entry| ItemCount { item: entry.id, count: entry.count })
        .collect())
}
