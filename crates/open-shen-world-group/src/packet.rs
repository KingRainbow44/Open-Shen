use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{ClientScriptEventNotify, ExecuteGroupTriggerReq};
use open_shen_types::EntityId;
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use tracing::debug;

use crate::consts::EventType;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::FromGroup;

/// Raises `CLIENT_EXECUTE` on the group of a member the sender can see; 7.2 has no response.
pub(crate) fn on_execute_group_trigger(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExecuteGroupTriggerReq,
) {
    let source = EntityId::from_raw(req.source_entity_id);
    let member = world
        .get::<ScenePresence>(ctx.player)
        .and_then(|presence| entity_by_id(world, presence.scene, source));
    let visible = member.is_some_and(|member| {
        world
            .get::<PlayerView>(ctx.player)
            .is_some_and(|view| view.visible.contains_key(&member))
    });
    let group = member
        .and_then(|member| world.get::<FromGroup>(member))
        .map(|from| from.group);
    let (Some(group), true) = (group, visible) else {
        debug!("{}: execute trigger on unseen entity {source:?}", ctx.uid);
        return;
    };
    let target = (req.target_entity_id != 0).then(|| EntityId::from_raw(req.target_entity_id));
    let evt = ScriptEvent {
        source_name: req.source_name,
        param1: req.param1.into(),
        param2: req.param2.into(),
        param3: req.param3.into(),
        source_eid: Some(source),
        target_eid: target,
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };
    raise(
        world,
        GroupEvent::new(EventType::ClientExecute, GroupTarget::Group(group), evt),
    );
}

/// Official `onClientScriptEventNotify`: any group member of the sender's scene, three event types.
pub(crate) fn on_client_script_event(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientScriptEventNotify,
) {
    let source = EntityId::from_raw(notify.source_entity_id);
    let from = world
        .get::<ScenePresence>(ctx.player)
        .and_then(|presence| entity_by_id(world, presence.scene, source))
        .and_then(|member| world.get::<FromGroup>(member).copied());
    let Some(from) = from else {
        debug!(
            "{}: client script event on non-group entity {source:?}",
            ctx.uid
        );
        return;
    };

    let kind = EventType::from_code(notify.event_type.into());
    let Some(kind @ (EventType::ClientExecute | EventType::AvatarNearPlatform)) = kind else {
        // Official needs a monster on a point array route for `PLATFORM_ARRIVAL`; none exist yet.
        debug!(
            "{}: client script event type {} dropped",
            ctx.uid, notify.event_type
        );
        return;
    };

    let param = |index: usize| notify.param_list.get(index).copied().map_or(0, i64::from);
    let mut evt = ScriptEvent {
        source_name: from.config_id.0.to_string(),
        param1: param(0),
        param2: param(1),
        param3: param(2),
        source_eid: Some(source),
        target_eid: Some(EntityId::from_raw(notify.target_entity_id)),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };
    if kind == EventType::AvatarNearPlatform {
        evt.param1 = from.config_id.0.into();
    }

    raise(
        world,
        GroupEvent::new(kind, GroupTarget::Group(from.group), evt),
    );
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::group::MemberKind;
    use crate::testing::{Harness, OWNER, Setup};

    const AT: Vec3 = Vec3::new(500.0, 0.0, 500.0);

    const GROUP: &str = r#"
gadgets = { { config_id = 3, gadget_id = 7, pos = { x = 500, y = 0, z = 500 }, level = 1 } }
triggers = {
    { config_id = 11, name = "near", event = EventType.EVENT_AVATAR_NEAR_PLATFORM, source = "", action = "action_near", trigger_count = 0 },
    { config_id = 12, name = "client", event = EventType.EVENT_CLIENT_EXECUTE, source = "", action = "action_client", trigger_count = 0 },
    { config_id = 13, name = "arrival", event = EventType.EVENT_PLATFORM_ARRIVAL, source = "", action = "action_arrival", trigger_count = 0 },
    { config_id = 14, name = "create", event = EventType.EVENT_GADGET_CREATE, source = "", action = "action_create", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { gadgets = { 3 }, triggers = { "near", "client", "arrival", "create" }, rand_weight = 100 } }
function action_near(context, evt) Record(context, "near " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.source_name .. " " .. evt.uid) end
function action_client(context, evt) Record(context, "client " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.target_eid) end
function action_arrival(context, evt) Record(context, "arrival " .. evt.param1) end
function action_create(context, evt) Record(context, "create " .. evt.param1) end
"#;

    fn harness() -> (Harness, EntityId) {
        let setup = Setup {
            groups: &[(7, AT, GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.load(scene, 7);
        let gadget = harness.member(group, MemberKind::Gadget, 3).unwrap();
        let id = harness.world.get::<InScene>(gadget).unwrap().id;
        harness.log();
        (harness, id)
    }

    fn send(harness: &mut Harness, event_type: EventType, source: EntityId, params: &[i32]) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let notify = ClientScriptEventNotify {
            event_type: event_type.code(),
            source_entity_id: source.raw(),
            target_entity_id: 77,
            param_list: params.to_vec(),
            ..ClientScriptEventNotify::default()
        };
        on_client_script_event(&mut harness.world, &ctx, notify);
        harness.settle();
    }

    #[test]
    fn avatar_near_platform_takes_the_sources_config_id_as_param1() {
        let (mut harness, gadget) = harness();
        send(
            &mut harness,
            EventType::AvatarNearPlatform,
            gadget,
            &[9, 8, 7, 6],
        );
        assert_eq!(harness.log(), [format!("7 near 3 8 7 3 {}", OWNER.0)]);
    }

    #[test]
    fn client_execute_takes_the_first_three_params_and_the_target() {
        let (mut harness, gadget) = harness();
        send(&mut harness, EventType::ClientExecute, gadget, &[9, 8]);
        assert_eq!(harness.log(), ["7 client 9 8 0 77"]);
    }

    #[test]
    fn platform_arrival_is_dropped_while_no_monster_follows_a_route() {
        let (mut harness, gadget) = harness();
        send(&mut harness, EventType::PlatformArrival, gadget, &[1]);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn another_event_type_or_an_unknown_source_is_dropped() {
        let (mut harness, gadget) = harness();
        send(&mut harness, EventType::GadgetCreate, gadget, &[1]);
        let stranger = EntityId::from_raw(gadget.raw() + 1000);
        send(&mut harness, EventType::AvatarNearPlatform, stranger, &[1]);
        assert!(harness.log().is_empty());
    }
}
