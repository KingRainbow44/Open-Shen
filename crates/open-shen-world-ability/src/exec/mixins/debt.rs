//! The HP debt mixins, as Starlight (kitkat-multiverse) runs them on 7.0; 3.4 has neither.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{
    ConfigMixin, ConfigPredicate, MixinKind, MixinParams, PredicateKind, PredicateParams, Site,
};
use open_shen_world_combat::{clear_hp_debt_limit, set_hp_debt_limit};
use tracing::debug;

use crate::exec::actions::HpDebtHooks;
use crate::exec::mixins::{
    MixinSlot, MixinSource, MixinState, MixinStates, hook_ctx, hook_eval, set_state, slot_config,
};
use crate::exec::predicates::{PredicateCtx, run_predicates};
use crate::exec::{ExecCtx, ExecError, MixinHooks};
use crate::ids::InstancedAbilityId;
use crate::modifier::Modifiers;

/// `LimitHpDebtsByTagMixin`: the cap lives as long as its modifier.
pub(super) const LIMIT: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(limit_added),
    on_removed: Some(limit_removed),
    on_owner_killed: None,
};

/// `SwitchHealToHPDebtsMixin`: held for `HealHP`, and run on its own invoke.
pub(super) const SWITCH: MixinHooks = MixinHooks {
    on_invoke: Some(switch_invoke),
    on_added: Some(switch_added),
    on_removed: None,
    on_owner_killed: None,
};

fn limit_added(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::LimitHpDebts(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    // 7.2 hides both field names; an unnamed ratio means no cap at all.
    let Some(ratio) = &params.max_hp_debt_ratio else {
        return Ok(());
    };
    let ratio = hook_eval(world, ctx, mixin, ratio);

    set_hp_debt_limit(world, ctx.entity, ratio, params.hp_debt_tags.clone());
    Ok(())
}

fn limit_removed(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::LimitHpDebts(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    if params.max_hp_debt_ratio.is_some() {
        clear_hp_debt_limit(world, ctx.entity);
    }
    Ok(())
}

fn switch_added(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    set_state(
        world,
        ctx.entity,
        slot,
        MixinKind::SwitchHealToHpDebts,
        MixinState::Held,
    );
    Ok(())
}

/// The invoke carries no dump type; Starlight reads field 1 `heal_amount`, field 2 `heal_tag`.
fn switch_invoke(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    // That layout is unverified on 7.2, so its tag can't decide a heal tag check.
    if holds(&mixin.predicates, PredicateKind::HealTag) {
        debug!(
            "{}: switch heal invoke left inert under a heal tag check",
            ctx.entity
        );
        return Ok(());
    }

    let AbilityData::Raw { bytes, .. } = ctx.payload else {
        debug!("{}: switch heal invoke without a raw payload", ctx.entity);
        return Ok(());
    };
    let Some((amount, tag)) = decode_switch(bytes) else {
        debug!("{}: switch heal payload does not decode", ctx.entity);
        return Ok(());
    };

    switch_one(world, ctx, mixin, ctx.entity, amount, &tag);
    Ok(())
}

/// `(heal_amount, heal_tag)` from the raw payload; `None` for anything else.
fn decode_switch(bytes: &[u8]) -> Option<(f32, String)> {
    let mut amount = None;
    let mut tag = None;
    let mut rest = bytes;
    while !rest.is_empty() {
        let (key, after) = varint(rest)?;
        rest = after;
        match (key >> 3, (key & 7) as u8) {
            (1, 5) => {
                let (value, after) = rest.split_first_chunk::<4>()?;
                amount = Some(f32::from_le_bytes(*value));
                rest = after;
            }
            (2, 2) => {
                let (value, after) = length_delimited(rest)?;
                tag = Some(String::from_utf8(value.to_vec()).ok()?);
                rest = after;
            }
            (_, wire) => rest = skip_field(rest, wire)?,
        }
    }
    // A client heal is never negative, and NaN would poison the debt prop.
    let amount = amount.filter(|amount| amount.is_finite() && *amount >= 0.0)?;
    Some((amount, tag.unwrap_or_default()))
}

/// `HealHP` on `avatar`: true when any held switch turned `amount` into debt, so nothing heals.
pub(crate) fn switch_heal(world: &mut World, avatar: Entity, amount: f32, tag: &str) -> bool {
    let Some(states) = world.get::<MixinStates>(avatar) else {
        return false;
    };
    let held: Vec<MixinSlot> = states
        .iter()
        .filter(|(_, kind, _)| *kind == MixinKind::SwitchHealToHpDebts)
        .map(|(slot, _, _)| slot)
        .collect();

    let mut switched = false;
    for slot in held {
        let Some(config) = slot_config(world, avatar, slot) else {
            continue;
        };
        let Some(Site::Mixin(mixin)) = config.sites.get(slot.local_id) else {
            continue;
        };
        let ctx = slot_ctx(world, avatar, slot);
        switched |= switch_one(world, &ctx, mixin, avatar, amount, tag);
    }
    switched
}

/// The hook context of the mixin at `slot`: a modifier's caster is its parent entity.
fn slot_ctx(world: &World, holder: Entity, slot: MixinSlot) -> ExecCtx<'static> {
    match slot.source {
        MixinSource::Ability(id) => hook_ctx(holder, holder, id, None),
        MixinSource::Modifier(key) => {
            let modifier = world
                .get::<Modifiers>(holder)
                .and_then(|modifiers| modifiers.get(key));
            let caster = modifier
                .and_then(|modifier| modifier.parent_entity)
                .unwrap_or(holder);
            let ability =
                modifier.map_or(InstancedAbilityId(0), |modifier| modifier.parent_ability);
            hook_ctx(holder, caster, ability, Some(key))
        }
    }
}

/// One switch: when its predicates pass on `avatar`, `amount * ratio` goes to debt instead.
fn switch_one(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    avatar: Entity,
    amount: f32,
    tag: &str,
) -> bool {
    let MixinParams::SwitchHeal(params) = &mixin.params else {
        return false;
    };
    let Some(change) = world.resource::<HpDebtHooks>().change else {
        return false;
    };
    if holds(&mixin.predicates, PredicateKind::Other) {
        debug!("{avatar}: heal switch left inert on a predicate the server cannot read");
        return false;
    }
    let predicate_ctx = PredicateCtx {
        exec: ctx,
        target: Some(avatar),
        attack_angle: None,
        hit: None,
        heal_tag: Some(tag),
    };
    if !run_predicates(world, &predicate_ctx, &mixin.predicates) {
        return false;
    }

    let ratio = hook_eval(world, ctx, mixin, &params.ratio);
    change(world, avatar, amount * ratio, tag);
    true
}

/// `kind` anywhere in the tree; `Other` is one the server cannot read, and true or false misheal.
fn holds(predicates: &[ConfigPredicate], kind: PredicateKind) -> bool {
    predicates.iter().any(|predicate| match &predicate.params {
        PredicateParams::Nested(children) => holds(children, kind),
        _ => predicate.kind == kind,
    })
}

fn length_delimited(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = varint(bytes)?;
    let len = usize::try_from(len).ok()?;
    (rest.len() >= len).then(|| rest.split_at(len))
}

fn varint(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for (i, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value, &bytes[i + 1..]));
        }
    }
    None
}

fn skip_field(bytes: &[u8], wire: u8) -> Option<&[u8]> {
    match wire {
        0 => varint(bytes).map(|(_, rest)| rest),
        1 => bytes.get(8..),
        2 => length_delimited(bytes).map(|(_, rest)| rest),
        5 => bytes.get(4..),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AbilityInvokeArgument, AbilityInvokeEntryHead};
    use open_shen_resources::{
        ActionKind, ActionParams, ActionTarget, ConfigPredicate, ConfigTypeName, DynamicFloat,
        HealHpParams, LimitHpDebtsParams, LocalId, PredicateKind, PredicateParams,
        SwitchHealParams,
    };
    use open_shen_types::FightProp;
    use open_shen_world_combat::{FightProps, HpDebtLimit, Layer};

    use super::*;
    use crate::exec::testing::{Stage, action, mixin, on_added};

    const MIXIN: LocalId = LocalId::ModifierMixin {
        modifier: 0,
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn debt(stage: &Stage) -> f32 {
        let props = stage.harness.world.get::<FightProps>(stage.avatar).unwrap();
        props.get(FightProp::CurHpDebts, Layer::Base)
    }

    fn switch(predicates: Vec<ConfigPredicate>) -> Site {
        let params = SwitchHealParams {
            ratio: DynamicFloat::Const(2.0),
        };
        let Site::Mixin(mut switch) = mixin(
            MixinKind::SwitchHealToHpDebts,
            MixinParams::SwitchHeal(params),
        ) else {
            unreachable!();
        };
        switch.predicates = predicates;
        Site::Mixin(switch)
    }

    fn heal() -> Site {
        tagged_heal("")
    }

    fn tagged_heal(tag: &str) -> Site {
        let heal = HealHpParams {
            amount: DynamicFloat::Const(100.0),
            heal_tag: tag.to_owned(),
            ..HealHpParams::default()
        };
        action(ActionKind::HealHp, ActionParams::HealHp(Box::new(heal)))
    }

    fn not_self() -> ConfigPredicate {
        ConfigPredicate {
            kind: PredicateKind::TargetIsSelf,
            type_name: ConfigTypeName("ByTargetIsSelf".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Is(false),
        }
    }

    /// A damaged avatar holding the switch through modifier 3, and a heal site.
    fn switched(predicates: Vec<ConfigPredicate>) -> (Stage, crate::ids::InstancedAbilityId) {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let sites = vec![(MIXIN, switch(predicates)), (on_added(1), heal())];
        let id = stage.ability_with(avatar, sites, &[], 1);
        stage.apply(avatar, id, 0, 3);
        open_shen_world_combat::set_hp_ratio(&mut stage.harness.world, avatar, 0.5);
        (stage, id)
    }

    #[test]
    fn switch_heal_to_hp_debts_turns_a_heal_into_debt() {
        let (mut stage, id) = switched(Vec::new());
        let avatar = stage.avatar;

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 200.0);
        assert_eq!(stage.hp(avatar), 500.0);
    }

    /// Clorinde's 7.2 shape: no debt for her own skill's heal, every other heal goes to debt.
    fn not_her_own_heal() -> Vec<ConfigPredicate> {
        let tag = ConfigPredicate {
            kind: PredicateKind::HealTag,
            type_name: ConfigTypeName("EKFEGIIACOL".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Names(vec![OWN_HEAL.to_owned()]),
        };
        vec![ConfigPredicate {
            kind: PredicateKind::Not,
            type_name: ConfigTypeName("ByNot".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Nested(vec![tag]),
        }]
    }

    const OWN_HEAL: &str = "Clorinde_ElementalArt_Heal";

    #[test]
    fn a_switch_spares_the_heal_its_tag_check_lists() {
        let (mut stage, id) = switched(not_her_own_heal());
        let avatar = stage.avatar;
        let own = stage.ability(avatar, vec![(on_added(1), tagged_heal(OWN_HEAL))], &[]);

        stage.invoke(avatar, own, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 0.0);
        assert_eq!(stage.hp(avatar), 600.0);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 200.0);
        assert_eq!(stage.hp(avatar), 600.0);
    }

    #[test]
    fn a_switch_invoke_under_a_heal_tag_check_stays_inert() {
        let (mut stage, id) = switched(not_her_own_heal());
        let avatar = stage.avatar;
        let invoke = |stage: &mut Stage, tag: &str| {
            let mut bytes = vec![0x0D];
            bytes.extend_from_slice(&50.0f32.to_le_bytes());
            bytes.push(0x12);
            bytes.push(tag.len() as u8);
            bytes.extend_from_slice(tag.as_bytes());
            let head = AbilityInvokeEntryHead {
                instanced_ability_id: id.0,
                instanced_modifier_id: 3,
                local_id: MIXIN.encode(),
                ..AbilityInvokeEntryHead::default()
            };
            let payload = AbilityData::Raw {
                argument: AbilityInvokeArgument(123),
                origin: 72,
                bytes,
            };
            stage.invoke_head(avatar, head, payload);
        };

        invoke(&mut stage, OWN_HEAL);
        invoke(&mut stage, "ReHPFoodHeal");

        assert_eq!(debt(&stage), 0.0);
        assert_eq!(stage.hp(avatar), 500.0);
    }

    #[test]
    fn a_full_avatar_without_debt_skips_the_switch() {
        let (mut stage, id) = switched(Vec::new());
        let avatar = stage.avatar;
        open_shen_world_combat::set_hp_ratio(&mut stage.harness.world, avatar, 1.0);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 0.0);
        assert_eq!(stage.hp(avatar), 1000.0);
    }

    #[test]
    fn every_held_switch_turns_the_heal_into_debt() {
        let (mut stage, id) = switched(Vec::new());
        let avatar = stage.avatar;
        stage.apply(avatar, id, 0, 4);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 400.0);
        assert_eq!(stage.hp(avatar), 500.0);
    }

    #[test]
    fn a_switch_whose_predicates_fail_heals_normally() {
        let (mut stage, id) = switched(vec![not_self()]);
        let avatar = stage.avatar;

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(debt(&stage), 0.0);
        assert_eq!(stage.hp(avatar), 600.0);
    }

    #[test]
    fn the_switch_payload_decodes_amount_and_tag() {
        let mut bytes = vec![0x0D];
        bytes.extend_from_slice(&50.0f32.to_le_bytes());
        bytes.extend_from_slice(&[0x12, 3, b'T', b'a', b'g', 0x18, 7]);
        assert_eq!(decode_switch(&bytes), Some((50.0, "Tag".to_owned())));
        assert_eq!(decode_switch(&[0x0D, 1]), None);
        let mut negative = vec![0x0D];
        negative.extend_from_slice(&(-1.0f32).to_le_bytes());
        assert_eq!(decode_switch(&negative), None);
        let mut high_field = vec![0x80, 0x01, 0x05, 0x0D];
        high_field.extend_from_slice(&5.0f32.to_le_bytes());
        assert_eq!(decode_switch(&high_field), Some((5.0, String::new())));
        high_field.extend_from_slice(&[0x12, 1, b'T']);
        assert_eq!(decode_switch(&high_field), Some((5.0, "T".to_owned())));

        let (mut stage, id) = switched(Vec::new());
        let avatar = stage.avatar;
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 3,
            local_id: MIXIN.encode(),
            ..AbilityInvokeEntryHead::default()
        };
        let payload = AbilityData::Raw {
            argument: AbilityInvokeArgument(123),
            origin: 72,
            bytes,
        };
        stage.invoke_head(avatar, head, payload);

        assert_eq!(debt(&stage), 100.0);
    }

    #[test]
    fn limit_hp_debts_by_tag_sets_and_clears_the_cap() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let named = LimitHpDebtsParams {
            max_hp_debt_ratio: Some(DynamicFloat::Const(0.5)),
            hp_debt_tags: vec!["Mark".to_owned()],
        };
        let limit = mixin(
            MixinKind::LimitHpDebtsByTag,
            MixinParams::LimitHpDebts(named),
        );
        let id = stage.ability_with(avatar, vec![(MIXIN, limit)], &[], 1);

        let key = stage.apply(avatar, id, 0, 3);
        let cap = stage.harness.world.get::<HpDebtLimit>(avatar).unwrap();
        assert_eq!(cap.cap, 500.0);
        crate::modifier::remove_modifier(&mut stage.harness.world, avatar, key).unwrap();
        assert!(stage.harness.world.get::<HpDebtLimit>(avatar).is_none());
    }

    #[test]
    fn an_unnamed_7_2_limit_sets_no_cap() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 1000.0)]);
        let avatar = stage.avatar;
        let params = MixinParams::LimitHpDebts(LimitHpDebtsParams::default());
        let id = stage.ability_with(
            avatar,
            vec![(MIXIN, mixin(MixinKind::LimitHpDebtsByTag, params))],
            &[],
            1,
        );

        stage.apply(avatar, id, 0, 3);

        assert!(stage.harness.world.get::<HpDebtLimit>(avatar).is_none());
    }
}
