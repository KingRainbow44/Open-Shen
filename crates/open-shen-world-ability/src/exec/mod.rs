//! Server-run ability actions and mixins, reached through the invoke stream.

pub(crate) mod actions;
mod damage;
pub mod lua;
pub(crate) mod mixins;
pub mod predicates;

pub use actions::EntityTags;
pub use mixins::owner_killed;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{AbilityInvokeEntry, AbilityInvokeEntryHead, AbilityMetaLoseHp};
use open_shen_resources::{
    AbilityKey, ActionKind, ConfigAbility, ConfigAction, ConfigMixin, ConfigTypeName, DynamicFloat,
    MixinKind, PredicateKind, Site, key_hash,
};
use open_shen_types::{AbilityHash, EntityCategory, FightProp, Uid};
use open_shen_world_combat::{CreatureDied, FightProps, Layer};
use open_shen_world_scene::climate::ClimateResistHook;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::{EntityInfoFn, InfoHooks};
use open_shen_world_scene::invoke::InvokeCtx;
use tracing::debug;

use crate::error::AbilityError;
use crate::exec::actions::HpDebtHooks;
use crate::exec::mixins::{MixinSlot, MixinSource};
use crate::exec::predicates::PredicateFn;
use crate::instance::ids::InstancedAbilityId;
use crate::instance::{Abilities, AbilityInstance};
use crate::invoke::meta::{
    has_unseen_adds, missing_instance, missing_modifier, modifier_key, parent_of,
};
use crate::invoke::resolve;
use crate::modifier::{AbilityConfig, AbilitySwitches, ModifierKey, Modifiers};
use crate::values::{GlobalValues, ServerDynamicValues, ServerGlobalValues};

pub type ActionFn = fn(&mut World, &ExecCtx, &ConfigAction) -> Result<(), ExecError>;
/// `slot` names the mixin's state in the actor's `MixinStates`.
pub type MixinFn = fn(&mut World, &ExecCtx, &ConfigMixin, MixinSlot) -> Result<(), ExecError>;
pub type KillFn =
    fn(&mut World, &ExecCtx, &ConfigMixin, MixinSlot, &CreatureDied) -> Result<(), ExecError>;

/// The mixin hooks the server runs.
///
/// A mixin has no tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct MixinHooks {
    /// `handleMixinInvokeEntry`.
    pub on_invoke: Option<MixinFn>,
    pub on_added: Option<MixinFn>,
    pub on_removed: Option<MixinFn>,
    /// `onKill`, run on every mixin of a creature as it dies, see `owner_killed`.
    pub on_owner_killed: Option<KillFn>,
}

impl MixinHooks {
    fn is_unset(&self) -> bool {
        self.on_invoke.is_none()
            && self.on_added.is_none()
            && self.on_removed.is_none()
            && self.on_owner_killed.is_none()
    }
}

/// Executors live in the crate that owns the kind.
///
/// Crates above this one register theirs.
#[derive(Resource)]
pub struct Executors {
    actions: [Option<ActionFn>; ActionKind::COUNT],
    mixins: [MixinHooks; MixinKind::COUNT],
    predicates: [Option<PredicateFn>; PredicateKind::COUNT],
}

impl Default for Executors {
    fn default() -> Self {
        Self {
            actions: [None; ActionKind::COUNT],
            mixins: [MixinHooks::default(); MixinKind::COUNT],
            predicates: [None; PredicateKind::COUNT],
        }
    }
}

impl Executors {
    pub fn action(&mut self, kind: ActionKind, f: ActionFn) -> Result<(), ExecError> {
        let slot = &mut self.actions[kind as usize];
        if kind == ActionKind::Other || slot.is_some() {
            return Err(ExecError::Duplicate(kind.type_name()));
        }
        *slot = Some(f);

        Ok(())
    }

    pub fn mixin(&mut self, kind: MixinKind, hooks: MixinHooks) -> Result<(), ExecError> {
        let slot = &mut self.mixins[kind as usize];
        if kind == MixinKind::Other || !slot.is_unset() {
            return Err(ExecError::Duplicate(kind.type_name()));
        }
        *slot = hooks;

        Ok(())
    }

    pub fn predicate(&mut self, kind: PredicateKind, f: PredicateFn) -> Result<(), ExecError> {
        let slot = &mut self.predicates[kind as usize];
        if kind == PredicateKind::Other || slot.is_some() {
            return Err(ExecError::Duplicate(kind.type_name()));
        }
        *slot = Some(f);

        Ok(())
    }

    pub(crate) fn hooks(&self, kind: MixinKind) -> MixinHooks {
        self.mixins[kind as usize]
    }

    pub(crate) fn predicate_fn(&self, kind: PredicateKind) -> Option<PredicateFn> {
        self.predicates[kind as usize]
    }
}

/// Hits per kind the server has no executor for.
///
/// The first one per world is logged.
#[derive(Resource, Clone, Debug, Default)]
pub struct UnimplementedStats(pub BTreeMap<ConfigTypeName, u64>);

/// `Display` is the `reason` of `AbilityInvocationFailNotify`.
#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    #[error("{0} already has an executor")]
    Duplicate(&'static str),
    #[error("invoke target {0} is not in the scene")]
    NoTarget(u32),
    #[error("ability {0:?} has no invoke site at local id {1}")]
    NoSite(AbilityHash, i32),
    #[error("ability {0:?} has no mixin at local id {1} for this invoke")]
    NoMixin(AbilityHash, i32),
    #[error("{0} has a config the server cannot read")]
    Invalid(ConfigTypeName),
    #[error("{0}")]
    Ability(#[from] AbilityError),
}

/// One invoke site being run.
pub struct ExecCtx<'a> {
    /// The invoke's entity.
    pub entity: Entity,
    /// Holder of the ability instance.
    pub caster: Entity,
    pub target: Entity,
    pub ability: InstancedAbilityId,
    pub modifier: Option<ModifierKey>,
    pub payload: &'a AbilityData,
    /// The invoke's sender. None from a server hook.
    pub sender: Option<Uid>,
}

pub(crate) fn init(world: &mut World) {
    let mut executors = Executors::default();
    actions::register(&mut executors);
    mixins::register(&mut executors);
    predicates::register(&mut executors);
    executors
        .action(ActionKind::ServerLuaCall, lua::server_lua_call)
        .expect("one executor per ability action kind");
    world.insert_resource(executors);
    world.init_resource::<UnimplementedStats>();
    world.init_resource::<lua::LuaCallHooks>();
    world.insert_resource(HpDebtHooks::COMBAT);
    world.insert_resource(ClimateResistHook(Some(mixins::climate_resist_ratio)));
    damage::install(world);

    let mut hooks = world.resource_mut::<InfoHooks>();
    hooks.entity.push(actions::entity_info as EntityInfoFn);
}

/// Runs an invoke entry with a non-zero `local_id`.
pub(crate) fn run_site(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    entry: &AbilityInvokeEntry,
) -> Result<(), ExecError> {
    let head = entry.head.clone().unwrap_or_default();
    let target = match head.target_id {
        0 => entity,
        id => resolve(world, sender.scene, id).ok_or(ExecError::NoTarget(id))?,
    };

    let (caster, ability, modifier) = if head.instanced_modifier_id != 0 {
        let (caster, ability, key) = modifier_parent(world, sender, entity, &head)?;
        (caster, ability, Some(key))
    } else {
        (entity, InstancedAbilityId(head.instanced_ability_id), None)
    };

    let config = instance_config(world, caster, ability)?;
    let site = config
        .sites
        .get(head.local_id)
        .ok_or(ExecError::NoSite(config.hash, head.local_id))?;

    let ctx = ExecCtx {
        entity,
        caster,
        target,
        ability,
        modifier,
        payload: &entry.ability_data,
        sender: Some(sender.uid),
    };

    let executors = world.resource::<Executors>();
    match site {
        Site::Action(action) => match executors.actions[action.kind as usize] {
            Some(run) => run(world, &ctx, action),
            None => {
                note_unimplemented(world, &action.type_name);
                Ok(())
            }
        },
        Site::Mixin(mixin) => {
            let hooks = executors.mixins[mixin.kind as usize];
            let slot = invoke_slot(world, &config, &ctx, head.local_id)
                .ok_or(ExecError::NoMixin(config.hash, head.local_id))?;
            // An ability mixin found through a modifier belongs to the caster, not the holder.
            let ctx = match slot.source {
                MixinSource::Ability(_) if ctx.modifier.is_some() => ExecCtx {
                    entity: caster,
                    target: if head.target_id == 0 { caster } else { target },
                    modifier: None,
                    ..ctx
                },
                _ => ctx,
            };

            match hooks.on_invoke {
                Some(run) => run(world, &ctx, mixin, slot),
                None if hooks.is_unset() => {
                    note_unimplemented(world, &mixin.type_name);
                    Ok(())
                }
                None => Ok(()),
            }
        }
    }
}

/// The modifier's own mixins, then the ability's, else the invoke fails.
fn invoke_slot(
    world: &World,
    config: &ConfigAbility,
    ctx: &ExecCtx,
    local_id: i32,
) -> Option<MixinSlot> {
    let index = ctx.modifier.and_then(|key| {
        let applied = world.get::<Modifiers>(ctx.entity)?.get(key)?;
        Some((key, applied.config_index))
    });

    if let Some((key, index)) = index
        && config.sites.modifier_mixins(index).contains(&local_id)
    {
        return Some(MixinSlot { source: MixinSource::Modifier(key), local_id });
    }

    let held = config.sites.ability_mixins().contains(&local_id);

    held.then_some(MixinSlot {
        source: MixinSource::Ability(ctx.ability),
        local_id,
    })
}

/// A `LoseHP` site of the modifier's instance or named config.
pub(crate) fn run_lose_hp(
    world: &mut World,
    sender: &InvokeCtx,
    entity: Entity,
    entry: &AbilityInvokeEntry,
    lose: &AbilityMetaLoseHp,
) -> Result<(), ExecError> {
    let head = entry.head.clone().unwrap_or_default();
    let target = match head.target_id {
        0 => entity,
        id => resolve(world, sender.scene, id).ok_or(ExecError::NoTarget(id))?,
    };

    let key = modifier_key(&head);
    let applied = world
        .get::<Modifiers>(entity)
        .and_then(|modifiers| modifiers.get(key))
        .ok_or_else(|| unstored_modifier(world, sender, entity, &head))?;
    let (parent, ability, name) = (
        applied.parent_entity,
        applied.parent_ability,
        applied.parent_name,
    );

    let caster = parent.unwrap_or(entity);
    let held = parent
        .and_then(|parent| world.get::<Abilities>(parent))
        .and_then(|abilities| abilities.get(ability))
        .map(|instance| instance.config.clone());

    let config = match held {
        Some(config) => config,
        None => {
            let data = world.resource::<GameData>().0.clone();
            let config = data.ability().configs.by_hash(name).cloned();
            config.ok_or(AbilityError::UnknownAbility(name))?
        }
    };

    let index = lose.lose_hp_config_idx as i32;
    let action = match config.sites.get(index) {
        Some(Site::Action(action)) if action.kind == ActionKind::LoseHp => action,
        Some(Site::Action(ConfigAction { type_name, .. }))
        | Some(Site::Mixin(ConfigMixin { type_name, .. })) => {
            return Err(ExecError::Invalid(type_name.clone()));
        }
        None => return Err(ExecError::NoSite(config.hash, index)),
    };

    let ctx = ExecCtx {
        entity,
        caster,
        target,
        ability,
        modifier: Some(key),
        payload: &entry.ability_data,
        sender: Some(sender.uid),
    };

    match world.resource::<Executors>().actions[ActionKind::LoseHp as usize] {
        Some(run) => run(world, &ctx, action),
        None => {
            note_unimplemented(world, &action.type_name);
            Ok(())
        }
    }
}

/// The caster and parent ability of the head's modifier on `entity`.
fn modifier_parent(
    world: &World,
    sender: &InvokeCtx,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
) -> Result<(Entity, InstancedAbilityId, ModifierKey), ExecError> {
    let key = modifier_key(head);
    let applied = world
        .get::<Modifiers>(entity)
        .and_then(|modifiers| modifiers.get(key))
        .ok_or_else(|| unstored_modifier(world, sender, entity, head))?;
    let parent = applied.parent_ability;
    let caster = applied
        .parent_entity
        .ok_or(AbilityError::NoInstance(entity, parent))?;

    Ok((caster, parent, key))
}

fn instance_config(
    world: &World,
    caster: Entity,
    ability: InstancedAbilityId,
) -> Result<Arc<ConfigAbility>, ExecError> {
    let config = world
        .get::<Abilities>(caster)
        .and_then(|abilities| abilities.get(ability))
        .map(|instance| instance.config.clone())
        .ok_or_else(|| unstored_instance(world, caster, ability))?;

    Ok(config)
}

/// `Unseen` when the entity or the parent's holder had an add the server could not store.
fn unstored_modifier(
    world: &World,
    sender: &InvokeCtx,
    entity: Entity,
    head: &AbilityInvokeEntryHead,
) -> AbilityError {
    if has_unseen_adds(world, entity) {
        return AbilityError::Unseen(entity, InstancedAbilityId(head.instanced_ability_id));
    }
    missing_modifier(world, entity, parent_of(world, sender, entity, head), head)
}

/// Team abilities never get an instance while 7.2's `defaultTeamAbilities` key is obfuscated.
fn unstored_instance(world: &World, holder: Entity, ability: InstancedAbilityId) -> AbilityError {
    let team = world
        .get::<InScene>(holder)
        .and_then(|in_scene| in_scene.id.category())
        == Some(EntityCategory::Team);
    match missing_instance(world, holder, ability) {
        AbilityError::NoInstance(..) if team => AbilityError::Unseen(holder, ability),
        error => error,
    }
}

pub(crate) fn note_unimplemented(world: &mut World, kind: &ConfigTypeName) {
    let mut stats = world.resource_mut::<UnimplementedStats>();
    let hits = stats.0.entry(kind.clone()).or_default();
    if *hits == 0 {
        debug!("ability {kind} not implemented on the server, relayed only");
    }

    *hits += 1;
}

/// Evaluates a dynamic float.
///
/// A malformed expression is 0.
pub fn eval(world: &World, ctx: &ExecCtx, kind: &ConfigTypeName, value: &DynamicFloat) -> f32 {
    let instance = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability));
    let config = instance.map(|instance| &*instance.config);

    eval_with(world, ctx.caster, None, instance, config, kind, value)
}

/// `eval`, but `None` for a lone key nothing holds, which `eval` reads as 0.
pub fn try_eval(
    world: &World,
    ctx: &ExecCtx,
    kind: &ConfigTypeName,
    value: &DynamicFloat,
) -> Option<f32> {
    let DynamicFloat::Key(key) = value else {
        return Some(eval(world, ctx, kind, value));
    };

    let instance = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability));
    let config = instance.map(|instance| &*instance.config);

    KeySources::new(world, ctx.caster, None, instance, config).get(*key)
}

/// `eval` for `caster`: `instance` overrides, `global_source`'s globals, then `config`'s specials.
pub(crate) fn eval_with(
    world: &World,
    caster: Entity,
    global_source: Option<Entity>,
    instance: Option<&AbilityInstance>,
    config: Option<&ConfigAbility>,
    what: impl Display,
    value: &DynamicFloat,
) -> f32 {
    static MALFORMED: AtomicU32 = AtomicU32::new(0);

    let sources = KeySources::new(world, caster, global_source, instance, config);
    if let Some(value) = value.eval(|key| sources.get(key).unwrap_or(0.0)) {
        return value;
    }

    let count = MALFORMED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        debug!("{what}: malformed config expression read as 0 ({count} so far)");
    }

    0.0
}

/// Where `eval_with` reads a key, in its order.
struct KeySources<'a> {
    world: &'a World,
    caster: Entity,
    global_source: Option<Entity>,
    instance: Option<&'a AbilityInstance>,
    config: Option<&'a ConfigAbility>,
    server_dynamic: bool,
    server_first: bool,
}

impl<'a> KeySources<'a> {
    fn new(
        world: &'a World,
        caster: Entity,
        global_source: Option<Entity>,
        instance: Option<&'a AbilityInstance>,
        config: Option<&'a ConfigAbility>,
    ) -> Self {
        let server_dynamic = world
            .get_resource::<AbilitySwitches>()
            .is_some_and(|switches| switches.use_server_dynamic_value);
        let server_first = world
            .get_resource::<AbilityConfig>()
            .is_some_and(|config| config.use_server_override_map);

        Self {
            world,
            caster,
            global_source,
            instance,
            config,
            server_dynamic,
            server_first,
        }
    }

    /// `None` for a key no source holds.
    fn get(&self, key: AbilityKey) -> Option<f32> {
        let Self {
            world,
            caster,
            global_source,
            instance,
            config,
            server_first,
            ..
        } = *self;

        let server = instance.filter(|_| server_first);
        if let Some(value) = server.and_then(|instance| instance.server_overrides.get(key)) {
            return Some(value);
        }

        if let Some(value) = instance.and_then(|instance| instance.overrides.get(key)) {
            return Some(value);
        }

        if let Some(value) = global_source.and_then(|source| self.dynamic(source, key)) {
            return Some(value);
        }

        if let Some(value) = config.and_then(|config| self.special(config, key)) {
            return Some(value);
        }

        if let Some(value) = self.dynamic(caster, key) {
            return Some(value);
        }

        FightProp::ALL
            .iter()
            .find(|fight_prop| key_hash(fight_prop.excel_name()) == key)
            .map(|fight_prop| prop(world, caster, *fight_prop))
    }

    /// The config's special plus what its `AbilityOverrideExcelConfigData` row adds.
    fn special(&self, config: &ConfigAbility, key: AbilityKey) -> Option<f32> {
        let special = config.specials.get(&key)?;
        let data = &self.world.resource::<GameData>().0;
        let added = data.ability().special_overrides.get(config.hash, key);

        Some(special + added.unwrap_or(0.0))
    }

    fn dynamic(&self, entity: Entity, key: AbilityKey) -> Option<f32> {
        let server_copies = self
            .world
            .get::<ServerDynamicValues>(entity)
            .filter(|_| self.server_dynamic);
        if let Some(value) = server_copies.and_then(|values| values.get(key)) {
            return Some(value);
        }

        let client = self
            .world
            .get::<GlobalValues>(entity)
            .and_then(|values| values.get(key));
        let server = self
            .world
            .get::<ServerGlobalValues>(entity)
            .and_then(|values| values.get(key));

        // Official 3.4 reads 0 for one only the server holds, but 7.3 heals and hurts by those.
        server.filter(|_| self.server_dynamic).or(client).or(server)
    }
}

/// With the ability layer, 0 for an entity without fight props.
pub(crate) fn prop(world: &World, entity: Entity, prop: FightProp) -> f32 {
    world
        .get::<FightProps>(entity)
        .map_or(0.0, |props| props.get(prop, Layer::WithAbility))
}

#[cfg(test)]
pub(crate) mod testing {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_ecs::seam::{PropMap, PropSource, PropSources};
    use open_shen_proto::game::{AbilityInvocationsNotify, AbilityInvokeEntryHead, ForwardType};
    use open_shen_resources::{
        ActionParams, ActionTarget, ConfigAbility, ConfigModifier, LocalId, MixinParams, Sites,
    };
    use open_shen_types::Vec3;
    use open_shen_world_combat::{HpGuards, Life};

    use super::*;
    use crate::instance::{DEFAULT_OVERRIDE, Origin};
    use crate::modifier::AppliedModifier;
    use crate::testing::{Harness, OWNER};

    pub(crate) const TESTED: AbilityHash = AbilityHash::of("Test_Exec");

    pub(crate) fn action(kind: ActionKind, params: ActionParams) -> Site {
        Site::Action(ConfigAction {
            kind,
            type_name: ConfigTypeName(kind.type_name().into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params,
        })
    }

    pub(crate) fn mixin(kind: MixinKind, params: MixinParams) -> Site {
        Site::Mixin(ConfigMixin {
            kind,
            type_name: ConfigTypeName(kind.type_name().into()),
            predicates: Vec::new(),
            params,
        })
    }

    pub(crate) const fn on_added(action: u32) -> LocalId {
        LocalId::AbilityAction { config: 0, action }
    }

    /// An entered avatar of `OWNER` with these base props, plus a monster beside it.
    pub(crate) struct Stage {
        pub harness: Harness,
        pub avatar: Entity,
        pub monster: Entity,
    }

    impl Stage {
        pub fn new(base: &[(FightProp, f32)]) -> Self {
            let mut harness = Harness::new();
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
            let monster = harness.monster(scene, OWNER);
            harness.world.entity_mut(monster).insert((
                FightProps::default(),
                Life::ALIVE,
                HpGuards::default(),
            ));
            let mut stage = Self { harness, avatar, monster };
            stage.props(avatar, base);
            stage.props(monster, base);

            stage
        }

        pub fn props(&mut self, entity: Entity, base: &[(FightProp, f32)]) {
            let world = &mut self.harness.world;
            world.entity_mut(entity).entry::<PropSources>().or_default();
            let mut sources = world.get_mut::<PropSources>(entity).unwrap();
            PropSources::set(&mut sources, PropSource::Base, PropMap(base.to_vec()));
            self.harness.settle();
        }

        /// Gives `entity` an instance of a config holding `sites`.
        pub fn ability(
            &mut self,
            entity: Entity,
            sites: Vec<(LocalId, Site)>,
            specials: &[(&str, f32)],
        ) -> InstancedAbilityId {
            self.ability_with(entity, sites, specials, 0)
        }

        /// `ability` with `modifiers` plain modifiers, so modifier mixin sites have a modifier.
        pub fn ability_with(
            &mut self,
            entity: Entity,
            sites: Vec<(LocalId, Site)>,
            specials: &[(&str, f32)],
            modifiers: usize,
        ) -> InstancedAbilityId {
            let modifier = |index: usize| ConfigModifier {
                name: format!("M{index}"),
                state: None,
                hp_threshold_ratio: None,
                duration: None,
                properties: Vec::new(),
                is_limited_properties: false,
                element: None,
            };

            let config = ConfigAbility {
                name: "Test_Exec".to_owned(),
                hash: TESTED,
                is_dynamic: false,
                modifiers: (0..modifiers).map(modifier).collect(),
                specials: specials
                    .iter()
                    .map(|(name, value)| (open_shen_resources::key_hash(name), *value))
                    .collect::<BTreeMap<_, _>>(),
                sites: sites.into_iter().collect::<Sites>(),
            };

            let world = &mut self.harness.world;
            let mut holder = world.entity_mut(entity);
            let mut abilities = holder.entry::<Abilities>().or_default().into_mut();
            let id = abilities.insert(None, Arc::new(config), DEFAULT_OVERRIDE, Origin::Config);
            crate::exec::mixins::attach_ability(world, entity, id);

            id
        }

        /// Applies modifier `index` of `ability` on `holder` to `holder` under id `id`.
        pub fn apply(
            &mut self,
            holder: Entity,
            ability: InstancedAbilityId,
            index: u32,
            id: u32,
        ) -> ModifierKey {
            let modifier = AppliedModifier {
                parent_name: TESTED,
                config_index: index,
                ..crate::testing::modifier(holder, ability, id)
            };
            let key = modifier.key();
            crate::modifier::apply_modifier(&mut self.harness.world, holder, modifier).unwrap();

            key
        }

        /// The owner invokes `site` of `ability` on `entity`, aimed at `target`.
        pub fn invoke(
            &mut self,
            entity: Entity,
            ability: InstancedAbilityId,
            site: LocalId,
            target: Option<Entity>,
            payload: AbilityData,
        ) {
            let head = self.head(ability, site, target);
            self.invoke_head(entity, head, payload);
        }

        /// `invoke` without the settle, so what it pushed is still queued.
        pub fn invoke_unsettled(
            &mut self,
            entity: Entity,
            ability: InstancedAbilityId,
            site: LocalId,
            target: Option<Entity>,
            payload: AbilityData,
        ) {
            let head = self.head(ability, site, target);
            let notify = self.notify(entity, head, payload);
            let ctx = self.harness.ctx(OWNER);
            crate::invoke::on_ability_invocations(&mut self.harness.world, &ctx, notify);
        }

        pub fn invoke_head(
            &mut self,
            entity: Entity,
            head: AbilityInvokeEntryHead,
            payload: AbilityData,
        ) {
            let notify = self.notify(entity, head, payload);
            self.harness.ability_invoke(OWNER, notify);
        }

        fn head(
            &self,
            ability: InstancedAbilityId,
            site: LocalId,
            target: Option<Entity>,
        ) -> AbilityInvokeEntryHead {
            AbilityInvokeEntryHead {
                instanced_ability_id: ability.0,
                local_id: site.encode(),
                target_id: target.map_or(0, |target| self.harness.entity_id(target)),
                ..AbilityInvokeEntryHead::default()
            }
        }

        fn notify(
            &self,
            entity: Entity,
            head: AbilityInvokeEntryHead,
            payload: AbilityData,
        ) -> AbilityInvocationsNotify {
            let entry = AbilityInvokeEntry {
                entity_id: self.harness.entity_id(entity),
                forward_type: ForwardType::TO_ALL,
                head: Some(head),
                ability_data: payload,
                ..AbilityInvokeEntry::default()
            };
            AbilityInvocationsNotify {
                invokes: vec![entry],
                ..AbilityInvocationsNotify::default()
            }
        }

        pub fn hp(&self, entity: Entity) -> f32 {
            self.harness
                .world
                .get::<FightProps>(entity)
                .unwrap()
                .cur_hp()
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityInvocationFailNotify, AbilityInvokeEntryHead, AbilityScalarValueEntry,
        AbilityString, ability_scalar_value_entry, ability_string,
    };
    use open_shen_resources::{
        AbilityConfigs, AbilityOverrideRow, AbilityTables, ActionParams, ActionTarget,
        ConfigPredicate, LocalId, LoseHpParams, MixinParams, Op, PredicateParams,
        SetOverrideMapValueParams, SpecialOverrides, Token, key_hash,
    };

    use super::testing::*;
    use super::*;
    use crate::modifier::{AppliedModifier, apply_modifier};
    use crate::testing::{OWNER, modifier};
    use crate::values::{
        set_dynamic_value, set_global_value, set_server_dynamic_value, set_server_global_value,
    };

    const BASE: [(FightProp, f32); 2] =
        [(FightProp::BaseHp, 1000.0), (FightProp::BaseAttack, 100.0)];

    fn set_value(key: &str, value: DynamicFloat) -> Site {
        let params = SetOverrideMapValueParams {
            override_map_key: key.to_owned(),
            value,
            ..SetOverrideMapValueParams::default()
        };
        action(
            ActionKind::SetOverrideMapValue,
            ActionParams::SetOverrideMapValue(Box::new(params)),
        )
    }

    fn global(name: &str, value: f32) -> AbilityScalarValueEntry {
        AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Str(name.to_owned())),
                ..AbilityString::default()
            }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        }
    }

    fn server_override_of(
        stage: &Stage,
        entity: Entity,
        id: InstancedAbilityId,
        key: &str,
    ) -> Option<f32> {
        let abilities = stage.harness.world.get::<Abilities>(entity).unwrap();
        abilities
            .get(id)
            .unwrap()
            .server_overrides
            .get(key_hash(key))
    }

    fn fails(stage: &mut Stage) -> Vec<String> {
        stage
            .harness
            .sent::<AbilityInvocationFailNotify>()
            .into_iter()
            .map(|(_, notify)| notify.reason)
            .collect()
    }

    #[test]
    fn an_action_invoke_runs_its_executor_on_the_ability() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let id = stage.ability(
            avatar,
            vec![(on_added(1), set_value("Out", DynamicFloat::Const(3.0)))],
            &[],
        );

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(server_override_of(&stage, avatar, id, "Out"), Some(3.0));
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn a_key_reads_the_override_then_the_special_then_global_values_then_a_fight_prop() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let key = |name: &str| DynamicFloat::Key(key_hash(name));
        let sites = vec![
            (on_added(1), set_value("A", key("Both"))),
            (on_added(2), set_value("B", key("Special"))),
            (on_added(3), set_value("C", key("Global"))),
            (on_added(4), set_value("D", key("FIGHT_PROP_MAX_HP"))),
            (on_added(5), set_value("E", key("Nothing"))),
        ];
        let id = stage.ability(avatar, sites, &[("Both", 1.0), ("Special", 2.0)]);
        {
            let world = &mut stage.harness.world;
            let mut abilities = world.get_mut::<Abilities>(avatar).unwrap();
            abilities
                .get_mut(id)
                .unwrap()
                .overrides
                .set(key_hash("Both"), 9.0);
        }

        let global = AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Str("Global".to_owned())),
                ..AbilityString::default()
            }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(4.0)),
            ..AbilityScalarValueEntry::default()
        };

        set_global_value(&mut stage.harness.world, avatar, &global).unwrap();

        for action in 1..=5 {
            stage.invoke(avatar, id, on_added(action), None, AbilityData::default());
        }

        let read = |key| server_override_of(&stage, avatar, id, key);
        assert_eq!(read("A"), Some(9.0));
        assert_eq!(read("B"), Some(2.0));
        assert_eq!(read("C"), Some(4.0));
        assert_eq!(read("D"), Some(1000.0));
        assert_eq!(read("E"), Some(0.0));
    }

    #[test]
    fn a_server_override_is_read_first_only_under_the_switch() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let read = set_value("Out", DynamicFloat::Key(key_hash("Tuned")));
        let id = stage.ability(avatar, vec![(on_added(1), read)], &[]);
        {
            let world = &mut stage.harness.world;
            let mut abilities = world.get_mut::<Abilities>(avatar).unwrap();
            let instance = abilities.get_mut(id).unwrap();
            instance.overrides.set(key_hash("Tuned"), 1.0);
            instance.server_overrides.set(key_hash("Tuned"), 7.0);
        }

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        let off = server_override_of(&stage, avatar, id, "Out");
        stage
            .harness
            .world
            .resource_mut::<AbilityConfig>()
            .use_server_override_map = true;
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        let on = server_override_of(&stage, avatar, id, "Out");

        assert_eq!((off, on), (Some(1.0), Some(7.0)));
    }

    #[test]
    fn a_special_the_client_sent_nothing_for_holds_its_override_row() {
        let mut stage = Stage::new(&BASE);
        let row = AbilityOverrideRow {
            ability_name: "Test_Exec".to_owned(),
            param_name_list: vec!["Weaker".to_owned()],
            param_value_list: vec![-0.5],
        };
        let tables = AbilityTables {
            special_overrides: SpecialOverrides::from_rows("test", vec![row]).unwrap(),
            ..crate::testing::ability_tables()
        };
        let mut pack = crate::testing::pack();
        pack.set_ability(tables);
        stage
            .harness
            .world
            .insert_resource(GameData(Arc::new(pack)));

        let avatar = stage.avatar;
        let read = set_value("Out", DynamicFloat::Key(key_hash("Weaker")));
        let id = stage.ability(avatar, vec![(on_added(1), read)], &[("Weaker", 0.25)]);
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        let unsent = server_override_of(&stage, avatar, id, "Out");
        {
            let world = &mut stage.harness.world;
            let mut abilities = world.get_mut::<Abilities>(avatar).unwrap();
            let instance = abilities.get_mut(id).unwrap();
            instance.overrides.set(key_hash("Weaker"), 1.0);
        }
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        let sent = server_override_of(&stage, avatar, id, "Out");

        assert_eq!((unsent, sent), (Some(-0.25), Some(1.0)));
    }

    #[test]
    fn a_modifier_invoke_runs_on_the_ability_the_modifier_belongs_to() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        let id = stage.ability(
            avatar,
            vec![(site, set_value("Out", DynamicFloat::Const(5.0)))],
            &[],
        );
        let applied = AppliedModifier { parent_name: TESTED, ..modifier(avatar, id, 7) };
        apply_modifier(&mut stage.harness.world, monster, applied).unwrap();
        let head = AbilityInvokeEntryHead {
            instanced_modifier_id: 7,
            local_id: site.encode(),
            ..AbilityInvokeEntryHead::default()
        };

        stage.invoke_head(monster, head, AbilityData::default());

        assert_eq!(server_override_of(&stage, avatar, id, "Out"), Some(5.0));
        assert!(fails(&mut stage).is_empty());
    }

    fn eval_out(stage: &mut Stage, name: &str) -> Option<f32> {
        let avatar = stage.avatar;
        let read = set_value("Out", DynamicFloat::Key(key_hash(name)));
        let id = stage.ability(avatar, vec![(on_added(1), read)], &[]);
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        server_override_of(stage, avatar, id, "Out")
    }

    #[test]
    fn a_server_global_value_gives_way_to_the_clients_except_under_the_switch() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        set_server_global_value(&mut stage.harness.world, avatar, "SGV_Level", 3.0);
        assert_eq!(eval_out(&mut stage, "SGV_Level"), Some(3.0));

        set_dynamic_value(&mut stage.harness.world, avatar, key_hash("SGV_Level"), 5.0);
        assert_eq!(eval_out(&mut stage, "SGV_Level"), Some(5.0));

        stage.harness.world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: true,
            ..AbilitySwitches::default()
        });

        assert_eq!(eval_out(&mut stage, "SGV_Level"), Some(3.0));
    }

    #[test]
    fn a_server_dynamic_value_overrides_the_client_value_only_under_the_switch() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let world = &mut stage.harness.world;
        set_dynamic_value(world, avatar, key_hash("_Damage"), 3.0);
        set_server_dynamic_value(world, avatar, key_hash("_Damage"), 7.0);

        assert_eq!(eval_out(&mut stage, "_Damage"), Some(3.0));
        stage.harness.world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: true,
            ..AbilitySwitches::default()
        });

        assert_eq!(eval_out(&mut stage, "_Damage"), Some(7.0));
    }

    #[test]
    fn try_eval_reads_none_only_for_a_lone_key_nothing_holds() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[("Special", 4.0)]);
        let world = &mut stage.harness.world;
        set_server_global_value(world, avatar, "SGV_Level", 3.0);
        world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: true,
            ..AbilitySwitches::default()
        });

        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: avatar,
            caster: avatar,
            target: avatar,
            ability: id,
            modifier: None,
            payload: &payload,
            sender: None,
        };

        let kind = ConfigTypeName("Test".into());
        let read = |value: DynamicFloat| try_eval(&stage.harness.world, &ctx, &kind, &value);
        let key = |name: &str| DynamicFloat::Key(key_hash(name));

        assert_eq!(read(key("SGV_Unset")), None);
        assert_eq!(read(key("SGV_Level")), Some(3.0));
        assert_eq!(read(key("Special")), Some(4.0));
        assert_eq!(read(key("FIGHT_PROP_MAX_HP")), Some(1000.0));
        assert_eq!(read(DynamicFloat::Const(-1.0)), Some(-1.0));
    }

    fn lose_hp_site(stage: &mut Stage, site: Site) -> LocalId {
        let (avatar, monster) = (stage.avatar, stage.monster);
        let local = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        let id = stage.ability(avatar, vec![(local, site)], &[]);
        let applied = AppliedModifier { parent_name: TESTED, ..modifier(avatar, id, 7) };
        apply_modifier(&mut stage.harness.world, monster, applied).unwrap();

        local
    }

    fn meta_lose_hp(stage: &mut Stage, modifier: u32, local: LocalId) {
        let head = AbilityInvokeEntryHead {
            instanced_modifier_id: modifier,
            ..AbilityInvokeEntryHead::default()
        };
        let lose = AbilityMetaLoseHp {
            lose_hp_config_idx: local.encode() as u32,
            ..AbilityMetaLoseHp::default()
        };

        stage.invoke_head(stage.monster, head, AbilityData::AbilityMetaLoseHp(lose));
    }

    fn lose(amount: f32) -> Site {
        let params = LoseHpParams {
            amount: DynamicFloat::Const(amount),
            ..LoseHpParams::default()
        };
        action(ActionKind::LoseHp, ActionParams::LoseHp(Box::new(params)))
    }

    #[test]
    fn lose_hp_runs_the_lose_hp_site_of_the_modifier() {
        let mut stage = Stage::new(&BASE);
        let local = lose_hp_site(&mut stage, lose(100.0));

        meta_lose_hp(&mut stage, 7, local);

        assert_eq!(stage.hp(stage.monster), 900.0);
        assert!(fails(&mut stage).is_empty());
    }

    /// Puts `TESTED`, holding `site` at `local`, in the pack instead of on an instance.
    fn pack_lose_hp_site(stage: &mut Stage, local: LocalId, site: Site) {
        let config = ConfigAbility {
            name: "Test_Exec".to_owned(),
            hash: TESTED,
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: [(local, site)].into_iter().collect(),
        };

        let mut tables = crate::testing::ability_tables();
        tables.configs = AbilityConfigs::from_configs("test", [config]).unwrap();
        let mut pack = crate::testing::pack();
        pack.set_ability(tables);
        stage
            .harness
            .world
            .insert_resource(GameData(Arc::new(pack)));
    }

    #[test]
    fn lose_hp_without_a_parent_instance_runs_the_named_config_on_fixed_values() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let local = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        let params = LoseHpParams {
            amount: DynamicFloat::Const(100.0),
            amount_by_caster_attack_ratio: DynamicFloat::Const(1.0),
            amount_by_target_max_hp_ratio: DynamicFloat::Key(key_hash("Ratio")),
            ..LoseHpParams::default()
        };

        let site = action(ActionKind::LoseHp, ActionParams::LoseHp(Box::new(params)));
        pack_lose_hp_site(&mut stage, local, site);
        let world = &mut stage.harness.world;
        let unparented = AppliedModifier {
            parent_entity: None,
            parent_name: TESTED,
            ..modifier(monster, InstancedAbilityId(3), 7)
        };

        apply_modifier(world, monster, unparented).unwrap();
        let uninstanced = AppliedModifier {
            parent_name: TESTED,
            ..modifier(monster, InstancedAbilityId(3), 8)
        };

        apply_modifier(world, monster, uninstanced).unwrap();
        set_global_value(world, monster, &global("Ratio", 0.5)).unwrap();

        meta_lose_hp(&mut stage, 7, local);
        meta_lose_hp(&mut stage, 8, local);

        assert_eq!(stage.hp(monster), 800.0);
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn lose_hp_without_a_parent_ignores_a_same_id_instance_on_the_holder() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let local = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
        let params = LoseHpParams {
            amount: DynamicFloat::Const(100.0),
            amount_by_caster_attack_ratio: DynamicFloat::Const(1.0),
            amount_by_target_max_hp_ratio: DynamicFloat::Key(key_hash("Ratio")),
            ..LoseHpParams::default()
        };

        let site = action(ActionKind::LoseHp, ActionParams::LoseHp(Box::new(params)));
        pack_lose_hp_site(&mut stage, local, site);
        let unrelated = stage.ability(monster, Vec::new(), &[("Ratio", 0.5)]);
        let unparented = AppliedModifier {
            parent_entity: None,
            parent_name: TESTED,
            ..modifier(monster, unrelated, 7)
        };

        apply_modifier(&mut stage.harness.world, monster, unparented).unwrap();

        meta_lose_hp(&mut stage, 7, local);

        assert_eq!(stage.hp(monster), 900.0);
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn lose_hp_with_no_parent_instance_and_an_unknown_config_fails() {
        let mut stage = Stage::new(&BASE);
        let monster = stage.monster;
        let local = lose_hp_site(&mut stage, lose(100.0));
        let unknown = AppliedModifier {
            parent_name: AbilityHash::of("Test_Unknown"),
            ..modifier(monster, InstancedAbilityId(3), 8)
        };

        apply_modifier(&mut stage.harness.world, monster, unknown).unwrap();

        meta_lose_hp(&mut stage, 8, local);

        assert_eq!(stage.hp(monster), 1000.0);
        assert_eq!(fails(&mut stage).len(), 1);
    }

    #[test]
    fn lose_hp_without_the_modifier_fails() {
        let mut stage = Stage::new(&BASE);
        let local = lose_hp_site(&mut stage, lose(100.0));

        meta_lose_hp(&mut stage, 8, local);

        assert_eq!(stage.hp(stage.monster), 1000.0);
        assert_eq!(fails(&mut stage).len(), 1);
    }

    #[test]
    fn lose_hp_at_a_site_that_is_not_lose_hp_fails() {
        let mut stage = Stage::new(&BASE);
        let local = lose_hp_site(&mut stage, set_value("Out", DynamicFloat::Const(1.0)));

        meta_lose_hp(&mut stage, 7, local);
        let missing = LocalId::ModifierAction { modifier: 0, config: 0, action: 2 };
        meta_lose_hp(&mut stage, 7, missing);

        assert_eq!(fails(&mut stage).len(), 2);
        let avatar = stage.avatar;
        let abilities = stage.harness.world.get::<Abilities>(avatar).unwrap();
        let instance = abilities.iter().next().unwrap();
        assert_eq!(instance.server_overrides.get(key_hash("Out")), None);
    }

    #[test]
    fn a_missing_site_target_or_ability_fails_the_invoke() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(
            avatar,
            InstancedAbilityId(900),
            on_added(1),
            None,
            AbilityData::default(),
        );
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            local_id: on_added(1).encode(),
            target_id: 0x0100_0999,
            ..AbilityInvokeEntryHead::default()
        };

        stage.invoke_head(avatar, head, AbilityData::default());

        assert_eq!(fails(&mut stage).len(), 3);
    }

    #[test]
    fn a_modifier_missing_after_an_unseen_add_fails_nothing() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let id = stage.ability(avatar, Vec::new(), &[]);
        let world = &mut stage.harness.world;
        world.get_mut::<Abilities>(avatar).unwrap().unseen_adds = true;
        let head = |target_id| AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            local_id: on_added(1).encode(),
            target_id,
            ..AbilityInvokeEntryHead::default()
        };

        let avatar_id = stage.harness.entity_id(avatar);

        stage.invoke_head(monster, head(avatar_id), AbilityData::default());
        stage.invoke_head(avatar, head(0), AbilityData::default());
        assert!(fails(&mut stage).is_empty());
        stage.invoke_head(monster, head(0), AbilityData::default());
        assert_eq!(fails(&mut stage).len(), 1);
    }

    #[test]
    fn a_team_entity_without_the_instance_fails_nothing_until_team_abilities_load() {
        let mut stage = Stage::new(&BASE);
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(OWNER, scene);

        stage.invoke(
            team,
            InstancedAbilityId(3),
            on_added(1),
            None,
            AbilityData::default(),
        );

        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn a_kind_without_an_executor_is_counted_and_fails_nothing() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let other = Site::Action(ConfigAction {
            kind: ActionKind::Other,
            type_name: ConfigTypeName("ApplyModifier".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::None,
        });

        let id = stage.ability(avatar, vec![(on_added(1), other)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let stats = stage.harness.world.resource::<UnimplementedStats>();
        assert_eq!(stats.0[&ConfigTypeName("ApplyModifier".into())], 2);
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn an_invalid_config_fails_the_invoke() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let broken = action(ActionKind::HealHp, ActionParams::Invalid);
        let id = stage.ability(avatar, vec![(on_added(1), broken)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(
            fails(&mut stage),
            ["HealHP has a config the server cannot read"]
        );
    }

    #[test]
    fn a_malformed_expression_evaluates_to_zero_and_fails_nothing() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let underflow = DynamicFloat::Expr(Box::new([Token::Num(2.0), Token::Op(Op::Mul)]));
        let id = stage.ability(
            avatar,
            vec![(on_added(1), set_value("Out", underflow))],
            &[],
        );

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(server_override_of(&stage, avatar, id, "Out"), Some(0.0));
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn registering_a_kind_twice_is_refused() {
        let mut executors = Executors::default();
        let noop: ActionFn = |_, _, _| Ok(());
        executors.action(ActionKind::DebugLog, noop).unwrap();
        assert!(executors.action(ActionKind::DebugLog, noop).is_err());
        assert!(executors.action(ActionKind::Other, noop).is_err());

        let check: PredicateFn = |_, _, _| true;
        executors
            .predicate(PredicateKind::TargetIsSelf, check)
            .unwrap();
        assert!(
            executors
                .predicate(PredicateKind::TargetIsSelf, check)
                .is_err()
        );
        assert!(executors.predicate(PredicateKind::Other, check).is_err());
        let hooks = MixinHooks {
            on_added: Some(|_, _, _, _| Ok(())),
            ..MixinHooks::default()
        };

        executors.mixin(MixinKind::Debug, hooks).unwrap();
        assert!(executors.mixin(MixinKind::Debug, hooks).is_err());
    }

    #[test]
    fn an_invoke_triggered_action_skips_its_predicates() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let Site::Action(mut set) = set_value("Out", DynamicFloat::Const(3.0)) else {
            unreachable!();
        };

        set.predicates = vec![ConfigPredicate {
            kind: PredicateKind::TargetIsSelf,
            type_name: ConfigTypeName("ByTargetIsSelf".into()),
            target: ActionTarget::Target,
            params: PredicateParams::Is(false),
        }];

        let id = stage.ability(avatar, vec![(on_added(1), Site::Action(set))], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(server_override_of(&stage, avatar, id, "Out"), Some(3.0));
    }

    #[test]
    fn a_mixin_invoke_runs_only_on_a_mixin_of_its_modifier_or_ability() {
        use open_shen_proto::game::AbilityMixinAvatarCombat;

        use crate::exec::mixins::{MixinSlot, MixinSource, MixinState, MixinStates};

        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let combat = || mixin(MixinKind::AvatarCombat, MixinParams::None);
        let of_modifier =
            |modifier| LocalId::ModifierMixin { modifier, mixin: 0, config: 0, action: 0 };
        let of_ability = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
        let sites = vec![
            (of_modifier(0), combat()),
            (of_modifier(1), combat()),
            (of_ability, combat()),
        ];
        let id = stage.ability_with(avatar, sites, &[], 2);
        let key = stage.apply(avatar, id, 0, 3);
        let head = |local: LocalId| AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 3,
            local_id: local.encode(),
            ..AbilityInvokeEntryHead::default()
        };

        let entering = || {
            AbilityData::AbilityMixinAvatarCombat(AbilityMixinAvatarCombat {
                is_enter_combat: true,
                ..AbilityMixinAvatarCombat::default()
            })
        };

        let held = |stage: &Stage| {
            let states = stage.harness.world.get::<MixinStates>(avatar).unwrap();
            states
                .iter()
                .map(|(slot, _, state)| (slot, state))
                .collect::<Vec<_>>()
        };

        let ability_slot = MixinSlot {
            source: MixinSource::Ability(id),
            local_id: of_ability.encode(),
        };

        let modifier_slot = MixinSlot {
            source: MixinSource::Modifier(key),
            local_id: of_modifier(0).encode(),
        };

        stage.invoke_head(avatar, head(of_modifier(1)), entering());
        let idle = MixinState::InCombat(false);
        assert_eq!(
            held(&stage),
            [(ability_slot, idle.clone()), (modifier_slot, idle)]
        );
        assert_eq!(fails(&mut stage).len(), 1);

        stage.invoke_head(avatar, head(of_modifier(0)), entering());
        stage.invoke_head(avatar, head(of_ability), entering());
        let fighting = MixinState::InCombat(true);
        assert_eq!(
            held(&stage),
            [(ability_slot, fighting.clone()), (modifier_slot, fighting)]
        );
    }

    #[test]
    fn a_server_run_mixin_without_an_invoke_hook_is_not_counted_unimplemented() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let site = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
        let debug = mixin(MixinKind::Debug, MixinParams::None);
        let id = stage.ability(avatar, vec![(site, debug)], &[]);

        stage.invoke(avatar, id, site, None, AbilityData::default());

        let stats = stage.harness.world.resource::<UnimplementedStats>();
        assert!(stats.0.is_empty());
        assert!(fails(&mut stage).is_empty());
    }

    #[test]
    fn an_ability_mixin_reached_through_a_modifier_runs_on_the_caster() {
        use open_shen_proto::game::AbilityMixinAvatarCombat;

        use crate::exec::mixins::{MixinSlot, MixinSource, MixinState, MixinStates};

        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
        let combat = mixin(MixinKind::AvatarCombat, MixinParams::None);
        let id = stage.ability_with(avatar, vec![(site, combat)], &[], 1);
        let applied = AppliedModifier { parent_name: TESTED, ..modifier(avatar, id, 7) };
        apply_modifier(&mut stage.harness.world, monster, applied).unwrap();
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 7,
            local_id: site.encode(),
            ..AbilityInvokeEntryHead::default()
        };

        let entering = AbilityData::AbilityMixinAvatarCombat(AbilityMixinAvatarCombat {
            is_enter_combat: true,
            ..AbilityMixinAvatarCombat::default()
        });

        stage.invoke_head(monster, head, entering);

        let world = &stage.harness.world;
        let held = world.get::<MixinStates>(avatar).unwrap();
        let slot = MixinSlot {
            source: MixinSource::Ability(id),
            local_id: site.encode(),
        };

        let states = held.iter().map(|(slot, _, state)| (slot, state));
        assert_eq!(
            states.collect::<Vec<_>>(),
            [(slot, MixinState::InCombat(true))]
        );
        let on_monster = world.get::<MixinStates>(monster);
        assert!(on_monster.is_none_or(|states| states.iter().next().is_none()));
        assert!(fails(&mut stage).is_empty());
    }
}
