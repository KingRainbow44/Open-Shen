use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{DungeonId, UnixMillis};

use super::{DungeonRecords, WeeklyBoss};
use crate::proto::DungeonRecordsCompBin;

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
        ..Default::default()
    }
    .encode(out);
    Ok(())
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
    };
    let root = cx.root();
    cx.world().entity_mut(root).insert(records);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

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
    fn dungeon_records_round_trip() {
        let mut harness = Harness::spawned();
        let records = DungeonRecords {
            passed: [DungeonId(6), DungeonId(7)].into(),
            daily: [(DungeonId(6), 2)].into(),
            weekly_boss: WeeklyBoss {
                discounts_used: 3,
                last_discount: NOW,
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
