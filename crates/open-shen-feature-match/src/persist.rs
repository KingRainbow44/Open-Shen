//! The `feature-match/match` save part: `MatchPunish` and `PlayRecords`.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{Uid, UnixMillis};

use crate::play::{PlayRecord, PlayRecords};
use crate::proto::{MatchCompBin, PlayRecordBin, PunishBin};
use crate::punish::{MatchPunish, PunishEntry};

pub const MATCH: PersistEntry = PersistEntry {
    tag: "feature-match/match",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<MatchPunish>(cx) || changed_on_root::<PlayRecords>(cx),
    save,
    load,
};

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let punishes = root.get::<MatchPunish>().cloned().unwrap_or_default();
    let plays = root.get::<PlayRecords>().cloned().unwrap_or_default();
    to_bin(&punishes, &plays).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let (punishes, plays) = from_bin(MatchCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert((punishes, plays));
    Ok(())
}

fn to_bin(punishes: &MatchPunish, plays: &PlayRecords) -> MatchCompBin {
    let punish_bins = punishes.entries.iter().map(|(&match_id, entry)| PunishBin {
        match_id,
        times: entry.times,
        end_ms: entry.end.0,
        ..PunishBin::default()
    });

    MatchCompBin {
        punishes: punish_bins.collect(),
        last_punish_refresh_ms: punishes.last_refresh.0,
        mp_plays: plays.mp_plays.iter().map(play_to_bin).collect(),
        scene_plays: plays.scene_plays.iter().map(play_to_bin).collect(),
        ..MatchCompBin::default()
    }
}

fn play_to_bin((&id, record): (&u32, &PlayRecord)) -> PlayRecordBin {
    PlayRecordBin {
        id,
        entry_id: record.entry_id,
        play_type: record.play_type,
        closed: record.closed,
        phase: record.phase,
        reward_remaining_uids: record.reward_remaining.iter().map(|uid| uid.0).collect(),
        reward_world_levels: record
            .reward_world_levels
            .iter()
            .map(|(uid, &level)| (uid.0, level))
            .collect(),
        source_schedule: record.source_schedule,
        ..PlayRecordBin::default()
    }
}

fn from_bin(bin: MatchCompBin) -> (MatchPunish, PlayRecords) {
    let entries = bin.punishes.into_iter().map(|punish| {
        let entry = PunishEntry {
            times: punish.times,
            end: UnixMillis(punish.end_ms),
        };
        (punish.match_id, entry)
    });
    let punishes = MatchPunish {
        entries: entries.collect(),
        last_refresh: UnixMillis(bin.last_punish_refresh_ms),
    };
    let plays = PlayRecords {
        mp_plays: bin.mp_plays.into_iter().map(play_from_bin).collect(),
        scene_plays: bin.scene_plays.into_iter().map(play_from_bin).collect(),
    };

    (punishes, plays)
}

fn play_from_bin(bin: PlayRecordBin) -> (u32, PlayRecord) {
    let record = PlayRecord {
        entry_id: bin.entry_id,
        play_type: bin.play_type,
        closed: bin.closed,
        phase: bin.phase,
        reward_remaining: bin.reward_remaining_uids.into_iter().map(Uid).collect(),
        reward_world_levels: bin
            .reward_world_levels
            .into_iter()
            .map(|(uid, level)| (Uid(uid), level))
            .collect(),
        source_schedule: bin.source_schedule,
        ..PlayRecord::default()
    };
    (bin.id, record)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn punish_and_play_records_round_trip() {
        let punishes = MatchPunish {
            entries: BTreeMap::from([(
                7,
                PunishEntry {
                    times: 2,
                    end: UnixMillis(1_795_003_260_000),
                },
            )]),
            last_refresh: UnixMillis(1_795_003_200_000),
        };
        let record = PlayRecord {
            entry_id: 3,
            play_type: 1,
            closed: true,
            phase: 2,
            reward_remaining: vec![Uid(10001), Uid(20001)],
            reward_world_levels: BTreeMap::from([(Uid(10001), 8), (Uid(20001), 0)]),
            source_schedule: 2_015_001,
            ..PlayRecord::default()
        };
        let plays = PlayRecords {
            mp_plays: BTreeMap::from([(1, record.clone())]),
            scene_plays: BTreeMap::from([(9, PlayRecord::default()), (11, record)]),
        };

        let mut bytes = Vec::new();
        to_bin(&punishes, &plays).encode(&mut bytes);
        let loaded = from_bin(MatchCompBin::decode(&bytes).unwrap());

        assert_eq!(loaded, (punishes, plays));
    }
}
