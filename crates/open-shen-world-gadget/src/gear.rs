use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{EntityPropNotify, PropValue, prop_value};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::error::GadgetError;
use crate::gadget::now_s;

/// Official `GearComp` minus its `misc.gear` json: only `ChangeGroupGadget` sets maxima and times.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gear {
    pub start_value: u32,
    pub stop_value: u32,
    /// No 7.2 `ConfigGadget` names `misc.gear.startValue`, so 0 until `ChangeGroupGadget`.
    pub max_start_value: u32,
    pub max_stop_value: u32,
    pub start_last_time: u32,
    pub stop_last_time: u32,
}

/// Official `GearComp::start`'s one-second timer; 053 runs the controller's `OnTimer` from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GearTicked {
    pub gadget: Entity,
    /// Unix seconds, official `now_ms / 1000`, the base of `StateBeginTime`.
    pub now_s: u32,
}

impl Event for GearTicked {}

const TICK_EVERY: Duration = Duration::from_secs(1);

/// Official `GearComp::start` at spawn: the timer lives as long as the gadget.
pub(crate) fn start(world: &mut World, gadget: Entity) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: TICK_EVERY,
        repeat: Repeat::Every(TICK_EVERY),
        owner: gadget,
        callback: tick,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("gear {gadget} never runs its controller's OnTimer: {error}");
    }
}

fn tick(world: &mut World, fired: Fired) {
    if world.get::<Gear>(fired.owner).is_none() {
        return;
    }
    let ticked = GearTicked {
        gadget: fired.owner,
        now_s: now_s(world),
    };
    emit(world, ticked);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearValue {
    Start,
    Stop,
}

/// Official `setStartValue` returns 1 for `Unchanged`, 0 for `Changed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearSet {
    Changed,
    Unchanged,
}

impl GearValue {
    /// Official `PROP_GEAR_START_VAL` and `PROP_GEAR_STOP_VAL`.
    const fn prop_type(self) -> u32 {
        match self {
            Self::Start => 2001,
            Self::Stop => 2002,
        }
    }
}

pub fn gear_value(world: &World, gadget: Entity, which: GearValue) -> Option<u32> {
    let gear = world.get::<Gear>(gadget)?;
    Some(match which {
        GearValue::Start => gear.start_value,
        GearValue::Stop => gear.stop_value,
    })
}

/// Official `setStartValue`: clamped to its maximum, `EntityPropNotify` to viewers on a change.
pub fn set_gear_value(
    world: &mut World,
    gadget: Entity,
    which: GearValue,
    value: u32,
) -> Result<GearSet, GadgetError> {
    let Some(mut held) = world.get_mut::<Gear>(gadget) else {
        return Err(GadgetError::NotAGear(gadget));
    };
    let gear: &mut Gear = &mut held;
    let (held, max) = match which {
        GearValue::Start => (&mut gear.start_value, gear.max_start_value),
        GearValue::Stop => (&mut gear.stop_value, gear.max_stop_value),
    };
    if *held == value {
        return Ok(GearSet::Unchanged);
    }
    *held = value.min(max);
    let stored = *held;

    notify_value(world, gadget, which, stored);
    Ok(GearSet::Changed)
}

/// Official `shouldBroadcast` sends both gear props to every viewer, not only the owner.
fn notify_value(world: &mut World, gadget: Entity, which: GearValue, value: u32) {
    let Some(in_scene) = world.get::<InScene>(gadget).copied() else {
        return;
    };
    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let prop = PropValue {
        r#type: which.prop_type(),
        val: value.into(),
        value: Some(prop_value::Value::Ival(value.into())),
        ..PropValue::default()
    };
    let notify = EntityPropNotify {
        entity_id: in_scene.id.raw(),
        prop_map: [(which.prop_type(), prop)].into(),
        ..EntityPropNotify::default()
    };
    send(world, Recipient::Players(viewers), notify);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{GEAR, Harness, OWNER, PLAIN};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn harness() -> (Harness, Entity, Entity) {
        let source = format!(
            "gadgets = {{\n\
               {{ config_id = 1, gadget_id = {GEAR}, pos = {{ x = 150, y = 0, z = 150 }}, \
                  level = 1 }},\n\
               {{ config_id = 2, gadget_id = {PLAIN}, pos = {{ x = 151, y = 0, z = 150 }}, \
                  level = 1 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gear = harness.gadget(group, 1).unwrap();
        let plain = harness.gadget(group, 2).unwrap();
        harness.sent::<EntityPropNotify>();
        (harness, gear, plain)
    }

    fn prop(prop_type: u32, value: i64) -> EntityPropNotify {
        let prop = PropValue {
            r#type: prop_type,
            val: value,
            value: Some(prop_value::Value::Ival(value)),
            ..PropValue::default()
        };
        EntityPropNotify {
            prop_map: [(prop_type, prop)].into(),
            ..EntityPropNotify::default()
        }
    }

    #[test]
    fn a_gear_type_gadget_gets_a_gear_with_zero_values() {
        let (harness, gear, plain) = harness();
        assert_eq!(harness.world.get::<Gear>(gear), Some(&Gear::default()));
        assert_eq!(harness.world.get::<Gear>(plain), None);
    }

    #[test]
    fn setting_a_gear_value_clamps_to_its_maximum_and_notifies_the_viewers() {
        let (mut harness, gear, _) = harness();
        harness.world.get_mut::<Gear>(gear).unwrap().max_start_value = 3;
        let id = harness.entity_id(gear).raw();

        let set = set_gear_value(&mut harness.world, gear, GearValue::Start, 5);
        assert_eq!(set.unwrap(), GearSet::Changed);
        assert_eq!(gear_value(&harness.world, gear, GearValue::Start), Some(3));
        let start = EntityPropNotify {
            entity_id: id,
            ..prop(2001, 3)
        };
        assert_eq!(
            harness.sent::<EntityPropNotify>(),
            [(Recipient::Players(vec![OWNER]), start)]
        );

        // Official compares before clamping, so 1 against 0 changes, then clamps to a 0 maximum.
        let set = set_gear_value(&mut harness.world, gear, GearValue::Stop, 1);
        assert_eq!(set.unwrap(), GearSet::Changed);
        assert_eq!(gear_value(&harness.world, gear, GearValue::Stop), Some(0));
        let stop = EntityPropNotify {
            entity_id: id,
            ..prop(2002, 0)
        };
        assert_eq!(
            harness.sent::<EntityPropNotify>(),
            [(Recipient::Players(vec![OWNER]), stop)]
        );
    }

    #[test]
    fn setting_the_current_gear_value_is_unchanged_and_sends_nothing() {
        let (mut harness, gear, _) = harness();
        let set = set_gear_value(&mut harness.world, gear, GearValue::Start, 0);
        assert_eq!(set.unwrap(), GearSet::Unchanged);
        assert!(harness.sent::<EntityPropNotify>().is_empty());
    }

    #[test]
    fn a_gear_ticks_every_second_from_its_spawn_with_unix_seconds() {
        let (mut harness, gear, _) = harness();
        let spawned_s = (harness.world.resource::<WallClock>().now().0 / 1000) as u32;
        harness.advance(Duration::from_secs(2));
        let ticks: Vec<GearTicked> = harness.events();
        let expected = [1, 2].map(|after| GearTicked {
            gadget: gear,
            now_s: spawned_s + after,
        });
        assert_eq!(ticks, expected);
    }

    #[test]
    fn a_gadget_without_a_gear_refuses_a_gear_value() {
        let (mut harness, _, plain) = harness();
        let error = set_gear_value(&mut harness.world, plain, GearValue::Stop, 1).unwrap_err();
        assert!(matches!(error, GadgetError::NotAGear(_)));
        assert_eq!(gear_value(&harness.world, plain, GearValue::Stop), None);
    }
}
