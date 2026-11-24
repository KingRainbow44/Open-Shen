use open_shen_ecs::prelude::*;
use open_shen_player_core::dungeon_records::RunMode;

use super::equip::{counters, raise_to};
use super::scene::city_of_area;
use super::{Cx, id_set};
use crate::api::Step;
use crate::input::WatcherEvent;
use crate::state::WatcherConfig;

/// The only `MONSTER_DIE` p1 the 7.2 data fills; it lets a co-op kill count.
const ALLOW_MP: &str = "可联机";

/// Official `GroupNotifyWatcher`: p0 `a,b,c;...` actions, p1 a city (0 any), p2 the areas.
pub(super) fn group_notify(cx: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::GroupActionMarked { area_id, params } = *event else {
        return None;
    };
    let listed = action_set(config).contains(&params);

    (listed && in_city_and_areas(cx, config, area_id)).then_some(Step::Add(1))
}

/// `"2005,3,1;3001,3,1"`; a tuple missing a number or holding a non-number is dropped.
fn action_set(config: &WatcherConfig) -> Vec<[u32; 3]> {
    let Some(param) = config.params.first() else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    for tuple in param.split(';') {
        let numbers: Vec<u32> = tuple
            .split(',')
            .filter_map(|number| number.trim().parse().ok())
            .collect();
        if let Ok(action) = <[u32; 3]>::try_from(numbers) {
            actions.push(action);
        }
    }
    actions
}

/// Official p1 city (0 any) and p2 areas (empty any), the city read off the area.
fn in_city_and_areas(cx: &Cx, config: &WatcherConfig, area_id: u32) -> bool {
    let data = &cx.world.resource::<GameData>().0;
    let city = config.param(1).unwrap_or(0);
    let in_city = city == 0 || city_of_area(data, area_id) == Some(city);
    let areas = id_set(config, 2);

    in_city && (areas.is_empty() || areas.contains(&area_id))
}

/// Official `OpenChestWithGadgetIdWatcher`: p0 the gadgets, p1 a city (0 any), p2 the areas.
pub(super) fn open_chest_with_gadget_id(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChestOpened {
        gadget_id, area_id, ..
    } = *event
    else {
        return None;
    };
    let listed = id_set(config, 0).contains(&gadget_id.0);

    (listed && in_city_and_areas(cx, config, area_id)).then_some(Step::Add(1))
}

/// Official `MonsterDieWatcher`: p0 the monsters, p1 whether a co-op kill counts.
pub(super) fn monster_die(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::MonsterDied {
        monster_id, mode, ..
    } = *event
    else {
        return None;
    };
    let listed = id_set(config, 0).contains(&monster_id.0);
    let allow_mp = config
        .params
        .get(1)
        .is_some_and(|param| &**param == ALLOW_MP);

    (listed && (allow_mp || mode == RunMode::Single)).then_some(Step::Add(1))
}

/// Official `MonsterCategoryDieWatcher`: p0 the category code, p1 whether a co-op kill counts.
pub(super) fn monster_category_die(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MonsterDied {
        monster_id, mode, ..
    } = *event
    else {
        return None;
    };
    let data = &cx.world.resource::<GameData>().0;
    let category = data.exploration().monster_category(monster_id)?;
    let allow_mp = config
        .params
        .get(1)
        .is_some_and(|param| &**param == ALLOW_MP);

    let counts = category.code() == config.param(0)? && (allow_mp || mode == RunMode::Single);
    counts.then_some(Step::Add(1))
}

/// Official `MpAreaGatherTimesWatcher`: p0 the areas.
pub(super) fn steal_food_times(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MpAreaGathered { area_id } = *event else {
        return None;
    };
    id_set(config, 0).contains(&area_id).then_some(Step::Add(1))
}

/// Official `MpKillMonsterNumWatcher`: p0 the monsters' describe ids.
pub(super) fn mp_kill_monster_num(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MpMonsterKilled { describe_id, .. } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&describe_id)
        .then_some(Step::Add(1))
}

/// Official `ElementBallWatcher`: every energy item use.
pub(super) fn element_ball(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::ElementEnergyItemUsed).then_some(Step::Add(1))
}

/// Official `UnlockGateTempleWatcher`: p0 the gadgets, p1 a city (0 any), p2 the areas.
pub(super) fn unlock_gate_temple(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GadgetInteractConsumed { gadget_id, area_id } = *event else {
        return None;
    };
    let listed = id_set(config, 0).contains(&gadget_id.0);

    (listed && in_city_and_areas(cx, config, area_id)).then_some(Step::Add(1))
}

/// Official raises progress to the listed gadgets' interact counts, only with p1 at 0.
pub(super) fn unlock_gate_temple_refresh(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if config.param(1).unwrap_or(0) != 0 {
        return None;
    }
    let counters = counters(cx)?;
    let total = id_set(config, 0)
        .into_iter()
        .map(|gadget_id| counters.gadget_interacts(gadget_id))
        .fold(0, u32::saturating_add);

    raise_to(cx, total)
}

/// Official `KillMonsterByTagWatcher`: p0 the areas, p1 the describe ids.
pub(super) fn kill_monster_in_area(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MonsterDied {
        area_id: Some(area_id),
        describe_id,
        ..
    } = *event
    else {
        return None;
    };
    let listed = id_set(config, 0).contains(&area_id) && id_set(config, 1).contains(&describe_id);

    listed.then_some(Step::Add(1))
}

/// Official `MpKillMonsterIdNumWatcher`: p0 the monster ids.
pub(super) fn mp_kill_monster_id_num(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::MpMonsterKilled { monster_id, .. } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&monster_id.0)
        .then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::dungeon_records::RunMode;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{GadgetId, MonsterId, SceneId};

    use crate::input::WatcherEvent;
    use crate::state::{WatcherConfig, WatcherId, WatcherKind};
    use crate::testing::{AREA, BOSS_MONSTER, CHEST, ELITE_MONSTER, FAR_AREA, Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);
    const HILICHURL: MonsterId = MonsterId(21_010_101);
    /// In no city of the test pack.
    const LONE_AREA: u32 = 600;
    const SHRINE: GadgetId = GadgetId(70_360_041);

    fn marked(harness: &mut Harness, area_id: u32, params: [u32; 3]) {
        harness.feed(WatcherEvent::GroupActionMarked { area_id, params });
    }

    fn notify_watcher(city: &str, areas: &str) -> WatcherConfig {
        config(
            WatcherTriggerType::GroupNotify,
            ["2005,3,1;3001,3,1", city, areas, "", ""],
            10,
        )
    }

    #[test]
    fn group_notify_counts_a_listed_action_anywhere_when_unfiltered() {
        let mut harness = Harness::new();
        harness.add(ID, &notify_watcher("", ""));

        marked(&mut harness, LONE_AREA, [2005, 3, 1]);
        marked(&mut harness, 0, [3001, 3, 1]);
        marked(&mut harness, AREA, [2005, 3, 2]);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn group_notify_filters_by_the_group_area_s_city_and_the_listed_areas() {
        let mut harness = Harness::new();
        harness.add(ID, &notify_watcher("1", &AREA.to_string()));

        marked(&mut harness, AREA, [2005, 3, 1]);
        marked(&mut harness, FAR_AREA, [2005, 3, 1]);
        marked(&mut harness, LONE_AREA, [2005, 3, 1]);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn group_notify_with_a_city_skips_an_area_outside_it() {
        let mut harness = Harness::new();
        harness.add(ID, &notify_watcher("1", ""));

        marked(&mut harness, FAR_AREA, [2005, 3, 1]);
        marked(&mut harness, LONE_AREA, [2005, 3, 1]);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn open_chest_with_gadget_id_counts_listed_chests_in_any_scene() {
        let mut harness = Harness::new();
        let gadgets = format!("{};70210002", CHEST.0);
        let watcher = config(
            WatcherTriggerType::OpenChestWithGadgetId,
            [&gadgets, "1", "", "", ""],
            10,
        );
        harness.add(ID, &watcher);

        for (scene, gadget, area) in [
            (SceneId(4001), CHEST, AREA),
            (SceneId(3), CHEST, LONE_AREA),
            (SceneId(3), GadgetId(70_210_003), AREA),
        ] {
            harness.feed(WatcherEvent::ChestOpened {
                scene_id: scene,
                gadget_id: gadget,
                area_id: area,
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn died(harness: &mut Harness, monster_id: MonsterId, mode: RunMode) {
        harness.feed(WatcherEvent::MonsterDied {
            monster_id,
            mode,
            area_id: None,
            describe_id: 0,
        });
    }

    #[test]
    fn monster_die_counts_a_co_op_kill_only_when_the_row_allows_it() {
        let mut harness = Harness::new();
        let solo = WatcherId::new(WatcherKind::BattlePass, 2);
        let listed = format!("{};21020101", HILICHURL.0);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::MonsterDie,
                [&listed, "可联机", "", "", ""],
                9,
            ),
        );
        harness.add(
            solo,
            &config(WatcherTriggerType::MonsterDie, [&listed, "", "", "", ""], 9),
        );

        died(&mut harness, HILICHURL, RunMode::Single);
        died(&mut harness, HILICHURL, RunMode::Multi);
        died(&mut harness, MonsterId(21_030_101), RunMode::Single);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
        assert_eq!(harness.progress(solo).unwrap().cur, 1);
    }

    #[test]
    fn monster_category_die_counts_its_category_and_a_co_op_kill_only_when_allowed() {
        let mut harness = Harness::new();
        let solo = WatcherId::new(WatcherKind::BattlePass, 2);
        let kind = WatcherTriggerType::MonsterCategoryDie;
        harness.add(ID, &config(kind, ["3", "可联机", "", "", ""], 9));
        harness.add(solo, &config(kind, ["2", "", "", "", ""], 9));

        died(&mut harness, BOSS_MONSTER, RunMode::Multi);
        died(&mut harness, BOSS_MONSTER, RunMode::Single);
        died(&mut harness, ELITE_MONSTER, RunMode::Multi);
        died(&mut harness, ELITE_MONSTER, RunMode::Single);
        died(&mut harness, HILICHURL, RunMode::Single);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
        assert_eq!(harness.progress(solo).unwrap().cur, 1);
    }

    #[test]
    fn steal_food_times_counts_a_guest_gather_in_a_listed_area() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::StealFoodTimes,
            ["1;2;3;4;5;6;7;8", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        for area_id in [2, 8, 0, 998] {
            harness.feed(WatcherEvent::MpAreaGathered { area_id });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn element_ball_counts_each_energy_item_use() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::ElementBall, ["", "", "", "", ""], 5);
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::ElementEnergyItemUsed);
        harness.feed(WatcherEvent::ElementEnergyItemUsed);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    fn interacted(harness: &mut Harness, gadget_id: GadgetId, area_id: u32) {
        harness.feed(WatcherEvent::GadgetInteractConsumed { gadget_id, area_id });
    }

    #[test]
    fn unlock_gate_temple_counts_a_listed_gadget_in_the_city_and_areas() {
        let mut harness = Harness::new();
        let gadgets = format!("{};70360068", SHRINE.0);
        let watcher = config(
            WatcherTriggerType::UnlockGateTemple,
            [&gadgets, "1", &AREA.to_string(), "", ""],
            10,
        );
        harness.add(ID, &watcher);

        interacted(&mut harness, SHRINE, AREA);
        interacted(&mut harness, SHRINE, FAR_AREA);
        interacted(&mut harness, SHRINE, LONE_AREA);
        interacted(&mut harness, GadgetId(70_360_001), AREA);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn unlock_gate_temple_refreshes_from_past_interacts_only_without_a_city() {
        let mut harness = Harness::new();
        let in_city = WatcherId::new(WatcherKind::Achievement, 2);
        interacted(&mut harness, SHRINE, LONE_AREA);
        interacted(&mut harness, SHRINE, AREA);
        interacted(&mut harness, GadgetId(70_360_068), AREA);
        interacted(&mut harness, GadgetId(70_360_001), AREA);

        let gadgets = format!("{};70360068", SHRINE.0);
        let any = config(
            WatcherTriggerType::UnlockGateTemple,
            [&gadgets, "", "", "", ""],
            10,
        );
        let city = config(
            WatcherTriggerType::UnlockGateTemple,
            [&gadgets, "1", "", "", ""],
            10,
        );
        harness.add(ID, &any);
        harness.add(in_city, &city);

        assert_eq!(harness.progress(ID).unwrap().cur, 3);
        assert_eq!(harness.progress(in_city).unwrap().cur, 0);
    }

    #[test]
    fn kill_monster_in_area_needs_a_listed_area_and_describe_id() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::KillMonsterInArea,
            ["100,101", "10201,00402", "", "", ""],
            3,
        );
        harness.add(ID, &watcher);

        for (area_id, describe_id) in [
            (Some(100), 402),
            (Some(102), 10201),
            (Some(101), 10203),
            (None, 10201),
        ] {
            harness.feed(WatcherEvent::MonsterDied {
                monster_id: HILICHURL,
                mode: RunMode::Single,
                area_id,
                describe_id,
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn the_mp_kill_kinds_read_the_describe_id_and_the_monster_id() {
        let mut harness = Harness::new();
        let by_id = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(
            ID,
            &config(
                WatcherTriggerType::MpKillMonsterNum,
                ["00402", "", "", "", ""],
                3,
            ),
        );
        harness.add(
            by_id,
            &config(
                WatcherTriggerType::MpKillMonsterIdNum,
                ["29030106", "", "", "", ""],
                3,
            ),
        );

        for (describe_id, monster_id) in [(402, HILICHURL), (403, MonsterId(29_030_106))] {
            harness.feed(WatcherEvent::MpMonsterKilled {
                describe_id,
                monster_id,
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(by_id).unwrap().cur, 1);
    }
}
