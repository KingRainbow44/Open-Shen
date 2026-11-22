use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::Retcode;
use open_shen_world_scene::ids::LevelTagId;
use open_shen_world_scene::scene::SceneLayouts;
use open_shen_world_scene::tags::{TerrainJump, change_level_tag_jumping, current_level_tags};

use super::owner_player;
use super::player::{spots_around, vector};
use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

/// Official `level_tag_info_`'s scripted change record; `LevelTagBin` saves none of it.
#[derive(Resource, Debug, Default)]
pub(crate) struct LevelTagCooldown {
    /// Series id to the Unix second of its last scripted change.
    series_change: BTreeMap<u32, u32>,
    record_change_time: u32,
    record_change_count: u32,
}

/// Official: more than 4 scripted changes inside 10 s put every series in cooldown.
const BURST_WINDOW_S: u32 = 10;
const BURST_LIMIT: u32 = 4;

impl LevelTagCooldown {
    /// Official `isLevelTagChangeInCD` once the series row is found.
    fn in_cooldown(&self, series: u32, change_cd_s: u32, now: u32) -> bool {
        let bursting = self.in_burst_window(now) && self.record_change_count > BURST_LIMIT;
        let changed = self.series_change.get(&series);
        bursting || changed.is_some_and(|&last| now < last.saturating_add(change_cd_s))
    }

    fn record(&mut self, series: u32, now: u32) {
        self.series_change.insert(series, now);
        if !self.in_burst_window(now) {
            self.record_change_time = now;
            self.record_change_count = 0;
        }
        self.record_change_count += 1;
    }

    fn in_burst_window(&self, now: u32) -> bool {
        self.record_change_time != 0
            && now <= self.record_change_time.saturating_add(BURST_WINDOW_S)
    }
}

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "ChangeToTargetLevelTag",
        change_to_target_level_tag,
    )?;
    bind(
        lua,
        lib,
        "ChangeToTargetLevelTagWithParamTable",
        change_to_target_level_tag_with_param_table,
    )?;
    bind(lua, lib, "GetCurrentLevelTagVec", get_current_level_tag_vec)?;
    bind(lua, lib, "IsLevelTagChangeInCD", is_level_tag_change_in_cd)
}

/// Official -1s first: no layout for the tag's scene, no `pos`, or a spot around it outside.
fn change_to_target_level_tag_with_param_table(
    cx: &mut ScriptCx,
    (level_tag_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    owner_player(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    let row = data
        .scene()
        .level_tags
        .get(level_tag_id)
        .ok_or_else(|| no_row(level_tag_id, "level tag"))?;
    let layout = cx
        .world
        .resource::<SceneLayouts>()
        .0
        .get(&row.scene_id)
        .copied();
    let layout = layout.ok_or_else(|| ScriptError::BadArgument {
        name: "level_tag_id",
        message: format!("scene {} has no layout", row.scene_id),
    })?;
    let pos = vector(&params, "pos").ok_or_else(|| ScriptError::BadArgument {
        name: "pos",
        message: "missing".into(),
    })?;

    let radius = match params.get::<Option<u32>>("radius") {
        Ok(Some(radius)) if radius != 0 => radius as f32,
        _ => 1.0,
    };
    let positions = spots_around(pos, radius).to_vec();
    if !positions.iter().all(|spot| layout.contains(*spot)) {
        return Err(ScriptError::BadArgument {
            name: "pos",
            message: format!("{pos:?} with radius {radius} leaves scene {}", row.scene_id),
        });
    }
    let rot = vector(&params, "rot").unwrap_or_default();

    change_level_tag_checked(cx, level_tag_id, Some(&TerrainJump { positions, rot }))
}

/// Official `getCurLevelTagIdVecBySeriesId`; `{}` with no owner or no such series.
fn get_current_level_tag_vec(cx: &mut ScriptCx, series_id: u32) -> Result<Vec<u32>, ScriptError> {
    owner_player(cx)?;
    let tables = cx.world.resource::<GameData>().0.scene();
    if tables.level_tag_groups.get(series_id).is_none() {
        return Ok(Vec::new());
    }

    let in_series = |tag: &LevelTagId| {
        tables
            .level_tag_series(tag.0)
            .is_some_and(|series| series.id == series_id)
    };
    Ok(current_level_tags(cx.world)
        .into_iter()
        .filter(in_series)
        .map(|tag| tag.0)
        .collect())
}

/// Official `isLevelTagChangeInCD`: true with no owner or no series row, as a refusal.
fn is_level_tag_change_in_cd(cx: &mut ScriptCx, level_tag_id: u32) -> Result<bool, ScriptError> {
    if owner_player(cx).is_err() {
        return Ok(true);
    }
    let tables = cx.world.resource::<GameData>().0.scene();
    let Some(series) = tables.level_tag_series(level_tag_id) else {
        return Ok(true);
    };

    let now = now_s(cx.world);
    let cooldown = cx.world.resource::<LevelTagCooldown>();
    Ok(cooldown.in_cooldown(series.id, series.change_cd_s, now))
}

/// Official `changeToTargetLevelTag` with `is_check_cd`; 564 for an active tag, 563 in cooldown.
fn change_to_target_level_tag(cx: &mut ScriptCx, level_tag_id: u32) -> Result<i64, ScriptError> {
    change_level_tag_checked(cx, level_tag_id, None)
}

fn change_level_tag_checked(
    cx: &mut ScriptCx,
    level_tag_id: u32,
    jump: Option<&TerrainJump>,
) -> Result<i64, ScriptError> {
    owner_player(cx)?;

    let data = cx.world.resource::<GameData>().0.clone();
    let tables = data.scene();
    let row = tables
        .level_tags
        .get(level_tag_id)
        .ok_or_else(|| no_row(level_tag_id, "level tag"))?;
    let tag = LevelTagId(level_tag_id);
    if current_level_tags(cx.world).contains(&tag) {
        return Ok(Retcode::LEVEL_TAG_ALREADY_EXIST.0.into());
    }
    let series = tables
        .level_tag_series(level_tag_id)
        .ok_or_else(|| no_row(level_tag_id, "level tag series"))?;

    let now = now_s(cx.world);
    let cooldown = cx.world.resource::<LevelTagCooldown>();
    if cooldown.in_cooldown(series.id, series.change_cd_s, now) {
        return Ok(Retcode::LEVEL_TAG_SWITCH_IN_CD.0.into());
    }

    change_level_tag_jumping(cx.world, row.scene_id, tag, jump).map_err(|error| {
        ScriptError::BadArgument {
            name: "level_tag_id",
            message: error.to_string(),
        }
    })?;
    cx.world
        .resource_mut::<LevelTagCooldown>()
        .record(series.id, now);

    Ok(0)
}

/// Official `TimeUtils::getNow`, in seconds.
fn now_s(world: &World) -> u32 {
    let now_ms = world.resource::<WallClock>().now().0;
    u32::try_from(now_ms / 1000).unwrap_or(u32::MAX)
}

fn no_row(level_tag_id: u32, table: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "level_tag_id",
        message: format!("{level_tag_id} has no {table} row"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_lua::ScriptEvent;
    use open_shen_proto::Packet;
    use open_shen_proto::game::LevelTagDataNotify;
    use open_shen_resources::{
        LevelTagGroup, LevelTagGroupsRow, LevelTagRow, Row, SceneRow, SceneTables, SceneTagRow,
        Table as ResourceTable,
    };
    use open_shen_types::{SceneId, SceneType, UnixMillis, Vec3};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::enter::{Entering, TransferReason};

    use crate::testing::{Harness, OWNER, group_script};

    const SCENE_3: SceneId = SceneId(3);
    const TAG_501: u32 = 501;

    fn rows<R: Row>(name: &str, rows: Vec<R>) -> ResourceTable<R> {
        ResourceTable::from_rows(name, rows).unwrap()
    }

    /// The last tag is the series' initial tag.
    fn series(id: u32, tags: Vec<u32>, change_cd_s: u32) -> LevelTagGroupsRow {
        LevelTagGroupsRow {
            id,
            initial_level_tag_id_list: tags.last().copied().into_iter().collect(),
            level_tag_group_list: vec![LevelTagGroup {
                level_tag_id_list: tags,
            }],
            change_cd_s,
        }
    }

    /// Series 1 (11, 12) waits 5 s, series 2 (21, 22) 3 s, series 3 (31, 32) none; 30 has none.
    fn harness() -> (Harness, Entity) {
        harness_with("Record(context, ScriptLib.ChangeToTargetLevelTag(context, evt.param1))")
    }

    /// `harness` whose `EVENT_LUA_NOTIFY` runs `body`; 11 adds scene tag 501, 40 is scene 5's.
    fn harness_with(body: &str) -> (Harness, Entity) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{body}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let tag = |id| LevelTagRow {
            id,
            scene_id: SCENE_3,
            add_scene_tag_id_list: if id == 11 { vec![TAG_501] } else { Vec::new() },
            ..LevelTagRow::default()
        };
        let scene = SceneRow {
            id: SCENE_3,
            scene_type: SceneType::World,
            ..SceneRow::default()
        };
        let mut level_tags: Vec<LevelTagRow> =
            [11, 12, 21, 22, 30, 31, 32].into_iter().map(tag).collect();
        level_tags.push(LevelTagRow {
            id: 40,
            scene_id: SceneId(5),
            ..LevelTagRow::default()
        });
        let scene_tag = SceneTagRow {
            id: TAG_501,
            scene_id: SCENE_3,
            ..SceneTagRow::default()
        };
        let groups = vec![
            series(1, vec![11, 12], 5),
            series(2, vec![21, 22], 3),
            series(3, vec![31, 32], 0),
        ];
        harness.set_scene_tables(SceneTables {
            scenes: rows("SceneExcelConfigData.json", vec![scene]),
            level_tags: rows("LevelTagExcelConfigData.json", level_tags),
            scene_tags: rows("SceneTagConfigData.json", vec![scene_tag]),
            level_tag_groups: rows("LevelTagGroupsExcelConfigData.json", groups),
            ..SceneTables::default()
        });
        (harness, group)
    }

    /// Past any real clock, which `WallClock::set` never moves back from.
    const BASE_MS: u64 = 3_000_000_000_000;

    /// Changes to `tag` `at_s` seconds past `BASE_MS`.
    fn change(harness: &mut Harness, group: Entity, tag: i64, at_s: u64) {
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(BASE_MS + at_s * 1000));
        let evt = ScriptEvent {
            param1: tag,
            ..ScriptEvent::default()
        };
        harness.raise(group, EventType::LuaNotify, evt);
    }

    #[test]
    fn change_to_target_level_tag_changes_the_tag_and_answers_official_codes() {
        let (mut harness, group) = harness();
        harness.world.resource_mut::<Outbox>().take();

        for tag in [99, 30, 11, 11] {
            change(&mut harness, group, tag, 1000);
        }

        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 0", "7 564"]);
        let sent: Vec<Packet> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|out| out.packet)
            .collect();
        let tags = LevelTagDataNotify {
            level_tag_id_list: vec![11, 22, 32],
            ..LevelTagDataNotify::default()
        };
        assert!(sent.contains(&tags.into()));
    }

    #[test]
    fn an_initial_tag_is_already_active_and_records_no_cooldown() {
        let (mut harness, group) = harness();

        change(&mut harness, group, 12, 1000);
        change(&mut harness, group, 11, 1001);

        assert_eq!(harness.log(), ["7 564", "7 0"]);
    }

    #[test]
    fn a_series_is_in_cooldown_for_its_change_cd_and_five_changes_in_ten_seconds_block_all() {
        let (mut harness, group) = harness();

        change(&mut harness, group, 11, 1000);
        change(&mut harness, group, 12, 1004);
        change(&mut harness, group, 21, 1004);
        change(&mut harness, group, 12, 1005);
        assert_eq!(harness.log(), ["7 0", "7 563", "7 0", "7 0"]);

        for (tag, now) in [(31, 2000), (32, 2000), (31, 2001), (32, 2001), (31, 2002)] {
            change(&mut harness, group, tag, now);
        }
        change(&mut harness, group, 32, 2010);
        change(&mut harness, group, 32, 2011);
        let burst = ["7 0", "7 0", "7 0", "7 0", "7 0", "7 563", "7 0"];
        assert_eq!(harness.log(), burst);
    }

    /// Runs the action once at `at_s` with `param1` and `param2`.
    fn call(harness: &mut Harness, group: Entity, param1: i64, param2: i64, at_s: u64) {
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(BASE_MS + at_s * 1000));
        let evt = ScriptEvent {
            param1,
            param2,
            ..ScriptEvent::default()
        };
        harness.raise(group, EventType::LuaNotify, evt);
    }

    #[test]
    fn get_current_level_tag_vec_lists_the_series_tags_in_effect() {
        let (mut harness, group) = harness_with(
            "if evt.param2 ~= 0 then ScriptLib.ChangeToTargetLevelTag(context, evt.param2) \
             else Record(context, table.concat(ScriptLib.GetCurrentLevelTagVec(context, \
             evt.param1), \",\")) end",
        );

        for series in [1, 3, 9] {
            call(&mut harness, group, series, 0, 1000);
        }
        call(&mut harness, group, 0, 11, 1000);
        call(&mut harness, group, 1, 0, 1000);

        assert_eq!(harness.log(), ["7 12", "7 32", "7 ", "7 11"]);
    }

    #[test]
    fn is_level_tag_change_in_cd_follows_the_series_cooldown_and_is_true_without_a_series() {
        let (mut harness, group) = harness_with(
            "if evt.param2 ~= 0 then ScriptLib.ChangeToTargetLevelTag(context, evt.param2) \
             else Record(context, tostring(ScriptLib.IsLevelTagChangeInCD(context, \
             evt.param1))) end",
        );

        call(&mut harness, group, 30, 0, 1000);
        call(&mut harness, group, 11, 0, 1000);
        call(&mut harness, group, 0, 11, 1000);
        call(&mut harness, group, 12, 0, 1001);
        call(&mut harness, group, 21, 0, 1001);
        call(&mut harness, group, 12, 0, 1005);

        let log = ["7 true", "7 false", "7 true", "7 false", "7 false"];
        assert_eq!(harness.log(), log);
    }

    #[test]
    fn change_with_param_table_jumps_the_scene_players_and_answers_official_codes() {
        let pos = "pos = { x = 100, y = 5, z = 100 }";
        let calls = [
            "11, { radius = 2 }".to_owned(),
            "11, { pos = { x = 1, y = 5, z = 100 }, radius = 2 }".to_owned(),
            format!("99, {{ {pos} }}"),
            format!("40, {{ {pos} }}"),
            format!("11, {{ {pos}, radius = 2, rot = {{ x = 0, y = -82, z = 0 }} }}"),
            format!("11, {{ {pos} }}"),
        ];
        let body: Vec<String> = calls
            .iter()
            .map(|args| {
                format!(
                    "Record(context, ScriptLib.ChangeToTargetLevelTagWithParamTable(context, \
                     {args}))"
                )
            })
            .collect();
        let (mut harness, group) = harness_with(&body.join("\n"));
        harness.enter_owner();

        call(&mut harness, group, 0, 0, 1000);

        let log = ["7 -1", "7 -1", "7 -1", "7 -1", "7 0", "7 564"];
        assert_eq!(harness.log(), log);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let entering = harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.reason, TransferReason::ReloadTerrain);
        assert_eq!(entering.dest.pos, Vec3::new(102.0, 5.0, 100.0));
        assert_eq!(entering.dest.rot, Vec3::new(0.0, -82.0, 0.0));
    }
}
