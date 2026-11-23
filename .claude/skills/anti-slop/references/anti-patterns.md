# Anti-patterns: before and after

Read this when a rule in `SKILL.md` isn't obvious in practice. Each entry shows the slop, why it
hurts, and the fix in this repository's own idiom. Most "before" blocks pass `rust.md` and
`comments.md`, and the skill is what catches them; entry 5's bare command ids break `rust.md` too.

## Contents
1. A Bevy request handler
2. Golfed Lua in a script test
3. String-splice edits
4. Chained interpreters
5. Numeric match arms
6. Tuple slots
7. Test scaffolding leaking into production
8. Crammed HTML and CSS
9. Runaway task numbering

---

## 1. A Bevy request handler

An illustrative sign-in reward. No such feature exists, and the retcode names are made up.

**Before**
```rust
const MAX_SIGN_IN_DAYS: u32 = 7;

/// Claims today's sign-in reward on `schedule_id`; `None` when nothing is claimable.
pub(crate) fn claim_sign_in(
    world: &mut World,
    player: Entity,
    table: &SignInTable,
    schedule: &SignInSchedule,
    schedule_id: u32,
    now: UnixMillis,
) -> Option<(u32, u32)> {
    let window = schedule.open(schedule_id, now)?;
    let state = world.get::<SignInState>(player)?;
    if state.last_claim.as_secs() / 86_400 == now.as_secs() / 86_400 {
        return None;
    }
    if state.claimed_days >= MAX_SIGN_IN_DAYS {
        return None;
    }

    let day = state.claimed_days + 1;
    let row = table.rows.get(&(window.schedule_id, day))?;
    let rewards = row.rewards.clone();
    grant_items(world, player, &rewards);

    let mut state = world.get_mut::<SignInState>(player)?;
    state.claimed_days = day;
    state.last_claim = now;

    Some((window.schedule_id, day))
}

pub(crate) fn on_sign_in_req(world: &mut World, player: Entity, req: SignInReq) {
    let table = world.resource::<SignInTable>().clone();
    let schedule = world.resource::<SignInSchedule>().clone();
    let now = world.resource::<WallClock>().now();
    let rsp = match claim_sign_in(world, player, &table, &schedule, req.schedule_id, now) {
        Some((schedule_id, day)) => SignInRsp {
            schedule_id,
            day,
            retcode: Retcode::SUCC,
        },
        None => SignInRsp {
            retcode: Retcode::FAIL,
            ..Default::default()
        },
    };

    send(world, player, rsp);
}
```

What's wrong:
- A player without a `SignInState` component can never sign in. The second `?` exits silently,
  and the client and the log see the same `Retcode::FAIL` as "already claimed today".
- `(u32, u32)` doesn't say which is the schedule and which is the day; `86_400` has no name and
  counts UTC days, not the region's.
- Both table resources are cloned on every request to dodge the borrow checker.
- Six parameters, three of them already in the `World`.
- The day logic is welded to `World`, so testing it means a harness, and the one test that gets
  written covers three behaviours.

**After**
```rust
const CYCLE_DAYS: u32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ClaimError {
    #[error("schedule {0} is not open")]
    ScheduleClosed(u32),
    #[error("already claimed today")]
    AlreadyClaimed,
    #[error("cycle complete")]
    CycleComplete,
    #[error("no reward row for day {0}")]
    MissingRow(u32),
}

impl ClaimError {
    const fn retcode(self) -> Retcode {
        match self {
            Self::ScheduleClosed(_) => Retcode::SIGN_IN_CLOSED,
            Self::AlreadyClaimed | Self::CycleComplete => Retcode::SIGN_IN_ALREADY_CLAIMED,
            Self::MissingRow(_) => Retcode::FAIL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    schedule_id: u32,
    day: u32,
}

impl SignInState {
    fn next_day(&self, now: UnixMillis, zone: TimeZone) -> Result<u32, ClaimError> {
        let today = zone.local_day(now, 0);
        if self.last_claim.is_some_and(|last| zone.local_day(last, 0) == today) {
            return Err(ClaimError::AlreadyClaimed);
        }
        if self.claimed_days >= CYCLE_DAYS {
            return Err(ClaimError::CycleComplete);
        }

        Ok(self.claimed_days + 1)
    }
}

pub(crate) fn on_sign_in_req(world: &mut World, player: Entity, req: SignInReq) {
    let rsp = match claim(world, player, req.schedule_id) {
        Ok(claim) => SignInRsp {
            schedule_id: claim.schedule_id,
            day: claim.day,
            retcode: Retcode::SUCC,
        },
        Err(error) => {
            debug!("sign-in refused: {error}");
            SignInRsp {
                retcode: error.retcode(),
                ..Default::default()
            }
        }
    };
    send(world, player, rsp);
}

fn claim(world: &mut World, player: Entity, schedule_id: u32) -> Result<Claim, ClaimError> {
    let now = world.resource::<WallClock>().now();
    if !world.resource::<SignInSchedule>().is_open(schedule_id, now) {
        return Err(ClaimError::ScheduleClosed(schedule_id));
    }

    let zone = world.resource::<DailyRules>().timezone;
    let state = world.get::<SignInState>(player).cloned().unwrap_or_default();
    let day = state.next_day(now, zone)?;
    let rewards = world
        .resource::<SignInTable>()
        .rewards(schedule_id, day)
        .ok_or(ClaimError::MissingRow(day))?
        .to_vec();
    grant_items(world, player, &rewards);

    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<SignInState>().or_default().into_mut();
    state.claimed_days = day;
    state.last_claim = Some(now);

    Ok(Claim { schedule_id, day })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    const DAY_TEN: UnixMillis = UnixMillis(0).saturating_add(DAY.saturating_mul(10));

    #[test]
    fn the_first_claim_is_day_one() {
        let state = SignInState::default();
        assert_eq!(state.next_day(DAY_TEN, TimeZone::default()), Ok(1));
    }

    #[test]
    fn a_second_claim_on_the_same_day_is_refused() {
        let state = SignInState { claimed_days: 1, last_claim: Some(DAY_TEN) };
        let refused = state.next_day(DAY_TEN, TimeZone::default());
        assert_eq!(refused, Err(ClaimError::AlreadyClaimed));
    }

    #[test]
    fn a_finished_cycle_refuses_the_next_day() {
        let state = SignInState { claimed_days: CYCLE_DAYS, last_claim: None };
        let refused = state.next_day(DAY_TEN, TimeZone::default());
        assert_eq!(refused, Err(ClaimError::CycleComplete));
    }
}
```

What changed:
- Each refusal is a variant with its own retcode and a log line. A missing component means "never
  signed in", so it reads as the default state instead of an exit. `last_claim` became an
  `Option`, because a default timestamp of 0 falls on day 0.
- The day logic is a method on `SignInState`, a component the crate owns, and tests without a
  `World`, one behaviour per test. The `World` glue stays a free function: no `WorldExt`.
- Resources are borrowed where they're read; the clone is down to one reward list.
- `Claim` replaces the tuple, and `TimeZone::local_day` on the region's `DailyRules` zone
  replaces `86_400`, so a day turns at local midnight, not UTC's. The test instant is built from a
  named `Duration`, not a bare `1000`.
- The reply itself is still an `**In-game:**` check (`testing.md`).

## 2. Golfed Lua in a script test

The Rust half passes `rustfmt`; the Lua inside the string is where the writer relaxed.

**Before**
```rust
#[test]
fn kill_counts_progress_and_switches_suite() {
    let mut harness = Harness::new(&[(7, "monsters={{config_id=1,monster_id=1,pos={x=0,y=0,z=0},level=1}};suites={{monsters={1}},{monsters={}}};function action_die(context,evt) ScriptLib.AddQuestProgress(context,'1');ScriptLib.GoToGroupSuite(context,7,2);return 0 end")]);
    // ...
}
```

**After**: the Lua laid out like Lua, and each behaviour in its own test.
```rust
const GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 0, y = 0, z = 0 }, level = 1 } }
suites = { { monsters = { 1 } }, { monsters = { } } }

function action_die(context, evt)
    ScriptLib.AddQuestProgress(context, "1")
    ScriptLib.GoToGroupSuite(context, 7, 2)
    return 0
end
"#;

#[test]
fn a_kill_adds_quest_progress() { /* ... */ }

#[test]
fn a_kill_moves_the_group_to_its_second_suite() { /* ... */ }
```

## 3. String-splice edits

**Before**
```bash
python3 - <<'PY'
from pathlib import Path
p=Path('crates/open-shen-kcp/src/segment.rs');s=p.read_text()
i=s.index('pub fn decode(');s=s[:i]+'''fn validate(h:&Header)->bool{...}

'''+s[i:]
s=s.replace('    let header = read(buf);','    let header = read(buf);\n    validate(&header);',1)
p.write_text(s)
PY
```

**After**: two edit-tool calls. One inserts `validate` above `decode`, one adds the call after
`read`. Each shows a clear before/after as it happens, and a missed match fails loudly where
`str.replace` silently does nothing. A change that is genuinely mechanical and wide gets a
readable script in a file, run once, followed by `git diff --stat`.

## 4. Chained interpreters

**Before**: bash runs Python, which builds a Node one-liner as a string, which spawns PowerShell
with an inline Wine path.

**After**: write `probe.ts` (or `.ps1`) where it needs to run, then invoke it directly. Failures
now come from the program you meant to run, not from a quoting layer.

## 5. Numeric match arms

**Before**
```rust
match cmd {
    81 => push(segment),
    82 => ack(segment),
    83 | 84 => probe(cmd, segment),
    _ => warn!("unknown command {cmd}"),
}
```

**After**: decode once into an enum at the trust boundary; the interior matches names. The enum
decodes through a `TryFrom<u32>` impl at that boundary, so an unknown id fails there instead of
reaching a catch-all arm.
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Push = 81,
    Ack = 82,
    WindowAsk = 83,
    WindowTell = 84,
}

let command = Command::try_from(cmd)?;
match command {
    Command::Push => push(segment),
    Command::Ack => ack(segment),
    Command::WindowAsk | Command::WindowTell => probe(command, segment),
}
```
A literal-to-literal lookup (`4 | 6 | 9 | 11 => 30` for days in a month) is a table, and fine.

## 6. Tuple slots

**Before**
```rust
fn drop_key(row: &DropRow) -> (SceneId, GroupId, ConfigId) { /* ... */ }

let key = drop_key(row);
format!("scene {} group {} config {}", key.0.0, key.1.0, key.2.0)
```

**After**
```rust
struct DropKey {
    scene: SceneId,
    group: GroupId,
    config: ConfigId,
}

fn drop_key(row: &DropRow) -> DropKey { /* ... */ }

let key = drop_key(row);
format!("scene {} group {} config {}", key.scene.0, key.group.0, key.config.0)
```
A newtype's `.0` is fine. A `.2` means a struct went unwritten.

## 7. Test scaffolding leaking into production

**Before**: `testing::force_tick()` was written so tests could advance a scene. A few weeks of
agent work later, a handler calls it to skip a wait.

**After**: test helpers sit behind `#[cfg(test)] mod testing;` or a `test-*` feature, so a
production caller fails to compile. Production code that needs the same capability gets its own
function with its own contract.

## 8. Crammed HTML and CSS

`src/open-shen-sdk/static` has no formatter, so the layout is on the author.

**Before**
```html
<style>
table { width: 100%; border-collapse: collapse; }
</style>
```

**After**
```html
<style>
  table {
    width: 100%;
    border-collapse: collapse;
  }
</style>
```

## 9. Runaway task numbering

A plan that goes `1, 2, 3, 5, 5a, 8a, 8a1, 8b2c2b3` has stopped being a plan. Each suffix is the
agent patching around its own previous step. When numbering reaches a third level, stop, write a
fresh short plan from the current state of the code, and check in about scope.
