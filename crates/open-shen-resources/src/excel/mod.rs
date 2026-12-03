pub(crate) mod ability;
pub(crate) mod ability_prop;
pub(crate) mod abyss_war;
pub(crate) mod achievement;
pub(crate) mod activity;
pub(crate) mod activity_sale;
pub(crate) mod activity_time_group;
pub(crate) mod anecdote;
pub(crate) mod aranara;
pub(crate) mod aster;
pub(crate) mod avatar;
pub(crate) mod avatar_selection;
pub(crate) mod bargain;
pub(crate) mod bartender;
pub(crate) mod beyond;
pub(crate) mod bounce_conjuring;
pub(crate) mod buoyant_combat;
pub(crate) mod char_amusement;
pub(crate) mod chess;
pub(crate) mod combat;
pub(crate) mod coop;
pub(crate) mod craft;
pub(crate) mod crystal_link;
pub(crate) mod daily_task;
pub(crate) mod delivery;
pub(crate) mod dungeon;
pub(crate) mod echo_shell;
pub(crate) mod effigy;
pub(crate) mod electrohercules;
pub(crate) mod exploration;
pub(crate) mod feature_tag;
pub(crate) mod fireworks;
pub(crate) mod fish;
pub(crate) mod fleur_fair;
pub(crate) mod fungus_fighter;
pub(crate) mod gacha;
pub(crate) mod gacha_activity;
pub(crate) mod gadget;
pub(crate) mod gallery;
pub(crate) mod gcg;
pub(crate) mod gear;
pub(crate) mod giving;
pub(crate) mod graven_innocence;
pub(crate) mod group_link;
pub(crate) mod h5_activity;
pub(crate) mod hide_and_seek;
pub(crate) mod holy_soil;
pub(crate) mod home;
pub(crate) mod hunting;
pub(crate) mod inference;
pub(crate) mod irodori;
pub(crate) mod irodori_chess;
pub(crate) mod item;
pub(crate) mod ley_line;
pub(crate) mod mail;
pub(crate) mod matching;
pub(crate) mod miracle_ring;
pub(crate) mod monster;
pub(crate) mod multistage;
pub(crate) mod npc;
pub(crate) mod op_activity;
pub(crate) mod personal_line;
pub(crate) mod photo;
pub(crate) mod player;
pub(crate) mod quest;
pub(crate) mod quest_check;
pub(crate) mod quest_place;
pub(crate) mod quest_type;
pub(crate) mod rand_task;
pub(crate) mod random_quest;
pub(crate) mod ranked_match;
pub(crate) mod region_search;
pub(crate) mod rename;
pub(crate) mod reunion;
pub(crate) mod reward;
pub(crate) mod rogue_diary;
pub(crate) mod roguelike;
pub(crate) mod role_combat;
pub(crate) mod routine;
pub(crate) mod salesman;
pub(crate) mod salvage;
pub(crate) mod scene;
pub(crate) mod scenery;
pub(crate) mod server_message;
pub(crate) mod shop;
pub(crate) mod snezhnaya_train;
pub(crate) mod spice;
pub(crate) mod sumo;
pub(crate) mod talk;
pub(crate) mod tower;
pub(crate) mod treasure_map;
pub(crate) mod trial_avatar_activity;
pub(crate) mod tribal;
pub(crate) mod vintage_market;
pub(crate) mod watcher;
pub(crate) mod watcher_type;
pub(crate) mod weapon;
pub(crate) mod winter_camp;

use open_shen_types::{ItemCount, ItemId};
use serde::{Deserialize, Deserializer};
use tracing::warn;

/// Counts one field's `Unknown` enum values in a row.
pub(crate) type UnknownField<R> = (&'static str, fn(&R) -> usize);

/// One warn! per field that holds `Unknown` values; returns those fields with their counts.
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

/// `{"id": 202, "count": 10}`, `itemId` in binout, `ItemId`/`Count` in 7.2 sign-in days; `{}` pads.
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
        .map(|entry| ItemCount {
            item: entry.id,
            count: entry.count,
        })
        .collect())
}
