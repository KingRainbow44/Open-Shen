//! The Damselette's blessing: a full moon phase for the party in Nod-Krai and its like, for a week.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, next_boundary};
use open_shen_resources::QuestExec;
use open_shen_types::UnixMillis;

use super::{ExecCx, ExecError};
use crate::exec::state::{ExecState, exec_state};
use crate::intent::RefreshMoonPhase;
use crate::notify::uid;

/// The wiki's count, as no table holds the client's refresh policy 200001.
const BLESSED_RESETS: u32 = 7;

/// No params. A blessing given again starts over.
pub(crate) fn active_damselette_free_moon_phase(
    cx: &mut ExecCx,
    _: &QuestExec,
) -> Result<(), ExecError> {
    let rules = cx.world.get_resource::<DailyRules>().copied();
    let rules = rules.unwrap_or_default();
    let now = cx.world.resource::<WallClock>().now();
    let until = (0..BLESSED_RESETS).fold(now, |at, _| next_boundary(at, rules));

    exec_state(cx.world, cx.player).moon_blessing_until = until;
    request(cx.world, RefreshMoonPhase { uid: cx.uid });

    Ok(())
}

pub fn is_moon_blessed(world: &World, player: Entity) -> bool {
    let now = world.resource::<WallClock>().now();
    world
        .get::<ExecState>(player)
        .is_some_and(|state| now.0 < state.moon_blessing_until.0)
}

fn has_ended(world: &World, player: Entity) -> bool {
    let state = world.get::<ExecState>(player);
    let was_blessed = state.is_some_and(|state| state.moon_blessing_until.0 != 0);

    was_blessed && !is_moon_blessed(world, player)
}

/// Did the player's blessing run out? Yes only once, so ask when they can be told.
pub fn take_ended_blessing(world: &mut World, player: Entity) -> bool {
    if !has_ended(world, player) {
        return false;
    }

    exec_state(world, player).moon_blessing_until = UnixMillis(0);

    true
}

pub(crate) fn on_daily_refresh(world: &mut World, player: Entity) {
    if !has_ended(world, player) {
        return;
    }

    if let Some(uid) = uid(world, player) {
        request(world, RefreshMoonPhase { uid });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, MAIN, NOW, QUEST, UID, run_exec};

    const DAY_MS: u64 = 86_400_000;
    /// 2026-11-25 04:00 UTC, the seventh reset after `NOW`, which is noon.
    const SEVENTH_RESET: UnixMillis = UnixMillis(NOW.0 + 7 * DAY_MS - DAY_MS / 3);

    fn at(harness: &mut Harness, now: UnixMillis) {
        harness.world.resource_mut::<WallClock>().set(now);
        on_daily_refresh(&mut harness.world, harness.player);
        harness.settle();
    }

    #[test]
    fn a_blessing_lasts_until_the_seventh_reset_and_ends_once() {
        let mut harness = Harness::new();
        let bless = active_damselette_free_moon_phase;
        run_exec(&mut harness, QUEST, MAIN, bless, &[]).unwrap();

        at(&mut harness, UnixMillis(SEVENTH_RESET.0 - 1));
        let early = take_ended_blessing(&mut harness.world, harness.player);
        let before = is_moon_blessed(&harness.world, harness.player);
        at(&mut harness, SEVENTH_RESET);
        let ended = [(); 2].map(|()| take_ended_blessing(&mut harness.world, harness.player));
        at(&mut harness, UnixMillis(SEVENTH_RESET.0 + DAY_MS));

        assert!(before && !is_moon_blessed(&harness.world, harness.player));
        assert_eq!((early, ended), (false, [true, false]));
        let refresh = format!("{:?}", RefreshMoonPhase { uid: UID });
        assert_eq!(harness.intents(), [refresh.clone(), refresh]);
    }
}
