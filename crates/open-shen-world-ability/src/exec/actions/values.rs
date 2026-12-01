use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::server_update_global_value_notify::UpdateType;
use open_shen_proto::game::{AbilityActionSetCrashDamage, ServerUpdateGlobalValueNotify};
use open_shen_resources::{
    AbilityFormula, ActionParams, ActionTarget, ConfigAction, ConfigTypeName, FightPropSource,
    REACTION_DAMAGE_SUFFIX, TeamPropPick, TeamType, key_hash,
};
use open_shen_types::FightProp;
use open_shen_world_combat::{FightProps, KillHooks, Layer};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use crate::exec::{ExecCtx, ExecError, eval, prop};
use crate::instance::Abilities;
use crate::invoke::resolve;
use crate::modifier::{AbilitySwitches, Modifiers};
use crate::values::{
    dynamic_value, read_dynamic_float, scene_and_id, set_dynamic_value, set_server_dynamic_value,
    write_server_global_value,
};

/// Official `findTopOwner` gives up past this many owners.
const MAX_OWNER_HOPS: usize = 10;

/// Official `calcAbilityFormula`'s launch angle.
const THROW_ANGLE_RAD: f64 = 0.942_477_76;

/// Official `CopyGlobalValueImpl`: under the switch, an `Applier` copy into a reaction damage key.
pub(super) fn copy_global_value(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CopyGlobalValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let switched = world
        .get_resource::<AbilitySwitches>()
        .is_some_and(|switches| switches.use_server_dynamic_value);
    if !switched || !params.dst_key.ends_with(REACTION_DAMAGE_SUFFIX) {
        return Ok(());
    }
    if params.src_target != ActionTarget::Applier {
        debug!(
            "{}: reaction damage copy from a non-applier source",
            ctx.target
        );
        return Ok(());
    }
    let Some(applier) = modifier_applier(world, ctx) else {
        debug!("{}: reaction damage copy without an applier", ctx.target);
        return Ok(());
    };

    let value = read_dynamic_float(world, applier, &params.src_key);
    set_server_dynamic_value(world, ctx.target, key_hash(&params.dst_key), value);
    Ok(())
}

/// Official `getApplyEntityId`, looked up in the target's scene; 0 names nobody.
pub fn modifier_applier(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    let key = ctx.modifier?;
    let applied = world.get::<Modifiers>(ctx.entity)?.get(key)?;
    let scene = world.get::<InScene>(ctx.target)?.scene;
    resolve(world, scene, applied.apply_entity_id)
}

/// Official `setServerFloatParam`: the server's own map, read only under the switch.
pub(super) fn set_override_map_value(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::SetOverrideMapValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let kind = &action.type_name;
    let mut value = eval(world, ctx, kind, &params.value);
    if params.use_limit_range {
        let min = eval(world, ctx, kind, &params.min_value);
        let max = eval(world, ctx, kind, &params.max_value);
        value = value.max(min).min(max);
    }

    set_server_override(world, ctx, &params.override_map_key, value);
    Ok(())
}

/// Official `setGlobalValueToOverrideMapHandler`; a target without the value writes nothing.
pub(super) fn set_global_value_to_override_map(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GlobalValueToOverrideMap(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let holder = if params.is_from_owner {
        top_owner(world, ctx.target)
    } else {
        Some(ctx.target)
    };
    let Some(holder) = holder else {
        debug!("{}: no top owner to read a global value from", ctx.target);
        return Ok(());
    };
    let Some(value) = dynamic_value(world, holder, key_hash(&params.global_value_key)) else {
        return Ok(());
    };

    let value = match params.ability_formula {
        AbilityFormula::None => value,
        AbilityFormula::DummyThrowSpeed => dummy_throw_speed(value),
    };
    set_server_override(world, ctx, &params.override_map_key, value);
    Ok(())
}

/// Official `findTopOwner`: `None` for an unowned entity or a chain past 10 owners.
pub(crate) fn top_owner(world: &World, entity: Entity) -> Option<Entity> {
    let owner_of = world.get_resource::<KillHooks>()?.gadget_owner?;
    let mut owner = owner_of(world, entity)?;
    for _ in 0..MAX_OWNER_HOPS {
        match owner_of(world, owner) {
            Some(next) => owner = next,
            None => return Some(owner),
        }
    }
    None
}

/// Official `calcAbilityFormula`, a throw speed from a distance.
fn dummy_throw_speed(distance: f32) -> f32 {
    let sin = THROW_ANGLE_RAD.sin() as f32;
    ((distance * 30.0) / (10.0 * (10.0 * sin))).sqrt() - 1.0
}

/// Official `setRandomOverrideMapValueHandler`: the client's roll, refused outside the range.
pub(super) fn set_random_override_map_value(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::RandomOverrideMapValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let roll = match ctx.payload {
        AbilityData::AbilityActionSetRandomOverrideMapValue(payload) => payload.random_value,
        AbilityData::Raw { bytes, .. } if !bytes.is_empty() => {
            debug!("{}: random override payload did not decode", ctx.entity);
            return Ok(());
        }
        _ => 0.0,
    };
    let range = params.value_range_min..=params.value_range_max;
    if !range.contains(&roll) {
        debug!(
            "{}: random override {roll} outside {range:?}, refused",
            ctx.entity
        );
        return Ok(());
    }

    set_server_override(world, ctx, &params.override_map_key, roll);
    Ok(())
}

/// Official `setGlobalValueByTargetDistanceHandler`, written on the invoke's entity.
pub(super) fn set_global_value_by_target_distance(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::TargetDistance(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let position = |entity| {
        world
            .get::<Transform>(entity)
            .map(|transform| transform.pos)
    };
    let (Some(source), Some(target)) = (position(ctx.entity), position(ctx.target)) else {
        return Ok(());
    };

    let distance = if params.is_xz {
        source.xz().distance(target.xz())
    } else {
        source.distance(target)
    };
    set_dynamic_value(world, ctx.entity, key_hash(&params.key), distance);
    Ok(())
}

/// Official `getTeamTotalMaxEnergyToOverridemapHandler`; the invoke's owner stands for its sender.
pub(super) fn get_team_total_max_energy(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::TeamMaxEnergy(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some((player, _)) = owner_of(world, ctx.entity) else {
        debug!(
            "{}: team energy asked by an entity no player owns",
            ctx.entity
        );
        return Ok(());
    };

    let avatars = match params.team_type {
        TeamType::CurTeam => on_field(world, player),
        TeamType::BigTeam => big_team(world, player),
    };
    let total: f32 = avatars
        .into_iter()
        .filter_map(|avatar| world.get::<FightProps>(avatar)?.energy())
        .map(|(_, _, max)| max)
        .sum();
    set_server_override(world, ctx, &params.override_map_key, total);
    Ok(())
}

/// Official `foreachAvatarInSceneTeam`: the field avatars of every player in `player`'s scene.
pub(super) fn big_team(world: &World, player: Entity) -> Vec<Entity> {
    let Some(presence) = world.get::<ScenePresence>(player) else {
        return Vec::new();
    };
    let index = world.resource::<PlayerIndex>();
    players_in_scene(world, presence.scene)
        .into_iter()
        .filter_map(|uid| index.get(uid))
        .flat_map(|member| on_field(world, member))
        .collect()
}

/// Official `setTeamFightPropertyToOverrideMapKeyHandler`.
pub(super) fn set_team_fight_property(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::TeamFightProperty(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let fight_prop = params.fight_property;
    if matches!(fight_prop, FightProp::None | FightProp::Unknown) {
        warn_unknown_prop(&action.type_name);
        return Ok(());
    }

    let index = world.resource::<PlayerIndex>();
    let values: Vec<f32> = viewers_of(world, ctx.entity)
        .into_iter()
        .filter_map(|uid| index.get(uid))
        .flat_map(|viewer| on_field(world, viewer))
        .map(|avatar| prop(world, avatar, fight_prop))
        .collect();
    let picked = match params.pick {
        TeamPropPick::Max => values.into_iter().reduce(f32::max),
        TeamPropPick::Min => values.into_iter().reduce(f32::min),
    };
    let Some(mut value) = picked else {
        return Ok(());
    };

    if params.use_limit_range {
        let kind = &action.type_name;
        let max = eval(world, ctx, kind, &params.max_value);
        let min = eval(world, ctx, kind, &params.min_value);
        value = value.max(min).min(max);
    }
    set_server_override(world, ctx, &params.override_map_key, value);
    Ok(())
}

/// Official `resetAbilitySpecialHandler`: the config's special, not the overridden one.
pub(super) fn reset_ability_special(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ResetAbilitySpecial(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let special = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability))
        .and_then(|instance| {
            let key = key_hash(&params.value_name);
            instance.config.specials.get(&key).copied()
        })
        .unwrap_or(0.0);

    set_server_override(world, ctx, &params.key_name, special);
    Ok(())
}

/// Official `setCrashDamageHandler`, which deals no damage itself.
pub(super) fn set_crash_damage(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::CrashDamage(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let crash = match ctx.payload {
        AbilityData::AbilityActionSetCrashDamage(payload) => payload.clone(),
        AbilityData::Raw { bytes, .. } if !bytes.is_empty() => {
            debug!("{}: crash damage payload did not decode", ctx.entity);
            return Ok(());
        }
        _ => AbilityActionSetCrashDamage::default(),
    };

    set_server_override(world, ctx, &params.key, crash.damage);

    let hit = crash.hit_pos.unwrap_or_default();
    for (axis, value) in [hit.x, hit.y, hit.z].into_iter().enumerate() {
        let key = key_hash(&format!("{}_{axis}", params.key));
        set_dynamic_value(world, ctx.target, key, value);
    }
    Ok(())
}

/// No 3.4 handler; Starlight (kitkat-multiverse) on 7.0. A source we can't resolve stays relayed.
pub(super) fn get_fight_property(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::FightProperty(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if matches!(params.fight_prop, FightProp::None | FightProp::Unknown) {
        warn_unknown_prop(&action.type_name);
        return Ok(());
    }
    if params.global_value_key.is_empty() {
        return Ok(());
    }
    let source = match params.source {
        FightPropSource::Self_ => Some(ctx.entity),
        FightPropSource::Target => Some(ctx.target),
        FightPropSource::Caster => Some(ctx.caster),
        FightPropSource::CasterOriginOwner => top_owner(world, ctx.caster),
        FightPropSource::Other => None,
    };
    let Some(props) = source.and_then(|source| world.get::<FightProps>(source)) else {
        debug!(
            "{}: no fight prop source for {}",
            ctx.entity, action.type_name
        );
        return Ok(());
    };

    let target = ctx.target;
    let value = props.get(params.fight_prop, Layer::WithAbility);
    let key = key_hash(&params.global_value_key);
    set_dynamic_value(world, target, key, value);
    set_server_override(world, ctx, &params.global_value_key, value);
    write_server_global_value(world, target, key, value);
    Ok(())
}

/// Not in 3.4; Starlight (kitkat-multiverse) on 7.0, which sends the value to the whole scene.
pub(super) fn set_global_value_v2(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GlobalValueV2(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    // The client's roll never reaches us.
    if params.key.is_empty() || params.random_in_range {
        return Ok(());
    }

    let target = ctx.target;
    let key = key_hash(&params.key);
    let kind = &action.type_name;
    let mut value = eval(world, ctx, kind, &params.value);
    if params.use_limit_range {
        let min = eval(world, ctx, kind, &params.min_value);
        let max = eval(world, ctx, kind, &params.max_value);
        value = value.max(min).min(max);
    }
    set_dynamic_value(world, target, key, value);

    let Some((scene, entity_id)) = scene_and_id(world, target) else {
        return Ok(());
    };
    let notify = ServerUpdateGlobalValueNotify {
        entity_id,
        key_hash: key.0.0,
        update_type: UpdateType::SET,
        value,
        ..ServerUpdateGlobalValueNotify::default()
    };
    send(
        world,
        Recipient::Scene {
            scene,
            except: None,
        },
        notify,
    );
    Ok(())
}

fn warn_unknown_prop(kind: &ConfigTypeName) {
    static UNKNOWN: AtomicU32 = AtomicU32::new(0);

    let count = UNKNOWN.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("{kind} names a fight prop the server does not know, skipped ({count} so far)");
    }
}

/// Official `setServerFloatParam` on the running ability, read under `use_server_override_map`.
pub fn set_server_override(world: &mut World, ctx: &ExecCtx, key: &str, value: f32) {
    let instance = world
        .get_mut::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.into_inner().get_mut(ctx.ability));
    if let Some(instance) = instance {
        instance.server_overrides.set(key_hash(key), value);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::seam::{PropMap, PropSource, PropSources};
    use open_shen_proto::game::{
        AbilityActionSetRandomOverrideMapValue, AbilityInvokeEntryHead,
        ServerGlobalValueChangeNotify, Vector,
    };
    use open_shen_resources::{
        ActionKind, ActionTarget, CopyGlobalValueParams, CrashDamageParams, DynamicFloat,
        FightPropSource, FightPropertyParams, GlobalValueToOverrideMapParams, GlobalValueV2Params,
        LocalId, RandomOverrideMapValueParams, ResetAbilitySpecialParams,
        SetOverrideMapValueParams, Site, TargetDistanceParams, TeamFightPropertyParams,
        TeamMaxEnergyParams,
    };
    use open_shen_types::Vec3;

    use super::*;
    use crate::exec::testing::{Stage, TESTED, action, on_added};
    use crate::ids::InstancedAbilityId;
    use crate::modifier::{AppliedModifier, apply_modifier};
    use crate::testing::{GUEST, OWNER, modifier};
    use crate::values::{GlobalValues, ServerDynamicValues, ServerGlobalValues};

    const BASE: [(FightProp, f32); 2] =
        [(FightProp::BaseHp, 1000.0), (FightProp::BaseAttack, 100.0)];

    fn server_override(stage: &Stage, id: InstancedAbilityId, key: &str) -> Option<f32> {
        let abilities = stage.harness.world.get::<Abilities>(stage.avatar).unwrap();
        abilities
            .get(id)
            .unwrap()
            .server_overrides
            .get(key_hash(key))
    }

    fn global(stage: &Stage, entity: Entity, key: &str) -> Option<f32> {
        let values = stage.harness.world.get::<GlobalValues>(entity)?;
        values.get(key_hash(key))
    }

    fn to_override(global_value_key: &str, params: GlobalValueToOverrideMapParams) -> Site {
        let params = GlobalValueToOverrideMapParams {
            global_value_key: global_value_key.to_owned(),
            override_map_key: "Out".to_owned(),
            ..params
        };
        action(
            ActionKind::SetGlobalValueToOverrideMap,
            ActionParams::GlobalValueToOverrideMap(Box::new(params)),
        )
    }

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    #[test]
    fn a_limited_value_is_clamped_into_the_server_map_only() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let params = SetOverrideMapValueParams {
            override_map_key: "Stack".to_owned(),
            value: DynamicFloat::Const(12.0),
            use_limit_range: true,
            min_value: DynamicFloat::Const(0.0),
            max_value: DynamicFloat::Const(5.0),
        };
        let site = action(
            ActionKind::SetOverrideMapValue,
            ActionParams::SetOverrideMapValue(Box::new(params)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let abilities = stage.harness.world.get::<Abilities>(avatar).unwrap();
        let instance = abilities.get(id).unwrap();
        assert_eq!(instance.server_overrides.get(key_hash("Stack")), Some(5.0));
        assert_eq!(instance.overrides.get(key_hash("Stack")), None);
    }

    #[test]
    fn set_global_value_to_override_map_reads_the_target_global_value() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let world = &mut stage.harness.world;
        set_dynamic_value(world, monster, key_hash("_Charge"), 2.0);
        set_dynamic_value(world, avatar, key_hash("_Charge"), 9.0);
        let site = to_override("_Charge", GlobalValueToOverrideMapParams::default());
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(server_override(&stage, id, "Out"), Some(2.0));
    }

    #[test]
    fn from_owner_reads_the_top_owner_and_a_missing_value_writes_nothing() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let world = &mut stage.harness.world;
        world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });
        let middle = world.spawn(TestOwner(avatar)).id();
        world.entity_mut(monster).insert(TestOwner(middle));
        set_dynamic_value(world, avatar, key_hash("_Charge"), 3.0);
        let from_owner = GlobalValueToOverrideMapParams {
            is_from_owner: true,
            ..GlobalValueToOverrideMapParams::default()
        };
        let sites = vec![
            (on_added(1), to_override("_Charge", from_owner.clone())),
            (on_added(2), to_override("_Missing", from_owner)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );
        stage.invoke(
            avatar,
            id,
            on_added(2),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(server_override(&stage, id, "Out"), Some(3.0));
    }

    #[test]
    fn dummy_throw_speed_converts_the_global_value() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        set_dynamic_value(&mut stage.harness.world, avatar, key_hash("_Throw"), 10.0);
        let formula = GlobalValueToOverrideMapParams {
            ability_formula: AbilityFormula::DummyThrowSpeed,
            ..GlobalValueToOverrideMapParams::default()
        };
        let id = stage.ability(
            avatar,
            vec![(on_added(1), to_override("_Throw", formula))],
            &[],
        );

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        // sqrt(300 / (100 * sin(0.94247776))) - 1
        let speed = server_override(&stage, id, "Out").unwrap();
        assert!((speed - 0.925_67).abs() < 1e-4, "{speed}");
    }

    #[test]
    fn a_random_override_value_outside_the_range_is_refused() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let params = RandomOverrideMapValueParams {
            override_map_key: "Roll".to_owned(),
            value_range_min: -0.5,
            value_range_max: 1.0,
        };
        let site = action(
            ActionKind::SetRandomOverrideMapValue,
            ActionParams::RandomOverrideMapValue(Box::new(params)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);
        let roll = |random_value| {
            AbilityData::AbilityActionSetRandomOverrideMapValue(
                AbilityActionSetRandomOverrideMapValue {
                    random_value,
                    ..AbilityActionSetRandomOverrideMapValue::default()
                },
            )
        };

        stage.invoke(avatar, id, on_added(1), None, roll(0.5));
        stage.invoke(avatar, id, on_added(1), None, roll(2.0));
        assert_eq!(server_override(&stage, id, "Roll"), Some(0.5));
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        // An empty payload reads 0, as official's parse of no bytes.
        assert_eq!(server_override(&stage, id, "Roll"), Some(0.0));
    }

    #[test]
    fn set_global_value_by_target_distance_writes_the_distance_on_the_source() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage
            .harness
            .world
            .get_mut::<Transform>(monster)
            .unwrap()
            .pos = Vec3::new(3.0, 12.0, 4.0);
        let distance = |key: &str, is_xz| {
            let params = TargetDistanceParams {
                key: key.to_owned(),
                is_xz,
            };
            action(
                ActionKind::SetGlobalValueByTargetDistance,
                ActionParams::TargetDistance(params),
            )
        };
        let sites = vec![
            (on_added(1), distance("_Full", false)),
            (on_added(2), distance("_Ground", true)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        for site in [on_added(1), on_added(2)] {
            stage.invoke(avatar, id, site, Some(monster), AbilityData::default());
        }

        assert_eq!(global(&stage, avatar, "_Full"), Some(13.0));
        assert_eq!(global(&stage, avatar, "_Ground"), Some(5.0));
        assert_eq!(global(&stage, monster, "_Full"), None);
    }

    fn with_max_energy(stage: &mut Stage, avatar: Entity, max: f32) {
        let world = &mut stage.harness.world;
        world.entity_mut(avatar).entry::<FightProps>().or_default();
        world.entity_mut(avatar).entry::<PropSources>().or_default();
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let props = vec![(FightProp::BaseHp, 100.0), (FightProp::MaxWaterEnergy, max)];
        PropSources::set(&mut sources, PropSource::Base, PropMap(props));
        stage.harness.settle();
    }

    #[test]
    fn team_total_max_energy_sums_the_players_field_avatars() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0), (FightProp::MaxFireEnergy, 80.0)]);
        let avatar = stage.avatar;
        let scene = stage.harness.big_world();
        let partner = stage.harness.off_field_avatar(crate::testing::OWNER, scene);
        with_max_energy(&mut stage, partner, 60.0);
        let guest = stage.harness.enter(GUEST, scene, Vec3::ZERO);
        with_max_energy(&mut stage, guest, 40.0);
        let total = |key: &str, team_type| {
            let params = TeamMaxEnergyParams {
                override_map_key: key.to_owned(),
                team_type,
            };
            action(
                ActionKind::GetTeamTotalMaxEnergyToOverrideMap,
                ActionParams::TeamMaxEnergy(params),
            )
        };
        let sites = vec![
            (on_added(1), total("Mine", TeamType::CurTeam)),
            (on_added(2), total("Big", TeamType::BigTeam)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        for site in [on_added(1), on_added(2)] {
            stage.invoke(avatar, id, site, None, AbilityData::default());
        }

        assert_eq!(server_override(&stage, id, "Mine"), Some(140.0));
        assert_eq!(server_override(&stage, id, "Big"), Some(180.0));
    }

    #[test]
    fn team_fight_property_takes_the_largest_field_avatar_value() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0), (FightProp::BaseAttack, 50.0)]);
        let avatar = stage.avatar;
        let scene = stage.harness.big_world();
        let guest = stage.harness.enter(GUEST, scene, Vec3::ZERO);
        stage
            .harness
            .world
            .entity_mut(guest)
            .entry::<FightProps>()
            .or_default();
        stage.props(
            guest,
            &[(FightProp::BaseHp, 100.0), (FightProp::BaseAttack, 70.0)],
        );
        let team = |key: &str, pick, use_limit_range| {
            let params = TeamFightPropertyParams {
                override_map_key: key.to_owned(),
                fight_property: FightProp::BaseAttack,
                pick,
                use_limit_range,
                min_value: DynamicFloat::Const(0.0),
                max_value: DynamicFloat::Const(60.0),
            };
            action(
                ActionKind::SetTeamFightPropertyToOverrideMapKey,
                ActionParams::TeamFightProperty(Box::new(params)),
            )
        };
        let sites = vec![
            (on_added(1), team("Max", TeamPropPick::Max, false)),
            (on_added(2), team("Min", TeamPropPick::Min, false)),
            (on_added(3), team("Capped", TeamPropPick::Max, true)),
        ];
        let id = stage.ability(avatar, sites, &[]);

        for site in [on_added(1), on_added(2), on_added(3)] {
            stage.invoke(avatar, id, site, None, AbilityData::default());
        }

        assert_eq!(server_override(&stage, id, "Max"), Some(70.0));
        assert_eq!(server_override(&stage, id, "Min"), Some(50.0));
        assert_eq!(server_override(&stage, id, "Capped"), Some(60.0));
    }

    #[test]
    fn reset_ability_special_copies_the_config_special() {
        let mut stage = Stage::new(&BASE);
        let avatar = stage.avatar;
        let reset = |value_name: &str| {
            let params = ResetAbilitySpecialParams {
                key_name: value_name.to_owned() + "_Out",
                value_name: value_name.to_owned(),
            };
            action(
                ActionKind::ResetAbilitySpecial,
                ActionParams::ResetAbilitySpecial(params),
            )
        };
        let sites = vec![
            (on_added(1), reset("Base")),
            (on_added(2), reset("Missing")),
        ];
        let id = stage.ability(avatar, sites, &[("Base", 4.0)]);
        {
            let world = &mut stage.harness.world;
            let mut abilities = world.get_mut::<Abilities>(avatar).unwrap();
            let instance = abilities.get_mut(id).unwrap();
            instance.overrides.set(key_hash("Base"), 8.0);
        }

        for site in [on_added(1), on_added(2)] {
            stage.invoke(avatar, id, site, None, AbilityData::default());
        }

        assert_eq!(server_override(&stage, id, "Base_Out"), Some(4.0));
        assert_eq!(server_override(&stage, id, "Missing_Out"), Some(0.0));
    }

    #[test]
    fn set_crash_damage_writes_damage_and_hit_position() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let params = CrashDamageParams {
            key: "Crash".to_owned(),
        };
        let site = action(
            ActionKind::SetCrashDamage,
            ActionParams::CrashDamage(params),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);
        let payload = AbilityData::AbilityActionSetCrashDamage(AbilityActionSetCrashDamage {
            hit_pos: Some(Vector {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                ..Vector::default()
            }),
            damage: 250.0,
            ..AbilityActionSetCrashDamage::default()
        });

        stage.invoke(avatar, id, on_added(1), Some(monster), payload);

        assert_eq!(server_override(&stage, id, "Crash"), Some(250.0));
        assert_eq!(global(&stage, monster, "Crash_0"), Some(1.0));
        assert_eq!(global(&stage, monster, "Crash_1"), Some(2.0));
        assert_eq!(global(&stage, monster, "Crash_2"), Some(3.0));
        assert_eq!(stage.hp(monster), 1000.0);
    }

    #[test]
    fn get_fight_property_writes_global_override_and_sgv() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let fight = |fight_prop| {
            let params = FightPropertyParams {
                fight_prop,
                global_value_key: "_TargetMaxHp".to_owned(),
                source: FightPropSource::Target,
            };
            action(
                ActionKind::GetFightProperty,
                ActionParams::FightProperty(params),
            )
        };
        let sites = vec![
            (on_added(1), fight(FightProp::MaxHp)),
            (on_added(2), fight(FightProp::Unknown)),
        ];
        let id = stage.ability(avatar, sites, &[]);
        stage.harness.clear_sent();

        for site in [on_added(1), on_added(2)] {
            stage.invoke(avatar, id, site, Some(monster), AbilityData::default());
        }

        assert_eq!(global(&stage, monster, "_TargetMaxHp"), Some(1000.0));
        assert_eq!(server_override(&stage, id, "_TargetMaxHp"), Some(1000.0));
        let world = &stage.harness.world;
        let server = world.get::<ServerGlobalValues>(monster).unwrap();
        assert_eq!(server.get(key_hash("_TargetMaxHp")), Some(1000.0));
        let sent = stage.harness.sent::<ServerGlobalValueChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_id, stage.harness.entity_id(monster));
        assert_eq!(sent[0].1.value, 1000.0);
    }

    #[test]
    fn set_global_value_v2_sets_and_notifies_the_scene() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let scene = stage.harness.big_world();
        let params = GlobalValueV2Params {
            key: "_Phase".to_owned(),
            value: DynamicFloat::Key(key_hash("Step")),
            ..GlobalValueV2Params::default()
        };
        let site = action(
            ActionKind::SetGlobalValueV2,
            ActionParams::GlobalValueV2(params),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[("Step", 2.0)]);
        stage.harness.clear_sent();

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(global(&stage, monster, "_Phase"), Some(2.0));
        let sent = stage.harness.sent::<ServerUpdateGlobalValueNotify>();
        let everyone = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, everyone);
        assert_eq!(sent[0].1.update_type, UpdateType::SET);
        assert_eq!(sent[0].1.key_hash, key_hash("_Phase").0.0);
        assert_eq!(sent[0].1.entity_id, stage.harness.entity_id(monster));
        assert_eq!(sent[0].1.value, 2.0);
    }

    fn fight_property(source: FightPropSource) -> Site {
        let params = FightPropertyParams {
            fight_prop: FightProp::MaxHp,
            global_value_key: "_MaxHp".to_owned(),
            source,
        };
        action(
            ActionKind::GetFightProperty,
            ActionParams::FightProperty(params),
        )
    }

    #[test]
    fn get_fight_property_reads_a_caster_source_into_the_target() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.props(avatar, &[(FightProp::BaseHp, 2000.0)]);
        let sites = vec![(on_added(1), fight_property(FightPropSource::Caster))];
        let id = stage.ability(avatar, sites, &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(global(&stage, monster, "_MaxHp"), Some(2000.0));
        assert_eq!(global(&stage, avatar, "_MaxHp"), None);
    }

    #[test]
    fn get_fight_property_reads_its_own_entity_by_default() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.props(avatar, &[(FightProp::BaseHp, 2000.0)]);
        let site = LocalId::ModifierAction {
            modifier: 0,
            config: 0,
            action: 1,
        };
        let id = stage.ability(
            avatar,
            vec![(site, fight_property(FightPropSource::Self_))],
            &[],
        );
        let applied = AppliedModifier {
            parent_name: TESTED,
            ..modifier(avatar, id, 7)
        };
        apply_modifier(&mut stage.harness.world, monster, applied).unwrap();
        let head = AbilityInvokeEntryHead {
            instanced_modifier_id: 7,
            local_id: site.encode(),
            target_id: stage.harness.entity_id(avatar),
            ..AbilityInvokeEntryHead::default()
        };

        stage.invoke_head(monster, head, AbilityData::default());

        assert_eq!(global(&stage, avatar, "_MaxHp"), Some(1000.0));
    }

    #[test]
    fn get_fight_property_reads_the_caster_top_owner_into_the_target() {
        let mut stage = Stage::new(&BASE);
        let (avatar, turret) = (stage.avatar, stage.monster);
        stage.props(avatar, &[(FightProp::BaseHp, 2000.0)]);
        let scene = stage.harness.big_world();
        let target = stage.harness.monster(scene, OWNER);
        let world = &mut stage.harness.world;
        world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });
        world.entity_mut(turret).insert(TestOwner(avatar));
        let sites = vec![(
            on_added(1),
            fight_property(FightPropSource::CasterOriginOwner),
        )];
        let id = stage.ability(turret, sites, &[]);
        stage.harness.clear_sent();

        stage.invoke(
            turret,
            id,
            on_added(1),
            Some(target),
            AbilityData::default(),
        );

        assert_eq!(global(&stage, target, "_MaxHp"), Some(2000.0));
        let world = &stage.harness.world;
        let server = world.get::<ServerGlobalValues>(target).unwrap();
        assert_eq!(server.get(key_hash("_MaxHp")), Some(2000.0));
        let sent = stage.harness.sent::<ServerGlobalValueChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_id, stage.harness.entity_id(target));
    }

    #[test]
    fn get_fight_property_from_an_unresolved_source_writes_and_sends_nothing() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.harness.world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });
        let sites = vec![
            (on_added(1), fight_property(FightPropSource::Other)),
            (
                on_added(2),
                fight_property(FightPropSource::CasterOriginOwner),
            ),
            (on_added(3), fight_property(FightPropSource::Target)),
        ];
        let id = stage.ability(avatar, sites, &[]);
        stage
            .harness
            .world
            .entity_mut(monster)
            .remove::<FightProps>();
        stage.harness.clear_sent();

        for site in [on_added(1), on_added(2), on_added(3)] {
            stage.invoke(avatar, id, site, Some(monster), AbilityData::default());
        }

        assert_eq!(global(&stage, monster, "_MaxHp"), None);
        assert_eq!(server_override(&stage, id, "_MaxHp"), None);
        assert!(
            stage
                .harness
                .sent::<ServerGlobalValueChangeNotify>()
                .is_empty()
        );
    }

    fn global_value_v2(use_limit_range: bool, random_in_range: bool) -> Site {
        let params = GlobalValueV2Params {
            key: "_Phase".to_owned(),
            value: DynamicFloat::Const(5.0),
            use_limit_range,
            min_value: DynamicFloat::Const(1.0),
            max_value: DynamicFloat::Key(key_hash("Max")),
            random_in_range,
        };
        action(
            ActionKind::SetGlobalValueV2,
            ActionParams::GlobalValueV2(params),
        )
    }

    #[test]
    fn set_global_value_v2_clamps_a_limited_value_and_leaves_a_random_one_to_the_client() {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let sites = vec![
            (on_added(1), global_value_v2(false, true)),
            (on_added(2), global_value_v2(true, true)),
            (on_added(3), global_value_v2(true, false)),
        ];
        let id = stage.ability(avatar, sites, &[("Max", 3.0)]);
        stage.harness.clear_sent();

        for site in [on_added(1), on_added(2)] {
            stage.invoke(avatar, id, site, Some(monster), AbilityData::default());
        }
        assert_eq!(global(&stage, monster, "_Phase"), None);
        assert!(
            stage
                .harness
                .sent::<ServerUpdateGlobalValueNotify>()
                .is_empty()
        );

        stage.invoke(
            avatar,
            id,
            on_added(3),
            Some(monster),
            AbilityData::default(),
        );
        assert_eq!(global(&stage, monster, "_Phase"), Some(3.0));
        let sent = stage.harness.sent::<ServerUpdateGlobalValueNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.value, 3.0);
    }

    const REACTION_DAMAGE: &str = "ElementAbility_Electric_BaseReactionDamage";

    fn reaction_copy(src_target: ActionTarget, dst_key: &str) -> Site {
        let params = CopyGlobalValueParams {
            src_target,
            src_key: REACTION_DAMAGE.to_owned(),
            dst_key: dst_key.to_owned(),
        };
        action(
            ActionKind::CopyGlobalValue,
            ActionParams::CopyGlobalValue(Box::new(params)),
        )
    }

    /// Runs `site` from the avatar's modifier on the monster; the avatar's server copy holds 40.
    fn copy_from_applier(server_switch: bool, site: Site) -> Stage {
        let mut stage = Stage::new(&BASE);
        let (avatar, monster) = (stage.avatar, stage.monster);
        stage.harness.world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: server_switch,
            ..AbilitySwitches::default()
        });
        let world = &mut stage.harness.world;
        set_dynamic_value(world, avatar, key_hash(REACTION_DAMAGE), 99.0);
        set_server_dynamic_value(world, avatar, key_hash(REACTION_DAMAGE), 40.0);
        let local = LocalId::ModifierAction {
            modifier: 0,
            config: 0,
            action: 1,
        };
        let id = stage.ability(avatar, vec![(local, site)], &[]);
        let applied = AppliedModifier {
            parent_name: TESTED,
            apply_entity_id: stage.harness.entity_id(avatar),
            ..modifier(avatar, id, 7)
        };
        apply_modifier(&mut stage.harness.world, monster, applied).unwrap();
        let head = AbilityInvokeEntryHead {
            instanced_modifier_id: 7,
            local_id: local.encode(),
            ..AbilityInvokeEntryHead::default()
        };
        stage.harness.clear_sent();

        stage.invoke_head(monster, head, AbilityData::default());
        stage
    }

    fn server_dynamic(stage: &Stage, entity: Entity, key: &str) -> Option<f32> {
        let values = stage.harness.world.get::<ServerDynamicValues>(entity)?;
        values.get(key_hash(key))
    }

    #[test]
    fn copy_global_value_copies_the_applier_reaction_damage_into_the_server_map() {
        let site = reaction_copy(ActionTarget::Applier, REACTION_DAMAGE);
        let mut stage = copy_from_applier(true, site);
        let monster = stage.monster;

        assert_eq!(server_dynamic(&stage, monster, REACTION_DAMAGE), Some(40.0));
        assert_eq!(global(&stage, monster, REACTION_DAMAGE), None);
        assert!(
            stage
                .harness
                .sent::<ServerGlobalValueChangeNotify>()
                .is_empty()
        );
    }

    #[test]
    fn copy_global_value_copies_nothing_off_the_switch_or_its_one_rule() {
        let off = copy_from_applier(false, reaction_copy(ActionTarget::Applier, REACTION_DAMAGE));
        let caster = copy_from_applier(true, reaction_copy(ActionTarget::Caster, REACTION_DAMAGE));
        let other_key = copy_from_applier(true, reaction_copy(ActionTarget::Applier, "_Damage"));

        assert_eq!(server_dynamic(&off, off.monster, REACTION_DAMAGE), None);
        assert_eq!(
            server_dynamic(&caster, caster.monster, REACTION_DAMAGE),
            None
        );
        assert_eq!(
            server_dynamic(&other_key, other_key.monster, "_Damage"),
            None
        );
    }
}
