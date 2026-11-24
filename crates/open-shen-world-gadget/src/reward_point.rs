//! Official `PlayerWorld`'s reward points: who may still take a reward, past its group's unload.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, GroupId, Uid};
use tracing::debug;

use crate::gadget::now_s;

/// Seconds a point holds its remaining takers, official `getMpRewardReservedTime`.
const RESERVED_TIME: &str = "CONST_VALUE_MP_REWARD_RESERVED_TIME_CONFIG";

/// Official `reward_point_map_`, by group and config id; never saved, as official.
#[derive(Resource, Debug, Default)]
pub struct RewardPoints(BTreeMap<(GroupId, ConfigId), RewardPoint>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewardPoint {
    /// Unix seconds.
    pub create_time: u32,
    pub qualify: BTreeSet<Uid>,
    pub remain: BTreeSet<Uid>,
}

impl RewardPoints {
    pub fn get(&self, group_id: GroupId, config_id: ConfigId) -> Option<&RewardPoint> {
        self.0.get(&(group_id, config_id))
    }

    /// Official `onCreateRewardPoint`: every qualified player still to take it.
    pub fn create(&mut self, key: (GroupId, ConfigId), qualify: &BTreeSet<Uid>, now: u32) {
        let point = RewardPoint {
            create_time: now,
            qualify: qualify.clone(),
            remain: qualify.clone(),
        };
        self.0.insert(key, point);
    }

    /// Official `onInteractRewardPoint`.
    pub fn interact(&mut self, key: (GroupId, ConfigId), uid: Uid) {
        match self.0.get_mut(&key) {
            Some(point) => _ = point.remain.remove(&uid),
            None => debug!("no reward point {key:?} for {uid} to take"),
        }
    }

    /// Official `onDestroyRewardPoint`.
    pub fn destroy(&mut self, key: (GroupId, ConfigId)) {
        self.0.remove(&key);
    }

    /// Official `getRewardPointLatestReservedTimeForPlayer`: 0 once nothing holds `uid`.
    pub fn latest_reserved_time(&self, uid: Uid, reserved: u32, now: u32) -> u32 {
        let held = self.0.values().filter(|point| point.remain.contains(&uid));
        let ends = held.map(|point| point.create_time.saturating_add(reserved));

        ends.filter(|end| *end > now).max().unwrap_or(0)
    }
}

/// When the last reward point `uid` may still take stops holding them, 0 for none.
pub fn latest_reserved_time(world: &World, uid: Uid) -> u32 {
    let data = &world.resource::<GameData>().0;
    let reserved = data.item().const_values.u32(RESERVED_TIME).unwrap_or(0);
    let Some(points) = world.get_resource::<RewardPoints>() else {
        return 0;
    };

    points.latest_reserved_time(uid, reserved, now_s(world))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: (GroupId, ConfigId) = (GroupId(133002369), ConfigId(369006));
    const HOST: Uid = Uid(1);
    const GUEST: Uid = Uid(2);

    #[test]
    fn a_point_reserves_its_remaining_players_until_the_reserved_time() {
        let mut points = RewardPoints::default();
        points.create(KEY, &BTreeSet::from([HOST, GUEST]), 100);
        points.create((KEY.0, ConfigId(1)), &BTreeSet::from([GUEST]), 110);

        points.interact(KEY, HOST);

        assert_eq!(points.latest_reserved_time(HOST, 30, 120), 0);
        assert_eq!(points.latest_reserved_time(GUEST, 30, 120), 140);
        assert_eq!(points.latest_reserved_time(GUEST, 30, 140), 0);
        let point = points.get(KEY.0, KEY.1).unwrap();
        assert_eq!(point.qualify, BTreeSet::from([HOST, GUEST]));
        assert_eq!(point.remain, BTreeSet::from([GUEST]));

        points.destroy((KEY.0, ConfigId(1)));
        assert_eq!(points.latest_reserved_time(GUEST, 30, 120), 130);
    }

    #[test]
    fn taking_or_destroying_an_unknown_point_changes_nothing() {
        let mut points = RewardPoints::default();

        points.interact(KEY, HOST);
        points.destroy(KEY);

        assert!(points.get(KEY.0, KEY.1).is_none());
    }
}
