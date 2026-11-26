use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GroupScript, ScriptEvent};
use open_shen_types::GroupId;

use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise};
use crate::group::Group;
use crate::timer::group_id_of;

/// Official `GroupVariableSetValueToEvent`: every `set_variable`, changed or not; never a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupVariableSet {
    pub group_id: GroupId,
    pub name: String,
    pub value: i64,
}

impl Event for GroupVariableSet {}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables(pub(crate) BTreeMap<String, i64>);

impl Variables {
    pub fn get(&self, name: &str) -> Option<i64> {
        self.0.get(name).copied()
    }

    pub fn to_map(&self) -> BTreeMap<String, i64> {
        self.0.clone()
    }

    /// Script values for every declared name the map does not hold yet.
    pub(crate) fn fill_defaults(&mut self, script: &GroupScript) {
        for variable in &script.variables {
            self.0
                .entry(variable.name.clone())
                .or_insert(variable.value);
        }
    }
}

pub fn variable(world: &World, group: Entity, name: &str) -> Option<i64> {
    world.get::<Variables>(group)?.get(name)
}

/// Official `VARIABLE_TYPE_LOGIC_STATE`: `None` for a name the script does not declare.
pub fn is_logic_state(world: &World, group: Entity, name: &str) -> Option<bool> {
    let variable = world
        .get::<Group>(group)?
        .script
        .variables
        .iter()
        .find(|variable| variable.name == name)?;
    Some(variable.variable_type == LOGIC_STATE)
}

const LOGIC_STATE: u32 = 1;

/// Raises `GroupVariableSet`, and `VARIABLE_CHANGE { name, param1: new, param2: old }` on every write.
pub fn set_variable(
    world: &mut World,
    group: Entity,
    name: &str,
    value: i64,
) -> Result<(), GroupError> {
    write(world, group, name, |_| value)?;
    let set = GroupVariableSet {
        group_id: group_id_of(world, group)?,
        name: name.to_owned(),
        value,
    };
    emit(world, set);
    Ok(())
}

pub fn change_variable(
    world: &mut World,
    group: Entity,
    name: &str,
    delta: i64,
) -> Result<i64, GroupError> {
    write(world, group, name, |old| old.saturating_add(delta))
}

fn write(
    world: &mut World,
    group: Entity,
    name: &str,
    value: impl FnOnce(i64) -> i64,
) -> Result<i64, GroupError> {
    let group_id = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .group;
    let no_such = || GroupError::NoSuchVariable {
        group: group_id,
        name: name.to_owned(),
    };
    let mut variables = world.get_mut::<Variables>(group).ok_or_else(no_such)?;
    let old = variables.get(name).ok_or_else(no_such)?;
    let new = value(old);
    if new != old {
        variables.0.insert(name.to_owned(), new);
    }
    let evt = ScriptEvent {
        source_name: name.to_owned(),
        param1: new,
        param2: old,
        ..ScriptEvent::default()
    };
    let changed = GroupEvent::new(EventType::VariableChange, GroupTarget::Group(group), evt);
    raise(world, changed);
    Ok(new)
}

/// `ScriptLib.CreateGroupVariable`: a runtime name, saved and refreshed like a declared one.
pub fn create_variable(
    world: &mut World,
    group: Entity,
    name: &str,
    value: i64,
) -> Result<(), GroupError> {
    let group_id = group_id_of(world, group)?;
    let mut variables = world
        .get_mut::<Variables>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    if variables.0.contains_key(name) {
        return Err(GroupError::VariableExists {
            group: group_id,
            name: name.to_owned(),
        });
    }
    variables.0.insert(name.to_owned(), value);

    Ok(())
}

/// Official `temp_variable_map_`: never saved, gone with the group entity.
#[derive(Component, Debug, Default)]
pub struct TempValues(BTreeMap<String, i32>);

pub fn temp_value(world: &World, group: Entity, name: &str) -> Option<i32> {
    world.get::<TempValues>(group)?.0.get(name).copied()
}

/// Refuses a declared variable's name; raises `VARIABLE_CHANGE` even when the value stays.
pub fn set_temp_value(
    world: &mut World,
    group: Entity,
    name: &str,
    value: i32,
) -> Result<(), GroupError> {
    let group_id = group_id_of(world, group)?;
    if variable(world, group, name).is_some() {
        return Err(GroupError::TempShadowsVariable {
            group: group_id,
            name: name.to_owned(),
        });
    }

    let mut temps = world
        .get_mut::<TempValues>(group)
        .ok_or(GroupError::NotAGroup(group))?;
    let old = temps.0.insert(name.to_owned(), value).unwrap_or_default();
    raise_temp_change(world, group, name, value, old);

    Ok(())
}

/// Saturating, as official `SAFE_ADD`; a name never set is an error.
pub fn change_temp_value(
    world: &mut World,
    group: Entity,
    name: &str,
    delta: i32,
) -> Result<(), GroupError> {
    let group_id = group_id_of(world, group)?;
    let never_set = || GroupError::NoSuchTempValue {
        group: group_id,
        name: name.to_owned(),
    };

    let mut temps = world.get_mut::<TempValues>(group).ok_or_else(never_set)?;
    let held = temps.0.get_mut(name).ok_or_else(never_set)?;
    let old = *held;
    *held = old.saturating_add(delta);
    let new = *held;
    raise_temp_change(world, group, name, new, old);

    Ok(())
}

fn raise_temp_change(world: &mut World, group: Entity, name: &str, new: i32, old: i32) {
    let evt = ScriptEvent {
        source_name: name.to_owned(),
        param1: new.into(),
        param2: old.into(),
        ..ScriptEvent::default()
    };
    let changed = GroupEvent::new(EventType::VariableChange, GroupTarget::Group(group), evt);
    raise(world, changed);
}

/// On a refresh or a load's `cleanBin`: script values back, `no_refresh` ones excepted.
pub(crate) fn reset_variables(world: &mut World, group: Entity) {
    let Some(script) = world.get::<Group>(group).map(|held| held.script.clone()) else {
        return;
    };
    let Some(mut variables) = world.get_mut::<Variables>(group) else {
        return;
    };
    for declared in script
        .variables
        .iter()
        .filter(|declared| !declared.no_refresh)
    {
        variables.0.insert(declared.name.clone(), declared.value);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
variables = { { config_id = 1, name = "x", value = 0 } }
triggers = {
    { config_id = 11, name = "changed", event = EventType.EVENT_VARIABLE_CHANGE, source = "x", condition = "condition_changed", action = "action_changed", trigger_count = 0 },
    { config_id = 12, name = "temp", event = EventType.EVENT_VARIABLE_CHANGE, source = "t", action = "action_temp", trigger_count = 0 },
    { config_id = 13, name = "equal", event = EventType.EVENT_VARIABLE_CHANGE, source = "x", condition = "condition_equal", action = "action_equal", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "changed", "temp", "equal" }, rand_weight = 100 } }
function action_temp(context, evt) Record(context, "temp " .. evt.param1 .. " " .. evt.param2) end
function condition_equal(context, evt) return evt.param1 == evt.param2 end
function action_equal(context, evt) Record(context, "equal " .. evt.source_name .. " " .. evt.param1) end
function condition_changed(context, evt) return evt.param1 == 3 and evt.param2 == 0 end
function action_changed(context, evt) Record(context, "changed " .. evt.source_name) end
"#;

    fn loaded() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        (harness, group)
    }

    #[test]
    fn an_equal_set_or_a_zero_change_still_raises_variable_change() {
        let (mut harness, group) = loaded();

        set_variable(&mut harness.world, group, "x", 0).unwrap();
        change_variable(&mut harness.world, group, "x", 0).unwrap();
        harness.settle();

        assert_eq!(harness.log(), ["7 equal x 0", "7 equal x 0"]);
    }

    #[test]
    fn every_set_tells_the_watchers_and_a_change_does_not() {
        let (mut harness, group) = loaded();

        set_variable(&mut harness.world, group, "x", 3).unwrap();
        set_variable(&mut harness.world, group, "x", 3).unwrap();
        change_variable(&mut harness.world, group, "x", 1).unwrap();
        harness.settle();

        let set = GroupVariableSet {
            group_id: GroupId(7),
            name: "x".to_owned(),
            value: 3,
        };
        assert_eq!(harness.events::<GroupVariableSet>(), [set.clone(), set]);
    }

    #[test]
    fn variable_change_carries_new_and_old_values() {
        let (mut harness, group) = loaded();
        assert_eq!(
            change_variable(&mut harness.world, group, "x", 3).unwrap(),
            3
        );
        harness.settle();
        assert_eq!(harness.log(), ["7 changed x"]);
        assert_eq!(variable(&harness.world, group, "x"), Some(3));
    }

    #[test]
    fn a_created_variable_is_written_like_a_declared_one_and_only_once() {
        let (mut harness, group) = loaded();
        create_variable(&mut harness.world, group, "made", 3).unwrap();
        assert_eq!(variable(&harness.world, group, "made"), Some(3));
        assert!(harness.world.resource::<SignalQueue>().is_empty());
        let again = create_variable(&mut harness.world, group, "made", 4).unwrap_err();
        assert!(
            matches!(again, GroupError::VariableExists { .. }),
            "{again}"
        );
        let declared = create_variable(&mut harness.world, group, "x", 4).unwrap_err();
        assert!(
            matches!(declared, GroupError::VariableExists { .. }),
            "{declared}"
        );
        set_variable(&mut harness.world, group, "made", 5).unwrap();
        assert_eq!(variable(&harness.world, group, "made"), Some(5));
    }

    #[test]
    fn a_temp_value_cannot_take_a_declared_variable_name() {
        let (mut harness, group) = loaded();
        let error = set_temp_value(&mut harness.world, group, "x", 1).unwrap_err();
        assert!(
            matches!(error, GroupError::TempShadowsVariable { .. }),
            "{error}"
        );
        assert_eq!(temp_value(&harness.world, group, "x"), None);
    }

    #[test]
    fn every_temp_write_raises_variable_change_even_when_equal() {
        let (mut harness, group) = loaded();
        set_temp_value(&mut harness.world, group, "t", 0).unwrap();
        set_temp_value(&mut harness.world, group, "t", 0).unwrap();
        change_temp_value(&mut harness.world, group, "t", 2).unwrap();
        assert_eq!(temp_value(&harness.world, group, "t"), Some(2));
        harness.settle();
        assert_eq!(harness.log(), ["7 temp 0 0", "7 temp 0 0", "7 temp 2 0"]);
    }

    #[test]
    fn changing_a_temp_value_saturates_and_needs_a_set_first() {
        let (mut harness, group) = loaded();
        let error = change_temp_value(&mut harness.world, group, "t", 1).unwrap_err();
        assert!(
            matches!(error, GroupError::NoSuchTempValue { .. }),
            "{error}"
        );
        set_temp_value(&mut harness.world, group, "t", i32::MAX - 1).unwrap();
        change_temp_value(&mut harness.world, group, "t", 5).unwrap();
        assert_eq!(temp_value(&harness.world, group, "t"), Some(i32::MAX));
    }

    #[test]
    fn an_undeclared_variable_is_an_error() {
        let (mut harness, group) = loaded();
        let error = set_variable(&mut harness.world, group, "y", 1).unwrap_err();
        assert!(
            matches!(error, GroupError::NoSuchVariable { .. }),
            "{error}"
        );
        assert_eq!(variable(&harness.world, group, "y"), None);
    }
}
