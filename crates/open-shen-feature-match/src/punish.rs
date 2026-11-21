//! General match bans for refusing a confirm prompt, and the force quit ban info.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_proto::game::{PlayerGetForceQuitBanInfoReq, PlayerGetForceQuitBanInfoRsp};
use open_shen_resources::{MatchPunishRow, Table};
use open_shen_types::UnixMillis;

use crate::match_state::secs;

/// Refusal counts forgiven per daily reset; the 3.4 value is server-only (079), so all of them.
pub const DAILY_RECOVER: u32 = u32::MAX;

/// Keyed by general match id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchPunish {
    pub entries: BTreeMap<u32, PunishEntry>,
    pub last_refresh: UnixMillis,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PunishEntry {
    pub times: u32,
    pub end: UnixMillis,
}

/// Official `matchPunish`: one more refusal, banned from the later of now and the running end.
pub fn punish(
    punishes: &mut MatchPunish,
    rows: &Table<MatchPunishRow>,
    match_id: u32,
    now: UnixMillis,
    rules: DailyRules,
) {
    refresh(punishes, now, rules);

    let entry = punishes.entries.entry(match_id).or_default();
    entry.times += 1;
    entry.end = entry
        .end
        .max(now)
        .saturating_add(punish_time(rows, entry.times));
}

/// The end of a ban still running at `now`.
pub fn ban_end(punishes: &MatchPunish, match_id: u32, now: UnixMillis) -> Option<UnixMillis> {
    let end = punishes.entries.get(&match_id)?.end;
    (end > now).then_some(end)
}

/// Official `refreshMatchPunish`: each reset crossed forgives `DAILY_RECOVER` refusals.
pub fn refresh(punishes: &mut MatchPunish, now: UnixMillis, rules: DailyRules) {
    let days = boundaries_crossed(punishes.last_refresh, now, rules);
    if days == 0 {
        return;
    }

    let recover = days.saturating_mul(DAILY_RECOVER);
    punishes.entries.retain(|_, entry| {
        entry.times -= entry.times.min(recover);
        entry.times != 0 || entry.end > now
    });
    punishes.last_refresh = now;
}

/// The row for the `times`-th refusal, the last row once past the table.
fn punish_time(rows: &Table<MatchPunishRow>, times: u32) -> Duration {
    let row = rows
        .get(times)
        .or_else(|| rows.iter().max_by_key(|row| row.times));
    Duration::from_secs(row.map_or(0, |row| u64::from(row.punish_secs)))
}

/// Official `onPlayerGetForceQuitBanInfoReq`: the longest running ban, if any.
pub(crate) fn on_ban_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: PlayerGetForceQuitBanInfoReq,
) -> PlayerGetForceQuitBanInfoRsp {
    let now = world.resource::<WallClock>().now();
    let rules = world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default();
    let Some(mut punishes) = world.get_mut::<MatchPunish>(ctx.player) else {
        return PlayerGetForceQuitBanInfoRsp::default();
    };
    refresh(&mut punishes, now, rules);

    let longest = punishes
        .entries
        .iter()
        .filter(|(_, entry)| entry.end > now)
        .max_by_key(|(_, entry)| entry.end);
    let Some((&match_id, entry)) = longest else {
        return PlayerGetForceQuitBanInfoRsp::default();
    };

    PlayerGetForceQuitBanInfoRsp {
        match_id,
        expire_time: secs(entry.end),
        ..PlayerGetForceQuitBanInfoRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::Table;

    use super::*;

    /// 2026-11-18 12:00 UTC; the reset is 04:00.
    const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
    const HOUR_MS: u64 = 3_600_000;

    fn rows() -> Table<MatchPunishRow> {
        let row = |times, punish_secs| MatchPunishRow { times, punish_secs };
        Table::from_rows("punishes", vec![row(1, 60), row(2, 180), row(3, 1800)]).unwrap()
    }

    fn after(at: UnixMillis, secs: u64) -> UnixMillis {
        UnixMillis(at.0 + secs * 1000)
    }

    #[test]
    fn each_refusal_lengthens_the_ban_by_the_next_row() {
        let mut punishes = MatchPunish::default();
        let rules = DailyRules::default();

        punish(&mut punishes, &rows(), 7, NOW, rules);
        assert_eq!(ban_end(&punishes, 7, NOW), Some(after(NOW, 60)));
        punish(&mut punishes, &rows(), 7, NOW, rules);

        assert_eq!(ban_end(&punishes, 7, NOW), Some(after(NOW, 240)));
        assert_eq!(punishes.entries[&7].times, 2);
        assert_eq!(ban_end(&punishes, 8, NOW), None);
    }

    #[test]
    fn a_ban_past_its_end_starts_the_next_from_now() {
        let mut punishes = MatchPunish::default();
        let rules = DailyRules::default();
        punish(&mut punishes, &rows(), 7, NOW, rules);
        let later = after(NOW, 600);

        assert_eq!(ban_end(&punishes, 7, later), None);
        punish(&mut punishes, &rows(), 7, later, rules);

        assert_eq!(ban_end(&punishes, 7, later), Some(after(later, 180)));
    }

    #[test]
    fn refusals_past_the_table_reuse_the_last_row() {
        let mut punishes = MatchPunish::default();
        let rules = DailyRules::default();
        punishes.entries.insert(
            7,
            PunishEntry {
                times: 5,
                end: UnixMillis(0),
            },
        );
        punishes.last_refresh = NOW;

        punish(&mut punishes, &rows(), 7, NOW, rules);

        assert_eq!(ban_end(&punishes, 7, NOW), Some(after(NOW, 1800)));
    }

    #[test]
    fn bans_clear_at_the_daily_reset() {
        let mut punishes = MatchPunish::default();
        let rules = DailyRules::default();
        punish(&mut punishes, &rows(), 7, NOW, rules);
        punish(&mut punishes, &rows(), 7, NOW, rules);

        refresh(&mut punishes, UnixMillis(NOW.0 + 12 * HOUR_MS), rules);
        assert_eq!(punishes.entries.len(), 1);
        refresh(&mut punishes, UnixMillis(NOW.0 + 17 * HOUR_MS), rules);

        assert!(punishes.entries.is_empty());
    }

    #[test]
    fn a_ban_still_running_at_the_reset_keeps_its_end() {
        let rows = Table::from_rows(
            "punishes",
            vec![MatchPunishRow {
                times: 1,
                punish_secs: 86_400,
            }],
        )
        .unwrap();
        let mut punishes = MatchPunish::default();
        let rules = DailyRules::default();
        punish(&mut punishes, &rows, 7, NOW, rules);
        let next_day = UnixMillis(NOW.0 + 17 * HOUR_MS);

        refresh(&mut punishes, next_day, rules);

        assert_eq!(ban_end(&punishes, 7, next_day), Some(after(NOW, 86_400)));
        assert_eq!(punishes.entries[&7].times, 0);
    }
}
