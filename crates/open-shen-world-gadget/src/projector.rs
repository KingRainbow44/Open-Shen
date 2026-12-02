//! Official `onProjectorOptionReq` and `ScreenComp`: a projector raises its group's screen.

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{ProjectorOptionReq, ProjectorOptionRsp, Retcode, ScreenInfo};
use open_shen_types::EntityId;
use open_shen_world_group::group::{FromGroup, Group};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::entity_by_id;
use tracing::debug;

use crate::consts::{GadgetState, GadgetType};
use crate::gadget::Gadget;
use crate::interact::is_guest;
use crate::state::{gadget_state, set_state};

/// `[game.world] strict_projector_owner`; off by default, as official only logs a guest's request.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectorRules {
    pub owner_only: bool,
}

/// Official `Group::projector_entity_id_`, on the group entity; only op 1 sets it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupProjector(pub EntityId);

/// Official `ScreenComp`, fixed at creation: a later projector never updates a standing screen.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub live_id: u32,
    pub projector: Option<EntityId>,
}

impl Screen {
    /// Official `modifyGadgetParamByArgs`: the first script argument and the group's projector.
    pub(crate) fn for_script(world: &World, entity: Entity, script: Option<&GadgetScript>) -> Self {
        let Some(live_id) = script.and_then(|script| script.arguments.first().copied()) else {
            return Self::default();
        };

        let projector = world
            .get::<FromGroup>(entity)
            .and_then(|from| world.get::<GroupProjector>(from.group))
            .map(|projector| projector.0);
        Self { live_id, projector }
    }

    pub(crate) fn info(self) -> ScreenInfo {
        ScreenInfo {
            live_id: self.live_id,
            projector_entity_id: self.projector.map_or(0, EntityId::raw),
            ..ScreenInfo::default()
        }
    }
}

/// Official `ProjectorOptionReq.op_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectorOp {
    CreateScreen,
    DestroyScreen,
}

impl ProjectorOp {
    fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::CreateScreen),
            2 => Some(Self::DestroyScreen),
            _ => None,
        }
    }
}

/// Official `onProjectorOptionReq`; the op type and entity id are echoed whatever the retcode.
pub(crate) fn on_projector_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ProjectorOptionReq,
) -> ProjectorOptionRsp {
    let retcode = match operate(world, ctx, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    ProjectorOptionRsp {
        retcode: retcode.0,
        op_type: req.op_type,
        entity_id: req.entity_id,
        ..Default::default()
    }
}

/// Official order: the scene, a big world, the owner, the gadget, its type and group, the op.
fn operate(world: &mut World, ctx: &HandlerCtx, req: &ProjectorOptionReq) -> Result<(), Retcode> {
    let scene = world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::FAIL)?
        .scene;

    if world.resource::<WorldOwner>().kind == WorldKind::Home {
        return Err(Retcode::FAIL);
    }
    if is_guest(world, ctx.uid) {
        if world.resource::<ProjectorRules>().owner_only {
            return Err(Retcode::MP_NOT_IN_MY_WORLD);
        }
        debug!("{} operates a projector in another player's world", ctx.uid);
    }

    let id = EntityId::from_raw(req.entity_id);
    let (gadget, kind) = entity_by_id(world, scene, id)
        .and_then(|entity| Some((entity, world.get::<Gadget>(entity)?.kind)))
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if kind != GadgetType::Projector {
        return Err(Retcode::FAIL);
    }
    let group = world
        .get::<FromGroup>(gadget)
        .map(|from| from.group)
        .filter(|&group| world.get::<Group>(group).is_some())
        .ok_or(Retcode::FAIL)?;

    let shown = gadget_state(world, gadget) == Some(GadgetState::GEAR_START);
    let state = match (ProjectorOp::from_code(req.op_type), shown) {
        (Some(ProjectorOp::CreateScreen), false) => GadgetState::GEAR_START,
        (Some(ProjectorOp::DestroyScreen), true) => GadgetState::DEFAULT,
        _ => return Err(Retcode::FAIL),
    };

    // Before the state change: the group's Lua creates the screen on it.
    if state == GadgetState::GEAR_START {
        world.entity_mut(group).insert(GroupProjector(id));
    }
    set_state(world, gadget, state).map_err(|_| Retcode::FAIL)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneEntityInfo, scene_entity_info, scene_gadget_info};
    use open_shen_types::{ConfigId, GadgetId, Uid, Vec3};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::spawn_by_config;

    use super::*;
    use crate::gadget::scene_gadget_info;
    use crate::testing::{GUEST, Harness, OWNER, PLAIN, PROJECTOR, SCREEN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const CREATE: u32 = 1;
    const DESTROY: u32 = 2;

    fn with_gadget(gadget: GadgetId) -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let projector = harness.gadget(group, 1).unwrap();
        (harness, projector)
    }

    /// The projector 1, its screen 2 standing, screen 3 left for a create, 4 with no live id.
    fn with_screens() -> (Harness, Entity, Entity) {
        let screen = |config: u32, arguments: &str| {
            format!(
                "{{ config_id = {config}, gadget_id = {SCREEN}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1{arguments} }}"
            )
        };
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PROJECTOR}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, {}, {}, {} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 4 }}, rand_weight = 100 }} }}\n",
            screen(2, ", arguments = { 7 }"),
            screen(3, ", arguments = { 7 }"),
            screen(4, ""),
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let projector = harness.gadget(group, 1).unwrap();
        (harness, group, projector)
    }

    fn screen_info(harness: &Harness, screen: Entity) -> ScreenInfo {
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, screen, &mut info);
        match info.entity {
            Some(scene_entity_info::Entity::Gadget(gadget)) => match gadget.content {
                Some(scene_gadget_info::Content::ScreenInfo(screen)) => screen,
                other => panic!("no screen info: {other:?}"),
            },
            other => panic!("not a gadget: {other:?}"),
        }
    }

    fn option(harness: &mut Harness, uid: Uid, entity_id: u32, op_type: u32) -> Retcode {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = ProjectorOptionReq {
            op_type,
            entity_id,
            ..Default::default()
        };
        let rsp = on_projector_option(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!((rsp.op_type, rsp.entity_id), (op_type, entity_id));
        Retcode(rsp.retcode)
    }

    fn state(harness: &Harness, projector: Entity) -> u32 {
        gadget_state(&harness.world, projector).unwrap()
    }

    #[test]
    fn create_raises_the_screen_and_destroy_lowers_it_each_only_once() {
        let (mut harness, projector) = with_gadget(PROJECTOR);
        let id = harness.entity_id(projector).raw();

        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::SUCC);
        assert_eq!(state(&harness, projector), GadgetState::GEAR_START);
        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::FAIL);

        assert_eq!(option(&mut harness, OWNER, id, DESTROY), Retcode::SUCC);
        assert_eq!(state(&harness, projector), GadgetState::DEFAULT);
        assert_eq!(option(&mut harness, OWNER, id, DESTROY), Retcode::FAIL);
    }

    #[test]
    fn create_stores_the_projector_on_its_group_and_destroy_leaves_it() {
        let (mut harness, group, projector) = with_screens();
        let id = harness.entity_id(projector);
        assert_eq!(harness.world.get::<GroupProjector>(group), None);

        assert_eq!(option(&mut harness, OWNER, id.raw(), CREATE), Retcode::SUCC);
        let stored = harness.world.get::<GroupProjector>(group).copied();
        assert_eq!(stored, Some(GroupProjector(id)));

        assert_eq!(
            option(&mut harness, OWNER, id.raw(), DESTROY),
            Retcode::SUCC
        );
        let stored = harness.world.get::<GroupProjector>(group).copied();
        assert_eq!(stored, Some(GroupProjector(id)));
    }

    #[test]
    fn a_screen_carries_the_projector_its_group_held_when_it_was_created() {
        let (mut harness, group, projector) = with_screens();
        let id = harness.entity_id(projector).raw();
        let standing = harness.gadget(group, 2).unwrap();
        let bare = harness.gadget(group, 4).unwrap();
        let before = ScreenInfo {
            live_id: 7,
            ..ScreenInfo::default()
        };
        assert_eq!(screen_info(&harness, standing), before);
        assert_eq!(screen_info(&harness, bare), ScreenInfo::default());

        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::SUCC);
        let created = spawn_by_config(&mut harness.world, group, MemberKind::Gadget, ConfigId(3));
        let created = created.expect("the group creates its screen");

        let after = ScreenInfo {
            live_id: 7,
            projector_entity_id: id,
            ..ScreenInfo::default()
        };
        assert_eq!(screen_info(&harness, created), after);
        assert_eq!(screen_info(&harness, standing), before);
    }

    #[test]
    fn an_unknown_op_a_missing_entity_and_another_gadget_type_are_refused() {
        let (mut harness, projector) = with_gadget(PROJECTOR);
        let id = harness.entity_id(projector).raw();

        assert_eq!(option(&mut harness, OWNER, id, 3), Retcode::FAIL);
        assert_eq!(
            option(&mut harness, OWNER, id + 99, CREATE),
            Retcode::ENTITY_NOT_EXIST
        );
        assert_eq!(state(&harness, projector), GadgetState::DEFAULT);

        let (mut harness, plain) = with_gadget(PLAIN);
        let id = harness.entity_id(plain).raw();
        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::FAIL);
        assert_eq!(state(&harness, plain), GadgetState::DEFAULT);
    }

    #[test]
    fn a_projector_whose_group_is_gone_is_refused() {
        let (mut harness, group, projector) = with_screens();
        let id = harness.entity_id(projector).raw();
        harness.world.despawn(group);

        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::FAIL);
        assert_eq!(state(&harness, projector), GadgetState::DEFAULT);
    }

    #[test]
    fn an_entity_that_is_not_a_gadget_does_not_exist() {
        let (mut harness, _) = with_gadget(PROJECTOR);
        let scene = harness.big_world();
        harness.add_guest();
        let avatar = harness.enter(GUEST, scene, AT);
        let id = harness.entity_id(avatar).raw();

        assert_eq!(
            option(&mut harness, OWNER, id, CREATE),
            Retcode::ENTITY_NOT_EXIST
        );
    }

    #[test]
    fn a_home_world_refuses_before_the_owner_check() {
        let (mut harness, projector) = with_gadget(PROJECTOR);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        let id = harness.entity_id(projector).raw();

        harness.world.resource_mut::<WorldOwner>().kind = WorldKind::Home;
        harness
            .world
            .insert_resource(ProjectorRules { owner_only: true });

        assert_eq!(option(&mut harness, OWNER, id, CREATE), Retcode::FAIL);
        assert_eq!(option(&mut harness, GUEST, id, CREATE), Retcode::FAIL);
        assert_eq!(state(&harness, projector), GadgetState::DEFAULT);
    }

    #[test]
    fn a_guest_operates_the_projector_unless_strict_projector_owner_is_on() {
        let (mut harness, projector) = with_gadget(PROJECTOR);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        let id = harness.entity_id(projector).raw();

        harness
            .world
            .insert_resource(ProjectorRules { owner_only: true });
        let refused = option(&mut harness, GUEST, id, CREATE);
        assert_eq!(refused, Retcode::MP_NOT_IN_MY_WORLD);
        assert_eq!(state(&harness, projector), GadgetState::DEFAULT);

        harness.world.insert_resource(ProjectorRules::default());
        assert_eq!(option(&mut harness, GUEST, id, CREATE), Retcode::SUCC);
        assert_eq!(state(&harness, projector), GadgetState::GEAR_START);
    }
}
