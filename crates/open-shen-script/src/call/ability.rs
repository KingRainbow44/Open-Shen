//! Runs the Lua an ability call names: its scripts and contexts, one call per script.

use open_shen_ecs::prelude::*;
use open_shen_lua::{CallArg, ChunkKey};
use open_shen_resources::LuaCallType;
use open_shen_types::{GroupId, Uid};
use open_shen_world_ability::exec::lua::{AbilityLuaCall, LuaCallSrc, UnscriptedLuaCall};
use open_shen_world_group::scripts::vm::ScriptVm;
use open_shen_world_group::{cur_play_groups, find_group, find_or_load_group, level_bank_groups};
use open_shen_world_scene::ids::entity_by_id;
use tracing::debug;

use crate::call::gadget::{CallIds, GadgetCall, gadget_frame, run_controller, with_frame};
use crate::call::{CallFrame, FrameSource};
use crate::error::ScriptError;

/// One script an ability's Lua call resolves to, with its `context.uid`.
enum Script {
    Gadget(GadgetCall),
    Group {
        group: Entity,
        group_id: GroupId,
        uid: Option<Uid>,
    },
}

/// Runs `function(context, params...)` on every script the call type names.
///
/// A function none of them defines is raised as `UnscriptedLuaCall`. Other misses only log.
pub(crate) fn execute(world: &mut World, call: AbilityLuaCall) {
    let scripts = scripts(world, &call);
    if scripts.is_empty() {
        debug!(
            "ability lua call {:?} has no script to run {}",
            call.call_type, call.function
        );
        emit(world, UnscriptedLuaCall(call));
        return;
    }

    let mut args: Vec<CallArg> = call.params[..call.param_num.min(3) as usize]
        .iter()
        .map(|&param| CallArg::Float(param))
        .collect();
    if !call.param_table.is_empty() {
        args.push(CallArg::Table(call.param_table.clone()));
    }
    let ids = CallIds {
        source: Some(call.source_id),
        target: call.target_id,
    };

    let mut defined = false;
    for script in scripts {
        let ran = match script {
            Script::Gadget(gadget) => {
                let frame = gadget_frame(world, &gadget, &call.function, ids);
                run_controller(world, &gadget, frame, &args)
            }
            Script::Group { group, group_id, uid } => {
                run_group(world, &call, group, group_id, uid, &args)
            }
        };
        defined |= !matches!(ran, Ok(None));
        match ran {
            Ok(Some(0)) => {}
            Ok(Some(returned)) => debug!("{} returned {returned}", call.function),
            Ok(None) => debug!("ability lua call has no function {}", call.function),
            Err(error) => debug!("ability lua call {} not run: {error}", call.function),
        }
    }

    if !defined {
        emit(world, UnscriptedLuaCall(call));
    }
}

/// The scripts of the call type.
///
/// Only the types that read `src` need one.
fn scripts(world: &mut World, call: &AbilityLuaCall) -> Vec<Script> {
    match call.call_type {
        LuaCallType::Gadget | LuaCallType::OwnerGadget => {
            let Some(src) = &call.src else {
                return Vec::new();
            };

            gadget_script(world, call, src).into_iter().collect()
        }
        LuaCallType::FromGroup | LuaCallType::OwnerFromGroup => {
            let Some(src) = &call.src else {
                return Vec::new();
            };
            let group = source_group(world, call.scene, src);

            group_scripts(group.into_iter().collect(), call.uid)
        }
        LuaCallType::SpecificGroup => {
            let ids = call.call_param_list.iter().map(|&id| GroupId(id));
            group_scripts(loaded_groups(world, call.scene, ids), call.uid)
        }
        LuaCallType::AbilityGroupSourceGroup => {
            if call.src.is_none() {
                return Vec::new();
            }
            let groups = loaded_groups(world, call.scene, call.source_group);

            group_scripts(groups, call.uid)
        }
        // Logs "[GALLERY] src_ptr is null" and runs nothing.
        LuaCallType::CurGalleryControlGroup => {
            let Some(src) = &call.src else {
                return Vec::new();
            };
            let own = src.config.map(|config| config.group);
            let groups = cur_play_groups(world, call.scene, call.call_type, own);

            group_scripts(groups, src.owner_uid)
        }
        LuaCallType::CurScenePlay | LuaCallType::CurChallengeGroup => {
            let groups = cur_play_groups(world, call.scene, call.call_type, None);
            group_scripts(groups, call.uid)
        }
        LuaCallType::LevelBankZoneContainsGroup => {
            let mut groups = level_bank_groups(world, call.scene);
            let vm = &world.resource::<ScriptVm>().0;
            groups.retain(|(id, _)| vm.has_function(&ChunkKey::Group(*id), &call.function));

            group_scripts(groups, call.uid)
        }
        LuaCallType::CurRogueBossGroup | LuaCallType::Other => Vec::new(),
    }
}

/// The controller its `GadgetController` row names, if any.
fn gadget_script(world: &World, call: &AbilityLuaCall, src: &LuaCallSrc) -> Option<Script> {
    let gadget_id = src.gadget_id?;
    let data = &world.resource::<GameData>().0;
    let controller = data.gadget().controllers.get(gadget_id)?.controller()?;

    let gadget = GadgetCall {
        gadget: entity_by_id(world, call.scene, src.entity_id).unwrap_or(Entity::PLACEHOLDER),
        scene: call.scene,
        group: source_group(world, call.scene, src).map(|(group_id, group)| (group, group_id)),
        uid: call.uid,
        controller: controller.into(),
    };

    Some(Script::Gadget(gadget))
}

/// The source's group.
///
/// None once the group is gone.
fn source_group(world: &World, scene: Entity, src: &LuaCallSrc) -> Option<(GroupId, Entity)> {
    let group_id = src.config?.group;
    Some((group_id, find_group(world, scene, group_id)?))
}

/// Finds each id's group, loading a registered group not yet loaded.
fn loaded_groups(
    world: &mut World,
    scene: Entity,
    ids: impl IntoIterator<Item = GroupId>,
) -> Vec<(GroupId, Entity)> {
    ids.into_iter()
        .filter_map(|group_id| Some((group_id, find_or_load_group(world, scene, group_id)?)))
        .collect()
}

fn group_scripts(groups: Vec<(GroupId, Entity)>, uid: Option<Uid>) -> Vec<Script> {
    groups
        .into_iter()
        .map(|(group_id, group)| Script::Group { group, group_id, uid })
        .collect()
}

/// Runs a group's script.
///
/// `None` without the function.
fn run_group(
    world: &mut World,
    call: &AbilityLuaCall,
    group: Entity,
    group_id: GroupId,
    uid: Option<Uid>,
    args: &[CallArg],
) -> Result<Option<i64>, ScriptError> {
    let frame = CallFrame {
        scene: call.scene,
        group_id,
        group: Some(group),
        source: FrameSource::Trigger,
        uid,
        owner_uid: world.resource::<WorldOwner>().uid,
        source_entity: Some(call.source_id),
        target_entity: call.target_id,
        chunk: ChunkKey::Group(group_id),
        function: call.function.as_str().into(),
        trigger: None,
    };

    with_frame(world, frame, |vm, world, key, function, fields| {
        if !vm.has_function(key, function) {
            return Ok(None);
        }
        match vm.call_with_args(key, function, world, fields, args) {
            Ok(returned) => Ok(Some(returned)),
            Err(error) => {
                debug!("{function} of group {group_id:?} failed: {error}");
                Ok(Some(0))
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_resources::{GadgetControllerRow, GadgetTables, Table};
    use open_shen_types::{ConfigId, EntityId, GadgetId, Vec3};
    use open_shen_world_group::CurPlayGroups;
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex, begin};
    use open_shen_world_scene::aoi::activate_view;
    use open_shen_world_scene::entity::{ConfigRef, despawn_entities};
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::call::CallStack;
    use crate::testing::{Harness, MEET, OWNER, group_script};

    const PROBE: GadgetId = GadgetId(70_900_001);

    const CONTROLLER: &str = "\
function OnAbility(context, a, b)
    Record(context, a .. ' ' .. b .. ' ' .. context.source_entity_id .. ' '
        .. context.target_entity_id .. ' ' .. context.uid)
end
function Notify(context)
    Record(context, ScriptLib.GadgetLuaNotifyGroup(context, 1, 2, 3))
end
";

    fn harness() -> (Harness, Entity) {
        let seven = group_script(
            &[],
            &[],
            "function OnAbility(context, a)\n\
                 Record(context, 'group ' .. a .. ' ' .. context.uid)\n\
             end",
        );
        let eight = group_script(
            &[],
            &[],
            "function OnAbility(context, a)\n\
                 Record(context, 'eight ' .. a)\n\
             end\n\
             function Place(context, at)\n\
                 Record(context, at.posX .. ' ' .. at.CreateType)\n\
             end",
        );
        let mut harness =
            Harness::with_controllers(&[(7, &seven), (8, &eight)], &[("probe", CONTROLLER)]);
        let row = GadgetControllerRow {
            gadget_id: PROBE,
            server_controller: "probe".to_owned(),
        };

        let controllers = Table::from_rows("Server/GadgetController.json", vec![row]).unwrap();
        harness.set_gadget_tables(GadgetTables { controllers, ..GadgetTables::default() });
        harness.load(7);
        let gadget = harness.gadget();

        (harness, gadget)
    }

    fn call(harness: &Harness, gadget: Entity, call_type: LuaCallType) -> AbilityLuaCall {
        let entity_id = harness.world.get::<InScene>(gadget).unwrap().id;
        let src = LuaCallSrc {
            entity_id,
            config: Some(ConfigRef { group: GroupId(7), config: ConfigId(1) }),
            gadget_id: Some(PROBE),
            owner_uid: None,
        };

        AbilityLuaCall {
            call_type,
            scene: harness.scene,
            src: Some(src),
            source_id: EntityId::from_raw(11),
            target_id: Some(EntityId::from_raw(12)),
            ability: None,
            source_group: None,
            function: "OnAbility".to_owned(),
            params: [2.5, 4.5, 9.0],
            param_num: 2,
            param_table: BTreeMap::new(),
            call_param_list: vec![8],
            uid: Some(Uid(OWNER.0)),
        }
    }

    #[test]
    fn a_gadget_call_runs_the_controller_with_its_params_and_ids() {
        let (mut harness, gadget) = harness();
        let call = call(&harness, gadget, LuaCallType::Gadget);

        execute(&mut harness.world, call);

        let uid = OWNER.0;
        assert_eq!(harness.log(), [format!("7 2.5 4.5 11 12 {uid}")]);
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn a_level_bank_call_runs_every_loaded_group_that_defines_it() {
        let (mut harness, gadget) = harness();
        let bank = call(&harness, gadget, LuaCallType::LevelBankZoneContainsGroup);

        execute(&mut harness.world, bank.clone());
        let uid = OWNER.0;
        assert_eq!(harness.log(), [format!("7 group 2.5 {uid}")]);

        harness.load(8);
        execute(&mut harness.world, bank.clone());
        assert_eq!(
            harness.log(),
            [format!("7 group 2.5 {uid}"), "8 eight 2.5".to_owned()]
        );

        let missing = AbilityLuaCall { function: "Missing".to_owned(), ..bank };
        execute(&mut harness.world, missing.clone());
        assert!(harness.log().is_empty());
        assert_eq!(harness.unscripted(), [UnscriptedLuaCall(missing)]);
    }

    #[test]
    fn only_a_call_no_script_defines_is_raised_as_unscripted() {
        let (mut harness, gadget) = harness();
        let scripted = call(&harness, gadget, LuaCallType::FromGroup);
        let unscripted = AbilityLuaCall { function: "Missing".to_owned(), ..scripted.clone() };

        execute(&mut harness.world, scripted);
        execute(&mut harness.world, unscripted.clone());

        assert_eq!(harness.unscripted(), [UnscriptedLuaCall(unscripted)]);
    }

    #[test]
    fn a_gadget_call_still_runs_once_its_source_is_despawned() {
        let (mut harness, gadget) = harness();
        let call = AbilityLuaCall {
            function: "Notify".to_owned(),
            ..call(&harness, gadget, LuaCallType::OwnerGadget)
        };

        despawn_entities(&mut harness.world, &[gadget], MEET);

        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["7 -1"]);
    }

    #[test]
    fn a_gadget_call_without_a_controller_runs_nothing() {
        let (mut harness, gadget) = harness();
        let mut call = call(&harness, gadget, LuaCallType::Gadget);
        call.src = call.src.map(|src| LuaCallSrc { gadget_id: None, ..src });

        execute(&mut harness.world, call);

        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_from_group_call_runs_the_sources_group_function() {
        let (mut harness, gadget) = harness();
        let call = call(&harness, gadget, LuaCallType::FromGroup);
        execute(&mut harness.world, call);

        assert_eq!(harness.log(), [format!("7 group 2.5 {}", OWNER.0)]);
    }

    #[test]
    fn a_specific_group_call_loads_and_runs_each_listed_group() {
        let (mut harness, gadget) = harness();
        let call = call(&harness, gadget, LuaCallType::SpecificGroup);

        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["8 eight 2.5"]);
        assert!(find_group(&harness.world, harness.scene, GroupId(8)).is_some());
    }

    #[test]
    fn an_ability_group_source_group_call_loads_and_runs_the_marked_group() {
        let (mut harness, gadget) = harness();
        let call = AbilityLuaCall {
            source_group: Some(GroupId(8)),
            ..call(&harness, gadget, LuaCallType::AbilityGroupSourceGroup)
        };

        let unmarked = call.clone();

        execute(&mut harness.world, call);
        assert_eq!(harness.log(), ["8 eight 2.5"]);

        let unmarked = AbilityLuaCall { source_group: None, ..unmarked };
        execute(&mut harness.world, unmarked);
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_call_type_whose_feature_is_not_built_runs_nothing() {
        let (mut harness, gadget) = harness();
        let call = call(&harness, gadget, LuaCallType::CurRogueBossGroup);
        execute(&mut harness.world, call);

        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_cur_gallery_control_group_call_runs_each_control_group_as_the_source_owner() {
        let (mut harness, gadget) = harness();
        harness.world.insert_resource(CurPlayGroups {
            gallery_control: Some(|_, _, _| [GroupId(8), GroupId(7)].into()),
            scene_play: None,
        });

        let mut call = call(&harness, gadget, LuaCallType::CurGalleryControlGroup);
        call.src = call
            .src
            .map(|src| LuaCallSrc { owner_uid: Some(Uid(42)), ..src });

        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["7 group 2.5 42", "8 eight 2.5"]);
    }

    #[test]
    fn a_cur_scene_play_call_runs_each_battle_group_as_the_sender() {
        let (mut harness, gadget) = harness();
        harness.world.insert_resource(CurPlayGroups {
            gallery_control: None,
            scene_play: Some(|_, _| [GroupId(7)].into()),
        });

        let call = AbilityLuaCall {
            uid: Some(Uid(42)),
            ..call(&harness, gadget, LuaCallType::CurScenePlay)
        };

        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["7 group 2.5 42"]);
    }

    #[test]
    fn a_call_without_a_src_runs_only_the_types_that_never_read_it() {
        let (mut harness, gadget) = harness();
        harness.world.insert_resource(CurPlayGroups {
            gallery_control: Some(|_, _, _| [GroupId(8)].into()),
            scene_play: Some(|_, _| [GroupId(8)].into()),
        });

        let without_src =
            |call_type| AbilityLuaCall { src: None, ..call(&harness, gadget, call_type) };
        let calls = [
            LuaCallType::Gadget,
            LuaCallType::FromGroup,
            LuaCallType::CurGalleryControlGroup,
            LuaCallType::SpecificGroup,
            LuaCallType::CurScenePlay,
        ]
        .map(without_src);

        for call in calls {
            execute(&mut harness.world, call);
        }

        assert_eq!(harness.log(), ["8 eight 2.5", "8 eight 2.5"]);
    }

    #[test]
    fn a_cur_play_call_without_its_hook_runs_nothing() {
        let (mut harness, gadget) = harness();
        let gallery = call(&harness, gadget, LuaCallType::CurGalleryControlGroup);
        let scene_play = call(&harness, gadget, LuaCallType::CurScenePlay);

        execute(&mut harness.world, gallery);
        execute(&mut harness.world, scene_play);

        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_call_with_named_params_passes_them_as_one_table() {
        let (mut harness, gadget) = harness();
        let table = [("CreateType".to_owned(), 7.5), ("posX".to_owned(), 1.5)];
        let call = AbilityLuaCall {
            function: "Place".to_owned(),
            param_num: 0,
            param_table: table.into(),
            ..call(&harness, gadget, LuaCallType::SpecificGroup)
        };

        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["8 1.5 7.5"]);
    }

    #[test]
    fn a_cur_challenge_group_call_runs_the_groups_the_owner_watches_as_the_sender() {
        let script = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { monsters = { 1 }, rand_weight = 100 } }
function OnAbility(context, a) Record(context, "challenge " .. a .. " " .. context.uid) end
"#;
        let mut harness = Harness::new(&[(7, script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        activate_view(&mut harness.world, owner, None);
        harness.avatar(Vec3::new(150.0, 0.0, 150.0));
        harness.tick();
        let call = AbilityLuaCall {
            call_type: LuaCallType::CurChallengeGroup,
            scene: harness.scene,
            src: None,
            source_id: EntityId::from_raw(11),
            target_id: None,
            ability: None,
            source_group: None,
            function: "OnAbility".to_owned(),
            params: [2.5, 0.0, 0.0],
            param_num: 1,
            param_table: BTreeMap::new(),
            call_param_list: Vec::new(),
            uid: Some(Uid(42)),
        };
        execute(&mut harness.world, call.clone());
        assert!(harness.log().is_empty());

        let params = vec![7, 2, 0, 0];
        begin(
            &mut harness.world,
            group,
            ChallengeIndex(1),
            ChallengeId(2),
            params,
        )
        .unwrap();
        harness.settle();
        execute(&mut harness.world, call);

        assert_eq!(harness.log(), ["7 challenge 2.5 42"]);
    }
}
