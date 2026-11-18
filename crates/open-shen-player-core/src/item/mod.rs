//! Items: weapon entities, granting them, the store notifies and the items save part.

mod equipment;
mod grant;
mod notify;
mod persist;

use open_shen_ecs::prelude::*;

pub use equipment::{EquipInit, EquipLock, ItemError, Weapon};
pub use grant::{GrantReport, ObtainedItem, grant_equipment};
pub use notify::{item_proto, notify_all};
pub use persist::ITEMS;

/// The game's `RANK_ITEM`; a test pins it to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(400);

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(ITEMS);
    registrar.on_player(PlayerPhase::Spawned, equipment::write_summaries);
    registrar.login_notify(BURST_RANK, notify_all);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_s_item_rank() {
        let burst = include_str!("../../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_ITEM: LoginRank = LoginRank(400);"));
        assert_eq!(BURST_RANK, LoginRank(400));
    }
}
