use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_world_combat::{DebtHeal, change_hp_debts, heal_paying_debts};

use crate::exec::{ExecCtx, ExecError, eval, note_unimplemented};

type HealPaying = fn(&mut World, Entity, f32, bool) -> DebtHeal;

/// world-combat's HP debt calls.
///
/// The plugin installs `COMBAT`, tests may swap them.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct HpDebtHooks {
    /// `change_hp_debts(avatar, delta, tag)`.
    pub change: Option<fn(&mut World, Entity, f32, &str)>,
    /// `heal_paying_debts(avatar, amount, mute)`, which heals what the debt leaves.
    pub heal_paying: Option<HealPaying>,
}

impl HpDebtHooks {
    pub const COMBAT: Self = Self {
        change: Some(change),
        heal_paying: Some(heal_paying),
    };
}

fn change(world: &mut World, avatar: Entity, delta: f32, tag: &str) {
    change_hp_debts(world, avatar, delta, tag);
}

fn heal_paying(world: &mut World, avatar: Entity, amount: f32, mute: bool) -> DebtHeal {
    heal_paying_debts(world, avatar, amount, mute)
}

pub(in crate::exec::actions) fn add_hp_debts(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    change_debts(world, ctx, action, 1.0)
}

pub(in crate::exec::actions) fn reduce_hp_debts(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    change_debts(world, ctx, action, -1.0)
}

/// Changes an avatar's HP debt by `sign` times the evaluated value, ignoring other targets.
fn change_debts(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
    sign: f32,
) -> Result<(), ExecError> {
    let ActionParams::HpDebts(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    if world.get::<Avatar>(ctx.target).is_none() {
        return Ok(());
    }

    let Some(change) = world.resource::<HpDebtHooks>().change else {
        note_unimplemented(world, &action.type_name);
        return Ok(());
    };

    let value = eval(world, ctx, &action.type_name, &params.value);
    change(world, ctx.target, sign * value, &params.hp_debt_tag);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, ConfigTypeName, DynamicFloat, HealHpParams, HpDebtsParams, Site,
    };
    use open_shen_types::FightProp;
    use open_shen_world_combat::{FightProps, Layer};

    use super::*;
    use crate::exec::UnimplementedStats;
    use crate::exec::testing::{Stage, action, on_added};

    #[derive(Resource, Default)]
    struct Changes(Vec<(Entity, f32, String)>);

    fn record(world: &mut World, entity: Entity, delta: f32, tag: &str) {
        world
            .get_resource_or_init::<Changes>()
            .0
            .push((entity, delta, tag.to_owned()));
    }

    fn debts(kind: ActionKind, value: f32) -> Site {
        let params = HpDebtsParams {
            value: DynamicFloat::Const(value),
            hp_debt_tag: "Mark".to_owned(),
        };
        action(kind, ActionParams::HpDebts(params))
    }

    fn hooked() -> Stage {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        stage.harness.world.resource_mut::<HpDebtHooks>().change = Some(record);

        stage
    }

    fn changes(stage: &mut Stage) -> Vec<(Entity, f32, String)> {
        let world = &mut stage.harness.world;
        world.get_resource_or_init::<Changes>().0.clone()
    }

    #[test]
    fn add_hp_debts_raises_the_debt_by_value() {
        let mut stage = hooked();
        let avatar = stage.avatar;
        let sites = vec![(on_added(1), debts(ActionKind::AddHpDebts, 300.0))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(changes(&mut stage), [(avatar, 300.0, "Mark".to_owned())]);
    }

    #[test]
    fn reduce_hp_debts_lowers_it() {
        let mut stage = hooked();
        let avatar = stage.avatar;
        let sites = vec![(on_added(1), debts(ActionKind::ReduceHpDebts, 120.0))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(changes(&mut stage), [(avatar, -120.0, "Mark".to_owned())]);
    }

    #[test]
    fn a_debt_action_on_a_monster_does_nothing() {
        let mut stage = hooked();
        let (avatar, monster) = (stage.avatar, stage.monster);
        let sites = vec![(on_added(1), debts(ActionKind::AddHpDebts, 300.0))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert!(changes(&mut stage).is_empty());
    }

    fn debt(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.get(FightProp::CurHpDebts, Layer::Base)
    }

    #[test]
    fn add_hp_debts_reaches_world_combat_once_installed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let sites = vec![
            (on_added(1), debts(ActionKind::AddHpDebts, 300.0)),
            (on_added(2), debts(ActionKind::ReduceHpDebts, 120.0)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!(debt(&stage), 300.0);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(debt(&stage), 180.0);
    }

    #[test]
    fn a_heal_on_an_indebted_avatar_pays_the_debt_first() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let heal = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ..HealHpParams::default()
        };

        let sites = vec![
            (on_added(1), debts(ActionKind::AddHpDebts, 300.0)),
            (
                on_added(2),
                action(ActionKind::HealHp, ActionParams::HealHp(Box::new(heal))),
            ),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());

        assert_eq!(debt(&stage), 200.0);
        assert_eq!(stage.hp(avatar), 1000.0);
    }

    #[test]
    fn a_debt_action_without_the_hook_counts_as_unimplemented() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        stage.harness.world.insert_resource(HpDebtHooks::default());
        let avatar = stage.avatar;
        let sites = vec![(on_added(1), debts(ActionKind::AddHpDebts, 300.0))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let stats = stage.harness.world.resource::<UnimplementedStats>();
        assert_eq!(stats.0[&ConfigTypeName("AddHPDebts".into())], 1);
    }
}
