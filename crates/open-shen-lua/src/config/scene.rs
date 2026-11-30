use std::collections::{BTreeMap, BTreeSet};

use open_shen_types::{BlockId, GroupId, SceneId, Vec2, Vec3};

use crate::error::LuaError;
use crate::extract::TableReader;

/// Plane values (`begin_pos`, `size`, `vision_anchor`, rects) hold the Lua `z` in `y`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneScript {
    pub scene: SceneId,
    pub begin_pos: Vec2,
    pub size: Vec2,
    pub born_pos: Vec3,
    pub born_rot: Vec3,
    /// `scene_config.born_point_list`, in order: pos, rot.
    pub born_points: Vec<(Vec3, Vec3)>,
    /// Absent is -100, as official `SceneScriptConfig` starts it.
    pub die_y: f32,
    pub vision_anchor: Vec2,
    pub blocks: Vec<BlockId>,
    /// Parallel to `blocks`: `(min, max)`.
    pub block_rects: Vec<(Vec2, Vec2)>,
}

/// One `dummy_points["name"] = { pos = {..}, rot = {..} }` entry; both vectors are required.
#[derive(Clone, Debug, PartialEq)]
pub struct DummyPointScript {
    pub name: String,
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockScript {
    pub block: BlockId,
    pub groups: Vec<BlockGroupEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlockGroupEntry {
    pub id: GroupId,
    pub pos: Vec3,
    pub area: Option<u32>,
    pub refresh_id: Option<u32>,
    pub dynamic_load: bool,
    /// Lua key `is_replaceable`.
    pub replaceable: Option<Replaceable>,
    /// Lua `business.type`.
    pub business_type: Option<u32>,
    pub vision_type: Option<u32>,
    pub load_strategy: Option<u32>,
    /// Lua `life_cycle = { { from, to } }`, hours.
    pub life_cycle: Vec<(u32, u32)>,
    pub weathers: Vec<u32>,
    /// Lua `rely_start_world_level_limit_activity_id`.
    pub activity_id: Option<u32>,
    pub force_unload_nodelay: bool,
    pub unload_when_disconnect: bool,
    pub is_ignore_world_level_revise: bool,
    pub is_load_by_vision_type: bool,
    /// Lua `group_register_event_type_list`: these events reach only the groups listing them.
    pub register_events: Vec<u32>,
    /// Lua `event_condition[3101]`, the chains this group hears change; `None` hears every chain.
    pub chain_condition: Option<Vec<u32>>,
    /// Official `is_force_clean_sub_entity`: the group tracks what its members' summons spawn.
    pub force_clean_sub_entity: bool,
    /// Lua `group_tag_list`, read by the exhibition write check.
    pub group_tags: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Replaceable {
    pub value: bool,
    pub version: u32,
    pub new_bin_only: bool,
}

pub(crate) fn extract_scene(scene: SceneId, root: &TableReader) -> Result<SceneScript, LuaError> {
    let config = root
        .child("scene_config")?
        .ok_or_else(|| root.error("scene_config", "missing"))?;
    let blocks = root.ids("blocks")?;
    let mut block_rects = Vec::new();
    for rect in root.list("block_rects")? {
        block_rects.push((
            rect.vec2_or_zero("min", "z")?,
            rect.vec2_or_zero("max", "z")?,
        ));
    }
    if blocks.len() != block_rects.len() {
        let message = format!("{} rects for {} blocks", block_rects.len(), blocks.len());
        return Err(root.error("block_rects", message));
    }

    let mut born_points = Vec::new();
    for point in config.list("born_point_list")? {
        born_points.push((point.vec3("pos")?, point.vec3("rot")?));
    }

    Ok(SceneScript {
        scene,
        begin_pos: config.vec2_or_zero("begin_pos", "z")?,
        size: config.vec2_or_zero("size", "z")?,
        born_pos: config.vec3_or_zero("born_pos")?,
        born_rot: config.vec3_or_zero("born_rot")?,
        born_points,
        die_y: config.opt("die_y")?.unwrap_or(-100.0),
        vision_anchor: config.vec2_or_zero("vision_anchor", "z")?,
        blocks,
        block_rects,
    })
}

/// Official `loadDummyPointScriptConfig`: every entry of the `dummy_points` global, by name.
pub(crate) fn extract_dummy_points(root: &TableReader) -> Result<Vec<DummyPointScript>, LuaError> {
    let mut points = Vec::new();
    for (name, entry) in root.named("dummy_points")? {
        let pos = entry.vec3("pos")?;
        let rot = entry.vec3("rot")?;
        points.push(DummyPointScript { name, pos, rot });
    }

    Ok(points)
}

/// A scene's `mutex_table`: each source vision type and the region types it hides.
pub type VisionTypeMutex = BTreeMap<u32, BTreeSet<u32>>;

/// Official `loadVisionTypeMutex`: a repeated source, a target twice or a cycle fails the load.
pub(crate) fn extract_vision_type_mutex(root: &TableReader) -> Result<VisionTypeMutex, LuaError> {
    if root.child("mutex_table")?.is_none() {
        return Err(root.error("mutex_table", "missing"));
    }

    let mut mutex = VisionTypeMutex::new();
    for entry in root.list("mutex_table")? {
        let source: u32 = entry.req("source")?;
        if entry.child("target")?.is_none() {
            return Err(entry.error("target", "missing"));
        }
        if mutex.contains_key(&source) {
            return Err(entry.error("source", format!("{source} is listed twice")));
        }
        for target in entry.array::<u32>("target")? {
            if !mutex.entry(source).or_default().insert(target) {
                return Err(entry.error("target", format!("{target} is listed twice")));
            }
        }
    }
    if let Some(source) = cycle_member(&mutex) {
        return Err(root.error("mutex_table", format!("cycle through {source}")));
    }

    Ok(mutex)
}

/// A source that reaches itself through its targets, if any.
fn cycle_member(mutex: &VisionTypeMutex) -> Option<u32> {
    mutex.keys().copied().find(|start| {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<u32> = mutex[start].iter().copied().collect();
        while let Some(next) = pending.pop() {
            if next == *start {
                return true;
            }
            if seen.insert(next) {
                pending.extend(mutex.get(&next).into_iter().flatten().copied());
            }
        }
        false
    })
}

pub(crate) fn extract_block(block: BlockId, root: &TableReader) -> Result<BlockScript, LuaError> {
    let mut groups = Vec::new();
    for entry in root.list("groups")? {
        groups.push(group_entry(&entry)?);
    }
    Ok(BlockScript { block, groups })
}

fn group_entry(reader: &TableReader) -> Result<BlockGroupEntry, LuaError> {
    let replaceable = match reader.child("is_replaceable")? {
        Some(replaceable) => Some(Replaceable {
            value: replaceable.req("value")?,
            version: replaceable.req("version")?,
            new_bin_only: replaceable.req("new_bin_only")?,
        }),
        None => None,
    };
    let business_type = match reader.child("business")? {
        Some(business) => business.opt("type")?,
        None => None,
    };
    let mut life_cycle = Vec::new();
    for span in reader.list("life_cycle")? {
        life_cycle.push((span.req("from")?, span.req("to")?));
    }
    Ok(BlockGroupEntry {
        id: reader.req::<u32>("id")?.into(),
        pos: reader.vec3("pos")?,
        area: reader.opt("area")?,
        refresh_id: reader.opt("refresh_id")?,
        dynamic_load: reader.flag("dynamic_load")?,
        replaceable,
        business_type,
        vision_type: reader.opt("vision_type")?,
        load_strategy: reader.opt("load_strategy")?,
        life_cycle,
        weathers: reader.ids("weathers")?,
        activity_id: reader.opt("rely_start_world_level_limit_activity_id")?,
        force_unload_nodelay: reader.flag("force_unload_nodelay")?,
        unload_when_disconnect: reader.flag("unload_when_disconnect")?,
        is_ignore_world_level_revise: reader.flag("is_ignore_world_level_revise")?,
        is_load_by_vision_type: reader.flag("is_load_by_vision_type")?,
        register_events: reader.ids("group_register_event_type_list")?,
        chain_condition: chain_condition(&reader)?,
        force_clean_sub_entity: reader.flag("force_clean_sub_entity")?,
        group_tags: reader.ids("group_tag_list")?,
    })
}

/// Official reads `event_condition` for 3101 only and fails on any other event.
fn chain_condition(reader: &TableReader) -> Result<Option<Vec<u32>>, LuaError> {
    for (event, chains) in reader.numbered("event_condition")? {
        if event == GADGET_CHAIN_LEVEL_CHANGE {
            return chains.items().map(Some);
        }
    }

    Ok(None)
}

const GADGET_CHAIN_LEVEL_CHANGE: u32 = 3101;

/// `replacements = { { id, replace_groups = { .. } } }`.
pub(crate) fn extract_replacements(
    root: &TableReader,
) -> Result<Vec<(GroupId, Vec<GroupId>)>, LuaError> {
    let mut replacements = Vec::new();
    for entry in root.list("replacements")? {
        let id = GroupId(entry.req("id")?);
        replacements.push((id, entry.ids("replace_groups")?));
    }
    Ok(replacements)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::test_vm;

    const SCENE: &str = r#"
scene_config = {
    begin_pos = { x = -8704.0, z = -6656.0 },
    size = { x = 50000.0, z = 30000.0 },
    born_pos = { x = 2747.562, y = 194.633, z = -1719.386 },
    born_rot = { x = 0.0, y = 307.0, z = 0.0 },
    die_y = -1100,
    vision_anchor = { x = -9192.0, z = -8192.0 }
}

blocks = { 3001, 3002 }

block_rects = {
    { min = { x = 1024.0, z = -2048.0 }, max = { x = 2048.0, z = -1024.0 } },
    { min = { x = 1024.0, z = -1024.0 }, max = { x = 2048.0, z = 0.0 } }
}
"#;

    #[test]
    fn scene_extraction_pairs_blocks_with_their_rects() {
        let scene = test_vm(&[("Scene/3/scene3.lua", SCENE)])
            .load_scene(SceneId(3))
            .unwrap();
        assert_eq!(scene.scene, SceneId(3));
        assert_eq!(scene.begin_pos, Vec2::new(-8704.0, -6656.0));
        assert_eq!(scene.size, Vec2::new(50000.0, 30000.0));
        assert_eq!(scene.born_pos, Vec3::new(2747.562, 194.633, -1719.386));
        assert_eq!(scene.born_rot, Vec3::new(0.0, 307.0, 0.0));
        assert_eq!(scene.die_y, -1100.0);
        assert_eq!(scene.vision_anchor, Vec2::new(-9192.0, -8192.0));
        assert_eq!(scene.blocks, [BlockId(3001), BlockId(3002)]);
        assert_eq!(
            scene.block_rects[1],
            (Vec2::new(1024.0, -1024.0), Vec2::new(2048.0, 0.0))
        );

        let uneven = SCENE.replace("blocks = { 3001, 3002 }", "blocks = { 3001 }");
        let error = test_vm(&[("Scene/3/scene3.lua", uneven.as_str())])
            .load_scene(SceneId(3))
            .err()
            .unwrap();
        assert!(matches!(error, LuaError::Extract { .. }), "{error}");
    }

    const DUMMY_POINTS: &str = r#"
dummy_points = {
    ["06Walk01"] = { pos = { x = -1382.185, y = 144.253, z = 7585.297 }, rot = { x = 0.0, y = 57.426, z = 0.0 } },
    Q10101BookRoute2 = { pos = { x = 2375.924, y = 261.85, z = -1464.116 }, rot = { x = 0.0, y = 0.0, z = 0.0 } },
}
"#;

    #[test]
    fn dummy_points_read_each_named_point_with_its_pos_and_rot() {
        let mut points = test_vm(&[("Scene/3/scene3_dummy_points.lua", DUMMY_POINTS)])
            .load_dummy_points(SceneId(3))
            .unwrap();
        points.sort_by(|left, right| left.name.cmp(&right.name));

        let expected = [
            DummyPointScript {
                name: "06Walk01".to_owned(),
                pos: Vec3::new(-1382.185, 144.253, 7585.297),
                rot: Vec3::new(0.0, 57.426, 0.0),
            },
            DummyPointScript {
                name: "Q10101BookRoute2".to_owned(),
                pos: Vec3::new(2375.924, 261.85, -1464.116),
                rot: Vec3::ZERO,
            },
        ];
        assert_eq!(points, expected);
    }

    #[test]
    fn a_scene_without_a_dummy_points_file_has_none() {
        let points = test_vm(&[("Scene/3/scene3.lua", SCENE)])
            .load_dummy_points(SceneId(3))
            .unwrap();

        assert!(points.is_empty());
    }

    #[test]
    fn a_dummy_point_without_rot_or_a_number_key_fails_the_load() {
        for source in [
            "dummy_points = { a = { pos = { x = 1, y = 2, z = 3 } } }",
            "dummy_points = { [1] = { pos = { x = 1, y = 2, z = 3 }, rot = { x = 0, y = 0, z = 0 } } }",
        ] {
            let error = test_vm(&[("Scene/3/scene3_dummy_points.lua", source)])
                .load_dummy_points(SceneId(3))
                .err()
                .unwrap();
            assert!(matches!(error, LuaError::Extract { .. }), "{error}");
        }
    }

    const MUTEX: &str = r#"
mutex_table = {
    { source = 321003, target = { 321004 } },
    { source = 32130001, target = { 32130003, 32130002 } },
    { source = 32130002, target = { 32130003 } },
}
"#;

    #[test]
    fn a_vision_type_mutex_maps_each_source_to_its_targets() {
        let mutex = test_vm(&[("Scene/3/scene3_vision_type_mutex.lua", MUTEX)])
            .load_vision_type_mutex(SceneId(3))
            .unwrap();

        let expected = VisionTypeMutex::from([
            (321003, BTreeSet::from([321004])),
            (32130001, BTreeSet::from([32130002, 32130003])),
            (32130002, BTreeSet::from([32130003])),
        ]);
        assert_eq!(mutex, expected);
    }

    #[test]
    fn a_scene_without_a_vision_type_mutex_file_has_none() {
        let mutex = test_vm(&[("Scene/3/scene3.lua", SCENE)])
            .load_vision_type_mutex(SceneId(3))
            .unwrap();

        assert!(mutex.is_empty());
    }

    #[test]
    fn a_repeated_source_a_doubled_target_or_a_cycle_fails_the_mutex_load() {
        for source in [
            "",
            "mutex_table = { { source = 1 } }",
            "mutex_table = { { source = 1, target = { 2 } }, { source = 1, target = { 3 } } }",
            "mutex_table = { { source = 1, target = { 2, 2 } } }",
            "mutex_table = { { source = 1, target = { 2 } }, { source = 2, target = { 3 } }, { source = 3, target = { 1 } } }",
            "mutex_table = { { source = 1, target = { 1 } } }",
        ] {
            let error = test_vm(&[("Scene/3/scene3_vision_type_mutex.lua", source)])
                .load_vision_type_mutex(SceneId(3))
                .err();
            assert!(
                matches!(error, Some(LuaError::Extract { .. })),
                "{source}: {error:?}"
            );
        }
    }

    #[test]
    fn the_born_point_list_reads_in_order_and_an_absent_one_is_empty() {
        let list = "born_point_list = {\n\
            { pos = { x = 518.625, y = 74.161, z = 494.55 }, rot = { x = 0.0, y = 180.0, z = 0.0 } },\n\
            { pos = { x = 520.969, y = 74.192, z = 496.317 }, rot = { x = 0.0, y = 90.0, z = 0.0 } },\n\
        },\n    die_y = -1100,";
        let source = SCENE.replace("die_y = -1100,", list);
        let scene = test_vm(&[("Scene/3/scene3.lua", source.as_str())])
            .load_scene(SceneId(3))
            .unwrap();

        let expected = [
            (
                Vec3::new(518.625, 74.161, 494.55),
                Vec3::new(0.0, 180.0, 0.0),
            ),
            (
                Vec3::new(520.969, 74.192, 496.317),
                Vec3::new(0.0, 90.0, 0.0),
            ),
        ];
        assert_eq!(scene.born_points, expected);
        let plain = test_vm(&[("Scene/3/scene3.lua", SCENE)])
            .load_scene(SceneId(3))
            .unwrap();
        assert!(plain.born_points.is_empty());
    }

    #[test]
    fn an_absent_die_y_reads_as_minus_one_hundred() {
        let source = SCENE.replace("die_y = -1100,", "");
        let scene = test_vm(&[("Scene/3/scene3.lua", source.as_str())])
            .load_scene(SceneId(3))
            .unwrap();
        assert_eq!(scene.die_y, -100.0);
    }

    #[test]
    fn an_is_replaceable_without_version_fails_the_block() {
        let error = test_vm(&[(
            "Scene/3/scene3_block3001.lua",
            r#"groups = { { id = 133001001, pos = { x = 0, y = 0, z = 0 }, is_replaceable = { value = true, new_bin_only = true } } }"#,
        )])
        .load_block(SceneId(3), BlockId(3001))
        .err()
        .unwrap();
        assert_eq!(
            error.to_string(),
            "Scene/3/scene3_block3001.lua: groups[1].is_replaceable.version: missing"
        );
    }

    #[test]
    fn an_is_replaceable_without_value_or_new_bin_only_fails_the_block() {
        for (fields, missing) in [
            ("version = 1, new_bin_only = true", "value"),
            ("value = true, version = 1", "new_bin_only"),
        ] {
            let source = format!(
                "groups = {{ {{ id = 133001001, pos = {{ x = 0, y = 0, z = 0 }}, \
                 is_replaceable = {{ {fields} }} }} }}"
            );
            let error = test_vm(&[("Scene/3/scene3_block3001.lua", source.as_str())])
                .load_block(SceneId(3), BlockId(3001))
                .err()
                .unwrap();
            assert_eq!(
                error.to_string(),
                format!(
                    "Scene/3/scene3_block3001.lua: groups[1].is_replaceable.{missing}: missing"
                )
            );
        }
    }

    #[test]
    fn block_extraction_reads_the_renamed_lua_keys() {
        let block = test_vm(&[(
            "Scene/3/scene3_block3001.lua",
            r#"
groups = {
	{ id = 133001001, area = 2, pos = { x = 1948.522, y = 194.834, z = -1612.977 }, dynamic_load = true, group_tag_list = { 3, 7 }, force_clean_sub_entity = true, is_replaceable = { value = true, version = 3, new_bin_only = true }, business = { type = 4 } },
	{ id = 133003124, refresh_id = 1001, area = 1, pos = { x = 2282.443, y = 247.187, z = -1448.715 }, life_cycle = { { from = 0, to = 6 }, { from = 18, to = 24 } }, weathers = { 0, 2 }, rely_start_world_level_limit_activity_id = 5085, vision_type = 32130003, load_strategy = 1, is_load_by_vision_type = true, group_register_event_type_list = { 3101 }, event_condition = { [3101] = { 100004, 100001 } } }
}
"#,
        )])
        .load_block(SceneId(3), BlockId(3001))
        .unwrap();
        assert_eq!(block.block, BlockId(3001));
        let first = &block.groups[0];
        assert_eq!(first.id, GroupId(133001001));
        assert!(first.dynamic_load);
        assert_eq!(
            first.replaceable,
            Some(Replaceable {
                value: true,
                version: 3,
                new_bin_only: true
            })
        );
        assert_eq!(first.business_type, Some(4));
        assert!(first.life_cycle.is_empty());
        assert!(first.register_events.is_empty());
        assert_eq!(first.chain_condition, None);
        assert!(first.force_clean_sub_entity);
        assert_eq!(first.group_tags, [3, 7]);

        let second = &block.groups[1];
        assert_eq!(second.replaceable, None);
        assert_eq!(second.business_type, None);
        assert_eq!(second.refresh_id, Some(1001));
        assert_eq!(second.life_cycle, [(0, 6), (18, 24)]);
        assert_eq!(second.weathers, [0, 2]);
        assert_eq!(second.activity_id, Some(5085));
        assert_eq!(second.vision_type, Some(32130003));
        assert_eq!(second.load_strategy, Some(1));
        assert!(second.is_load_by_vision_type);
        assert_eq!(second.register_events, [3101]);
        assert_eq!(second.chain_condition, Some(vec![100004, 100001]));
        assert!(!second.force_clean_sub_entity);
        assert!(second.group_tags.is_empty());
    }

    #[test]
    fn replacements_extract_each_group_with_the_groups_it_replaces() {
        let replacements = test_vm(&[(
            "Scene/groups_replacement.lua",
            r#"
replacements = {
	{ id = 111101130, replace_groups = { 111101129 } },
	{ id = 302001035, replace_groups = { 133003378, 133003446 } }
}
"#,
        )])
        .load_replacements()
        .unwrap();
        assert_eq!(
            replacements,
            [
                (GroupId(111101130), vec![GroupId(111101129)]),
                (
                    GroupId(302001035),
                    vec![GroupId(133003378), GroupId(133003446)]
                ),
            ]
        );
    }
}
