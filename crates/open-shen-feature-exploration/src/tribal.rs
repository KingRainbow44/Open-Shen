//! Natlan's tribal reputation, recovered from the 7.2 data on official `CityReputation`'s rules.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::CondKind;
use open_shen_player_core::basic::is_open as is_state_open;
use open_shen_player_core::basic::open_state;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{ExplorationTables, ResourcePack};
use open_shen_types::{ItemCount, ItemId, MainQuestId, Retcode};
use tracing::warn;

use crate::explore::{self, AreaExplore};
use crate::reward::{self, RewardPlan};
use crate::{CityId, conds, open_state as names};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TribeId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Tribes(pub BTreeMap<TribeId, TribeReputation>);

/// A tribe starts at level 0, the first `TribalReputationLevel` row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TribeReputation {
    pub level: u32,
    pub exp: u32,
    pub level_rewards: BTreeSet<u32>,
    pub explore_rewards: BTreeSet<u32>,
    pub parent_quest_rewards: BTreeSet<MainQuestId>,
}

/// `[game.exploration]`; read only for a tribe whose `openState` resolves to no id.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TribalRules {
    pub open_when_unresolved: bool,
}

impl Default for TribalRules {
    fn default() -> Self {
        Self {
            open_when_unresolved: true,
        }
    }
}

/// One `warn!` per tribe open state the 7.2 data names but no known id backs.
pub(crate) fn warn_unresolved(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.exploration().tribes.iter() {
        if !row.open_state.is_empty() && names::by_name(&row.open_state).is_none() {
            warn!(
                "tribe {}: open state {} has no known id; `tribal_open_when_unresolved` decides",
                row.tribe_id, row.open_state
            );
        }
    }
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let mut entity = world.entity_mut(player);
    let mut tribes = entity.entry::<Tribes>().or_default().into_mut();
    for row in data.exploration().tribes.iter() {
        tribes.0.entry(TribeId(row.tribe_id)).or_default();
    }
}

/// The tribe whose `virtualItemId` is `item`: obtaining it pays that tribe's exp.
pub(crate) fn tribe_of_exp_item(data: &ResourcePack, item: ItemId) -> Option<TribeId> {
    data.exploration()
        .tribes
        .iter()
        .find(|row| row.virtual_item_id == item)
        .map(|row| TribeId(row.tribe_id))
}

/// The exp feed: every tribe exp item obtained, from any source.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    for item in items {
        if let Some(tribe) = tribe_of_exp_item(&data, item.item_id) {
            add_exp(world, event.player, tribe, item.count);
        }
    }
}

/// Official `CityReputation::addExp` and `tryLevelup`: the last level keeps no exp past its row.
pub fn add_exp(world: &mut World, player: Entity, tribe: TribeId, exp: u32) {
    let Some(mut record) = record(world, player, tribe) else {
        return;
    };
    if exp == 0 {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let was_last = is_last_level(tables, tribe, &record);
    record.exp = record.exp.saturating_add(exp);
    level_up(tables, tribe, &mut record);
    let is_last = is_last_level(tables, tribe, &record);
    store(world, player, tribe, record);

    if is_last && !was_last {
        open_state::recheck(world, player, CondKind::TribalReputationFinishNum);
    }
}

fn level_up(tables: &ExplorationTables, tribe: TribeId, record: &mut TribeReputation) {
    let Some(mut row) = tables.tribe_levels.get((tribe.0, record.level)) else {
        return;
    };
    let max = max_level(tables, tribe);
    while record.exp >= row.next_level_exp && record.level < max {
        let Some(next) = tables.tribe_levels.get((tribe.0, record.level + 1)) else {
            break;
        };
        record.exp -= row.next_level_exp;
        record.level += 1;
        row = next;
    }
    if record.level >= max && record.exp > row.next_level_exp {
        record.exp = row.next_level_exp;
    }
}

/// A tribe with no level rows never counts as finished.
fn is_last_level(tables: &ExplorationTables, tribe: TribeId, record: &TribeReputation) -> bool {
    let has_rows = tables.tribe_levels.contains((tribe.0, 0));
    has_rows && record.level >= max_level(tables, tribe)
}

fn max_level(tables: &ExplorationTables, tribe: TribeId) -> u32 {
    tables
        .tribe_levels
        .iter()
        .filter(|row| row.tribe_id == tribe.0)
        .map(|row| row.level)
        .max()
        .unwrap_or(0)
}

/// Tribes of `city` at their last level row.
pub fn finish_num(world: &World, player: Entity, city: CityId) -> u32 {
    let Some(tribes) = world.get::<Tribes>(player) else {
        return 0;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let finished = tables.tribes.iter().filter(|row| {
        let tribe = TribeId(row.tribe_id);
        row.city_id == city.0
            && tribes
                .0
                .get(&tribe)
                .is_some_and(|record| is_last_level(tables, tribe, record))
    });

    u32::try_from(finished.count()).unwrap_or(u32::MAX)
}

pub fn level(world: &World, player: Entity, tribe: TribeId) -> Option<u32> {
    let tribes = world.get::<Tribes>(player)?;
    tribes.0.get(&tribe).map(|record| record.level)
}

fn record(world: &World, player: Entity, tribe: TribeId) -> Option<TribeReputation> {
    world.get::<Tribes>(player)?.0.get(&tribe).cloned()
}

fn store(world: &mut World, player: Entity, tribe: TribeId, record: TribeReputation) {
    let mut entity = world.entity_mut(player);
    let mut tribes = entity.entry::<Tribes>().or_default().into_mut();
    tribes.0.insert(tribe, record);
}

/// A resolved id always wins; only an unknown name reads `TribalRules`.
fn check_open(world: &World, player: Entity, tribe: TribeId) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribes
        .get(tribe.0)
        .ok_or(Retcode::FAIL)?;
    let name = row.open_state.as_str();
    let open = if name.is_empty() || name == "OPEN_STATE_NONE" {
        true
    } else if let Some(id) = names::by_name(name) {
        is_state_open(world, player, id)
    } else {
        let rules = world.get_resource::<TribalRules>().copied();
        rules.unwrap_or_default().open_when_unresolved
    };
    if !open {
        return Err(Retcode::TRIBAL_REPUTATION_NOT_OPEN);
    }

    Ok(())
}

/// As official `takeLevelReward`; the 7.2 request carrying it is not recovered yet.
pub fn take_level_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    level: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.level_rewards.contains(&level) {
        return Err(Retcode::TRIBAL_REPUTATION_LEVEL_TAKEN);
    }
    if record.level < level {
        return Err(Retcode::TRIBAL_REPUTATION_LEVEL_NOT_REACH);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribe_levels
        .get((tribe.0, level))
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReasonType::CITY_REPUTATION_LEVEL;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.level_rewards.insert(level);
    Ok(claim(world, player, tribe, record, plan))
}

/// As official `takeExploreReward`, over the tribe's own areas.
pub fn take_explore_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    explore_id: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.explore_rewards.contains(&explore_id) {
        return Err(Retcode::TRIBAL_REPUTATION_TAKEN_EXPLORE_REWARD);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let row = tables
        .tribe_explores
        .get(explore_id)
        .filter(|row| row.tribe_id == tribe.0)
        .ok_or(Retcode::FAIL)?;
    let areas = tables.tribes.get(tribe.0).ok_or(Retcode::FAIL)?;
    let empty = AreaExplore::default();
    let explored = world.get::<AreaExplore>(player).unwrap_or(&empty);
    if explore::percent(tables, explored, &areas.explore_area_vec) < row.explore_progress {
        return Err(Retcode::TRIBAL_REPUTATION_EXPLORE_NOT_REACH);
    }
    let reason = ActionReasonType::CITY_REPUTATION_EXPLORE;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.explore_rewards.insert(explore_id);
    Ok(claim(world, player, tribe, record, plan))
}

/// As official `takeParentQuestReward`.
pub fn take_parent_quest_reward(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    main: MainQuestId,
) -> Result<Vec<ItemCount>, Retcode> {
    check_open(world, player, tribe)?;
    let mut record = record(world, player, tribe).ok_or(Retcode::FAIL)?;
    if record.parent_quest_rewards.contains(&main) {
        return Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_TAKEN);
    }
    if !conds::parent_quest_finished(world, player, main) {
        return Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_UNFINISH);
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .exploration()
        .tribe_quests
        .get(main)
        .filter(|row| row.tribe_id == tribe.0)
        .ok_or(Retcode::FAIL)?;
    let reason = ActionReasonType::CITY_REPUTATION_QUEST;
    let plan = reward::check(world, player, row.reward_id, reason)?;

    record.parent_quest_rewards.insert(main);
    Ok(claim(world, player, tribe, record, plan))
}

/// Stores the claim before paying, so a reward paying this tribe's exp lands on the new record.
fn claim(
    world: &mut World,
    player: Entity,
    tribe: TribeId,
    record: TribeReputation,
    plan: RewardPlan,
) -> Vec<ItemCount> {
    store(world, player, tribe, record);
    reward::pay(world, player, &plan);
    plan.shown
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::item::ObtainedItem;

    use super::*;
    use crate::testing::*;

    fn tribe() -> TribeId {
        TribeId(TRIBE)
    }

    fn record(harness: &Harness) -> TribeReputation {
        harness.world.get::<Tribes>(harness.player).unwrap().0[&tribe()].clone()
    }

    fn obtain(harness: &mut Harness, item: ItemId, count: u32) {
        let obtained = ObtainedItem {
            item_id: item,
            count,
            guid: None,
            new: false,
            by_overflow_transform: false,
        };
        let kind = PlayerEventKind::ItemsObtained {
            items: vec![obtained],
            reason: ActionReasonType::QUEST_REWARD,
        };
        emit_player(&mut harness.world, harness.player, kind);
        harness.settle();
    }

    #[test]
    fn login_gives_every_tribe_a_level_0_record() {
        let harness = Harness::new();

        let tribes = harness.world.get::<Tribes>(harness.player).unwrap();
        let ids: Vec<_> = tribes.0.keys().copied().collect();
        assert_eq!(ids, [tribe(), TribeId(TRIBE_CLOSED)]);
        assert_eq!(record(&harness), TribeReputation::default());
    }

    #[test]
    fn a_tribe_exp_item_adds_exp_to_its_tribe() {
        let mut harness = Harness::new();

        obtain(&mut harness, TRIBE_EXP_ITEM, 30);
        obtain(&mut harness, GEM, 30);

        assert_eq!((record(&harness).level, record(&harness).exp), (0, 30));
    }

    #[test]
    fn exp_levels_up_through_next_level_exp() {
        let mut harness = Harness::new();

        add_exp(&mut harness.world, harness.player, tribe(), 150);

        assert_eq!((record(&harness).level, record(&harness).exp), (1, 50));
    }

    #[test]
    fn exp_past_the_last_level_is_clamped_and_the_level_stays() {
        let mut harness = Harness::new();

        add_exp(&mut harness.world, harness.player, tribe(), 10_000);
        add_exp(&mut harness.world, harness.player, tribe(), 10);

        assert_eq!((record(&harness).level, record(&harness).exp), (2, 0));
    }

    #[test]
    fn a_level_reward_needs_the_level_and_pays_once() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let early = take_level_reward(world, player, tribe(), 1);
        add_exp(world, player, tribe(), 100);
        let first = take_level_reward(world, player, tribe(), 1);
        let again = take_level_reward(world, player, tribe(), 1);

        assert_eq!(early, Err(Retcode::TRIBAL_REPUTATION_LEVEL_NOT_REACH));
        assert_eq!(first.map(|items| items.len()), Ok(1));
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_LEVEL_TAKEN));
        assert_eq!(harness.count(GEM), LEVEL_1_GEMS);
    }

    #[test]
    fn an_explore_reward_needs_the_percent_of_the_tribe_areas() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let early = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        explore::add_points(world, player, AREA_1, 100);
        let elsewhere = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        explore::add_points(world, player, AREA_2, 5);
        let reached = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);
        let again = take_explore_reward(world, player, tribe(), TRIBE_EXPLORE_20);

        assert_eq!(early, Err(Retcode::TRIBAL_REPUTATION_EXPLORE_NOT_REACH));
        assert_eq!(elsewhere, early);
        assert!(reached.is_ok());
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_TAKEN_EXPLORE_REWARD));
        assert_eq!((record(&harness).level, record(&harness).exp), (0, 50));
    }

    #[test]
    fn a_parent_quest_reward_needs_its_quest_finished() {
        let mut harness = Harness::new();
        let main = MainQuestId(TRIBE_PARENT_QUEST);

        let unfinished =
            take_parent_quest_reward(&mut harness.world, harness.player, tribe(), main);
        harness.finish_parent_quest(TRIBE_PARENT_QUEST);
        let (world, player) = (&mut harness.world, harness.player);
        let finished = take_parent_quest_reward(world, player, tribe(), main);
        let again = take_parent_quest_reward(world, player, tribe(), main);

        assert_eq!(
            unfinished,
            Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_UNFINISH)
        );
        assert!(finished.is_ok());
        assert_eq!(again, Err(Retcode::TRIBAL_REPUTATION_PARENT_QUEST_TAKEN));
    }

    #[test]
    fn a_closed_tribe_is_refused_as_not_open() {
        let mut harness = Harness::new();
        let closed = TribeId(TRIBE_CLOSED);

        let rsp = take_level_reward(&mut harness.world, harness.player, closed, 0);

        assert_eq!(rsp, Err(Retcode::TRIBAL_REPUTATION_NOT_OPEN));
    }

    #[test]
    fn an_unresolved_open_state_follows_the_fallback_switch() {
        let mut harness = Harness::new();
        add_exp(&mut harness.world, harness.player, tribe(), 100);
        let rules = TribalRules {
            open_when_unresolved: false,
        };
        harness.world.insert_resource(rules);

        let refused = take_level_reward(&mut harness.world, harness.player, tribe(), 1);

        assert_eq!(refused, Err(Retcode::TRIBAL_REPUTATION_NOT_OPEN));
    }

    #[test]
    fn the_finish_num_cond_counts_tribes_at_their_last_level() {
        let mut harness = Harness::new();
        let before = harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 1]);

        add_exp(&mut harness.world, harness.player, tribe(), 200);

        assert!(!before);
        assert_eq!(
            finish_num(&harness.world, harness.player, CityId(TRIBE_CITY)),
            1
        );
        assert!(harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 1]));
        assert!(!harness.cond_holds(CondKind::TribalReputationFinishNum, [TRIBE_CITY, 2]));
    }
}
