use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_types::{DropId, MonsterId};
use serde::Deserialize;

use crate::error::PackError;

/// Official `NewActivityDropType` with its parsed `dropParam`; ordered as official sorts a row.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActivityDropSubject {
    MonsterId(MonsterId),
    DropTag(String),
    MonsterTag(String),
    Gather(u32),
    SubfieldDrop(u32),
    ClimateArea(u32),
}

/// One official `NewActivityDropExcelConfig` row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityDropRow {
    pub activity_id: u32,
    pub conds: Vec<u32>,
    pub subjects: Vec<ActivityDropSubject>,
    pub min_level: u32,
    pub drop_id: DropId,
}

/// Official `ActivityDropIndexNode`'s cond set and level drop.
#[derive(Debug, PartialEq)]
struct DropNode {
    conds: Vec<u32>,
    min_level: u32,
    drop_id: DropId,
}

/// Official `NewActivityDropExcelConfig` by activity; empty without `Server/NewActivityDrop.json`.
#[derive(Debug, Default, PartialEq)]
pub struct ActivityDrops(HashMap<u32, BTreeMap<BTreeSet<ActivityDropSubject>, DropNode>>);

impl ActivityDrops {
    /// Official `rewriteNewActivityDropExcelConfig`: a later row on the same subjects replaces one.
    pub fn from_rows(rows: Vec<ActivityDropRow>) -> Self {
        let mut drops = Self::default();
        for row in rows {
            let subjects: BTreeSet<_> = row.subjects.into_iter().collect();
            if subjects.is_empty() {
                continue;
            }

            let node = DropNode {
                conds: row.conds,
                min_level: row.min_level,
                drop_id: row.drop_id,
            };
            let activity = drops.0.entry(row.activity_id).or_default();
            activity.insert(subjects, node);
        }

        drops
    }

    /// Official `findActivityDrop`: rows whose subjects the creature all has, by drop id.
    pub fn find(
        &self,
        activity: u32,
        subjects: &[ActivityDropSubject],
        level: u32,
        is_met: impl Fn(u32) -> bool,
    ) -> BTreeSet<DropId> {
        let Some(nodes) = self.0.get(&activity) else {
            return BTreeSet::new();
        };

        let mut drops = BTreeSet::new();
        for (needed, node) in nodes {
            let held = needed.iter().all(|subject| subjects.contains(subject));
            let met = node.conds.is_empty() || node.conds.iter().any(|&cond| is_met(cond));
            if held && met && node.min_level <= level && node.drop_id.0 != 0 {
                drops.insert(node.drop_id);
            }
        }

        drops
    }
}

/// `{"activityId": 3001, "condId": [], "activityDropSubject": [...], "minLevel": 1, "dropId": 1}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityDropJson {
    activity_id: u32,
    #[serde(default)]
    cond_id: Vec<u32>,
    activity_drop_subject: Vec<ActivityDropSubjectJson>,
    #[serde(default)]
    min_level: u32,
    drop_id: DropId,
}

/// `{"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityDropSubjectJson {
    subject_type: ActivityDropType,
    #[serde(default)]
    drop_param: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
enum ActivityDropType {
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_NONE")]
    None,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_MONSTER_ID")]
    MonsterId,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_DROP_TAG")]
    DropTag,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_MONSTER_TAG")]
    MonsterTag,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_GATHER")]
    Gather,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_SUB_FIELD_DROP")]
    SubfieldDrop,
    #[serde(rename = "NEW_ACTIVITY_DROP_TYPE_CLIMATE_AREA_ID")]
    ClimateArea,
}

/// Official `NONE` subjects are skipped; a numeric type with a non-numeric param fails the load.
pub(crate) fn activity_drops(
    path: &str,
    rows: Vec<ActivityDropJson>,
) -> Result<ActivityDrops, PackError> {
    let mut parsed = Vec::with_capacity(rows.len());
    for (index, row) in rows.into_iter().enumerate() {
        let mut subjects = Vec::new();
        for json in &row.activity_drop_subject {
            let number = || {
                json.drop_param.parse().map_err(|_| PackError::Invalid {
                    path: path.to_owned(),
                    row: index,
                    message: format!("subject param {} is not a number", json.drop_param),
                })
            };
            let tag = || json.drop_param.clone();
            let subject = match json.subject_type {
                ActivityDropType::None => continue,
                ActivityDropType::MonsterId => ActivityDropSubject::MonsterId(MonsterId(number()?)),
                ActivityDropType::DropTag => ActivityDropSubject::DropTag(tag()),
                ActivityDropType::MonsterTag => ActivityDropSubject::MonsterTag(tag()),
                ActivityDropType::Gather => ActivityDropSubject::Gather(number()?),
                ActivityDropType::SubfieldDrop => ActivityDropSubject::SubfieldDrop(number()?),
                ActivityDropType::ClimateArea => ActivityDropSubject::ClimateArea(number()?),
            };
            subjects.push(subject);
        }

        parsed.push(ActivityDropRow {
            activity_id: row.activity_id,
            conds: row.cond_id,
            subjects,
            min_level: row.min_level,
            drop_id: row.drop_id,
        });
    }

    Ok(ActivityDrops::from_rows(parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/NewActivityDrop.json";
    const LANTERN: u32 = 2002;
    const DRAGONSPINE: u32 = 3001;

    fn load(json: &str) -> Result<ActivityDrops, PackError> {
        activity_drops(PATH, serde_json::from_str(json).unwrap())
    }

    fn hilichurl(climate_area: u32) -> Vec<ActivityDropSubject> {
        vec![
            ActivityDropSubject::MonsterId(MonsterId(21_010_101)),
            ActivityDropSubject::DropTag("丘丘人".into()),
            ActivityDropSubject::ClimateArea(climate_area),
        ]
    }

    fn drops(ids: &[u32]) -> BTreeSet<DropId> {
        ids.iter().copied().map(DropId).collect()
    }

    #[test]
    fn a_row_drops_when_the_creature_has_all_its_subjects() {
        let drops_of = load(
            r#"[{"activityId": 3001, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_CLIMATE_AREA_ID", "dropParam": "1"},
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}],
                 "minLevel": 1, "dropId": 211010005},
                {"activityId": 3001, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_MONSTER_ID", "dropParam": "21010101"}],
                 "minLevel": 1, "dropId": 211010006}]"#,
        )
        .unwrap();

        let inside = drops_of.find(DRAGONSPINE, &hilichurl(1), 30, |_| false);
        let outside = drops_of.find(DRAGONSPINE, &hilichurl(0), 30, |_| false);
        assert_eq!(inside, drops(&[211_010_005, 211_010_006]));
        assert_eq!(outside, drops(&[211_010_006]));
    }

    #[test]
    fn a_row_drops_only_at_or_above_its_min_level_and_for_its_own_activity() {
        let drops_of = load(
            r#"[{"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}],
                 "minLevel": 20, "dropId": 30001000}]"#,
        )
        .unwrap();

        assert_eq!(
            drops_of.find(LANTERN, &hilichurl(0), 20, |_| false),
            drops(&[30_001_000])
        );
        assert!(
            drops_of
                .find(LANTERN, &hilichurl(0), 19, |_| false)
                .is_empty()
        );
        assert!(
            drops_of
                .find(DRAGONSPINE, &hilichurl(0), 90, |_| false)
                .is_empty()
        );
    }

    #[test]
    fn a_row_with_conds_drops_once_any_of_them_is_met() {
        let drops_of = load(
            r#"[{"activityId": 2002, "condId": [2002166, 2002167], "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}],
                 "minLevel": 1, "dropId": 30001000}]"#,
        )
        .unwrap();

        let met = |met: u32| move |cond| cond == met;
        assert!(drops_of.find(LANTERN, &hilichurl(0), 1, met(1)).is_empty());
        assert_eq!(
            drops_of.find(LANTERN, &hilichurl(0), 1, met(2_002_167)),
            drops(&[30_001_000])
        );
    }

    #[test]
    fn a_later_row_on_the_same_subjects_replaces_the_earlier_one() {
        let drops_of = load(
            r#"[{"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_MONSTER_ID", "dropParam": "21010101"},
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}],
                 "minLevel": 1, "dropId": 1},
                {"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"},
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_MONSTER_ID", "dropParam": "21010101"}],
                 "minLevel": 50, "dropId": 2}]"#,
        )
        .unwrap();

        assert!(
            drops_of
                .find(LANTERN, &hilichurl(0), 1, |_| false)
                .is_empty()
        );
        assert_eq!(
            drops_of.find(LANTERN, &hilichurl(0), 50, |_| false),
            drops(&[2])
        );
    }

    #[test]
    fn a_row_without_subjects_or_with_drop_id_zero_drops_nothing() {
        let drops_of = load(
            r#"[{"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_NONE"}], "dropId": 7},
                {"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_DROP_TAG", "dropParam": "丘丘人"}],
                 "dropId": 0}]"#,
        )
        .unwrap();

        assert!(
            drops_of
                .find(LANTERN, &hilichurl(0), 1, |_| true)
                .is_empty()
        );
    }

    #[test]
    fn a_numeric_subject_with_a_non_numeric_param_fails_naming_file_and_row() {
        let error = load(
            r#"[{"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_GATHER", "dropParam": "2028"}],
                 "dropId": 1},
                {"activityId": 2002, "activityDropSubject": [
                   {"subjectType": "NEW_ACTIVITY_DROP_TYPE_MONSTER_ID", "dropParam": "丘丘人"}],
                 "dropId": 2}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/NewActivityDrop.json: row 1: subject param 丘丘人 is not a number"
        );
    }
}
