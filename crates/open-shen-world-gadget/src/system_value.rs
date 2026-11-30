//! The ability actions that write a level's `ElementCoeffExcelConfigData` value to the server map.

use std::sync::Once;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, SystemValueType};
use open_shen_world_ability::exec::try_eval;
use open_shen_world_ability::{ExecCtx, ExecError, set_server_override};
use open_shen_world_combat::{MasteryCurve, creature_level, mastery_bonus};
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::monster::Monster;
use crate::monster::level::dungeon_revise_level;

/// Where an `ElementLevelCo` target stands, which official reads its level from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    OffScene,
    Dungeon { revise_level: u32 },
    OpenWorldMonster,
    OpenWorld,
}

/// Official `setSystemValueToOverrideMapHandler`, with 7.2's configured `level`.
pub(crate) fn set_system_value_to_override_map(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::SystemValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let configured = try_eval(world, ctx, &action.type_name, &params.level);
    let own = creature_level(world, ctx.target);
    let place = place(world, ctx.target);
    let Some(level) = system_value_level(params.value_type, configured, place, own) else {
        debug!("{}: no level for {}", ctx.target, params.key);
        return Ok(());
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.ability().element_coeffs.get(level) else {
        debug!("{}: no element coeff row at level {level}", ctx.target);
        return Ok(());
    };

    let add_hurt = mastery_or_zero(world, ctx.target, MasteryCurve::AddHurt);
    let value = row.system_value(params.value_type, add_hurt);
    set_server_override(world, ctx, &params.key, value);
    Ok(())
}

/// Official `setCrystalShieldHpToOverrideMapHandler`, at the target's own level.
pub(crate) fn set_crystal_shield_hp_to_override_map(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CrystalShieldHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(level) = creature_level(world, ctx.target) else {
        debug!("{}: a crystal shield on a target with no level", ctx.target);
        return Ok(());
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.ability().element_coeffs.get(level) else {
        debug!("{}: no element coeff row at level {level}", ctx.target);
        return Ok(());
    };

    let delta = mastery_or_zero(world, ctx.target, MasteryCurve::CrystalShieldHp);
    let value = (delta + 1.0) * row.player_shield_level_co;
    set_server_override(world, ctx, &params.override_map_key, value);
    Ok(())
}

fn mastery_or_zero(world: &World, target: Entity, curve: MasteryCurve) -> f32 {
    static MISSING: Once = Once::new();

    mastery_bonus(world, target, curve).unwrap_or_else(|| {
        MISSING.call_once(|| {
            debug!("no CONST_VALUE_ELEMENT_MASTERY_PARAM: system values skip mastery")
        });
        0.0
    })
}

fn place(world: &World, target: Entity) -> Place {
    let Some(at) = world.get::<InScene>(target) else {
        return Place::OffScene;
    };

    match dungeon_revise_level(world, at.scene) {
        Some(revise_level) => Place::Dungeon { revise_level },
        None if world.get::<Monster>(target).is_some() => Place::OpenWorldMonster,
        None => Place::OpenWorld,
    }
}

/// A 7.2 `level` at or above 0 is used as given, an unset one writes nothing; below 0, official's.
fn system_value_level(
    value_type: SystemValueType,
    configured: Option<f32>,
    place: Place,
    own: Option<u32>,
) -> Option<u32> {
    let configured = configured?;
    if configured >= 0.0 {
        return Some(configured as u32);
    }
    if value_type != SystemValueType::ElementLevelCo {
        return own;
    }

    match place {
        Place::OffScene => None,
        Place::Dungeon { revise_level } => Some(revise_level),
        // The pack lacks official's area level; a monster's own level is the fallback.
        Place::OpenWorldMonster => own,
        // A gadget's or avatar's own level is far off its area's; writing none keeps the client's.
        Place::OpenWorld => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUNGEON: Place = Place::Dungeon { revise_level: 25 };

    #[test]
    fn a_level_at_or_above_zero_is_used_as_given() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(30.0), DUNGEON, Some(90)),
            Some(30)
        );
        assert_eq!(
            system_value_level(element, Some(0.0), Place::OffScene, None),
            Some(0)
        );
        let shield = SystemValueType::PlayerShieldLevelCo;
        assert_eq!(
            system_value_level(shield, Some(12.0), Place::OpenWorld, Some(90)),
            Some(12)
        );
    }

    #[test]
    fn an_unset_level_writes_nothing() {
        let element = SystemValueType::ElementLevelCo;
        let shield = SystemValueType::PlayerShieldLevelCo;

        assert_eq!(system_value_level(element, None, DUNGEON, Some(90)), None);
        assert_eq!(
            system_value_level(shield, None, Place::OpenWorldMonster, Some(90)),
            None
        );
    }

    #[test]
    fn an_element_level_co_takes_the_dungeon_revise_level_in_a_dungeon() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), DUNGEON, Some(90)),
            Some(25)
        );
    }

    #[test]
    fn an_open_world_element_level_co_falls_back_to_a_monsters_own_level() {
        let element = SystemValueType::ElementLevelCo;
        let monster = Place::OpenWorldMonster;

        assert_eq!(
            system_value_level(element, Some(-1.0), monster, Some(72)),
            Some(72)
        );
        assert_eq!(system_value_level(element, Some(-1.0), monster, None), None);
    }

    #[test]
    fn an_open_world_element_level_co_on_another_target_writes_nothing() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), Place::OpenWorld, Some(1)),
            None
        );
    }

    #[test]
    fn an_element_level_co_off_any_scene_has_no_level() {
        let element = SystemValueType::ElementLevelCo;

        assert_eq!(
            system_value_level(element, Some(-1.0), Place::OffScene, Some(90)),
            None
        );
    }

    #[test]
    fn a_player_type_takes_the_targets_level() {
        for value_type in [
            SystemValueType::None,
            SystemValueType::PlayerElementLevelCo,
            SystemValueType::PlayerShieldLevelCo,
            SystemValueType::PlayerElementLevelCoWithMastery,
        ] {
            assert_eq!(
                system_value_level(value_type, Some(-1.0), DUNGEON, Some(80)),
                Some(80)
            );
            assert_eq!(
                system_value_level(value_type, Some(-1.0), Place::OpenWorld, Some(80)),
                Some(80)
            );
            assert_eq!(
                system_value_level(value_type, Some(-1.0), Place::OffScene, None),
                None
            );
        }
    }
}
