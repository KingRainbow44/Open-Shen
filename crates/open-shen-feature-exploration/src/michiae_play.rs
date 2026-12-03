//! Michiae Matsuri's play (official `MichiaeMatsuriRegionalPlay`): its timers and team SGVs.

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    MichiaeAntiErosionRow, MichiaeErosionAreaRow, RegionalPlayConfig, RegionalPlayType,
    RegionalPlayVarType,
};
use open_shen_types::SceneId;
use tracing::debug;

use crate::offering;
use crate::regional_play::{self, DARK_PRESSURE_MAX, RegionalPlays};

/// Official's dark pressure params 1 to 3, then the crystal energy's; the split is our pick.
pub const PARAMS: &str = "CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_REGIONAL_PLAY_PARAMS";

const DARK_PRESSURE: RegionalPlayVarType = RegionalPlayVarType::MichiaeMatsuriDarkPressure;
const CRYSTAL: RegionalPlayVarType = RegionalPlayVarType::MichiaeMatsuriCrystalEnergy;

/// Official `update`: dark pressure grows and the crystal drains, their SGVs set but unsent.
pub(crate) fn tick(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    let Some((area, ward)) = terms(world, player, play) else {
        return debug!("michiae tick without its erosion area or anti erosion row");
    };
    let [p1, p2, p3, q1, q2, q3] = params(world);

    let dark = tick_delta([p1, p2, p3], area.a2, ward.b2);
    if dark > 0.0 {
        let value = regional_play::var_value(world, player, DARK_PRESSURE) + dark;
        write_quietly(world, player, DARK_PRESSURE, value);
    }

    let crystal = tick_delta([q1, q2, q3], area.a3, ward.b3);
    if crystal > 0.0 {
        let value = regional_play::var_value(world, player, CRYSTAL) - crystal;
        write_quietly(world, player, CRYSTAL, value);
    }
}

/// One timer's step, `k1*c*c + k2*c + k3` on `c = max(a - b, 0)`; nothing under `f32::EPSILON`.
fn tick_delta(params: [f32; 3], area: f32, ward: f32) -> f32 {
    let c = (area - ward).max(0.0);
    let delta = params[0] * c * c + params[1] * c + params[2];

    match delta >= f32::EPSILON {
        true => delta,
        false => 0.0,
    }
}

fn write_quietly(world: &mut World, player: Entity, var: RegionalPlayVarType, value: f32) {
    if let Err(refused) = regional_play::write_var(world, player, var, value) {
        debug!("michiae tick left {var:?} alone: {refused:?}");
    }
}

/// Official `updateDarkPressureSGV`: 0 without dark pressure, then a level per started 10.
fn dark_pressure_sgv(total: f32) -> f32 {
    let total = total.floor() as i32;
    match total > 0 {
        true => (total / 10 + 1) as f32,
        false => 0.0,
    }
}

/// Official `getBaseDarkPressureVarValue`: the area's base past the ward, 0 without either row.
pub(crate) fn base_dark_pressure(world: &World, player: Entity, play: &RegionalPlayConfig) -> f32 {
    let terms = terms(world, player, play);
    terms.map_or(0.0, |(area, ward)| (area.a1 - ward.b1).max(0.0))
}

/// Official `getTotalDarkPressureVarValue`: the base, plus the var, capped.
fn total_dark_pressure(world: &World, player: Entity, play: &RegionalPlayConfig) -> f32 {
    let base = base_dark_pressure(world, player, play);
    let accumulated = regional_play::var_value(world, player, DARK_PRESSURE);
    let data = &world.resource::<GameData>().0;
    let max = data.item().const_values.u32_at(DARK_PRESSURE_MAX, 1);

    (base + accumulated).min(max.unwrap_or(0) as f32)
}

pub(crate) fn update_dark_pressure_sgv(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
) {
    let value = dark_pressure_sgv(total_dark_pressure(world, player, play));
    regional_play::set_team_value(world, player, &play.sgvs.dark_pressure, value);
}

pub(crate) fn update_crystal_energy_sgv(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
) {
    let value = regional_play::var_value(world, player, CRYSTAL);
    regional_play::set_team_value(world, player, &play.sgvs.crystal_energy, value);
}

fn update_crystal_level_sgv(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    let level = offering::level(world, player, play.offering_id);
    regional_play::set_team_value(world, player, &play.sgvs.crystal_level, level as f32);
}

/// Official `onOfferingLevelupEvent` of its own offering: both SGVs, then a full crystal.
pub(crate) fn offering_levelup(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    update_dark_pressure_sgv(world, player, play);
    regional_play::send_info(world, player, play);
    update_crystal_level_sgv(world, player, play);

    let full = regional_play::max_value(world, player, play, CRYSTAL);
    if let Err(refused) = regional_play::set_var(world, player, CRYSTAL, full) {
        debug!("michiae crystal not refilled: {refused:?}");
    }
}

/// Official `onPostEnterSceneEvent`: entering the bound scene with the play held sets all three.
pub fn post_enter_scene(world: &mut World, player: Entity, scene: SceneId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(play) = data.exploration().regional_plays.of_scene(scene) else {
        return;
    };
    let michiae = play.play_type == RegionalPlayType::MichiaeMatsuri;
    if !michiae || !regional_play::is_held(world, player, play) {
        return;
    }

    update_dark_pressure_sgv(world, player, play);
    update_crystal_energy_sgv(world, player, play);
    update_crystal_level_sgv(world, player, play);
}

/// Official `getDarkPressureConfig` and `getAntiErosionConfig`, by dark pressure and ward level.
fn terms(
    world: &World,
    player: Entity,
    play: &RegionalPlayConfig,
) -> Option<(MichiaeErosionAreaRow, MichiaeAntiErosionRow)> {
    let plays = world.get::<RegionalPlays>(player)?;
    let level = *plays.plays.get(&play.name)?;
    let ward_level = offering::level(world, player, play.offering_id);
    let data = &world.resource::<GameData>().0;
    let tables = data.exploration();

    let area = tables.michiae_erosion_areas.get(level)?.clone();
    let ward = tables.michiae_anti_erosions.get(ward_level)?.clone();
    Some((area, ward))
}

/// A slot missing or not a number reads 0, so its term drops out.
fn params(world: &World) -> [f32; 6] {
    let data = &world.resource::<GameData>().0;
    let values = data.item().const_values.get(PARAMS).unwrap_or_default();
    let param = |slot: usize| values.get(slot).and_then(|value| value.trim().parse().ok());

    std::array::from_fn(|slot| param(slot).unwrap_or(0.0))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::RegionalPlayInfoNotify;

    use super::*;
    use crate::events::OfferingLevelChanged;
    use crate::regional_play::{
        enter_scene, on_offering_level_changed, on_timer, set_dark_pressure_level, set_var,
        var_value,
    };
    use crate::testing::{
        CRYSTAL_ENERGY_SGV, CRYSTAL_LEVEL_SGV, DARK_PRESSURE_SGV, Harness, LIGHT_STONE_SCENE,
        MICHIAE_OFFERING, MICHIAE_SCENE, UID,
    };

    const DARK_PARAMS: [f32; 3] = [0.013_117, 0.018_75, -0.007_64];
    const CRYSTAL_PARAMS: [f32; 3] = [0.054_8, -0.024_3, -0.003_5];

    /// In Michiae Matsuri at the dark pressure level, hearing the plays, nothing sent yet.
    fn in_michiae(level: u32) -> Harness {
        let mut harness = Harness::new();
        harness.hear_plays();
        enter_scene(&mut harness.world, harness.player, MICHIAE_SCENE, |_, _| {});
        if level > 0 {
            set_dark_pressure_level(&mut harness.world, harness.player, level).unwrap();
        }
        harness.sent();
        harness.take_team_values();
        harness
    }

    fn sgv(name: &str, value: f32) -> (String, f32) {
        (name.to_owned(), value)
    }

    fn close(value: f32, expected: f32) -> bool {
        (value - expected).abs() < 1e-5
    }

    fn var(harness: &Harness, var: RegionalPlayVarType) -> f32 {
        var_value(&harness.world, harness.player, var)
    }

    #[test]
    fn a_step_follows_the_quadratic_past_the_ward_and_stops_under_epsilon() {
        let dark = tick_delta(DARK_PARAMS, 1.5, 0.0);
        let crystal = tick_delta(CRYSTAL_PARAMS, 1.5, 0.0);
        let warded = tick_delta(DARK_PARAMS, 1.5, 1.8);

        assert!(close(dark, 0.049_998), "{dark}");
        assert!(close(crystal, 0.083_35), "{crystal}");
        assert_eq!(warded, 0.0);
    }

    #[test]
    fn the_dark_pressure_sgv_is_a_level_per_started_ten() {
        let levels = [0.0, 0.9, 1.0, 9.9, 10.0, 100.0].map(dark_pressure_sgv);

        assert_eq!(levels, [0.0, 0.0, 1.0, 1.0, 2.0, 11.0]);
    }

    #[test]
    fn a_second_in_an_erosion_area_moves_both_vars_under_one_notify() {
        let mut harness = in_michiae(1);

        on_timer(&mut harness.world, harness.player);

        let dark = var(&harness, DARK_PRESSURE);
        let crystal = var(&harness, CRYSTAL);
        assert!(close(dark, 0.049_998), "{dark}");
        assert!(close(crystal, 300.0 - 0.083_35), "{crystal}");
        assert_eq!(harness.sent_of::<RegionalPlayInfoNotify>().len(), 1);
        assert_eq!(
            harness.take_team_values(),
            [
                sgv(DARK_PRESSURE_SGV, 2.0),
                sgv(CRYSTAL_ENERGY_SGV, crystal)
            ]
        );
    }

    #[test]
    fn a_second_outside_every_erosion_area_only_notifies() {
        let mut harness = in_michiae(0);

        on_timer(&mut harness.world, harness.player);

        assert_eq!(
            (var(&harness, DARK_PRESSURE), var(&harness, CRYSTAL)),
            (0.0, 300.0)
        );
        assert_eq!(harness.sent_of::<RegionalPlayInfoNotify>().len(), 1);
        assert!(harness.take_team_values().is_empty());
    }

    #[test]
    fn the_total_dark_pressure_is_the_base_past_the_ward_plus_the_var_up_to_100() {
        let mut harness = in_michiae(0);
        harness.set_offering_level(harness.player, MICHIAE_OFFERING, 1);

        set_dark_pressure_level(&mut harness.world, harness.player, 1).unwrap();
        set_var(&mut harness.world, harness.player, DARK_PRESSURE, 1.0).unwrap();
        set_var(&mut harness.world, harness.player, DARK_PRESSURE, 95.0).unwrap();

        assert_eq!(
            harness.take_team_values(),
            [
                sgv(DARK_PRESSURE_SGV, 1.0),
                sgv(DARK_PRESSURE_SGV, 2.0),
                sgv(DARK_PRESSURE_SGV, 11.0)
            ]
        );
    }

    #[test]
    fn its_own_offering_levelling_up_sets_the_sgvs_and_refills_the_crystal() {
        let mut harness = in_michiae(0);
        set_var(&mut harness.world, harness.player, CRYSTAL, 10.0).unwrap();
        harness.set_offering_level(harness.player, MICHIAE_OFFERING, 3);
        harness.sent();
        harness.take_team_values();
        let other = OfferingLevelChanged {
            uid: UID,
            offering_id: MICHIAE_OFFERING + 1,
            level: 3,
        };
        let own = OfferingLevelChanged {
            offering_id: MICHIAE_OFFERING,
            ..other
        };

        on_offering_level_changed(&mut harness.world, &other);
        let unmoved = harness.take_team_values();
        on_offering_level_changed(&mut harness.world, &own);

        assert!(unmoved.is_empty());
        assert_eq!(var(&harness, CRYSTAL), 330.0);
        assert_eq!(
            harness.take_team_values(),
            [
                sgv(DARK_PRESSURE_SGV, 0.0),
                sgv(CRYSTAL_LEVEL_SGV, 3.0),
                sgv(CRYSTAL_ENERGY_SGV, 330.0)
            ]
        );
        assert_eq!(harness.sent_of::<RegionalPlayInfoNotify>().len(), 2);
    }

    #[test]
    fn the_notify_carries_the_base_past_the_ward_and_each_vars_max() {
        let mut harness = in_michiae(0);
        harness.set_offering_level(harness.player, MICHIAE_OFFERING, 1);

        set_dark_pressure_level(&mut harness.world, harness.player, 1).unwrap();

        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let [notify] = &notifies[..] else {
            panic!("one notify expected, got {notifies:?}");
        };
        let [dark, crystal] = &notify.var_list[..] else {
            panic!("two vars expected, got {:?}", notify.var_list);
        };
        assert!(close(dark.base_value, 9.0), "{dark:?}");
        assert_eq!((dark.r#type, dark.max_value), (2500, 100.0));
        assert_eq!(
            (crystal.r#type, crystal.base_value, crystal.max_value),
            (2501, 0.0, 300.0)
        );
    }

    #[test]
    fn entering_its_bound_scene_sets_all_three_sgvs() {
        let mut harness = in_michiae(0);
        harness.set_offering_level(harness.player, MICHIAE_OFFERING, 2);

        post_enter_scene(&mut harness.world, harness.player, LIGHT_STONE_SCENE);
        post_enter_scene(&mut harness.world, harness.player, MICHIAE_SCENE);

        assert_eq!(
            harness.take_team_values(),
            [
                sgv(DARK_PRESSURE_SGV, 0.0),
                sgv(CRYSTAL_ENERGY_SGV, 300.0),
                sgv(CRYSTAL_LEVEL_SGV, 2.0)
            ]
        );
    }
}
