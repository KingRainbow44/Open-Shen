//! The world owner's env animal zone counts, official `SceneEnvAnimalCompBin`, and their save.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{SceneId, TimeZone, UnixMillis};
use open_shen_world_group::load::RefreshZone;
use open_shen_world_scene::scene::SceneRoot;

use crate::proto::{EnvAnimalZonesCompBin, EnvZonePartBin, SceneEnvAnimalPartBin};
use crate::scene_env_animal::ZoneCount;

/// Official `getTimeOffsetSec`: the login check's day turns at 4 am.
const DAY_START_MS: i64 = 4 * 3_600_000;

pub const ENV_ANIMAL_ZONES: PersistEntry = PersistEntry {
    tag: "world-gadget/env-animals",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<EnvAnimalZones>,
    save,
    load,
};

/// On the world owner: each big world scene's counts by zone file index.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvAnimalZones(pub(crate) BTreeMap<SceneId, BTreeMap<usize, ZoneCount>>);

/// Runs `change` on `scene`'s counts; `None` without its owner, who is only marked on a change.
pub(crate) fn with_scene_zones<R>(
    world: &mut World,
    scene: Entity,
    change: impl FnOnce(&mut BTreeMap<usize, ZoneCount>) -> R,
) -> Option<R> {
    let root = world.get::<SceneRoot>(scene)?;
    let scene_id = root.id;
    let owner = world.resource::<PlayerIndex>().get(root.owner)?;
    let mut owner = world.get_entity_mut(owner).ok()?;
    let mut held = owner.entry::<EnvAnimalZones>().or_default().into_mut();

    let counts = held
        .bypass_change_detection()
        .0
        .entry(scene_id)
        .or_default();
    let before = counts.clone();
    let result = change(counts);
    let changed = *counts != before;
    if changed {
        held.set_changed();
    }

    Some(result)
}

/// Official `fromBin`'s day check, but only a login on a later day clears every count.
pub fn reset_env_animal_zones(
    world: &mut World,
    player: Entity,
    last: UnixMillis,
    now: UnixMillis,
) {
    let zone = world
        .get_resource::<RefreshZone>()
        .map_or_else(TimeZone::default, |zone| zone.timezone);
    if zone.local_day(last, DAY_START_MS) >= zone.local_day(now, DAY_START_MS) {
        return;
    }
    if world
        .get::<EnvAnimalZones>(player)
        .is_some_and(|zones| !zones.0.is_empty())
    {
        world.entity_mut(player).insert(EnvAnimalZones::default());
    }
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let zones = cx
        .root()
        .get::<EnvAnimalZones>()
        .cloned()
        .unwrap_or_default();
    to_bin(&zones).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let zones = from_bin(EnvAnimalZonesCompBin::decode(bytes)?);
    let root = cx.root();
    cx.world().entity_mut(root).insert(zones);
    Ok(())
}

fn to_bin(zones: &EnvAnimalZones) -> EnvAnimalZonesCompBin {
    let scene_bin = |counts: &BTreeMap<usize, ZoneCount>| SceneEnvAnimalPartBin {
        zone_info_map: counts
            .iter()
            .map(|(&index, count)| (index as u32, zone_bin(count)))
            .collect(),
        ..SceneEnvAnimalPartBin::default()
    };
    EnvAnimalZonesCompBin {
        scenes: zones
            .0
            .iter()
            .map(|(scene, counts)| (scene.0, scene_bin(counts)))
            .collect(),
        ..EnvAnimalZonesCompBin::default()
    }
}

fn zone_bin(count: &ZoneCount) -> EnvZonePartBin {
    EnvZonePartBin {
        last_refresh_time: u32::try_from(count.last_refresh_s).unwrap_or(u32::MAX),
        animal_num: count.animals,
        ..EnvZonePartBin::default()
    }
}

fn from_bin(bin: EnvAnimalZonesCompBin) -> EnvAnimalZones {
    let counts = |part: SceneEnvAnimalPartBin| {
        part.zone_info_map
            .into_iter()
            .map(|(index, zone)| {
                let count = ZoneCount {
                    last_refresh_s: u64::from(zone.last_refresh_time),
                    animals: zone.animal_num,
                };
                (index as usize, count)
            })
            .collect()
    };
    EnvAnimalZones(
        bin.scenes
            .into_iter()
            .map(|(scene, part)| (SceneId(scene), counts(part)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 86_400_000;
    const HOUR_MS: u64 = 3_600_000;

    fn counts() -> EnvAnimalZones {
        let zone = |last_refresh_s, animals| ZoneCount {
            last_refresh_s,
            animals,
        };
        let big_world =
            BTreeMap::from([(0, zone(1_700_000_000, 3)), (165, zone(1_700_000_600, 0))]);
        let other = BTreeMap::from([(7, zone(0, 1))]);
        EnvAnimalZones(BTreeMap::from([
            (SceneId(3), big_world),
            (SceneId(9), other),
        ]))
    }

    #[test]
    fn zone_counts_round_trip_through_the_save_part() {
        let zones = counts();
        let mut bytes = Vec::new();
        to_bin(&zones).encode(&mut bytes);

        let decoded = from_bin(EnvAnimalZonesCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(decoded, zones);
        let bin = to_bin(&zones);
        assert_eq!(
            bin.scenes[&3].zone_info_map[&165].last_refresh_time,
            1_700_000_600
        );
        assert_eq!(bin.scenes[&3].zone_info_map[&0].animal_num, 3);
    }

    fn reset_after(last: u64, now: u64) -> EnvAnimalZones {
        let mut world = World::new();
        let player = world.spawn(counts()).id();
        reset_env_animal_zones(&mut world, player, UnixMillis(last), UnixMillis(now));
        world.get::<EnvAnimalZones>(player).cloned().unwrap()
    }

    #[test]
    fn a_login_on_another_day_from_four_in_the_morning_clears_every_count() {
        let day = 20_000 * DAY_MS;

        assert_eq!(reset_after(day + 5 * HOUR_MS, day + 23 * HOUR_MS), counts());
        assert_eq!(reset_after(day + 5 * HOUR_MS, day + 27 * HOUR_MS), counts());
        assert_eq!(
            reset_after(day + 3 * HOUR_MS, day + 5 * HOUR_MS),
            EnvAnimalZones::default()
        );
        assert_eq!(reset_after(0, day), EnvAnimalZones::default());
    }

    #[test]
    fn a_relog_after_a_rewind_to_an_earlier_day_keeps_every_count() {
        let day = 20_000 * DAY_MS;

        assert_eq!(reset_after(day + 29 * HOUR_MS, day + 5 * HOUR_MS), counts());
        assert_eq!(reset_after(day + 9 * DAY_MS, day + 5 * HOUR_MS), counts());
    }
}
