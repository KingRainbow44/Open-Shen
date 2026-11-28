use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{ConfigId, DungeonId, GroupId, SceneId, UnixMillis};

use super::{BossChestTakes, DungeonRecords, SceneBossChests, SerialBossChest, WeeklyBoss};
use crate::proto::{
    BossChestTakeBin, DungeonRecordsCompBin, SceneBossChestsBin, SerialBossChestBin,
};

pub const DUNGEON_RECORDS: PersistEntry = PersistEntry {
    tag: "player-core/dungeon-records",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<DungeonRecords>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let Some(records) = cx.root().get::<DungeonRecords>() else {
        return Ok(());
    };
    DungeonRecordsCompBin {
        passed: records.passed.iter().map(|id| id.0).collect(),
        daily: records
            .daily
            .iter()
            .map(|(id, count)| (id.0, *count))
            .collect(),
        weekly_discounts_used: records.weekly_boss.discounts_used,
        last_weekly_discount_ms: records.weekly_boss.last_discount.0,
        boss_chests: boss_chests_bin(&records.boss_chests),
        total_boss_chest_takes: records.boss_chests.total,
        serial_boss_chests: records
            .boss_chests
            .serials
            .iter()
            .map(|(id, serial)| (*id, serial_bin(*serial)))
            .collect(),
        ..Default::default()
    }
    .encode(out);
    Ok(())
}

fn boss_chests_bin(takes: &BossChestTakes) -> BTreeMap<u32, SceneBossChestsBin> {
    let mut scenes = BTreeMap::new();
    for (scene, chests) in &takes.scenes {
        let takes = chests
            .takes
            .iter()
            .map(|((group, config), count)| BossChestTakeBin {
                group_id: group.0,
                config_id: config.0,
                count: *count,
                ..Default::default()
            })
            .collect();
        let bin = SceneBossChestsBin {
            last_take_ms: chests.last_take.0,
            takes,
            ..Default::default()
        };
        scenes.insert(scene.0, bin);
    }

    scenes
}

fn serial_bin(serial: SerialBossChest) -> SerialBossChestBin {
    SerialBossChestBin {
        take_num: serial.takes,
        take_ms: serial.last_take.0,
        ..Default::default()
    }
}

fn serial_from_bin(bin: SerialBossChestBin) -> SerialBossChest {
    SerialBossChest {
        takes: bin.take_num,
        last_take: UnixMillis(bin.take_ms),
    }
}

fn boss_chests_from_bin(scenes: BTreeMap<u32, SceneBossChestsBin>, total: u32) -> BossChestTakes {
    let mut takes = BossChestTakes {
        total,
        ..BossChestTakes::default()
    };
    for (scene, bin) in scenes {
        let chests = SceneBossChests {
            last_take: UnixMillis(bin.last_take_ms),
            takes: bin
                .takes
                .into_iter()
                .map(|take| {
                    (
                        (GroupId(take.group_id), ConfigId(take.config_id)),
                        take.count,
                    )
                })
                .collect(),
        };
        takes.scenes.insert(SceneId(scene), chests);
    }

    takes
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = DungeonRecordsCompBin::decode(bytes)?;
    let records = DungeonRecords {
        passed: bin.passed.into_iter().map(DungeonId).collect(),
        daily: bin
            .daily
            .into_iter()
            .map(|(id, count)| (DungeonId(id), count))
            .collect(),
        weekly_boss: WeeklyBoss {
            discounts_used: bin.weekly_discounts_used,
            last_discount: UnixMillis(bin.last_weekly_discount_ms),
        },
        boss_chests: BossChestTakes {
            serials: bin
                .serial_boss_chests
                .into_iter()
                .map(|(id, serial)| (id, serial_from_bin(serial)))
                .collect(),
            ..boss_chests_from_bin(bin.boss_chests, bin.total_boss_chest_takes)
        },
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(records);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn dungeon_records_comp_bin_encodes_to_the_golden_bytes() {
        let bytes =
            b"\x0a\x01\x06\x12\x04\x08\x06\x10\x02\x18\x01\x21\x10\x27\x00\x00\x00\x00\x00\x00";
        let bin = DungeonRecordsCompBin::decode(bytes).unwrap();

        let expected = DungeonRecordsCompBin {
            passed: vec![6],
            daily: BTreeMap::from([(6, 2)]),
            weekly_discounts_used: 1,
            last_weekly_discount_ms: 10_000,
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn boss_chest_takes_encode_to_the_golden_bytes() {
        let bytes = b"\x2a\x15\x08\x03\x12\x11\x09\x10\x27\x00\x00\x00\x00\x00\x00\
            \x12\x06\x08\x07\x10\x09\x18\x02\x30\x05";
        let bin = DungeonRecordsCompBin::decode(bytes).unwrap();

        let scene = SceneBossChestsBin {
            last_take_ms: 10_000,
            takes: vec![BossChestTakeBin {
                group_id: 7,
                config_id: 9,
                count: 2,
                ..Default::default()
            }],
            ..Default::default()
        };
        let expected = DungeonRecordsCompBin {
            boss_chests: BTreeMap::from([(3, scene)]),
            total_boss_chest_takes: 5,
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn serial_boss_chest_takes_encode_to_the_golden_bytes() {
        let bytes = b"\x3a\x10\x08\xeb\x07\x12\x0b\x08\x01\x11\x10\x27\x00\x00\x00\x00\x00\x00";
        let bin = DungeonRecordsCompBin::decode(bytes).unwrap();

        let serial = SerialBossChestBin {
            take_num: 1,
            take_ms: 10_000,
            ..Default::default()
        };
        let expected = DungeonRecordsCompBin {
            serial_boss_chests: BTreeMap::from([(1003, serial)]),
            ..Default::default()
        };
        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn dungeon_records_round_trip() {
        let mut harness = Harness::spawned();
        let records = DungeonRecords {
            passed: [DungeonId(6), DungeonId(7)].into(),
            daily: [(DungeonId(6), 2)].into(),
            weekly_boss: WeeklyBoss {
                discounts_used: 3,
                last_discount: NOW,
            },
            boss_chests: BossChestTakes {
                scenes: BTreeMap::from([(
                    SceneId(3),
                    SceneBossChests {
                        last_take: NOW,
                        takes: BTreeMap::from([((GroupId(7), ConfigId(9)), 2)]),
                    },
                )]),
                total: 5,
                serials: BTreeMap::from([(
                    1003,
                    SerialBossChest {
                        takes: 1,
                        last_take: NOW,
                    },
                )]),
            },
        };
        harness
            .world
            .entity_mut(harness.player)
            .insert(records.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let loaded = restored.world.get::<DungeonRecords>(restored.player);
        assert_eq!(loaded, Some(&records));
    }
}
