//! The `feature-gacha/gacha` save part: `GachaState`.

use std::collections::BTreeMap;

use open_shen_common::proto::CountBin;
use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{ItemId, UnixMillis};
use tracing::warn;

use crate::proto::{GachaCompBin, GachaRecordBin};
use crate::roll::{PityState, Wish};
use crate::state::{DailyCount, GachaRecord, GachaState};
use crate::types::{GachaItemType, GachaType, PityKey, Rarity};

pub const GACHA: PersistEntry = PersistEntry {
    tag: "feature-gacha/gacha",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<GachaState>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let state = cx.root().get::<GachaState>().cloned().unwrap_or_default();
    to_bin(&state).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let state = from_bin(GachaCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(state);
    Ok(())
}

fn counts<K: Copy>(map: &BTreeMap<K, u32>, code: impl Fn(K) -> u32) -> Vec<CountBin> {
    map.iter()
        .map(|(&key, &value)| CountBin {
            key: code(key),
            value,
            ..CountBin::default()
        })
        .collect()
}

/// Keys the running server no longer knows are dropped, so an older save still loads.
fn from_counts<K: Ord>(bins: Vec<CountBin>, key: impl Fn(u32) -> Option<K>) -> BTreeMap<K, u32> {
    bins.into_iter()
        .filter_map(|bin| Some((key(bin.key)?, bin.value)))
        .collect()
}

fn to_bin(state: &GachaState) -> GachaCompBin {
    let records = state.records.iter().map(|(key, record)| {
        let pity = &record.pity;
        let wish = pity.wish.unwrap_or(Wish {
            item: ItemId(0),
            progress: 0,
        });
        GachaRecordBin {
            pity_key: key.0.code(),
            schedule_id: record.schedule_id,
            schedule_total: record.schedule_total,
            total: pity.total,
            total_ten: record.total_ten,
            since_rarity: counts(&pity.since_rarity, Rarity::code),
            since_item_type: counts(&pity.since_item_type, GachaItemType::code),
            up_lost: counts(&pity.up_lost, Rarity::code),
            guarantees: counts(&pity.guarantees, |index| index),
            wish_item_id: wish.item.0,
            wish_progress: wish.progress,
            new_wish: record.new_wish,
            radiance_streak: pity.radiance_streak,
            triggered_guarantees: pity.triggered.iter().copied().collect(),
            schedule_daily_times: record.schedule_daily,
            ..GachaRecordBin::default()
        }
    });

    GachaCompBin {
        random: state.random,
        records: records.collect(),
        daily_day_start_ms: state.daily.day_start.0,
        daily_times: state.daily.times,
        ..GachaCompBin::default()
    }
}

fn record_from_bin(bin: GachaRecordBin) -> GachaRecord {
    let wish = (bin.wish_item_id != 0).then_some(Wish {
        item: ItemId(bin.wish_item_id),
        progress: bin.wish_progress,
    });
    let pity = PityState {
        since_rarity: from_counts(bin.since_rarity, Rarity::from_code),
        since_item_type: from_counts(bin.since_item_type, GachaItemType::from_code),
        up_lost: from_counts(bin.up_lost, Rarity::from_code),
        guarantees: from_counts(bin.guarantees, Some),
        triggered: bin.triggered_guarantees.into_iter().collect(),
        wish,
        total: bin.total,
        radiance_streak: bin.radiance_streak,
    };

    GachaRecord {
        pity,
        schedule_id: bin.schedule_id,
        schedule_total: bin.schedule_total,
        schedule_daily: bin.schedule_daily_times,
        total_ten: bin.total_ten,
        new_wish: bin.new_wish,
    }
}

fn from_bin(bin: GachaCompBin) -> GachaState {
    let mut records = BTreeMap::new();
    for record in bin.records {
        let Some(gacha_type) = GachaType::from_code(record.pity_key) else {
            warn!("gacha record of unknown type {} dropped", record.pity_key);
            continue;
        };
        records.insert(PityKey(gacha_type), record_from_bin(record));
    }

    GachaState {
        random: bin.random,
        records,
        daily: DailyCount {
            day_start: UnixMillis(bin.daily_day_start_ms),
            times: bin.daily_times,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Random 7, one 301 record (schedule 12, three pulls, S5 at 3, streak 1), 3 today at 1000.
    const GOLDEN: &[u8] = b"\x08\x07\x12\x11\x08\xad\x02\x10\x0c\x18\x03\x20\x03\x32\x04\x08\x01\
        \x10\x03\x68\x01\x18\xe8\x07\x20\x03";

    fn small() -> GachaState {
        let pity = PityState {
            since_rarity: BTreeMap::from([(Rarity::S5, 3)]),
            total: 3,
            radiance_streak: 1,
            ..PityState::default()
        };
        let record = GachaRecord {
            pity,
            schedule_id: 12,
            schedule_total: 3,
            ..GachaRecord::default()
        };
        GachaState {
            random: 7,
            records: BTreeMap::from([(PityKey(GachaType::ActivityAvatar), record)]),
            daily: DailyCount {
                day_start: UnixMillis(1000),
                times: 3,
            },
        }
    }

    fn full() -> GachaState {
        let pity = PityState {
            since_rarity: BTreeMap::from([(Rarity::S5, 40), (Rarity::S4, 2)]),
            since_item_type: BTreeMap::from([(GachaItemType::WeaponS4, 1)]),
            up_lost: BTreeMap::from([(Rarity::S5, 1), (Rarity::S4, 0)]),
            guarantees: BTreeMap::from([(0, 9), (4, 1)]),
            triggered: BTreeSet::from([4]),
            wish: Some(Wish {
                item: ItemId(11501),
                progress: 1,
            }),
            total: 140,
            radiance_streak: 2,
        };
        let weapon = GachaRecord {
            pity,
            schedule_id: 20,
            schedule_total: 60,
            schedule_daily: 12,
            total_ten: 6,
            new_wish: true,
        };
        let mut state = small();
        state
            .records
            .insert(PityKey(GachaType::ActivityWeapon), weapon);
        state
    }

    #[test]
    fn gacha_state_round_trips_through_the_save_part() {
        let mut bytes = Vec::new();
        to_bin(&full()).encode(&mut bytes);

        let loaded = from_bin(GachaCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, full());
    }

    #[test]
    fn gacha_part_matches_golden_bytes() {
        let mut bytes = Vec::new();
        to_bin(&small()).encode(&mut bytes);

        assert_eq!(bytes, GOLDEN);
        assert_eq!(from_bin(GachaCompBin::decode(GOLDEN).unwrap()), small());
    }

    #[test]
    fn a_save_without_the_part_loads_an_empty_state() {
        let loaded = from_bin(GachaCompBin::decode(&[][..]).unwrap());

        assert_eq!(loaded, GachaState::default());
    }
}
