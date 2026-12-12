//! `script.call`: an existing `ScriptLib` function, run on the world's Vm with WIT Lua values.

use std::collections::HashMap;

use open_shen_ecs::prelude::{Entity, PlayerIndex, World, WorldOwner};
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_plugin_host::wit::script::{LuaTable, LuaValue, LuaValues};
use open_shen_plugin_host::wit::types::HostError;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::SceneRoot;

use super::reads::with_world;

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

    #[test]
    fn a_table_index_past_the_list_is_refused() {
        let sent = values(vec![LuaValue::Table(3)], Vec::new());

        assert!(to_lua(&Lua::new(), &sent).is_err());
    }
}
