//! The play an open death zone starts, and its erosion timer.

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    RegionalPlayConfig, RegionalPlayType, RegionalPlayVarType, ResourcePack,
};
use tracing::debug;

use crate::open_world::regional_play::death_zone::{self, Erosion};
use crate::open_world::regional_play::{self, PlayGroups};

/// Name of the play config's `erosionLevelSGV`.
///
/// 3.4 and 7.2 leave its `erosionSGV` commented out.
pub const EROSION_LEVEL_SGV: &str = "SGV_DeathZone_ErosionLevel";

/// Level whose row applies outside any zone.
///
/// The play config never overrides it.
const OUTSIDE_LEVEL: u32 = 0;

const BASE: RegionalPlayVarType = RegionalPlayVarType::DeathZoneBaseErosion;
const EXTRA: RegionalPlayVarType = RegionalPlayVarType::DeathZoneExtraErosion;

/// On a player holding the play outside an open zone, as it wears off, runtime only.
#[derive(Component)]
pub(crate) struct Outside;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// In an open zone with no play held.
    Start,
    /// Worn off outside, found on a polygon change or the var write of a tick.
    End,
    /// The play's timer, which also covers a zone switched meanwhile.
    Tick,
    Idle,
}

/// Where the player stands and what the held play's vars say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayState {
    pub held: bool,
    pub in_region: bool,
    pub extra: f32,
    pub init_extra: f32,
    /// Level 0's row is there to wear the extra off outside.
    pub wears_off: bool,
}

/// Picks the next step for a polygon change.
///
/// A held play ends once worn off outside.
pub fn step(state: PlayState) -> Step {
    match (state.held, state.in_region) {
        (false, true) => Step::Start,
        (false, false) => Step::Idle,
        (true, false) if state.worn_off() => Step::End,
        (true, _) => Step::Tick,
    }
}

impl PlayState {
    /// Without level 0's row nothing wears the extra off, so it counts as worn off.
    fn worn_off(&self) -> bool {
        !self.wears_off || (self.init_extra - self.extra).abs() <= f32::EPSILON
    }
}

/// The extra erosion after one tick: the zone's rate inside, the outside level's outside.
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

/// The erosion level: the total over the per-level erosion, floored.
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

/// Runs a polygon check and the play's timer.
///
/// Returns the erosion level when it changed.
pub fn on_check(
    world: &mut World,
    player: Entity,
    zone: u32,
    attach: impl FnOnce(&mut World, PlayGroups),
    detach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    check(world, player, zone, true, attach, detach)
}

/// Runs a polygon check alone, as a scene entry does.
///
/// The timer waits for its tick.
pub fn on_change_polygon(
    world: &mut World,
    player: Entity,
    zone: u32,
    attach: impl FnOnce(&mut World, PlayGroups),
    detach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    check(world, player, zone, false, attach, detach)
}

fn check(
    world: &mut World,
    player: Entity,
    zone: u32,
    timer: bool,
    attach: impl FnOnce(&mut World, PlayGroups),
    detach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    let data = world.resource::<GameData>().0.clone();
    let (play, init_extra) = death_zone_play(&data)?;
    let in_region = in_open_zone(world, zone);
    let before = erosion_vars(world, player);
    let state = play_state(
        world,
        player,
        &data,
        (play, init_extra),
        in_region,
        before.1,
    );

    let limit = erosion_const(&data, 0);
    let next = step(state);
    match next {
        Step::Idle => return None,
        Step::End => {
            end(world, player, play, detach);
            return None;
        }
        Step::Start => {
            regional_play::enable(world, player, play, true, attach);
            update_base(world, player, zone, limit);
        }
        Step::Tick => {
            if in_region {
                update_base(world, player, zone, limit);
            }
            if timer {
                tick_extra(world, player, play, zone, in_region, limit);
            }
        }
    }

    let after = erosion_vars(world, player);
    let level = match next != Step::Start && after == before {
        true => None,
        false => erosion_level(in_region, after.0, after.1, erosion_const(&data, 1)),
    };

    let held = PlayState { held: true, extra: after.1, ..state };
    sync(world, player, play, held, detach);

    level
}

/// Resumes the play on entering a world or room scene at `zone`'s position.
pub fn resume(
    world: &mut World,
    player: Entity,
    zone: u32,
    attach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    let data = world.resource::<GameData>().0.clone();
    let (play, init_extra) = death_zone_play(&data)?;
    let in_region = in_open_zone(world, zone);
    let extra = erosion_vars(world, player).1;
    let state = play_state(world, player, &data, (play, init_extra), in_region, extra);
    if state.held || (!state.in_region && state.worn_off()) {
        return None;
    }

    // enable already reports this side, so notify must not see a flip.
    if !state.in_region {
        world.entity_mut(player).insert(Outside);
    }

    regional_play::enable(world, player, play, state.in_region, attach);
    if state.in_region {
        update_base(world, player, zone, erosion_const(&data, 0));
    }

    notify(world, player, play, state.in_region);

    let (base, extra) = erosion_vars(world, player);

    erosion_level(state.in_region, base, extra, erosion_const(&data, 1))
}

/// Sets every var flagged to reset after respawn back to 0.
pub fn on_reborn_team(
    world: &mut World,
    player: Entity,
    detach: impl FnOnce(&mut World, PlayGroups),
) -> Option<f32> {
    let data = world.resource::<GameData>().0.clone();
    let (play, init_extra) = death_zone_play(&data)?;
    let resets = play.var_list.iter();
    let resets: Vec<_> = resets
        .filter(|row| row.is_can_be_reset_after_respawn)
        .map(|row| row.var_type)
        .collect();
    if resets.is_empty() || !regional_play::is_held(world, player, play) {
        return None;
    }

    for var in resets {
        regional_play::store_var(world, player, var, 0.0);
    }

    let in_region = world.get::<Outside>(player).is_none();
    let (base, extra) = erosion_vars(world, player);
    let state = PlayState {
        held: true,
        in_region,
        extra,
        init_extra,
        wears_off: wears_off(&data),
    };

    sync(world, player, play, state, detach);

    erosion_level(in_region, base, extra, erosion_const(&data, 1))
}

/// The play config's `DeathZone` play and its extra erosion's `initValue`.
fn death_zone_play(data: &ResourcePack) -> Option<(&RegionalPlayConfig, f32)> {
    let (play, extra) = data.exploration().regional_plays.of_var(EXTRA)?;
    (play.play_type == RegionalPlayType::DeathZone).then_some((play, extra.init_value))
}

/// The play's state with its held flag read from the world.
fn play_state(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    (play, init_extra): (&RegionalPlayConfig, f32),
    in_region: bool,
    extra: f32,
) -> PlayState {
    PlayState {
        held: regional_play::is_held(world, player, play),
        in_region,
        extra,
        init_extra,
        wears_off: wears_off(data),
    }
}

fn wears_off(data: &ResourcePack) -> bool {
    let levels = &data.exploration().death_region_levels;
    levels.get(OUTSIDE_LEVEL).is_some()
}

/// `CONST_VALUE_DEATH_ZONE_PARAM`: slot 0 the erosion limit, slot 1 the erosion per level.
fn erosion_const(data: &ResourcePack, slot: usize) -> f32 {
    let limits = &data.item().const_values;
    limits.u32_at(death_zone::EROSION_LIMIT, slot).unwrap_or(0) as f32
}

/// Notifies the play's state, then ends the play once the var write has worn it off.
fn sync(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    state: PlayState,
    detach: impl FnOnce(&mut World, PlayGroups),
) {
    notify(world, player, play, state.in_region);

    if step(state) == Step::End {
        end(world, player, play, detach);
    }
}

/// Reports a side flip, then the play's info.
fn notify(world: &mut World, player: Entity, play: &RegionalPlayConfig, in_region: bool) {
    let was_in_region = world.get::<Outside>(player).is_none();
    match in_region {
        true => world.entity_mut(player).remove::<Outside>(),
        false => world.entity_mut(player).insert(Outside),
    };

    if was_in_region != in_region {
        regional_play::region_changed(world, player, play, in_region);
    }
    regional_play::send_info(world, player, play);
}

fn end(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    detach: impl FnOnce(&mut World, PlayGroups),
) {
    world.entity_mut(player).remove::<Outside>();
    regional_play::disable(world, player, play, detach);
}

fn erosion_vars(world: &World, player: Entity) -> (f32, f32) {
    let base = regional_play::var_value(world, player, BASE);
    let extra = regional_play::var_value(world, player, EXTRA);

    (base, extra)
}

/// Whether the scene owner's map holds the zone open.
fn in_open_zone(world: &World, zone: u32) -> bool {
    if zone == 0 {
        return false;
    }

    let owner = world.resource::<WorldOwner>().uid;
    let Some(owner) = world.resource::<PlayerIndex>().get(owner) else {
        return false;
    };

    death_zone::is_open(world, owner, zone) == Some(true)
}

/// Raises the base erosion, inside the zone only.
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

    let outside = levels
        .get(OUTSIDE_LEVEL)
        .map(|row| Erosion { base: row.base_erosion, rate: row.erosion_rate });

    let (base, held) = erosion_vars(world, player);
    let Some(extra) = timer_extra(in_region, config, outside, (base, held, limit)) else {
        debug!("{} has no erosion rate for zone {zone}", play.name);
        return;
    };

    if extra != held {
        regional_play::store_var(world, player, EXTRA, extra);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::RegionalPlayInfoNotify;

    use super::*;
    use crate::open_world::regional_play::RegionalPlays;
    use crate::testing::{CLOSED_ZONE, Harness, OPEN_ZONE, PLAY_STATUS_SGV};

    fn check(harness: &mut Harness, zone: u32) -> (Option<f32>, Vec<bool>) {
        let (mut attached, mut detached) = (false, false);
        let level = on_check(
            &mut harness.world,
            harness.player,
            zone,
            |_, _| attached = true,
            |_, _| detached = true,
        );

        (level, groups(attached, detached))
    }

    fn changed(harness: &mut Harness, zone: u32) -> (Option<f32>, Vec<bool>) {
        let (mut attached, mut detached) = (false, false);
        let level = on_change_polygon(
            &mut harness.world,
            harness.player,
            zone,
            |_, _| attached = true,
            |_, _| detached = true,
        );

        (level, groups(attached, detached))
    }

    fn resumed(harness: &mut Harness, zone: u32) -> (Option<f32>, Vec<bool>) {
        let mut attached = false;
        let level = resume(&mut harness.world, harness.player, zone, |_, _| {
            attached = true;
        });

        (level, groups(attached, false))
    }

    fn reborn(harness: &mut Harness) -> (Option<f32>, Vec<bool>) {
        let mut detached = false;
        let level = on_reborn_team(&mut harness.world, harness.player, |_, _| detached = true);

        (level, groups(false, detached))
    }

    /// `true` for groups put on, `false` for groups taken off.
    fn groups(attached: bool, detached: bool) -> Vec<bool> {
        let groups = [(attached, true), (detached, false)];
        let groups = groups.iter().filter(|(called, _)| *called);

        groups.map(|&(_, on)| on).collect()
    }

    fn in_zone_with_extra(harness: &mut Harness, extra: f32) {
        check(harness, OPEN_ZONE);
        regional_play::store_var(&mut harness.world, harness.player, EXTRA, extra);
        harness.sent();
    }

    fn extra(harness: &Harness) -> f32 {
        regional_play::var_value(&harness.world, harness.player, EXTRA)
    }

    fn base(harness: &Harness) -> f32 {
        regional_play::var_value(&harness.world, harness.player, BASE)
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
            wears_off: true,
        }
    }

    const ZONE: Erosion = Erosion { base: 40.0, rate: 1.0 };
    const OUTSIDE: Erosion = Erosion { base: 0.0, rate: -30.0 };

    #[test]
    fn an_open_zone_starts_the_play_and_a_closed_one_or_none_does_not() {
        assert_eq!(step(state(false, true, 0.0)), Step::Start);
        assert_eq!(step(state(false, false, 0.0)), Step::Idle);
        assert_eq!(step(state(false, false, 12.0)), Step::Idle);
    }

    #[test]
    fn a_held_play_ends_outside_once_its_extra_wore_off() {
        assert_eq!(step(state(true, false, 0.0)), Step::End);
        assert_eq!(step(state(true, false, 12.0)), Step::Tick);
        assert_eq!(step(state(true, true, 0.0)), Step::Tick);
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

        let started = check(&mut harness, OPEN_ZONE);
        let ticked = check(&mut harness, OPEN_ZONE);

        assert_eq!(started, (Some(4.0), vec![true]));
        assert_eq!(ticked, (Some(4.0), Vec::new()));
        assert_eq!(base(&harness), 40.0);
        assert_eq!(extra(&harness), 1.0);
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, true), (true, true)]
        );
    }

    #[test]
    fn a_closed_zone_starts_nothing() {
        let mut harness = Harness::new();
        let closed = check(&mut harness, CLOSED_ZONE);
        assert_eq!(closed, (None, Vec::new()));
        assert!(enabled_in_region(&mut harness).is_empty());
    }

    #[test]
    fn leaving_the_zone_with_no_extra_ends_the_play_at_once() {
        let mut harness = Harness::new();
        check(&mut harness, OPEN_ZONE);
        harness.sent();

        let ended = check(&mut harness, 0);
        let idle = check(&mut harness, 0);

        assert_eq!(ended, (None, vec![false]));
        assert_eq!(idle, (None, Vec::new()));
        assert_eq!(enabled_in_region(&mut harness), [(false, false)]);
    }

    #[test]
    fn the_play_outlives_its_zone_while_extra_erosion_is_left() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 50.0);

        let outside = check(&mut harness, 0);

        assert_eq!(outside, (Some(2.0), Vec::new()));
        assert_eq!(extra(&harness), 20.0);
        assert_eq!(enabled_in_region(&mut harness), [(true, false)]);
    }

    #[test]
    fn the_tick_that_wears_the_extra_off_outside_ends_the_play() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);

        let worn_off = check(&mut harness, 0);

        assert_eq!(worn_off, (Some(0.0), vec![false]));
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, false), (false, false)]
        );
    }

    #[test]
    fn a_zone_closed_under_the_player_ends_the_play_once_worn_off() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);
        death_zone::set_switch(&mut harness.world, harness.player, OPEN_ZONE, false);

        let closed = check(&mut harness, OPEN_ZONE);

        assert_eq!(closed, (Some(0.0), vec![false]));
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, false), (false, false)]
        );
    }

    #[test]
    fn leftover_extra_erosion_resumes_the_play_outside_until_it_wears_off() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);
        regional_play::leave_scene(&mut harness.world, harness.player, |_, _| {});
        harness.sent();

        let resumed = resumed(&mut harness, 0);
        let worn_off = check(&mut harness, 0);

        assert_eq!(resumed, (Some(2.0), vec![true]));
        assert_eq!(worn_off, (Some(0.0), vec![false]));
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, false), (true, false), (false, false)]
        );
    }

    #[test]
    fn resuming_outside_reports_out_of_region_and_leaves_the_last_play() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);
        regional_play::leave_scene(&mut harness.world, harness.player, |_, _| {});
        let mut plays = harness.world.get_mut::<RegionalPlays>(harness.player);
        plays.as_mut().unwrap().last_play = None;
        harness.hear_plays();

        resumed(&mut harness, 0);
        let outside = regional_play::last_play_type(&harness.world, harness.player);
        check(&mut harness, OPEN_ZONE);

        let flags = harness.heard_statuses().into_iter();
        let flags: Vec<_> = flags
            .map(|status| (status.enabled, status.in_region, status.is_last))
            .collect();
        assert_eq!(flags, [(true, false, false), (true, true, true)]);
        assert_eq!(outside, 0);
        assert_eq!(
            regional_play::last_play_type(&harness.world, harness.player),
            3000
        );
    }

    #[test]
    fn a_named_play_status_sgv_follows_the_side_of_the_region() {
        let mut harness = Harness::new();
        harness.hear_plays();

        in_zone_with_extra(&mut harness, 50.0);
        check(&mut harness, 0);
        check(&mut harness, OPEN_ZONE);

        assert_eq!(
            harness.take_team_values(),
            [1.0, 0.0, 1.0].map(|side| (PLAY_STATUS_SGV.to_owned(), side))
        );
    }

    #[test]
    fn nothing_resumes_without_leftover_extra_or_with_the_play_held() {
        let mut harness = Harness::new();

        let fresh = resumed(&mut harness, 0);
        in_zone_with_extra(&mut harness, 20.0);
        let held = resumed(&mut harness, 0);

        assert_eq!(fresh, (None, Vec::new()));
        assert_eq!(held, (None, Vec::new()));
        assert!(enabled_in_region(&mut harness).is_empty());
    }

    #[test]
    fn entering_an_open_zone_resumes_the_play_in_region() {
        let mut harness = Harness::new();

        let closed = resumed(&mut harness, CLOSED_ZONE);
        let open = resumed(&mut harness, OPEN_ZONE);

        assert_eq!(closed, (None, Vec::new()));
        assert_eq!(open, (Some(4.0), vec![true]));
        assert_eq!(base(&harness), 40.0);
        assert_eq!(enabled_in_region(&mut harness), [(true, true)]);
    }

    #[test]
    fn an_entry_into_an_open_zone_starts_the_play_with_its_base_before_the_resume() {
        let mut harness = Harness::new();

        let changed = changed(&mut harness, OPEN_ZONE);
        let resumed = resumed(&mut harness, OPEN_ZONE);

        assert_eq!(changed, (Some(4.0), vec![true]));
        assert_eq!(resumed, (None, Vec::new()));
        assert_eq!((base(&harness), extra(&harness)), (40.0, 0.0));
        assert_eq!(enabled_in_region(&mut harness), [(true, true)]);
    }

    #[test]
    fn an_entry_moving_a_held_play_into_the_zone_leaves_the_extra_to_the_timer() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 50.0);
        check(&mut harness, 0);
        harness.sent();

        let changed = changed(&mut harness, OPEN_ZONE);

        assert_eq!(changed, (None, Vec::new()));
        assert_eq!(extra(&harness), 20.0);
        assert_eq!(enabled_in_region(&mut harness), [(true, true)]);
    }

    #[test]
    fn without_level_0s_row_the_play_ends_outside_and_does_not_resume() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);
        harness.drop_death_region_levels();

        let outside = check(&mut harness, 0);
        let entry = resumed(&mut harness, 0);

        assert_eq!(outside, (None, vec![false]));
        assert_eq!(entry, (None, Vec::new()));
        assert_eq!(extra(&harness), 20.0);
        assert_eq!(enabled_in_region(&mut harness), [(false, false)]);
    }

    #[test]
    fn a_team_revive_in_the_zone_zeroes_the_extra_and_keeps_the_play() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 20.0);

        let revived = reborn(&mut harness);

        assert_eq!(revived, (Some(4.0), Vec::new()));
        assert_eq!(extra(&harness), 0.0);
        assert_eq!(enabled_in_region(&mut harness), [(true, true)]);
    }

    #[test]
    fn a_team_revive_outside_zeroes_the_extra_and_ends_the_play() {
        let mut harness = Harness::new();
        in_zone_with_extra(&mut harness, 50.0);
        check(&mut harness, 0);
        harness.sent();

        let revived = reborn(&mut harness);

        assert_eq!(revived, (Some(0.0), vec![false]));
        assert_eq!(extra(&harness), 0.0);
        assert_eq!(
            enabled_in_region(&mut harness),
            [(true, false), (false, false)]
        );
    }

    #[test]
    fn a_team_revive_without_the_play_held_changes_nothing() {
        let mut harness = Harness::new();
        let revived = reborn(&mut harness);
        assert_eq!(revived, (None, Vec::new()));
        assert!(enabled_in_region(&mut harness).is_empty());
    }
}
