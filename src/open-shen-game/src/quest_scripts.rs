//! The startup read of every `Quest/Share/Q<main>ShareConfig.lua`, official `loadAllQuestScript`.

use std::collections::{BTreeMap, HashMap};

use open_shen_lua::{ChunkKey, LuaError, TableReader, Vm};
use open_shen_player_quest::QuestScripts;
use open_shen_player_quest::scripts::{
    AvatarScript, EnterDungeonPointScript, GadgetScript, NpcScript, ParentQuestScript, Placement,
    QuestScript, ScriptPoint, TransmitPointScript,
};
use open_shen_resources::{QuestExec, QuestExecType, TypeName};
use open_shen_types::{
    DungeonId, GadgetId, ItemId, MainQuestId, MonsterId, NpcId, PointId, QuestId, SceneId,
};
use open_shen_world_scene::scene::SceneDummyPoints;
use tracing::{debug, warn};

/// Official `QuestAvatarScriptConfig` and its siblings start at the main big world.
const DEFAULT_SCENE: SceneId = SceneId(3);

/// Official refuses the start on a broken file or an unplaced point; here each is only warned.
pub(crate) fn load_quest_scripts<'a>(
    vm: &mut Vm,
    paths: impl IntoIterator<Item = &'a str>,
    points: &SceneDummyPoints,
) -> QuestScripts {
    let mut parents = HashMap::new();
    let mut skipped = Vec::new();
    for path in paths {
        let Some(main) = share_main(path) else {
            continue;
        };
        match read_parent(vm, main, path) {
            Ok(parent) => {
                parents.insert(main, parent);
            }
            Err(error) => {
                debug!("quest share config {path} skipped: {error}");
                skipped.push(main.0);
            }
        }
    }
    if !skipped.is_empty() {
        skipped.sort_unstable();
        warn!("quest share configs of mains {skipped:?} unreadable, skipped");
    }

    let read = parents.len();
    let (scripts, unplaced) = QuestScripts::resolve(parents, |scene_id, name| {
        let point = points.0.get(&scene_id)?.get(name)?;
        Some(Placement {
            pos: point.pos,
            rot: point.rot,
        })
    });
    if unplaced > 0 {
        warn!("{unplaced} quest share config points name no dummy point of their scene");
    }
    debug!("{read} quest share configs read");

    scripts
}

/// Official's `^Q(\d+)ShareConfig.lua$` under `Quest/Share/`.
fn share_main(path: &str) -> Option<MainQuestId> {
    let digits = path
        .strip_prefix("Quest/Share/Q")?
        .strip_suffix("ShareConfig.lua")?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().map(MainQuestId)
}

fn read_parent(vm: &mut Vm, main: MainQuestId, path: &str) -> Result<ParentQuestScript, LuaError> {
    let key = ChunkKey::QuestShare(main);
    let read = vm.load_chunk(key.clone(), path).and_then(|root| {
        Ok(ParentQuestScript {
            rewind: quests(&root, "rewind_data")?,
            quest: quests(&root, "quest_data")?,
            finish: server_execs(&root, "finish_action")?,
            fail: server_execs(&root, "fail_action")?,
            cancel: server_execs(&root, "cancel_action")?,
        })
    });
    vm.unload(&key);

    read
}

/// Official `strToNum` skips a key that is no quest id.
fn quests(root: &TableReader, table: &str) -> Result<BTreeMap<QuestId, QuestScript>, LuaError> {
    let mut quests = BTreeMap::new();
    for (key, entry) in root.named(table)? {
        if let Ok(quest) = key.parse() {
            quests.insert(QuestId(quest), quest_script(&entry)?);
        }
    }
    Ok(quests)
}

/// Official `fillParentScriptAction`: `{ SERVER = { QUEST_EXEC_X = { { "p0", "p1" }, .. } } }`.
fn server_execs(root: &TableReader, table: &str) -> Result<Vec<QuestExec>, LuaError> {
    let Some(action) = root.child(table)? else {
        return Ok(Vec::new());
    };
    let Some(server) = action.child("SERVER")? else {
        return Ok(Vec::new());
    };

    let mut execs = Vec::new();
    for (name, _) in action.named("SERVER")? {
        let kind = QuestExecType::from_excel_name(&name)
            .map_or_else(|| TypeName::Unknown(name.as_str().into()), TypeName::Known);
        for params in server.array::<Vec<String>>(&name)? {
            let params = params.into_iter().map(Into::into).collect();
            execs.push(QuestExec {
                kind: kind.clone(),
                params,
            });
        }
    }
    Ok(execs)
}

fn quest_script(entry: &TableReader) -> Result<QuestScript, LuaError> {
    let ids = |key| -> Result<Vec<u32>, LuaError> {
        entry
            .list(key)?
            .iter()
            .map(|row| row.req::<u32>("id"))
            .collect()
    };
    let rows = |key| entry.list(key);
    let avatar = entry.child("avatar")?;

    Ok(QuestScript {
        avatar: avatar.as_ref().map(avatar_script).transpose()?,
        npcs: rows("npcs")?
            .iter()
            .map(npc_script)
            .collect::<Result<_, _>>()?,
        monsters: ids("monsters")?.into_iter().map(MonsterId).collect(),
        items: ids("items")?.into_iter().map(ItemId).collect(),
        gadgets: rows("gadgets")?
            .iter()
            .map(gadget_script)
            .collect::<Result<_, _>>()?,
        quest_var: entry.array("quest_var")?,
        transmit_points: rows("transmit_points")?
            .iter()
            .map(transmit_point)
            .collect::<Result<_, _>>()?,
        enter_dungeon_points: rows("transmit_points_enter_dungeon")?
            .iter()
            .map(enter_dungeon_point)
            .collect::<Result<_, _>>()?,
    })
}

fn avatar_script(avatar: &TableReader) -> Result<AvatarScript, LuaError> {
    Ok(AvatarScript {
        point: point(avatar)?,
        offline_dungeon_id: DungeonId(avatar.opt("offline_dungeon_id")?.unwrap_or(0)),
    })
}

fn npc_script(row: &TableReader) -> Result<NpcScript, LuaError> {
    Ok(NpcScript {
        id: NpcId(row.req("id")?),
        room_id: row.opt("room_id")?.unwrap_or(0),
        point: point(row)?,
    })
}

fn gadget_script(row: &TableReader) -> Result<GadgetScript, LuaError> {
    Ok(GadgetScript {
        id: GadgetId(row.req("id")?),
        chest_drop_id: row.opt("chest_drop_id")?.unwrap_or(0),
    })
}

fn transmit_point(row: &TableReader) -> Result<TransmitPointScript, LuaError> {
    Ok(TransmitPointScript {
        point_id: PointId(row.req("point_id")?),
        point: point(row)?,
    })
}

fn enter_dungeon_point(row: &TableReader) -> Result<EnterDungeonPointScript, LuaError> {
    let pos: String = row.req("pos")?;
    Ok(EnterDungeonPointScript {
        point_id: PointId(row.req("point_id")?),
        dungeon_id: DungeonId(row.req("dungeon_id")?),
        pos: pos.into(),
    })
}

fn point(row: &TableReader) -> Result<ScriptPoint, LuaError> {
    let scene_id = row.opt("scene_id")?.map_or(DEFAULT_SCENE, SceneId);
    let name: String = row.req("pos")?;

    Ok(ScriptPoint {
        scene_id,
        name: name.into(),
        placed: None,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use open_shen_lua::{SandboxSpec, ScriptCache, VmLimits};
    use open_shen_player_quest::state::ParentQuestState;
    use open_shen_resources::{PackDir, ResourcesConfig};
    use open_shen_types::Vec3;
    use open_shen_world_scene::scene::DummyPoint;

    use super::*;

    const SHARE: &str = r#"
        main_id = 381
        rewind_data = {}
        rewind_data["38101"] = {
            avatar = { scene_id = 1006, pos = "Q381Player", offline_dungeon_id = 0 },
            quest_var = { 2, -1, 4 },
        }
        rewind_data["note"] = { quest_var = { 9 } }
        quest_data = {}
        finish_action = {
            CLIENT = { },
            SERVER = { QUEST_EXEC_REFRESH_GROUP_SUITE = { { "3", "133102009,1" } } },
        }
        fail_action = { SERVER = { QUEST_EXEC_DEL_PACK_ITEM = { { "100684", "1" } } } }
        cancel_action = {
            CLIENT = { QUEST_EXEC_SET_IS_FLYABLE = { { "1" } } },
            SERVER = {
                QUEST_EXEC_UNREGISTER_DYNAMIC_GROUP = { { "133220250", "" } },
                QUEST_EXEC_DEL_ALL_SPECIFIC_PACK_ITEM = { { "100683,100685" }, { "100682" } },
                QUEST_EXEC_LATER = { { "1" } },
            },
        }
        quest_data["38105"] = {
            npcs = {
                { id = 1009, alias = "Diluc", pos = "Q381Diluc", scene_id = 1006, room_id = 0 },
                { id = "1006", pos = "Q381Missing", room_id = 2 },
            },
            monsters = { { id = 20010801 } },
            items = { { id = 100004, pos = "Q404Pos2" } },
            gadgets = { { id = 70300004 }, { id = 70210101, chest_drop_id = 4001 } },
            transmit_points = { { point_id = 1, pos = "[3_7940:1.5,2.5,3.5]" } },
            transmit_points_enter_dungeon = {
                { point_id = 1, dungeon_id = 1188, pos = "[20201_6:-6.4,-2.9,51.2]" },
                { point_id = "2", dungeon_id = "1216", pos = "Q381Gate" },
            },
        }
    "#;

    fn vm(files: &[(&str, &str)]) -> Vm {
        let files = files
            .iter()
            .map(|(path, source)| (path.to_string(), source.as_bytes().to_vec()));
        let cache = ScriptCache::preload(files);
        let sandbox = SandboxSpec { constants: vec![] };
        Vm::new(cache, &sandbox, VmLimits::default()).unwrap()
    }

    fn dummy(x: f32) -> DummyPoint {
        DummyPoint {
            pos: Vec3::new(x, 0.0, 0.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        }
    }

    fn placed(x: f32) -> Option<Placement> {
        let point = dummy(x);
        Some(Placement {
            pos: point.pos,
            rot: point.rot,
        })
    }

    #[test]
    fn a_share_config_reads_every_list_under_its_quest() {
        let mut vm = vm(&[
            ("Quest/Share/Q381ShareConfig.lua", SHARE),
            ("Quest/Share/Q382ShareConfig.lua", "rewind_data = {"),
            ("Quest/Share/Q383Notes.lua", "rewind_data = {}"),
        ]);
        let scene = HashMap::from([
            (Arc::from("Q381Player"), dummy(1.0)),
            (Arc::from("Q381Diluc"), dummy(2.0)),
        ]);
        let points = SceneDummyPoints(Arc::new(HashMap::from([(SceneId(1006), scene)])));
        let paths = [
            "Quest/Share/Q381ShareConfig.lua",
            "Quest/Share/Q382ShareConfig.lua",
            "Quest/Share/Q383Notes.lua",
            "Scene/3/scene3.lua",
        ];

        let scripts = load_quest_scripts(&mut vm, paths, &points);

        let parents = scripts.parents();
        assert_eq!(parents.keys().collect::<Vec<_>>(), [&MainQuestId(381)]);
        let parent = &parents[&MainQuestId(381)];
        assert_eq!(parent.rewind.keys().collect::<Vec<_>>(), [&QuestId(38101)]);
        let rewind = &parent.rewind[&QuestId(38101)];
        let avatar = rewind.avatar.as_ref().unwrap();
        assert_eq!(avatar.point.scene_id, SceneId(1006));
        assert_eq!(avatar.point.placed, placed(1.0));
        assert_eq!(avatar.offline_dungeon_id, DungeonId(0));
        assert_eq!(rewind.quest_var, [2, -1, 4]);

        let quest = &parent.quest[&QuestId(38105)];
        let npc_ids: Vec<_> = quest.npcs.iter().map(|npc| (npc.id, npc.room_id)).collect();
        assert_eq!(npc_ids, [(NpcId(1009), 0), (NpcId(1006), 2)]);
        assert_eq!(quest.npcs[0].point.placed, placed(2.0));
        assert_eq!(quest.npcs[1].point.scene_id, SceneId(3));
        assert_eq!(quest.npcs[1].point.placed, None);
        assert_eq!(quest.monsters, [MonsterId(20010801)]);
        assert_eq!(quest.items, [ItemId(100004)]);
        let gadgets = [
            GadgetScript {
                id: GadgetId(70300004),
                chest_drop_id: 0,
            },
            GadgetScript {
                id: GadgetId(70210101),
                chest_drop_id: 4001,
            },
        ];
        assert_eq!(quest.gadgets, gadgets);
        let transmit = &quest.transmit_points[0];
        assert_eq!(transmit.point_id, PointId(1));
        assert_eq!(transmit.point.scene_id, SceneId(3));
        let inline = Placement {
            pos: Vec3::new(1.5, 2.5, 3.5),
            rot: Vec3::ZERO,
        };
        assert_eq!(transmit.point.placed, Some(inline));
        let enter = |point_id, dungeon_id, pos: &str| EnterDungeonPointScript {
            point_id: PointId(point_id),
            dungeon_id: DungeonId(dungeon_id),
            pos: pos.into(),
        };
        let enters = [
            enter(1, 1188, "[20201_6:-6.4,-2.9,51.2]"),
            enter(2, 1216, "Q381Gate"),
        ];
        assert_eq!(quest.enter_dungeon_points, enters);

        let cancel: Vec<_> = parent
            .cancel
            .iter()
            .map(|exec| (exec.kind.clone(), exec.params.join("|")))
            .collect();
        let expected = [
            (
                TypeName::Known(QuestExecType::DelAllSpecificPackItem),
                "100683,100685",
            ),
            (
                TypeName::Known(QuestExecType::DelAllSpecificPackItem),
                "100682",
            ),
            (TypeName::Unknown("QUEST_EXEC_LATER".into()), "1"),
            (
                TypeName::Known(QuestExecType::UnregisterDynamicGroup),
                "133220250|",
            ),
        ];
        let expected = expected.map(|(kind, params)| (kind, params.to_owned()));
        assert_eq!(cancel, expected);

        let refresh = QuestExec {
            kind: TypeName::Known(QuestExecType::RefreshGroupSuite),
            params: vec!["3".into(), "133102009,1".into()],
        };
        assert_eq!(parent.finish, [refresh]);
        let delete = QuestExec {
            kind: TypeName::Known(QuestExecType::DelPackItem),
            params: vec!["100684".into(), "1".into()],
        };
        assert_eq!(parent.fail, [delete]);
    }

    #[test]
    fn the_real_pack_share_configs_all_read() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let pack = PackDir::open(&ResourcesConfig {
            path: PathBuf::from(path),
        })
        .unwrap();
        let scripts = pack.read_scripts().unwrap();
        let paths: Vec<String> = scripts.iter().map(|(path, _)| path.clone()).collect();
        let shares: Vec<MainQuestId> = paths.iter().filter_map(|path| share_main(path)).collect();
        let scenes: Vec<SceneId> = pack
            .read_scene_meta_scripts()
            .unwrap()
            .iter()
            .map(|meta| meta.scene)
            .collect();
        let sandbox = SandboxSpec { constants: vec![] };
        let cache = ScriptCache::preload(scripts);
        let mut vm = Vm::new(cache, &sandbox, VmLimits::default()).unwrap();
        let mut points = HashMap::new();
        for scene in scenes {
            let found = vm.load_dummy_points(scene).unwrap();
            let named = found.into_iter().map(|point| {
                let pose = DummyPoint {
                    pos: point.pos,
                    rot: point.rot,
                };
                (Arc::from(point.name.as_str()), pose)
            });
            points.insert(scene, named.collect());
        }
        let points = SceneDummyPoints(Arc::new(points));

        let loaded = load_quest_scripts(&mut vm, paths.iter().map(String::as_str), &points);

        let parents = loaded.parents();
        let random_templates = shares
            .iter()
            .filter(|main| !parents.contains_key(main))
            .map(|main| main.0);
        assert!(
            random_templates
                .clone()
                .all(|main| (30000..=30033).contains(&main))
        );
        assert_eq!(random_templates.count(), 26);
        let diluc = &parents[&MainQuestId(381)].quest[&QuestId(38105)].npcs[0];
        assert_eq!(
            (diluc.id, diluc.point.scene_id),
            (NpcId(1009), SceneId(1006))
        );
        let at = Vec3::new(165.356, 81.498, -23.565);
        assert_eq!(diluc.point.placed.map(|placed| placed.pos), Some(at));
        let vars = loaded.rewind_vars(MainQuestId(10113), QuestId(1011304));
        assert_eq!(vars, [2, -1, -1, -1, -1]);
        let avatar = loaded
            .rewind_avatar(MainQuestId(1000), QuestId(100009))
            .unwrap();
        assert_eq!(&*avatar.point.name, "Q100015Player");
        assert_eq!(avatar.point.scene_id, SceneId(3));
        let room = loaded
            .rewind_avatar(MainQuestId(375), QuestId(37503))
            .unwrap();
        let player_pos = Vec3::new(-4.254, -0.4, 46.142);
        assert_eq!(room.point.scene_id, SceneId(1005));
        assert_eq!(room.point.placed.map(|placed| placed.pos), Some(player_pos));
        let cancel = loaded.end_execs(MainQuestId(72701), ParentQuestState::Canceled);
        assert_eq!(
            cancel[0].kind,
            TypeName::Known(QuestExecType::UnregisterDynamicGroup)
        );
        assert_eq!(&*cancel[0].params[0], "133220250");
        let delete = TypeName::Known(QuestExecType::DelAllSpecificPackItem);
        let finish = loaded.end_execs(MainQuestId(11112), ParentQuestState::Finished);
        assert_eq!(
            (&finish[0].kind, &*finish[0].params[0]),
            (&delete, "100684")
        );
        let fail = loaded.end_execs(MainQuestId(11112), ParentQuestState::Failed);
        let all = "100683,100685,100682,100684";
        assert_eq!((&fail[0].kind, &*fail[0].params[0]), (&delete, all));
    }
}
