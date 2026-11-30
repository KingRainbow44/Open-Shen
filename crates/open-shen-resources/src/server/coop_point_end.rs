use std::collections::HashMap;

use open_shen_types::QuestId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::coop::CoopPointRow;

pub(crate) const POINT_END_OVERLAY: &str = "Server/CoopPointEnd.json";

/// The `CoopPointExcelConfigData` server columns 7.2 strips.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CoopPointEndRow {
    id: u32,
    #[serde(default)]
    end_quest_list: Vec<QuestId>,
    /// `[main coop id, ending save point]`.
    end_main_coop: Option<[u32; 2]>,
}

/// Writes each row's ends onto its point where the excel has none; an unknown or repeat fails.
pub(crate) fn apply_point_ends(
    path: &str,
    points: &mut [CoopPointRow],
    rows: Vec<CoopPointEndRow>,
) -> Result<(), PackError> {
    let slots: HashMap<u32, usize> = points
        .iter()
        .enumerate()
        .map(|(slot, point)| (point.id, slot))
        .collect();
    let mut written = vec![false; points.len()];
    for (row, ends) in rows.into_iter().enumerate() {
        let invalid = |message| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        };
        let Some(&slot) = slots.get(&ends.id) else {
            return Err(invalid(format!("point {} has no excel row", ends.id)));
        };
        if std::mem::replace(&mut written[slot], true) {
            return Err(invalid(format!("point {} is given twice", ends.id)));
        }

        let point = &mut points[slot];
        if point.end_quest_list.is_empty() {
            point.end_quest_list = ends.end_quest_list;
        }
        if point.end_main_coop.is_empty()
            && let Some(pair) = ends.end_main_coop
        {
            point.end_main_coop = pair.to_vec();
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(id: u32) -> CoopPointRow {
        CoopPointRow {
            id,
            ..CoopPointRow::default()
        }
    }

    fn rows(json: &str) -> Vec<CoopPointEndRow> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_row_writes_its_ends_onto_its_point_and_a_point_without_one_stays_empty() {
        let mut points = vec![point(10140102), point(10140191), point(10760101)];
        let ends = rows(
            r#"[{"id": 10140102, "endQuestList": [1900201, 1900202]},
                {"id": 10140191, "endMainCoop": [101401, 101]}]"#,
        );

        apply_point_ends(POINT_END_OVERLAY, &mut points, ends).unwrap();

        assert_eq!(
            points[0].end_quest_list,
            [QuestId(1900201), QuestId(1900202)]
        );
        assert!(points[0].end_main_coop.is_empty());
        assert!(points[1].end_quest_list.is_empty());
        assert_eq!(points[1].end_main_coop, [101401, 101]);
        assert!(points[2].end_quest_list.is_empty() && points[2].end_main_coop.is_empty());
    }

    #[test]
    fn a_column_the_excel_row_carries_wins_over_the_overlay() {
        let mut middle = point(10140102);
        middle.end_quest_list = vec![QuestId(1900201)];
        let mut end = point(10140191);
        end.end_main_coop = vec![101401, 5];
        let mut points = vec![middle, end];
        let ends = rows(
            r#"[{"id": 10140102, "endQuestList": [1900299]},
                {"id": 10140191, "endQuestList": [1900298], "endMainCoop": [101401, 101]}]"#,
        );

        apply_point_ends(POINT_END_OVERLAY, &mut points, ends).unwrap();

        assert_eq!(points[0].end_quest_list, [QuestId(1900201)]);
        assert_eq!(points[1].end_quest_list, [QuestId(1900298)]);
        assert_eq!(points[1].end_main_coop, [101401, 5]);
    }

    #[test]
    fn a_point_the_excel_lacks_or_a_repeated_point_fails() {
        let apply = |json: &str| {
            let mut points = vec![point(10140102)];
            apply_point_ends(POINT_END_OVERLAY, &mut points, rows(json))
                .map_err(|error| error.to_string())
        };

        assert_eq!(
            apply(r#"[{"id": 4242, "endQuestList": [1]}]"#),
            Err("Server/CoopPointEnd.json: row 0: point 4242 has no excel row".to_owned())
        );
        assert_eq!(
            apply(r#"[{"id": 10140102}, {"id": 10140102, "endQuestList": [1]}]"#),
            Err("Server/CoopPointEnd.json: row 1: point 10140102 is given twice".to_owned())
        );
    }

    #[test]
    fn an_ending_that_is_not_a_coop_and_save_point_pair_is_refused() {
        let json = r#"[{"id": 10140191, "endMainCoop": [101401]}]"#;

        assert!(serde_json::from_str::<Vec<CoopPointEndRow>>(json).is_err());
    }
}
