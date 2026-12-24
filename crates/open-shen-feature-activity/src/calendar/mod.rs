//! The world's copy of the region calendar's `Activity` entries, and a timer at its next change.

pub mod lifecycle;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::item::ActivityBeginTimes;
use open_shen_proto::ClientCode;
use open_shen_resources::{
    ActivityCondItem, ActivityTables, NewActivityCondType, TypeName, TypeNamed,
};
use open_shen_types::UnixMillis;
use tracing::{debug, warn};

use crate::calendar::lifecycle::refresh_all;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::kind::client_code;

const COND_TYPE_FAMILY: &str = "activity_cond_type";

/// Multi's `Activity` entry fields, as the game glue hands them over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawActivityEntry {
    pub id: u32,
    pub ref_id: u32,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// `(kind, params)`: a 3.4 `NewActivityCondType` code or one recovered from the pack's client.
    pub conditions: Vec<(u32, Vec<u32>)>,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityEntry {
    pub activity_id: ActivityId,
    pub schedule_id: ActivityScheduleId,
    pub begin: UnixMillis,
    pub end: UnixMillis,
    /// Operator-set: empty opens the entry for everyone, else every item must hold.
    pub open_conds: Vec<ActivityCondItem>,
}

impl ActivityEntry {
    pub fn is_open_at(&self, now: UnixMillis) -> bool {
        self.begin <= now && now < self.end
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CalendarReject {
    UnknownActivity(ActivityId),
    /// Its type has neither a 3.4 code nor one recovered from the pack's client.
    NoClientCode(ActivityId),
    EmptyWindow(ActivityScheduleId),
    /// A condition kind with no known code, or a payload, which the `Activity` kind never has.
    BadCondition(ActivityScheduleId),
    Overlap {
        kept: ActivityScheduleId,
        dropped: ActivityScheduleId,
    },
}

#[derive(Resource, Debug)]
pub struct ActivityCalendar {
    /// `None` until the first calendar arrives.
    revision: Option<u64>,
    /// Sorted by activity id, then begin.
    entries: Vec<ActivityEntry>,
    timer: Option<TimerId>,
    /// A world has no root entity of its own, and a timer needs a live owner.
    timer_owner: Entity,
}

impl ActivityCalendar {
    pub(crate) fn new(timer_owner: Entity) -> Self {
        Self {
            revision: None,
            entries: Vec::new(),
            timer: None,
            timer_owner,
        }
    }

    pub fn revision(&self) -> Option<u64> {
        self.revision
    }

    pub fn current(&self, activity: ActivityId, now: UnixMillis) -> Option<&ActivityEntry> {
        let mut open = self.open_at(now);
        open.find(|entry| entry.activity_id == activity)
    }

    pub fn open_at(&self, now: UnixMillis) -> impl Iterator<Item = &ActivityEntry> {
        self.entries
            .iter()
            .filter(move |entry| entry.is_open_at(now))
    }

    /// Entries whose end is after `now`, for the schedule notify.
    pub fn now_and_future(&self, now: UnixMillis) -> impl Iterator<Item = &ActivityEntry> {
        self.entries.iter().filter(move |entry| entry.end > now)
    }

    pub fn has_schedule(&self, schedule: ActivityScheduleId) -> bool {
        self.schedule(schedule).is_some()
    }

    /// The latest entry of `schedule`, open, ended or still to come.
    pub fn schedule(&self, schedule: ActivityScheduleId) -> Option<&ActivityEntry> {
        self.entries
            .iter()
            .rfind(|entry| entry.schedule_id == schedule)
    }

    /// Past its end.
    ///
    /// A schedule the calendar lacks has ended too, once a calendar has arrived.
    pub fn schedule_ended(&self, schedule: ActivityScheduleId, now: UnixMillis) -> bool {
        match self.schedule(schedule) {
            Some(entry) => now >= entry.end,
            None => self.revision.is_some(),
        }
    }

    /// The earliest begin or end strictly after `now`.
    pub fn next_change(&self, now: UnixMillis) -> Option<UnixMillis> {
        let edges = self
            .entries
            .iter()
            .flat_map(|entry| [entry.begin, entry.end]);
        edges.filter(|&at| at > now).min()
    }
}

/// Reset days since the begin, from 1, and 0 before it.
pub fn schedule_day_index(world: &World, schedule: ActivityScheduleId) -> Option<u32> {
    let entry = world.resource::<ActivityCalendar>().schedule(schedule)?;
    let now = world.resource::<WallClock>().now();

    Some(day_index(entry.begin, now, *world.resource::<DailyRules>()))
}

fn day_index(begin: UnixMillis, now: UnixMillis, rules: DailyRules) -> u32 {
    if now < begin {
        return 0;
    }
    boundaries_crossed(begin, now, rules).saturating_add(1)
}

/// Replaces the copy when `revision` is newer, then refreshes every player of the world.
pub fn apply_calendar(
    world: &mut World,
    revision: u64,
    entries: impl IntoIterator<Item = RawActivityEntry>,
) {
    let held = world.resource::<ActivityCalendar>().revision;
    if let Some(held) = held.filter(|&held| revision <= held) {
        return debug!("activity calendar revision {revision} dropped, {held} is held");
    }

    let data = world.resource::<GameData>().0.clone();
    let codes = open_shen_proto::client_codes(data.codec().name);
    let (entries, rejects) = normalise(entries.into_iter().collect(), data.activity(), codes);
    for reject in rejects {
        warn!("activity calendar entry dropped: {reject:?}");
    }

    let begins = begin_times(&entries, data.activity());
    let mut calendar = world.resource_mut::<ActivityCalendar>();
    calendar.revision = Some(revision);
    calendar.entries = entries;
    world.insert_resource(begins);

    reschedule(world);
    refresh_all(world, held.is_none());
}

/// Each type's entry begins, for player-core's activity drop counts.
fn begin_times(entries: &[ActivityEntry], tables: &ActivityTables) -> ActivityBeginTimes {
    let mut begins = ActivityBeginTimes::default();
    for entry in entries {
        let Some(row) = tables.activities.get(entry.activity_id.0) else {
            continue;
        };

        let kind = begins.0.entry(row.activity_type.clone()).or_default();
        kind.insert(entry.begin);
    }

    begins
}

/// Sorted by activity and begin.
///
/// Of two overlapping entries of one activity, the later begin wins.
pub(crate) fn normalise(
    raw: Vec<RawActivityEntry>,
    tables: &ActivityTables,
    codes: &[ClientCode],
) -> (Vec<ActivityEntry>, Vec<CalendarReject>) {
    let mut rejects = Vec::new();
    let mut read = Vec::new();
    for entry in raw {
        match read_entry(entry, tables, codes) {
            Ok(entry) => read.push(entry),
            Err(reject) => rejects.push(reject),
        }
    }

    read.sort_by_key(|entry| (entry.activity_id, entry.begin, entry.schedule_id));

    let mut kept: Vec<ActivityEntry> = Vec::with_capacity(read.len());
    for entry in read {
        while let Some(last) = kept.last()
            && last.activity_id == entry.activity_id
            && last.end > entry.begin
        {
            let dropped = kept.pop().expect("the last entry was just read");
            rejects.push(CalendarReject::Overlap {
                kept: entry.schedule_id,
                dropped: dropped.schedule_id,
            });
        }

        kept.push(entry);
    }

    (kept, rejects)
}

fn read_entry(
    raw: RawActivityEntry,
    tables: &ActivityTables,
    codes: &[ClientCode],
) -> Result<ActivityEntry, CalendarReject> {
    let activity_id = ActivityId(raw.ref_id);
    let schedule_id = ActivityScheduleId(raw.id);
    let row = tables.activities.get(raw.ref_id);
    let row = row.ok_or(CalendarReject::UnknownActivity(activity_id))?;
    if client_code(&row.activity_type, codes).is_none() {
        return Err(CalendarReject::NoClientCode(activity_id));
    }

    if raw.end <= raw.begin {
        return Err(CalendarReject::EmptyWindow(schedule_id));
    }

    if !raw.payload.is_empty() {
        return Err(CalendarReject::BadCondition(schedule_id));
    }

    let mut open_conds = Vec::with_capacity(raw.conditions.len());
    for (kind, params) in &raw.conditions {
        let item = cond_item(*kind, params, codes);
        open_conds.push(item.ok_or(CalendarReject::BadCondition(schedule_id))?);
    }

    Ok(ActivityEntry {
        activity_id,
        schedule_id,
        begin: raw.begin,
        end: raw.end,
        open_conds,
    })
}

/// A 3.4 code first, then one recovered from the pack's client.
///
/// `None` for code 0 or an unknown one.
pub(crate) fn cond_item(
    kind: u32,
    params: &[u32],
    codes: &[ClientCode],
) -> Option<ActivityCondItem> {
    let cond_type = match NewActivityCondType::from_code(kind) {
        Some(NewActivityCondType::None) => return None,
        Some(known) => TypeName::Known(known),
        None => {
            let mut recovered = codes.iter();
            let code =
                recovered.find(|code| code.family == COND_TYPE_FAMILY && code.code == kind)?;
            match NewActivityCondType::from_excel_name(code.name) {
                Some(known) => TypeName::Known(known),
                None => TypeName::Unknown(code.name.into()),
            }
        }
    };

    Some(ActivityCondItem {
        cond_type,
        params: params
            .iter()
            .map(|param| param.to_string().into())
            .collect(),
    })
}

fn reschedule(world: &mut World) {
    let now = world.resource::<WallClock>().now();
    let calendar = world.resource::<ActivityCalendar>();
    let (old, next, owner) = (
        calendar.timer,
        calendar.next_change(now),
        calendar.timer_owner,
    );
    if let Some(old) = old {
        cancel(world, old);
    }

    let timer = next.and_then(|at| {
        let spec = TimerSpec {
            clock: Clock::Wall,
            delay: at.saturating_since(now),
            repeat: Repeat::Once,
            owner,
            callback: on_change,
            payload: 0,
        };
        schedule(world, spec).ok()
    });

    world.resource_mut::<ActivityCalendar>().timer = timer;
}

fn on_change(world: &mut World, _: Fired) {
    world.resource_mut::<ActivityCalendar>().timer = None;
    reschedule(world);
    refresh_all(world, false);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{NewActivityRow, NewActivityType, Table};

    use super::*;
    use crate::testing::{BANNER, Harness};

    const SEA_LAMP: u32 = 1001;
    const NATLAN: u32 = 5343;

    fn tables() -> ActivityTables {
        let row = |activity_id, activity_type| NewActivityRow {
            activity_id,
            activity_type,
            ..NewActivityRow::default()
        };
        let rows = vec![
            row(SEA_LAMP, TypeName::Known(NewActivityType::SeaLamp)),
            row(NATLAN, TypeName::Unknown("NEW_ACTIVITY_NATLAN_TOUR".into())),
        ];
        ActivityTables {
            activities: Table::from_rows("activities", rows).unwrap(),
            ..ActivityTables::default()
        }
    }

    fn raw(id: u32, ref_id: u32, begin: u64, end: u64) -> RawActivityEntry {
        RawActivityEntry {
            id,
            ref_id,
            begin: UnixMillis(begin),
            end: UnixMillis(end),
            conditions: Vec::new(),
            payload: Vec::new(),
        }
    }

    fn calendar(raw: Vec<RawActivityEntry>) -> ActivityCalendar {
        let (entries, _) = normalise(raw, &tables(), &[]);
        ActivityCalendar {
            entries,
            ..ActivityCalendar::new(Entity::PLACEHOLDER)
        }
    }

    #[test]
    fn an_entry_is_open_from_its_begin_until_just_before_its_end() {
        let calendar = calendar(vec![raw(1, SEA_LAMP, 100, 200)]);
        let open = |at| {
            calendar
                .current(ActivityId(SEA_LAMP), UnixMillis(at))
                .is_some()
        };
        assert_eq!(
            [open(99), open(100), open(199), open(200)],
            [false, true, true, false]
        );
    }

    #[test]
    fn overlapping_entries_of_one_activity_keep_the_later_begin() {
        let raw = vec![raw(1, SEA_LAMP, 100, 300), raw(2, SEA_LAMP, 200, 400)];

        let (entries, rejects) = normalise(raw, &tables(), &[]);

        let kept: Vec<_> = entries.iter().map(|entry| entry.schedule_id.0).collect();
        assert_eq!(kept, [2]);
        let overlap = CalendarReject::Overlap {
            kept: ActivityScheduleId(2),
            dropped: ActivityScheduleId(1),
        };

        assert_eq!(rejects, [overlap]);
    }

    #[test]
    fn entries_of_a_type_without_a_client_code_are_rejected() {
        let natlan = raw(3, NATLAN, 100, 200);

        let (entries, rejects) = normalise(vec![natlan.clone()], &tables(), &[]);
        assert!(entries.is_empty());
        assert_eq!(rejects, [CalendarReject::NoClientCode(ActivityId(NATLAN))]);

        let recovered = ClientCode {
            family: "activity_type",
            name: "NEW_ACTIVITY_NATLAN_TOUR",
            code: 5400,
        };

        let (entries, _) = normalise(vec![natlan], &tables(), &[recovered]);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn unknown_activities_and_empty_windows_are_rejected() {
        let raw = vec![raw(4, 77, 100, 200), raw(5, SEA_LAMP, 200, 200)];

        let (entries, rejects) = normalise(raw, &tables(), &[]);

        assert!(entries.is_empty());
        let expected = [
            CalendarReject::UnknownActivity(ActivityId(77)),
            CalendarReject::EmptyWindow(ActivityScheduleId(5)),
        ];
        assert_eq!(rejects, expected);
    }

    #[test]
    fn next_change_is_the_earliest_begin_or_end_after_now() {
        let calendar = calendar(vec![raw(1, SEA_LAMP, 100, 200), raw(2, NATLAN, 50, 150)]);
        let next = |at| calendar.next_change(UnixMillis(at)).map(|at| at.0);
        assert_eq!(
            [next(0), next(100), next(150), next(200)],
            [Some(100), Some(200), Some(200), None]
        );
    }

    #[test]
    fn an_entry_condition_maps_onto_a_cond_item_by_its_3_4_code() {
        let item = cond_item(14, &[30], &[]).unwrap();
        let level = TypeName::Known(NewActivityCondType::PlayerLevelGreatEqual);
        assert_eq!(item.cond_type, level);
        assert_eq!(item.param(0), Some(30));
    }

    #[test]
    fn an_entry_with_an_unknown_condition_kind_is_rejected() {
        let mut with_cond = raw(6, SEA_LAMP, 100, 200);
        with_cond.conditions = vec![(9999, vec![1])];
        let mut with_payload = raw(7, SEA_LAMP, 300, 400);
        with_payload.payload = vec![1];

        let (_, rejects) = normalise(vec![with_cond, with_payload], &tables(), &[]);

        let expected = [
            CalendarReject::BadCondition(ActivityScheduleId(6)),
            CalendarReject::BadCondition(ActivityScheduleId(7)),
        ];
        assert_eq!(rejects, expected);
    }

    #[test]
    fn a_recovered_cond_code_maps_by_its_client_name() {
        let recovered = ClientCode {
            family: COND_TYPE_FAMILY,
            name: "NEW_ACTIVITY_COND_REGISTER_DAYS_LESS_EQUAL",
            code: 120,
        };
        let item = cond_item(120, &[42], &[recovered]).unwrap();
        let name = TypeName::Unknown("NEW_ACTIVITY_COND_REGISTER_DAYS_LESS_EQUAL".into());
        assert_eq!(item.cond_type, name);
    }

    #[test]
    fn schedule_finds_an_entry_by_its_id_ended_or_not() {
        let calendar = calendar(vec![raw(1, SEA_LAMP, 100, 200), raw(2, SEA_LAMP, 300, 400)]);
        let find = |id| {
            calendar
                .schedule(ActivityScheduleId(id))
                .map(|entry| entry.end.0)
        };
        assert_eq!([find(1), find(2), find(3)], [Some(200), Some(400), None]);
    }

    #[test]
    fn a_schedule_has_ended_from_its_end_on() {
        let calendar = calendar(vec![raw(1, SEA_LAMP, 100, 200)]);
        let ended = |at| calendar.schedule_ended(ActivityScheduleId(1), UnixMillis(at));
        assert_eq!([ended(99), ended(199), ended(200)], [false, false, true]);
    }

    #[test]
    fn a_schedule_the_calendar_lacks_has_ended_once_a_calendar_arrived() {
        let lacked = ActivityScheduleId(2013001);
        let waiting = calendar(Vec::new());
        let arrived = ActivityCalendar { revision: Some(1), ..calendar(Vec::new()) };

        assert!(!waiting.schedule_ended(lacked, UnixMillis(0)));
        assert!(arrived.schedule_ended(lacked, UnixMillis(0)));
    }

    #[test]
    fn the_day_index_counts_reset_days_from_the_begin_and_is_0_before_it() {
        let rules = DailyRules::default();
        // 2026-11-18 03:00 UTC, an hour before that day's 04:00 reset.
        let begin = UnixMillis(1_794_970_800_000);
        let at = |hours: u64| day_index(begin, UnixMillis(begin.0 + hours * 3_600_000), rules);

        assert_eq!(day_index(begin, UnixMillis(begin.0 - 1), rules), 0);
        assert_eq!(
            [at(0), at(1), at(24), at(25), at(24 * 40)],
            [1, 2, 2, 3, 41]
        );
    }

    #[test]
    fn each_activity_type_lists_the_begins_of_its_entries() {
        let entry = |schedule, activity, begin| ActivityEntry {
            activity_id: ActivityId(activity),
            schedule_id: ActivityScheduleId(schedule),
            begin: UnixMillis(begin),
            end: UnixMillis(begin + 100),
            open_conds: Vec::new(),
        };

        let entries = [
            entry(1, SEA_LAMP, 100),
            entry(2, SEA_LAMP, 300),
            entry(3, NATLAN, 150),
        ];

        let begins = begin_times(&entries, &tables());

        let sea_lamp = TypeName::Known(NewActivityType::SeaLamp);
        let natlan = TypeName::Unknown("NEW_ACTIVITY_NATLAN_TOUR".into());
        let expected = [
            (sea_lamp, [UnixMillis(100), UnixMillis(300)].into()),
            (natlan, [UnixMillis(150)].into()),
        ];
        assert_eq!(begins, ActivityBeginTimes(expected.into()));
    }

    #[test]
    fn an_older_revision_does_not_replace_the_calendar() {
        let mut harness = Harness::new();
        harness.apply(5, vec![raw(1, BANNER, 0, u64::MAX)]);

        harness.apply(5, Vec::new());
        harness.apply(4, Vec::new());

        let calendar = harness.world.resource::<ActivityCalendar>();
        assert_eq!(calendar.revision(), Some(5));
        assert!(calendar.has_schedule(ActivityScheduleId(1)));
    }
}
