//! Item cooldowns, official `PlayerItemComp` `item_cd_map_`, counted in the player's game time.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ItemCdGroupTimeNotify;

/// Cooldown group to the player time in ms it ends at.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemCooldowns(pub(crate) BTreeMap<u32, u64>);

fn player_time_ms(world: &World, player: Entity) -> u64 {
    world
        .get::<PausableClock>(player)
        .map_or(0, PausableClock::now_ms)
}

/// Official `isItemInCd`; group 0 has no cooldown.
pub(super) fn in_cooldown(world: &World, player: Entity, group: u32) -> bool {
    let now = player_time_ms(world, player);
    world
        .get::<ItemCooldowns>(player)
        .and_then(|cooldowns| cooldowns.0.get(&group))
        .is_some_and(|&end| now < end)
}

/// Official `updateItemCd`: starts the group's cooldown and sends it at once.
pub(super) fn start(world: &mut World, player: Entity, group: u32, secs: u32) {
    if group == 0 || secs == 0 {
        return;
    }
    let end = player_time_ms(world, player).saturating_add(u64::from(secs) * 1000);
    let mut cooldowns = world.entity_mut(player);
    let mut cooldowns = cooldowns.entry::<ItemCooldowns>().or_default().into_mut();
    cooldowns.0.insert(group, end);

    send_cooldowns(world, player, BTreeMap::from([(group, end)]));
}

/// Official `notifyAllItemCd`: drops the ended ones, then sends the rest, even none.
pub fn notify_all_cooldowns(world: &mut World, player: Entity) {
    let now = player_time_ms(world, player);
    let mut left = BTreeMap::new();
    if let Some(mut cooldowns) = world.get_mut::<ItemCooldowns>(player) {
        cooldowns.0.retain(|_, end| now < *end);
        left = cooldowns.0.clone();
    }

    send_cooldowns(world, player, left);
}

fn send_cooldowns(world: &mut World, player: Entity, item_cd_map: BTreeMap<u32, u64>) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = ItemCdGroupTimeNotify {
        item_cd_map,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}
