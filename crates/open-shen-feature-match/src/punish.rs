//! General match bans for a force quit, and the force quit ban info.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_proto::game::{PlayerGetForceQuitBanInfoReq, PlayerGetForceQuitBanInfoRsp};
use open_shen_resources::{MatchPunishRow, Table};
use open_shen_types::UnixMillis;

/// Force quit counts forgiven per daily reset; the 3.4 value is server-only (079), so all of them.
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

/// Official `matchPunish`, the hook for a play's force quit: one more ban, from now or its end.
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

/// Official `matchPunish` on `player`, the hook each matched play's force quit calls.
pub fn force_quit(world: &mut World, player: Entity, match_id: u32) {
    if world.get_entity(player).is_err() {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();

    let mut punishes = world
        .get::<MatchPunish>(player)
        .cloned()
        .unwrap_or_default();
    punish(
        &mut punishes,
        &data.dungeon().match_punishes,
        match_id,
        now,
        rules,
    );
    world.entity_mut(player).insert(punishes);
}

/// The end of a ban still running at `now`.
pub fn ban_end(punishes: &MatchPunish, match_id: u32, now: UnixMillis) -> Option<UnixMillis> {
    let end = punishes.entries.get(&match_id)?.end;
    (end > now).then_some(end)
}

/// Official `refreshMatchPunish`: each reset crossed forgives `DAILY_RECOVER` force quits.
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

/// The row for the `times`-th force quit, the last row once past the table.
fn punish_time(rows: &Table<MatchPunishRow>, times: u32) -> Duration {
    let row = rows
        .get(times)
        .or_else(|| rows.iter().max_by_key(|row| row.times));
    Duration::from_secs(row.map_or(0, |row| u64::from(row.punish_secs)))
}

/// Official `getMatchId` of the scene owner's running hide and seek play, 0 for none; game-set.
#[derive(Resource, Clone, Copy)]
pub struct HideAndSeekMatch(pub fn(&World, Entity) -> u32);

impl Default for HideAndSeekMatch {
    fn default() -> Self {
        Self(|_, _| 0)
    }
}

/// Official `onPlayerGetForceQuitBanInfoReq`; `expire_time` is the next ban's length, not an end.
pub(crate) fn on_ban_info(
    world: &mut World,
    ctx: &HandlerCtx,
    _: PlayerGetForceQuitBanInfoReq,
) -> PlayerGetForceQuitBanInfoRsp {
    let match_id = (world.resource::<HideAndSeekMatch>().0)(world, ctx.player);
    if match_id == 0 {
        return PlayerGetForceQuitBanInfoRsp::default();
    }

    let punishes = world.get::<MatchPunish>(ctx.player);
    let entry = punishes.and_then(|punishes| punishes.entries.get(&match_id));
    let times = entry.map_or(0, |entry| entry.times);
    let data = world.resource::<GameData>().0.clone();
    let next = punish_time(&data.dungeon().match_punishes, times.saturating_add(1));

    PlayerGetForceQuitBanInfoRsp {
        match_id,
        expire_time: u32::try_from(next.as_secs()).unwrap_or(u32::MAX),
        ..PlayerGetForceQuitBanInfoRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::Table;

    use super::*;
    use crate::testing::{HOST, Harness};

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
    fn each_force_quit_lengthens_the_ban_by_the_next_row() {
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
    fn force_quits_past_the_table_reuse_the_last_row() {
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
    fn a_refresh_at_a_later_clock_holds_until_a_reset_passes_it() {
        let mut punishes = MatchPunish::default();
        let entry = PunishEntry {
            times: 3,
            end: UnixMillis(0),
        };
        punishes.entries.insert(7, entry);
        let later = UnixMillis(NOW.0 + 48 * HOUR_MS);
        punishes.last_refresh = later;
        let rules = DailyRules::default();

        refresh(&mut punishes, NOW, rules);
        let held = punishes.clone();
        refresh(&mut punishes, UnixMillis(later.0 + 24 * HOUR_MS), rules);

        assert_eq!((held.entries[&7].times, held.last_refresh), (3, later));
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

    #[test]
    fn a_force_quit_bans_the_player_from_its_match_and_a_second_lengthens_it() {
        let mut harness = Harness::alone();

        force_quit(&mut harness.world, harness.host, 7);
        assert_eq!(harness.ban_end(7), Some(after(NOW, 60)));
        force_quit(&mut harness.world, harness.host, 7);

        assert_eq!(harness.ban_end(7), Some(after(NOW, 240)));
        assert_eq!(harness.ban_end(8), None);
    }

    fn ban_info(harness: &mut Harness) -> PlayerGetForceQuitBanInfoRsp {
        let ctx = harness.ctx(harness.host, HOST);
        let req = PlayerGetForceQuitBanInfoReq::default();
        on_ban_info(&mut harness.world, &ctx, req)
    }

    #[test]
    fn the_ban_info_names_the_running_match_and_the_length_of_its_next_ban() {
        let mut harness = Harness::alone();
        harness.ban(7, 60);

        harness.world.insert_resource(HideAndSeekMatch(|_, _| 7));
        let banned_once = ban_info(&mut harness);
        harness.world.insert_resource(HideAndSeekMatch(|_, _| 8));
        let never_banned = ban_info(&mut harness);

        let answer = |match_id, expire_time| PlayerGetForceQuitBanInfoRsp {
            match_id,
            expire_time,
            ..PlayerGetForceQuitBanInfoRsp::default()
        };
        assert_eq!(banned_once, answer(7, 180));
        assert_eq!(never_banned, answer(8, 60));
    }

    #[test]
    fn the_ban_info_past_the_table_reads_the_last_row() {
        let mut harness = Harness::alone();
        harness.world.insert_resource(HideAndSeekMatch(|_, _| 7));
        let entry = PunishEntry {
            times: 3,
            end: UnixMillis(0),
        };
        let punishes = MatchPunish {
            entries: BTreeMap::from([(7, entry)]),
            ..MatchPunish::default()
        };
        harness.world.entity_mut(harness.host).insert(punishes);

        assert_eq!(ban_info(&mut harness).expire_time, 1800);
    }

    #[test]
    fn the_ban_info_is_empty_without_a_running_matched_play() {
        let mut harness = Harness::alone();
        harness.ban(7, 60);

        assert_eq!(
            ban_info(&mut harness),
            PlayerGetForceQuitBanInfoRsp::default()
        );
    }
}
