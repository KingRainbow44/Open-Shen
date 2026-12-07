use mlua::{AnyUserData, Lua, Table};
use open_shen_types::{EntityId, GroupId, Uid};

/// Hidden `context` key holding the scoped host.
///
/// A nested call's new `context` copies it.
pub const HOST_KEY: &str = "__open_shen_host";

/// `None` reads as 0 in Lua.
///
/// Entity ids are version-neutral, never a client's shifted layout.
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

/// Borrows the host behind a `context` table.
///
/// Errors once the call that made it has returned.
pub fn host<C: 'static, R>(context: &Table, f: impl FnOnce(&mut C) -> R) -> mlua::Result<R> {
    context
        .raw_get::<AnyUserData>(HOST_KEY)?
        .borrow_mut_scoped(f)
}

/// The `context` table a call passes.
///
/// Bindings reach `host` through its hidden key.
pub fn context_table(lua: &Lua, fields: &ContextFields, host: AnyUserData) -> mlua::Result<Table> {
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
    use crate::vm::{ChunkKey, ENVS_REGISTRY, Vm, test_vm};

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
        ContextFields { group_id: GroupId(7), ..ContextFields::default() }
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
             seen = { context.uid, context.owner_uid, context.source_entity_id,\n\
                      context.target_entity_id, context.group_id, evt.type, evt.param1,\n\
                      evt.param2, evt.param3, evt.param4, evt.source_eid, evt.target_eid,\n\
                      evt.uid }\n\
             names = { evt.source_name, evt.param_str1 }\n\
             end",
        );
        let entity = |index| EntityId::new(EntityCategory::Monster, index).unwrap();
        let fields = ContextFields {
            uid: Some(Uid(3)),
            owner_uid: Some(Uid(4)),
            source_entity_id: Some(entity(5)),
            target_entity_id: Some(entity(6)),
            group_id: GroupId(7),
        };

        let event = ScriptEvent {
            event_type: 2,
            param1: 11,
            param2: 12,
            param3: 13,
            param4: 14,
            source_eid: Some(entity(15)),
            target_eid: Some(entity(16)),
            uid: Some(Uid(17)),
            source_name: "four".into(),
            param_str1: "x".into(),
        };

        vm.action(
            &KEY,
            "action_echo",
            &mut Recorder::default(),
            &fields,
            &event,
        )
        .unwrap();
        let envs: Table = vm.lua().named_registry_value(ENVS_REGISTRY).unwrap();
        let env: Table = envs.get(format!("{KEY:?}")).unwrap();
        let seen: Vec<i64> = env.get("seen").unwrap();
        let id = |index| i64::from(entity(index));
        assert_eq!(
            seen,
            [3, 4, id(5), id(6), 7, 2, 11, 12, 13, 14, id(15), id(16), 17]
        );
        let names: Vec<String> = env.get("names").unwrap();
        assert_eq!(names, ["four", "x"]);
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
