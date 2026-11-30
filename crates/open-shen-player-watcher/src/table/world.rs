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

/// Official `OpenChestWithGadgetIdWatcher`: p0 the gadgets, p1 the group's city, p2 its areas.
pub(super) fn open_chest_with_gadget_id(
    cx: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ChestOpened {
        gadget_id,
        group_area_id,
        ..
    } = *event
    else {
        return None;
    };
    let listed = id_set(config, 0).contains(&gadget_id.0);

    (listed && in_city_and_areas(cx, config, group_area_id)).then_some(Step::Add(1))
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
    let WatcherEvent::GadgetInteractConsumed {
        gadget_id, area_id, ..
    } = *event
    else {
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

/// Official `InteractGadgetWithInteractIdWatcher`: p0 the interact ids.
pub(super) fn interact_gadget_with_interact_id(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GadgetInteractConsumed { interact_id, .. } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&interact_id)
        .then_some(Step::Add(1))
}

/// Official `GadgetInteractableWatcher`: p0 the gadget.
pub(super) fn gadget_interactable(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GadgetInteractable { gadget_id } = *event else {
        return None;
    };
    (config.param(0)? == gadget_id.0).then_some(Step::Add(1))
}

/// Official `KillGadgetsBySpecificSkillWatcher`: p0 the abilities, p1 the gadgets, p2 the groups.
pub(super) fn kill_gadgets_by_specific_skill(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GadgetKilledByAbility {
        ability,
        gadget_id,
        group_id,
    } = event
    else {
        return None;
    };
    let abilities: Vec<&str> = config.params[0]
        .split([';', ','])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    let gadgets = id_set(config, 1);
    let groups = id_set(config, 2);

    let named = abilities.is_empty() || abilities.contains(&ability.as_str());
    let gadget = gadgets.is_empty() || gadgets.contains(&gadget_id.0);
    let group = groups.is_empty() || groups.contains(&group_id.0);

    (named && gadget && group).then_some(Step::Add(1))
}

/// Official `TakeGeneralRewardWatcher`: p0 the gadgets.
pub(super) fn take_general_reward(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GeneralRewardTaken { gadget_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&gadget_id.0)
        .then_some(Step::Add(1))
}

/// Official `GroupVariableSetValueToWatcher`: p0 the groups, p1 the variable, p2 its value.
pub(super) fn group_variable_set_value_to(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::GroupVariableSet {
        group_id,
        name,
        value,
    } = event
    else {
        return None;
    };
    let wanted: i64 = config.params[2].trim().parse().ok()?;
    let listed = id_set(config, 0).contains(&group_id.0);
    let named = name.as_str() == &*config.params[1];

    (listed && named && *value == wanted).then_some(Step::Add(1))
}

/// Official `WorldGatherWatcher`: p0 the groups, p1 the point types; both filled never counts.
pub(super) fn world_gather(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::WorldGathered {
        group_id,
        point_type,
    } = *event
    else {
        return None;
    };
    let groups = id_set(config, 0);
    let types = id_set(config, 1);

    let counts = match (groups.is_empty(), types.is_empty()) {
        (true, true) => true,
        (true, false) => types.contains(&point_type),
        (false, true) => groups.contains(&group_id.0),
        (false, false) => false,
    };
    counts.then_some(Step::Add(1))
}

/// Official `PlatformStartMoveWatcher`: p0 the gadgets.
pub(super) fn platform_start_move(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::PlatformStarted { gadget_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&gadget_id.0)
        .then_some(Step::Add(1))
}

/// Official `TalkNumWatcher`: every finished talk.
pub(super) fn talk_num(_: &Cx, _: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    matches!(event, WatcherEvent::TalkCompleted).then_some(Step::Add(1))
}

/// Official `EnterClimateAreaWatcher`: p0 the climate types.
pub(super) fn enter_climate_area(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::ClimateAreaEntered { climate_type } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&climate_type)
        .then_some(Step::Add(1))
}

/// Official `CaptureEnvAnimalReachNumWatcher`: p0 the gadget or monster ids.
pub(super) fn capture_env_animal_reach_num(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::EnvAnimalCaught { animal_id } = *event else {
        return None;
    };
    id_set(config, 0)
        .contains(&animal_id)
        .then_some(Step::Add(1))
}

/// Official `CaptureAnimalWatcher`: p0 material, p2 tags, p3 monsters, p1 describe ids (assumed).
pub(super) fn capture_animal(_: &Cx, config: &WatcherConfig, event: &WatcherEvent) -> Option<Step> {
    let WatcherEvent::AnimalCaptured {
        material_id,
        monster_id,
        describe_id,
        match_tags,
    } = event
    else {
        return None;
    };
    let material = config.param(0).unwrap_or(0);
    if material != 0 && material != material_id.0 {
        return None;
    }

    let monsters = id_set(config, 3);
    if !monsters.is_empty() && !monsters.contains(&monster_id.0) {
        return None;
    }
    let tags = id_set(config, 2);
    if !tags.is_empty() && !tags.iter().any(|tag| match_tags.contains(tag)) {
        return None;
    }

    let describes = id_set(config, 1);
    let described = describes.is_empty() || describe_id.is_some_and(|id| describes.contains(&id));

    described.then_some(Step::Add(1))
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

/// Official `KillMonstersWithoutVehicleWatcher`: p0 the monsters, p1 the groups, empty any.
pub(super) fn kill_monsters_without_vehicle(
    _: &Cx,
    config: &WatcherConfig,
    event: &WatcherEvent,
) -> Option<Step> {
    let WatcherEvent::KilledWithoutVehicle {
        group_id,
        monster_id,
    } = *event
    else {
        return None;
    };
    let monsters = id_set(config, 0);
    let groups = id_set(config, 1);

    let monster = monsters.is_empty() || monsters.contains(&monster_id.0);
    let group = groups.is_empty() || groups.contains(&group_id.0);

    (monster && group).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_player_core::dungeon_records::RunMode;
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::{GadgetId, GroupId, ItemId, MonsterId, SceneId};

    use crate::input::WatcherEvent;
    use crate::state::{WatcherConfig, WatcherId, WatcherKind};
    use crate::testing::{AREA, BOSS_MONSTER, CHEST, ELITE_MONSTER, FAR_AREA, Harness, config};

    const ID: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);
    const HILICHURL: MonsterId = MonsterId(21_010_101);
    /// In no city of the test pack.
    const LONE_AREA: u32 = 600;
    const SHRINE: GadgetId = GadgetId(70_360_041);
    const CAPTURE_NET: u32 = 220_043;
    const WISP: u32 = 28_050_101;
    const WISP_TAG: u32 = 1002;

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
                group_area_id: area,
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn open_chest_with_gadget_id_filters_by_the_chest_group_s_area_not_the_chest_s() {
        let mut harness = Harness::new();
        let gadgets = CHEST.0.to_string();
        let areas = AREA.to_string();
        let watcher = config(
            WatcherTriggerType::OpenChestWithGadgetId,
            [&gadgets, "1", &areas, "", ""],
            10,
        );
        harness.add(ID, &watcher);
        let opened = |area_id, group_area_id| WatcherEvent::ChestOpened {
            scene_id: SceneId(3),
            gadget_id: CHEST,
            area_id,
            group_area_id,
        };

        harness.feed(opened(LONE_AREA, AREA));
        harness.feed(opened(AREA, LONE_AREA));
        harness.feed(opened(AREA, FAR_AREA));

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
        harness.feed(WatcherEvent::GadgetInteractConsumed {
            gadget_id,
            area_id,
            interact_id: 0,
        });
    }

    #[test]
    fn interact_gadget_with_interact_id_counts_a_listed_interact() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::InteractGadgetWithInteractId,
            ["87,88,89", "", "", "", ""],
            5,
        );
        harness.add(ID, &watcher);

        for interact_id in [88, 90, 89] {
            harness.feed(WatcherEvent::GadgetInteractConsumed {
                gadget_id: SHRINE,
                area_id: 0,
                interact_id,
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    fn gathered(harness: &mut Harness, group_id: u32, point_type: u32) {
        harness.feed(WatcherEvent::WorldGathered {
            group_id: GroupId(group_id),
            point_type,
        });
    }

    #[test]
    fn capture_env_animal_reach_num_counts_a_listed_animal() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::CaptureEnvAnimalReachNum,
            ["28050105", "", "", "", ""],
            8,
        );
        harness.add(ID, &watcher);

        for animal_id in [28_010_201, 28_050_105, 70_590_006] {
            harness.feed(WatcherEvent::EnvAnimalCaught { animal_id });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    fn captured(harness: &mut Harness, material: u32, monster: u32, describe_id: Option<u32>) {
        harness.feed(WatcherEvent::AnimalCaptured {
            material_id: ItemId(material),
            monster_id: MonsterId(monster),
            describe_id,
            match_tags: BTreeSet::from([WISP_TAG]),
        });
    }

    #[test]
    fn capture_animal_counts_a_capture_with_its_net_and_a_matching_tag() {
        let mut harness = Harness::new();
        let with_tag = WatcherId::new(WatcherKind::Achievement, 2);
        let other_tag = WatcherId::new(WatcherKind::Achievement, 3);
        let row = |tag| {
            config(
                WatcherTriggerType::CaptureAnimal,
                ["220043", "", tag, "", ""],
                9,
            )
        };
        harness.add(with_tag, &row("1002"));
        harness.add(other_tag, &row("1003"));

        captured(&mut harness, CAPTURE_NET, WISP, None);
        captured(&mut harness, 220_046, WISP, None);

        assert_eq!(harness.progress(with_tag).unwrap().cur, 1);
        assert_eq!(harness.progress(other_tag).unwrap().cur, 0);
    }

    #[test]
    fn capture_animal_counts_only_a_listed_monster() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::CaptureAnimal,
            ["220043", "", "", "28050101;28050102", ""],
            9,
        );
        harness.add(ID, &watcher);

        captured(&mut harness, CAPTURE_NET, WISP, None);
        captured(&mut harness, CAPTURE_NET, 28_030_401, None);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn capture_animal_reads_p1_as_describe_ids_and_skips_a_monster_with_none() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::CaptureAnimal,
            ["", "28050", "", "", ""],
            9,
        );
        harness.add(ID, &watcher);

        captured(&mut harness, CAPTURE_NET, WISP, Some(28_050));
        captured(&mut harness, CAPTURE_NET, WISP, Some(28_030));
        captured(&mut harness, CAPTURE_NET, WISP, None);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn world_gather_counts_a_listed_group_or_a_listed_point_type() {
        let mut harness = Harness::new();
        let by_type = WatcherId::new(WatcherKind::Achievement, 2);
        let any = WatcherId::new(WatcherKind::Achievement, 3);
        let both = WatcherId::new(WatcherKind::Achievement, 4);
        let gather = WatcherTriggerType::WorldGather;
        harness.add(ID, &config(gather, ["302001005", "", "", "", ""], 7));
        harness.add(by_type, &config(gather, ["", "1001;1002", "", "", ""], 7));
        harness.add(any, &config(gather, ["", "", "", "", ""], 7));
        harness.add(both, &config(gather, ["302001005", "1001", "", "", ""], 7));

        gathered(&mut harness, 302_001_005, 1001);
        gathered(&mut harness, 302_001_012, 1002);
        gathered(&mut harness, 133_003_001, 3001);

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(by_type).unwrap().cur, 2);
        assert_eq!(harness.progress(any).unwrap().cur, 3);
        assert_eq!(harness.progress(both).unwrap().cur, 0);
    }

    #[test]
    fn platform_start_move_counts_a_listed_platform() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::PlatformStartMove,
            ["70720214", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        for gadget_id in [70_950_095, 70_720_214] {
            harness.feed(WatcherEvent::PlatformStarted {
                gadget_id: GadgetId(gadget_id),
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn talk_num_counts_every_finished_talk() {
        let mut harness = Harness::new();
        let watcher = config(WatcherTriggerType::TalkNum, ["", "", "", "", ""], 10_000);
        harness.add(ID, &watcher);

        harness.feed(WatcherEvent::TalkCompleted);
        harness.feed(WatcherEvent::TalkCompleted);

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn enter_climate_area_counts_a_listed_climate_type() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::EnterClimateArea,
            ["8", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        for climate_type in [3, 8] {
            harness.feed(WatcherEvent::ClimateAreaEntered { climate_type });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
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

    #[test]
    fn gadget_interactable_counts_its_gadget_turning_interactable() {
        let mut harness = Harness::new();
        let watcher = config(
            WatcherTriggerType::GadgetInteractable,
            ["70510009", "", "", "", ""],
            1,
        );
        harness.add(ID, &watcher);

        for gadget_id in [SHRINE.0, 70_510_009] {
            harness.feed(WatcherEvent::GadgetInteractable {
                gadget_id: GadgetId(gadget_id),
            });
        }

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
    }

    #[test]
    fn kill_gadgets_by_specific_skill_counts_a_kill_every_filled_param_lists() {
        let mut harness = Harness::new();
        let shield = "SceneObj_Area_Common_Property_Prop_HiliSeaLookoutShield_01";
        let kind = WatcherTriggerType::KillGadgetsBySpecificSkill;
        let any = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(
            ID,
            &config(kind, [shield, "70290058", "144001074,144001102", "", ""], 5),
        );
        harness.add(any, &config(kind, ["", "", "", "", ""], 5));
        let killed = |ability: &str, gadget_id, group_id| WatcherEvent::GadgetKilledByAbility {
            ability: ability.to_owned(),
            gadget_id: GadgetId(gadget_id),
            group_id: GroupId(group_id),
        };

        harness.feed(killed(shield, 70_290_058, 144_001_102));
        harness.feed(killed("Avatar_Sword_Attack", 70_290_058, 144_001_102));
        harness.feed(killed(shield, 70_290_059, 144_001_102));
        harness.feed(killed(shield, 70_290_058, 144_001_200));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(any).unwrap().cur, 4);
    }

    #[test]
    fn kill_monsters_without_vehicle_counts_a_kill_every_filled_param_lists() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::KillMonstersWithoutVehicle;
        let any = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(
            ID,
            &config(kind, ["21010101", "144001074,144001102", "", "", ""], 5),
        );
        harness.add(any, &config(kind, ["", "", "", "", ""], 5));
        let killed = |monster_id, group_id| WatcherEvent::KilledWithoutVehicle {
            group_id: GroupId(group_id),
            monster_id,
        };

        harness.feed(killed(HILICHURL, 144_001_102));
        harness.feed(killed(MonsterId(21_010_201), 144_001_102));
        harness.feed(killed(HILICHURL, 144_001_200));

        assert_eq!(harness.progress(ID).unwrap().cur, 1);
        assert_eq!(harness.progress(any).unwrap().cur, 3);
    }

    #[test]
    fn take_general_reward_counts_a_take_of_a_listed_gadget() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::TakeGeneralReward;
        harness.add(ID, &config(kind, ["70950021", "", "", "", ""], 18));
        let taken = |gadget_id| WatcherEvent::GeneralRewardTaken {
            gadget_id: GadgetId(gadget_id),
        };

        harness.feed(taken(70_950_021));
        harness.feed(taken(70_330_041));
        harness.feed(taken(70_950_021));

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }

    #[test]
    fn group_variable_set_value_to_counts_a_listed_group_setting_its_variable_to_the_value() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::GroupVariableSetValueTo;
        let groups = "155002024,155003017";
        harness.add(ID, &config(kind, [groups, "isfinished", "1", "", ""], 9));
        let set = |group_id, name: &str, value| WatcherEvent::GroupVariableSet {
            group_id: GroupId(group_id),
            name: name.to_owned(),
            value,
        };

        harness.feed(set(155_003_017, "isfinished", 1));
        harness.feed(set(155_003_017, "isfinished", 1));
        harness.feed(set(155_003_017, "isfinished", 0));
        harness.feed(set(155_003_017, "is_finished", 1));
        harness.feed(set(155_005_010, "isfinished", 1));

        assert_eq!(harness.progress(ID).unwrap().cur, 2);
    }
}
