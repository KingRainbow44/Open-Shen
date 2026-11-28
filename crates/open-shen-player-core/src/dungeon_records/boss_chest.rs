//! Official weekly boss chest takes, per open-world chest and per dungeon serial.

use open_shen_ecs::prelude::*;
use open_shen_resources::DungeonSerialRow;
use open_shen_types::{ConfigId, DungeonId, GroupId, SceneId};
use tracing::warn;

use super::DungeonRecords;
use super::weekly_boss::this_week_or_later;
use crate::event::{PlayerEventKind, emit_player};

/// Official `refreshAndGetBossChestTakeNum`: 0 once the scene's last take is in an earlier week.
pub fn boss_chest_takes(
    world: &World,
    player: Entity,
    scene: SceneId,
    group: GroupId,
    config: ConfigId,
) -> u32 {
    let Some(records) = world.get::<DungeonRecords>(player) else {
        return 0;
    };
    let Some(chests) = records.boss_chests.scenes.get(&scene) else {
        return 0;
    };
    if !this_week_or_later(world, chests.last_take) {
        return 0;
    }

    chests.takes.get(&(group, config)).copied().unwrap_or(0)
}

/// Official `addBossChestTakeNum`: one more for the chest and the total, then the watcher event.
pub fn count_boss_chest_take(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    group: GroupId,
    config: ConfigId,
) {
    let stale = world
        .get::<DungeonRecords>(player)
        .and_then(|records| records.boss_chests.scenes.get(&scene))
        .is_some_and(|chests| !this_week_or_later(world, chests.last_take));
    let now = world.resource::<WallClock>().now();

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
    let chests = records.boss_chests.scenes.entry(scene).or_default();
    if stale {
        chests.takes.clear();
    }
    // Never back: a later week a rewind left the stamp in keeps holding this take.
    chests.last_take = chests.last_take.max(now);
    *chests.takes.entry((group, config)).or_default() += 1;
    records.boss_chests.total += 1;

    emit_player(world, player, PlayerEventKind::BossChestTaken);
}

/// Official `isTakeNumValid`'s dungeon half refused: the serial's week takes at its `maxTakeNum`.
pub fn dungeon_boss_chest_full(world: &World, player: Entity, dungeon: DungeonId) -> bool {
    let Some(serial) = serial_of(world, dungeon) else {
        return true;
    };

    serial_takes(world, player, serial.id) >= serial.max_take_num
}

/// Official `PlayerDungeonComp::addBossChestTakeNum`: no event and no total, unlike the open world.
pub fn count_dungeon_boss_chest_take(world: &mut World, player: Entity, dungeon: DungeonId) {
    let Some(serial_id) = serial_of(world, dungeon).map(|serial| serial.id) else {
        warn!("dungeon {dungeon:?} has no boss chest serial, its take is not counted");
        return;
    };
    let takes = serial_takes(world, player, serial_id);
    let now = world.resource::<WallClock>().now();

    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<DungeonRecords>().or_default().into_mut();
    let serial = records.boss_chests.serials.entry(serial_id).or_default();
    serial.takes = takes + 1;
    // Never back, as the open-world takes.
    serial.last_take = serial.last_take.max(now);
}

/// Official `refreshAndGetBossChestTakeNum(dungeon_id)`: 0 once the last take is in an earlier week.
fn serial_takes(world: &World, player: Entity, serial_id: u32) -> u32 {
    world
        .get::<DungeonRecords>(player)
        .and_then(|records| records.boss_chests.serials.get(&serial_id))
        .filter(|serial| this_week_or_later(world, serial.last_take))
        .map_or(0, |serial| serial.takes)
}

fn serial_of(world: &World, dungeon: DungeonId) -> Option<&DungeonSerialRow> {
    let tables = world.resource::<GameData>().0.dungeon();
    tables.serials.get(tables.dungeons.get(dungeon)?.serial_id)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{DungeonRow, DungeonTables, Table};
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::basic::testing::{Harness, NOW, test_pack};

    /// Monday 2026-11-23, 04:00 UTC, the first weekly reset after `NOW`.
    const MONDAY_RESET: UnixMillis = UnixMillis(1_795_406_400_000);
    const SCENE: SceneId = SceneId(3);
    const GROUP: GroupId = GroupId(133_003_543);
    const CHEST: ConfigId = ConfigId(543_003);

    fn takes(harness: &Harness, config: ConfigId) -> u32 {
        boss_chest_takes(&harness.world, harness.player, SCENE, GROUP, config)
    }

    #[test]
    fn a_take_counts_for_its_chest_and_the_total_and_raises_the_event() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);
        harness.settle();

        assert_eq!(
            (takes(&harness, CHEST), takes(&harness, ConfigId(1))),
            (2, 0)
        );
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert_eq!(records.boss_chests.total, 2);
        let taken = harness
            .events()
            .into_iter()
            .filter(|kind| *kind == PlayerEventKind::BossChestTaken)
            .count();
        assert_eq!(taken, 2);
    }

    #[test]
    fn takes_of_an_earlier_week_count_none_and_start_over_but_stay_in_the_total() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.set_now(UnixMillis(MONDAY_RESET.0 - 1));
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, ConfigId(1));

        harness.set_now(MONDAY_RESET);
        let after_reset = takes(&harness, CHEST);
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);

        assert_eq!(after_reset, 0);
        assert_eq!(
            (takes(&harness, CHEST), takes(&harness, ConfigId(1))),
            (1, 0)
        );
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert_eq!(records.boss_chests.total, 3);
    }

    #[test]
    fn takes_at_a_later_clock_hold_through_their_own_week_after_a_rewind() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.set_now(UnixMillis(MONDAY_RESET.0 + 86_400_000));
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);

        rewind_wall_clock(&mut harness.world, UnixMillis(MONDAY_RESET.0 - 86_400_000));
        let rewound = takes(&harness, CHEST);
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);

        assert_eq!((rewound, takes(&harness, CHEST)), (1, 2));
    }

    #[test]
    fn a_take_at_a_rewound_clock_counts_for_the_later_week_it_holds() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let later_week = UnixMillis(MONDAY_RESET.0 + 86_400_000);
        harness.set_now(later_week);
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);

        rewind_wall_clock(&mut harness.world, UnixMillis(MONDAY_RESET.0 - 86_400_000));
        count_boss_chest_take(&mut harness.world, player, SCENE, GROUP, CHEST);
        harness.set_now(UnixMillis(later_week.0 + 86_400_000));

        assert_eq!(takes(&harness, CHEST), 2);
    }

    /// Two of serial 1003's dungeons, one take a week between them.
    const CHILDE: DungeonId = DungeonId(103);
    const CHILDE_HARDER: DungeonId = DungeonId(104);
    /// Serial 0, as a domain row has.
    const DOMAIN: DungeonId = DungeonId(5008);
    /// Serial 4040, which has no row.
    const STRAY_BOSS: DungeonId = DungeonId(111);

    fn dungeon_harness() -> Harness {
        let row = |id, serial_id| DungeonRow {
            id,
            dungeon_type: DungeonRow::BOSS.to_owned(),
            serial_id,
            ..DungeonRow::default()
        };
        let dungeons = vec![
            row(CHILDE, 1003),
            row(CHILDE_HARDER, 1003),
            row(DOMAIN, 0),
            row(STRAY_BOSS, 4040),
        ];
        let serial = DungeonSerialRow {
            id: 1003,
            max_take_num: 1,
            take_cost: 60,
        };
        let mut pack = test_pack();
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            serials: Table::from_rows("serials", vec![serial]).unwrap(),
            ..DungeonTables::default()
        });
        Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true)
    }

    fn full(harness: &Harness, dungeon: DungeonId) -> bool {
        dungeon_boss_chest_full(&harness.world, harness.player, dungeon)
    }

    #[test]
    fn a_dungeon_take_fills_its_serial_for_each_of_its_dungeons_without_the_world_count() {
        let mut harness = dungeon_harness();
        let player = harness.player;
        let before = full(&harness, CHILDE_HARDER);

        count_dungeon_boss_chest_take(&mut harness.world, player, CHILDE);
        harness.settle();

        assert!(!before);
        assert!(full(&harness, CHILDE_HARDER));
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        assert_eq!(records.boss_chests.serials[&1003].takes, 1);
        assert_eq!(records.boss_chests.total, 0);
        assert!(!harness.events().contains(&PlayerEventKind::BossChestTaken));
    }

    #[test]
    fn a_serial_taken_in_an_earlier_week_starts_over() {
        let mut harness = dungeon_harness();
        let player = harness.player;
        harness.set_now(UnixMillis(MONDAY_RESET.0 - 1));
        count_dungeon_boss_chest_take(&mut harness.world, player, CHILDE);

        harness.set_now(MONDAY_RESET);
        let after_reset = full(&harness, CHILDE);
        count_dungeon_boss_chest_take(&mut harness.world, player, CHILDE);

        assert!(!after_reset);
        assert!(full(&harness, CHILDE));
        let records = harness.world.get::<DungeonRecords>(player).unwrap();
        let serial = records.boss_chests.serials[&1003];
        assert_eq!((serial.takes, serial.last_take), (1, MONDAY_RESET));
    }

    #[test]
    fn a_dungeon_without_a_row_a_serial_or_its_serial_row_is_full_and_counts_nothing() {
        let mut harness = dungeon_harness();
        let player = harness.player;

        for dungeon in [DOMAIN, STRAY_BOSS, DungeonId(1)] {
            count_dungeon_boss_chest_take(&mut harness.world, player, dungeon);
            assert!(full(&harness, dungeon), "{dungeon:?}");
        }

        let records = harness.world.get::<DungeonRecords>(player);
        assert!(records.is_none_or(|records| records.boss_chests.serials.is_empty()));
    }
}
