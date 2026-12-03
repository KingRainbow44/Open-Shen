use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ClimateConfig, ClimateSourceType, ClimateTrendType};
use open_shen_types::{PointId, SceneId, Uid, Vec3};
use tracing::warn;

use crate::climate_rates::JsonClimateType;
use crate::config::WorldSceneConfig;
use crate::enter::{Entering, ScenePresence, TransferReason};
use crate::error::SceneError;
use crate::events::{
    ClimateAreaChanged, ClimateAreaEntered, ClimateChanged, ClimateMeterFull, ClimateTypeChanged,
};
use crate::location::PlayerLocation;
use crate::time::ClientTimeLocked;
use crate::weather::{next_check, players_in, scene_weather_areas, store_weather_areas};

/// Official `climate_meter_timer_`, a `PlayerTimer`, so it waits while the player is paused.
const CLIMATE_TICK: Duration = Duration::from_secs(1);

/// What official's damping counts down by, one tick's worth.
const TICK_MS: u64 = 1000;

/// Official `PlayerBasicComp`'s climate fields; a player without one reads as fresh.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ClimateMeter {
    /// Official `cur_json_climate_type_`, the type the meter fills for.
    pub climate_type: u32,
    pub meter: f32,
    pub area_id: u32,
    /// Official `cur_area_climate_type_`, the type of the area stood in.
    pub area_type: u32,
    damping: Damping,
    /// Official `check_climate_position_`, none until the first look.
    check: Option<Vec3>,
}

/// Official `rest_climate_damping_time_ms_`, whose -1 is `Unarmed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Damping {
    Unarmed,
    LeftMs(u64),
}

impl Default for Damping {
    fn default() -> Self {
        Self::LeftMs(0)
    }
}

/// Official `calcCurrentClimateServerBuffs`: the team buffs to hold and the listed ones to drop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClimateBuffs {
    pub add: BTreeSet<u32>,
    pub del: BTreeSet<u32>,
}

/// Official `calcTotalClimateMeterResistRatio`'s filters for one meter move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResistQuery {
    pub climate_type: u32,
    pub source: ClimateSourceType,
    pub trend: ClimateTrendType,
}

pub type ClimateResistFn = fn(&World, Entity, ResistQuery) -> f32;

/// The player's resist ratio, which world-ability sums from its mixins; unset reads as 1.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ClimateResistHook(pub Option<ClimateResistFn>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClimateCause {
    Tick,
    /// Official `onClimateAreaChange` after a script or quest changed an area of the scene.
    AreaChanged {
        meter_inherit_ratio: f32,
    },
}

impl ClimateMeter {
    /// From the saved props; the area is looked up again on the first tick.
    pub fn restored(climate_type: u32, meter_prop: i64, area_id: u32, area_type: u32) -> Self {
        Self {
            climate_type,
            meter: meter_prop as f32 / 100.0,
            area_id,
            area_type,
            ..Self::default()
        }
    }

    /// Official `buildHundredIntProp`: `(int)(100 * meter)`.
    pub fn meter_prop(&self) -> i64 {
        i64::from((100.0 * self.meter) as i32)
    }

    /// Official `updateClimateMeterByCurAreaClimate`, `ratio` its resist sum; true on a change.
    pub(crate) fn update_by_area(
        &mut self,
        rates: &ClimateConfig,
        inherit: f32,
        ratio: impl Fn(u32, ClimateTrendType) -> f32,
    ) -> bool {
        if self.area_type == JsonClimateType::Normal.code() {
            return self.settle_outside(rates, ratio);
        }

        self.damping = Damping::Unarmed;
        if self.area_type != self.climate_type {
            if ratio(self.area_type, ClimateTrendType::Rise) == 0.0 {
                return false;
            }
            self.meter *= inherit;
            self.climate_type = self.area_type;
            return true;
        }
        let Some(&speed) = rates.speeds.get(&self.climate_type) else {
            return false;
        };

        let rise = ratio(self.climate_type, ClimateTrendType::Rise);
        self.add(rise * speed, rates)
    }

    /// An empty meter drops its type; a filled one waits out the damping, then fades.
    fn settle_outside(
        &mut self,
        rates: &ClimateConfig,
        ratio: impl Fn(u32, ClimateTrendType) -> f32,
    ) -> bool {
        let normal = JsonClimateType::Normal.code();
        if self.meter <= 0.0 {
            let changed = self.climate_type != normal;
            self.climate_type = normal;
            return changed;
        }

        match self.damping {
            Damping::Unarmed => {
                self.damping = Damping::LeftMs(rates.damping_ms);
                false
            }
            Damping::LeftMs(0) => {
                let fade = ratio(self.climate_type, ClimateTrendType::Fade);
                self.add(-fade * rates.fade_speed, rates)
            }
            Damping::LeftMs(left) => {
                self.damping = Damping::LeftMs(left.max(TICK_MS) - TICK_MS);
                false
            }
        }
    }

    fn add(&mut self, delta: f32, rates: &ClimateConfig) -> bool {
        let old = self.meter;
        self.meter = (self.meter + delta).min(rates.length).max(0.0);

        self.meter != old
    }

    /// Official `changeCurClimateMeter` under resist `ratio`: another type starts empty.
    pub(crate) fn change(
        &mut self,
        climate_type: u32,
        delta: f32,
        ratio: f32,
        rates: &ClimateConfig,
    ) -> bool {
        if ratio == 0.0 {
            return false;
        }

        let old = (self.climate_type, self.meter);
        if climate_type != self.climate_type {
            self.climate_type = climate_type;
            self.meter = 0.0;
        }
        self.meter = (self.meter + ratio * delta).min(rates.length).max(0.0);
        if self.meter <= 0.0 {
            self.climate_type = JsonClimateType::Normal.code();
        }

        (self.climate_type, self.meter) != old
    }

    /// Official `checkTransferPlayerOnTransClimateFull`'s `resetCurClimateMeter`; true when full.
    fn take_trans_full(&mut self, rates: &ClimateConfig) -> bool {
        let trans = JsonClimateType::is_trans(self.climate_type)
            && JsonClimateType::is_trans(self.area_type);
        // A pack without the config (length 0) fills no meter, a restored one included.
        if rates.length <= 0.0 || self.meter < rates.length || !trans {
            return false;
        }

        self.meter = 0.0;
        self.climate_type = JsonClimateType::Normal.code();
        true
    }

    pub fn server_buffs(&self, rates: &ClimateConfig) -> ClimateBuffs {
        let listed = rates.debuffs.values().chain(rates.area_buffs.values());
        let mut del: BTreeSet<u32> = listed.flatten().copied().collect();
        let mut add = BTreeSet::new();
        if let Some(debuffs) = rates.debuffs.get(&self.climate_type) {
            add.extend(debuffs.first());
            if self.meter >= rates.length * rates.threshold_ratio {
                add.extend(debuffs.get(1));
            }
        }
        if let Some(area_buffs) = rates.area_buffs.get(&self.area_type) {
            add.extend(area_buffs);
        }

        del.retain(|buff| !add.contains(buff));
        ClimateBuffs { add, del }
    }
}

/// A trans point of a full meter's area, with what official's pick reads of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransCandidate {
    pub point: PointId,
    pub pos: Vec3,
    pub unlocked: bool,
}

/// Official: the unlocked point nearest on the plane, else the first listed; ties keep the first.
pub fn trans_target(candidates: &[TransCandidate], pos: Vec3) -> Option<PointId> {
    let plane = |point: Vec3| (point.x - pos.x).hypot(point.z - pos.z);
    let mut nearest: Option<(PointId, f32)> = None;
    for candidate in candidates.iter().filter(|candidate| candidate.unlocked) {
        let distance = plane(candidate.pos);
        if nearest.is_none_or(|(_, best)| best > distance) {
            nearest = Some((candidate.point, distance));
        }
    }

    let first = candidates.first().map(|candidate| candidate.point);
    nearest.map(|(point, _)| point).or(first)
}

/// Official `getTransClimateEnterSceneReason` for the area's type.
pub fn trans_climate_reason(area_type: u32) -> TransferReason {
    if area_type == JsonClimateType::TsurumiRegionalMist.code() {
        TransferReason::TsurumiRegionalMistClimate
    } else if area_type == JsonClimateType::TsurumiMist.code() {
        TransferReason::TsurumiMistClimate
    } else {
        TransferReason::TransClimate
    }
}

/// The pack's `ConfigClimate`, the rates every meter runs on.
pub fn rates(world: &World) -> &ClimateConfig {
    &world.resource::<GameData>().0.scene().climate
}

/// Official `getClimateTypeByClimateAreaId`: 0 for area 0, a closed area or one with no config.
pub fn climate_area_type(world: &World, scene: SceneId, area: u32) -> u32 {
    let areas = scene_weather_areas(world, scene);
    if area == 0 || areas.closed_climates.contains(&area) {
        return 0;
    }
    if let Some(&changed) = areas.climate_types.get(&area) {
        return changed;
    }
    config_type(world, scene, area).unwrap_or(0)
}

/// Official `getClimateAreaIdByPos`: an open area of `prev_type` first, then one of another type.
pub fn climate_area_at(world: &World, scene: SceneId, pos: Vec3, prev_type: u32) -> u32 {
    let tables = world.resource::<GameData>().0.scene();
    let Some(file) = tables.climate_areas.get(&scene) else {
        return 0;
    };
    let closed = scene_weather_areas(world, scene).closed_climates;

    let holding: Vec<(u32, u32)> = file
        .shapes
        .iter()
        .filter(|(area, shape)| !closed.contains(area) && shape.contains(pos))
        .map(|(&area, _)| (area, climate_area_type(world, scene, area)))
        .collect();
    let same = holding.iter().find(|(_, kind)| *kind == prev_type);
    let other = holding.iter().find(|(_, kind)| *kind != prev_type);

    same.or(other).map_or(0, |&(area, _)| area)
}

/// Official `modifyClimateAreaType`: type 0 closes the area, then the scene's meters recheck.
pub fn modify_climate_area(
    world: &mut World,
    scene: SceneId,
    area: u32,
    climate_type: u32,
    meter_inherit_ratio: f32,
) -> Result<(), SceneError> {
    if config_type(world, scene, area).is_none() {
        return Err(SceneError::UnknownClimateArea { scene, area });
    }

    let mut areas = scene_weather_areas(world, scene);
    if climate_type == 0 {
        areas.climate_types.remove(&area);
        areas.closed_climates.insert(area);
    } else {
        areas.climate_types.insert(area, climate_type);
        areas.closed_climates.remove(&area);
    }
    store_weather_areas(world, scene, areas);

    if world.resource::<WorldSceneConfig>().climate_meter {
        let cause = ClimateCause::AreaChanged {
            meter_inherit_ratio,
        };
        for player in players_in(world, scene) {
            update_climate(world, player, cause);
        }
    }
    Ok(())
}

/// Official `changeCurClimateMeter` from an ability, with `climate_meter` on.
pub fn change_climate_meter(world: &mut World, player: Entity, climate_type: u32, delta: f32) {
    if !world.resource::<WorldSceneConfig>().climate_meter {
        return;
    }
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return;
    };

    let trend = if delta < 0.0 {
        ClimateTrendType::Fade
    } else {
        ClimateTrendType::Rise
    };
    let query = ResistQuery {
        climate_type,
        source: ClimateSourceType::Other,
        trend,
    };
    let ratio = resist_ratio(world, player, query);
    let mut meter = world
        .get::<ClimateMeter>(player)
        .cloned()
        .unwrap_or_default();
    let old_type = meter.climate_type;
    let changed = meter.change(climate_type, delta, ratio, rates(world));
    let moved_type = meter.climate_type;
    let full = changed && meter.take_trans_full(rates(world));

    let meter_full = store_meter(world, player, scene, meter, changed, full);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    emit_type_changes(world, uid, type_moves(old_type, moved_type, full));
    if let Some(meter_full) = meter_full {
        emit(world, meter_full);
    }
}

/// Official `resetCurClimateMeter`: drained to Normal, as an ability fade the resists may hold.
pub fn reset_climate_meter(world: &mut World, player: Entity) {
    let held = world
        .get::<ClimateMeter>(player)
        .map_or(0.0, |meter| meter.meter);
    change_climate_meter(world, player, JsonClimateType::Normal.code(), -held);
}

/// Official `findClimateAreaConfig`.
fn config_type(world: &World, scene: SceneId, area: u32) -> Option<u32> {
    let tables = world.resource::<GameData>().0.scene();
    tables.climate_areas.get(&scene)?.areas.get(&area).copied()
}

fn resist_ratio(world: &World, player: Entity, query: ResistQuery) -> f32 {
    let hook = world
        .get_resource::<ClimateResistHook>()
        .and_then(|hook| hook.0);
    hook.map_or(1.0, |ratio| ratio(world, player, query))
}

/// Official `PlayerBasicComp::start`'s meter timer, with `climate_meter` on.
pub(crate) fn start_climate_timer(world: &mut World, player: Entity) {
    if !world.resource::<WorldSceneConfig>().climate_meter {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: CLIMATE_TICK,
        repeat: Repeat::Every(CLIMATE_TICK),
        owner: player,
        callback: tick_climate,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("climate meter timer for {player} not scheduled: {error}");
    }
}

fn tick_climate(world: &mut World, fired: Fired) {
    update_climate(world, fired.owner, ClimateCause::Tick);
}

/// Official `updateClimateMeter`; any change emits `ClimateChanged` for the game's props and buffs.
pub(crate) fn update_climate(world: &mut World, player: Entity, cause: ClimateCause) {
    if world.get::<Entering>(player).is_some() {
        return;
    }
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return;
    };
    let Some(pos) = world.get::<PlayerLocation>(player).map(|at| at.pos) else {
        return;
    };

    let mut meter = world
        .get::<ClimateMeter>(player)
        .cloned()
        .unwrap_or_default();
    let prev_type = meter.area_type;
    let old_type = meter.climate_type;
    let inherit = match cause {
        ClimateCause::Tick => None,
        ClimateCause::AreaChanged {
            meter_inherit_ratio,
        } => Some(meter_inherit_ratio),
    };
    let moved = next_check(meter.check, pos);
    let mut changed = false;
    let mut new_area = false;

    if moved.is_some() || inherit.is_some() {
        meter.check = moved.or(meter.check);
        let area_id = climate_area_at(world, scene, pos, meter.area_type);
        let area_type = climate_area_type(world, scene, area_id);
        new_area = area_id != meter.area_id;
        changed = new_area || area_type != meter.area_type;
        meter.area_id = area_id;
        meter.area_type = area_type;
    }

    let client_locked = world.get::<ClientTimeLocked>(player).is_some();
    if (cause == ClimateCause::Tick || meter.area_type != prev_type) && !client_locked {
        let ratio = |climate_type, trend| {
            let query = ResistQuery {
                climate_type,
                source: ClimateSourceType::Climate,
                trend,
            };
            resist_ratio(world, player, query)
        };
        changed |= meter.update_by_area(rates(world), inherit.unwrap_or(0.0), ratio);
    }

    let moved_type = meter.climate_type;
    let full = changed && meter.take_trans_full(rates(world));

    let entered = meter.area_type != prev_type && meter.area_type != 0;
    let area_type = meter.area_type;
    let meter_full = store_meter(world, player, scene, meter, changed, full);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if new_area {
        emit(world, ClimateAreaChanged { uid, area_type });
    }
    if entered {
        let climate_type = area_type;
        emit(world, ClimateAreaEntered { uid, climate_type });
    }
    emit_type_changes(world, uid, type_moves(old_type, moved_type, full));
    if let Some(meter_full) = meter_full {
        emit(world, meter_full);
    }
}

/// Official `changeCurJsonClimateType`'s moves: to the new type, then a full meter's `Normal`.
fn type_moves(old_type: u32, moved_type: u32, full: bool) -> Vec<u32> {
    let mut moves = Vec::new();
    if moved_type != old_type {
        moves.push(moved_type);
    }
    if full {
        moves.push(JsonClimateType::Normal.code());
    }

    moves
}

fn emit_type_changes(world: &mut World, uid: Uid, moves: Vec<u32>) {
    for climate_type in moves {
        emit(world, ClimateTypeChanged { uid, climate_type });
    }
}

/// Stores the meter and emits a change; a full trans meter's event comes back to go last.
fn store_meter(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    meter: ClimateMeter,
    changed: bool,
    full: bool,
) -> Option<ClimateMeterFull> {
    let area_id = meter.area_id;
    let reason = trans_climate_reason(meter.area_type);
    world.entity_mut(player).insert(meter);
    if !changed {
        return None;
    }
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0)?;

    emit(world, ClimateChanged { uid });
    full.then_some(ClimateMeterFull {
        uid,
        scene_id: scene,
        area_id,
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::SceneKind;
    use crate::testing;
    use crate::time::{TimeLock, set_client_lock};
    use crate::world::owned_world;

    const SCENE_3: SceneId = SceneId(3);
    const COLD: u32 = 1;
    const HOT_MONSTER: u32 = 4;

    fn test_rates() -> ClimateConfig {
        ClimateConfig {
            length: 100.0,
            threshold_ratio: 0.5,
            damping_ms: 2000,
            fade_speed: 10.0,
            speeds: [(COLD, 30.0)].into(),
            debuffs: [(COLD, vec![11, 12]), (HOT_MONSTER, vec![21, 22])].into(),
            area_buffs: [(COLD, vec![13]), (HOT_MONSTER, vec![23])].into(),
        }
    }

    fn meter(climate_type: u32, area_type: u32, meter: f32) -> ClimateMeter {
        ClimateMeter {
            climate_type,
            meter,
            area_type,
            ..ClimateMeter::default()
        }
    }

    fn set(ids: &[u32]) -> BTreeSet<u32> {
        ids.iter().copied().collect()
    }

    fn unresisted(_: u32, _: ClimateTrendType) -> f32 {
        1.0
    }

    /// Half the rise and double the fade of `COLD`; every other type unresisted.
    fn cold_resist(climate_type: u32, trend: ClimateTrendType) -> f32 {
        match (climate_type, trend) {
            (COLD, ClimateTrendType::Rise) => 0.5,
            (COLD, ClimateTrendType::Fade) => 2.0,
            _ => 1.0,
        }
    }

    #[test]
    fn a_resist_ratio_scales_the_rise_and_the_fade() {
        let rates = test_rates();
        let mut cold = meter(COLD, COLD, 50.0);

        assert!(cold.update_by_area(&rates, 0.0, cold_resist));
        assert_eq!(cold.meter, 65.0);
        cold.area_type = 0;
        let waits: Vec<bool> = (0..3)
            .map(|_| cold.update_by_area(&rates, 0.0, cold_resist))
            .collect();
        assert_eq!(waits, [false; 3]);
        assert!(cold.update_by_area(&rates, 0.0, cold_resist));
        assert_eq!(cold.meter, 45.0);
    }

    #[test]
    fn a_zero_rise_ratio_keeps_the_held_type_and_meter() {
        let immune = |climate_type, trend| match (climate_type, trend) {
            (HOT_MONSTER, ClimateTrendType::Rise) => 0.0,
            _ => 1.0,
        };
        let mut moved = meter(COLD, HOT_MONSTER, 80.0);

        assert!(!moved.update_by_area(&test_rates(), 0.5, immune));

        assert_eq!((moved.climate_type, moved.meter), (COLD, 80.0));
    }

    #[test]
    fn an_ability_change_of_another_type_starts_it_empty() {
        let rates = test_rates();
        let mut cold = meter(COLD, COLD, 80.0);

        assert!(cold.change(HOT_MONSTER, 30.0, 0.5, &rates));
        assert_eq!((cold.climate_type, cold.meter), (HOT_MONSTER, 15.0));
        assert!(cold.change(HOT_MONSTER, 200.0, 1.0, &rates));
        assert_eq!(cold.meter, rates.length);
        assert!(!cold.change(HOT_MONSTER, 10.0, 1.0, &rates));
    }

    #[test]
    fn an_ability_change_under_a_zero_ratio_does_nothing() {
        let mut cold = meter(COLD, COLD, 80.0);

        assert!(!cold.change(HOT_MONSTER, 30.0, 0.0, &test_rates()));

        assert_eq!((cold.climate_type, cold.meter), (COLD, 80.0));
    }

    #[test]
    fn draining_the_meter_by_ability_falls_back_to_normal() {
        let mut cold = meter(COLD, COLD, 20.0);

        assert!(cold.change(COLD, -50.0, 1.0, &test_rates()));

        assert_eq!((cold.climate_type, cold.meter), (0, 0.0));
    }

    #[test]
    fn a_meter_rises_by_its_type_speed_and_stops_at_the_length() {
        let rates = test_rates();
        let mut cold = meter(COLD, COLD, 50.0);

        assert!(cold.update_by_area(&rates, 0.0, unresisted));
        assert_eq!(cold.meter, 80.0);
        assert!(cold.update_by_area(&rates, 0.0, unresisted));
        assert_eq!(cold.meter, 100.0);
        assert!(!cold.update_by_area(&rates, 0.0, unresisted));
    }

    #[test]
    fn entering_another_type_scales_the_meter_and_takes_the_type() {
        let mut moved = meter(COLD, HOT_MONSTER, 80.0);

        assert!(moved.update_by_area(&test_rates(), 0.5, unresisted));

        assert_eq!((moved.climate_type, moved.meter), (HOT_MONSTER, 40.0));
    }

    #[test]
    fn a_type_without_a_speed_holds_its_meter() {
        let mut hot = meter(HOT_MONSTER, HOT_MONSTER, 40.0);

        assert!(!hot.update_by_area(&test_rates(), 0.0, unresisted));
        assert_eq!(hot.meter, 40.0);
    }

    #[test]
    fn outside_every_area_the_meter_waits_out_the_damping_then_fades() {
        let rates = test_rates();
        let mut cold = meter(COLD, COLD, 50.0);
        cold.update_by_area(&rates, 0.0, unresisted);
        cold.area_type = 0;

        let waits: Vec<bool> = (0..3)
            .map(|_| cold.update_by_area(&rates, 0.0, unresisted))
            .collect();
        let fades = cold.update_by_area(&rates, 0.0, unresisted);

        assert_eq!(waits, [false, false, false]);
        assert!(fades);
        assert_eq!((cold.climate_type, cold.meter), (COLD, 70.0));
    }

    #[test]
    fn an_empty_meter_outside_every_area_falls_back_to_normal() {
        let rates = test_rates();
        let mut empty = meter(COLD, 0, 0.0);

        assert!(empty.update_by_area(&rates, 0.0, unresisted));
        assert_eq!(empty.climate_type, 0);
        assert!(!empty.update_by_area(&rates, 0.0, unresisted));
    }

    #[test]
    fn the_first_debuff_follows_the_type_and_the_second_the_threshold() {
        let rates = test_rates();

        let low = meter(COLD, 0, 10.0).server_buffs(&rates);
        let high = meter(COLD, 0, 50.0).server_buffs(&rates);

        assert_eq!(low.add, set(&[11]));
        assert_eq!(low.del, set(&[12, 13, 21, 22, 23]));
        assert_eq!(high.add, set(&[11, 12]));
    }

    #[test]
    fn the_area_buffs_follow_the_area_type_and_every_other_listed_buff_goes() {
        let buffs = meter(0, HOT_MONSTER, 0.0).server_buffs(&test_rates());

        assert_eq!(buffs.add, set(&[23]));
        assert_eq!(buffs.del, set(&[11, 12, 13, 21, 22]));
    }

    #[test]
    fn the_meter_prop_is_hundredths_truncated() {
        let restored = ClimateMeter::restored(COLD, 1234, 2, COLD);

        assert_eq!(meter(COLD, COLD, 12.345).meter_prop(), 1234);
        assert_eq!(restored.meter, 12.34);
        assert_eq!(restored.meter_prop(), 1234);
    }

    #[test]
    fn the_area_at_a_position_prefers_the_previous_type_then_any_other() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let world = &harness.world;
        let both = testing::CLIMATE_OVERLAP_SPOT;
        let cold_only = testing::CLIMATE_SPOT;

        assert_eq!(
            climate_area_at(world, SCENE_3, both, COLD),
            testing::CLIMATE_AREA
        );
        assert_eq!(
            climate_area_at(world, SCENE_3, both, HOT_MONSTER),
            testing::HOT_CLIMATE_AREA
        );
        assert_eq!(
            climate_area_at(world, SCENE_3, both, 0),
            testing::CLIMATE_AREA
        );
        assert_eq!(
            climate_area_at(world, SCENE_3, cold_only, HOT_MONSTER),
            testing::CLIMATE_AREA
        );
    }

    #[test]
    fn a_closed_area_or_one_out_of_its_heights_is_not_found() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let spot = testing::CLIMATE_SPOT;
        let above = Vec3::new(spot.x, 10_000.0, spot.z);

        let too_high = climate_area_at(&harness.world, SCENE_3, above, COLD);
        modify_climate_area(&mut harness.world, SCENE_3, testing::CLIMATE_AREA, 0, 0.0).unwrap();
        let closed = climate_area_at(&harness.world, SCENE_3, spot, COLD);

        assert_eq!((too_high, closed), (0, 0));
    }

    fn candidate(point: u32, x: f32, unlocked: bool) -> TransCandidate {
        TransCandidate {
            point: PointId(point),
            pos: Vec3::new(x, 0.0, 0.0),
            unlocked,
        }
    }

    #[test]
    fn the_trans_target_is_the_nearest_unlocked_point_on_the_plane() {
        let here = Vec3::new(0.0, 500.0, 0.0);
        let far = candidate(91, 300.0, true);
        let near_locked = candidate(127, 10.0, false);
        let near = candidate(128, 100.0, true);
        let tied = candidate(129, -100.0, true);

        let nearest = trans_target(&[far, near_locked, near, tied], here);
        let none_unlocked = trans_target(&[near_locked, candidate(130, 5.0, false)], here);

        assert_eq!(nearest, Some(PointId(128)));
        assert_eq!(none_unlocked, Some(PointId(127)));
        assert_eq!(trans_target(&[], here), None);
    }

    #[test]
    fn the_trans_climate_types_and_their_enter_reasons_follow_official() {
        let trans: Vec<u32> = JsonClimateType::ALL
            .iter()
            .map(|climate| climate.code())
            .filter(|code| JsonClimateType::is_trans(*code))
            .collect();

        assert_eq!(trans, [9, 11, 13]);
        assert_eq!(trans_climate_reason(9), TransferReason::TransClimate);
        assert_eq!(trans_climate_reason(11), TransferReason::TsurumiMistClimate);
        assert_eq!(
            trans_climate_reason(13),
            TransferReason::TsurumiRegionalMistClimate
        );
        assert_eq!(trans_climate_reason(1), TransferReason::TransClimate);
    }

    #[test]
    fn a_full_trans_climate_meter_resets_and_asks_for_the_areas_transfer() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        modify_climate_area(
            &mut harness.world,
            SCENE_3,
            testing::CLIMATE_AREA,
            TRANS,
            0.0,
        )
        .unwrap();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);
        let nearly_full = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(TRANS, TRANS, rates(&harness.world).length - 1.0)
        };
        harness.world.entity_mut(owner).insert(nearly_full);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!((held.meter, held.climate_type), (0.0, 0));
        assert_eq!(held.area_type, TRANS);
        let full = ClimateMeterFull {
            uid: harness.owner,
            scene_id: SCENE_3,
            area_id: testing::CLIMATE_AREA,
            reason: TransferReason::TransClimate,
        };
        assert_eq!(harness.events::<ClimateMeterFull>(), [full]);
        assert_eq!(harness.events::<ClimateChanged>().len(), 1);
    }

    #[test]
    fn a_trans_meter_is_never_full_without_a_climate_config() {
        let trans = JsonClimateType::TransClimate.code();
        let empty = meter(trans, trans, 0.0);
        let restored = meter(trans, trans, 30.0);

        for mut standing in [empty, restored] {
            let held = standing.clone();
            assert!(!standing.take_trans_full(&ClimateConfig::default()));
            assert_eq!(standing, held);
        }
    }

    #[test]
    fn a_full_trans_meter_that_did_not_change_this_tick_moves_nobody() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        modify_climate_area(
            &mut harness.world,
            SCENE_3,
            testing::CLIMATE_AREA,
            TRANS,
            0.0,
        )
        .unwrap();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);
        let full = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(TRANS, TRANS, rates(&harness.world).length)
        };
        harness.world.entity_mut(owner).insert(full);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!(held.meter, rates(&harness.world).length);
        assert!(harness.events::<ClimateMeterFull>().is_empty());
        assert!(harness.events::<ClimateChanged>().is_empty());
    }

    #[test]
    fn a_full_meter_of_another_type_moves_nobody() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);
        let full = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(COLD, COLD, rates(&harness.world).length)
        };
        harness.world.entity_mut(owner).insert(full);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        assert_eq!(
            harness.world.get::<ClimateMeter>(owner).unwrap().meter,
            rates(&harness.world).length
        );
        assert!(harness.events::<ClimateMeterFull>().is_empty());
    }

    fn stand_at(harness: &mut testing::Harness, player: Entity, pos: Vec3) {
        let mut location = harness.world.get_mut::<PlayerLocation>(player).unwrap();
        location.pos = pos;
    }

    #[test]
    fn walking_into_an_area_takes_its_id_and_type_and_emits_a_change() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!(
            (held.area_id, held.area_type),
            (testing::CLIMATE_AREA, COLD)
        );
        assert_eq!(held.climate_type, COLD);
        assert_eq!(held.meter, rates(&harness.world).speeds[&COLD]);
        let changes = harness.events::<ClimateChanged>();
        assert_eq!(changes, [ClimateChanged { uid: harness.owner }; 2]);
    }

    #[test]
    fn a_client_lock_holds_the_climate_meter_but_still_tracks_the_area() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);
        set_client_lock(&mut harness.world, owner, TimeLock::Locked);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!(
            (held.area_id, held.area_type),
            (testing::CLIMATE_AREA, COLD)
        );
        assert_eq!((held.climate_type, held.meter), (0, 0.0));
    }

    #[test]
    fn only_a_new_area_id_emits_an_area_change() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let changes = harness.events::<ClimateAreaChanged>();
        let change = ClimateAreaChanged {
            uid: harness.owner,
            area_type: COLD,
        };
        assert_eq!(changes, [change]);
    }

    #[test]
    fn only_a_move_of_the_meters_type_emits_a_type_change() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let change = ClimateTypeChanged {
            uid: harness.owner,
            climate_type: COLD,
        };
        assert_eq!(harness.events::<ClimateTypeChanged>(), [change]);
    }

    #[test]
    fn draining_the_meter_emits_a_type_change_to_normal() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        harness
            .world
            .entity_mut(owner)
            .insert(meter(COLD, COLD, 40.0));

        reset_climate_meter(&mut harness.world, owner);
        harness.settle();

        let change = ClimateTypeChanged {
            uid: harness.owner,
            climate_type: 0,
        };
        assert_eq!(harness.events::<ClimateTypeChanged>(), [change]);
    }

    #[test]
    fn only_a_move_into_another_nonzero_climate_type_emits_an_area_entry() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let entered = ClimateAreaEntered {
            uid: harness.owner,
            climate_type: COLD,
        };
        assert_eq!(harness.events::<ClimateAreaEntered>(), [entered]);
    }

    #[test]
    fn closing_an_area_rechecks_the_players_of_its_scene() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .resource_mut::<WorldSceneConfig>()
            .climate_meter = true;
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);
        update_climate(&mut harness.world, owner, ClimateCause::Tick);

        modify_climate_area(&mut harness.world, SCENE_3, testing::CLIMATE_AREA, 0, 0.0).unwrap();
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!((held.area_id, held.area_type), (0, 0));
        assert_eq!(harness.events::<ClimateChanged>().len(), 2);
    }

    #[test]
    fn an_area_reads_its_config_type_until_changed_or_closed() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let area = testing::CLIMATE_AREA;
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), COLD);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 0), 0);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 99), 0);

        modify_climate_area(&mut harness.world, SCENE_3, area, HOT_MONSTER, 0.0).unwrap();
        assert_eq!(
            climate_area_type(&harness.world, SCENE_3, area),
            HOT_MONSTER
        );
        modify_climate_area(&mut harness.world, SCENE_3, area, 0, 0.0).unwrap();
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), 0);
        let stored = owned_world(&harness.world).unwrap().scenes[&SCENE_3]
            .weather_areas
            .clone()
            .unwrap();
        assert!(stored.climate_types.is_empty());
        assert_eq!(stored.closed_climates, [area].into());

        modify_climate_area(&mut harness.world, SCENE_3, area, COLD, 0.0).unwrap();
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), COLD);
    }

    #[test]
    fn an_area_with_no_config_is_refused() {
        let mut harness = testing::harness();
        harness.entered_owner();

        let refused = modify_climate_area(&mut harness.world, SCENE_3, 99, COLD, 0.0);

        assert!(matches!(
            refused,
            Err(SceneError::UnknownClimateArea { .. })
        ));
        let stored = &owned_world(&harness.world).unwrap().scenes;
        assert!(
            stored
                .get(&SCENE_3)
                .is_none_or(|scene| scene.weather_areas.is_none())
        );
    }

    #[test]
    fn a_dungeons_climate_lives_on_its_scene() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let area = testing::DUNGEON_CLIMATE_AREA;

        modify_climate_area(&mut harness.world, testing::DUNGEON, area, 0, 0.0).unwrap();

        assert_eq!(climate_area_type(&harness.world, testing::DUNGEON, area), 0);
        let owned = owned_world(&harness.world).unwrap();
        let record = owned.scenes.get(&testing::DUNGEON);
        assert!(record.is_none_or(|scene| scene.weather_areas.is_none()));
    }

    fn meter_on(harness: &mut testing::Harness) {
        let mut config = harness.world.resource_mut::<WorldSceneConfig>();
        config.climate_meter = true;
    }

    #[test]
    fn reset_climate_meter_drains_the_meter_and_emits_a_change() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        harness
            .world
            .entity_mut(owner)
            .insert(meter(COLD, COLD, 40.0));

        reset_climate_meter(&mut harness.world, owner);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!((held.climate_type, held.meter), (0, 0.0));
        assert_eq!(harness.events::<ClimateChanged>().len(), 1);
    }

    #[test]
    fn an_ability_change_reads_the_resist_hook_as_another_source() {
        fn halved(_: &World, _: Entity, query: ResistQuery) -> f32 {
            let other = query.source == ClimateSourceType::Other;
            if other && query.trend == ClimateTrendType::Rise {
                0.5
            } else {
                1.0
            }
        }
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        harness
            .world
            .insert_resource(ClimateResistHook(Some(halved)));

        change_climate_meter(&mut harness.world, owner, COLD, 30.0);
        change_climate_meter(&mut harness.world, owner, COLD, -5.0);

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!((held.climate_type, held.meter), (COLD, 10.0));
    }

    #[test]
    fn an_ability_change_filling_a_trans_meter_asks_for_the_transfer() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        let standing = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(TRANS, TRANS, 10.0)
        };
        harness.world.entity_mut(owner).insert(standing);
        let full = rates(&harness.world).length;

        change_climate_meter(&mut harness.world, owner, TRANS, full);
        harness.settle();

        let held = harness.world.get::<ClimateMeter>(owner).unwrap();
        assert_eq!((held.climate_type, held.meter), (0, 0.0));
        assert_eq!(harness.events::<ClimateMeterFull>().len(), 1);
    }

    #[test]
    fn an_ability_filling_a_new_trans_type_emits_that_type_then_normal() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        let standing = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(0, TRANS, 0.0)
        };
        harness.world.entity_mut(owner).insert(standing);
        let full = rates(&harness.world).length;

        change_climate_meter(&mut harness.world, owner, TRANS, full);
        harness.settle();

        let types: Vec<_> = harness
            .events::<ClimateTypeChanged>()
            .iter()
            .map(|change| change.climate_type)
            .collect();
        assert_eq!(types, [TRANS, 0]);
    }

    #[test]
    fn an_ability_filling_a_trans_meter_emits_its_type_moves_before_the_full_meter() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        meter_on(&mut harness);
        let standing = ClimateMeter {
            area_id: testing::CLIMATE_AREA,
            ..meter(0, TRANS, 0.0)
        };
        harness.world.entity_mut(owner).insert(standing);
        let full = rates(&harness.world).length;
        harness.settle();
        harness.take_event_order();

        change_climate_meter(&mut harness.world, owner, TRANS, full);
        harness.settle();

        let order = climate_order(&mut harness);
        let wanted = [
            "ClimateChanged",
            "ClimateTypeChanged",
            "ClimateTypeChanged",
            "ClimateMeterFull",
        ];
        assert_eq!(order, wanted);
    }

    #[test]
    fn walking_into_a_trans_area_emits_the_area_then_the_type_then_the_full_meter() {
        const TRANS: u32 = 9;
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        modify_climate_area(
            &mut harness.world,
            SCENE_3,
            testing::CLIMATE_AREA,
            TRANS,
            0.0,
        )
        .unwrap();
        let nearly_full = meter(TRANS, 0, rates(&harness.world).length - 1.0);
        harness.world.entity_mut(owner).insert(nearly_full);
        harness.settle();
        harness.take_event_order();
        stand_at(&mut harness, owner, testing::CLIMATE_SPOT);

        update_climate(&mut harness.world, owner, ClimateCause::Tick);
        harness.settle();

        let order = climate_order(&mut harness);
        let wanted = [
            "ClimateChanged",
            "ClimateAreaChanged",
            "ClimateAreaEntered",
            "ClimateTypeChanged",
            "ClimateMeterFull",
        ];
        assert_eq!(order, wanted);
    }

    fn climate_order(harness: &mut testing::Harness) -> Vec<&'static str> {
        let order = harness.take_event_order();
        order
            .into_iter()
            .filter(|name| name.starts_with("Climate"))
            .collect()
    }

    #[test]
    fn with_the_meter_off_an_ability_change_does_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        change_climate_meter(&mut harness.world, owner, COLD, 30.0);
        harness.settle();

        assert!(harness.world.get::<ClimateMeter>(owner).is_none());
        assert!(harness.events::<ClimateChanged>().is_empty());
    }
}
