//! Stage 1 mixins the server runs: their invokes, their add and remove hooks, and their state.

mod area_level;
mod climate;
mod combat;
pub(crate) mod debt;
mod debug;
mod energy;
mod frigid;
mod hold;
mod moon_phase;
mod paint;
mod part_move;
mod phlogiston;
mod recover;
mod shield;
mod stamina;
mod steer;

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{
    AbilityInvokeArgument, AbilityMixinRecoverInfo, MassivePropParam, ModifierSource,
    ability_mixin_recover_info,
};
use open_shen_resources::{ConfigAbility, ConfigMixin, DynamicFloat, MixinKind, Site};
use open_shen_world_combat::CreatureDied;
use tracing::debug;

use crate::exec::actions::{
    ResistanceContext, detach_resistances, modify_skill_cd_by_modifier_count,
};
use crate::exec::{ExecCtx, Executors, MixinFn, MixinHooks, eval_with};
use crate::instance::Abilities;
use crate::instance::ids::InstancedAbilityId;
use crate::modifier::{AppliedModifier, ModifierKey, ModifierScope, Modifiers};

pub use area_level::{HeldAreaLevel, held_area_level};
pub(crate) use climate::climate_resist_ratio;
pub use frigid::{add_energy, held_energy};
pub(crate) use frigid::{meter_owner, seed_team_meter};
pub(crate) use hold::{hold_by_team, stop_carrying};
pub use moon_phase::{BlessedGroundChanged, on_blessed_ground};
pub use paint::{PaintBoard, synced_paint};
pub use part_move::PartMove;
pub(crate) use phlogiston::route as route_phlogiston;
pub use phlogiston::{
    PhlogistonChange, PhlogistonChanged, PhlogistonOverflow, VehiclePhlogistonChanged,
};
pub use shield::ShieldSourceNumUpdated;

pub(super) fn register(executors: &mut Executors) {
    let own: [(MixinKind, MixinHooks); 31] = [
        (MixinKind::AbsorbThrow, invoke_only(hold::absorb_throw)),
        (
            MixinKind::AbsorbThrowGadget,
            invoke_only(hold::absorb_throw_gadget),
        ),
        (MixinKind::AreaLevelOverride, area_level::HOOKS),
        (MixinKind::AvatarCombat, combat::HOOKS),
        (MixinKind::AvatarSteerByCamera, steer::HOOKS),
        (
            MixinKind::ChangePhlogiston,
            invoke_only(phlogiston::change_phlogiston),
        ),
        (MixinKind::ChangeSnezhnayaFrigidVar, frigid::CHANGE),
        (MixinKind::CostStamina, invoke_only(stamina::cost_stamina)),
        (MixinKind::DamseletteMoonPhaseArea, moon_phase::HOOKS),
        (MixinKind::Debug, debug::HOOKS),
        (MixinKind::DrawPlaySync, paint::HOOKS),
        (MixinKind::ElementShield, shield::PLAYER_NUM),
        (MixinKind::EliteShield, shield::ELITE),
        (
            MixinKind::FieldEntityCountChange,
            recover::FIELD_ENTITY_COUNT,
        ),
        (MixinKind::GlobalMainShield, shield::GLOBAL_MAIN),
        (MixinKind::GlobalSubShield, shield::GLOBAL_SUB),
        (MixinKind::LimitHpDebtsByTag, debt::LIMIT),
        (
            MixinKind::LunarisLinkManager,
            invoke_only(hold::lunaris_link),
        ),
        (MixinKind::MixedMagnet, invoke_only(hold::mixed_magnet)),
        (
            MixinKind::ModifySkillCdByModifierCount,
            invoke_only(modify_skill_cd_by_modifier_count),
        ),
        (MixinKind::PartMove, invoke_only(part_move::sync)),
        (
            MixinKind::PluginMoveAbsorberGadget,
            invoke_only(hold::plugin_move_absorber),
        ),
        (MixinKind::ResistClimate, climate::HOOKS),
        (MixinKind::ResistSnezhnayaFrigid, frigid::RESIST),
        (MixinKind::ScenePropSync, recover::SCENE_PROP_SYNC),
        (
            MixinKind::ReviveElemEnergy,
            invoke_only(energy::revive_elem_energy),
        ),
        (MixinKind::ShieldBar, shield::PLAYER_NUM),
        (MixinKind::SingleMagnet, invoke_only(hold::single_magnet)),
        (MixinKind::SnezhnayaFrigid, frigid::FRIGID),
        (MixinKind::SwitchHealToHpDebts, debt::SWITCH),
        (
            MixinKind::VoxelRockIceExcavation,
            invoke_only(recover::voxel_rock),
        ),
    ];
    for (kind, hooks) in own {
        executors
            .mixin(kind, hooks)
            .expect("one executor per ability mixin kind");
    }
}

const fn invoke_only(on_invoke: MixinFn) -> MixinHooks {
    MixinHooks {
        on_invoke: Some(on_invoke),
        on_added: None,
        on_removed: None,
        on_owner_killed: None,
    }
}

/// Whose mixin list holds the mixin: an ability instance or an applied modifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MixinSource {
    Ability(InstancedAbilityId),
    Modifier(ModifierKey),
}

impl MixinSource {
    /// Abilities first, then server buff modifiers, then ability modifiers.
    fn rank(self) -> (u8, u32) {
        match self {
            Self::Ability(id) => (0, id.0),
            Self::Modifier((ModifierScope::ServerBuff, id)) => (1, id.0),
            Self::Modifier((ModifierScope::Ability, id)) => (2, id.0),
        }
    }
}

impl Ord for MixinSource {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

impl PartialOrd for MixinSource {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One mixin of one ability or modifier on its actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MixinSlot {
    pub source: MixinSource,
    pub local_id: i32,
}

/// What a held mixin keeps between invokes.
///
/// The data its recover info reads.
#[derive(Clone, Debug, PartialEq)]
pub enum MixinState {
    /// `ElementShieldMixin` and `ShieldBarMixin`: the client's `player_num`.
    PlayerNum(u32),
    /// `EliteShieldMixin` and `GlobalMainShieldMixin`.
    Shield { cur: f32, max: f32 },
    /// `AvatarCombatMixin`'s `is_enter_combat`.
    InCombat(bool),
    /// Held with nothing to keep: `GlobalSubShieldMixin`, `SwitchHealToHPDebtsMixin`.
    Held,
    /// `FieldEntityCountChangeMixin`'s last count.
    FieldEntityCount(u32),
    /// `ScenePropSyncMixin`: each prop by its type, under the prop's id.
    MassiveProps(BTreeMap<i64, BTreeMap<i32, MassivePropParam>>),
    /// `VoxelRockIceExcavationMixin`: bit `i % 32` of word `i / 32` is broken piece `i`.
    BrokenPieces(Vec<u32>),
    /// `DrawPlaySyncMixin`: the shots of paint on the object.
    Paint(PaintBoard),
    /// `PartMoveMixin`: where the part started and how far it is.
    PartMove(PartMove),
}

/// Held stateful mixins in `MixinSource` order.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct MixinStates(BTreeMap<MixinSlot, (MixinKind, MixinState)>);

impl MixinStates {
    pub fn get(&self, slot: MixinSlot) -> Option<MixinState> {
        self.0.get(&slot).map(|(_, state)| state.clone())
    }

    pub fn iter(&self) -> impl Iterator<Item = (MixinSlot, MixinKind, MixinState)> + '_ {
        self.0
            .iter()
            .map(|(slot, (kind, state))| (*slot, *kind, state.clone()))
    }

    pub fn holds(&self, kind: MixinKind) -> bool {
        self.0.values().any(|(held, _)| *held == kind)
    }
}

pub(crate) fn set_state(
    world: &mut World,
    actor: Entity,
    slot: MixinSlot,
    kind: MixinKind,
    state: MixinState,
) {
    let Ok(mut actor) = world.get_entity_mut(actor) else {
        return;
    };
    actor
        .entry::<MixinStates>()
        .or_default()
        .into_mut()
        .0
        .insert(slot, (kind, state));
}

pub(super) fn remove_state(world: &mut World, actor: Entity, slot: MixinSlot) {
    if let Some(mut states) = world.get_mut::<MixinStates>(actor) {
        states.0.remove(&slot);
    }
}

/// Adds the mixins of an ability instance just added to `holder`.
pub(crate) fn attach_ability(world: &mut World, holder: Entity, id: InstancedAbilityId) {
    let Some(config) = instance_config(world, holder, id) else {
        return;
    };

    let ctx = hook_ctx(holder, holder, id, None);
    for local_id in config.sites.ability_mixins() {
        let slot = MixinSlot {
            source: MixinSource::Ability(id),
            local_id: *local_id,
        };
        run_hook(world, &config, &ctx, slot, Hook::Added);
    }
}

/// Detaches an instance still held: its mixins and resistances go.
pub(crate) fn detach_ability(world: &mut World, holder: Entity, id: InstancedAbilityId) {
    detach_resistances(world, holder, ResistanceContext::Ability(id));
    let Some(config) = instance_config(world, holder, id) else {
        return;
    };

    let ctx = hook_ctx(holder, holder, id, None);
    for local_id in config.sites.ability_mixins() {
        let slot = MixinSlot {
            source: MixinSource::Ability(id),
            local_id: *local_id,
        };
        run_hook(world, &config, &ctx, slot, Hook::Removed);
        remove_state(world, holder, slot);
    }
}

/// Adds the mixins of a modifier just applied to `holder`.
pub(crate) fn attach_modifier(world: &mut World, holder: Entity, modifier: &AppliedModifier) {
    modifier_hooks(world, holder, modifier, Hook::Added);
}

/// Removes the mixins of a modifier just taken off `holder`.
pub(crate) fn detach_modifier(world: &mut World, holder: Entity, modifier: &AppliedModifier) {
    modifier_hooks(world, holder, modifier, Hook::Removed);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hook {
    Added,
    Removed,
}

fn modifier_hooks(world: &mut World, holder: Entity, modifier: &AppliedModifier, hook: Hook) {
    let Some(config) = modifier_config(world, modifier) else {
        return;
    };

    let caster = modifier.parent_entity.unwrap_or(holder);
    let ctx = hook_ctx(
        holder,
        caster,
        modifier.parent_ability,
        Some(modifier.key()),
    );

    for local_id in config.sites.modifier_mixins(modifier.config_index) {
        let slot = MixinSlot {
            source: MixinSource::Modifier(modifier.key()),
            local_id: *local_id,
        };
        run_hook(world, &config, &ctx, slot, hook);
        if hook == Hook::Removed {
            remove_state(world, holder, slot);
        }
    }
}

fn run_hook(world: &mut World, config: &ConfigAbility, ctx: &ExecCtx, slot: MixinSlot, hook: Hook) {
    let Some(Site::Mixin(mixin)) = config.sites.get(slot.local_id) else {
        return;
    };

    if shield::is_shield_source(mixin.kind) {
        shield::count_source(world, ctx.entity, config.hash, hook);
    }

    let hooks = world.resource::<Executors>().hooks(mixin.kind);
    let run = match hook {
        Hook::Added => hooks.on_added,
        Hook::Removed => hooks.on_removed,
    };

    let Some(run) = run else {
        return;
    };

    if let Err(error) = run(world, ctx, mixin, slot) {
        debug!(
            "{}: mixin {} hook failed: {error}",
            ctx.entity, mixin.type_name
        );
    }
}

static NO_PAYLOAD: AbilityData = AbilityData::Raw {
    argument: AbilityInvokeArgument(0),
    origin: 0,
    bytes: Vec::new(),
};

/// A server hook's context: the actor is both the entity and the target, with no payload or sender.
pub(crate) fn hook_ctx(
    actor: Entity,
    caster: Entity,
    ability: InstancedAbilityId,
    modifier: Option<ModifierKey>,
) -> ExecCtx<'static> {
    ExecCtx {
        entity: actor,
        caster,
        target: actor,
        ability,
        modifier,
        payload: &NO_PAYLOAD,
        sender: None,
    }
}

fn instance_config(
    world: &World,
    holder: Entity,
    id: InstancedAbilityId,
) -> Option<Arc<ConfigAbility>> {
    let abilities = world.get::<Abilities>(holder)?;
    Some(abilities.get(id)?.config.clone())
}

/// The parent's held config, else the named one.
pub(crate) fn modifier_config(
    world: &World,
    modifier: &AppliedModifier,
) -> Option<Arc<ConfigAbility>> {
    let held = modifier
        .parent_entity
        .and_then(|parent| instance_config(world, parent, modifier.parent_ability))
        .filter(|config| config.hash == modifier.parent_name);
    if held.is_some() {
        return held;
    }
    let data = world.resource::<GameData>().0.clone();

    data.ability()
        .configs
        .by_hash(modifier.parent_name)
        .cloned()
}

/// The config of the mixin at `slot` on `holder`, with the ability config holding it.
pub(crate) fn slot_config(
    world: &World,
    holder: Entity,
    slot: MixinSlot,
) -> Option<Arc<ConfigAbility>> {
    match slot.source {
        MixinSource::Ability(id) => instance_config(world, holder, id),
        MixinSource::Modifier(key) => {
            let modifier = world.get::<Modifiers>(holder)?.get(key)?;
            modifier_config(world, modifier)
        }
    }
}

/// Runs `onKill` on each of the dead creature's mixins.
pub fn owner_killed(world: &mut World, died: &CreatureDied) {
    let entity = died.entity;
    for slot in mixin_slots(world, entity) {
        let Some(config) = slot_config(world, entity, slot) else {
            continue;
        };

        let Some(Site::Mixin(mixin)) = config.sites.get(slot.local_id) else {
            continue;
        };

        let Some(run) = world
            .resource::<Executors>()
            .hooks(mixin.kind)
            .on_owner_killed
        else {
            continue;
        };

        let Some(ctx) = slot_ctx(world, entity, slot) else {
            continue;
        };

        if let Err(error) = run(world, &ctx, mixin, slot, died) {
            debug!(
                "{entity}: mixin {} kill hook failed: {error}",
                mixin.type_name
            );
        }
    }
}

/// Abilities, then server buff modifiers, then ability modifiers, each in list order.
pub(crate) fn mixin_slots(world: &World, actor: Entity) -> Vec<MixinSlot> {
    let mut slots = Vec::new();
    for instance in world
        .get::<Abilities>(actor)
        .into_iter()
        .flat_map(Abilities::iter)
    {
        let source = MixinSource::Ability(instance.id);
        let ids = instance.config.sites.ability_mixins();
        slots.extend(ids.iter().map(|&local_id| MixinSlot { source, local_id }));
    }

    for modifier in world
        .get::<Modifiers>(actor)
        .into_iter()
        .flat_map(Modifiers::iter)
    {
        let Some(config) = modifier_config(world, modifier) else {
            continue;
        };

        let source = MixinSource::Modifier(modifier.key());
        let ids = config.sites.modifier_mixins(modifier.config_index);
        slots.extend(ids.iter().map(|&local_id| MixinSlot { source, local_id }));
    }

    slots.sort_by_key(|slot| slot.source);

    slots
}

/// The hook context of the mixin at `slot`: a modifier's values come from its parent.
pub(crate) fn slot_ctx(world: &World, actor: Entity, slot: MixinSlot) -> Option<ExecCtx<'static>> {
    match slot.source {
        MixinSource::Ability(id) => Some(hook_ctx(actor, actor, id, None)),
        MixinSource::Modifier(key) => {
            let modifier = world.get::<Modifiers>(actor)?.get(key)?;
            let caster = modifier.parent_entity.unwrap_or(actor);
            Some(hook_ctx(actor, caster, modifier.parent_ability, Some(key)))
        }
    }
}

/// `eval` in a hook: the held instance's values, else the named config's specials.
pub(crate) fn hook_eval(
    world: &World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    value: &DynamicFloat,
) -> f32 {
    let instance = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability));
    let named = match (instance, ctx.modifier) {
        (None, Some(key)) => world
            .get::<Modifiers>(ctx.entity)
            .and_then(|modifiers| modifiers.get(key))
            .and_then(|modifier| modifier_config(world, modifier)),
        _ => None,
    };
    let specials = instance
        .map(|instance| &instance.config.specials)
        .or(named.as_ref().map(|config| &config.specials));

    eval_with(
        world,
        ctx.caster,
        None,
        instance,
        specials,
        &mixin.type_name,
        value,
    )
}

/// The `mixin_recover_infos` of the mixins that need recovering.
pub(crate) fn recover_infos(world: &World, entity: Entity) -> Vec<AbilityMixinRecoverInfo> {
    let Some(states) = world.get::<MixinStates>(entity) else {
        return Vec::new();
    };

    let mut infos = Vec::new();
    for (slot, kind, state) in states.iter() {
        let Some(recovered) = recover_data(kind, &state) else {
            continue;
        };

        let (source, is_serverbuff_modifier) = match slot.source {
            MixinSource::Ability(id) => (
                ability_mixin_recover_info::Source::InstancedAbilityId(id.0),
                ModifierSource::NORMAL,
            ),
            MixinSource::Modifier((scope, id)) => (
                ability_mixin_recover_info::Source::InstancedModifierId(id.0),
                scope.into(),
            ),
        };

        infos.push(AbilityMixinRecoverInfo {
            source: Some(source),
            local_id: slot.local_id as u32,
            is_serverbuff_modifier,
            ..recovered
        });
    }

    infos
}

/// The recover info of each mixin kind that has one and needs recovering.
fn recover_data(kind: MixinKind, state: &MixinState) -> Option<AbilityMixinRecoverInfo> {
    let data = match (kind, state) {
        (MixinKind::ElementShield | MixinKind::ShieldBar, MixinState::PlayerNum(num)) => vec![*num],
        // Divides in float, so a full shield reads 10000, not 9999.
        (MixinKind::EliteShield, MixinState::Shield { cur, max }) => {
            vec![(10_000.0 * (cur / (max + 1e-6))) as i32 as u32]
        }
        (MixinKind::GlobalMainShield, MixinState::Shield { cur, max }) => {
            vec![(cur * 1000.0) as i32 as u32, (max * 1000.0) as i32 as u32]
        }
        (MixinKind::AvatarCombat, MixinState::InCombat(flag)) => vec![u32::from(*flag)],
        (MixinKind::FieldEntityCountChange, MixinState::FieldEntityCount(count)) => vec![*count],
        (MixinKind::VoxelRockIceExcavation, MixinState::BrokenPieces(broken)) => broken.clone(),
        (MixinKind::ScenePropSync, MixinState::MassiveProps(props)) => {
            return recover::massive_props(props);
        }
        (MixinKind::PartMove, MixinState::PartMove(part)) => part.recover_data(),
        (MixinKind::DrawPlaySync, MixinState::Paint(board)) => return paint::recovered(board),
        _ => return None,
    };
    Some(AbilityMixinRecoverInfo {
        data_list: data,
        ..AbilityMixinRecoverInfo::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{KillSelfType, LocalId, MixinParams};
    use open_shen_types::FightProp;
    use open_shen_world_combat::HpReason;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::exec::ExecError;
    use crate::exec::testing::{Stage, mixin};

    #[derive(Resource, Default)]
    struct Killed(Vec<(MixinSlot, KillSelfType)>);

    fn killed(
        world: &mut World,
        _: &ExecCtx,
        _: &ConfigMixin,
        slot: MixinSlot,
        died: &CreatureDied,
    ) -> Result<(), ExecError> {
        world
            .resource_mut::<Killed>()
            .0
            .push((slot, died.kill_self_type));
        Ok(())
    }

    #[test]
    fn owner_killed_runs_every_held_mixin_hook_in_foreach_order() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let monster = stage.monster;
        let hooks = MixinHooks {
            on_owner_killed: Some(killed),
            ..MixinHooks::default()
        };

        let world = &mut stage.harness.world;
        world.init_resource::<Killed>();
        world
            .resource_mut::<Executors>()
            .mixin(MixinKind::ServerCreateGadgetOnKill, hooks)
            .unwrap();
        let on_kill = || mixin(MixinKind::ServerCreateGadgetOnKill, MixinParams::None);
        let other = || mixin(MixinKind::MoveState, MixinParams::None);
        let of_ability = |mixin| LocalId::AbilityMixin { mixin, config: 0, action: 0 };
        let of_modifier = LocalId::ModifierMixin { modifier: 0, mixin: 0, config: 0, action: 0 };
        let sites = vec![
            (of_modifier, on_kill()),
            (of_ability(0), other()),
            (of_ability(1), on_kill()),
        ];
        let id = stage.ability_with(monster, sites, &[], 1);
        let key = stage.apply(monster, id, 0, 7);

        let scene = stage.harness.world.get::<InScene>(monster).unwrap().scene;
        let died = CreatureDied {
            entity: monster,
            scene,
            killer: None,
            killer_entity: None,
            reason: HpReason::SubKillSelf,
            attack_tag: None,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        owner_killed(&mut stage.harness.world, &died);

        let ability = MixinSlot {
            source: MixinSource::Ability(id),
            local_id: of_ability(1).encode(),
        };

        let modifier = MixinSlot {
            source: MixinSource::Modifier(key),
            local_id: of_modifier.encode(),
        };

        let seen = &stage.harness.world.resource::<Killed>().0;
        let disappear = KillSelfType::Disappear;
        assert_eq!(seen, &[(ability, disappear), (modifier, disappear)]);
    }
}
