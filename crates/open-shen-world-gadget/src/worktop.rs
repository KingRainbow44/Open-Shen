use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, ScriptEvent};
use open_shen_proto::game::{
    Retcode, SelectWorktopOptionReq, SelectWorktopOptionRsp, WorktopOptionNotify,
};
use open_shen_types::{ClientSeq, ConfigId, EntityId, GadgetId, GroupId, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;

use crate::error::GadgetError;
use crate::gadget::Gadget;
use crate::interact::is_guest;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktop {
    pub options: BTreeSet<u32>,
    pub guest_can_operate: bool,
    /// Options saved; official needs `persistent` and `worktop_config.is_persistent` both.
    pub persistent: bool,
}

impl Worktop {
    /// Official `WorktopComp::initByConfig`: the script's `worktop_config.init_options`.
    pub(crate) fn for_script(script: Option<&GadgetScript>) -> Self {
        let Some(script) = script else {
            return Self::default();
        };
        let guest_can_operate = script.is_guest_can_operate;
        let Some(config) = &script.worktop_config else {
            return Self {
                guest_can_operate,
                ..Self::default()
            };
        };
        Self {
            options: config.init_options.clone(),
            guest_can_operate,
            persistent: script.persistent && config.is_persistent,
        }
    }
}

/// Quest and watcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorktopSelected {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub option: u32,
}

impl Event for WorktopSelected {}

/// Appends, as official `SetWorktopOptionsByGroupId`; one notify when the set changed.
pub fn set_options(world: &mut World, gadget: Entity, options: &[u32]) -> Result<(), GadgetError> {
    let mut worktop = worktop_mut(world, gadget)?;
    let before = worktop.options.len();
    worktop.options.extend(options);
    if worktop.options.len() != before {
        notify_options(world, gadget);
    }
    Ok(())
}

pub fn del_option(world: &mut World, gadget: Entity, option: u32) -> Result<(), GadgetError> {
    if worktop_mut(world, gadget)?.options.remove(&option) {
        notify_options(world, gadget);
    }
    Ok(())
}

/// Replaces the options, notifying when they differ; suite refreshes take the script's.
pub(crate) fn reset_options(world: &mut World, gadget: Entity, options: BTreeSet<u32>) {
    let Ok(mut worktop) = worktop_mut(world, gadget) else {
        return;
    };
    if worktop.options != options {
        worktop.options = options;
        notify_options(world, gadget);
    }
}

fn worktop_mut(world: &mut World, gadget: Entity) -> Result<Mut<'_, Worktop>, GadgetError> {
    if world.get::<Gadget>(gadget).is_none() {
        return Err(GadgetError::NotAGadget(gadget));
    }
    world
        .get_mut::<Worktop>(gadget)
        .ok_or(GadgetError::NotAWorktop(gadget))
}

pub(crate) fn notify_options(world: &mut World, gadget: Entity) {
    let (Some(worktop), Some(in_scene)) =
        (world.get::<Worktop>(gadget), world.get::<InScene>(gadget))
    else {
        return;
    };
    let notify = WorktopOptionNotify {
        gadget_entity_id: in_scene.id.raw(),
        option_list: worktop.options.iter().copied().collect(),
        ..WorktopOptionNotify::default()
    };
    let viewers = viewers_of(world, gadget);
    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }
}

/// Official 3.4 `onSelectWorktopOptionReq` order: found, distance, worktop, guest, option.
pub(crate) fn select_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SelectWorktopOptionReq,
) -> SelectWorktopOptionRsp {
    let retcode = match select(world, ctx, &req) {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    SelectWorktopOptionRsp {
        retcode: retcode.0,
        gadget_entity_id: req.gadget_entity_id,
        option_id: req.option_id,
        ..SelectWorktopOptionRsp::default()
    }
}

/// `SelectWorktopOptionReq`'s checks and events, minus the response, for the GM `worktop`.
pub fn select_by_gm(
    world: &mut World,
    player: Entity,
    gadget: EntityId,
    option: u32,
) -> Result<WorktopSelected, Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let ctx = HandlerCtx {
        uid,
        player,
        client_seq: ClientSeq::default(),
        sent_ms: None,
    };
    let req = SelectWorktopOptionReq {
        gadget_entity_id: gadget.raw(),
        option_id: option,
        ..SelectWorktopOptionReq::default()
    };

    select(world, &ctx, &req)
}

fn select(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &SelectWorktopOptionReq,
) -> Result<WorktopSelected, Retcode> {
    let id = EntityId::from_raw(req.gadget_entity_id);
    let gadget =
        crate::interact::visible_gadget(world, ctx.player, id).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    crate::interact::within_reach(world, ctx.player, gadget)?;
    let worktop = world
        .get::<Worktop>(gadget)
        .ok_or(Retcode::ENTITY_NOT_EXIST)?;
    if !worktop.guest_can_operate && is_guest(world, ctx.uid) {
        return Err(Retcode::MP_NOT_IN_MY_WORLD);
    }
    if !worktop.options.contains(&req.option_id) {
        return Err(Retcode::WORKTOP_OPTION_NOT_EXIST);
    }
    let gadget_id = world
        .get::<Gadget>(gadget)
        .map_or(GadgetId(0), |held| held.gadget_id);
    let from = world.get::<FromGroup>(gadget).copied();
    if let Some(from) = from {
        let evt = ScriptEvent {
            param1: from.config_id.0.into(),
            param2: req.option_id.into(),
            source_eid: Some(id),
            uid: Some(ctx.uid),
            ..ScriptEvent::default()
        };
        let target = GroupTarget::Group(from.group);
        raise(world, GroupEvent::new(EventType::SelectOption, target, evt));
    }
    let selected = WorktopSelected {
        uid: ctx.uid,
        gadget_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        option: req.option_id,
    };
    emit(world, selected);
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{GUEST, Harness, OWNER, WORKTOP};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {WORKTOP}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"selected\", \
               event = EventType.EVENT_SELECT_OPTION, source = \"\", \
               action = \"action_selected\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"selected\" }}, rand_weight = 100 }} }}\n\
             function action_selected(context, evt) \
               Record(context, \"selected \" .. evt.param1 .. \" \" .. evt.param2) end\n"
        )
    }

    fn harness() -> (Harness, Entity, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let worktop = harness.gadget(group, 1).unwrap();
        harness.sent::<WorktopOptionNotify>();
        (harness, worktop, avatar)
    }

    fn select(harness: &mut Harness, uid: Uid, worktop: Entity, option: u32) -> Retcode {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = SelectWorktopOptionReq {
            gadget_entity_id: harness.entity_id(worktop).raw(),
            option_id: option,
            ..SelectWorktopOptionReq::default()
        };
        let rsp = select_option(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.option_id, option);
        Retcode(rsp.retcode)
    }

    #[test]
    fn a_worktop_starts_with_its_scripts_init_options() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {WORKTOP}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
               worktop_config = {{ init_options = {{ 4, 2 }} }} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let worktop = harness.gadget(group, 1).unwrap();
        let held = harness.world.get::<Worktop>(worktop).unwrap();
        assert_eq!(held.options, BTreeSet::from([2, 4]));
        assert!(!held.persistent);
        assert!(!held.guest_can_operate);
    }

    #[test]
    fn a_worktop_lets_guests_operate_when_its_script_says_so() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {WORKTOP}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, is_guest_can_operate = true, \
               worktop_config = {{ init_options = {{ 4 }} }} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let worktop = harness.gadget(group, 1).unwrap();
        assert!(
            harness
                .world
                .get::<Worktop>(worktop)
                .unwrap()
                .guest_can_operate
        );
    }

    #[test]
    fn set_options_appends_and_notifies_once() {
        let (mut harness, worktop, _) = harness();
        set_options(&mut harness.world, worktop, &[2]).unwrap();
        set_options(&mut harness.world, worktop, &[1, 2]).unwrap();
        set_options(&mut harness.world, worktop, &[1]).unwrap();
        let sent = harness.sent::<WorktopOptionNotify>();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].1.option_list, [1, 2]);
        del_option(&mut harness.world, worktop, 2).unwrap();
        del_option(&mut harness.world, worktop, 2).unwrap();
        let sent = harness.sent::<WorktopOptionNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.option_list, [1]);
    }

    #[test]
    fn selecting_a_missing_option_returns_worktop_option_not_exist() {
        let (mut harness, worktop, _) = harness();
        set_options(&mut harness.world, worktop, &[1]).unwrap();
        let retcode = select(&mut harness, OWNER, worktop, 2);
        assert_eq!(retcode, Retcode::WORKTOP_OPTION_NOT_EXIST);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn selecting_beyond_the_reject_distance_returns_distance_long() {
        let (mut harness, worktop, avatar) = harness();
        set_options(&mut harness.world, worktop, &[1]).unwrap();
        harness.walk(avatar, Vec3::new(150.0, 0.0, 210.0));
        assert_eq!(
            select(&mut harness, OWNER, worktop, 1),
            Retcode::DISTANCE_LONG
        );
    }

    #[test]
    fn selecting_an_option_raises_select_option_with_config_and_option() {
        let (mut harness, worktop, _) = harness();
        set_options(&mut harness.world, worktop, &[4]).unwrap();
        harness.log();
        assert_eq!(select(&mut harness, OWNER, worktop, 4), Retcode::SUCC);
        assert_eq!(harness.log(), ["7 selected 1 4"]);
        let selected = WorktopSelected {
            uid: OWNER,
            gadget_id: WORKTOP,
            group_id: GroupId(7),
            config_id: ConfigId(1),
            option: 4,
        };
        assert_eq!(harness.events::<WorktopSelected>(), [selected]);
    }

    #[test]
    fn a_gm_select_runs_the_request_checks_and_raises_select_option() {
        let (mut harness, worktop, _) = harness();
        set_options(&mut harness.world, worktop, &[4]).unwrap();
        harness.log();
        let player = harness.player(OWNER);
        let id = harness.entity_id(worktop);

        let refused = select_by_gm(&mut harness.world, player, id, 2);
        assert_eq!(refused, Err(Retcode::WORKTOP_OPTION_NOT_EXIST));

        let selected = select_by_gm(&mut harness.world, player, id, 4);
        harness.settle();
        let expected = WorktopSelected {
            uid: OWNER,
            gadget_id: WORKTOP,
            group_id: GroupId(7),
            config_id: ConfigId(1),
            option: 4,
        };
        assert_eq!(selected, Ok(expected));
        assert_eq!(harness.log(), ["7 selected 1 4"]);
        assert_eq!(harness.events::<WorktopSelected>(), [expected]);
    }

    #[test]
    fn a_guest_cannot_select_unless_the_worktop_lets_guests_operate() {
        let (mut harness, worktop, _) = harness();
        set_options(&mut harness.world, worktop, &[4]).unwrap();
        harness.add_guest();
        let scene = harness.world.get::<InScene>(worktop).unwrap().scene;
        harness.enter(GUEST, scene, AT);
        assert_eq!(
            select(&mut harness, GUEST, worktop, 4),
            Retcode::MP_NOT_IN_MY_WORLD
        );
        harness
            .world
            .get_mut::<Worktop>(worktop)
            .unwrap()
            .guest_can_operate = true;
        assert_eq!(select(&mut harness, GUEST, worktop, 4), Retcode::SUCC);
    }
}
