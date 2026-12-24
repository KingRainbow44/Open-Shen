//! 7.2's `ChangePhlogiston` action: one `value` moves its player's or its vehicle's phlogiston.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, FrigidCostType};

use crate::exec::mixins::{PhlogistonChange, route_phlogiston};
use crate::exec::{ExecCtx, ExecError, eval};

/// The 7.2 client sends every run as an `ONLY_SERVER` entry with no payload.
pub(super) fn change_phlogiston(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ChangePhlogiston(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let value = eval(world, ctx, &action.type_name, &params.value);
    let change = match params.cost_type {
        FrigidCostType::Cost => PhlogistonChange::By(-value),
        FrigidCostType::Add => PhlogistonChange::By(value),
        FrigidCostType::Set => PhlogistonChange::To(value),
    };

    route_phlogiston(world, ctx, params.target_type, change);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ChangePhlogistonActionParams, DynamicFloat, LocalId, PhlogistonTarget, Site,
    };
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::mixins::{PhlogistonChanged, PhlogistonOverflow, VehiclePhlogistonChanged};
    use crate::exec::testing::{Stage, action};
    use crate::testing::OWNER;

    const SITE: LocalId = LocalId::AbilityAction { config: 0, action: 0 };

    fn change(cost_type: FrigidCostType, target_type: PhlogistonTarget) -> Site {
        let params = ChangePhlogistonActionParams {
            value: DynamicFloat::Const(16.0),
            cost_type,
            target_type,
        };
        action(
            ActionKind::ChangePhlogiston,
            ActionParams::ChangePhlogiston(params),
        )
    }

    fn run(stage: &mut Stage, site: Site) -> Vec<PhlogistonChanged> {
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, site)], &[]);
        stage.invoke(avatar, id, SITE, None, AbilityData::default());

        stage.harness.events::<PhlogistonChanged>()
    }

    #[test]
    fn a_cost_action_spends_its_value_from_the_avatars_player() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let site = change(FrigidCostType::Cost, PhlogistonTarget::Team);

        let changed = run(&mut stage, site);

        let spent = PhlogistonChanged {
            player: stage.harness.player(OWNER),
            change: PhlogistonChange::By(-16.0),
        };

        assert_eq!(changed, [spent]);
    }

    #[test]
    fn an_add_action_adds_its_value_and_a_set_action_sets_it() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);

        run(
            &mut stage,
            change(FrigidCostType::Add, PhlogistonTarget::Auto),
        );
        let changed = run(
            &mut stage,
            change(FrigidCostType::Set, PhlogistonTarget::Own),
        );

        let changes: Vec<PhlogistonChange> = changed.iter().map(|tick| tick.change).collect();
        assert_eq!(
            changes,
            [PhlogistonChange::By(16.0), PhlogistonChange::To(16.0)]
        );
    }

    #[test]
    fn a_vehicle_target_action_moves_its_holders_phlogiston_not_a_players() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let vehicle = stage.monster;
        let site = change(FrigidCostType::Cost, PhlogistonTarget::Vehicle);

        let id = stage.ability(vehicle, vec![(SITE, site)], &[]);
        stage.invoke(vehicle, id, SITE, None, AbilityData::default());

        let spent = VehiclePhlogistonChanged {
            vehicle,
            change: PhlogistonChange::By(-16.0),
            overflow: PhlogistonOverflow::Dropped,
        };
        assert_eq!(stage.harness.events::<PhlogistonChanged>(), []);
        assert_eq!(stage.harness.events::<VehiclePhlogistonChanged>(), [spent]);
    }
}
