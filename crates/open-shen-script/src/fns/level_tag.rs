use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::Retcode;
use open_shen_world_scene::ids::LevelTagId;
use open_shen_world_scene::tags::{change_level_tag, current_level_tags};

use super::owner_player;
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
    )
}

/// Official `changeToTargetLevelTag` with `is_check_cd`; 564 for an active tag, 563 in cooldown.
fn change_to_target_level_tag(cx: &mut ScriptCx, level_tag_id: u32) -> Result<i64, ScriptError> {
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

    let now_ms = cx.world.resource::<WallClock>().now().0;
    let now = u32::try_from(now_ms / 1000).unwrap_or(u32::MAX);
    let cooldown = cx.world.resource::<LevelTagCooldown>();
    if cooldown.in_cooldown(series.id, series.change_cd_s, now) {
        return Ok(Retcode::LEVEL_TAG_SWITCH_IN_CD.0.into());
    }

    change_level_tag(cx.world, row.scene_id, tag).map_err(|error| ScriptError::BadArgument {
        name: "level_tag_id",
        message: error.to_string(),
    })?;
    cx.world
        .resource_mut::<LevelTagCooldown>()
        .record(series.id, now);

    Ok(0)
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
        LevelTagGroup, LevelTagGroupsRow, LevelTagRow, Row, SceneRow, SceneTables,
        Table as ResourceTable,
    };
    use open_shen_types::{SceneId, SceneType, UnixMillis};
    use open_shen_world_group::consts::EventType;

    use crate::testing::{Harness, group_script};

    const SCENE_3: SceneId = SceneId(3);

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
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            "function action_call(context, evt)\n\
             Record(context, ScriptLib.ChangeToTargetLevelTag(context, evt.param1))\nend",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let tag = |id| LevelTagRow {
            id,
            scene_id: SCENE_3,
            ..LevelTagRow::default()
        };
        let scene = SceneRow {
            id: SCENE_3,
            scene_type: SceneType::World,
            ..SceneRow::default()
        };
        let level_tags = [11, 12, 21, 22, 30, 31, 32].into_iter().map(tag).collect();
        let groups = vec![
            series(1, vec![11, 12], 5),
            series(2, vec![21, 22], 3),
            series(3, vec![31, 32], 0),
        ];
        harness.set_scene_tables(SceneTables {
            scenes: rows("SceneExcelConfigData.json", vec![scene]),
            level_tags: rows("LevelTagExcelConfigData.json", level_tags),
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
}
