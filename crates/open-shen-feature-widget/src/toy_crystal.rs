//! The crystal toy (official `WidgetToyCrystal`): its quick use spends energy from its meter.

use open_shen_types::Retcode;

/// Official `onQuickUse` through `strictSubVarValue`: the meter's energy left after the cost.
pub fn check_energy(cost: f32, energy: f32) -> Result<f32, Retcode> {
    let enough = cost > 0.0 && cost <= energy;
    if !enough {
        return Err(Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH);
    }

    Ok(energy - cost)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::RegionalPlayVarType;

    use super::*;
    use crate::config::WidgetConfig;
    use crate::testing::{CRYSTAL, Harness};

    fn crystal() -> WidgetConfig {
        let harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        WidgetConfig::find(&data, CRYSTAL).unwrap()
    }

    #[test]
    fn a_crystal_toy_spends_its_cost_from_the_meter() {
        let config = crystal();

        assert_eq!(
            config.meter,
            Some(RegionalPlayVarType::MichiaeMatsuriCrystalEnergy)
        );
        assert_eq!(check_energy(config.energy_cost, 300.0), Ok(294.0));
        assert_eq!(check_energy(config.energy_cost, 6.0), Ok(0.0));
    }

    #[test]
    fn a_crystal_toy_short_of_energy_or_free_is_refused() {
        let short = Err(Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH);

        assert_eq!(check_energy(6.0, 5.9), short);
        assert_eq!(check_energy(0.0, 300.0), short);
    }
}
