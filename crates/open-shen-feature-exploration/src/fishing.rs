//! The fishing record, official `PlayerFishingComp`; the catch and its reward are the fish pool's.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::PlayerFishingDataNotify;
use open_shen_types::ItemId;

use crate::send_to;

/// The rod the client preselects next time.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FishingRecord {
    pub last_rod: ItemId,
}

/// Official `setLastFishRod`, called by the seam's `FishCastRodReq`; notifies only on a change.
pub fn set_last_rod(world: &mut World, player: Entity, rod: ItemId) {
    let mut entity = world.entity_mut(player);
    let mut record = entity.entry::<FishingRecord>().or_default().into_mut();
    if record.last_rod == rod {
        return;
    }
    record.last_rod = rod;

    notify_all(world, player);
}

/// Official `notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let record = world
        .get::<FishingRecord>(player)
        .copied()
        .unwrap_or_default();
    let notify = PlayerFishingDataNotify {
        last_fish_rod_id: record.last_rod.0,
        ..PlayerFishingDataNotify::default()
    };
    send_to(world, player, notify);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const ROD: ItemId = ItemId(150001);

    fn notify(rod: ItemId) -> PlayerFishingDataNotify {
        PlayerFishingDataNotify {
            last_fish_rod_id: rod.0,
            ..PlayerFishingDataNotify::default()
        }
    }

    #[test]
    fn a_new_rod_is_kept_and_sent() {
        let mut harness = Harness::new();
        let player = harness.player;

        set_last_rod(&mut harness.world, player, ROD);

        let record = harness.world.get::<FishingRecord>(player).copied();
        assert_eq!(record.map(|record| record.last_rod), Some(ROD));
        assert_eq!(harness.sent_of::<PlayerFishingDataNotify>(), [notify(ROD)]);
    }

    #[test]
    fn the_same_rod_again_sends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_last_rod(&mut harness.world, player, ROD);
        harness.sent();

        set_last_rod(&mut harness.world, player, ROD);

        assert!(harness.sent_of::<PlayerFishingDataNotify>().is_empty());
    }

    #[test]
    fn the_data_notify_carries_rod_0_before_any_cast() {
        let mut harness = Harness::new();
        let player = harness.player;

        notify_all(&mut harness.world, player);

        assert_eq!(
            harness.sent_of::<PlayerFishingDataNotify>(),
            [notify(ItemId(0))]
        );
    }
}
