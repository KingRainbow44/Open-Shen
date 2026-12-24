//! Snezhnaya's frigid bar and Kresnik energy, shown as the team entity's two `SGV_` values.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{
    ConfigMixin, FrigidCostType, FrigidPriority, MixinParams, ResourcePack, key_hash,
};
use open_shen_types::UnixMillis;
use open_shen_world_combat::CreatureDied;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::debug;

use crate::exec::mixins::{MixinSlot, hook_eval};
use crate::exec::{ExecCtx, ExecError, MixinHooks, eval};
use crate::grant::group::teams_of;
use crate::instance::Abilities;
use crate::invoke::resolve;
use crate::modifier::Modifiers;
use crate::values::{ServerGlobalValues, seed_server_global_values, set_server_global_value};

const FRIGID_LIMIT: &str = "CONST_VALUE_SNEZHNAYA_FRIGID_LIMIT";
const ENERGY_LIMIT: &str = "CONST_VALUE_SNEZHNAYA_ENERGY_LIMIT";
/// A share of the energy limit, not an amount.
const INIT_ENERGY: &str = "CONST_VALUE_SNEZHNAYA_INIT_ENERGY";
const FRIGID_GV: &str = "CONST_VALUE_SNEZHNAYA_FRIGID_GV";
const ENERGY_GV: &str = "CONST_VALUE_SNEZHNAYA_ENERGY_GV";
/// In the name of each 7.2 modifier whose tick spends energy alone, `TryCostEnergy` ones too.
const ENERGY_COST_MARK: &str = "CostEnergy";
/// Every 7.2 site that ticks sends once a second.
const TICK_WINDOW: Duration = Duration::from_secs(1);

pub(super) const CHANGE: MixinHooks = MixinHooks {
    on_invoke: Some(tick),
    on_added: None,
    on_removed: None,
    on_owner_killed: None,
};

pub(super) const RESIST: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(add_resist),
    on_removed: Some(remove_resist),
    on_owner_killed: Some(remove_on_kill),
};

pub(super) const FRIGID: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(show_on_arrival),
    on_removed: Some(empty_on_leaving),
    on_owner_killed: None,
};

/// On the player, runtime only: what its team entity shows as the two `SGV_` values.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct FrigidMeter {
    pub frigid: f32,
    pub energy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Limits {
    frigid: f32,
    energy: f32,
    init_energy: f32,
}

/// The pack's `CONST_VALUE_SNEZHNAYA_*` rows: the limits and the two shown keys.
#[derive(Clone, Debug, PartialEq)]
struct Consts {
    limits: Limits,
    frigid_key: String,
    energy_key: String,
}

impl FrigidMeter {
    /// One client tick of `speed`.
    ///
    /// `resist` scales a rise of the bar only.
    fn tick(self, cost: FrigidCostType, speed: f32, resist: f32, limits: Limits) -> Self {
        let energy = |energy: f32| energy.clamp(0.0, limits.energy);
        let frigid = |frigid: f32| frigid.clamp(0.0, limits.frigid);
        match cost {
            FrigidCostType::Add => Self { energy: energy(self.energy + speed), ..self },
            FrigidCostType::Set => Self { energy: energy(speed), ..self },
            FrigidCostType::Cost if speed < 0.0 => {
                Self { frigid: frigid(self.frigid + speed), ..self }
            }
            FrigidCostType::Cost if self.energy > 0.0 => {
                Self { energy: energy(self.energy - speed), ..self }
            }
            FrigidCostType::Cost => Self {
                frigid: frigid(self.frigid + speed * resist),
                ..self
            },
        }
    }

    /// An energy cost site's tick: empty energy leaves the bar where it is.
    fn spend_energy(self, speed: f32, limits: Limits) -> Self {
        Self {
            energy: (self.energy - speed).clamp(0.0, limits.energy),
            ..self
        }
    }
}

/// On the player, runtime only: the open tick window, the priority acting in it, the meter before.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct FrigidWindow {
    opened: UnixMillis,
    priority: FrigidPriority,
    before: FrigidMeter,
}

impl FrigidWindow {
    /// The meter a tick acts on and the window after it.
    ///
    /// A lower priority than the window's drops.
    fn admit(
        window: Option<Self>,
        now: UnixMillis,
        priority: FrigidPriority,
        held: FrigidMeter,
    ) -> Option<(FrigidMeter, Self)> {
        let open = window.filter(|window| now.saturating_since(window.opened) < TICK_WINDOW);
        let Some(window) = open else {
            let window = Self { opened: now, priority, before: held };
            return Some((held, window));
        };

        match priority.cmp(&window.priority) {
            Ordering::Less => None,
            Ordering::Equal => Some((held, window)),
            Ordering::Greater => Some((window.before, Self { priority, ..window })),
        }
    }
}

/// On the player: one entry per held `ResistSnezhnayaFrigidMixin`, its ratio evaluated once.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct FrigidResists(Vec<FrigidResist>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct FrigidResist {
    holder: Entity,
    slot: MixinSlot,
    ratio: f32,
}

fn consts(data: &ResourcePack) -> Option<Consts> {
    let rows = &data.item().const_values;
    let text = |name| rows.get(name)?.first().cloned();
    let value = |name| text(name)?.parse::<f32>().ok();
    let energy = value(ENERGY_LIMIT)?;
    let limits = Limits {
        frigid: value(FRIGID_LIMIT)?,
        energy,
        init_energy: value(INIT_ENERGY)? * energy,
    };

    Some(Consts {
        limits,
        frigid_key: text(FRIGID_GV)?,
        energy_key: text(ENERGY_GV)?,
    })
}

/// A team entity's owner, else the player of an avatar.
fn player_of(world: &World, entity: Entity) -> Option<Entity> {
    if let Some(team) = world.get::<TeamEntity>(entity) {
        return world.resource::<PlayerIndex>().get(team.owner);
    }
    world.get::<Avatar>(entity)?;

    owner_of(world, entity).map(|(player, _)| player)
}

/// The ticking entity's player, else the player whose avatar or team applied its modifier.
pub(crate) fn meter_owner(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    if let Some(player) = player_of(world, ctx.entity) {
        return Some(player);
    }

    if let Some(player) = applier(world, ctx).and_then(|applier| player_of(world, applier)) {
        return Some(player);
    }

    // A scene gadget's invokes come from its authority, so in co-op this can be the host.
    let sender = ctx.sender?;

    world.resource::<PlayerIndex>().get(sender)
}

fn applier(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    let applied = world.get::<Modifiers>(ctx.entity)?.get(ctx.modifier?)?;
    let scene = world.get::<InScene>(ctx.entity)?.scene;
    match applied.apply_entity_id {
        0 => None,
        id => resolve(world, scene, id),
    }
}

/// Whether the site sits in one of the 7.2 energy cost modifiers, which never raise the bar.
fn spends_energy_only(world: &World, ctx: &ExecCtx) -> bool {
    let Some(key) = ctx.modifier else {
        return false;
    };

    let Some(applied) = world
        .get::<Modifiers>(ctx.entity)
        .and_then(|held| held.get(key))
    else {
        return false;
    };

    world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability))
        .and_then(|instance| instance.config.modifier(applied.config_index))
        .is_some_and(|modifier| modifier.name.contains(ENERGY_COST_MARK))
}

fn held_meter(world: &World, player: Entity, limits: Limits) -> FrigidMeter {
    world
        .get::<FrigidMeter>(player)
        .copied()
        .unwrap_or(FrigidMeter { frigid: 0.0, energy: limits.init_energy })
}

/// Holds `meter` and writes each value a team entity of the player does not show yet.
fn show(world: &mut World, player: Entity, meter: FrigidMeter, consts: &Consts) {
    world.entity_mut(player).insert(meter);

    let values = [
        (consts.frigid_key.as_str(), meter.frigid),
        (consts.energy_key.as_str(), meter.energy),
    ];
    for team in teams_of(world, player) {
        for (key, value) in values {
            let shown = world
                .get::<ServerGlobalValues>(team)
                .and_then(|values| values.get(key_hash(key)));
            if shown != Some(value) {
                set_server_global_value(world, team, key, value);
            }
        }
    }
}

/// The player's Kresnik energy, 0 when the pack has none.
pub fn held_energy(world: &World, player: Entity) -> f32 {
    let data = &world.resource::<GameData>().0;
    consts(data).map_or(0.0, |consts| {
        held_meter(world, player, consts.limits).energy
    })
}

/// Adds to the player's Kresnik energy, up to its limit, or takes a negative amount.
pub fn add_energy(world: &mut World, player: Entity, energy: f32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = consts(&data) else {
        return;
    };

    // The open window keeps the meter from before it, so a tick in it would drop the gain.
    if let Some(mut window) = world.get_mut::<FrigidWindow>(player) {
        let energy = window.before.energy + energy;
        window.before.energy = energy.clamp(0.0, consts.limits.energy);
    }

    let held = held_meter(world, player, consts.limits);
    let meter = held.tick(FrigidCostType::Add, energy, 1.0, consts.limits);
    show(world, player, meter, &consts);
}

/// Spawned hook: the 7.2 frigid HUD watches only the keys its team entity held on appearing.
pub(crate) fn seed_team_meter(world: &mut World, team: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Team {
        return;
    }

    let Some(player) = player_of(world, team) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = consts(&data) else {
        return;
    };

    let meter = held_meter(world, player, consts.limits);
    let values = BTreeMap::from([
        (consts.frigid_key, meter.frigid),
        (consts.energy_key, meter.energy),
    ]);
    seed_server_global_values(world, team, &values);
}

/// 1 plus the ratios the current avatar and the team entity hold, never below 0.
fn resist_factor(world: &World, player: Entity) -> f32 {
    let Some(resists) = world.get::<FrigidResists>(player) else {
        return 1.0;
    };

    let current = current_avatar(world, player);
    let counts = |resist: &&FrigidResist| {
        Some(resist.holder) == current || world.get::<TeamEntity>(resist.holder).is_some()
    };

    let sum: f32 = resists
        .0
        .iter()
        .filter(counts)
        .map(|resist| resist.ratio)
        .sum();

    (1.0 + sum).max(0.0)
}

fn tick(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ChangeFrigid(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let Some(player) = meter_owner(world, ctx) else {
        return Ok(());
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = consts(&data) else {
        debug!(
            "{}: no Snezhnaya frigid consts in the pack, tick dropped",
            ctx.entity
        );
        return Ok(());
    };

    let now = world.resource::<WallClock>().now();
    let held = held_meter(world, player, consts.limits);
    let window = world.get::<FrigidWindow>(player).copied();
    let Some((base, window)) = FrigidWindow::admit(window, now, params.priority, held) else {
        debug!(
            "{}: frigid tick under a higher priority, dropped",
            ctx.entity
        );
        return Ok(());
    };

    world.entity_mut(player).insert(window);

    let speed = eval(world, ctx, &mixin.type_name, &params.speed);
    let energy_only = params.cost_type == FrigidCostType::Cost && spends_energy_only(world, ctx);
    let meter = if energy_only {
        base.spend_energy(speed, consts.limits)
    } else {
        let resist = resist_factor(world, player);
        base.tick(params.cost_type, speed, resist, consts.limits)
    };

    show(world, player, meter, &consts);

    Ok(())
}

/// Drops the entries of despawned holders, whose removal hooks never ran.
fn add_resist(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ResistFrigid(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let holder = ctx.entity;
    let Some(player) = player_of(world, holder) else {
        return Ok(());
    };

    let resist = FrigidResist {
        holder,
        slot,
        ratio: hook_eval(world, ctx, mixin, &params.ratio),
    };

    let mut resists = world
        .get::<FrigidResists>(player)
        .cloned()
        .unwrap_or_default();
    resists
        .0
        .retain(|held| world.get_entity(held.holder).is_ok());
    resists.0.push(resist);
    world.entity_mut(player).insert(resists);

    Ok(())
}

fn remove_resist(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let holder = ctx.entity;
    let Some(player) = player_of(world, holder) else {
        return Ok(());
    };

    if let Some(mut resists) = world.get_mut::<FrigidResists>(player) {
        resists
            .0
            .retain(|resist| resist.holder != holder || resist.slot != slot);
    }

    Ok(())
}

/// A kill runs the removal.
fn remove_on_kill(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    slot: MixinSlot,
    _: &CreatureDied,
) -> Result<(), ExecError> {
    remove_resist(world, ctx, mixin, slot)
}

fn show_on_arrival(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let Some(player) = player_of(world, ctx.entity) else {
        return Ok(());
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = consts(&data) else {
        return Ok(());
    };

    let meter = held_meter(world, player, consts.limits);
    show(world, player, meter, &consts);

    Ok(())
}

/// The client's `SnezhnayaFrigid_Basic_ClearOnRemoved` empties the bar too, a -999 tick.
fn empty_on_leaving(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let Some(player) = player_of(world, ctx.entity) else {
        return Ok(());
    };

    let Some(meter) = world.get::<FrigidMeter>(player).copied() else {
        return Ok(());
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(consts) = consts(&data) else {
        return Ok(());
    };

    let empty = FrigidMeter { frigid: 0.0, ..meter };
    show(world, player, empty, &consts);

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::AbilityInvokeEntryHead;
    use open_shen_proto::game::ServerGlobalValueChangeNotify;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{ability_scalar_value_entry, ability_string};
    use open_shen_resources::{
        ChangeFrigidParams, DynamicFloat, ItemTables, LocalId, MixinKind, ResistFrigidParams, Site,
    };
    use open_shen_types::{FightProp, Vec3};
    use open_shen_world_scene::info::InfoHooks;

    use super::*;
    use crate::exec::mixins::detach_ability;
    use crate::exec::testing::{Stage, TESTED, mixin};
    use crate::grant::team::init_server_entity_abilities;
    use crate::instance::ids::InstancedAbilityId;
    use crate::modifier::{AppliedModifier, apply_modifier};
    use crate::sync::ability_sync_state;
    use crate::testing::{GUEST, OWNER};

    const FRIGID_KEY: &str = "SGV_SnezhnayaFrigid";
    const ENERGY_KEY: &str = "SGV_SnezhnayaEnergy";

    const LIMITS: Limits = Limits { frigid: 100.0, energy: 500.0, init_energy: 250.0 };

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };

    fn meter(frigid: f32, energy: f32) -> FrigidMeter {
        FrigidMeter { frigid, energy }
    }

    #[test]
    fn a_cost_tick_drains_energy_before_any_frigid() {
        let cost = FrigidCostType::Cost;

        let drained = meter(10.0, 2.0).tick(cost, 3.0, 1.0, LIMITS);
        let next = drained.tick(cost, 3.0, 1.0, LIMITS);

        assert_eq!(drained, meter(10.0, 0.0));
        assert_eq!(next, meter(13.0, 0.0));
    }

    #[test]
    fn a_cost_tick_without_energy_raises_frigid_by_the_resist_factor() {
        let cost = FrigidCostType::Cost;

        let resisted = meter(98.0, 0.0).tick(cost, 3.0, 0.5, LIMITS);
        let full = resisted.tick(cost, 3.0, 1.0, LIMITS);
        let warm = meter(40.0, 0.0).tick(cost, 200.0, 0.0, LIMITS);

        assert_eq!(resisted, meter(99.5, 0.0));
        assert_eq!(full, meter(100.0, 0.0));
        assert_eq!(warm, meter(40.0, 0.0));
    }

    #[test]
    fn a_negative_tick_lowers_frigid_whatever_the_resists() {
        let cost = FrigidCostType::Cost;

        let warmed = meter(30.0, 100.0).tick(cost, -25.0, 0.0, LIMITS);
        let cleared = warmed.tick(cost, -999.0, 1.0, LIMITS);

        assert_eq!(warmed, meter(5.0, 100.0));
        assert_eq!(cleared, meter(0.0, 100.0));
    }

    #[test]
    fn add_and_set_move_energy_within_its_limit() {
        let start = meter(60.0, 498.0);

        let added = start.tick(FrigidCostType::Add, 5.0, 1.0, LIMITS);
        let cleared = added.tick(FrigidCostType::Set, 0.0, 1.0, LIMITS);
        let over = cleared.tick(FrigidCostType::Set, 600.0, 1.0, LIMITS);

        assert_eq!(added, meter(60.0, 500.0));
        assert_eq!(cleared, meter(60.0, 0.0));
        assert_eq!(over, meter(60.0, 500.0));
    }

    #[test]
    fn the_consts_read_the_limits_the_start_energy_as_a_share_and_the_shown_keys() {
        let stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let data = stage.harness.world.resource::<GameData>().0.clone();

        let mut bare = ResourcePack::for_tests("7.2.0");
        bare.set_item(ItemTables::default());

        let read = Consts {
            limits: LIMITS,
            frigid_key: FRIGID_KEY.to_owned(),
            energy_key: ENERGY_KEY.to_owned(),
        };

        assert_eq!(consts(&data), Some(read));
        assert_eq!(consts(&bare), None);
    }

    #[test]
    fn a_tick_window_lets_only_its_highest_priority_act() {
        let start = UnixMillis(10_000);
        let later = UnixMillis(10_400);
        let next = UnixMillis(11_000);
        let (low, high) = (FrigidPriority::Level0, FrigidPriority::Level1);

        let (base, window) = FrigidWindow::admit(None, start, low, meter(10.0, 0.0)).unwrap();
        assert_eq!(base, meter(10.0, 0.0));
        let (base, window) =
            FrigidWindow::admit(Some(window), later, high, meter(11.0, 0.0)).unwrap();
        assert_eq!(base, meter(10.0, 0.0));
        assert_eq!(window.opened, start);
        let (base, _) = FrigidWindow::admit(Some(window), later, high, meter(13.0, 0.0)).unwrap();
        assert_eq!(base, meter(13.0, 0.0));
        assert_eq!(
            FrigidWindow::admit(Some(window), later, low, meter(13.0, 0.0)),
            None
        );
        let (base, window) =
            FrigidWindow::admit(Some(window), next, low, meter(13.0, 0.0)).unwrap();
        assert_eq!(base, meter(13.0, 0.0));
        assert_eq!((window.opened, window.priority), (next, low));
    }

    #[test]
    fn an_energy_cost_spends_energy_and_never_raises_the_bar() {
        let spent = meter(10.0, 30.0).spend_energy(50.0, LIMITS);

        assert_eq!(spent, meter(10.0, 0.0));
        assert_eq!(spent.spend_energy(50.0, LIMITS), meter(10.0, 0.0));
    }

    fn team(stage: &mut Stage) -> Entity {
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut stage.harness.world, team, ServerEntity::Team);

        team
    }

    fn change(speed: f32) -> Site {
        ranked_change(speed, FrigidPriority::Level0)
    }

    fn ranked_change(speed: f32, priority: FrigidPriority) -> Site {
        let params = ChangeFrigidParams {
            speed: DynamicFloat::Const(speed),
            cost_type: FrigidCostType::Cost,
            priority,
        };
        mixin(
            MixinKind::ChangeSnezhnayaFrigidVar,
            MixinParams::ChangeFrigid(params),
        )
    }

    fn resist(ratio: f32) -> Site {
        let params = ResistFrigidParams { ratio: DynamicFloat::Const(ratio) };
        mixin(
            MixinKind::ResistSnezhnayaFrigid,
            MixinParams::ResistFrigid(params),
        )
    }

    fn shown(stage: &Stage, team: Entity, key: &str) -> Option<f32> {
        let values = stage.harness.world.get::<ServerGlobalValues>(team)?;
        values.get(key_hash(key))
    }

    fn player(stage: &mut Stage) -> Entity {
        stage.harness.player(OWNER)
    }

    #[test]
    fn a_tick_on_the_team_entity_moves_its_owners_meter_and_mirrors_both_values() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let id = stage.ability(team, vec![(SITE, change(1.0))], &[]);
        stage.harness.clear_sent();

        stage.invoke(team, id, SITE, None, Default::default());

        let player = player(&mut stage);
        let held = stage.harness.world.get::<FrigidMeter>(player).copied();
        assert_eq!(held, Some(meter(0.0, 249.0)));
        assert_eq!(shown(&stage, team, FRIGID_KEY), Some(0.0));
        assert_eq!(shown(&stage, team, ENERGY_KEY), Some(249.0));
        let sent = stage.harness.sent::<ServerGlobalValueChangeNotify>();
        let keys: Vec<u32> = sent.iter().map(|(_, notify)| notify.key_hash).collect();
        assert_eq!(keys, [key_hash(FRIGID_KEY).0.0, key_hash(ENERGY_KEY).0.0]);

        stage.invoke(team, id, SITE, None, Default::default());

        let sent = stage.harness.sent::<ServerGlobalValueChangeNotify>();
        assert_eq!(sent.len(), 1, "an unchanged bar is not resent");
        assert_eq!(shown(&stage, team, ENERGY_KEY), Some(248.0));
    }

    #[test]
    fn a_resist_counts_on_the_current_avatar_and_the_team_entity_only() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let scene = stage.harness.big_world();
        let benched = stage.harness.off_field_avatar(OWNER, scene);
        let avatar = stage.avatar;
        let monster = stage.monster;

        stage.ability(avatar, vec![(SITE, resist(-0.5))], &[]);
        stage.ability(team, vec![(SITE, resist(0.2))], &[]);
        stage.ability(benched, vec![(SITE, resist(1.0))], &[]);
        stage.ability(monster, vec![(SITE, resist(-999.0))], &[]);

        let player = player(&mut stage);
        let factor = resist_factor(&stage.harness.world, player);
        assert!((factor - 0.7).abs() < 1e-6, "{factor}");
    }

    #[test]
    fn a_removed_resist_stops_counting() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, resist(-999.0))], &[]);
        let player = player(&mut stage);
        assert_eq!(resist_factor(&stage.harness.world, player), 0.0);

        detach_ability(&mut stage.harness.world, avatar, id);

        assert_eq!(resist_factor(&stage.harness.world, player), 1.0);
    }

    #[test]
    fn the_frigid_ability_shows_the_meter_on_arrival_and_empties_the_bar_on_leaving() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let frigid = mixin(MixinKind::SnezhnayaFrigid, MixinParams::None);

        let id = stage.ability(team, vec![(SITE, frigid)], &[]);

        assert_eq!(shown(&stage, team, ENERGY_KEY), Some(250.0));
        assert_eq!(shown(&stage, team, FRIGID_KEY), Some(0.0));
        let player = player(&mut stage);
        stage
            .harness
            .world
            .entity_mut(player)
            .insert(meter(40.0, 120.0));

        detach_ability(&mut stage.harness.world, team, id);

        let held = stage.harness.world.get::<FrigidMeter>(player).copied();
        assert_eq!(held, Some(meter(0.0, 120.0)));
        assert_eq!(shown(&stage, team, FRIGID_KEY), Some(0.0));
    }

    const OTHER_SITE: LocalId = LocalId::AbilityMixin { mixin: 1, config: 0, action: 0 };

    const MODIFIER_SITE: LocalId =
        LocalId::ModifierMixin { modifier: 0, mixin: 0, config: 0, action: 0 };

    fn hold(stage: &mut Stage, player: Entity, held: FrigidMeter) {
        stage.harness.world.entity_mut(player).insert(held);
    }

    fn held(stage: &Stage, player: Entity) -> Option<FrigidMeter> {
        stage.harness.world.get::<FrigidMeter>(player).copied()
    }

    fn advance(stage: &mut Stage, by: Duration) {
        let mut clock = stage.harness.world.resource_mut::<WallClock>();
        let now = clock.now();
        clock.set(now.saturating_add(by));
    }

    #[test]
    fn only_the_highest_priority_site_acts_in_one_tick_window() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let sites = vec![
            (SITE, change(1.0)),
            (OTHER_SITE, ranked_change(3.0, FrigidPriority::Level1)),
        ];
        let id = stage.ability(team, sites, &[]);
        let player = player(&mut stage);
        hold(&mut stage, player, meter(0.0, 0.0));

        stage.invoke(team, id, SITE, None, Default::default());
        stage.invoke(team, id, OTHER_SITE, None, Default::default());
        stage.invoke(team, id, SITE, None, Default::default());
        assert_eq!(held(&stage, player), Some(meter(3.0, 0.0)));

        advance(&mut stage, TICK_WINDOW);
        stage.invoke(team, id, SITE, None, Default::default());
        assert_eq!(held(&stage, player), Some(meter(4.0, 0.0)));
    }

    #[test]
    fn a_ball_s_energy_survives_a_higher_tick_of_the_same_window() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let sites = vec![
            (SITE, change(1.0)),
            (OTHER_SITE, ranked_change(3.0, FrigidPriority::Level1)),
        ];
        let id = stage.ability(team, sites, &[]);
        let player = player(&mut stage);
        hold(&mut stage, player, meter(0.0, 100.0));

        stage.invoke(team, id, SITE, None, Default::default());
        add_energy(&mut stage.harness.world, player, 100.0);
        let gained = held(&stage, player);
        stage.invoke(team, id, OTHER_SITE, None, Default::default());

        assert_eq!(gained, Some(meter(0.0, 199.0)));
        assert_eq!(held(&stage, player), Some(meter(0.0, 197.0)));
        assert_eq!(shown(&stage, team, ENERGY_KEY), Some(197.0));
    }

    #[test]
    fn a_ball_never_lifts_energy_past_its_limit() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let player = player(&mut stage);
        hold(&mut stage, player, meter(20.0, 450.0));

        add_energy(&mut stage.harness.world, player, 100.0);

        assert_eq!(held(&stage, player), Some(meter(20.0, 500.0)));
    }

    /// `ability` on `holder` with `site` in modifier 0, named `name` and applied as id 3.
    fn in_modifier(
        stage: &mut Stage,
        holder: Entity,
        site: Site,
        name: &str,
        applier: u32,
    ) -> AbilityInvokeEntryHead {
        let id = stage.ability_with(holder, vec![(MODIFIER_SITE, site)], &[], 1);
        rename_modifier(stage, holder, id, name);
        let modifier = AppliedModifier {
            parent_name: TESTED,
            apply_entity_id: applier,
            ..crate::testing::modifier(holder, id, 3)
        };

        apply_modifier(&mut stage.harness.world, holder, modifier).unwrap();

        AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 3,
            local_id: MODIFIER_SITE.encode(),
            ..AbilityInvokeEntryHead::default()
        }
    }

    fn rename_modifier(stage: &mut Stage, holder: Entity, id: InstancedAbilityId, name: &str) {
        let mut abilities = stage.harness.world.get_mut::<Abilities>(holder).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        Arc::make_mut(&mut instance.config).modifiers[0].name = name.to_owned();
    }

    #[test]
    fn an_energy_cost_site_never_raises_the_bar() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let team = team(&mut stage);
        let head = in_modifier(&mut stage, team, change(50.0), "CostEnergy_Once", 0);
        let player = player(&mut stage);
        hold(&mut stage, player, meter(10.0, 30.0));

        stage.invoke_head(team, head.clone(), AbilityData::default());
        stage.invoke_head(team, head, AbilityData::default());

        assert_eq!(held(&stage, player), Some(meter(10.0, 0.0)));
    }

    #[test]
    fn a_tick_on_a_playerless_entity_moves_the_meter_of_its_modifiers_applier() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let scene = stage.harness.big_world();
        let guest_avatar = stage.harness.enter(GUEST, scene, Vec3::ZERO);
        let applier = stage.harness.entity_id(guest_avatar);
        let monster = stage.monster;
        let head = in_modifier(&mut stage, monster, change(-5.0), "Warm_Team", applier);
        let guest = stage.harness.player(GUEST);
        let owner = player(&mut stage);
        hold(&mut stage, guest, meter(20.0, 0.0));
        hold(&mut stage, owner, meter(20.0, 0.0));

        stage.invoke_head(monster, head, AbilityData::default());

        assert_eq!(held(&stage, guest), Some(meter(15.0, 0.0)));
        assert_eq!(held(&stage, owner), Some(meter(20.0, 0.0)));
    }

    #[test]
    fn a_resist_of_a_despawned_holder_is_dropped_on_the_next_add() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let scene = stage.harness.big_world();
        let benched = stage.harness.off_field_avatar(OWNER, scene);
        stage.ability(benched, vec![(SITE, resist(1.0))], &[]);
        stage.harness.world.despawn(benched);

        let avatar = stage.avatar;
        stage.ability(avatar, vec![(SITE, resist(-0.5))], &[]);

        let player = player(&mut stage);
        let resists = stage.harness.world.get::<FrigidResists>(player).unwrap();
        let holders: Vec<Entity> = resists.0.iter().map(|resist| resist.holder).collect();
        assert_eq!(holders, [avatar]);
    }

    /// The harness spawns without hooks, so this runs the registered ones in their order.
    fn spawned_team(stage: &mut Stage) -> Entity {
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(OWNER, scene);

        let hooks = stage.harness.world.resource::<InfoHooks>().spawned.clone();
        for hook in hooks {
            hook(&mut stage.harness.world, team, ServerEntity::Team);
        }

        team
    }

    fn wire(stage: &Stage, team: Entity) -> Vec<(u32, f32)> {
        ability_sync_state(&stage.harness.world, team)
            .sgv_dynamic_value_map
            .into_iter()
            .filter_map(|entry| match (entry.key?.r#type?, entry.value?) {
                (
                    ability_string::Type::Hash(hash),
                    ability_scalar_value_entry::Value::FloatValue(value),
                ) => Some((hash, value)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_spawned_team_entity_holds_the_meter_before_the_frigid_ability_arrives() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        stage.harness.clear_sent();

        let team = spawned_team(&mut stage);

        let mut listed = wire(&stage, team);
        listed.sort_by_key(|(hash, _)| *hash);
        let mut seeded = vec![
            (key_hash(FRIGID_KEY).0.0, 0.0),
            (key_hash(ENERGY_KEY).0.0, 250.0),
            (key_hash("SGV_PlayerTeam_MagnetPower").0.0, 0.0),
        ];
        seeded.sort_by_key(|(hash, _)| *hash);
        assert_eq!(listed, seeded);

        let frigid = mixin(MixinKind::SnezhnayaFrigid, MixinParams::None);
        stage.ability(team, vec![(SITE, frigid)], &[]);
        let sent = stage.harness.sent::<ServerGlobalValueChangeNotify>();
        assert!(
            sent.is_empty(),
            "seeded values go out in the team info, not as notifies"
        );
    }

    #[test]
    fn a_team_entity_spawned_while_a_meter_is_held_shows_that_meter() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let player = player(&mut stage);
        hold(&mut stage, player, meter(40.0, 120.0));

        let team = spawned_team(&mut stage);

        assert_eq!(shown(&stage, team, FRIGID_KEY), Some(40.0));
        assert_eq!(shown(&stage, team, ENERGY_KEY), Some(120.0));
    }
}
