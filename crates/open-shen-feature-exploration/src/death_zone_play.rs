//! Official `DeathZoneRegionalPlay`: the play an open death zone starts, and its erosion timer.

use open_shen_ecs::prelude::*;
use open_shen_resources::{RegionalPlayConfig, RegionalPlayType, RegionalPlayVarType};
use tracing::debug;

use crate::death_zone::{self, Erosion};
use crate::regional_play::{self, PlayGroups};

/// The play config's `erosionLevelSGV`; 3.4 and 7.2 leave its `erosionSGV` commented out.
pub const EROSION_LEVEL_SGV: &str = "SGV_DeathZone_ErosionLevel";

/// Official `defaultConfigID`, which the death zone play config never sets.
const OUTSIDE_LEVEL: u32 = 0;

const BASE: RegionalPlayVarType = RegionalPlayVarType::DeathZoneBaseErosion;
const EXTRA: RegionalPlayVarType = RegionalPlayVarType::DeathZoneExtraErosion;

/// On a player holding the play outside an open zone, as it wears off; runtime only.
#[derive(Component)]
pub(crate) struct Outside;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Official `tryStartDeathZone`: in an open zone with no play held.
    Start,
    /// Official `checkCanDestory` on a polygon change.
    End,
    /// Official `onTimer`, with `checkIsInRegion` folded in for a zone switched meanwhile.
    Tick,
    Idle,
}

/// What official `checkSpecialIsInRegion` and the held play's vars say about the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayState {
    pub held: bool,
    pub in_region: bool,
    pub extra: f32,
    pub init_extra: f32,
}

/// Official `onChangePolygon` and `tryStartDeathZone`: a held play ends once worn off outside.
pub fn step(state: PlayState, polygon_changed: bool) -> Step {
    if !state.held {
        return match state.in_region {
            true => Step::Start,
            false => Step::Idle,
        };
    }

    let worn_off = (state.init_extra - state.extra).abs() <= f32::EPSILON;
    if polygon_changed && !state.in_region && worn_off {
        return Step::End;
    }
    Step::Tick
}

/// Official `updateExtraErosionVarOnTimer`: the zone's rate inside, `defaultConfigID`'s outside.
pub fn timer_extra(
    in_region: bool,
    zone: Option<Erosion>,
    outside: Option<Erosion>,
    (base, extra, limit): (f32, f32, f32),
) -> Option<f32> {
    let erosion = match in_region {
        true => zone,
        false => outside,
    }?;

    Some(death_zone::extra_erosion_tick(
        erosion.rate,
        base,
        extra,
        limit,
        false,
    ))
}

/// Official `updateErosionSGV`'s level: the total over `getDeathZonePerLevelErosion`, floored.
pub fn erosion_level(in_region: bool, base: f32, extra: f32, per_level: f32) -> Option<f32> {
    if per_level <= 0.0 {
        return None;
    }

    let total = match in_region {
        true => base + extra,
        false => extra,
    };
    Some((total / per_level).floor())
}

/// Official `onChangePolygon` and the play's timer, once a polygon check; a changed level SGV.
pub fn on_check(
    world: &mut World,
    player: Entity,
    zone: u32,
    polygon_changed: bool,
    attach: impl FnOnce(&mut World, PlayGroups),
    detach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let (play, extra_row) = tables.regional_plays.of_var(EXTRA)?;
    if play.play_type != RegionalPlayType::DeathZone {
        return None;
    }
    let in_region = zone != 0 && owner_has_open(world, zone);
    let before = erosion_vars(world, player);
    let state = PlayState {
        held: regional_play::is_held(world, player, play),
        in_region,
        extra: before.1,
        init_extra: extra_row.init_value,
    };

    let limits = &data.item().const_values;
    let limit = limits.u32_at(death_zone::EROSION_LIMIT, 0).unwrap_or(0) as f32;
    let next = step(state, polygon_changed);
    match next {
        Step::Idle => return None,
        Step::End => {
            world.entity_mut(player).remove::<Outside>();
            regional_play::disable(world, player, play, detach);
            return None;
        }
        Step::Start => {
            regional_play::enable(world, player, play, attach);
            update_base(world, player, zone, limit);
        }
        Step::Tick => {
            if in_region {
                update_base(world, player, zone, limit);
            }
            tick_extra(world, player, play, zone, in_region, limit);
        }
    }

    match in_region {
        true => world.entity_mut(player).remove::<Outside>(),
        false => world.entity_mut(player).insert(Outside),
    };
    regional_play::send_info(world, player, play);

    let (base, extra) = erosion_vars(world, player);
    if next != Step::Start && (base, extra) == before {
        return None;
    }
    let per_level = limits.u32_at(death_zone::EROSION_LIMIT, 1).unwrap_or(0) as f32;
    erosion_level(in_region, base, extra, per_level)
}

fn erosion_vars(world: &World, player: Entity) -> (f32, f32) {
    let base = regional_play::var_value(world, player, BASE);
    let extra = regional_play::var_value(world, player, EXTRA);
    (base, extra)
}

/// Official `checkSpecialIsInRegion`: the scene owner's map holds the zone open.
fn owner_has_open(world: &World, zone: u32) -> bool {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };

    death_zone::is_open(world, owner, zone) == Some(true)
}

/// Official `updateBaseErosionVar`, inside the zone only.
fn update_base(world: &mut World, player: Entity, zone: u32, limit: f32) {
    let data = world.resource::<GameData>().0.clone();
    let levels = &data.exploration().death_region_levels;
    let config = death_zone::with_configs(world, |zones| {
        death_zone::erosion_config(zones, levels, zone)
    });
    let Some(config) = config else {
        debug!("death zone {zone} has no erosion config, base erosion left");
        return;
    };

    let (base, extra) = erosion_vars(world, player);
    let Some((base, extra)) = death_zone::base_erosion_update(config.base, base, extra, limit)
    else {
        return;
    };
    regional_play::store_var(world, player, BASE, base);
    regional_play::store_var(world, player, EXTRA, extra);
}

fn tick_extra(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    zone: u32,
    in_region: bool,
    limit: f32,
) {
    let data = world.resource::<GameData>().0.clone();
    let levels = &data.exploration().death_region_levels;
    let config = death_zone::with_configs(world, |zones| {
        death_zone::erosion_config(zones, levels, zone)
    });
    let outside = levels.get(OUTSIDE_LEVEL).map(|row| Erosion {
        base: row.base_erosion,
        rate: row.erosion_rate,
    });

    let (base, extra) = erosion_vars(world, player);
    let Some(extra) = timer_extra(in_region, config, outside, (base, extra, limit)) else {
        debug!("{} has no erosion rate for zone {zone}", play.name);
        return;
    };
    regional_play::store_var(world, player, EXTRA, extra);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::RegionalPlayInfoNotify;

    use super::*;
    use crate::testing::{CLOSED_ZONE, Harness, OPEN_ZONE};

    fn check(harness: &mut Harness, zone: u32, changed: bool) -> (Option<f32>, Vec<bool>) {
        let (mut attached, mut detached) = (false, false);
        let level = on_check(
            &mut harness.world,
            harness.player,
            zone,
            changed,
            |_, _| attached = true,
            |_, _| detached = true,
        );

        let groups = [(attached, true), (detached, false)];
        let groups = groups.iter().filter(|(called, _)| *called);
        (level, groups.map(|&(_, on)| on).collect())
    }

    fn enabled_in_region(harness: &mut Harness) -> Vec<(bool, bool)> {
        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let flags = notifies.iter();
        flags
            .map(|notify| (notify.is_enabled, notify.is_in_region))
            .collect()
    }

    fn state(held: bool, in_region: bool, extra: f32) -> PlayState {
        PlayState {
            held,
            in_region,
            extra,
            init_extra: 0.0,
        }
    }

    const ZONE: Erosion = Erosion {
        base: 40.0,
        rate: 1.0,
    };
    const OUTSIDE: Erosion = Erosion {
        base: 0.0,
        rate: -30.0,
    };

    #[test]
    fn an_open_zone_starts_the_play_and_a_closed_one_or_none_does_not() {
        assert_eq!(step(state(false, true, 0.0), true), Step::Start);
        assert_eq!(step(state(false, true, 0.0), false), Step::Start);
        assert_eq!(step(state(false, false, 0.0), true), Step::Idle);
    }

    #[test]
    fn the_play_ends_on_a_polygon_change_outside_once_its_extra_wore_off() {
        assert_eq!(step(state(true, false, 0.0), true), Step::End);
        assert_eq!(step(state(true, false, 0.0), false), Step::Tick);
        assert_eq!(step(state(true, false, 12.0), true), Step::Tick);
        assert_eq!(step(state(true, true, 0.0), true), Step::Tick);
    }

    #[test]
    fn the_timer_grows_the_extra_inside_and_wears_it_off_outside() {
        assert_eq!(
            timer_extra(true, Some(ZONE), Some(OUTSIDE), (40.0, 10.0, 100.0)),
            Some(11.0)
        );
        assert_eq!(
            timer_extra(true, Some(ZONE), Some(OUTSIDE), (40.0, 60.0, 100.0)),
            Some(60.0)
        );
        assert_eq!(
            timer_extra(false, Some(ZONE), Some(OUTSIDE), (40.0, 50.0, 100.0)),
            Some(20.0)
        );
        assert_eq!(
            timer_extra(false, Some(ZONE), Some(OUTSIDE), (40.0, 20.0, 100.0)),
            Some(0.0)
        );
    }

    #[test]
    fn the_timer_does_nothing_without_the_level_row_it_reads() {
        assert_eq!(
            timer_extra(true, None, Some(OUTSIDE), (40.0, 10.0, 100.0)),
            None
        );
        assert_eq!(
            timer_extra(false, Some(ZONE), None, (40.0, 10.0, 100.0)),
            None
        );
    }

    #[test]
    fn the_erosion_level_counts_the_base_only_inside() {
        assert_eq!(erosion_level(true, 40.0, 25.0, 10.0), Some(6.0));
        assert_eq!(erosion_level(false, 40.0, 25.0, 10.0), Some(2.0));
        assert_eq!(erosion_level(true, 40.0, 0.0, 10.0), Some(4.0));
    }

    #[test]
    fn no_erosion_level_without_a_positive_erosion_per_level() {
        assert_eq!(erosion_level(true, 40.0, 25.0, 0.0), None);
    }

    #[test]
    fn walking_into_an_open_zone_starts_the_play_once_with_its_groups() {
        let mut harness = Harness::new();

        let started = check(&mut harness, OPEN_ZONE, true);
        let ticked = check(&mut harness, OPEN_ZONE, false);

        assert_eq!(started, (Some(0.0), vec![true]));
        assert_eq!(ticked, (None, Vec::new()));
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, true), (true, true)]
        );
    }

    #[test]
    fn a_closed_zone_starts_nothing() {
        let mut harness = Harness::new();

        let closed = check(&mut harness, CLOSED_ZONE, true);

        assert_eq!(closed, (None, Vec::new()));
        assert!(enabled_in_region(&mut harness).is_empty());
    }

    #[test]
    fn leaving_the_zone_with_no_extra_ends_the_play_at_once() {
        let mut harness = Harness::new();
        check(&mut harness, OPEN_ZONE, true);
        harness.sent();

        let ended = check(&mut harness, 0, true);
        let idle = check(&mut harness, 0, true);

        assert_eq!(ended, (None, vec![false]));
        assert_eq!(idle, (None, Vec::new()));
        assert_eq!(enabled_in_region(&mut harness), [(false, false)]);
    }

    #[test]
    fn the_play_outlives_its_zone_while_extra_erosion_is_left() {
        let mut harness = Harness::new();
        check(&mut harness, OPEN_ZONE, true);
        regional_play::store_var(&mut harness.world, harness.player, EXTRA, 20.0);
        harness.sent();

        let outside = check(&mut harness, 0, true);

        assert_eq!(outside, (None, Vec::new()));
        assert_eq!(enabled_in_region(&mut harness), [(true, false)]);
    }
}
