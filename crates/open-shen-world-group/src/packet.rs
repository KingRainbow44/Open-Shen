use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::ExecuteGroupTriggerReq;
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
