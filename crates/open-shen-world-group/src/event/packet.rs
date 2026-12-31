use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    ClientGroupEventNotify, ClientGroupEventResultNotify, ClientScriptEventNotify,
    DeathZoneObserveNotify, ExecuteGroupTriggerReq, ExecuteGroupTriggerRsp, Retcode,
};
use open_shen_types::{EntityId, GroupId};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use tracing::debug;

use crate::consts::EventType;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::{FromGroup, GroupIndex, GroupKey};
use crate::spawn::MemberBuilders;

/// A member's trigger request goes through once per this many seconds.
const EXECUTE_TRIGGER_GAP_SECS: u64 = 5;

/// Runtime only: when the entity last ran a trigger.
#[derive(Component, Clone, Copy, Debug)]
struct LastExecuteTrigger {
    unix_secs: u64,
}

/// Answers every request with its retcode.
pub(crate) fn on_execute_group_trigger(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExecuteGroupTriggerReq,
) -> ExecuteGroupTriggerRsp {
    let retcode = execute_group_trigger(world, ctx, req);
    ExecuteGroupTriggerRsp {
        retcode: retcode.0,
        ..ExecuteGroupTriggerRsp::default()
    }
}

/// Raises `CLIENT_EXECUTE` on the group of a member of the sender's scene.
fn execute_group_trigger(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExecuteGroupTriggerReq,
) -> Retcode {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return Retcode::FAIL;
    };

    let source = EntityId::from_raw(req.source_entity_id);
    let Some(member) = entity_by_id(world, presence.scene, source) else {
        debug!("{}: execute trigger on unknown entity {source:?}", ctx.uid);
        return Retcode::ENTITY_NOT_EXIST;
    };

    let Some(group) = world.get::<FromGroup>(member).map(|from| from.group) else {
        return Retcode::GROUP_NOT_EXIST;
    };

    let now = world.resource::<WallClock>().now().0 / 1000;
    let last = world
        .get::<LastExecuteTrigger>(member)
        .map(|last| last.unix_secs);
    if last.is_some_and(|last| now >= last && now - last <= EXECUTE_TRIGGER_GAP_SECS) {
        return Retcode::FREQUENT;
    }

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
    world
        .entity_mut(member)
        .insert(LastExecuteTrigger { unix_secs: now });

    Retcode::SUCC
}

/// Handles a client script event on any group member of the sender's scene, for three event types.
pub(crate) fn on_client_script_event(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientScriptEventNotify,
) {
    let source = EntityId::from_raw(notify.source_entity_id);
    let member = world
        .get::<ScenePresence>(ctx.player)
        .and_then(|presence| entity_by_id(world, presence.scene, source));
    let from = member.and_then(|member| Some((member, *world.get::<FromGroup>(member)?)));
    let Some((member, from)) = from else {
        debug!(
            "{}: client script event on non-group entity {source:?}",
            ctx.uid
        );
        return;
    };

    let kind = EventType::from_code(notify.event_type.into());
    let Some(
        kind @ (EventType::ClientExecute
        | EventType::AvatarNearPlatform
        | EventType::PlatformArrival),
    ) = kind
    else {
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

    if kind == EventType::PlatformArrival {
        let Some((point_array_id, point_id)) = arrival_point(world, member, evt.param1) else {
            debug!("{}: platform arrival off a route reach point", ctx.uid);
            return;
        };

        evt.param1 = from.config_id.0.into();
        evt.param2 = point_array_id.into();
        evt.param3 = point_id.into();
    }

    raise(
        world,
        GroupEvent::new(kind, GroupTarget::Group(from.group), evt),
    );
}

/// A dialogue step, a page or a client puzzle tells a group's script what the player did.
///
/// A client story that sent a token stands still until we answer with it.
pub(crate) fn on_client_group_event(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientGroupEventNotify,
) {
    let token = notify.token;
    let retcode = raise_client_event(world, ctx, notify);
    if token == 0 {
        return;
    }

    let result = ClientGroupEventResultNotify {
        retcode: retcode.0,
        token,
        ..ClientGroupEventResultNotify::default()
    };
    send(world, Recipient::Player(ctx.uid), result);
}

/// Unlike a member's request it names the group itself, which has to be loaded.
fn raise_client_event(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientGroupEventNotify,
) -> Retcode {
    let kind = EventType::from_code(notify.event_type.into());
    let Some(
        kind @ (EventType::ClientAction
        | EventType::ClientNotify
        | EventType::GroupNotify
        | EventType::BrokenIceTile),
    ) = kind
    else {
        debug!(
            "{}: group event type {} dropped",
            ctx.uid, notify.event_type
        );
        return Retcode::FAIL;
    };

    let group = GroupId(notify.group_id);
    let loaded = world
        .get::<ScenePresence>(ctx.player)
        .map(|presence| GroupKey { scene: presence.scene, group })
        .and_then(|key| world.resource::<GroupIndex>().get(key));
    let Some(loaded) = loaded else {
        debug!(
            "{}: {} for group {group}, which is not loaded",
            ctx.uid,
            kind.lua_name()
        );
        return Retcode::GROUP_NOT_EXIST;
    };

    let entity = |id: u32| (id != 0).then(|| EntityId::from_raw(id));
    let evt = ScriptEvent {
        source_name: notify.source_name,
        param1: notify.param1.into(),
        param2: notify.param2.into(),
        param3: notify.param3.into(),
        param4: notify.param4.into(),
        source_eid: entity(notify.source_entity_id),
        target_eid: entity(notify.target_entity_id),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };

    raise(
        world,
        GroupEvent::new(kind, GroupTarget::Group(loaded), evt),
    );
    Retcode::SUCC
}

/// A lens looked at a smoke or an Aranara of its own group, which that group's script counts.
pub(crate) fn on_death_zone_observe(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: DeathZoneObserveNotify,
) {
    let source = EntityId::from_raw(notify.source_entity_id);
    let target = EntityId::from_raw(notify.target_entity_id);
    let member = |id: EntityId| {
        let presence = world.get::<ScenePresence>(ctx.player)?;
        let entity = entity_by_id(world, presence.scene, id)?;

        world.get::<FromGroup>(entity).copied()
    };
    let (Some(lens), Some(seen)) = (member(source), member(target)) else {
        debug!(
            "{}: {source:?} observed {target:?}, not both group members",
            ctx.uid
        );
        return;
    };

    if lens.group != seen.group {
        debug!(
            "{}: a lens of group {} observed a member of {}",
            ctx.uid, lens.group_id, seen.group_id
        );
        return;
    }

    let evt = ScriptEvent {
        param1: lens.config_id.0.into(),
        param2: seen.config_id.0.into(),
        param3: lens.group_id.0.into(),
        source_eid: Some(source),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };

    raise(
        world,
        GroupEvent::new(
            EventType::DeathZoneObserve,
            GroupTarget::Group(lens.group),
            evt,
        ),
    );
}

/// The monster's route is held by world-gadget above this crate.
fn arrival_point(world: &World, member: Entity, index: i64) -> Option<(u32, u32)> {
    let builders = *world.get_resource::<MemberBuilders>()?;
    (builders.arrival_point)(world, member, index)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_types::Vec3;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::group::MemberKind;
    use crate::testing::{Harness, OWNER, Setup};

    const AT: Vec3 = Vec3::new(500.0, 0.0, 500.0);

    const GROUP: &str = r#"
gadgets = {
    { config_id = 3, gadget_id = 7, pos = { x = 500, y = 0, z = 500 }, level = 1 },
    { config_id = 4, gadget_id = 7, pos = { x = 505, y = 0, z = 500 }, level = 1 },
}
triggers = {
    { config_id = 16, name = "observe", event = EventType.EVENT_DEATH_ZONE_OBSERVE, source = "", action = "action_observe", trigger_count = 0 },
    { config_id = 11, name = "near", event = EventType.EVENT_AVATAR_NEAR_PLATFORM, source = "", action = "action_near", trigger_count = 0 },
    { config_id = 12, name = "client", event = EventType.EVENT_CLIENT_EXECUTE, source = "", action = "action_client", trigger_count = 0 },
    { config_id = 13, name = "arrival", event = EventType.EVENT_PLATFORM_ARRIVAL, source = "", action = "action_arrival", trigger_count = 0 },
    { config_id = 15, name = "notify", event = EventType.EVENT_GROUP_NOTIFY, source = "", action = "action_notify", trigger_count = 0 },
    { config_id = 14, name = "create", event = EventType.EVENT_GADGET_CREATE, source = "", action = "action_create", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { gadgets = { 3, 4 }, triggers = { "near", "client", "arrival", "notify", "create", "observe" }, rand_weight = 100 } }
function action_near(context, evt) Record(context, "near " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.source_name .. " " .. evt.uid) end
function action_client(context, evt) Record(context, "client " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.target_eid) end
function action_arrival(context, evt) Record(context, "arrival " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3) end
function action_notify(context, evt) Record(context, "notify " .. evt.param1 .. " " .. evt.source_name .. " " .. evt.uid) end
function action_observe(context, evt) Record(context, "observe " .. evt.param1 .. " " .. evt.param2 .. " " .. evt.param3 .. " " .. evt.uid) end
function action_create(context, evt) Record(context, "create " .. evt.param1) end
"#;

    fn harness() -> (Harness, EntityId) {
        let setup = Setup {
            groups: &[(7, AT, GROUP), (8, AT, GROUP)],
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

    fn execute(harness: &mut Harness, source: EntityId) -> Retcode {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = ExecuteGroupTriggerReq {
            source_name: "lever".to_owned(),
            source_entity_id: source.raw(),
            target_entity_id: 77,
            param1: 4,
            param2: 5,
            param3: 6,
            ..ExecuteGroupTriggerReq::default()
        };
        let rsp = on_execute_group_trigger(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    #[test]
    fn an_execute_group_trigger_req_on_a_member_the_sender_never_saw_answers_succ() {
        let (mut harness, gadget) = harness();
        assert_eq!(execute(&mut harness, gadget), Retcode::SUCC);
        assert_eq!(harness.log(), ["7 client 4 5 6 77"]);
    }

    #[test]
    fn a_members_second_request_within_five_seconds_is_frequent() {
        let (mut harness, gadget) = harness();
        execute(&mut harness, gadget);
        harness.log();

        harness.advance(Duration::from_secs(5));
        let early = execute(&mut harness, gadget);
        harness.advance(Duration::from_secs(1));
        let late = execute(&mut harness, gadget);

        assert_eq!([early, late], [Retcode::FREQUENT, Retcode::SUCC]);
        assert_eq!(harness.log(), ["7 client 4 5 6 77"]);
    }

    #[test]
    fn a_request_for_an_unknown_entity_is_entity_not_exist() {
        let (mut harness, gadget) = harness();
        let stranger = EntityId::from_raw(gadget.raw() + 1000);
        assert_eq!(execute(&mut harness, stranger), Retcode::ENTITY_NOT_EXIST);
        assert!(harness.log().is_empty());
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
    fn platform_arrival_takes_the_route_point_the_member_builders_name() {
        let (mut harness, gadget) = harness();
        send(&mut harness, EventType::PlatformArrival, gadget, &[2, 8, 7]);
        assert_eq!(harness.log(), ["7 arrival 3 40 41"]);
    }

    #[test]
    fn platform_arrival_off_a_reach_event_point_is_dropped() {
        let (mut harness, gadget) = harness();
        send(&mut harness, EventType::PlatformArrival, gadget, &[1]);
        assert!(harness.log().is_empty());
    }

    fn notify_group(harness: &mut Harness, group_id: u32, event_type: u32) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let notify = ClientGroupEventNotify {
            source_name: "7033110".to_owned(),
            event_type,
            group_id,
            param1: 101,
            ..ClientGroupEventNotify::default()
        };
        on_client_group_event(&mut harness.world, &ctx, notify);
        harness.settle();
    }

    #[test]
    fn a_dialogue_step_reaches_the_script_of_the_group_it_names() {
        let (mut harness, _) = harness();
        notify_group(&mut harness, 7, EventType::GroupNotify.code());
        assert_eq!(harness.log(), [format!("7 notify 101 7033110 {}", OWNER.0)]);
    }

    #[test]
    fn a_group_event_of_a_server_side_type_or_an_unloaded_group_is_dropped() {
        let (mut harness, _) = harness();
        notify_group(&mut harness, 7, EventType::GadgetCreate.code());
        notify_group(&mut harness, 8, EventType::GroupNotify.code());
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_story_that_waits_for_its_group_event_gets_its_token_back() {
        let (mut harness, _) = harness();
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        for (group_id, token) in [(7, 15), (8, 16), (7, 0)] {
            let notify = ClientGroupEventNotify {
                event_type: EventType::ClientAction.code(),
                group_id,
                token,
                ..ClientGroupEventNotify::default()
            };
            on_client_group_event(&mut harness.world, &ctx, notify);
        }
        harness.settle();

        let results = harness.sent::<ClientGroupEventResultNotify>();
        let results: Vec<_> = results
            .into_iter()
            .map(|(_, result)| (result.token, result.retcode))
            .collect();
        let missing = Retcode::GROUP_NOT_EXIST.0;
        assert_eq!(results, [(15, Retcode::SUCC.0), (16, missing)]);
    }

    fn observe(harness: &mut Harness, lens: EntityId, seen: EntityId) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let notify = DeathZoneObserveNotify {
            source_entity_id: lens.raw(),
            target_entity_id: seen.raw(),
            ..DeathZoneObserveNotify::default()
        };
        on_death_zone_observe(&mut harness.world, &ctx, notify);
        harness.settle();
    }

    fn gadget_of(harness: &mut Harness, group: u32, config_id: u32) -> EntityId {
        let scene = harness.big_world();
        let group = harness.load(scene, group);
        let gadget = harness.member(group, MemberKind::Gadget, config_id);

        harness.world.get::<InScene>(gadget.unwrap()).unwrap().id
    }

    #[test]
    fn a_lens_tells_its_script_which_member_it_saw() {
        let (mut harness, lens) = harness();
        let seen = gadget_of(&mut harness, 7, 4);
        harness.log();

        observe(&mut harness, lens, seen);

        assert_eq!(harness.log(), [format!("7 observe 3 4 7 {}", OWNER.0)]);
    }

    #[test]
    fn a_lens_that_saw_no_member_of_its_group_is_dropped() {
        let (mut harness, lens) = harness();
        let stranger = gadget_of(&mut harness, 8, 3);
        harness.log();

        observe(&mut harness, lens, stranger);
        observe(&mut harness, lens, EntityId::from_raw(lens.raw() + 1000));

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
