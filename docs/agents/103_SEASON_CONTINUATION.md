# Human - Season Continuation

New job, because players feel it from today on. tester-2 cleared our leftover operator calendar and
found on the pack alone: Battle pass: none runs. Row 7300 has placeholder dates from 1998. Stygian
Onslaught: 5269013 ended 2026-12-15, no later row. Theater: season 32 ends 2026-12-31, no season 33
rows. Spiral Abyss 126 runs until 2027-01-16. Event wishes are closed on a fresh server on purpose
(docs/wiki/GACHA.md), so leave them. Wanted, smallest solution that lasts:

1. Find out how each of these modes picks its season, and what official 3.4 and the client's tables
   define for later ones (season tables often list seasons ahead; only the dates are server data).
2. When a mode has no current season, the server should go on by itself: next defined season with
   the usual length and changeover, or the latest one again when nothing newer is defined. Operator
   entries keep winning. One shared rule rather than one per mode.
3. Battle pass 7300: real 7.3 dates if known, otherwise the same rule.
4. What a player keeps over such a changeover (progress, claimed rewards) must follow the mode's
   normal season change.

Design note first (short, plan file), then branch, unit tests with a clock past each end date,
in-game checks with a time shift.

---

# Agent - Season Continuation

## How each mode picks its season

| Mode | Season from | Defined ahead in the 7.3 tables | Step |
|---|---|---|---|
| Spiral Abyss | `TowerSchedule`, `Server/TowerScheduleOverride.json` first | 127, to 2027-02-16 | a month |
| Imaginarium Theater | `RoleCombatSchedule` | 33, to 2027-02-01 | a month |
| Stygian Onslaught | `LeyLineChallenge`, with an activity calendar entry | 5269014, to 2027-02-03 | 42 days |
| Battle pass | calendar entries | 7300, dated 1998 | 42 days, 40 of them open |

Official 3.4 dates its Abyss rows the same way and keeps the pass's windows in its ops database.

## The rule

`open-shen-types` `season.rs`, `current_season` and `next_season` over `SeasonRow`:

1. A dated row that holds now runs, the higher id on an overlap.
2. Rows without a date and with an id above the last dated one follow it in id order.
3. After them the newest row repeats, `Season::repeat` counting how often.

Each season begins one step after the one before. The step is the distance between the last two
dated begins, in months when both fall on the same day and hour, so a mode's usual break stays. A
single dated row steps by its own length. Rows dated from 2099 on are test rows and never count. A
table without any real date has no season, as before.

Operator entries and the Abyss override win while they are open. Event activities never go on.

## The client

Static analysis of 7.3: no page compares a table's date with the clock. Each place that parses one
(`CommonMiscs.CommonDateTimeParse`) turns it into a month label: the Theater pages, the Stygian
Onslaught records and the Abyss book. Stygian Onslaught looks its row up by the activity info's
schedule id, and the other three take begin and end from the server's messages. So a repeated
season opens, and its label shows the month its row names.

## What a player keeps

| Mode | A new season when | Restarts | Stays |
|---|---|---|---|
| Abyss | the id or `repeat` differs | floors 9 to 12, first visit, fight statistics | floors 1 to 8, last month's summary, moved to the id below on a repeat since the client asks for it there |
| Theater | the id or `repeat` differs | the run, best run, round rewards | runs ended and best round over all seasons |
| Stygian Onslaught | the id or `repeat` differs | the records and won battlefields | the last clears as the season's before it, which unlock difficulties |
| Battle pass, calendar entry | the entry id differs | the pass | weekly cross missions |
| Battle pass, from the pack | the last daily refresh lies outside the window, or the pass ran on a calendar entry that ended | the pass | weekly cross missions |

`repeat` is saved beside the schedule id and reads 0 in older saves, which is what a season on its
own dates has. The pass from the pack needs no new field: its last daily refresh says which season
it was played in. So a server update, a removed calendar entry or a pack that names the running
season anew keeps the level, the claims and the bought track.

Stygian Onslaught's activity windows come from `season_entries`: the running season and the next,
unless a calendar entry stands for them, by the season's id or by beginning inside its window. After
an entry that still runs at its begin a season opens one second later than that entry ends: the
pack's own row names instants of one zone, so on a server ahead of it that row outlasts the table's
window by some hours. The activity record of a season running again has the same
schedule id, so a window that begins after the record's end opens it afresh. The game asks for the
entries when a world gets its calendar, so a world open for longer than a whole season needs a relog
to see the one after the next.

## Battle pass dates

The pack dates 7200 from 2026-11-04 04:00 to 2026-12-14 04:00, and by the same step, inferred, 7100
and 7300 (2026-12-16 to 2027-01-25). Row 9998 is a test row of 2020 and is skipped.
`[game.shop] automatic_battle_pass = false` leaves the pass to calendar entries.

## Tests and checks

Unit tests: the rule itself, then a clock past each table's end in feature-tower,
feature-role-combat and feature-shop, and saves from before the update in the middle of a season.
In-game: FEA-435, with a time shift.

## Progress

- [12-24-2026] (00:30:00) Built on `feat/season-continuation`: the rule, the Abyss, the Theater, the
  battle pass and Stygian Onslaught. In-game: FEA-435, not run.
- [12-24-2026] (05:00:00) Review of 0.1.9, on `fix/review-modes`: a season opens after an entry that
  outlasts the table's window instead of never, a player without a clear is marked with the running
  repeat, and a pass from a calendar entry that ended starts over. Unit tests only.
