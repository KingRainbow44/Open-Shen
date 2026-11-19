//! The `player-quest/talks` and `player-quest/givings` save parts.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_resources::GivingTables;
use open_shen_types::TalkId;
use tracing::warn;

use crate::bargain::Bargains;
use crate::cond_meet::CondMeet;
use crate::giving::{GivingRecord, Givings};
use crate::proto::{GivingCompBin, GivingRecordBin, TalkCompBin};
use crate::tables;
use crate::talk::TalkBook;

/// Also seeds the runtime-only cond-meet set and bargains.
pub const TALKS: PersistEntry = PersistEntry {
    tag: "player-quest/talks",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<TalkBook>(cx),
    save: save_talks,
    load: load_talks,
};

pub const GIVINGS: PersistEntry = PersistEntry {
    tag: "player-quest/givings",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<Givings>(cx),
    save: save_givings,
    load: load_givings,
};

fn save_talks(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let book = cx.root().get::<TalkBook>().cloned().unwrap_or_default();
    talks_to_bin(&book).encode(out);
    Ok(())
}

fn load_talks(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let book = talks_from_bin(TalkCompBin::decode(bytes)?);
    let parts = (book, CondMeet::default(), Bargains::default());
    cx.world().entity_mut(root).insert(parts);
    Ok(())
}

fn save_givings(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let givings = cx.root().get::<Givings>().cloned().unwrap_or_default();
    givings_to_bin(&givings).encode(out);
    Ok(())
}

fn load_givings(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let data = tables(world);
    let givings = givings_from_bin(GivingCompBin::decode(bytes)?, &data.quest().giving);
    world.entity_mut(root).insert(givings);
    Ok(())
}

pub(crate) fn talks_to_bin(book: &TalkBook) -> TalkCompBin {
    TalkCompBin {
        finished_talks: book.finished.iter().map(|talk| talk.0).collect(),
        met_npcs: book.met_npcs.iter().copied().collect(),
        ..Default::default()
    }
}

pub(crate) fn talks_from_bin(bin: TalkCompBin) -> TalkBook {
    TalkBook {
        finished: bin.finished_talks.into_iter().map(TalkId).collect(),
        met_npcs: bin.met_npcs.into_iter().collect(),
        current: None,
    }
}

pub(crate) fn givings_to_bin(givings: &Givings) -> GivingCompBin {
    let records = givings
        .0
        .iter()
        .map(|(&giving_id, record)| GivingRecordBin {
            giving_id,
            finished: record.finished,
            last_group: record.last_group,
            ..Default::default()
        });
    GivingCompBin {
        records: records.collect(),
        ..Default::default()
    }
}

/// A giving the pack no longer has is dropped.
pub(crate) fn givings_from_bin(bin: GivingCompBin, tables: &GivingTables) -> Givings {
    let mut givings = Givings::default();
    for saved in bin.records {
        if !tables.givings.contains(saved.giving_id) {
            warn!(
                "dropped saved giving {}, which the pack lacks",
                saved.giving_id
            );
            continue;
        }
        let record = GivingRecord {
            finished: saved.finished,
            last_group: saved.last_group,
        };
        givings.0.insert(saved.giving_id, record);
    }
    givings
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::testing::{GIVE_EXACT, GIVE_RESET, TALK_SAVE, test_tables};

    #[test]
    fn talks_round_trip_without_the_running_talk() {
        let book = TalkBook {
            finished: BTreeSet::from([TALK_SAVE, TalkId(7)]),
            met_npcs: BTreeSet::from([2, 3]),
            current: Some(TALK_SAVE),
        };
        let mut bytes = Vec::new();
        talks_to_bin(&book).encode(&mut bytes);

        let loaded = talks_from_bin(TalkCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(
            loaded,
            TalkBook {
                current: None,
                ..book
            }
        );
    }

    #[test]
    fn givings_round_trip_and_drop_one_the_pack_lacks() {
        let record = |finished, last_group| GivingRecord {
            finished,
            last_group,
        };
        let givings = Givings(BTreeMap::from([
            (GIVE_EXACT, record(true, 12)),
            (GIVE_RESET, record(false, 0)),
            (4242, record(true, 0)),
        ]));
        let mut bytes = Vec::new();
        givings_to_bin(&givings).encode(&mut bytes);

        let bin = GivingCompBin::decode(&bytes[..]).unwrap();
        let loaded = givings_from_bin(bin, &test_tables().giving);

        let kept = BTreeMap::from([
            (GIVE_EXACT, record(true, 12)),
            (GIVE_RESET, record(false, 0)),
        ]);
        assert_eq!(loaded, Givings(kept));
    }
}
