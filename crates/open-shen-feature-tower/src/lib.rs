//! The Spiral Abyss, player side: schedules, floor records, stars, rewards and team setup.

mod handlers;
pub mod mirror;
mod persist;
pub mod progress;
pub mod proto;
pub mod record;
pub mod reward;
pub mod schedule;
pub mod settle;
pub mod skip;
pub mod team;
#[cfg(test)]
mod testing;
mod watchers;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};

/// Official `OPEN_STATE_TOWER`; the 7.2 open state table has no row for it.
pub const OPEN_STATE: OpenStateId = OpenStateId(42);

/// The game's burst rank; a test pins it to its table.
const RANK_TOWER: LoginRank = LoginRank(2600);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerScheduleId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerFloorId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TowerBuffId(pub u32);

/// Bit i set means star condition i + 1 of that level was met; 0b111 is three stars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StarMask(pub u8);

impl StarMask {
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// The met conditions, 1-based, as the client's `satisfied_cond_list`.
    pub fn conds(self) -> Vec<u32> {
        (0..8)
            .filter(|bit| self.0 & (1 << bit) != 0)
            .map(|bit| bit + 1)
            .collect()
    }
}

pub const PLUGIN: Plugin = Plugin {
    name: "feature-tower",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::TOWER);
    r.init_world(|world, _| watchers::install_refreshes(world));
    r.on_player(PlayerPhase::Spawned, record::on_spawned);
    r.on_player(PlayerPhase::Login, record::on_login);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_request(handlers::on_all_data);
    r.on_request(handlers::on_record_handbook);
    r.on_request(team::on_team_select);
    r.on_request(progress::on_buff_select);
    r.on_request(progress::on_surrender);
    r.on_request(reward::on_floor_star_reward);
    r.login_notify(RANK_TOWER, handlers::notify_brief);
}

/// Official `onOpenStateChangeEvent` and `onDailyRefresh`: both run `checkAndRefresh`.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let refresh = match event.kind {
        PlayerEventKind::OpenStateChanged { id, value } => id == OPEN_STATE && value != 0,
        PlayerEventKind::DailyRefresh { .. } => true,
        _ => false,
    };
    if refresh {
        record::check_and_refresh(world, event.player);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::open_state;
    use open_shen_proto::game::TowerBriefDataNotify;

    use super::*;
    use crate::record::TowerRecords;
    use crate::testing::*;

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        let line = format!(
            "pub const RANK_TOWER: LoginRank = LoginRank({});",
            RANK_TOWER.0
        );
        assert!(burst.contains(&line), "{line}");
    }

    #[test]
    fn opening_the_tower_starts_its_schedule_with_a_brief() {
        let mut harness = Harness::new();
        harness.close_tower();
        let player = harness.player;
        harness.world.entity_mut(player).remove::<TowerRecords>();

        open_state::set(&mut harness.world, player, OPEN_STATE, 1);
        harness.settle();

        let records = harness.world.get::<TowerRecords>(player).unwrap();
        assert_eq!(records.schedule, Some(TowerScheduleId(SCHEDULE)));
        assert_eq!(harness.sent_of::<TowerBriefDataNotify>().len(), 1);
    }

    #[test]
    fn a_star_mask_lists_its_conditions_from_one() {
        assert_eq!(StarMask(0b101).conds(), [1, 3]);
        assert_eq!(StarMask(0b111).count(), 3);
        assert!(StarMask::default().conds().is_empty());
    }
}
