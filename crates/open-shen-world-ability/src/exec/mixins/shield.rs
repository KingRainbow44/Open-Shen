use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, MixinKind, MixinParams, key_hash};
use open_shen_types::{AbilityHash, FightProp, Uid};
use tracing::debug;

use crate::exec::mixins::{Hook, MixinSlot, MixinState, hook_eval, set_state};
use crate::exec::{ExecCtx, ExecError, MixinHooks, prop};
use crate::instance::Abilities;

/// `ElementShieldMixin` and `ShieldBarMixin`: keep the client's `player_num` for late joiners.
pub(super) const PLAYER_NUM: MixinHooks = MixinHooks {
    on_invoke: Some(player_num),
    on_added: Some(no_players),
    on_removed: None,
    on_owner_killed: None,
};

/// The elite shield mixin.
///
/// Its damage side lives in `exec::damage`.
pub(super) const ELITE: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(elite_added),
    on_removed: Some(clear_cost_ratio),
    on_owner_killed: None,
};

/// The global main shield mixin.
pub(super) const GLOBAL_MAIN: MixinHooks = MixinHooks {
    on_invoke: Some(reported_capacity),
    on_added: Some(global_main_added),
    on_removed: Some(clear_cost_ratio),
    on_owner_killed: None,
};

/// The global sub shield mixin, held only for `ByHasShield`.
///
/// Its hits go to the team's main shield.
pub(super) const GLOBAL_SUB: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(held),
    on_removed: None,
    on_owner_killed: None,
};

/// An avatar's held shield mixins per ability.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub(crate) struct ShieldSources(BTreeMap<AbilityHash, u32>);

/// An avatar's shield abilities after an add.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldSourceNumUpdated {
    pub uid: Uid,
    pub source_num: u32,
}

impl Event for ShieldSourceNumUpdated {}

/// The mixins that count as a shield source.
///
/// `ShieldBarMixin` is not one.
pub(super) const fn is_shield_source(kind: MixinKind) -> bool {
    matches!(
        kind,
        MixinKind::GlobalSubShield | MixinKind::ElementShield | MixinKind::EliteShield
    )
}

/// Counts an add or remove on an avatar's shield source of `ability`.
pub(super) fn count_source(world: &mut World, actor: Entity, ability: AbilityHash, hook: Hook) {
    if world.get::<Avatar>(actor).is_none() {
        return;
    }

    let Ok(mut holder) = world.get_entity_mut(actor) else {
        return;
    };

    let mut sources = holder.entry::<ShieldSources>().or_default().into_mut();
    if hook == Hook::Removed {
        if let Some(count) = sources.0.get_mut(&ability) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                sources.0.remove(&ability);
            }
        }

        return;
    }

    *sources.0.entry(ability).or_default() += 1;
    let source_num = u32::try_from(sources.0.len()).unwrap_or(u32::MAX);

    if let Some((_, uid)) = owner_of(world, actor) {
        emit(world, ShieldSourceNumUpdated { uid, source_num });
    }
}

fn no_players(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    set_state(
        world,
        ctx.entity,
        slot,
        mixin.kind,
        MixinState::PlayerNum(0),
    );
    Ok(())
}

fn player_num(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let num = match ctx.payload {
        AbilityData::AbilityMixinElementShield(msg) => msg.player_num,
        AbilityData::AbilityMixinShieldBar(msg) => msg.player_num,
        _ => {
            debug!(
                "{}: {} invoke without its payload",
                ctx.entity, mixin.type_name
            );
            return Ok(());
        }
    };

    set_state(
        world,
        ctx.entity,
        slot,
        mixin.kind,
        MixinState::PlayerNum(num),
    );

    Ok(())
}

/// Refills the shield to the capacity its client reports.
///
/// The server can't work out a crystallize shard's.
fn reported_capacity(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinGlobalShield(msg) = ctx.payload else {
        debug!(
            "{}: {} invoke without its payload",
            ctx.entity, mixin.type_name
        );
        return Ok(());
    };

    let max = msg.max_shield;
    if !max.is_finite() || max <= 0.0 {
        return Ok(());
    }

    let full = MixinState::Shield { cur: max, max };
    set_state(world, ctx.entity, slot, mixin.kind, full);

    Ok(())
}

fn elite_added(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    shield_added(world, ctx, mixin, slot, ctx.entity)
}

fn global_main_added(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    shield_added(world, ctx, mixin, slot, ctx.caster)
}

fn held(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    set_state(world, ctx.entity, slot, mixin.kind, MixinState::Held);
    Ok(())
}

/// The shield starts full at `MAX_HP * shieldHPRatio + shieldHP` of `owner`.
fn shield_added(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
    owner: Entity,
) -> Result<(), ExecError> {
    let MixinParams::Shield(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let max = if params.infinite_shield {
        f32::MAX
    } else {
        let ratio = hook_eval(world, ctx, mixin, &params.shield_hp_ratio);
        let hp = hook_eval(world, ctx, mixin, &params.shield_hp);
        prop(world, owner, FightProp::MaxHp) * ratio + hp
    };

    set_state(
        world,
        ctx.entity,
        slot,
        mixin.kind,
        MixinState::Shield { cur: max, max },
    );

    Ok(())
}

/// Clears the cost ratio on the shield's ability.
fn clear_cost_ratio(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::Shield(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    if params.cost_shield_ratio_name.is_empty() {
        return Ok(());
    }

    let instance = world
        .get_mut::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.into_inner().get_mut(ctx.ability));

    if let Some(instance) = instance {
        instance
            .server_overrides
            .remove(key_hash(&params.cost_shield_ratio_name));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::ability_mixin_recover_info::Source;
    use open_shen_proto::game::{
        AbilityInvokeEntryHead, AbilityMixinElementShield, AbilityMixinGlobalShield,
        AbilityMixinShieldBar,
    };
    use open_shen_resources::{ConfigAbility, DynamicFloat, LocalId, ShieldParams, Site, Sites};

    use super::*;
    use crate::exec::mixins::{MixinStates, recover_infos};
    use crate::exec::testing::{Stage, TESTED, mixin};
    use crate::instance::ids::InstancedAbilityId;
    use crate::instance::{DEFAULT_OVERRIDE, Origin};
    use crate::modifier::AppliedModifier;
    use crate::testing::OWNER;

    const BASE: [(FightProp, f32); 1] = [(FightProp::BaseHp, 1000.0)];

    fn site(mixin: u8) -> LocalId {
        LocalId::ModifierMixin { modifier: 0, mixin, config: 0, action: 0 }
    }

    fn elite(ratio: f32, hp: f32, infinite: bool) -> Site {
        let params = ShieldParams {
            shield_hp: DynamicFloat::Const(hp),
            shield_hp_ratio: DynamicFloat::Const(ratio),
            infinite_shield: infinite,
            cost_shield_ratio_name: "Cost".to_owned(),
            ..ShieldParams::default()
        };
        mixin(
            MixinKind::EliteShield,
            MixinParams::Shield(Box::new(params)),
        )
    }

    #[test]
    fn an_elite_shield_starts_full_and_recovers_in_ten_thousandths() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let id = stage.ability_with(monster, vec![(site(0), elite(0.5, 100.0, false))], &[], 1);
        stage.apply(monster, id, 0, 4);

        let states = stage.harness.world.get::<MixinStates>(monster).unwrap();
        let (slot, kind, state) = states.iter().next().unwrap();
        assert_eq!(kind, MixinKind::EliteShield);
        assert_eq!(state, MixinState::Shield { cur: 600.0, max: 600.0 });
        let infos = recover_infos(&stage.harness.world, monster);
        assert_eq!(infos[0].data_list, [10000]);
        assert_eq!(infos[0].local_id, slot.local_id as u32);
        assert_eq!(infos[0].source, Some(Source::InstancedModifierId(4)));
    }

    #[test]
    fn a_global_main_shield_reads_the_caster_and_recovers_in_thousandths() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.props(monster, &[(FightProp::BaseHp, 10.0)]);
        let params = ShieldParams {
            shield_hp: DynamicFloat::Const(1.5),
            shield_hp_ratio: DynamicFloat::Const(0.5),
            ..ShieldParams::default()
        };

        let main = mixin(
            MixinKind::GlobalMainShield,
            MixinParams::Shield(Box::new(params)),
        );
        let id = stage.ability_with(avatar, vec![(site(0), main)], &[], 1);
        let modifier = AppliedModifier {
            parent_name: TESTED,
            ..crate::testing::modifier(avatar, id, 9)
        };

        crate::modifier::apply_modifier(&mut stage.harness.world, monster, modifier).unwrap();

        let infos = recover_infos(&stage.harness.world, monster);
        assert_eq!(infos[0].data_list, [501_500, 501_500]);
    }

    #[test]
    fn a_global_main_shield_takes_the_capacity_its_client_reports() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let unknown_hp = MixinParams::Shield(Box::default());
        let main = mixin(MixinKind::GlobalMainShield, unknown_hp);
        let id = stage.ability_with(avatar, vec![(site(0), main)], &[], 1);
        stage.apply(avatar, id, 0, 4);

        let mut recovered = Vec::new();
        for max_shield in [800.0, 0.0, f32::INFINITY] {
            let head = AbilityInvokeEntryHead {
                instanced_ability_id: id.0,
                instanced_modifier_id: 4,
                local_id: site(0).encode(),
                ..AbilityInvokeEntryHead::default()
            };
            let report =
                AbilityMixinGlobalShield { max_shield, ..AbilityMixinGlobalShield::default() };
            stage.invoke_head(avatar, head, AbilityData::AbilityMixinGlobalShield(report));
            recovered.push(
                recover_infos(&stage.harness.world, avatar)[0]
                    .data_list
                    .clone(),
            );
        }

        assert_eq!(recovered, vec![[800_000, 800_000]; 3]);
    }

    #[test]
    fn an_infinite_shield_saturates_its_recover_values() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let id = stage.ability_with(monster, vec![(site(0), elite(0.0, 0.0, true))], &[], 1);
        stage.apply(monster, id, 0, 4);

        assert_eq!(
            recover_infos(&stage.harness.world, monster)[0].data_list,
            [10000]
        );
    }

    #[test]
    fn removing_a_shield_clears_its_cost_ratio_and_its_state() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let id = stage.ability_with(monster, vec![(site(0), elite(0.5, 0.0, false))], &[], 1);
        let key = stage.apply(monster, id, 0, 4);
        let world = &mut stage.harness.world;
        let mut abilities = world.get_mut::<Abilities>(monster).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        instance.server_overrides.set(key_hash("Cost"), 0.3);

        crate::modifier::remove_modifier(world, monster, key).unwrap();

        let abilities = world.get::<Abilities>(monster).unwrap();
        assert_eq!(
            abilities
                .get(id)
                .unwrap()
                .server_overrides
                .get(key_hash("Cost")),
            None
        );
        assert!(recover_infos(world, monster).is_empty());
    }

    /// Gives `entity` an ability named `name` holding one ability mixin of each kind.
    fn named_ability(
        stage: &mut Stage,
        entity: Entity,
        name: &str,
        kinds: &[MixinKind],
    ) -> InstancedAbilityId {
        let sites = kinds.iter().zip(0..).map(|(kind, index)| {
            let local = LocalId::AbilityMixin { mixin: index, config: 0, action: 0 };
            (local, mixin(*kind, MixinParams::None))
        });

        let config = ConfigAbility {
            name: name.to_owned(),
            hash: AbilityHash::of(name),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: sites.collect::<Sites>(),
        };

        let world = &mut stage.harness.world;
        let mut holder = world.entity_mut(entity);
        let mut abilities = holder.entry::<Abilities>().or_default().into_mut();
        let id = abilities.insert(None, Arc::new(config), DEFAULT_OVERRIDE, Origin::Config);
        crate::exec::mixins::attach_ability(world, entity, id);
        stage.harness.settle();

        id
    }

    fn counted(stage: &Stage) -> Vec<u32> {
        let events = stage.harness.events::<ShieldSourceNumUpdated>();
        events.iter().map(|event| event.source_num).collect()
    }

    #[test]
    fn an_avatar_counts_its_shield_abilities_on_each_add() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let sub = MixinKind::GlobalSubShield;

        named_ability(&mut stage, avatar, "Shield_A", &[sub, sub]);
        let element = named_ability(&mut stage, avatar, "Shield_B", &[MixinKind::ElementShield]);
        named_ability(&mut stage, avatar, "Bar_C", &[MixinKind::ShieldBar]);
        named_ability(&mut stage, monster, "Shield_D", &[sub]);
        assert_eq!(counted(&stage), [1, 1, 2]);

        crate::exec::mixins::detach_ability(&mut stage.harness.world, avatar, element);
        named_ability(&mut stage, avatar, "Shield_E", &[MixinKind::EliteShield]);
        named_ability(&mut stage, avatar, "Shield_F", &[sub]);

        assert_eq!(counted(&stage), [1, 1, 2, 2, 3]);
        let events = stage.harness.events::<ShieldSourceNumUpdated>();
        assert!(events.iter().all(|event| event.uid == OWNER));
        assert!(stage.harness.world.get::<ShieldSources>(monster).is_none());
    }

    #[test]
    fn element_shield_and_shield_bar_keep_the_player_num() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let sites = vec![
            (site(0), mixin(MixinKind::ElementShield, MixinParams::None)),
            (site(1), mixin(MixinKind::ShieldBar, MixinParams::None)),
            (
                site(2),
                mixin(MixinKind::GlobalSubShield, MixinParams::None),
            ),
        ];
        let id = stage.ability_with(monster, sites, &[], 1);
        stage.apply(monster, id, 0, 4);
        assert_eq!(
            recover_infos(&stage.harness.world, monster)
                .iter()
                .map(|info| info.data_list.clone())
                .collect::<Vec<_>>(),
            [vec![0], vec![0]]
        );
        let head = |local: LocalId| AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 4,
            local_id: local.encode(),
            ..AbilityInvokeEntryHead::default()
        };

        let element = AbilityData::AbilityMixinElementShield(AbilityMixinElementShield {
            player_num: 2,
            ..AbilityMixinElementShield::default()
        });

        let bar = AbilityData::AbilityMixinShieldBar(AbilityMixinShieldBar {
            player_num: 3,
            ..AbilityMixinShieldBar::default()
        });

        stage.invoke_head(monster, head(site(0)), element);
        stage.invoke_head(monster, head(site(1)), bar);

        let data: Vec<Vec<u32>> = recover_infos(&stage.harness.world, monster)
            .into_iter()
            .map(|info| info.data_list)
            .collect();
        assert_eq!(data, [vec![2], vec![3]]);
        let states = stage.harness.world.get::<MixinStates>(monster).unwrap();
        assert!(states.holds(MixinKind::GlobalSubShield));
    }
}
