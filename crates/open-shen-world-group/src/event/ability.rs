//! Runs the group Lua an ability's `ServerLuaTriggerEvent` names.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_resources::{ActionKind, ActionParams, ConfigAction, LuaCallParams, LuaCallType};
use open_shen_types::{EntityId, GroupId};
use open_shen_world_ability::exec::eval;
use open_shen_world_ability::exec::lua::LuaCallHooks;
use open_shen_world_ability::{Abilities, ExecCtx, ExecError, Executors, ability_source_group};
use open_shen_world_combat::KillHooks;
use open_shen_world_scene::ids::InScene;
use tracing::{debug, warn};

use crate::api::find_or_load_group;
use crate::challenge::groups_seen_by;
use crate::consts::EventType;
use crate::event::{GroupEvent, GroupTarget, raise_now};
use crate::group::{FromGroup, Group, GroupLife};

/// A scene's gallery control groups, for a call from an entity of the named group.
type GalleryGroups = fn(&World, Entity, Option<GroupId>) -> BTreeSet<GroupId>;

/// The current-play group sets world-play holds.
///
/// Script-world-play installs both.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct CurPlayGroups {
    pub gallery_control: Option<GalleryGroups>,
    pub scene_play: Option<fn(&World, Entity) -> BTreeSet<GroupId>>,
}

/// The groups the three current-play call types name, none otherwise.
///
/// `src` is the group of the entity the call comes from.
pub fn cur_play_groups(
    world: &mut World,
    scene: Entity,
    call_type: LuaCallType,
    src: Option<GroupId>,
) -> Vec<(GroupId, Entity)> {
    let hooks = world
        .get_resource::<CurPlayGroups>()
        .copied()
        .unwrap_or_default();
    let ids = match call_type {
        LuaCallType::CurChallengeGroup => {
            let owner = world.resource::<WorldOwner>().uid;
            return groups_seen_by(world, scene, owner);
        }
        LuaCallType::CurGalleryControlGroup => hooks
            .gallery_control
            .map(|groups| groups(world, scene, src)),
        LuaCallType::CurScenePlay => hooks.scene_play.map(|groups| groups(world, scene)),
        _ => None,
    };

    ids.unwrap_or_default()
        .into_iter()
        .filter_map(|group_id| Some((group_id, find_or_load_group(world, scene, group_id)?)))
        .collect()
}

/// Every group loaded in the scene, by id: any of them may be in a level bank's zone.
pub fn level_bank_groups(world: &World, scene: Entity) -> Vec<(GroupId, Entity)> {
    let Some(mut groups) = world.try_query::<(Entity, &Group)>() else {
        return Vec::new();
    };

    let mut loaded: Vec<_> = groups
        .iter(world)
        .filter(|(_, held)| held.key.scene == scene && held.life == GroupLife::Active)
        .map(|(group, held)| (held.key.group, group))
        .collect();
    loaded.sort_unstable();

    loaded
}

/// Whether the script waits for a Lua notify named `source`.
fn awaits_notify(world: &World, group: Entity, source: &str) -> bool {
    let event = i64::from(EventType::LuaNotify.code());

    world.get::<Group>(group).is_some_and(|held| {
        held.script
            .triggers
            .iter()
            .any(|trigger| trigger.event == event && trigger.source == source)
    })
}

/// Needs world-ability's `Executors`, which this crate's build adds the plugin for first.
pub(crate) fn install(world: &mut World) {
    let mut executors = world.resource_mut::<Executors>();
    let kind = ActionKind::ServerLuaTriggerEvent;
    if let Err(error) = executors.action(kind, server_lua_trigger_event) {
        warn!("ability Lua trigger events reach no group: {error}");
    }
}

/// Raises `EVENT_LUA_NOTIFY` on each group the call type names, run now.
fn server_lua_trigger_event(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Lua(config) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let groups = target_groups(world, config, ctx);
    if groups.is_empty() {
        debug!(
            "{}: lua trigger event {} ({:?}) finds no group",
            ctx.entity, config.source_name, config.lua_call_type
        );
        return Ok(());
    }

    let mut params = [0; 3];
    if config.param_num != 0 {
        let values = [&config.param1, &config.param2, &config.param3];
        params = values.map(|value| i64::from(eval(world, ctx, &action.type_name, value) as i32));
    }

    let evt = ScriptEvent {
        param1: params[0],
        param2: params[1],
        param3: params[2],
        source_eid: entity_id(world, ctx.entity),
        target_eid: entity_id(world, ctx.target),
        uid: ctx.sender,
        source_name: config.source_name.clone(),
        ..ScriptEvent::default()
    };

    for group in groups {
        let notify = GroupEvent::new(EventType::LuaNotify, GroupTarget::Group(group), evt.clone());
        raise_now(world, notify);
    }

    Ok(())
}

/// The groups the call type names.
///
/// `CurRogueBossGroup` and the types the client's data hides name none.
fn target_groups(world: &mut World, config: &LuaCallParams, ctx: &ExecCtx) -> Vec<Entity> {
    let src = if config.is_target {
        ctx.target
    } else {
        ctx.entity
    };

    let owned = || {
        let owner = world.get_resource::<KillHooks>()?.gadget_owner?;
        owner(world, src)
    };

    let src = match config.lua_call_type {
        LuaCallType::OwnerGadget | LuaCallType::OwnerFromGroup => owned(),
        _ => Some(src),
    };

    match config.lua_call_type {
        LuaCallType::Gadget | LuaCallType::OwnerGadget => src
            .filter(|src| has_controller(world, *src))
            .and_then(|src| group_of(world, src))
            .into_iter()
            .collect(),
        LuaCallType::FromGroup | LuaCallType::OwnerFromGroup => src
            .and_then(|src| group_of(world, src))
            .into_iter()
            .collect(),
        LuaCallType::SpecificGroup => specific_groups(world, ctx.entity, &config.call_param_list),
        LuaCallType::AbilityGroupSourceGroup => {
            let ability = world
                .get::<Abilities>(ctx.caster)
                .and_then(|abilities| abilities.get(ctx.ability))
                .map(|instance| instance.config.hash);
            let source = src
                .zip(ability)
                .and_then(|(src, ability)| ability_source_group(world, src, ability))
                .map(|group| group.0);

            specific_groups(world, ctx.entity, source.as_slice())
        }
        LuaCallType::CurGalleryControlGroup
        | LuaCallType::CurChallengeGroup
        | LuaCallType::CurScenePlay => {
            let Some(scene) = world
                .get::<InScene>(ctx.entity)
                .map(|in_scene| in_scene.scene)
            else {
                return Vec::new();
            };
            let src = src
                .and_then(|src| world.get::<FromGroup>(src))
                .map(|from| from.group_id);
            let groups = cur_play_groups(world, scene, config.lua_call_type, src);

            groups.into_iter().map(|(_, group)| group).collect()
        }
        LuaCallType::LevelBankZoneContainsGroup => {
            let scene = world.get::<InScene>(ctx.entity).map(|at| at.scene);
            let groups = scene.map_or_else(Vec::new, |scene| level_bank_groups(world, scene));

            groups
                .into_iter()
                .map(|(_, group)| group)
                .filter(|group| awaits_notify(world, *group, &config.source_name))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether the gadget's `GadgetController` row names a controller.
fn has_controller(world: &World, src: Entity) -> bool {
    let Some(gadget_id) = world
        .get_resource::<LuaCallHooks>()
        .and_then(|hooks| hooks.gadget_id)
        .and_then(|gadget_id| gadget_id(world, src))
    else {
        return false;
    };
    let data = &world.resource::<GameData>().0;

    data.gadget()
        .controllers
        .get(gadget_id)
        .is_some_and(|row| row.controller().is_some())
}

/// The member's group.
///
/// None once the group is gone.
fn group_of(world: &World, member: Entity) -> Option<Entity> {
    let group = world.get::<FromGroup>(member)?.group;
    world.get::<Group>(group).map(|_| group)
}

/// Finds each id's group in the ability entity's scene, which may load the group.
fn specific_groups(world: &mut World, entity: Entity, ids: &[u32]) -> Vec<Entity> {
    let Some(scene) = world.get::<InScene>(entity).map(|in_scene| in_scene.scene) else {
        return Vec::new();
    };

    ids.iter()
        .filter_map(|id| find_or_load_group(world, scene, GroupId(*id)))
        .collect()
}

fn entity_id(world: &World, entity: Entity) -> Option<EntityId> {
    world.get::<InScene>(entity).map(|in_scene| in_scene.id)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionTarget, ConfigTypeName, DynamicFloat};
    use open_shen_types::{AbilityHash, AvatarId, Vec3};
    use open_shen_world_ability::{
        GroupTarget as AbilityTarget, InstancedAbilityId, attach_ability_groups,
        detach_ability_groups, with_group_source,
    };

    use super::*;
    use crate::challenge::{ChallengeId, ChallengeIndex, begin};
    use crate::group::MemberKind;
    use crate::testing::{Harness, OWNER, SOURCE_GROUP, SOURCE_GROUP_ABILITY, Setup};

    const NOTIFIED: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 } },
}
triggers = {
    { config_id = 11, name = "boom", event = EventType.EVENT_LUA_NOTIFY, source = "Boom",
      condition = "", action = "action_boom" },
}
init_config = { suite = 1 }
suites = { { monsters = { 1, 2 }, triggers = { "boom" }, rand_weight = 100 } }
function action_boom(context, evt)
    Record(context, "boom " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3
        .. " " .. evt.source_eid .. " " .. evt.target_eid .. " " .. context.uid)
    return 0
end
"#;

    const OTHER: &str = r#"
triggers = {
    { config_id = 21, name = "boom", event = EventType.EVENT_LUA_NOTIFY, source = "Boom",
      condition = "", action = "action_other" },
}
init_config = { suite = 1 }
suites = { { triggers = { "boom" }, rand_weight = 100 } }
function action_other(context, evt)
    Record(context, "other " .. evt.param1)
    return 0
end
"#;

    const NEAR: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    /// Group 7's two monsters.
    ///
    /// Group 8 (no members) loaded beside it.
    fn stage() -> (Harness, Entity, Entity) {
        let setup = Setup {
            groups: &[(7, NEAR, NOTIFIED), (8, NEAR, OTHER)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, NEAR);
        harness.tick();
        let group = harness.group(scene, 7).unwrap();
        let one = harness.member(group, MemberKind::Monster, 1).unwrap();
        let two = harness.member(group, MemberKind::Monster, 2).unwrap();
        harness.log();

        (harness, one, two)
    }

    fn action(params: LuaCallParams) -> ConfigAction {
        ConfigAction {
            kind: ActionKind::ServerLuaTriggerEvent,
            type_name: ConfigTypeName("ServerLuaTriggerEvent".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::Lua(Box::new(params)),
        }
    }

    fn params(call_type: LuaCallType, param_num: u32) -> LuaCallParams {
        LuaCallParams {
            source_name: "Boom".to_owned(),
            lua_call_type: call_type,
            param_num,
            param1: DynamicFloat::Const(4.9),
            param2: DynamicFloat::Const(-2.0),
            param3: DynamicFloat::Const(1.0),
            ..LuaCallParams::default()
        }
    }

    /// `OWNER`'s invoke on `entity` aimed at `target`.
    fn run(harness: &mut Harness, entity: Entity, target: Entity, params: LuaCallParams) {
        run_ability(harness, entity, target, InstancedAbilityId(0), params);
    }

    fn run_ability(
        harness: &mut Harness,
        entity: Entity,
        target: Entity,
        ability: InstancedAbilityId,
        params: LuaCallParams,
    ) {
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity,
            caster: entity,
            target,
            ability,
            modifier: None,
            payload: &payload,
            sender: Some(OWNER),
        };
        server_lua_trigger_event(&mut harness.world, &ctx, &action(params)).unwrap();
        harness.settle();
    }

    fn id(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    #[test]
    fn the_group_plugin_alone_installs_the_trigger_event_executor() {
        let mut harness = Harness::new(Setup::default());
        let mut executors = harness.world.resource_mut::<Executors>();
        let again = executors.action(ActionKind::ServerLuaTriggerEvent, server_lua_trigger_event);
        assert!(matches!(again, Err(ExecError::Duplicate(_))));
    }

    #[test]
    fn a_from_group_trigger_event_notifies_the_source_group_with_truncated_params() {
        let (mut harness, one, two) = stage();
        run(&mut harness, one, two, params(LuaCallType::FromGroup, 3));
        let (one, two) = (id(&harness, one), id(&harness, two));
        assert_eq!(harness.log(), [format!("7 boom 4 -2 1 {one} {two} 1")]);
    }

    #[test]
    fn a_trigger_event_without_a_param_num_passes_zeros() {
        let (mut harness, one, two) = stage();
        run(&mut harness, one, two, params(LuaCallType::FromGroup, 0));
        let (one, two) = (id(&harness, one), id(&harness, two));
        assert_eq!(harness.log(), [format!("7 boom 0 0 0 {one} {two} 1")]);
    }

    #[test]
    fn a_specific_group_trigger_event_notifies_each_listed_group() {
        let (mut harness, one, two) = stage();
        let listed = LuaCallParams {
            call_param_list: vec![8, 7, 99],
            ..params(LuaCallType::SpecificGroup, 1)
        };

        run(&mut harness, one, two, listed);

        let log = harness.log();
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log.contains(&"8 other 4".to_owned()), "{log:?}");
    }

    #[test]
    fn a_level_bank_trigger_event_notifies_the_loaded_groups_that_wait_for_it() {
        let (mut harness, one, two) = stage();
        let bank = LuaCallParams {
            call_param_list: vec![10013],
            ..params(LuaCallType::LevelBankZoneContainsGroup, 1)
        };

        run(&mut harness, one, two, bank.clone());
        let log = harness.log();
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(log.contains(&"8 other 4".to_owned()), "{log:?}");

        run(
            &mut harness,
            one,
            two,
            LuaCallParams { source_name: "Bang".to_owned(), ..bank },
        );
        assert!(harness.log().is_empty());
    }

    /// `SOURCE_GROUP` attached to `OWNER`'s avatar, marked with `source` when one is given.
    fn source_ability(
        harness: &mut Harness,
        avatar: Entity,
        source: Option<GroupId>,
    ) -> InstancedAbilityId {
        let player = harness.player(OWNER);
        let world = &mut harness.world;
        detach_ability_groups(world, player, AbilityTarget::Avatars, [SOURCE_GROUP]);
        let attach = |world: &mut World| {
            attach_ability_groups(world, player, AbilityTarget::Avatars, [SOURCE_GROUP])
        };

        match source {
            Some(source) => with_group_source(world, player, source, attach),
            None => attach(world),
        };

        let abilities = world.get::<Abilities>(avatar).unwrap();

        abilities
            .find_by_hash(AbilityHash::of(SOURCE_GROUP_ABILITY))
            .unwrap()
    }

    #[test]
    fn an_ability_group_source_trigger_event_notifies_the_group_its_ability_is_tied_to() {
        let (mut harness, one, _) = stage();
        let scene = harness.world.get::<InScene>(one).unwrap().scene;
        let avatar = harness.avatar(OWNER, scene, NEAR);
        let held = Avatar { avatar_id: AvatarId(1) };
        harness
            .world
            .entity_mut(avatar)
            .insert((held, Abilities::default()));
        let sourced = params(LuaCallType::AbilityGroupSourceGroup, 1);

        let tied = source_ability(&mut harness, avatar, Some(GroupId(8)));
        run_ability(&mut harness, avatar, one, tied, sourced.clone());
        assert_eq!(harness.log(), ["8 other 4"]);

        let untied = source_ability(&mut harness, avatar, None);
        run_ability(&mut harness, avatar, one, untied, sourced);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_gadget_trigger_event_on_a_member_without_a_controller_notifies_nothing() {
        let (mut harness, one, two) = stage();
        run(&mut harness, one, two, params(LuaCallType::Gadget, 0));

        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_call_type_whose_feature_is_not_built_notifies_nothing() {
        let (mut harness, one, two) = stage();
        run(
            &mut harness,
            one,
            two,
            params(LuaCallType::CurRogueBossGroup, 0),
        );

        assert!(harness.log().is_empty());
    }

    #[test]
    fn the_gallery_and_scene_play_trigger_events_notify_the_installed_groups() {
        let (mut harness, one, two) = stage();
        harness.world.insert_resource(CurPlayGroups {
            gallery_control: Some(|_, _, _| [GroupId(8)].into()),
            scene_play: Some(|_, _| [GroupId(7), GroupId(99)].into()),
        });

        run(
            &mut harness,
            one,
            two,
            params(LuaCallType::CurGalleryControlGroup, 1),
        );
        assert_eq!(harness.log(), ["8 other 4"]);

        run(&mut harness, one, two, params(LuaCallType::CurScenePlay, 1));
        let (one, two) = (id(&harness, one), id(&harness, two));
        assert_eq!(harness.log(), [format!("7 boom 4 -2 1 {one} {two} 1")]);
    }

    #[test]
    fn a_cur_challenge_group_trigger_event_notifies_the_groups_the_owner_watches() {
        let (mut harness, one, two) = stage();
        let scene = harness.world.get::<InScene>(one).unwrap().scene;
        harness.avatar(OWNER, scene, NEAR);
        harness.tick();
        let challenge = params(LuaCallType::CurChallengeGroup, 0);
        run(&mut harness, one, two, challenge.clone());
        assert!(harness.log().is_empty());

        let group = harness.world.get::<FromGroup>(one).unwrap().group;
        let challenge_params = vec![7, 2, 0, 0];
        begin(
            &mut harness.world,
            group,
            ChallengeIndex(1),
            ChallengeId(2),
            challenge_params,
        )
        .unwrap();
        harness.settle();
        harness.log();
        run(&mut harness, one, two, challenge);

        let (one, two) = (id(&harness, one), id(&harness, two));
        assert_eq!(harness.log(), [format!("7 boom 0 0 0 {one} {two} 1")]);
    }

    #[test]
    fn a_trigger_event_aimed_by_is_target_takes_the_target_group() {
        let (mut harness, one, _) = stage();
        let scene = harness.world.get::<InScene>(one).unwrap().scene;
        let avatar = harness.avatar(OWNER, scene, NEAR);
        let aimed = LuaCallParams {
            is_target: true,
            ..params(LuaCallType::FromGroup, 0)
        };

        run(&mut harness, avatar, one, aimed);

        let (avatar, one) = (id(&harness, avatar), id(&harness, one));
        assert_eq!(harness.log(), [format!("7 boom 0 0 0 {avatar} {one} 1")]);
    }
}
