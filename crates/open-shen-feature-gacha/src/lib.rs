//! Wishes: banners run by operator calendar entries, pity and rolls, the wish request and history.

pub mod banner;
mod card;
mod handlers;
pub mod history;
pub mod proto;
pub mod roll;
mod save;
pub mod state;
#[cfg(test)]
mod testing;
pub mod types;
mod wish;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};

pub use banner::{
    BannerWindows, RawBannerEntry, ReloadError, apply_banner_windows, check_reload, reload_banners,
};
pub use history::{AppendGachaRecords, IssueAuthkey, on_authkey_issued};
pub use save::GACHA;

use crate::banner::BannerSet;
use crate::state::GachaState;

/// Official's gacha feature switches, from the game config; absent means all off.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct GachaRules {
    /// Official `isGeneralGachaRestrictEnabled`: each type's daily limit in `GachaRestrictConfigData`.
    pub general_restrict: bool,
}

/// The game's burst rank; a test pins it to its table.
const RANK_GACHA: LoginRank = LoginRank(1900);

pub const PLUGIN: Plugin = Plugin {
    name: "feature-gacha",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.persist(GACHA);
    r.init_world(init);
    r.on_player(PlayerPhase::Spawned, on_spawned);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_request(handlers::on_get_gacha_info);
    r.on_request(wish::on_do_gacha);
    r.on_request(handlers::on_gacha_wish);
    r.on_notify(handlers::on_gacha_open_wish);
    r.on_notify(history::on_get_authkey);
    r.login_notify(RANK_GACHA, handlers::notify_simple_info);
}

/// No banner opens until the game applies the calendar's entries.
fn init(world: &mut World, init: &WorldInit) {
    world.insert_resource(BannerSet::build(init.data.clone()));
    world.insert_resource(BannerWindows::default());
}

/// A first spawn draws the random the first `DoGachaReq` must echo.
fn on_spawned(world: &mut World, player: Entity) {
    let random = world.resource_mut::<WorldRng>().next_u32();
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<GachaState>().or_default().into_mut();
    if state.random == 0 {
        state.random = random;
    }
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }
    let now = world.resource::<WallClock>().now();
    if let Some(mut state) = world.get_mut::<GachaState>(event.player) {
        state.daily.day_start = now;
        state.daily.times = 0;
        for record in state.records.values_mut() {
            record.schedule_daily = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;

    use super::*;
    use crate::state::GachaRecord;
    use crate::testing::*;
    use crate::types::{GachaType, PityKey};

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!(
            "pub const RANK_GACHA: LoginRank = LoginRank({});",
            RANK_GACHA.0
        );
        assert!(burst.contains(&line), "{line}");
    }

    #[test]
    fn a_spawned_player_has_a_random_to_echo() {
        let harness = Harness::new(CHARACTER);

        assert_ne!(harness.random(), 0);
    }

    #[test]
    fn the_daily_refresh_clears_the_daily_counts() {
        let mut harness = Harness::new(CHARACTER);
        let player = harness.player;
        let mut state = harness.world.get_mut::<GachaState>(player).unwrap();
        state.daily.times = 20;
        let record = GachaRecord {
            schedule_daily: 20,
            ..GachaRecord::default()
        };
        state.records.insert(PityKey(GachaType::Standard), record);

        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, player, refresh);
        harness.settle();

        let daily = harness.state().daily;
        assert_eq!((daily.times, daily.day_start), (0, NOW));
        let record = &harness.state().records[&PityKey(GachaType::Standard)];
        assert_eq!(record.schedule_daily, 0);
    }
}
