pub(crate) mod ability;
pub(crate) mod exec;
pub(crate) mod gadget;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::ChunkKey;
use open_shen_lua::mlua::{self, Function, Lua, Table};
use open_shen_types::{EntityId, GroupId, Uid};
use open_shen_world_group::{CurrentCall, GroupError};

use crate::SCRIPT_LIB;
use crate::error::ScriptError;

/// What a binding acts on.
///
/// The Lua `context` table is never read, so scripts cannot redirect it.
#[derive(Clone, Debug)]
pub struct CallFrame {
    pub scene: Entity,
    pub group_id: GroupId,
    /// `None` for gadget controller calls outside a group.
    pub group: Option<Entity>,
    pub source: FrameSource,
    /// The player behind the event, when there is one.
    pub uid: Option<Uid>,
    /// The world owner.
    pub owner_uid: Uid,
    pub source_entity: Option<EntityId>,
    pub target_entity: Option<EntityId>,
    pub chunk: ChunkKey,
    pub function: Arc<str>,
    /// The trigger a trigger call runs.
    ///
    /// `None` in a nested call's fresh context.
    pub trigger: Option<Arc<str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSource {
    Trigger,
    Nested,
    /// A gadget controller call.
    Gadget(Entity),
    /// A monster controller call.
    Monster(Entity),
}

/// Frames this crate pushes.
///
/// Trigger calls live in `CurrentCall`.
#[derive(Resource, Debug, Default)]
pub struct CallStack(Vec<CallFrame>);

impl CallStack {
    pub const MAX_DEPTH: usize = 8;

    pub fn top(&self) -> Option<&CallFrame> {
        self.0.last()
    }

    pub(crate) fn depth(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn push(&mut self, frame: CallFrame) {
        self.0.push(frame);
    }

    pub(crate) fn pop(&mut self) {
        self.0.pop();
    }
}

/// The top of `CallStack`, else the running trigger call.
///
/// `None` outside any call.
pub fn current_frame(world: &World) -> Option<CallFrame> {
    if let Some(top) = world.get_resource::<CallStack>().and_then(CallStack::top) {
        return Some(top.clone());
    }
    let call = world.get_resource::<CurrentCall>()?;

    Some(CallFrame {
        scene: call.scene,
        group_id: call.group_id,
        group: Some(call.group),
        source: FrameSource::Trigger,
        uid: call.uid,
        owner_uid: call.owner_uid,
        source_entity: call.source_eid,
        target_entity: call.target_eid,
        chunk: ChunkKey::Group(call.group_id),
        function: call.function.clone(),
        trigger: Some(call.trigger.clone()),
    })
}

/// `ScriptLib.<name>` from outside Lua as the world owner in `scene`, called by `run`.
pub fn call_lib<R>(
    world: &mut World,
    scene: Entity,
    name: &str,
    run: impl FnOnce(&Lua, Function, Table) -> mlua::Result<R>,
) -> Result<R, ScriptError> {
    let frame = CallFrame {
        scene,
        group_id: GroupId(0),
        group: None,
        source: FrameSource::Nested,
        uid: None,
        owner_uid: world.resource::<WorldOwner>().uid,
        source_entity: None,
        target_entity: None,
        chunk: ChunkKey::Group(GroupId(0)),
        function: name.into(),
        trigger: None,
    };

    gadget::with_frame(world, frame, |vm, world, _, function, fields| {
        let called = vm.call_lib(SCRIPT_LIB, function, world, fields, run);
        called.map_err(|error| GroupError::Vm(error).into())
    })
}

#[cfg(test)]
mod tests {
    use open_shen_lua::mlua::Value;
    use open_shen_lua::{LuaError, Vm, host};
    use open_shen_world_group::{VmInstallers, variable};

    use super::*;
    use crate::testing::{Harness, Log, group_script};

    fn trigger_call(world: &mut World, group_id: u32) -> CurrentCall {
        CurrentCall {
            scene: world.spawn_empty().id(),
            group: world.spawn_empty().id(),
            group_id: GroupId(group_id),
            uid: Some(Uid(2)),
            owner_uid: Uid(1),
            source_eid: None,
            target_eid: None,
            function: "action_x".into(),
            trigger: "x".into(),
        }
    }

    #[test]
    fn a_binding_inside_a_trigger_reads_current_call() {
        let mut world = World::new();
        let call = trigger_call(&mut world, 7);
        world.insert_resource(call.clone());
        let frame = current_frame(&world).unwrap();
        assert_eq!(frame.scene, call.scene);
        assert_eq!(frame.group, Some(call.group));
        assert_eq!(frame.group_id, GroupId(7));
        assert_eq!((frame.uid, frame.owner_uid), (Some(Uid(2)), Uid(1)));
        assert_eq!(frame.source, FrameSource::Trigger);
        assert_eq!(frame.chunk, ChunkKey::Group(GroupId(7)));
        assert_eq!(&*frame.function, "action_x");
    }

    #[test]
    fn a_pushed_frame_wins_over_current_call() {
        let mut world = World::new();
        let call = trigger_call(&mut world, 7);
        world.insert_resource(call);
        let mut nested = current_frame(&world).unwrap();
        nested.group_id = GroupId(8);
        nested.source = FrameSource::Nested;
        let mut stack = CallStack::default();
        stack.push(nested);
        world.insert_resource(stack);
        assert_eq!(current_frame(&world).unwrap().group_id, GroupId(8));
        world.resource_mut::<CallStack>().pop();
        assert_eq!(current_frame(&world).unwrap().group_id, GroupId(7));
    }

    #[test]
    fn no_frame_outside_a_call() {
        let mut world = World::new();
        world.init_resource::<CallStack>();
        assert!(current_frame(&world).is_none());
    }

    #[test]
    fn a_binding_called_from_a_trigger_acts_on_the_trigger_group() {
        let set = group_script(
            &[("x", 0)],
            &[("EVENT_LUA_NOTIFY", "action_set")],
            "function action_set(context, evt) ScriptLib.SetGroupVariableValue(context, 'x', 5) end",
        );
        let idle = group_script(&[("x", 0)], &[], "");
        let mut harness = Harness::new(&[(7, &idle), (8, &set)]);
        let seven = harness.load(7);
        let eight = harness.load(8);
        harness.notify(eight);
        assert_eq!(variable(&harness.world, eight, "x"), Some(5));
        assert_eq!(variable(&harness.world, seven, "x"), Some(0));
    }

    #[test]
    fn call_lib_runs_a_binding_on_the_group_it_names() {
        let idle = group_script(&[("x", 0)], &[], "");
        let mut harness = Harness::new(&[(7, &idle)]);
        let group = harness.load(7);
        let scene = harness.scene;

        let set = call_lib(
            &mut harness.world,
            scene,
            "SetGroupVariableValueByGroup",
            |_, function, context| function.call::<i64>((context, "x", 5, 7)),
        );

        assert_eq!(set.unwrap(), 0);
        assert_eq!(variable(&harness.world, group, "x"), Some(5));
    }

    /// `CallLibInside(context)` logs whether `call_lib` ran from inside a Lua call.
    fn install_call_inside(vm: &mut Vm) -> Result<(), LuaError> {
        let inside = vm
            .lua()
            .create_function(|_, context: Table| {
                host(&context, |world: &mut World| {
                    let scene = world.spawn_empty().id();
                    let called = call_lib(world, scene, "GetContextGroupId", |_, function, cx| {
                        function.call::<i64>(cx)
                    });
                    let line = match called {
                        Err(ScriptError::Group(GroupError::LuaRunning)) => "refused",
                        _ => "ran",
                    };
                    world.resource_mut::<Log>().0.push(line.to_owned());
                })
            })
            .map_err(crate::install_error)?;

        vm.install_global("CallLibInside", Value::Function(inside))
    }

    #[test]
    fn call_lib_is_refused_while_lua_runs() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt) CallLibInside(context) end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        harness
            .world
            .resource_mut::<VmInstallers>()
            .0
            .push(install_call_inside);
        let group = harness.load(7);

        harness.notify(group);

        assert_eq!(harness.log(), ["refused"]);
    }

    #[test]
    fn events_raised_inside_an_action_run_after_it_returns() {
        let script = group_script(
            &[("x", 0)],
            &[
                ("EVENT_LUA_NOTIFY", "action_set"),
                ("EVENT_VARIABLE_CHANGE", "action_changed"),
            ],
            "function action_set(context, evt)\n\
                 ScriptLib.SetGroupVariableValue(context, 'x', 1)\n\
                 Record(context, 'after set')\n\
             end\n\
             function action_changed(context, evt) Record(context, 'changed') end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 after set", "7 changed"]);
    }
}
