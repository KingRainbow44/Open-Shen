use mlua::{AnyUserData, Lua, Table};
use open_shen_types::{EntityId, GroupId, Uid};

const HOST_KEY: &str = "__open_shen_host";

/// `None` is written to the Lua table as 0, which is what scripts compare against.
/// Entity ids go in as 003's version-neutral value, never a client version's shifted layout.
#[derive(Clone, Copy, Debug, Default)]
pub struct ContextFields {
    pub uid: Option<Uid>,
    pub owner_uid: Option<Uid>,
    pub source_entity_id: Option<EntityId>,
    pub target_entity_id: Option<EntityId>,
    pub group_id: GroupId,
}

#[derive(Clone, Debug, Default)]
pub struct ScriptEvent {
    /// Lua key `type`.
    pub event_type: i64,
    pub param1: i64,
    pub param2: i64,
    pub param3: i64,
    pub param4: i64,
    pub source_eid: Option<EntityId>,
    pub target_eid: Option<EntityId>,
    pub uid: Option<Uid>,
    pub source_name: String,
    pub param_str1: String,
}

/// Borrows the host behind a `context` table; errors once the call that made it has returned.
pub fn host<C: 'static, R>(context: &Table, f: impl FnOnce(&mut C) -> R) -> mlua::Result<R> {
    context
        .raw_get::<AnyUserData>(HOST_KEY)?
        .borrow_mut_scoped(f)
}

pub(crate) fn context_table(
    lua: &Lua,
    fields: &ContextFields,
    host: AnyUserData,
) -> mlua::Result<Table> {
    let context = lua.create_table()?;
    context.raw_set("uid", uid_value(fields.uid))?;
    context.raw_set("owner_uid", uid_value(fields.owner_uid))?;
    context.raw_set("source_entity_id", entity_value(fields.source_entity_id))?;
    context.raw_set("target_entity_id", entity_value(fields.target_entity_id))?;
    context.raw_set("group_id", fields.group_id.0)?;
    context.raw_set(HOST_KEY, host)?;
    Ok(context)
}

pub(crate) fn event_table(lua: &Lua, event: &ScriptEvent) -> mlua::Result<Table> {
    let evt = lua.create_table()?;
    evt.raw_set("type", event.event_type)?;
    evt.raw_set("param1", event.param1)?;
    evt.raw_set("param2", event.param2)?;
    evt.raw_set("param3", event.param3)?;
    evt.raw_set("param4", event.param4)?;
    evt.raw_set("source_eid", entity_value(event.source_eid))?;
    evt.raw_set("target_eid", entity_value(event.target_eid))?;
    evt.raw_set("uid", uid_value(event.uid))?;
    evt.raw_set("source_name", event.source_name.as_str())?;
    evt.raw_set("param_str1", event.param_str1.as_str())?;
    Ok(evt)
}

fn uid_value(uid: Option<Uid>) -> i64 {
    uid.map_or(0, |uid| i64::from(uid.0))
}

fn entity_value(id: Option<EntityId>) -> i64 {
    id.map_or(0, i64::from)
}

#[cfg(test)]
mod tests {
    use open_shen_types::EntityCategory;

    use super::*;
    use crate::LuaError;
    use crate::vm::{ChunkKey, Vm, test_vm};

    #[derive(Default)]
    struct Recorder {
        calls: u32,
    }

    const KEY: ChunkKey = ChunkKey::Group(GroupId(7));

    fn vm_with(source: &str) -> Vm {
        let mut vm = test_vm(&[("Scene/1/scene1_group7.lua", source)]);
        let probe = vm
            .lua()
            .create_function(|_, context: Table| {
                host(&context, |recorder: &mut Recorder| {
                    recorder.calls += 1;
                    recorder.calls
                })
            })
            .unwrap();
        vm.install_global("Probe", mlua::Value::Function(probe))
            .unwrap();
        vm.load_group(open_shen_types::SceneId(1), GroupId(7))
            .unwrap();
        vm
    }

    fn context() -> ContextFields {
        ContextFields {
            group_id: GroupId(7),
            ..ContextFields::default()
        }
    }

    fn act(vm: &mut Vm, function: &str, recorder: &mut Recorder, event: &ScriptEvent) -> i64 {
        vm.action(&KEY, function, recorder, &context(), event)
            .unwrap()
    }

    #[test]
    fn absent_context_ids_read_as_zero_in_lua() {
        let mut vm = vm_with(
            "function action_zero(context, evt)\n\
             if context.uid == 0 and context.owner_uid == 0 and context.source_entity_id == 0\n\
                and context.target_entity_id == 0 and evt.source_eid == 0 and evt.target_eid == 0\n\
                and evt.uid == 0 then return 1 end\n\
             return 2\n\
             end",
        );
        let result = act(
            &mut vm,
            "action_zero",
            &mut Recorder::default(),
            &ScriptEvent::default(),
        );
        assert_eq!(result, 1);
    }

    #[test]
    fn context_and_evt_fields_are_visible_to_the_script() {
        let mut vm = vm_with(
            "function action_echo(context, evt)\n\
             return context.uid * 1000000 + context.group_id * 1000 + evt.type * 100 \
                    + evt.param1 + evt.param2 + evt.param3 + evt.param4 \
                    + (evt.source_name == 'four' and 10 or 0) \
                    + (evt.param_str1 == 'x' and 20 or 0) \
                    + (evt.source_eid == context.source_entity_id and 40 or 0)\n\
             end",
        );
        let source = EntityId::new(EntityCategory::Monster, 5).unwrap();
        let fields = ContextFields {
            uid: Some(Uid(3)),
            source_entity_id: Some(source),
            group_id: GroupId(7),
            ..ContextFields::default()
        };
        let event = ScriptEvent {
            event_type: 2,
            param1: 1,
            param2: 1,
            param3: 1,
            param4: 1,
            source_eid: Some(source),
            source_name: "four".into(),
            param_str1: "x".into(),
            ..ScriptEvent::default()
        };
        let result = vm
            .action(
                &KEY,
                "action_echo",
                &mut Recorder::default(),
                &fields,
                &event,
            )
            .unwrap();
        assert_eq!(result, 3_000_000 + 7_000 + 200 + 4 + 10 + 20 + 40);
    }

    #[test]
    fn host_borrows_the_value_passed_to_the_call() {
        let mut vm = vm_with("function action_probe(context, evt) return Probe(context) end");
        let mut recorder = Recorder { calls: 41 };
        let result = act(
            &mut vm,
            "action_probe",
            &mut recorder,
            &ScriptEvent::default(),
        );
        assert_eq!(result, 42);
        assert_eq!(recorder.calls, 42);
    }

    #[test]
    fn a_context_kept_past_its_call_errors_when_used() {
        let mut vm = vm_with(
            "function action_keep(context, evt) kept = context; return Probe(context) end\n\
             function action_reuse(context, evt) return Probe(kept) end",
        );
        let mut recorder = Recorder::default();
        assert_eq!(
            act(
                &mut vm,
                "action_keep",
                &mut recorder,
                &ScriptEvent::default()
            ),
            1
        );
        let error = vm
            .action(
                &KEY,
                "action_reuse",
                &mut recorder,
                &context(),
                &ScriptEvent::default(),
            )
            .err()
            .unwrap();
        assert!(matches!(error, LuaError::Call { .. }), "{error}");
        assert_eq!(recorder.calls, 1);
    }
}
