use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_world_gadget::{clear_scene_env_animals, enable_scene_env_animals};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "SwitchSceneEnvAnimal", switch_scene_env_animal)
}

/// Official -1 off the big world or past 2; 2 enables the spawner, 1 stops it, 0 also clears it.
fn switch_scene_env_animal(cx: &mut ScriptCx, kind: u32) -> Result<i64, ScriptError> {
    let scene = cx.frame.scene;
    let big_world = cx
        .world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| root.kind == SceneKind::BigWorld);
    if !big_world || kind > 2 {
        return Err(ScriptError::BadArgument {
            name: "type",
            message: format!("{kind} off the big world or past 2"),
        });
    }

    enable_scene_env_animals(cx.world, scene, kind == 2);
    if kind == 0 {
        clear_scene_env_animals(cx.world, scene);
    }

    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    fn group(body: &str) -> String {
        format!(
            "triggers = {{ {{ config_id = 100, name = \"call\", \
               event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    fn switch_all(kind: SceneKind) -> Vec<String> {
        let own = group(
            "for kind = 0, 3 do Record(context, ScriptLib.SwitchSceneEnvAnimal(context, kind)) end",
        );
        let mut harness = Harness::new(&[(7, own.as_str())]);
        let loaded = harness.load(7);
        let scene = harness.scene();
        harness.world.get_mut::<SceneRoot>(scene).unwrap().kind = kind;

        harness.notify(loaded);

        harness.log()
    }

    #[test]
    fn switch_scene_env_animal_takes_types_up_to_two_in_the_big_world_only() {
        assert_eq!(switch_all(SceneKind::BigWorld), ["0", "0", "0", "-1"]);
        assert_eq!(switch_all(SceneKind::Dungeon), ["-1", "-1", "-1", "-1"]);
    }
}
