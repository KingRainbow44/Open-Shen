//! Best values per challenge index (official `ChallengeComp::challenge_record_map_`).

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ChallengeRecord, ChallengeRecordNotify, DungeonChallengeFinishNotify};
use open_shen_protobuf::Message;
use open_shen_types::Uid;

use crate::challenge::{Challenge, ChallengeId, ChallengeIndex, father_challenge, group_id};
use crate::proto::{ChallengeRecordBin, ChallengeRecordsCompBin};

pub const CHALLENGE_RECORDS: PersistEntry = PersistEntry {
    tag: "world-group/challenge-records",
    scope: PersistScope::Group,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<ChallengeRecords>,
    save: save_records,
    load: load_records,
};

/// On a group root, saved with it (official `GroupBin.challenge_record_map`).
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ChallengeRecords(pub BTreeMap<ChallengeIndex, Record>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub challenge_id: ChallengeId,
    pub record_type: u32,
    pub best_value: u32,
}

/// Official record step of `finishChallenge`: a smaller `InTime` progress is a new record.
pub(crate) fn record_finish(
    world: &mut World,
    group: Entity,
    challenge: &Challenge,
    now_ms: u64,
    notify: &mut DungeonChallengeFinishNotify,
) {
    let Some(cond) = challenge
        .conds
        .iter()
        .find(|cond| cond.records(challenge.record_type))
    else {
        return;
    };
    let progress = if cond.inherits_time() {
        father_challenge(world, group, challenge)
            .and_then(|father| father.conds.iter().find(|cond| cond.window().is_some()))
            .map_or(0, |cond| cond.progress(now_ms))
    } else {
        cond.progress(now_ms)
    };
    notify.challenge_record_type = challenge.record_type;
    notify.current_value = progress;
    let best = world
        .get::<ChallengeRecords>(group)
        .and_then(|records| records.0.get(&challenge.index))
        .map_or(0, |record| record.best_value);
    if best != 0 && progress >= best {
        return;
    }
    let record = Record {
        challenge_id: challenge.id,
        record_type: challenge.record_type,
        best_value: progress,
    };
    let mut entity = world.entity_mut(group);
    if !entity.contains::<ChallengeRecords>() {
        entity.insert(ChallengeRecords::default());
    }
    if let Some(mut records) = entity.get_mut::<ChallengeRecords>() {
        records.0.insert(challenge.index, record);
    }
    notify.is_new_record = true;
    let owner = world.resource::<WorldOwner>().uid;
    notify_records(world, group, owner, Some(challenge.index));
}

/// Official `notifyChallengeRecords`: one index's record, or all of them for `None`.
pub(crate) fn notify_records(
    world: &mut World,
    group: Entity,
    to: Uid,
    only: Option<ChallengeIndex>,
) {
    let (Some(group_id), Some(records)) =
        (group_id(world, group), world.get::<ChallengeRecords>(group))
    else {
        return;
    };
    let list: Vec<ChallengeRecord> = records
        .0
        .iter()
        .filter(|(index, _)| only.is_none_or(|only| only == **index))
        .map(|(index, record)| ChallengeRecord {
            challenge_index: index.0,
            challenge_id: record.challenge_id.0,
            challenge_record_type: record.record_type,
            best_value: record.best_value,
            ..ChallengeRecord::default()
        })
        .collect();
    if list.is_empty() {
        return;
    }
    let notify = ChallengeRecordNotify {
        group_id: group_id.0,
        challenge_record_list: list,
        ..ChallengeRecordNotify::default()
    };
    send(world, Recipient::Player(to), notify);
}

fn save_records(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let records = cx
        .root()
        .get::<ChallengeRecords>()
        .cloned()
        .unwrap_or_default();
    let bin = ChallengeRecordsCompBin {
        records: records
            .0
            .iter()
            .map(|(index, record)| ChallengeRecordBin {
                challenge_index: index.0,
                challenge_id: record.challenge_id.0,
                record_type: record.record_type,
                best_value: record.best_value,
                ..ChallengeRecordBin::default()
            })
            .collect(),
        ..ChallengeRecordsCompBin::default()
    };
    bin.encode(out);
    Ok(())
}

fn load_records(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = ChallengeRecordsCompBin::decode(bytes)?;
    let records = bin
        .records
        .iter()
        .map(|bin| {
            let record = Record {
                challenge_id: ChallengeId(bin.challenge_id),
                record_type: bin.record_type,
                best_value: bin.best_value,
            };
            (ChallengeIndex(bin.challenge_index), record)
        })
        .collect();
    let root = cx.root();
    cx.world()
        .entity_mut(root)
        .insert(ChallengeRecords(records));
    Ok(())
}
