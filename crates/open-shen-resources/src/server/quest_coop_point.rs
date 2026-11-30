use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{MainQuestId, QuestId};
use serde::Deserialize;
use tracing::warn;

use crate::binout::quest::SubQuestRow;
use crate::error::PackError;
use crate::excel::coop::{CoopPointRow, MainCoopRow};
use crate::excel::quest::MainQuestRow;
use crate::table::Table;

pub(crate) const QUEST_COOP_POINT_OVERLAY: &str = "Server/QuestCoopPoint.json";

/// The quest excel's server column `coopPointList`, which 7.2 strips.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct QuestCoopPointRow {
    sub_id: QuestId,
    coop_point_list: Vec<u32>,
}

/// Official `quest_to_coop_point_map`; an unknown point or a repeated quest fails.
pub(crate) fn index_quest_points(
    path: &str,
    points: &Table<CoopPointRow>,
    rows: Vec<QuestCoopPointRow>,
) -> Result<BTreeMap<QuestId, Vec<u32>>, PackError> {
    let mut index = BTreeMap::new();
    for (row, quest) in rows.into_iter().enumerate() {
        let invalid = |message| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        if let Some(&point) = quest
            .coop_point_list
            .iter()
            .find(|&&id| points.get(id).is_none())
        {
            return Err(invalid(format!("point {point} has no excel row")));
        }
        if index.contains_key(&quest.sub_id) {
            return Err(invalid(format!("quest {} is given twice", quest.sub_id)));
        }

        index.insert(quest.sub_id, quest.coop_point_list);
    }

    Ok(index)
}

/// The mains of every coop chapter's quest series, the only ones official gives coop points.
pub(crate) fn hangout_mains(
    mains: &Table<MainQuestRow>,
    coop_mains: &Table<MainCoopRow>,
) -> BTreeSet<MainQuestId> {
    let series: BTreeSet<u32> = coop_mains.iter().map(|row| row.main_quest_series).collect();
    let hangout = |row: &&MainQuestRow| row.series != 0 && series.contains(&row.series);

    mains.iter().filter(hangout).map(|row| row.id).collect()
}

/// Official `checkMainCoopConfig` refuses a hangout with an unmapped step; we drop its rows instead.
pub(crate) fn keep_whole_hangouts(
    index: &mut BTreeMap<QuestId, Vec<u32>>,
    subs: &Table<SubQuestRow>,
    hangouts: &BTreeSet<MainQuestId>,
) {
    let main_of = |quest: QuestId| subs.get(quest).map(|row| row.main);
    let unmapped: BTreeSet<MainQuestId> = subs
        .iter()
        .filter(|row| !index.contains_key(&row.id))
        .map(|row| row.main)
        .collect();
    let dropped: BTreeSet<MainQuestId> = index
        .keys()
        .filter_map(|&quest| main_of(quest))
        .filter(|main| !hangouts.contains(main) || unmapped.contains(main))
        .collect();

    for main in &dropped {
        warn!("{QUEST_COOP_POINT_OVERLAY}: main {main} is no whole hangout, its rows are dropped");
    }
    index.retain(|&quest, _| main_of(quest).is_none_or(|main| !dropped.contains(&main)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points() -> Table<CoopPointRow> {
        let point = |id| CoopPointRow {
            id,
            ..CoopPointRow::default()
        };
        Table::from_rows("coop points", vec![point(10140101), point(10140102)]).unwrap()
    }

    fn index(json: &str) -> Result<BTreeMap<QuestId, Vec<u32>>, String> {
        let rows = serde_json::from_str(json).unwrap();
        index_quest_points(QUEST_COOP_POINT_OVERLAY, &points(), rows)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn each_row_maps_its_quest_to_its_points() {
        let index = index(
            r#"[{"subId": 1900101, "coopPointList": [10140101]},
                {"subId": 1900108, "coopPointList": [10140102, 10140101]}]"#,
        );

        let expected = BTreeMap::from([
            (QuestId(1900101), vec![10140101]),
            (QuestId(1900108), vec![10140102, 10140101]),
        ]);
        assert_eq!(index, Ok(expected));
    }

    #[test]
    fn a_point_the_excel_lacks_or_a_repeated_quest_fails() {
        assert_eq!(
            index(r#"[{"subId": 1900101, "coopPointList": [4242]}]"#),
            Err("Server/QuestCoopPoint.json: row 0: point 4242 has no excel row".to_owned())
        );
        assert_eq!(
            index(
                r#"[{"subId": 1900101, "coopPointList": [10140101]},
                    {"subId": 1900101, "coopPointList": [10140102]}]"#
            ),
            Err("Server/QuestCoopPoint.json: row 1: quest 1900101 is given twice".to_owned())
        );
    }

    #[test]
    fn a_hangout_with_an_unmapped_step_or_any_other_main_loses_its_rows() {
        let sub = |id, main| SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
            ..SubQuestRow::default()
        };
        let rows = vec![
            sub(303501, 3035),
            sub(1900101, 19001),
            sub(1900102, 19001),
            sub(1900201, 19002),
        ];
        let subs = Table::from_rows("subs", rows).unwrap();
        let hangouts = BTreeSet::from([MainQuestId(19001), MainQuestId(19002)]);
        let mut index = BTreeMap::from([
            (QuestId(303501), vec![10140101]),
            (QuestId(1900101), vec![10140101]),
            (QuestId(1900201), vec![10140102]),
            (QuestId(4242), vec![10140101]),
        ]);

        keep_whole_hangouts(&mut index, &subs, &hangouts);

        let kept: Vec<QuestId> = index.into_keys().collect();
        assert_eq!(kept, [QuestId(4242), QuestId(1900201)]);
    }

    #[test]
    fn the_hangouts_are_the_mains_of_a_coop_chapter_s_series() {
        let main = |id, series| MainQuestRow {
            id: MainQuestId(id),
            series,
            ..MainQuestRow::default()
        };
        let mains = vec![
            main(3035, 0),
            main(19001, 1014),
            main(19002, 1014),
            main(19101, 1015),
        ];
        let mains = Table::from_rows("mains", mains).unwrap();
        let coop = |id, main_quest_series| MainCoopRow {
            id,
            main_quest_series,
        };
        let coop_mains = Table::from_rows("coop mains", vec![coop(101401, 1014)]).unwrap();

        let hangouts = hangout_mains(&mains, &coop_mains);

        assert_eq!(
            hangouts,
            BTreeSet::from([MainQuestId(19001), MainQuestId(19002)])
        );
    }
}
