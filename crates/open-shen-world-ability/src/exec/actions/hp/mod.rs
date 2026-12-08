pub(super) mod debt;
pub(super) mod revive;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::PropChangeReason;
use open_shen_resources::{
    ActionParams, ConfigAbility, ConfigAction, ConfigTypeName, DynamicFloat, HealHpParams,
    LoseHpParams,
};
use open_shen_types::{FightProp, LifeState};
use open_shen_world_combat::{
    DebtHeal, EnergyGain, FightProps, HpChange, HpGuards, HpOutcome, HpReason, Layer, Life,
    add_energy, change_hp, notify_being_healed,
};
use tracing::debug;

use crate::exec::actions::HpDebtHooks;
use crate::exec::mixins::debt::switch_heal;
use crate::exec::{ExecCtx, ExecError, eval, prop};
use crate::instance::Abilities;
use crate::modifier::Modifiers;

/// Caps every loss.
const MAX_LOSS: f32 = 9_999_999.0;

/// Heals the target.
pub(super) fn heal_hp(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::HealHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let (caster, target) = (ctx.caster, ctx.target);
    let amount = heal_amount(world, ctx, &action.type_name, params, target);

    let dead = world
        .get::<Life>(target)
        .is_some_and(|life| life.state == LifeState::Dead);
    let locked = world
        .get::<HpGuards>(target)
        .is_some_and(|guards| guards.lock_heal.is_set());
    if dead || locked {
        debug!("{target}: heal of {amount} skipped, dead {dead}, heal locked {locked}");
        return Ok(());
    }

    let avatar = world.get::<Avatar>(target).is_some();
    if avatar && full_without_debt(world, target) {
        debug!("{target}: heal of {amount} skipped at full HP without debt");
        return Ok(());
    }

    let tag = &params.heal_tag;
    if let Some(real) = land_heal(world, caster, target, amount, tag, params.mute_heal_effect) {
        notify_healed(world, ctx, target, amount, real, tag);
    }

    Ok(())
}

/// A heal past its guards: debt first on an avatar.
///
/// `None` when a heal switch made it debt.
pub(crate) fn land_heal(
    world: &mut World,
    caster: Entity,
    target: Entity,
    amount: f32,
    tag: &str,
    mute: bool,
) -> Option<f32> {
    let avatar = world.get::<Avatar>(target).is_some();
    if avatar && switch_heal(world, target, amount, tag) {
        return None;
    }

    let heal_paying = world.resource::<HpDebtHooks>().heal_paying;
    if let Some(heal_paying) = heal_paying.filter(|_| avatar) {
        let DebtHeal { repaid, healed } = heal_paying(world, target, amount, mute);
        return Some(repaid + healed);
    }

    let change = HpChange {
        source: Some(caster),
        ..HpChange::new(amount, HpReason::AddAbility)
    };

    let real = match change_hp(world, target, change) {
        HpOutcome::Changed { real_delta } | HpOutcome::Killed { real_delta } => real_delta,
        HpOutcome::Unchanged(_) => 0.0,
    };

    Some(real)
}

/// Tells the client the target was healed.
///
/// Sends nothing without the invoking player.
pub(super) fn notify_healed(
    world: &mut World,
    ctx: &ExecCtx,
    target: Entity,
    amount: f32,
    real: f32,
    heal_tag: &str,
) {
    if ctx.sender.is_some() {
        notify_being_healed(world, Some(ctx.caster), target, amount, real, heal_tag);
    }
}

/// Whether `avatar` is at full HP with no debt, checked before any heal switch.
fn full_without_debt(world: &World, avatar: Entity) -> bool {
    world.get::<FightProps>(avatar).is_some_and(|props| {
        props.cur_hp() >= props.max_hp() && props.get(FightProp::CurHpDebts, Layer::Base) <= 0.0
    })
}

/// The amount a heal gives `target`.
pub(super) fn heal_amount(
    world: &World,
    ctx: &ExecCtx,
    kind: &ConfigTypeName,
    params: &HealHpParams,
    target: Entity,
) -> f32 {
    let caster = ctx.caster;
    let amount = eval(world, ctx, kind, &params.amount)
        + max_hp(world, caster) * eval(world, ctx, kind, &params.amount_by_caster_max_hp_ratio)
        + prop(world, caster, FightProp::CurAttack)
            * eval(world, ctx, kind, &params.amount_by_caster_attack_ratio)
        + max_hp(world, target) * eval(world, ctx, kind, &params.amount_by_target_max_hp_ratio)
        + cur_hp(world, target) * eval(world, ctx, kind, &params.amount_by_target_current_hp_ratio);
    let bonus = if params.ignore_ability_property {
        1.0
    } else {
        1.0 + prop(world, caster, FightProp::HealAdd) + prop(world, target, FightProp::HealedAdd)
    };

    (amount * params.heal_ratio * bonus).max(0.0)
}

/// Takes HP off the target.
///
/// `disableWhenLoading` is not read.
pub(super) fn lose_hp(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::LoseHp(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let target = ctx.target;
    let guards = world.get::<HpGuards>(target).copied().unwrap_or_default();
    if (params.enable_invincible && guards.invincible.is_set())
        || (params.enable_lock_hp && guards.lock_hp.is_set())
    {
        debug!("{target}: loss skipped under its HP guards");
        return Ok(());
    }

    let (amount, held) = loss_amount(world, ctx, &action.type_name, params);

    let change = HpChange {
        source: Some(ctx.caster),
        ability: held.then(|| ability_config(world, ctx)).flatten(),
        ..HpChange::new(-amount, HpReason::SubAbility)
    };

    change_hp(world, target, change);

    Ok(())
}

/// The HP a `LoseHP` takes and whether the caster's parent ability is held.
fn loss_amount(
    world: &World,
    ctx: &ExecCtx,
    kind: &ConfigTypeName,
    params: &LoseHpParams,
) -> (f32, bool) {
    let target = ctx.target;
    let caster = ctx.caster;
    let parented = ctx.modifier.is_none_or(|key| {
        world
            .get::<Modifiers>(ctx.entity)
            .and_then(|modifiers| modifiers.get(key))
            .is_some_and(|applied| applied.parent_entity.is_some())
    });

    let held = parented
        && world
            .get::<Abilities>(caster)
            .is_some_and(|abilities| abilities.get(ctx.ability).is_some());
    let value = |value: &DynamicFloat| {
        if held {
            eval(world, ctx, kind, value)
        } else {
            fixed(value)
        }
    };

    let by_caster = if held {
        max_hp(world, caster) * value(&params.amount_by_caster_max_hp_ratio)
            + prop(world, caster, FightProp::CurAttack)
                * value(&params.amount_by_caster_attack_ratio)
    } else {
        0.0
    };

    let (max, cur) = (max_hp(world, target), cur_hp(world, target));
    let mut amount = value(&params.amount).max(0.0)
        + by_caster
        + max * value(&params.amount_by_target_max_hp_ratio)
        + cur * value(&params.amount_by_target_current_hp_ratio);
    let limbo = value(&params.limbo_by_target_max_hp_ratio);
    if limbo > f32::EPSILON {
        amount = amount.min((cur - (limbo * max).max(1.0)).max(0.0));
    }

    amount = amount.clamp(0.0, MAX_LOSS);
    if !params.lethal && amount + 0.01 > cur {
        amount = 0.0;
    }

    (amount, held)
}

/// What `LoseHP` reads with no parent ability: 0 for a key or expression.
fn fixed(value: &DynamicFloat) -> f32 {
    match value {
        DynamicFloat::Const(value) => *value,
        DynamicFloat::Key(_) | DynamicFloat::Expr(_) => 0.0,
    }
}

/// Energy goes first, the uncovered rest is lost as HP.
pub(super) fn attack_by_energy(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::AttackByEnergy(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let target = ctx.target;
    let cost = eval(world, ctx, &action.type_name, &params.energy).max(0.0);
    if cost < f32::EPSILON {
        debug!("{target}: attack by energy costing nothing skipped");
        return Ok(());
    }

    let energy = world
        .get::<FightProps>(target)
        .and_then(FightProps::energy)
        .map_or(0.0, |(_, cur, _)| cur);
    if energy >= cost - f32::EPSILON {
        spend_energy(world, target, cost);
        return Ok(());
    }

    spend_energy(world, target, energy);
    let rest = cost - energy;
    let loss = (params.over_damage_ratio * rest
        + params.over_damage_max_hp_ratio * (rest / cost * max_hp(world, target)))
    .min(MAX_LOSS);
    let guards = world.get::<HpGuards>(target).copied().unwrap_or_default();
    if guards.blocks_damage() {
        debug!("{target}: attack by energy of {loss} HP blocked by its HP guards");
        return Ok(());
    }

    let change = HpChange {
        source: Some(ctx.caster),
        ability: ability_config(world, ctx),
        ..HpChange::new(-loss, HpReason::AttackByEnergy)
    };

    change_hp(world, target, change);

    Ok(())
}

/// The ability instance the action runs on.
fn ability_config(world: &World, ctx: &ExecCtx) -> Option<Arc<ConfigAbility>> {
    let abilities = world.get::<Abilities>(ctx.caster)?;
    Some(abilities.get(ctx.ability)?.config.clone())
}

/// Spends energy with a notify that names no reason.
fn spend_energy(world: &mut World, entity: Entity, amount: f32) {
    let gain = EnergyGain::Flat(-amount);
    add_energy(world, entity, gain, PropChangeReason::NONE, &[]);
}

fn max_hp(world: &World, entity: Entity) -> f32 {
    world
        .get::<FightProps>(entity)
        .map_or(0.0, FightProps::max_hp)
}

fn cur_hp(world: &World, entity: Entity) -> f32 {
    world
        .get::<FightProps>(entity)
        .map_or(0.0, FightProps::cur_hp)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{CombatInvocationsNotify, EvtBeingHealedNotify};
    use open_shen_resources::{
        ActionKind, AttackByEnergyParams, DynamicFloat, HealHpParams, LoseHpParams, Site,
    };
    use open_shen_types::Uid;
    use open_shen_world_combat::{AvatarDied, PileSlot};
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const BASE: [(FightProp, f32); 3] = [
        (FightProp::BaseHp, 1000.0),
        (FightProp::BaseAttack, 100.0),
        (FightProp::HealAdd, 0.5),
    ];

    fn heal(params: HealHpParams) -> Site {
        action(ActionKind::HealHp, ActionParams::HealHp(Box::new(params)))
    }

    fn lose(params: LoseHpParams) -> Site {
        action(ActionKind::LoseHp, ActionParams::LoseHp(Box::new(params)))
    }

    fn wound(stage: &mut Stage, entity: Entity, to: f32) {
        let hp = stage.hp(entity);
        let world = &mut stage.harness.world;
        change_hp(world, entity, HpChange::new(to - hp, HpReason::SubGm));
    }

    #[test]
    fn a_heal_adds_its_ratios_then_the_heal_bonus() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let healed = [(FightProp::BaseHp, 1000.0), (FightProp::HealedAdd, 0.5)];
        stage.props(monster, &healed);
        wound(&mut stage, monster, 100.0);
        let params = HealHpParams {
            amount: DynamicFloat::Const(10.0),
            amount_by_caster_attack_ratio: DynamicFloat::Const(1.0),
            amount_by_target_max_hp_ratio: DynamicFloat::Const(0.1),
            amount_by_target_current_hp_ratio: DynamicFloat::Const(0.5),
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        // (10 + 100 + 100 + 50) * (1 + caster's 0.5 + target's 0.5 healed bonus).
        assert_eq!(stage.hp(monster), 100.0 + 260.0 * 2.0);
    }

    #[test]
    fn ignoring_ability_properties_skips_the_bonus_but_not_the_heal_ratio() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        wound(&mut stage, avatar, 100.0);
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            heal_ratio: 0.5,
            ignore_ability_property: true,
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(stage.hp(avatar), 150.0);
    }

    #[test]
    fn a_locked_or_dead_target_is_not_healed() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        wound(&mut stage, avatar, 100.0);
        wound(&mut stage, monster, 100.0);
        stage
            .harness
            .world
            .get_mut::<HpGuards>(avatar)
            .unwrap()
            .lock_heal
            .set(PileSlot::Base, true);
        stage.harness.world.get_mut::<Life>(monster).unwrap().state = LifeState::Dead;
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(stage.hp(avatar), 100.0);
        assert_eq!(stage.hp(monster), 100.0);
    }

    #[derive(Resource, Default)]
    struct DebtHeals(Vec<(Entity, f32, bool)>);

    fn pay_debts(world: &mut World, avatar: Entity, amount: f32, mute: bool) -> DebtHeal {
        world
            .get_resource_or_init::<DebtHeals>()
            .0
            .push((avatar, amount, mute));
        DebtHeal::default()
    }

    #[test]
    fn an_avatar_heal_goes_through_the_debt_hook_when_one_is_set() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        wound(&mut stage, avatar, 100.0);
        wound(&mut stage, monster, 100.0);
        stage
            .harness
            .world
            .resource_mut::<HpDebtHooks>()
            .heal_paying = Some(pay_debts);
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ignore_ability_property: true,
            mute_heal_effect: true,
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        let world = &mut stage.harness.world;
        let paid = world.get_resource_or_init::<DebtHeals>().0.clone();
        assert_eq!(paid, [(avatar, 100.0, true)]);
        assert_eq!((stage.hp(avatar), stage.hp(monster)), (100.0, 200.0));
    }

    /// The one `BEING_HEALED_NTF` sent: its receivers and its source, target, heal and real heal.
    fn being_healed(stage: &mut Stage) -> Option<(Vec<Uid>, EvtBeingHealedNotify)> {
        let sent = stage.harness.sent::<CombatInvocationsNotify>();
        let mut entries = sent.into_iter().flat_map(|(recipient, notify)| {
            notify
                .invoke_list
                .into_iter()
                .map(move |entry| (recipient.clone(), entry))
        });

        let (recipient, entry) = entries.next()?;
        assert!(entries.next().is_none(), "more than one combat entry");
        let CombatData::BeingHealedNtf(healed) = entry.combat_data else {
            panic!("not a being healed entry: {entry:?}");
        };

        let Recipient::Players(uids) = recipient else {
            panic!("sent to {recipient:?}");
        };

        Some((uids, healed))
    }

    fn raw_id(stage: &Stage, entity: Entity) -> u32 {
        stage.harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    #[test]
    fn a_heal_sends_the_asked_and_real_heal_to_the_targets_viewers() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        wound(&mut stage, monster, 960.0);
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ignore_ability_property: true,
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);
        stage.harness.sent::<CombatInvocationsNotify>();

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        let (receivers, healed) = being_healed(&mut stage).expect("one entry");
        assert_eq!(receivers, [OWNER]);
        assert_eq!(
            (healed.source_id, healed.target_id),
            (raw_id(&stage, avatar), raw_id(&stage, monster))
        );
        assert_eq!((healed.heal_amount, healed.real_heal_amount), (100.0, 40.0));
    }

    #[test]
    fn a_heal_sends_its_heal_tag() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        wound(&mut stage, monster, 500.0);
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            heal_tag: "Clorinde_ElementalArt_Heal".to_owned(),
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);
        stage.harness.sent::<CombatInvocationsNotify>();

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        let (_, healed) = being_healed(&mut stage).expect("one entry");
        assert_eq!(healed.heal_tag, "Clorinde_ElementalArt_Heal");
    }

    #[test]
    fn an_avatar_heal_reports_what_the_debt_and_hp_took() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        wound(&mut stage, avatar, 950.0);
        open_shen_world_combat::change_hp_debts(&mut stage.harness.world, avatar, 30.0, "");
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ignore_ability_property: true,
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);
        stage.harness.sent::<CombatInvocationsNotify>();

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let (_, healed) = being_healed(&mut stage).expect("one entry");
        assert_eq!((healed.heal_amount, healed.real_heal_amount), (100.0, 80.0));
    }

    #[test]
    fn a_skipped_heal_sends_no_entry() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        wound(&mut stage, monster, 100.0);
        stage.harness.world.get_mut::<Life>(monster).unwrap().state = LifeState::Dead;
        let params = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            ..HealHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), heal(params))], &[]);
        stage.harness.sent::<CombatInvocationsNotify>();

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(being_healed(&mut stage), None);
    }

    #[test]
    fn a_loss_sums_its_ratios_and_a_non_lethal_one_that_would_kill_loses_nothing() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let params = LoseHpParams {
            amount: DynamicFloat::Const(50.0),
            amount_by_caster_max_hp_ratio: DynamicFloat::Const(0.1),
            amount_by_target_current_hp_ratio: DynamicFloat::Const(0.2),
            ..LoseHpParams::default()
        };

        let spared = LoseHpParams {
            amount: DynamicFloat::Const(5000.0),
            lethal: false,
            ..LoseHpParams::default()
        };

        let sites = vec![(on_added(1), lose(params)), (on_added(2), lose(spared))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(stage.hp(monster), 1000.0 - (50.0 + 100.0 + 200.0));
        stage.invoke(
            avatar,
            id,
            on_added(2),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(stage.hp(monster), 650.0);
    }

    #[test]
    fn a_negative_amount_counts_as_zero_before_the_ratios() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let params = LoseHpParams {
            amount: DynamicFloat::Const(-50.0),
            amount_by_target_max_hp_ratio: DynamicFloat::Const(0.1),
            ..LoseHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), lose(params))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(stage.hp(avatar), 900.0);
    }

    #[test]
    fn limbo_keeps_its_share_of_max_hp() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let params = LoseHpParams {
            amount: DynamicFloat::Const(5000.0),
            limbo_by_target_max_hp_ratio: DynamicFloat::Const(0.3),
            ..LoseHpParams::default()
        };

        let id = stage.ability(avatar, vec![(on_added(1), lose(params))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(stage.hp(avatar), 300.0);
    }

    #[test]
    fn a_killing_loss_or_attack_by_energy_names_its_ability_on_the_death() {
        let lethal = LoseHpParams {
            amount: DynamicFloat::Const(5000.0),
            lethal: true,
            ..LoseHpParams::default()
        };

        for site in [lose(lethal), attack_by_energy(5000.0)] {
            let mut stage = Stage::new(&BASE);
            let avatar = stage.avatar;
            let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

            stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

            let died = stage.harness.events::<AvatarDied>();
            let named = died[0]
                .ability
                .as_ref()
                .map(|ability| ability.name.as_str());
            assert_eq!(named, Some("Test_Exec"));
        }
    }

    fn attack_by_energy(cost: f32) -> Site {
        let params = AttackByEnergyParams {
            energy: DynamicFloat::Const(cost),
            over_damage_ratio: 2.0,
            over_damage_max_hp_ratio: 0.1,
        };
        action(
            ActionKind::AttackByEnergy,
            ActionParams::AttackByEnergy(Box::new(params)),
        )
    }

    fn energy(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.energy().unwrap().1
    }

    #[test]
    fn attack_by_energy_spends_energy_before_hp() {
        let mut stage = Stage::new(&[
            (FightProp::BaseHp, 1000.0),
            (FightProp::MaxFireEnergy, 60.0),
        ]);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;
        add_energy(
            world,
            avatar,
            EnergyGain::Flat(30.0),
            PropChangeReason::NONE,
            &[],
        );
        let sites = vec![
            (on_added(1), attack_by_energy(20.0)),
            (on_added(2), attack_by_energy(40.0)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!((energy(&stage), stage.hp(avatar)), (10.0, 1000.0));
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());

        // 30 of 40 uncovered: 2 * 30 + 0.1 * 30 / 40 * 1000.
        assert_eq!((energy(&stage), stage.hp(avatar)), (0.0, 1000.0 - 135.0));
    }

    #[test]
    fn attack_by_energy_skips_an_invincible_target() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage
            .harness
            .world
            .get_mut::<HpGuards>(monster)
            .unwrap()
            .invincible
            .set(PileSlot::Base, true);
        let id = stage.ability(avatar, vec![(on_added(1), attack_by_energy(10.0))], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(stage.hp(monster), 1000.0);
        stage
            .harness
            .world
            .get_mut::<HpGuards>(monster)
            .unwrap()
            .invincible
            .set(PileSlot::Base, false);
        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        // No energy at all: 2 * 10 + 0.1 * 1000.
        assert_eq!(stage.hp(monster), 1000.0 - 120.0);
    }

    #[test]
    fn invincibility_stops_a_loss_only_when_the_config_enables_it() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        stage
            .harness
            .world
            .get_mut::<HpGuards>(avatar)
            .unwrap()
            .invincible
            .set(PileSlot::Base, true);
        let honoured = LoseHpParams {
            amount: DynamicFloat::Const(100.0),
            enable_invincible: true,
            ..LoseHpParams::default()
        };

        let ignored = LoseHpParams {
            amount: DynamicFloat::Const(100.0),
            ..LoseHpParams::default()
        };

        let sites = vec![(on_added(1), lose(honoured)), (on_added(2), lose(ignored))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        assert_eq!(stage.hp(avatar), 1000.0);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        assert_eq!(stage.hp(avatar), 900.0);
    }
}
