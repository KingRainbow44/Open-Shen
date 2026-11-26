use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::Lua;
use open_shen_lua::{
    ChunkKey, ContextFields, LuaError, SandboxSpec, ScriptCache, ScriptEvent, Vm, VmLimits,
};
use open_shen_types::{EntityId, GroupId, Uid};
use tracing::error;

use crate::consts::SANDBOX_TABLES;
use crate::error::GroupError;
use crate::group::{Group, GroupLife};
use crate::load::load_chunk;

/// The game's script inputs: the shared cache and the `[game.lua]` limits.
#[derive(Resource, Clone)]
pub struct ScriptInputs {
    pub cache: Arc<ScriptCache>,
    pub limits: VmLimits,
}

#[derive(Resource)]
pub struct ScriptVm(pub Vm);

/// The running trigger call; 053's bindings read it instead of the Lua `context` table.
#[derive(Resource, Clone, Debug)]
pub struct CurrentCall {
    pub scene: Entity,
    pub group: Entity,
    pub group_id: GroupId,
    pub uid: Option<Uid>,
    pub owner_uid: Uid,
    pub source_eid: Option<EntityId>,
    pub target_eid: Option<EntityId>,
    pub function: Arc<str>,
    /// The trigger whose condition or action runs, official `ScriptContext::trigger_wtr`.
    pub trigger: Arc<str>,
}

/// The running call's state, so a group loaded inside the call gets its chunk at once.
#[derive(Resource, Clone)]
pub(crate) struct RunningLua(pub Lua);

pub type VmInstaller = fn(&mut Vm) -> Result<(), LuaError>;

/// One installer per script crate, run in registration order on every new `Vm`.
#[derive(Resource, Default)]
pub struct VmInstallers(pub Vec<VmInstaller>);

/// A trigger call or `run_lua_call` holds `ScriptVm` out of the world until it returns.
pub fn lua_running(world: &World) -> bool {
    world.contains_resource::<RunningLua>()
}

/// Builds `ScriptVm` on first use; while a call holds it, nested use is `LuaRunning`.
pub(crate) fn ensure_vm(world: &mut World) -> Result<(), GroupError> {
    if world.contains_resource::<ScriptVm>() {
        return Ok(());
    }
    if lua_running(world) {
        return Err(GroupError::LuaRunning);
    }
    let inputs = world
        .get_resource::<ScriptInputs>()
        .cloned()
        .ok_or(GroupError::NoScriptInputs)?;
    let sandbox = SandboxSpec {
        constants: SANDBOX_TABLES.to_vec(),
    };
    let mut vm = Vm::new(inputs.cache, &sandbox, inputs.limits).map_err(GroupError::Vm)?;
    let installers = world
        .get_resource::<VmInstallers>()
        .map(|installers| installers.0.clone())
        .unwrap_or_default();
    for install in installers {
        if let Err(error) = install(&mut vm) {
            error!("a script VM installer failed: {error}");
        }
    }
    if let Err(error) = vm.seal_globals() {
        error!("ScriptLib and the installed tables stay writable: {error}");
    }
    let mut groups = world.query::<(Entity, &Group)>();
    let active: Vec<Entity> = groups
        .iter(world)
        .filter(|(_, group)| group.life == GroupLife::Active)
        .map(|(entity, _)| entity)
        .collect();
    world.insert_resource(ScriptVm(vm));
    for group in active {
        // 019 logs a failed load once per path.
        let _ = load_chunk(world, group);
    }
    Ok(())
}

/// Runs `f` on the world's `Vm`, building it first if needed.
pub(crate) fn with_vm<T>(world: &mut World, f: impl FnOnce(&mut Vm) -> T) -> Result<T, GroupError> {
    ensure_vm(world)?;
    Ok(f(&mut world.resource_mut::<ScriptVm>().0))
}

/// A call that is no trigger's (a gadget controller), marked running as a trigger call is.
pub fn run_lua_call<T>(
    world: &mut World,
    body: impl FnOnce(&mut Vm, &mut World) -> T,
) -> Result<T, GroupError> {
    ensure_vm(world)?;
    let lua = world.resource::<ScriptVm>().0.lua().clone();
    world.insert_resource(RunningLua(lua));
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope(|world, mut vm: Mut<ScriptVm>| body(&mut vm.0, world))
    }));
    world.remove_resource::<RunningLua>();

    Ok(result.unwrap_or_else(|payload| panic::resume_unwind(payload)))
}

/// One trigger's condition or action: the trigger it belongs to and the Lua function.
#[derive(Clone, Copy)]
pub(crate) struct TriggerCall<'a> {
    pub trigger: &'a str,
    pub function: &'a str,
}

pub(crate) fn call_condition(
    world: &mut World,
    group: Entity,
    target: TriggerCall,
    evt: &ScriptEvent,
) -> Result<bool, GroupError> {
    call(world, group, target, evt, |vm, key, world, context| {
        vm.condition(key, target.function, world, context, evt)
    })
}

pub(crate) fn call_action(
    world: &mut World,
    group: Entity,
    target: TriggerCall,
    evt: &ScriptEvent,
) -> Result<i64, GroupError> {
    call(world, group, target, evt, |vm, key, world, context| {
        vm.action(key, target.function, world, context, evt)
    })
}

fn call<T>(
    world: &mut World,
    group: Entity,
    target: TriggerCall,
    evt: &ScriptEvent,
    body: impl FnOnce(&mut Vm, &ChunkKey, &mut World, &ContextFields) -> Result<T, LuaError>,
) -> Result<T, GroupError> {
    ensure_vm(world)?;
    let (scene, group_id) = world
        .get::<Group>(group)
        .map(|held| (held.key.scene, held.key.group))
        .ok_or(GroupError::NotAGroup(group))?;
    let owner_uid = world.resource::<WorldOwner>().uid;
    world.insert_resource(CurrentCall {
        scene,
        group,
        group_id,
        uid: evt.uid,
        owner_uid,
        source_eid: evt.source_eid,
        target_eid: evt.target_eid,
        function: target.function.into(),
        trigger: target.trigger.into(),
    });
    let context = ContextFields {
        uid: evt.uid,
        owner_uid: Some(owner_uid),
        source_entity_id: evt.source_eid,
        target_entity_id: evt.target_eid,
        group_id,
    };
    let key = ChunkKey::Group(group_id);
    let lua = world.resource::<ScriptVm>().0.lua().clone();
    world.insert_resource(RunningLua(lua));
    // `resource_scope` puts the VM back on a panic, but `CurrentCall` would stay without this.
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        world.resource_scope(|world, mut vm: Mut<ScriptVm>| body(&mut vm.0, &key, world, &context))
    }));
    world.remove_resource::<CurrentCall>();
    world.remove_resource::<RunningLua>();
    let result = result.unwrap_or_else(|payload| panic::resume_unwind(payload));
    result.map_err(|error| GroupError::Lua(group_id, error))
}

/// The power-of-two throttle of `rust.md`, keyed by group and function.
#[derive(Resource, Default)]
pub(crate) struct ErrorThrottle(HashMap<(GroupId, String), u32>);

impl ErrorThrottle {
    /// The count so far when this failure should be logged.
    pub(crate) fn hit(&mut self, group: GroupId, function: &str) -> Option<u32> {
        let count = self.0.entry((group, function.to_owned())).or_default();
        *count += 1;
        (*count == 1 || count.is_power_of_two()).then_some(*count)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use open_shen_lua::ScriptEvent;
    use open_shen_types::Vec3;

    use super::*;
    use crate::consts::EventType;
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
triggers = {
    { config_id = 1, name = "ping", event = EventType.EVENT_LUA_NOTIFY, source = "", action = "action_ping", trigger_count = 0 },
    { config_id = 2, name = "boom", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_boom", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { triggers = { "ping", "boom" }, rand_weight = 100 } }
function action_ping(context, evt) Record(context, "ping") end
function action_boom(context, evt) error("boom") end
function action_spin(context, evt) while true do end end
"#;

    const PING: TriggerCall = TriggerCall {
        trigger: "ping",
        function: "action_ping",
    };

    fn harness(limits: VmLimits) -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            limits,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        (harness, group)
    }

    #[test]
    fn current_call_is_removed_after_a_failing_action() {
        let (mut harness, group) = harness(VmLimits::default());
        harness.raise(group, EventType::TimerEvent, ScriptEvent::default());
        assert!(!lua_running(&harness.world));
        assert!(harness.world.contains_resource::<ScriptVm>());
    }

    #[test]
    fn a_panic_inside_a_call_leaves_no_current_call_behind() {
        let (mut harness, group) = harness(VmLimits::default());
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            call(
                &mut harness.world,
                group,
                PING,
                &ScriptEvent::default(),
                |_, _, _, _| -> Result<(), LuaError> { panic!("a binding panicked") },
            )
        }));
        assert!(unwound.is_err());
        assert!(!lua_running(&harness.world));
        assert!(harness.world.contains_resource::<ScriptVm>());
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(harness.log(), ["7 ping"]);
    }

    #[test]
    fn vm_use_nested_in_a_call_fails_instead_of_building_a_second_vm() {
        let (mut harness, group) = harness(VmLimits::default());
        let nested = call(
            &mut harness.world,
            group,
            PING,
            &ScriptEvent::default(),
            |_, _, world, _| Ok(with_vm(world, |_| ())),
        )
        .unwrap();
        assert!(matches!(nested, Err(GroupError::LuaRunning)));
        assert!(!lua_running(&harness.world));
    }

    #[test]
    fn a_non_trigger_call_runs_marked_running_and_leaves_nothing_behind() {
        let (mut harness, _) = harness(VmLimits::default());
        let inside = run_lua_call(&mut harness.world, |vm, world| {
            (
                lua_running(world),
                vm.is_loaded(&ChunkKey::Group(GroupId(7))),
            )
        });
        assert_eq!(inside.unwrap(), (true, true));
        assert!(!lua_running(&harness.world));
        assert!(harness.world.contains_resource::<ScriptVm>());
    }

    #[test]
    fn a_non_trigger_call_inside_a_call_is_refused() {
        let (mut harness, group) = harness(VmLimits::default());
        let nested = call(
            &mut harness.world,
            group,
            PING,
            &ScriptEvent::default(),
            |_, _, world, _| Ok(run_lua_call(world, |_, _| ()).map(drop)),
        )
        .unwrap();
        assert!(matches!(nested, Err(GroupError::LuaRunning)));
    }

    #[test]
    fn a_panic_inside_a_non_trigger_call_leaves_lua_not_running() {
        let (mut harness, _) = harness(VmLimits::default());
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_lua_call(&mut harness.world, |_, _| panic!("a binding panicked"))
        }));
        assert!(unwound.is_err());
        assert!(!lua_running(&harness.world));
        assert!(harness.world.contains_resource::<ScriptVm>());
    }

    static INSTALLER_RAN: AtomicBool = AtomicBool::new(false);
    static CHUNK_SEEN_BY_INSTALLER: AtomicBool = AtomicBool::new(false);

    fn check_no_chunk(vm: &mut Vm) -> Result<(), LuaError> {
        INSTALLER_RAN.store(true, Ordering::Relaxed);
        let loaded = vm.is_loaded(&ChunkKey::Group(GroupId(7)));
        CHUNK_SEEN_BY_INSTALLER.store(loaded, Ordering::Relaxed);
        Ok(())
    }

    #[test]
    fn every_installer_runs_before_the_first_chunk_loads() {
        let (mut harness, group) = harness(VmLimits::default());
        harness.world.remove_resource::<ScriptVm>();
        harness
            .world
            .resource_mut::<VmInstallers>()
            .0
            .insert(0, check_no_chunk);
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert!(INSTALLER_RAN.load(Ordering::Relaxed));
        assert!(!CHUNK_SEEN_BY_INSTALLER.load(Ordering::Relaxed));
        assert_eq!(harness.log(), ["7 ping"]);
    }

    #[test]
    fn the_vm_takes_the_configured_limits() {
        let limits = VmLimits {
            instructions_per_call: 20_000,
            ..VmLimits::default()
        };
        let (mut harness, group) = harness(limits);
        let spin = TriggerCall {
            trigger: "spin",
            function: "action_spin",
        };
        let error = call_action(&mut harness.world, group, spin, &ScriptEvent::default());
        let Err(GroupError::Lua(_, LuaError::Budget { budget, .. })) = error else {
            panic!("{error:?}");
        };
        assert_eq!(budget, 20_000);
        assert!(!lua_running(&harness.world));
    }
}
