//! 049's `WorldSpawns` overlay: script-less groups for the blocks the pack has no script for.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use open_shen_lua::{
    BlockGroupEntry, GadgetScript, GroupScript, InitConfig, MonsterScript, SuiteScript,
};
use open_shen_resources::{Table, WorldSpawn, WorldSpawnRow};
use open_shen_types::{BlockId, SceneId};
use open_shen_world_group::load::{GroupLoadConfig, OverlayGroup, OverlayGroups, OverlayScene};
use open_shen_world_group::scripts::{GroupLoadMesh, MemberLevels, SceneScripts};
use open_shen_world_scene::aoi::VisionTable;

/// Rows of a block with a scripted group, or reusing a scripted group's id, are left out.
pub fn overlay_groups(
    scripts: &SceneScripts,
    rows: &Table<WorldSpawnRow>,
    levels: &MemberLevels,
    table: &VisionTable,
    config: &GroupLoadConfig,
) -> OverlayGroups {
    let mut by_scene: BTreeMap<SceneId, Vec<&WorldSpawnRow>> = BTreeMap::new();
    for row in rows.iter() {
        by_scene.entry(row.scene_id).or_default().push(row);
    }

    let mut scenes = HashMap::new();
    for (scene_id, rows) in by_scene {
        let Some(groups) = scripts.0.get(&scene_id) else {
            continue;
        };
        let scripted: HashSet<BlockId> = groups.entries.values().map(|(block, _)| *block).collect();
        let kept: Vec<(BlockId, BlockGroupEntry, Arc<GroupScript>)> = rows
            .into_iter()
            .filter(|row| !scripted.contains(&row.block_id))
            .filter(|row| !groups.entries.contains_key(&row.group_id))
            .map(|row| (row.block_id, entry(row), Arc::new(script(row))))
            .collect();
        if kept.is_empty() {
            continue;
        }

        let members: Vec<_> = kept
            .iter()
            .map(|(_, entry, script)| (entry.clone(), script.clone()))
            .collect();
        let load_mesh = GroupLoadMesh::build(&groups.scene, &members, levels, table, config);
        let groups = kept
            .into_iter()
            .map(|(block, entry, script)| {
                (
                    entry.id,
                    OverlayGroup {
                        block,
                        entry,
                        script,
                    },
                )
            })
            .collect();
        scenes.insert(scene_id, OverlayScene { groups, load_mesh });
    }
    OverlayGroups(Arc::new(scenes))
}

fn entry(row: &WorldSpawnRow) -> BlockGroupEntry {
    BlockGroupEntry {
        id: row.group_id,
        pos: row.pos,
        area: None,
        refresh_id: row.refresh_id,
        dynamic_load: false,
        replaceable: None,
        business_type: None,
        vision_type: None,
        load_strategy: None,
        life_cycle: Vec::new(),
        weathers: Vec::new(),
        activity_id: None,
        force_unload_nodelay: false,
        unload_when_disconnect: false,
        is_ignore_world_level_revise: false,
        is_load_by_vision_type: false,
        register_events: Vec::new(),
        chain_condition: None,
        force_clean_sub_entity: false,
        group_tags: Vec::new(),
    }
}

/// Every spawn in suite 1, so the group's records and dead monsters work as a scripted one's.
fn script(row: &WorldSpawnRow) -> GroupScript {
    let monsters: Vec<MonsterScript> = row.spawns.iter().filter_map(monster).collect();
    let gadgets: Vec<GadgetScript> = row
        .spawns
        .iter()
        .filter(|spawn| spawn.monster_id.is_none())
        .filter_map(gadget)
        .collect();
    let suite = SuiteScript {
        monsters: monsters.iter().map(|monster| monster.config_id).collect(),
        gadgets: gadgets.iter().map(|gadget| gadget.config_id).collect(),
        regions: Vec::new(),
        npcs: Vec::new(),
        triggers: Vec::new(),
        rand_weight: 100,
        ban_refresh: false,
    };

    GroupScript {
        id: row.group_id,
        monsters,
        npcs: Vec::new(),
        gadgets,
        regions: Vec::new(),
        points: Vec::new(),
        triggers: Vec::new(),
        variables: Vec::new(),
        suites: vec![suite],
        suite_disk: BTreeMap::new(),
        init_config: InitConfig {
            suite: 1,
            ..InitConfig::default()
        },
        garbage_gadgets: Vec::new(),
        monster_pools: Vec::new(),
        pos_follow: BTreeMap::new(),
    }
}

fn monster(spawn: &WorldSpawn) -> Option<MonsterScript> {
    Some(MonsterScript {
        config_id: spawn.config_id,
        monster_id: spawn.monster_id?,
        pos: spawn.pos,
        rot: spawn.rot,
        level: spawn.level,
        area_id: None,
        room: 0,
        drop_id: None,
        drop_tag: None,
        pose_id: Some(spawn.pose_id),
        affix: Vec::new(),
        is_oneoff: false,
        persistent: false,
        disable_wander: false,
        is_elite: false,
        is_light_config: false,
        title_id: None,
        special_name_id: None,
        ai_config_id: None,
        vision_level: None,
        tag: 0,
        kill_score: 0,
        guest_ban_drop: 0,
        ban_excel_drop: false,
        climate_area_id: 0,
        mark_flag: 0,
    })
}

fn gadget(spawn: &WorldSpawn) -> Option<GadgetScript> {
    Some(GadgetScript {
        config_id: spawn.config_id,
        gadget_id: spawn.gadget_id?,
        pos: spawn.pos,
        rot: spawn.rot,
        level: spawn.level,
        state: None,
        area_id: None,
        room: 0,
        drop_tag: None,
        drop_id: None,
        chest_drop_id: None,
        drop_count: None,
        boss_chest: None,
        is_blossom_chest: false,
        route_id: None,
        start_route: true,
        flow_platform: None,
        point_type: None,
        interact_id: None,
        owner: None,
        explore: None,
        is_oneoff: false,
        persistent: false,
        showcutscene: false,
        autopick: false,
        is_use_point_array: false,
        mark_flag: None,
        draft_id: None,
        offering_id: 0,
        vision_level: None,
        is_enable_interact: true,
        talk_state: 0,
        worktop_config: None,
        arguments: Vec::new(),
        is_guest_can_operate: false,
        fishing_id: None,
        fishing_areas: Vec::new(),
        guest_ban_drop: 0,
        crucible_config: None,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_resources::WorldSpawn;
    use open_shen_types::{BlockId, ConfigId, GroupId, Vec3};
    use open_shen_world_group::group::{Group, GroupOrigin};
    use open_shen_world_group::scripts::RowLevel;
    use open_shen_world_scene::aoi::VisionLevel;
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::gadget::Gadget;
    use crate::monster::Monster;
    use crate::testing::{BIG_WORLD, HILI, Harness, OWNER, PLAIN, table};

    const NEAR: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const SPAWN: Vec3 = Vec3::new(152.0, 1.0, 148.0);
    const SCRIPTED: &str = "init_config = { suite = 1 }\nsuites = { { rand_weight = 100 } }";

    fn spawn(config: u32) -> WorldSpawn {
        WorldSpawn {
            config_id: ConfigId(config),
            level: 1,
            pos: SPAWN,
            ..WorldSpawn::default()
        }
    }

    /// A Hilichurl as config 1 and a plain gadget as config 2.
    fn row(block: u32, group: u32) -> WorldSpawnRow {
        WorldSpawnRow {
            scene_id: BIG_WORLD,
            group_id: GroupId(group),
            block_id: BlockId(block),
            pos: NEAR,
            refresh_id: None,
            spawns: vec![
                WorldSpawn {
                    monster_id: Some(HILI),
                    ..spawn(1)
                },
                WorldSpawn {
                    gadget_id: Some(PLAIN),
                    ..spawn(2)
                },
            ],
        }
    }

    /// Group 7 is block 1's scripted group; `rows` are inserted only when given.
    fn entered(rows: Option<Vec<WorldSpawnRow>>) -> (Harness, Entity) {
        let mut harness = Harness::new(&[(7, NEAR, SCRIPTED)]);
        if let Some(rows) = rows {
            let mut levels = MemberLevels::default();
            levels
                .monsters
                .insert(HILI, RowLevel::Level(VisionLevel::Normal));
            levels
                .gadgets
                .insert(PLAIN, RowLevel::Level(VisionLevel::Normal));
            let scripts = harness.world.resource::<SceneScripts>().clone();
            let rows = Table::from_rows("Server/WorldSpawns.json", rows).unwrap();
            let config = GroupLoadConfig::default();
            let overlay = overlay_groups(&scripts, &rows, &levels, &table(), &config);
            harness.world.insert_resource(overlay);
        }

        let scene = harness.big_world();
        harness.enter(OWNER, scene, NEAR);
        (harness, scene)
    }

    #[test]
    fn a_block_without_a_script_loads_its_overlay_spawns_when_enabled() {
        let (harness, scene) = entered(Some(vec![row(2, 900)]));

        let group = harness.group(scene, 900).expect("the overlay group loads");
        let origin = harness.world.get::<Group>(group).unwrap().origin;
        assert_eq!(origin, GroupOrigin::Overlay);
        let monster = harness.monster(group, 1).expect("the monster spawns");
        assert_eq!(
            harness.world.get::<Monster>(monster).unwrap().monster_id,
            HILI
        );
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, SPAWN);
        let gadget = harness.gadget(group, 2).expect("the gadget spawns");
        assert_eq!(
            harness.world.get::<Gadget>(gadget).unwrap().gadget_id,
            PLAIN
        );
        assert!(harness.group(scene, 7).is_some());
    }

    #[test]
    fn an_overlay_group_takes_the_refresh_id_of_its_row() {
        let refreshing = WorldSpawnRow {
            refresh_id: Some(1003),
            ..row(2, 900)
        };

        let (harness, scene) = entered(Some(vec![refreshing]));

        let group = harness.group(scene, 900).unwrap();
        let held = harness.world.get::<Group>(group).unwrap();
        assert_eq!(held.entry.refresh_id, Some(1003));
    }

    #[test]
    fn find_or_load_loads_an_overlay_group_out_of_range() {
        let far = Vec3::new(1550.0, 0.0, 1550.0);
        let mut distant = row(2, 900);
        distant.pos = far;
        for spawn in &mut distant.spawns {
            spawn.pos = far;
        }
        let (mut harness, scene) = entered(Some(vec![distant]));
        assert!(harness.group(scene, 900).is_none());

        let found =
            open_shen_world_group::find_or_load_group(&mut harness.world, scene, GroupId(900));

        let group = found.expect("the overlay group loads on a find");
        let origin = harness.world.get::<Group>(group).unwrap().origin;
        assert_eq!(origin, GroupOrigin::Overlay);
    }

    #[test]
    fn the_overlay_is_ignored_when_disabled_or_when_the_block_has_a_script() {
        let (harness, scene) = entered(None);
        assert!(harness.group(scene, 7).is_some());
        assert!(harness.group(scene, 900).is_none());

        let (harness, scene) = entered(Some(vec![row(1, 901), row(2, 7)]));

        assert!(harness.group(scene, 901).is_none());
        let group = harness.group(scene, 7).unwrap();
        let held = harness.world.get::<Group>(group).unwrap();
        assert_eq!(held.origin, GroupOrigin::Block);
        assert!(harness.monster(group, 1).is_none());
    }
}
