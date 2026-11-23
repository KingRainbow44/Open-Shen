//! Death zones, the zone half of official `PlayerRegionalPlayComp`: which zones are open.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DeathZoneInfo, DeathZoneInfoNotify};
use open_shen_resources::ExplorationTables;
use open_shen_types::GroupId;
use tracing::debug;

/// Zone id to `is_open`; scripts read and switch the world owner's.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DeathZones(pub BTreeMap<u32, bool>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Unchanged,
    Changed,
}

/// Official `findDeathZoneIdByGroupId`; the load refuses a group two zones list.
pub fn zone_of_group(tables: &ExplorationTables, group: GroupId) -> Option<u32> {
    let mut zones = tables.death_zones.iter();
    zones
        .find(|zone| zone.group_list.contains(&group))
        .map(|zone| zone.id)
}

/// Official `findDeathZoneData`: `None` for a zone the owner's map lacks.
pub fn is_open(world: &World, owner: Entity, zone_id: u32) -> Option<bool> {
    world.get::<DeathZones>(owner)?.0.get(&zone_id).copied()
}

/// Official `setDeathZoneSwitch` without the plays; `None` for a zone the config or map lacks.
pub fn set_switch(world: &mut World, owner: Entity, zone_id: u32, is_open: bool) -> Option<Switch> {
    let data = world.resource::<GameData>().0.clone();
    if !data.exploration().death_zones.contains(zone_id) {
        debug!("death zone {zone_id} has no config, not switched");
        return None;
    }
    let Some(held) = self::is_open(world, owner, zone_id) else {
        debug!("death zone {zone_id} is not in the owner's map, not switched");
        return None;
    };
    if held == is_open {
        return Some(Switch::Unchanged);
    }

    if let Some(mut zones) = world.get_mut::<DeathZones>(owner) {
        zones.0.insert(zone_id, is_open);
    }
    let notify = world_notify(world, owner);
    send(world, Recipient::World { except: None }, notify);

    Some(Switch::Changed)
}

/// Official `tryInitDeathZoneData`, in the owner's own world: a missing zone starts at its default.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if uid != Some(world.resource::<WorldOwner>().uid) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let held = world.get::<DeathZones>(player).cloned().unwrap_or_default();
    let mut seeded = held.clone();
    for zone in data.exploration().death_zones.iter() {
        seeded.0.entry(zone.id).or_insert(zone.is_default_open);
    }
    if seeded != held {
        world.entity_mut(player).insert(seeded);
    }
}

/// Official `fillDeathZoneDataNotify`, for the seam to send on each scene entry and world join.
pub fn world_notify(world: &World, owner: Entity) -> DeathZoneInfoNotify {
    let zones = world.get::<DeathZones>(owner).map(|zones| &zones.0);
    let info = |(&id, &is_open): (&u32, &bool)| DeathZoneInfo {
        id,
        is_open,
        ..DeathZoneInfo::default()
    };

    DeathZoneInfoNotify {
        death_zone_info_list: zones.into_iter().flatten().map(info).collect(),
        ..DeathZoneInfoNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;
    use crate::testing::{CLOSED_ZONE, Harness, OPEN_ZONE, ZONE_GROUP};

    fn zones(harness: &Harness) -> Vec<(u32, bool)> {
        let zones = harness.world.get::<DeathZones>(harness.player).unwrap();
        zones
            .0
            .iter()
            .map(|(&id, &is_open)| (id, is_open))
            .collect()
    }

    fn listed(notify: &DeathZoneInfoNotify) -> Vec<(u32, bool)> {
        let infos = notify.death_zone_info_list.iter();
        infos.map(|info| (info.id, info.is_open)).collect()
    }

    #[test]
    fn the_owner_starts_with_each_zone_at_its_default() {
        let harness = Harness::new();

        assert_eq!(zones(&harness), [(OPEN_ZONE, true), (CLOSED_ZONE, false)]);
    }

    #[test]
    fn a_held_zone_keeps_its_state_and_a_missing_one_is_added_at_login() {
        let mut harness = Harness::new();
        let held = DeathZones(BTreeMap::from([(OPEN_ZONE, false), (1, true)]));
        harness.world.entity_mut(harness.player).insert(held);

        harness.relogin();

        let expected = [(1, true), (OPEN_ZONE, false), (CLOSED_ZONE, false)];
        assert_eq!(zones(&harness), expected);
    }

    #[test]
    fn a_guest_in_the_owners_world_is_not_seeded() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));

        on_login(&mut harness.world, guest);

        assert!(harness.world.get::<DeathZones>(guest).is_none());
    }

    #[test]
    fn a_switch_tells_the_world_once_and_a_repeat_changes_nothing() {
        let mut harness = Harness::new();
        let owner = harness.player;

        let switched = set_switch(&mut harness.world, owner, OPEN_ZONE, false);
        let [notify] = &harness.sent_of::<DeathZoneInfoNotify>()[..] else {
            panic!("one notify expected");
        };
        let repeated = set_switch(&mut harness.world, owner, OPEN_ZONE, false);

        assert_eq!(switched, Some(Switch::Changed));
        assert_eq!(listed(notify), [(OPEN_ZONE, false), (CLOSED_ZONE, false)]);
        assert_eq!(repeated, Some(Switch::Unchanged));
        assert!(harness.sent_of::<DeathZoneInfoNotify>().is_empty());
        assert_eq!(is_open(&harness.world, owner, OPEN_ZONE), Some(false));
    }

    #[test]
    fn a_zone_the_config_or_the_owners_map_lacks_is_refused() {
        let mut harness = Harness::new();
        let owner = harness.player;
        let held = DeathZones(BTreeMap::from([(OPEN_ZONE, true), (1, true)]));
        harness.world.entity_mut(owner).insert(held);

        let unconfigured = set_switch(&mut harness.world, owner, 1, false);
        let unheld = set_switch(&mut harness.world, owner, CLOSED_ZONE, true);

        assert_eq!((unconfigured, unheld), (None, None));
        assert!(harness.sent_of::<DeathZoneInfoNotify>().is_empty());
        assert_eq!(is_open(&harness.world, owner, 1), Some(true));
        assert_eq!(is_open(&harness.world, owner, CLOSED_ZONE), None);
    }

    #[test]
    fn zone_of_group_reads_the_group_lists() {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let tables = data.exploration();

        assert_eq!(zone_of_group(tables, ZONE_GROUP), Some(OPEN_ZONE));
        assert_eq!(zone_of_group(tables, GroupId(1)), None);
    }

    #[test]
    fn the_world_notify_lists_the_owners_map_and_nothing_for_a_player_without_one() {
        let mut harness = Harness::new();

        let notify = world_notify(&harness.world, harness.player);
        let stranger = harness.world.spawn_empty().id();
        let empty = world_notify(&harness.world, stranger);

        assert_eq!(listed(&notify), [(OPEN_ZONE, true), (CLOSED_ZONE, false)]);
        assert!(empty.death_zone_info_list.is_empty());
    }
}
