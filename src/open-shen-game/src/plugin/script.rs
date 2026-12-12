//! `ScriptLib` both ways: `script.call` runs the server's functions, `script.define` adds them.

use std::collections::{BTreeMap, HashMap};

use open_shen_ecs::prelude::{Entity, PlayerIndex, World, WorldOwner};
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_lua::{LuaError, Vm};
use open_shen_plugin_host::Registrations;
use open_shen_plugin_host::wit::script::{LuaTable, LuaValue, LuaValues, ScriptContext};
use open_shen_plugin_host::wit::types::HostError;
use open_shen_script::{ScriptCx, ScriptError};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::SceneRoot;

use super::GamePlugins;
use super::reads::{scene_of, with_world};
use super::world;

/// Tables a call may hand back, so a binding answering a huge table can't flood the plugin.
const RETURNED_TABLES: usize = 1024;

pub(super) fn call(name: &str, args: LuaValues) -> Result<LuaValues, HostError> {
    if open_shen_script::catalogue::entry(name).is_none() {
        return Err(HostError::InvalidArgument(format!(
            "ScriptLib has no `{name}`"
        )));
    }

    with_world(|world, _| {
        let scene =
            scene(world).ok_or_else(|| HostError::Unavailable("no scene is loaded".into()))?;
        let called = open_shen_script::call_lib(world, scene, name, |lua, function, context| {
            let args = to_lua(lua, &args)?;
            let returned: MultiValue = function.call((context, args))?;
            from_lua(returned)
        });

        called.map_err(|error| HostError::Failed(error.to_string()))
    })
}

/// Each `ScriptLib` name a plugin defined, with the plugin answering it.
pub(super) fn defined(registrations: &[Registrations]) -> BTreeMap<&'static str, usize> {
    let mut scripts = BTreeMap::new();
    for (plugin, registration) in registrations.iter().enumerate() {
        for name in registration.scripts() {
            // Leaked once per process start, since every `Vm` binds the name for good.
            let name: &'static str = Box::leak(name.clone().into_boxed_str());
            scripts.insert(name, plugin);
        }
    }

    scripts
}

/// Binds the names plugins defined into a world's `Vm`, after the server's own functions.
pub(super) fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let failed = |error: mlua::Error| LuaError::Runtime {
        path: "ScriptLib".into(),
        message: error.to_string(),
    };
    let lib = open_shen_script::script_lib(vm.lua()).map_err(failed)?;

    open_shen_script::bind_plugin_functions(vm.lua(), &lib, answer).map_err(failed)
}

/// Scene Lua calling `name`, answered by the plugin that defined it on this world task.
fn answer(
    lua: &Lua,
    cx: &mut ScriptCx,
    name: &'static str,
    args: MultiValue,
) -> Result<MultiValue, ScriptError> {
    let failed = |error: mlua::Error| ScriptError::Plugin(error.to_string());
    let args = from_lua(args).map_err(failed)?;
    let plugins = GamePlugins::of(cx.world)
        .ok_or_else(|| ScriptError::Plugin("this world runs no plugins".into()))?;
    let plugin = *plugins
        .scripts
        .get(name)
        .ok_or_else(|| ScriptError::Plugin(format!("no plugin defines {name}")))?;

    let context = ScriptContext {
        scene_id: scene_of(cx.world, cx.frame.scene).unwrap_or_default(),
        group_id: cx.frame.group_id.0,
        entity_id: cx.frame.source_entity.map(|id| id.raw()),
    };

    let answered = world::call(cx.world, plugin, |instance| {
        instance.on_script_call(name, context, &args)
    });

    let answered = answered
        .ok_or_else(|| ScriptError::Plugin(format!("the plugin defining {name} is mid-call")))?
        .map_err(|error| ScriptError::Plugin(error.to_string()))?
        .map_err(ScriptError::Plugin)?;

    to_lua(lua, &answered).map_err(failed)
}

/// The world owner's scene when it's loaded here, else any loaded one.
fn scene(world: &mut World) -> Option<Entity> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner);
    let presence = player.and_then(|player| world.get::<ScenePresence>(player));
    let wanted = presence.map(|presence| presence.scene_id);

    let mut scenes = world.query::<(Entity, &SceneRoot)>();
    let scenes: Vec<_> = scenes
        .iter(world)
        .map(|(scene, root)| (scene, root.id))
        .collect();
    let owners = scenes.iter().find(|(_, id)| Some(*id) == wanted);

    owners.or(scenes.first()).map(|(scene, _)| *scene)
}

/// Every table is made before any is filled, so a table may hold itself.
fn to_lua(lua: &Lua, values: &LuaValues) -> mlua::Result<MultiValue> {
    let tables = (0..values.tables.len())
        .map(|_| lua.create_table())
        .collect::<mlua::Result<Vec<Table>>>()?;
    let value = |value: &LuaValue| -> mlua::Result<Value> {
        Ok(match value {
            LuaValue::Nil => Value::Nil,
            LuaValue::Boolean(value) => Value::Boolean(*value),
            LuaValue::Integer(value) => Value::Integer(*value),
            LuaValue::Number(value) => Value::Number(*value),
            LuaValue::Text(text) => Value::String(lua.create_string(text)?),
            LuaValue::Table(index) => {
                let table = tables.get(*index as usize).ok_or_else(|| {
                    mlua::Error::runtime(format!("table {index} is not in the call's tables"))
                })?;
                Value::Table(table.clone())
            }
        })
    };

    for (table, LuaTable { entries }) in tables.iter().zip(&values.tables) {
        for (key, entry) in entries {
            table.raw_set(value(key)?, value(entry)?)?;
        }
    }

    values.values.iter().map(value).collect()
}

/// Functions and userdata come back as nil, and a table seen twice is listed once.
fn from_lua(returned: MultiValue) -> mlua::Result<LuaValues> {
    let mut out = LuaValues { values: Vec::new(), tables: Vec::new() };
    let mut seen = HashMap::new();
    let mut pending = Vec::new();

    let mut value =
        |value: Value, out: &mut LuaValues, pending: &mut Vec<Table>| -> mlua::Result<LuaValue> {
            Ok(match value {
                Value::Boolean(value) => LuaValue::Boolean(value),
                Value::Integer(value) => LuaValue::Integer(value),
                Value::Number(value) => LuaValue::Number(value),
                Value::String(text) => LuaValue::Text(text.to_string_lossy()),
                Value::Table(table) => {
                    let next = seen.len();
                    let index = *seen.entry(table.to_pointer()).or_insert(next);
                    if index == next {
                        if next == RETURNED_TABLES {
                            return Err(mlua::Error::runtime("the call answered too many tables"));
                        }
                        out.tables.push(LuaTable { entries: Vec::new() });
                        pending.push(table);
                    }
                    LuaValue::Table(index as u32)
                }
                _ => LuaValue::Nil,
            })
        };

    for returned in returned {
        let returned = value(returned, &mut out, &mut pending)?;
        out.values.push(returned);
    }

    let mut filled = 0;
    while let Some(table) = pending.get(filled).cloned() {
        let mut entries = Vec::new();
        for pair in table.pairs::<Value, Value>() {
            let (key, entry) = pair?;
            entries.push((
                value(key, &mut out, &mut pending)?,
                value(entry, &mut out, &mut pending)?,
            ));
        }
        out.tables[filled].entries = entries;
        filled += 1;
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(values: Vec<LuaValue>, tables: Vec<LuaTable>) -> LuaValues {
        LuaValues { values, tables }
    }

    fn through_lua(values: &LuaValues) -> LuaValues {
        let lua = Lua::new();

        from_lua(to_lua(&lua, values).unwrap()).unwrap()
    }

    #[test]
    fn plain_values_come_back_as_they_went() {
        let sent = values(
            vec![
                LuaValue::Nil,
                LuaValue::Boolean(true),
                LuaValue::Integer(-3),
                LuaValue::Number(1.5),
                LuaValue::Text("group".into()),
            ],
            Vec::new(),
        );

        let back = through_lua(&sent);

        assert_eq!(format!("{back:?}"), format!("{sent:?}"));
    }

    #[test]
    fn a_table_holding_itself_comes_back_as_one_table() {
        let looped = LuaTable {
            entries: vec![
                (LuaValue::Text("config_id".into()), LuaValue::Integer(7)),
                (LuaValue::Text("self".into()), LuaValue::Table(0)),
            ],
        };
        let sent = values(vec![LuaValue::Table(0), LuaValue::Table(0)], vec![looped]);

        let back = through_lua(&sent);

        assert_eq!(back.values.len(), 2);
        assert_eq!(back.tables.len(), 1);
        assert!(
            back.values
                .iter()
                .all(|value| matches!(value, LuaValue::Table(0)))
        );
        assert_eq!(back.tables[0].entries.len(), 2);
    }

    #[test]
    fn a_name_outside_the_catalogue_is_refused_before_any_world_is_read() {
        let empty = values(Vec::new(), Vec::new());

        let called = call("GiveEveryoneMora", empty);

        assert!(matches!(called, Err(HostError::InvalidArgument(_))));
    }

    #[test]
    fn the_owners_scene_is_chosen_over_any_other_loaded_one() {
        use open_shen_ecs::prelude::{WorldKind, spawn_player};
        use open_shen_types::{SceneId, Uid};
        use open_shen_world_scene::kind::SceneKind;

        let mut world = World::new();
        let owner = Uid(10_001);
        world.insert_resource(WorldOwner { uid: owner, kind: WorldKind::Big });
        world.init_resource::<PlayerIndex>();
        let root = |id| SceneRoot { id: SceneId(id), kind: SceneKind::BigWorld, owner };
        let first = world.spawn(root(3)).id();
        let owners = world.spawn(root(5)).id();
        assert_eq!(scene(&mut world), Some(first));

        let player = spawn_player(&mut world, owner).unwrap();
        let presence = ScenePresence {
            scene: owners,
            scene_id: SceneId(5),
            kind: SceneKind::BigWorld,
        };
        world.entity_mut(player).insert(presence);

        assert_eq!(scene(&mut world), Some(owners));
    }

    mod defined {
        use open_shen_ecs::prelude::{PLUGIN_API, Plugin};
        use open_shen_lua::{ScriptCache, VmLimits};
        use open_shen_plugin_host::LoadError;
        use open_shen_types::{SceneId, Uid};
        use open_shen_world_group::ScriptInputs;
        use open_shen_world_scene::kind::SceneKind;

        use super::*;
        use crate::plugin::testing::{Fixtures, world};

        const DEFINE: &str = "script.define.*";
        const SCRIPTS: Plugin = Plugin {
            name: "test-scripts",
            api: PLUGIN_API,
            build: |r| {
                r.add(open_shen_script::PLUGIN);
            },
        };

        /// Plugin `id` defining each name in the comma list `names`.
        fn defining(fixtures: Fixtures, id: &str, names: &str) -> Fixtures {
            fixtures
                .add(id, "script_define", &[DEFINE], 0)
                .configured(id, names)
        }

        #[test]
        fn scene_lua_calling_a_defined_name_reaches_its_plugin() {
            let fixtures = defining(Fixtures::new("script-define"), "summer", "PluginSum");
            let (mut world, _) = world(&fixtures.load(), SCRIPTS);
            let cache = ScriptCache::preload(Vec::new());
            world.insert_resource(ScriptInputs { cache, limits: VmLimits::default() });
            let root = SceneRoot {
                id: SceneId(3),
                kind: SceneKind::BigWorld,
                owner: Uid(10_001),
            };
            let scene = world.spawn(root).id();

            let answered =
                open_shen_script::call_lib(&mut world, scene, "PluginSum", |_, f, cx| {
                    f.call::<(i64, i64)>((cx, 2, 3))
                });

            assert_eq!(answered.unwrap(), (5, 0));
        }

        #[test]
        fn a_name_the_server_binds_refuses_its_plugin() {
            let fixtures = Fixtures::new("script-reserved").add("noop", "noop", &[], 0);
            let fixtures = defining(fixtures, "shadow", "PrintContextLog");

            let plugins = fixtures.load();

            assert_eq!(plugins.host.plugins().len(), 1);
            assert!(matches!(
                plugins.host.failed(),
                [(_, LoadError::ReservedScript(_))]
            ));
            assert!(plugins.scripts.is_empty());
        }

        #[test]
        fn a_name_two_plugins_define_refuses_both() {
            let fixtures = Fixtures::new("script-shared").add("noop", "noop", &[], 0);
            let fixtures = defining(fixtures, "first", "PluginTwice");
            let fixtures = defining(fixtures, "second", "PluginTwice");

            let plugins = fixtures.load();

            assert_eq!(plugins.host.plugins().len(), 1);
            assert_eq!(plugins.host.failed().len(), 2);
            assert!(plugins.scripts.is_empty());
        }
    }

    #[test]
    fn a_table_index_past_the_list_is_refused() {
        let sent = values(vec![LuaValue::Table(3)], Vec::new());

        assert!(to_lua(&Lua::new(), &sent).is_err());
    }
}
