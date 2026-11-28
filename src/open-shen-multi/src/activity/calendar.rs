use std::collections::BTreeSet;

use open_shen_common::proto::CalendarEntryBin;
use open_shen_resources::{ActivityScheduleRow, ActivityTables, NewActivityRow, Table};
use open_shen_transport::proto::CalendarKeyBin;

use crate::proto::CalendarBin;

/// `CalendarEntryBin.origin`: 1 pack, 2 operator.
const OPERATOR_ORIGIN: u32 = 2;
const PACK_ORIGIN: u32 = 1;

/// The entry kinds multi knows; each owner crate gives its kind's fields their meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum CalendarKind {
    Activity = 1,
    GachaBanner = 2,
    BattlePassSeason = 3,
}

impl CalendarKind {
    const ALL: [Self; 3] = [Self::Activity, Self::GachaBanner, Self::BattlePassSeason];

    pub(crate) fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|&kind| kind as u32 == code)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum EntryError {
    #[error("entry {kind}/{id} has an unknown kind")]
    UnknownKind { kind: u32, id: u32 },
    #[error("entry {kind}/{id} ends at {end_ms}, not after its begin {begin_ms}")]
    EmptyWindow {
        kind: u32,
        id: u32,
        begin_ms: u64,
        end_ms: u64,
    },
    #[error("banner entry {id} names row {ref_id}, which the pack lacks")]
    UnknownBanner { id: u32, ref_id: u32 },
    #[error("activity entry {id} names activity {ref_id}, which the pack lacks")]
    UnknownActivity { id: u32, ref_id: u32 },
}

/// One `Activity` entry per `Server/ActivitySchedule` row; a row failing the checks is returned.
pub(crate) fn pack_entries(tables: &ActivityTables) -> (Vec<CalendarEntryBin>, Vec<EntryError>) {
    let mut entries = Vec::new();
    let mut rejects = Vec::new();
    for row in tables.schedules.iter() {
        match pack_entry(row, &tables.activities) {
            Ok(entry) => entries.push(entry),
            Err(reject) => rejects.push(reject),
        }
    }

    (entries, rejects)
}

fn pack_entry(
    row: &ActivityScheduleRow,
    activities: &Table<NewActivityRow>,
) -> Result<CalendarEntryBin, EntryError> {
    let entry = CalendarEntryBin {
        kind: CalendarKind::Activity as u32,
        id: row.schedule_id,
        ref_id: row.activity_id,
        begin_ms: row.begin_time.0,
        end_ms: row.end_time.0,
        origin: PACK_ORIGIN,
        ..CalendarEntryBin::default()
    };
    if !activities.contains(row.activity_id) {
        return Err(EntryError::UnknownActivity {
            id: row.schedule_id,
            ref_id: row.activity_id,
        });
    }
    check(&entry, &BTreeSet::new())?;

    Ok(entry)
}

/// The operator entries, then each pack entry no operator entry shares a kind and id with.
pub(crate) fn merged(
    pack: &[CalendarEntryBin],
    operator: &[CalendarEntryBin],
) -> Vec<CalendarEntryBin> {
    let overridden = |entry: &&CalendarEntryBin| {
        operator
            .iter()
            .any(|held| (held.kind, held.id) == (entry.kind, entry.id))
    };
    let kept = pack.iter().filter(|entry| !overridden(entry));
    operator.iter().chain(kept).cloned().collect()
}

/// Replaces the entries with the same kind and id; refuses the whole set if one entry is bad.
pub(crate) fn set(
    calendar: &mut CalendarBin,
    entries: Vec<CalendarEntryBin>,
    banners: &BTreeSet<u32>,
) -> Result<(), EntryError> {
    for entry in &entries {
        check(entry, banners)?;
    }

    let before = calendar.entries.clone();
    for entry in entries {
        let entry = CalendarEntryBin {
            origin: OPERATOR_ORIGIN,
            ..entry
        };
        let key = (entry.kind, entry.id);
        let held = calendar
            .entries
            .iter()
            .position(|held| (held.kind, held.id) == key);
        match held {
            Some(index) => calendar.entries[index] = entry,
            None => calendar.entries.push(entry),
        }
    }
    if calendar.entries != before {
        calendar.revision += 1;
    }

    Ok(())
}

pub(crate) fn remove(calendar: &mut CalendarBin, keys: &[CalendarKeyBin]) {
    let before = calendar.entries.len();
    calendar.entries.retain(|entry| {
        !keys
            .iter()
            .any(|key| (key.kind, key.id) == (entry.kind, entry.id))
    });
    if calendar.entries.len() != before {
        calendar.revision += 1;
    }
}

fn check(entry: &CalendarEntryBin, banners: &BTreeSet<u32>) -> Result<(), EntryError> {
    let (kind, id) = (entry.kind, entry.id);
    if CalendarKind::from_code(kind).is_none() {
        return Err(EntryError::UnknownKind { kind, id });
    }
    if entry.begin_ms >= entry.end_ms {
        return Err(EntryError::EmptyWindow {
            kind,
            id,
            begin_ms: entry.begin_ms,
            end_ms: entry.end_ms,
        });
    }
    if kind == CalendarKind::GachaBanner as u32 && !banners.contains(&entry.ref_id) {
        return Err(EntryError::UnknownBanner {
            id,
            ref_id: entry.ref_id,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_common::proto::EntryConditionBin;
    use open_shen_types::UnixMillis;

    use super::*;

    fn entry(kind: u32, id: u32, begin_ms: u64, end_ms: u64) -> CalendarEntryBin {
        CalendarEntryBin {
            kind,
            id,
            ref_id: 5072,
            begin_ms,
            end_ms,
            ..CalendarEntryBin::default()
        }
    }

    /// Every test entry names row 5072, the one banner row these tests know.
    fn set(calendar: &mut CalendarBin, entries: Vec<CalendarEntryBin>) -> Result<(), EntryError> {
        super::set(calendar, entries, &BTreeSet::from([5072]))
    }

    fn key(kind: u32, id: u32) -> CalendarKeyBin {
        CalendarKeyBin {
            kind,
            id,
            ..CalendarKeyBin::default()
        }
    }

    #[test]
    fn a_set_entry_with_end_before_begin_or_an_unknown_kind_is_refused() {
        let mut calendar = CalendarBin::default();
        set(&mut calendar, vec![entry(1, 10, 100, 200)]).unwrap();
        let before = calendar.clone();

        let backwards = set(
            &mut calendar,
            vec![entry(1, 11, 100, 200), entry(2, 20, 300, 200)],
        );
        assert_eq!(
            backwards,
            Err(EntryError::EmptyWindow {
                kind: 2,
                id: 20,
                begin_ms: 300,
                end_ms: 200
            })
        );
        let empty = set(&mut calendar, vec![entry(3, 30, 200, 200)]);
        assert!(matches!(empty, Err(EntryError::EmptyWindow { .. })));
        let unknown = set(&mut calendar, vec![entry(4, 40, 100, 200)]);
        assert_eq!(unknown, Err(EntryError::UnknownKind { kind: 4, id: 40 }));
        let none = set(&mut calendar, vec![entry(0, 1, 100, 200)]);
        assert!(matches!(none, Err(EntryError::UnknownKind { .. })));
        assert_eq!(calendar, before);
    }

    #[test]
    fn a_banner_entry_naming_a_row_the_pack_lacks_is_refused() {
        let mut calendar = CalendarBin::default();
        let missing = CalendarEntryBin {
            ref_id: 404,
            ..entry(2, 20, 100, 200)
        };

        let refused = set(&mut calendar, vec![missing]);

        let error = EntryError::UnknownBanner {
            id: 20,
            ref_id: 404,
        };
        assert_eq!(refused, Err(error));
        assert!(calendar.entries.is_empty());
    }

    #[test]
    fn conditions_and_payload_round_trip_unread() {
        let condition = EntryConditionBin {
            kind: 3,
            params: vec![40, 0, 7],
            ..EntryConditionBin::default()
        };
        let sent = CalendarEntryBin {
            conditions: vec![condition],
            payload: vec![0xff, 0x00, 0x08],
            origin: 1,
            ..entry(2, 20, 100, 200)
        };
        let mut calendar = CalendarBin::default();

        set(&mut calendar, vec![sent.clone()]).unwrap();
        let stored = CalendarEntryBin {
            origin: OPERATOR_ORIGIN,
            ..sent
        };
        assert_eq!(calendar.entries, [stored]);
    }

    #[test]
    fn a_set_replaces_the_entry_with_the_same_kind_and_id() {
        let mut calendar = CalendarBin::default();
        let first = vec![entry(1, 10, 100, 200), entry(2, 10, 100, 200)];
        set(&mut calendar, first).unwrap();

        let extended = entry(1, 10, 100, 900);
        let again = vec![entry(1, 10, 100, 500), extended.clone()];
        set(&mut calendar, again).unwrap();
        let kinds: Vec<(u32, u32, u64)> = calendar
            .entries
            .iter()
            .map(|entry| (entry.kind, entry.id, entry.end_ms))
            .collect();
        assert_eq!(kinds, [(1, 10, 900), (2, 10, 200)]);
    }

    #[test]
    fn a_change_bumps_the_revision_and_a_no_op_keeps_it() {
        let mut calendar = CalendarBin::default();
        set(&mut calendar, vec![entry(1, 10, 100, 200)]).unwrap();
        assert_eq!(calendar.revision, 1);

        set(&mut calendar, vec![entry(1, 10, 100, 200)]).unwrap();
        set(&mut calendar, Vec::new()).unwrap();
        remove(&mut calendar, &[key(1, 11), key(2, 10)]);
        assert_eq!(calendar.revision, 1);

        remove(&mut calendar, &[key(1, 10)]);
        assert_eq!(calendar.revision, 2);
        assert!(calendar.entries.is_empty());
    }

    fn schedule(schedule_id: u32, activity_id: u32, begin: u64, end: u64) -> ActivityScheduleRow {
        ActivityScheduleRow {
            schedule_id,
            activity_id,
            begin_time: UnixMillis(begin),
            end_time: UnixMillis(end),
        }
    }

    fn activity_tables(schedules: Vec<ActivityScheduleRow>) -> ActivityTables {
        let activity = NewActivityRow {
            activity_id: 5072,
            ..NewActivityRow::default()
        };

        ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            schedules: Table::from_rows("schedules", schedules).unwrap(),
            ..ActivityTables::default()
        }
    }

    fn pack_entry(id: u32, end_ms: u64) -> CalendarEntryBin {
        CalendarEntryBin {
            origin: PACK_ORIGIN,
            ..entry(1, id, 100, end_ms)
        }
    }

    #[test]
    fn a_schedule_row_is_a_pack_activity_entry() {
        let tables = activity_tables(vec![schedule(5072001, 5072, 100, 200)]);

        let (entries, rejects) = pack_entries(&tables);

        assert_eq!(entries, [pack_entry(5072001, 200)]);
        assert!(rejects.is_empty());
    }

    #[test]
    fn a_row_naming_an_unknown_activity_or_an_empty_window_is_returned_not_loaded() {
        let rows = vec![
            schedule(5072001, 5072, 100, 200),
            schedule(5072002, 5072, 300, 300),
            schedule(9999001, 9999, 100, 200),
        ];

        let (entries, rejects) = pack_entries(&activity_tables(rows));

        assert_eq!(entries, [pack_entry(5072001, 200)]);
        let empty = EntryError::EmptyWindow {
            kind: 1,
            id: 5072002,
            begin_ms: 300,
            end_ms: 300,
        };
        let unknown = EntryError::UnknownActivity {
            id: 9999001,
            ref_id: 9999,
        };
        assert_eq!(rejects, [empty, unknown]);
    }

    #[test]
    fn an_operator_entry_on_a_pack_schedule_id_replaces_it_and_its_removal_restores_it() {
        let pack = [pack_entry(10, 200), pack_entry(11, 200)];
        let mut calendar = CalendarBin::default();
        set(&mut calendar, vec![entry(1, 10, 100, 150)]).unwrap();

        let merged_with_override = merged(&pack, &calendar.entries);
        remove(&mut calendar, &[key(1, 10)]);
        let merged_after_removal = merged(&pack, &calendar.entries);

        let operator = CalendarEntryBin {
            origin: OPERATOR_ORIGIN,
            ..entry(1, 10, 100, 150)
        };
        assert_eq!(merged_with_override, [operator, pack[1].clone()]);
        assert_eq!(merged_after_removal, pack);
    }

    #[test]
    fn an_operator_entry_of_another_kind_leaves_the_pack_entry_with_its_id() {
        let pack = [pack_entry(10, 200)];
        let mut calendar = CalendarBin::default();
        set(&mut calendar, vec![entry(2, 10, 100, 150)]).unwrap();

        let merged = merged(&pack, &calendar.entries);

        let kinds: Vec<(u32, u32, u32)> = merged
            .iter()
            .map(|entry| (entry.kind, entry.id, entry.origin))
            .collect();
        assert_eq!(kinds, [(2, 10, OPERATOR_ORIGIN), (1, 10, PACK_ORIGIN)]);
    }
}
