//! The crystal toy (official `WidgetToyCrystal`): its quick use spends energy from its meter.

use open_shen_types::Retcode;

use crate::config::WidgetConfig;

/// Official `onQuickUse` through `strictSubVarValue`: the meter's energy left after the cost.
pub fn check_energy(config: &WidgetConfig, energy: f32) -> Result<f32, Retcode> {
    let cost = config.energy_cost;
    let enough = config.meter.is_some() && cost > 0.0 && cost <= energy;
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
        assert_eq!(check_energy(&config, 300.0), Ok(294.0));
        assert_eq!(check_energy(&config, 6.0), Ok(0.0));
    }

    #[test]
    fn a_crystal_toy_short_of_energy_or_without_a_meter_is_refused() {
        let config = crystal();
        let no_meter = WidgetConfig {
            meter: None,
            ..config.clone()
        };
        let free = WidgetConfig {
            energy_cost: 0.0,
            ..config.clone()
        };
        let short = Err(Retcode::WIDGET_TOY_CRYSTAL_ENERGY_NOT_ENOUGH);

        assert_eq!(check_energy(&config, 5.9), short);
        assert_eq!(check_energy(&no_meter, 300.0), short);
        assert_eq!(check_energy(&free, 300.0), short);
    }
}
