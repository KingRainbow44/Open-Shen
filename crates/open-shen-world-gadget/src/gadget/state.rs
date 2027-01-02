use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, ScriptEvent};
use open_shen_proto::game::{GadgetStateNotify, GadgetTalkChangeNotify};
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::{ConfigId, GadgetId, GroupId};
use open_shen_world_ability::{ExecCtx, ExecError, synced_paint};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::chest::{Chest, ChestKind, opened_start};
use crate::error::GadgetError;
use crate::gadget::consts::GadgetType;
use crate::gadget::death::Dying;
use crate::gadget::paint;
use crate::gadget::{
    Gadget, GadgetStateComp, Interactable, StateBeginTime, TalkState, now_s, script_start,
};
use crate::persist::forget_parts;
use crate::platform::Platform;

/// Quest content `GADGET_STATE_CHANGE`.
///
/// Ids are 0 for a gadget outside any group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetStateChanged {
    pub gadget: Entity,
    pub gadget_id: GadgetId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub old: u32,
    pub new: u32,
}

impl Event for GadgetStateChanged {}

/// `set_interactable` turned the flag on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InteractEnabled {
    pub gadget: Entity,
    pub gadget_id: GadgetId,
}

impl Event for InteractEnabled {}

pub fn gadget_state(world: &World, gadget: Entity) -> Option<u32> {
    world.get::<GadgetStateComp>(gadget).map(|state| state.0)
}

/// Sets the state of a gadget target, nothing on any other.
pub(crate) fn change_gadget_state(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GadgetState(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let refused = match gadget_state(world, ctx.target) {
        Some(held) if !params.starts_from(held) => Some("its config does not start from there"),
        Some(_) if !paint::allows_state(world, ctx) => Some("its paint does not allow it"),
        _ => None,
    };
    if let Some(reason) = refused {
        note_refused(world, ctx.target, params.state, reason);
        return Ok(());
    }

    if let Err(error) = set_state(world, ctx.target, params.state) {
        debug!("ability gadget state: {error}");
    }

    Ok(())
}

fn note_refused(world: &World, gadget: Entity, state: u32, reason: &str) {
    let gadget_id = world.get::<Gadget>(gadget).map_or(0, |it| it.gadget_id.0);
    let held = gadget_state(world, gadget).unwrap_or_default();

    debug!("{gadget}, gadget {gadget_id}: state {held} to {state} refused, {reason}");
}

/// The current state is a no-op: a state change event fires on change only.
pub fn set_state(world: &mut World, gadget: Entity, state: u32) -> Result<(), GadgetError> {
    change_state(world, gadget, state, SameState::KeepsClock)
}

/// The current state restarts the clock.
pub fn reset_state(world: &mut World, gadget: Entity, state: u32) -> Result<(), GadgetError> {
    change_state(world, gadget, state, SameState::RestartsClock)
}

pub fn state_begin_time(world: &World, gadget: Entity) -> Option<u32> {
    world.get::<StateBeginTime>(gadget).map(|begin| begin.0)
}

/// Whether the start time updates.
///
/// A change restarts the clock either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SameState {
    KeepsClock,
    RestartsClock,
}

fn change_state(
    world: &mut World,
    gadget: Entity,
    state: u32,
    same: SameState,
) -> Result<(), GadgetError> {
    let (Some(gadget_id), Some(old)) = (
        world.get::<Gadget>(gadget).map(|held| held.gadget_id),
        gadget_state(world, gadget),
    ) else {
        return Err(GadgetError::NotAGadget(gadget));
    };

    let begin = StateBeginTime(now_s(world));
    if old == state {
        if same == SameState::RestartsClock {
            world.entity_mut(gadget).insert(begin);
        }

        return Ok(());
    }

    if let Some(mut held) = world.get_mut::<GadgetStateComp>(gadget) {
        held.0 = state;
    }

    world.entity_mut(gadget).insert(begin);
    notify_state(world, gadget);
    let from = world.get::<FromGroup>(gadget).copied();
    if let Some(from) = from {
        let evt = ScriptEvent {
            param1: state.into(),
            param2: from.config_id.0.into(),
            param3: old.into(),
            source_eid: world.get::<InScene>(gadget).map(|in_scene| in_scene.id),
            ..ScriptEvent::default()
        };
        let target = GroupTarget::Group(from.group);
        raise(
            world,
            GroupEvent::new(EventType::GadgetStateChange, target, evt),
        );
    }

    let changed = GadgetStateChanged {
        gadget,
        gadget_id,
        group_id: from.map_or(GroupId(0), |from| from.group_id),
        config_id: from.map_or(ConfigId(0), |from| from.config_id),
        old,
        new: state,
    };

    emit(world, changed);

    Ok(())
}

/// A change notifies the viewers, turning on tells the watchers.
pub fn set_interactable(
    world: &mut World,
    gadget: Entity,
    value: Interactable,
) -> Result<(), GadgetError> {
    let Some(held) = world.get::<Interactable>(gadget).copied() else {
        return Err(GadgetError::NotAGadget(gadget));
    };

    if held == value {
        return Ok(());
    }

    write_interactable(world, gadget, value);
    notify_state(world, gadget);

    let gadget_id = world.get::<Gadget>(gadget).map(|held| held.gadget_id);
    if let (Interactable::Enabled, Some(gadget_id)) = (value, gadget_id) {
        emit(world, InteractEnabled { gadget, gadget_id });
    }

    Ok(())
}

/// Sends `GadgetTalkChangeNotify` to the viewers on a change only.
pub fn set_talk_state(world: &mut World, gadget: Entity, talk: u32) -> Result<(), GadgetError> {
    let Some(mut held) = world.get_mut::<TalkState>(gadget) else {
        return Err(GadgetError::NotAGadget(gadget));
    };

    if !held.set_if_neq(TalkState(talk)) {
        return Ok(());
    }

    let Some(in_scene) = world.get::<InScene>(gadget).copied() else {
        return Ok(());
    };

    let viewers = viewers_of(world, gadget);
    if !viewers.is_empty() {
        let notify = GadgetTalkChangeNotify {
            gadget_entity_id: in_scene.id.raw(),
            cur_gadget_talk_state: talk,
            ..GadgetTalkChangeNotify::default()
        };
        send(world, Recipient::Players(viewers), notify);
    }

    Ok(())
}

/// Writes the flag without a notify, for a state change about to carry it.
pub(crate) fn write_interactable(world: &mut World, gadget: Entity, value: Interactable) {
    if let Some(mut held) = world.get_mut::<Interactable>(gadget) {
        held.set_if_neq(value);
    }
}

/// A suite refresh revert: script state, parts dropped, opened chests kept.
///
/// Returns false when the gadget has to be rebuilt instead.
pub fn revert_to_script(world: &mut World, gadget: Entity, script: &GadgetScript) -> bool {
    if !comps_accept_revert(world, gadget, script) {
        return false;
    }

    // A killed gadget was removed at once, so the clean never sees it and it is rebuilt.
    if world.get::<Dying>(gadget).is_some() {
        return false;
    }

    // The revert never reruns the gather init, so no gather row here.
    let mut start = (
        script_start(world, script).0,
        Interactable::from_enabled(script.is_enable_interact),
    );
    if let Some(from) = world.get::<FromGroup>(gadget).copied() {
        forget_parts(world, from.group);
        start = opened_start(world, from.group, from.config_id, start);
    }

    let (state, interact) = start;
    let interact_changed = world
        .get::<Interactable>(gadget)
        .is_some_and(|held| *held != interact);
    write_interactable(world, gadget, interact);
    let state_changed = gadget_state(world, gadget).is_some_and(|held| held != state);
    if state_changed {
        if let Err(error) = set_state(world, gadget, state) {
            debug!("revert of {gadget}: {error}");
        }
    } else if interact_changed {
        notify_state(world, gadget);
    }

    true
}

/// The revert refuses on any comp but `GearComp` and a common `ChestComp`.
fn comps_accept_revert(world: &World, gadget: Entity, script: &GadgetScript) -> bool {
    let Some(held) = world.get::<Gadget>(gadget) else {
        return false;
    };

    // These are added beside, or in place of, the type's own comp.
    let extra = held.interact_id.is_some_and(|id| id != 0)
        || script.crucible_config.is_some()
        || world.get::<Platform>(gadget).is_some()
        // A rebuild takes the paint off. It loses the state a revert keeps in a flow group.
        || synced_paint(world, gadget).is_some()
        || script.point_type.is_some_and(|point_type| point_type != 0);
    if extra {
        return false;
    }

    match held.kind {
        GadgetType::Gear => true,
        GadgetType::Chest => world
            .get::<Chest>(gadget)
            .is_some_and(|chest| chest.kind == ChestKind::Common),
        kind => !has_type_comp(kind),
    }
}

/// Whether a gadget type has a component of its own.
///
/// Any other type gets no comp of its own.
fn has_type_comp(kind: GadgetType) -> bool {
    matches!(
        kind,
        GadgetType::ElemCrystal
            | GadgetType::Worktop
            | GadgetType::EnvAnimal
            | GadgetType::SealGadget
            | GadgetType::QuestGadget
            | GadgetType::RewardStatue
            | GadgetType::MpPlayRewardPoint
            | GadgetType::ViewPoint
            | GadgetType::GeneralRewardPoint
            | GadgetType::OfferingGadget
            | GadgetType::MiracleRing
            | GadgetType::Foundation
            | GadgetType::Vehicle
            | GadgetType::EchoShell
            | GadgetType::Screen
            | GadgetType::FishPool
            | GadgetType::CustomGadget
            | GadgetType::RoguelikeOperatorGadget
            | GadgetType::ActivityInteractGadget
            | GadgetType::UIInteractGadget
            | GadgetType::NightCrowGadget
            | GadgetType::DeshretObeliskGadget
            | GadgetType::CoinCollectLevelGadget
    )
}

pub(crate) fn notify_state(world: &mut World, gadget: Entity) {
    let (Some(state), Some(interact), Some(in_scene)) = (
        world.get::<GadgetStateComp>(gadget).copied(),
        world.get::<Interactable>(gadget).copied(),
        world.get::<InScene>(gadget).copied(),
    ) else {
        return;
    };

    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let notify = GadgetStateNotify {
        gadget_entity_id: in_scene.id.raw(),
        gadget_state: state.0,
        is_enable_interact: interact.is_enabled(),
        ..GadgetStateNotify::default()
    };

    send(world, Recipient::Players(viewers), notify);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_ecs::ids::PlayerIndex;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeArgument, AbilityInvokeEntry,
        AbilityInvokeEntryHead, ForwardType, SceneEntityDisappearNotify, VisionType,
    };
    use open_shen_resources::{ActionKind, ConfigTypeName, GadgetStateParams, Site, StateListMode};
    use open_shen_types::Vec3;
    use open_shen_world_ability::{Abilities, InstancedAbilityId};
    use open_shen_world_group::group::Group;
    use open_shen_world_group::suite::{ChestRecords, set_suite};

    use super::*;
    use crate::gadget::consts::GadgetState;
    use crate::interact::worktop::Worktop;
    use crate::testing::{
        CHEST, FLOWER, GEAR, HARNESS_AREAS, Harness, OWNER, PLAIN, PLATFORM, SHY_PLANT, VIEWPOINT,
        WORKTOP, test_pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source() -> String {
        format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1, state = GadgetState.GearStop }},\n\
               {{ config_id = 2, gadget_id = {WORKTOP}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1, worktop_config = {{ init_options = {{ 9 }} }} }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"changed\", \
                  event = EventType.EVENT_GADGET_STATE_CHANGE, source = \"\", \
                  action = \"action_changed\", trigger_count = 0 }},\n\
               {{ config_id = 12, name = \"created\", event = EventType.EVENT_GADGET_CREATE, \
                  source = \"\", action = \"action_created\", trigger_count = 0 }},\n\
               {{ config_id = 13, name = \"died\", event = EventType.EVENT_ANY_GADGET_DIE, \
                  source = \"\", action = \"action_died\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, \
               triggers = {{ \"changed\", \"created\", \"died\" }}, rand_weight = 100 }} }}\n\
             function action_changed(context, evt) \
               Record(context, evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param3) end\n\
             function action_created(context, evt) \
               Record(context, \"created \" .. evt.param1) end\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        )
    }

    fn harness() -> (Harness, Entity) {
        let source = source();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        harness.sent::<GadgetStateNotify>();
        harness.log();

        (harness, group)
    }

    #[test]
    fn setting_the_current_state_sends_nothing() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_STOP).unwrap();
        harness.settle();
        assert!(harness.sent::<GadgetStateNotify>().is_empty());
        assert!(harness.log().is_empty());
        assert!(harness.events::<GadgetStateChanged>().is_empty());
    }

    #[test]
    fn a_state_change_raises_gadget_state_change_with_new_state_and_config_id() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        harness.settle();
        let sent = harness.sent::<GadgetStateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(sent[0].1.gadget_state, GadgetState::GEAR_START);
        assert!(sent[0].1.is_enable_interact);
        assert_eq!(harness.log(), ["7 201 1 202"]);
        let changed = GadgetStateChanged {
            gadget: gear,
            gadget_id: GEAR,
            group_id: GroupId(7),
            config_id: ConfigId(1),
            old: GadgetState::GEAR_STOP,
            new: GadgetState::GEAR_START,
        };

        assert_eq!(harness.events::<GadgetStateChanged>(), [changed]);
    }

    fn now_s(harness: &Harness) -> u32 {
        u32::try_from(harness.world.resource::<WallClock>().now().0 / 1000).unwrap()
    }

    #[test]
    fn a_spawned_gadget_starts_its_state_clock_at_the_spawn() {
        let (harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let begin = state_begin_time(&harness.world, gear);
        assert_eq!(begin, Some(now_s(&harness)));
    }

    #[test]
    fn a_state_change_restarts_the_state_clock() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let spawned = state_begin_time(&harness.world, gear).unwrap();
        harness.advance(Duration::from_secs(5));

        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();

        let begin = state_begin_time(&harness.world, gear).unwrap();
        assert_eq!(begin, now_s(&harness));
        assert_eq!(begin, spawned + 5);
    }

    #[test]
    fn setting_the_current_state_keeps_the_state_clock() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let spawned = state_begin_time(&harness.world, gear);
        harness.advance(Duration::from_secs(5));

        set_state(&mut harness.world, gear, GadgetState::GEAR_STOP).unwrap();

        assert_eq!(state_begin_time(&harness.world, gear), spawned);
    }

    #[test]
    fn resetting_to_the_current_state_restarts_the_clock_and_sends_nothing() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        harness.advance(Duration::from_secs(5));
        harness.sent::<GadgetStateNotify>();

        reset_state(&mut harness.world, gear, GadgetState::GEAR_STOP).unwrap();
        harness.settle();

        assert_eq!(
            state_begin_time(&harness.world, gear),
            Some(now_s(&harness))
        );
        assert!(harness.sent::<GadgetStateNotify>().is_empty());
        assert!(harness.log().is_empty());

        reset_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        harness.settle();
        assert_eq!(harness.sent::<GadgetStateNotify>().len(), 1);
        assert_eq!(harness.log(), ["7 201 1 202"]);
    }

    #[test]
    fn the_ability_action_sets_a_gadget_target_and_skips_anything_else() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let action = ConfigAction {
            kind: ActionKind::ChangeGadgetState,
            type_name: ConfigTypeName("ChangeGadgetState".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetState(GadgetStateParams {
                state: GadgetState::GEAR_START,
                ..GadgetStateParams::default()
            }),
        };

        let payload = AbilityData::default();
        let ctx = |target| ExecCtx {
            entity: gear,
            caster: gear,
            target,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };

        let player = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();

        change_gadget_state(&mut harness.world, &ctx(player), &action).unwrap();
        assert_eq!(
            gadget_state(&harness.world, gear),
            Some(GadgetState::GEAR_STOP)
        );
        change_gadget_state(&mut harness.world, &ctx(gear), &action).unwrap();
        assert_eq!(
            gadget_state(&harness.world, gear),
            Some(GadgetState::GEAR_START)
        );
    }

    #[test]
    fn the_ability_action_changes_only_the_states_its_config_starts_from() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let payload = AbilityData::default();
        let ctx = ExecCtx {
            entity: gear,
            caster: gear,
            target: gear,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };
        let from = |from_states_mode, from_states| ConfigAction {
            kind: ActionKind::ChangeGadgetState,
            type_name: ConfigTypeName("ChangeGadgetState".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetState(GadgetStateParams {
                state: GadgetState::DEFAULT,
                from_states,
                from_states_mode,
            }),
        };

        let elsewhere = vec![GadgetState::GEAR_START];
        let here = vec![GadgetState::GEAR_START, GadgetState::GEAR_STOP];
        let refused = [
            from(StateListMode::WhiteList, elsewhere.clone()),
            from(StateListMode::BlackList, here.clone()),
        ];
        for action in refused {
            change_gadget_state(&mut harness.world, &ctx, &action).unwrap();
            let held = gadget_state(&harness.world, gear);
            assert_eq!(held, Some(GadgetState::GEAR_STOP), "{action:?}");
        }

        let allowed = [
            from(StateListMode::WhiteList, here),
            from(StateListMode::BlackList, elsewhere.clone()),
            from(StateListMode::None, elsewhere),
        ];
        for action in allowed {
            set_state(&mut harness.world, gear, GadgetState::GEAR_STOP).unwrap();
            change_gadget_state(&mut harness.world, &ctx, &action).unwrap();
            let held = gadget_state(&harness.world, gear);
            assert_eq!(held, Some(GadgetState::DEFAULT), "{action:?}");
        }
    }

    #[test]
    fn set_interactable_sends_the_unchanged_state() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Disabled).unwrap();
        let sent = harness.sent::<GadgetStateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.gadget_state, GadgetState::GEAR_STOP);
        assert!(!sent[0].1.is_enable_interact);
    }

    #[test]
    fn turning_interact_on_tells_the_watchers_once() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let gadget_id = harness.world.get::<Gadget>(gear).unwrap().gadget_id;

        set_interactable(&mut harness.world, gear, Interactable::Disabled).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Enabled).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Enabled).unwrap();
        harness.settle();

        let enabled = InteractEnabled { gadget: gear, gadget_id };
        assert_eq!(harness.events::<InteractEnabled>(), [enabled]);
    }

    #[test]
    fn a_talk_state_change_notifies_the_viewers_once() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        set_talk_state(&mut harness.world, gear, 0).unwrap();
        set_talk_state(&mut harness.world, gear, 6800101).unwrap();
        set_talk_state(&mut harness.world, gear, 6800101).unwrap();
        let notify = GadgetTalkChangeNotify {
            gadget_entity_id: harness.entity_id(gear).raw(),
            cur_gadget_talk_state: 6800101,
            ..GadgetTalkChangeNotify::default()
        };

        assert_eq!(
            harness.sent::<GadgetTalkChangeNotify>(),
            [(Recipient::Players(vec![OWNER]), notify)]
        );
        assert_eq!(
            harness.world.get::<TalkState>(gear),
            Some(&TalkState(6800101))
        );
        let stray = harness.world.spawn_empty().id();
        let error = set_talk_state(&mut harness.world, stray, 1).unwrap_err();
        assert!(matches!(error, GadgetError::NotAGadget(_)));
    }

    #[test]
    fn revert_to_script_restores_state_and_refuses_a_worktop() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();
        set_state(&mut harness.world, gear, GadgetState::GEAR_START).unwrap();
        set_interactable(&mut harness.world, gear, Interactable::Disabled).unwrap();
        crate::interact::worktop::set_options(&mut harness.world, worktop, &[5]).unwrap();
        let held = harness.world.get::<Group>(group);
        let script = held.unwrap().script.clone();
        let reverted = [1, 2].map(|config| {
            let gadget = harness.gadget(group, config).unwrap();
            let entry = script
                .gadgets
                .iter()
                .find(|g| g.config_id.0 == config)
                .unwrap();

            revert_to_script(&mut harness.world, gadget, entry)
        });

        assert_eq!(reverted, [true, false]);
        assert_eq!(
            gadget_state(&harness.world, gear),
            Some(GadgetState::GEAR_STOP)
        );
        assert_eq!(
            harness.world.get::<Interactable>(gear),
            Some(&Interactable::Enabled)
        );
        let options = &harness.world.get::<Worktop>(worktop).unwrap().options;
        assert_eq!(options, &BTreeSet::from([5]));
    }

    #[test]
    fn a_suite_refresh_rebuilds_a_kept_worktop_with_its_script_options() {
        let (mut harness, group) = harness();
        let gear = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 2).unwrap();
        let worktop_id = harness.entity_id(worktop);
        crate::interact::worktop::set_options(&mut harness.world, worktop, &[5]).unwrap();
        harness.sent::<SceneEntityDisappearNotify>();

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        assert_eq!(harness.gadget(group, 1), Some(gear));
        assert!(harness.world.get_entity(worktop).is_err());
        assert_eq!(harness.log(), ["7 created 2"]);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [worktop_id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::REFRESH);
        let rebuilt = harness.gadget(group, 2).unwrap();
        let options = &harness.world.get::<Worktop>(rebuilt).unwrap().options;
        assert_eq!(options, &BTreeSet::from([9]));
    }

    #[test]
    fn a_suite_refresh_rebuilds_a_kept_gather_point_with_the_gather_row_flag() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {FLOWER}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, point_type = 1003 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let flower = harness.gadget(group, 1).unwrap();
        set_interactable(&mut harness.world, flower, Interactable::Enabled).unwrap();

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        assert!(harness.world.get_entity(flower).is_err());
        let rebuilt = harness.gadget(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<Interactable>(rebuilt),
            Some(&Interactable::Disabled)
        );
    }

    #[test]
    fn only_gears_common_chests_and_comp_less_gadgets_revert_in_place() {
        let entries = [
            format!("gadget_id = {GEAR}"),
            format!("gadget_id = {CHEST}"),
            format!("gadget_id = {CHEST}, boss_chest = {{ monster_config_id = 9, resin = 40 }}"),
            format!("gadget_id = {PLAIN}"),
            format!("gadget_id = {PLAIN}, interact_id = 1"),
            format!("gadget_id = {PLATFORM}"),
            format!("gadget_id = {FLOWER}, point_type = 1003"),
            format!("gadget_id = {VIEWPOINT}"),
            format!("gadget_id = {CHEST}, is_blossom_chest = true"),
            format!("gadget_id = {CHEST}, interact_id = 1"),
            format!("gadget_id = {PLAIN}, is_use_point_array = true"),
            format!("gadget_id = {PLAIN}, crucible_config = {{ progress_stage = {{ 0, 300 }} }}"),
            format!("gadget_id = {PLAIN}, interact_id = 0"),
            format!("gadget_id = {SHY_PLANT}"),
        ];
        let gadgets: Vec<String> = entries
            .iter()
            .zip(1..)
            .map(|(entry, config)| {
                format!(
                    "{{ config_id = {config}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
                     {entry} }}"
                )
            })
            .collect();
        let configs: Vec<String> = (1..=entries.len())
            .map(|config| config.to_string())
            .collect();
        let source = format!(
            "gadgets = {{ {} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ {} }}, rand_weight = 100 }} }}\n",
            gadgets.join(", "),
            configs.join(", ")
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let held = harness.world.get::<Group>(group);
        let script = held.unwrap().script.clone();

        let reverted: Vec<bool> = (1..)
            .take(entries.len())
            .map(|config| {
                let gadget = harness.gadget(group, config).unwrap();
                let entry = script.gadgets.iter().find(|g| g.config_id.0 == config);

                revert_to_script(&mut harness.world, gadget, entry.unwrap())
            })
            .collect();

        assert_eq!(
            reverted,
            [
                true, true, false, true, false, false, false, false, false, false, false, false,
                true, true
            ]
        );
    }

    #[test]
    fn a_gadget_named_by_a_gather_row_only_by_id_reverts_to_the_script_interact_flag() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {SHY_PLANT}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let plant = harness.gadget(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<Interactable>(plant),
            Some(&Interactable::Disabled)
        );

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        assert_eq!(harness.gadget(group, 1), Some(plant));
        assert_eq!(
            harness.world.get::<Interactable>(plant),
            Some(&Interactable::Enabled)
        );
    }

    #[test]
    fn a_state_change_on_a_missing_entity_is_an_error() {
        let (mut harness, _) = harness();
        let stray = harness.world.spawn_empty().id();
        let error = set_state(&mut harness.world, stray, 1).unwrap_err();
        assert!(matches!(error, GadgetError::NotAGadget(_)));
    }

    /// Config 6001 of group 7. None while `OPEN_SHEN_TEST_PACK` is unset.
    fn widget_harness(gadget_id: u32, state: u32) -> Option<(Harness, Entity)> {
        let data = test_pack(&HARNESS_AREAS)?;
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 6001, gadget_id = {gadget_id}, \
                  pos = {{ x = 150, y = 0, z = 150 }}, level = 1, state = {state} }},\n\
             }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"changed\", \
                  event = EventType.EVENT_GADGET_STATE_CHANGE, source = \"\", \
                  action = \"action_changed\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 6001 }}, triggers = {{ \"changed\" }}, \
               rand_weight = 100 }} }}\n\
             function action_changed(context, evt) \
               Record(context, evt.param1 .. \" \" .. evt.param2 .. \" \" .. evt.param3) end\n"
        );

        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let unit = harness.gadget(group, 6001).unwrap();
        harness.log();

        Some((harness, unit))
    }

    /// The gadget's `ability` instance and the local id of its `ChangeGadgetState` to `to`.
    fn widget_state_site(
        harness: &Harness,
        unit: Entity,
        ability: &str,
        to: u32,
    ) -> (InstancedAbilityId, i32) {
        let abilities = harness.world.get::<Abilities>(unit).unwrap();
        let instance = abilities
            .iter()
            .find(|instance| instance.config.name == ability)
            .expect("the gadget config grants the ability");
        let local_id = instance
            .config
            .sites
            .iter()
            .find_map(|(local_id, site)| match site {
                Site::Action(ConfigAction {
                    params: ActionParams::GadgetState(GadgetStateParams { state, .. }),
                    ..
                }) if *state == to => Some(local_id),
                _ => None,
            })
            .expect("the widget mixin changes the state");

        (instance.id, local_id)
    }

    fn widget_invoke(
        unit_id: u32,
        ability: InstancedAbilityId,
        local_id: i32,
    ) -> AbilityInvokeEntry {
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: ability.0,
            local_id,
            target_id: unit_id,
            ..AbilityInvokeEntryHead::default()
        };

        AbilityInvokeEntry {
            entity_id: unit_id,
            head: Some(head),
            ability_data: AbilityData::Raw {
                argument: AbilityInvokeArgument::ABILITY_NONE,
                origin: 0,
                bytes: Vec::new(),
            },
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..AbilityInvokeEntry::default()
        }
    }

    /// The gadget placed in state `from`, after its client runs the change of `ability` to `to`.
    fn touch(gadget_id: u32, ability: &str, from: u32, to: u32) -> Option<(Harness, Entity)> {
        let (mut harness, unit) = widget_harness(gadget_id, from)?;
        let (ability, local_id) = widget_state_site(&harness, unit, ability, to);
        let unit_id = harness.entity_id(unit).raw();
        let invokes = vec![widget_invoke(unit_id, ability, local_id)];
        let notify = AbilityInvocationsNotify { invokes, ..AbilityInvocationsNotify::default() };
        harness.notify(OWNER, notify);
        harness.settle();

        Some((harness, unit))
    }

    #[test]
    fn the_phlogiston_unit_widget_invoke_turns_it_to_201_and_raises_the_group_event_on_the_pack() {
        let ability = "SceneObj_Area_Nt_Property_Prop_PhlogistonBaseUnit";
        let Some((mut harness, unit)) = touch(70_331_102, ability, 202, 201) else {
            return;
        };

        assert_eq!(gadget_state(&harness.world, unit), Some(201));
        assert_eq!(harness.log(), ["7 201 6001 202"]);
    }

    #[test]
    fn the_fairy_lamp_hook_widget_invoke_turns_it_to_201_and_raises_the_group_event_on_the_pack() {
        let ability = "SceneObj_Area_Zd_Property_Ani_Prop_FairyLamp_HangingPoint_01";
        let Some((mut harness, unit)) = touch(73_154_190, ability, 0, 201) else {
            return;
        };

        assert_eq!(gadget_state(&harness.world, unit), Some(201));
        assert_eq!(harness.log(), ["7 201 6001 0"]);
    }

    #[test]
    fn the_moon_ship_chair_turns_it_to_901_on_sitting_and_201_on_standing_on_the_pack() {
        let ability = "SceneObj_Area_NK_Property_Prop_MoonShip_01_Ability";
        for (from, to) in [(201, 901), (901, 201)] {
            let Some((mut harness, unit)) = touch(73_112_062, ability, from, to) else {
                return;
            };

            assert_eq!(gadget_state(&harness.world, unit), Some(to));
            assert_eq!(harness.log(), [format!("7 {to} 6001 {from}")]);
        }
    }
}
