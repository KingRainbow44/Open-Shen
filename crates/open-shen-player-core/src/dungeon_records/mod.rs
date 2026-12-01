//! The player's dungeon records: first passes, today's clears and the weekly boss discounts.

mod boss_chest;
mod entry;
mod persist;
mod roster;
mod weekly_boss;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_resources::{DungeonRow, reward};
use open_shen_types::{
    ConfigId, DungeonId, GroupId, ItemCount, ItemLimitType, SceneId, UnixMillis,
};
use tracing::warn;

use crate::event::{PlayerEvent, PlayerEventKind, emit_player};
use crate::item::{ActionReason, check_and_record_reward, grant_or_mail};

pub use boss_chest::{
    boss_chest_takes, count_boss_chest_take, count_dungeon_boss_chest_take, dungeon_boss_chest_full,
};
pub use entry::entry_info;
pub use persist::DUNGEON_RECORDS;
pub use roster::roster_dungeons;
pub use weekly_boss::{
    WeeklyBossCost, WeeklyBossRules, count_weekly_discount, discount_info, is_weekly_boss_chest,
    week_day, weekly_boss_cost,
};

/// `DungeonExcelConfigData.involveType` values that allow co-op; 7.2 uses only the middle one.
const INVOLVE_ONLY_MULTIPLE: &str = "INVOLVE_ONLY_MULTIPLE";
const INVOLVE_SINGLE_MULTIPLE: &str = "INVOLVE_SINGLE_MULTIPLE";
const INVOLVE_DYNAMIC_MULTIPLE: &str = "INVOLVE_DYNAMIC_MULTIPLE";

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct DungeonRecords {
    pub passed: BTreeSet<DungeonId>,
    /// Successes since the daily reset, official `DungeonRecordBin.enter_count`.
    pub daily: BTreeMap<DungeonId, u32>,
    pub weekly_boss: WeeklyBoss,
    pub boss_chests: BossChestTakes,
}

/// Official `PlayerSceneComp`'s open-world boss chest takes and `PlayerDungeonComp`'s per serial.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BossChestTakes {
    pub scenes: BTreeMap<SceneId, SceneBossChests>,
    /// Every open-world take ever, which `WORLD_BOSS_REWARD` refreshes from.
    pub total: u32,
    /// By `DungeonSerialConfigData` id: every dungeon of a serial shares its count.
    pub serials: BTreeMap<u32, SerialBossChest>,
}

/// Official `DungeonSerialBossChestBin`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SerialBossChest {
    pub takes: u32,
    /// Once in an earlier week, `takes` starts over.
    pub last_take: UnixMillis,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneBossChests {
    /// The scene's last take; once it is in an earlier week, every chest of the scene starts over.
    pub last_take: UnixMillis,
    pub takes: BTreeMap<(GroupId, ConfigId), u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeeklyBoss {
    pub discounts_used: u32,
    /// Official `last_weekly_boss_resin_discount_time_`: a claim in a later week starts over.
    pub last_discount: UnixMillis,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonOutcome {
    Success,
    Fail,
    Cancel,
}

/// Official `is_mp_mode` of the run: a co-op success passes no first pass reward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Single,
    Multi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstPass {
    Yes,
    No,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SettleRewards {
    pub first_pass: Vec<ItemCount>,
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.persist(DUNGEON_RECORDS);
    registrar.on_event::<PlayerEvent>(on_player_event);
}

/// Official `enterDungeon`'s player side: the row and its `limitLevel`.
pub fn check_enter(world: &World, player: Entity, dungeon: DungeonId) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .dungeon()
        .dungeons
        .get(dungeon)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    if level < row.limit_level {
        return Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT);
    }
    Ok(())
}

/// Official `isCanMulEnter`; the caller picks the retcode, official answers `FAIL`.
pub fn can_multi_enter(world: &World, player: Entity, dungeon: DungeonId) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.dungeon().dungeons.get(dungeon) else {
        return false;
    };
    match row.involve_type.as_str() {
        INVOLVE_ONLY_MULTIPLE | INVOLVE_SINGLE_MULTIPLE => true,
        INVOLVE_DYNAMIC_MULTIPLE => world
            .get::<DungeonRecords>(player)
            .is_some_and(|records| records.passed.contains(&dungeon)),
        _ => false,
    }
}

/// Official `onDungeonSucceed`; anything but a success records nothing.
pub fn settle(
    world: &mut World,
    player: Entity,
    dungeon: DungeonId,
    outcome: DungeonOutcome,
    mode: RunMode,
) -> SettleRewards {
    if outcome != DungeonOutcome::Success {
        return SettleRewards::default();
    }

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
    *records.daily.entry(dungeon).or_default() += 1;
    let first_pass = if mode == RunMode::Single && records.passed.insert(dungeon) {
        FirstPass::Yes
    } else {
        FirstPass::No
    };

    let rewards = match first_pass {
        FirstPass::Yes => grant_first_pass(world, player, dungeon),
        FirstPass::No => SettleRewards::default(),
    };
    let finished = PlayerEventKind::DungeonFinished {
        dungeon_id: dungeon,
        first_pass,
        mode,
    };
    emit_player(world, player, finished);

    rewards
}

/// Official `grantReward` of the first pass reward; a reward with no row grants nothing.
fn grant_first_pass(world: &mut World, player: Entity, dungeon: DungeonId) -> SettleRewards {
    let data = world.resource::<GameData>().0.clone();
    let Some(reward_id) = data
        .dungeon()
        .dungeons
        .get(dungeon)
        .map(DungeonRow::first_pass_reward)
        .filter(|id| id.0 != 0)
    else {
        return SettleRewards::default();
    };
    let items = match reward::items(&data, reward_id) {
        Ok(items) => items,
        Err(error) => {
            warn!("dungeon {dungeon} first pass grants nothing: {error}");
            return SettleRewards::default();
        }
    };

    let reason = ActionReason::limited(
        ActionReasonType::DUNGEON_FIRST_PASS,
        ItemLimitType::DUNGEON_FIRST_PASS_REWARD,
    );
    if check_and_record_reward(world, player, reward_id, reason.item_limit) {
        grant_or_mail(world, player, &items, reason);
    }

    SettleRewards { first_pass: items }
}

/// Official `isSameDay` on the daily record: a reset clears today's clears.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }
    if let Some(mut records) = world.get_mut::<DungeonRecords>(event.player)
        && !records.daily.is_empty()
    {
        records.daily.clear();
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{DungeonRow, DungeonTables, ResourcePack, Table};
    use open_shen_types::{ItemId, RewardId};

    use super::*;
    use crate::basic::testing::{FINE_ORE, Harness, LEVEL_2_REWARD, NOW, test_pack};

    const FIRST_PASS: DungeonId = DungeonId(4044);
    const NO_REWARD: DungeonId = DungeonId(5);
    /// A first pass reward no `RewardExcelConfigData` row backs, as every one in 7.2.
    const MISSING_REWARD: DungeonId = DungeonId(4045);
    const SOLO: DungeonId = DungeonId(6);
    const CO_OP: DungeonId = DungeonId(5008);
    const CO_OP_ONLY: DungeonId = DungeonId(7001);
    const DYNAMIC: DungeonId = DungeonId(7002);
    /// A 3.4 dungeon whose server reward differs from its client preview.
    const SERVER_REWARD: DungeonId = DungeonId(4011);

    fn pack() -> ResourcePack {
        let row = |id, limit_level, reward| DungeonRow {
            id,
            limit_level,
            first_pass_reward_preview_id: reward,
            ..DungeonRow::default()
        };
        let involving = |id, involve: &str| DungeonRow {
            involve_type: involve.to_owned(),
            ..row(id, 1, RewardId(0))
        };
        let rows = vec![
            row(FIRST_PASS, 1, LEVEL_2_REWARD),
            row(NO_REWARD, 60, RewardId(0)),
            row(MISSING_REWARD, 1, RewardId(10_311)),
            involving(SOLO, "INVOLVE_ONLY_SINGLE"),
            involving(CO_OP, "INVOLVE_SINGLE_MULTIPLE"),
            involving(CO_OP_ONLY, "INVOLVE_ONLY_MULTIPLE"),
            involving(DYNAMIC, "INVOLVE_DYNAMIC_MULTIPLE"),
            DungeonRow {
                first_pass_reward_id: LEVEL_2_REWARD,
                ..row(SERVER_REWARD, 1, RewardId(10_311))
            },
        ];
        let mut pack = test_pack();
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", rows).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    fn harness() -> Harness {
        Harness::restored_on(pack(), &SaveEnvelope::default(), NOW, true)
    }

    fn mora(harness: &Harness) -> u32 {
        crate::item::count(&harness.world, harness.player, ItemId(202))
    }

    fn finished(harness: &Harness) -> Vec<(DungeonId, FirstPass)> {
        harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::DungeonFinished {
                    dungeon_id,
                    first_pass,
                    ..
                } => Some((dungeon_id, first_pass)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_first_pass_reward_is_granted_once() {
        let mut harness = harness();
        let player = harness.player;
        let before = mora(&harness);

        let first = settle(
            &mut harness.world,
            player,
            FIRST_PASS,
            DungeonOutcome::Success,
            RunMode::Single,
        );
        let second = settle(
            &mut harness.world,
            player,
            FIRST_PASS,
            DungeonOutcome::Success,
            RunMode::Single,
        );
        harness.settle();

        let ore = ItemCount {
            item: FINE_ORE,
            count: 3,
        };
        assert!(first.first_pass.contains(&ore));
        assert!(second.first_pass.is_empty());
        assert_eq!(mora(&harness) - before, 10_000);
        let expected = [(FIRST_PASS, FirstPass::Yes), (FIRST_PASS, FirstPass::No)];
        assert_eq!(finished(&harness), expected);
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert_eq!(records.daily.get(&FIRST_PASS), Some(&2));
    }

    #[test]
    fn a_failed_run_records_nothing() {
        let mut harness = harness();
        let player = harness.player;

        for outcome in [DungeonOutcome::Fail, DungeonOutcome::Cancel] {
            settle(
                &mut harness.world,
                player,
                FIRST_PASS,
                outcome,
                RunMode::Single,
            );
        }
        harness.settle();

        let records = harness.world.get::<DungeonRecords>(player).cloned();
        assert_eq!(records.unwrap_or_default(), DungeonRecords::default());
        assert!(finished(&harness).is_empty());
    }

    #[test]
    fn a_co_op_success_counts_but_gives_no_first_pass() {
        let mut harness = harness();
        let player = harness.player;
        let before = mora(&harness);

        let rewards = settle(
            &mut harness.world,
            player,
            FIRST_PASS,
            DungeonOutcome::Success,
            RunMode::Multi,
        );
        harness.settle();

        assert!(rewards.first_pass.is_empty());
        assert_eq!(mora(&harness), before);
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert!(records.passed.is_empty());
        assert_eq!(records.daily.get(&FIRST_PASS), Some(&1));
    }

    #[test]
    fn a_first_pass_reward_without_a_row_passes_with_nothing() {
        let mut harness = harness();
        let player = harness.player;

        let rewards = settle(
            &mut harness.world,
            player,
            MISSING_REWARD,
            DungeonOutcome::Success,
            RunMode::Single,
        );
        harness.settle();

        assert!(rewards.first_pass.is_empty());
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert!(records.passed.contains(&MISSING_REWARD));
    }

    #[test]
    fn the_server_first_pass_reward_is_granted_over_the_client_preview() {
        let mut harness = harness();
        let player = harness.player;
        let before = mora(&harness);

        let rewards = settle(
            &mut harness.world,
            player,
            SERVER_REWARD,
            DungeonOutcome::Success,
            RunMode::Single,
        );
        harness.settle();

        let ore = ItemCount {
            item: FINE_ORE,
            count: 3,
        };
        assert!(rewards.first_pass.contains(&ore));
        assert_eq!(mora(&harness) - before, 10_000);
    }

    #[test]
    fn the_daily_count_resets_on_daily_refresh() {
        let mut harness = harness();
        let player = harness.player;
        settle(
            &mut harness.world,
            player,
            FIRST_PASS,
            DungeonOutcome::Success,
            RunMode::Single,
        );
        harness.settle();

        emit_player(
            &mut harness.world,
            player,
            PlayerEventKind::DailyRefresh { boundaries: 1 },
        );
        harness.settle();

        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert!(records.daily.is_empty());
        assert!(records.passed.contains(&FIRST_PASS));
    }

    #[test]
    fn a_dungeon_above_the_player_level_cannot_be_entered() {
        let harness = harness();

        let low = check_enter(&harness.world, harness.player, FIRST_PASS);
        let high = check_enter(&harness.world, harness.player, NO_REWARD);
        let unknown = check_enter(&harness.world, harness.player, DungeonId(404));

        assert_eq!(low, Ok(()));
        assert_eq!(high, Err(Retcode::DUNGEON_ENTER_LEVEL_LIMIT));
        assert_eq!(unknown, Err(Retcode::NOT_FOUND_CONFIG));
    }

    #[test]
    fn a_co_op_dungeon_can_be_entered_together() {
        let harness = harness();

        assert!(can_multi_enter(&harness.world, harness.player, CO_OP));
        assert!(can_multi_enter(&harness.world, harness.player, CO_OP_ONLY));
    }

    #[test]
    fn a_solo_or_unknown_dungeon_cannot_be_entered_together() {
        let harness = harness();

        assert!(!can_multi_enter(&harness.world, harness.player, SOLO));
        assert!(!can_multi_enter(
            &harness.world,
            harness.player,
            DungeonId(404)
        ));
    }

    #[test]
    fn a_dynamic_dungeon_can_be_entered_together_once_passed() {
        let mut harness = harness();
        let player = harness.player;
        let before = can_multi_enter(&harness.world, player, DYNAMIC);

        settle(
            &mut harness.world,
            player,
            DYNAMIC,
            DungeonOutcome::Success,
            RunMode::Single,
        );

        assert!(!before);
        assert!(can_multi_enter(&harness.world, player, DYNAMIC));
    }
}
