//! `ServerLuaCall`: the ability half of a Lua call, handed on as an intent.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, LuaCallPlayer, LuaCallType};
use open_shen_types::{AbilityHash, EntityId, GadgetId, GroupId, Uid};
use open_shen_world_combat::{KillHooks, original_player};
use open_shen_world_scene::entity::ConfigRef;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};
use crate::grant::group::ability_source_group;
use crate::instance::Abilities;
use crate::level_bank;
use crate::values::scene_and_id;

/// A Lua function an ability asks for, resolved at request time: a later `KillSelf` may despawn.
#[derive(Clone, Debug, PartialEq)]
pub struct AbilityLuaCall {
    pub call_type: LuaCallType,
    /// The invoking entity's scene.
    pub scene: Entity,
    /// None when the entity, or its owner under the `Owner` call types, is gone.
    pub src: Option<LuaCallSrc>,
    /// The invoking entity.
    pub source_id: EntityId,
    /// None when the target is off the scene.
    pub target_id: Option<EntityId>,
    pub ability: Option<AbilityHash>,
    /// The marked group that gave the source this ability, which `AbilityGroupSourceGroup` runs.
    pub source_group: Option<GroupId>,
    pub function: String,
    /// All three evaluated when `param_num` is non-zero, else 0. Only `param_num` reach the call.
    pub params: [f32; 3],
    pub param_num: u32,
    /// Evaluated named params, passed as one table when there are any.
    pub param_table: BTreeMap<String, f32>,
    /// The groups `SpecificGroup` calls.
    pub call_param_list: Vec<u32>,
    /// The player the call is for, else the invoke's sender. None from a server hook.
    pub uid: Option<Uid>,
}

impl Intent for AbilityLuaCall {}

/// Raised for a call whose function no script defines.
#[derive(Clone, Debug, PartialEq)]
pub struct UnscriptedLuaCall(pub AbilityLuaCall);

impl Event for UnscriptedLuaCall {}

/// The entity the script is looked up from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LuaCallSrc {
    pub entity_id: EntityId,
    /// The group with the entity's config id in it. Group members only.
    pub config: Option<ConfigRef>,
    /// The key the controller is found by, gadgets only.
    pub gadget_id: Option<GadgetId>,
    /// The ancestry owner player, the uid `CurGalleryControlGroup` passes instead.
    pub owner_uid: Option<Uid>,
}

/// Installed by world-group and world-gadget, whose components this crate can't read.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LuaCallHooks {
    pub group_member: Option<fn(&World, Entity) -> Option<ConfigRef>>,
    pub gadget_id: Option<fn(&World, Entity) -> Option<GadgetId>>,
}

pub(super) fn server_lua_call(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    if let Some(call) = lua_call(world, ctx, action)? {
        level_bank::on_lua_call(world, &call);
        request(world, call);
    }
    Ok(())
}

/// The call `action` asks for.
///
/// None past three params or off any scene.
fn lua_call(
    world: &World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<Option<AbilityLuaCall>, ExecError> {
    let ActionParams::Lua(config) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    if config.param_num > 3 {
        debug!(
            "{}: lua call {} takes {} params, past 3",
            ctx.entity, config.func_name, config.param_num
        );
        return Ok(None);
    }

    let Some((scene, source_id)) = scene_and_id(world, ctx.entity) else {
        debug!(
            "{}: lua call {} off any scene",
            ctx.entity, config.func_name
        );
        return Ok(None);
    };

    let mut params = [0.0; 3];
    if config.param_num != 0 {
        let values = [&config.param1, &config.param2, &config.param3];
        params = values.map(|value| eval(world, ctx, &action.type_name, value));
    }

    let param_table = config
        .param_table
        .iter()
        .map(|(name, value)| (name.clone(), eval(world, ctx, &action.type_name, value)))
        .collect();

    let src = if config.is_target {
        ctx.target
    } else {
        ctx.entity
    };

    let ability = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability))
        .map(|instance| instance.config.hash);
    let source_group = ability.and_then(|ability| ability_source_group(world, src, ability));

    Ok(Some(AbilityLuaCall {
        call_type: config.lua_call_type,
        scene,
        src: lua_src(world, config.lua_call_type, src),
        source_id: EntityId::from_raw(source_id),
        target_id: scene_and_id(world, ctx.target).map(|(_, id)| EntityId::from_raw(id)),
        ability,
        source_group,
        function: config.func_name.clone(),
        params,
        param_num: config.param_num,
        param_table,
        call_param_list: config.call_param_list.clone(),
        uid: call_player(world, ctx, config.player_from),
    }))
}

/// In co-op the sender only holds the entity's authority, so the config may name another player.
fn call_player(world: &World, ctx: &ExecCtx, from: LuaCallPlayer) -> Option<Uid> {
    let named = match from {
        LuaCallPlayer::Sender => None,
        LuaCallPlayer::FromSource => original_player(world, ctx.entity),
        LuaCallPlayer::FromTarget => original_player(world, ctx.target),
    };

    named.or(ctx.sender)
}

/// `src`, or its owner under the `Owner` types (gadgets only, through world-combat's hook).
fn lua_src(world: &World, call_type: LuaCallType, src: Entity) -> Option<LuaCallSrc> {
    let src = match call_type {
        LuaCallType::OwnerGadget | LuaCallType::OwnerFromGroup => {
            let owner = world.get_resource::<KillHooks>()?.gadget_owner?;
            owner(world, src)?
        }
        _ => src,
    };
    let (_, entity_id) = scene_and_id(world, src)?;
    let hooks = world
        .get_resource::<LuaCallHooks>()
        .copied()
        .unwrap_or_default();

    Some(LuaCallSrc {
        entity_id: EntityId::from_raw(entity_id),
        config: hooks.group_member.and_then(|member| member(world, src)),
        gadget_id: hooks.gadget_id.and_then(|gadget_id| gadget_id(world, src)),
        owner_uid: original_player(world, src),
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, DynamicFloat, LuaCallParams, Site, key_hash};
    use open_shen_types::ConfigId;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::exec::mixins::hook_ctx;
    use crate::exec::testing::{Stage, TESTED, action, on_added};
    use crate::testing::OWNER;

    fn site(params: LuaCallParams) -> Site {
        action(
            ActionKind::ServerLuaCall,
            ActionParams::Lua(Box::new(params)),
        )
    }

    fn call(params: LuaCallParams) -> ConfigAction {
        let Site::Action(action) = site(params) else {
            unreachable!()
        };
        action
    }

    fn params(param_num: u32) -> LuaCallParams {
        LuaCallParams {
            func_name: "OnMoonField".to_owned(),
            lua_call_type: LuaCallType::FromGroup,
            call_param_list: vec![7],
            param_num,
            param1: DynamicFloat::Key(key_hash("Radius")),
            param2: DynamicFloat::Const(2.0),
            param3: DynamicFloat::Const(3.0),
            ..LuaCallParams::default()
        }
    }

    fn entity_id(stage: &Stage, entity: Entity) -> EntityId {
        EntityId::from_raw(stage.harness.entity_id(entity))
    }

    /// The avatar's ability aimed at the monster.
    fn ctx(stage: &mut Stage) -> ExecCtx<'static> {
        let (avatar, monster) = (stage.avatar, stage.monster);
        let id = stage.ability(avatar, Vec::new(), &[("Radius", 6.0)]);

        ExecCtx {
            target: monster,
            sender: Some(OWNER),
            ..hook_ctx(avatar, avatar, id, None)
        }
    }

    #[derive(Resource, Default)]
    struct Requested(Vec<AbilityLuaCall>);

    const RECORDER: Plugin = Plugin {
        name: "test-ability-lua-call",
        api: 1,
        build: |r| {
            r.on_intent(|world: &mut World, call: AbilityLuaCall| {
                world.resource_mut::<Requested>().0.push(call);
            });
        },
    };

    /// `OWNER` invokes `site` on `entity` aimed at `target`.
    ///
    /// The calls settle into a recorder.
    fn requested(
        stage: &mut Stage,
        entity: Entity,
        site: Site,
        target: Option<Entity>,
    ) -> Vec<AbilityLuaCall> {
        let id = stage.ability(entity, vec![(on_added(1), site)], &[("Radius", 6.0)]);
        let mut registrar = Registrar::new();
        registrar.add(RECORDER);
        let registry = registrar.finish().unwrap();
        stage.harness.world.init_resource::<Requested>();

        stage.invoke_unsettled(entity, id, on_added(1), target, AbilityData::default());
        let mut react = Schedule::new(ReactSchedule);
        let world = &mut stage.harness.world;
        settle(
            world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        world.remove_resource::<Requested>().unwrap().0
    }

    #[test]
    fn a_monster_server_lua_call_requests_the_call_with_the_sender_uid() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let scene = stage.harness.world.get::<InScene>(monster).unwrap().scene;

        let calls = requested(&mut stage, monster, site(params(2)), Some(avatar));

        let src = LuaCallSrc {
            entity_id: entity_id(&stage, monster),
            config: None,
            gadget_id: None,
            owner_uid: None,
        };

        let expected = AbilityLuaCall {
            call_type: LuaCallType::FromGroup,
            scene,
            src: Some(src),
            source_id: entity_id(&stage, monster),
            target_id: Some(entity_id(&stage, avatar)),
            ability: Some(TESTED),
            source_group: None,
            function: "OnMoonField".to_owned(),
            params: [6.0, 2.0, 3.0],
            param_num: 2,
            param_table: BTreeMap::new(),
            call_param_list: vec![7],
            uid: Some(OWNER),
        };

        assert_eq!(calls, [expected]);
    }

    #[test]
    fn a_server_lua_calls_named_params_are_evaluated() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let table = [
            ("posX".to_owned(), DynamicFloat::Key(key_hash("Radius"))),
            ("CreateType".to_owned(), DynamicFloat::Const(7.0)),
        ];
        let action = call(LuaCallParams { param_table: table.into(), ..params(0) });

        let asked = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        let expected = [("CreateType".to_owned(), 7.0), ("posX".to_owned(), 6.0)];
        assert_eq!(asked.param_table, BTreeMap::from(expected));
    }

    #[derive(Component)]
    struct TestMember(ConfigRef, GadgetId);

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_member(world: &World, entity: Entity) -> Option<ConfigRef> {
        world.get::<TestMember>(entity).map(|member| member.0)
    }

    fn test_gadget_id(world: &World, entity: Entity) -> Option<GadgetId> {
        world.get::<TestMember>(entity).map(|member| member.1)
    }

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    #[test]
    fn server_lua_call_resolves_a_group_src_through_the_installed_hooks() {
        let mut stage = Stage::new(&[]);
        let monster = stage.monster;
        let config = ConfigRef { group: GroupId(133_001), config: ConfigId(42) };

        let world = &mut stage.harness.world;
        world.insert_resource(LuaCallHooks {
            group_member: Some(test_member),
            gadget_id: Some(test_gadget_id),
        });

        world
            .entity_mut(monster)
            .insert(TestMember(config, GadgetId(70_210_101)));
        let ctx = ExecCtx { target: monster, ..ctx(&mut stage) };
        let action = call(LuaCallParams { is_target: true, ..params(1) });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        let src = LuaCallSrc {
            entity_id: entity_id(&stage, monster),
            config: Some(config),
            gadget_id: Some(GadgetId(70_210_101)),
            owner_uid: None,
        };

        assert_eq!(call.src, Some(src));
        assert_eq!(call.source_id, entity_id(&stage, stage.avatar));
    }

    #[test]
    fn server_lua_call_under_an_owner_type_resolves_the_gadget_owner() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let world = &mut stage.harness.world;
        world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });

        world.entity_mut(monster).insert(TestOwner(avatar));
        let ctx = ExecCtx { target: monster, ..ctx(&mut stage) };
        let action = call(LuaCallParams {
            is_target: true,
            lua_call_type: LuaCallType::OwnerGadget,
            ..params(1)
        });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        let src = LuaCallSrc {
            entity_id: entity_id(&stage, avatar),
            config: None,
            gadget_id: None,
            owner_uid: Some(OWNER),
        };

        assert_eq!(call.src, Some(src));
    }

    #[test]
    fn server_lua_call_from_an_avatar_names_its_player() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(0));

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.src.unwrap().owner_uid, Some(OWNER));
    }

    #[test]
    fn a_call_for_its_targets_player_names_them_whoever_sent_it() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let ctx = ExecCtx {
            entity: monster,
            target: avatar,
            sender: Some(Uid(2)),
            ..ctx(&mut stage)
        };
        let action = call(LuaCallParams {
            player_from: LuaCallPlayer::FromTarget,
            ..params(0)
        });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.uid, Some(OWNER));
    }

    #[test]
    fn a_call_for_an_unowned_source_keeps_its_sender() {
        let mut stage = Stage::new(&[]);
        let ctx = ExecCtx { entity: stage.monster, ..ctx(&mut stage) };
        let action = call(LuaCallParams {
            player_from: LuaCallPlayer::FromSource,
            ..params(0)
        });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.uid, Some(OWNER));
    }

    #[test]
    fn server_lua_call_without_a_param_num_passes_zeros() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(0));

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.params, [0.0; 3]);
        assert_eq!(call.param_num, 0);
    }

    #[test]
    fn server_lua_call_under_an_owner_type_without_an_owner_has_no_src() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(LuaCallParams {
            lua_call_type: LuaCallType::OwnerFromGroup,
            ..params(1)
        });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.src, None);
    }

    #[test]
    fn server_lua_call_with_more_than_three_params_requests_nothing() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(4));

        let call = lua_call(&stage.harness.world, &ctx, &action).unwrap();

        assert_eq!(call, None);
    }
}
