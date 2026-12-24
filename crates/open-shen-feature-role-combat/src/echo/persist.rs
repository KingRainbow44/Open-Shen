//! The `feature-role-combat/echo` save part.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;

use crate::ScheduleId;
use crate::echo::{EchoKeyId, EchoLevel, EchoLevelId, Echoes, KeySeason};
use crate::proto::{EchoCompBin, EchoLevelBin, KeySeasonBin};

pub(crate) const ECHO: PersistEntry = PersistEntry {
    tag: "feature-role-combat/echo",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<Echoes>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let echoes = cx.root().get::<Echoes>().cloned().unwrap_or_default();
    to_bin(&echoes).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let echoes = from_bin(EchoCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert(echoes);

    Ok(())
}

fn to_bin(echoes: &Echoes) -> EchoCompBin {
    let levels = echoes.levels.iter().map(|(id, level)| EchoLevelBin {
        level_id: id.0,
        cleared_phases: level.cleared_phases,
        finished: level.finished,
        ..EchoLevelBin::default()
    });

    let season = echoes.season.as_ref().map(|season| KeySeasonBin {
        schedule_id: season.schedule.id,
        schedule_repeat: season.schedule.repeat,
        best_act: season.best_act,
        taken_key_ids: season.taken.iter().map(|key| key.0).collect(),
        ..KeySeasonBin::default()
    });

    EchoCompBin {
        keys: echoes.keys,
        season,
        levels: levels.collect(),
        viewed_level_ids: echoes.viewed.iter().map(|level| level.0).collect(),
        view_mark: echoes.view_mark,
        ..EchoCompBin::default()
    }
}

fn from_bin(bin: EchoCompBin) -> Echoes {
    let levels = bin.levels.into_iter().map(|level| {
        let state = EchoLevel {
            cleared_phases: level.cleared_phases,
            finished: level.finished,
        };
        (EchoLevelId(level.level_id), state)
    });

    let season = bin.season.map(|season| KeySeason {
        schedule: ScheduleId {
            id: season.schedule_id,
            repeat: season.schedule_repeat,
        },
        best_act: season.best_act,
        taken: season.taken_key_ids.into_iter().map(EchoKeyId).collect(),
    });

    Echoes {
        keys: bin.keys,
        season,
        levels: levels.collect(),
        viewed: bin.viewed_level_ids.into_iter().map(EchoLevelId).collect(),
        view_mark: bin.view_mark,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    #[test]
    fn echo_progress_survives_its_save_part() {
        let halfway = EchoLevel { cleared_phases: 1, finished: false };
        let won = EchoLevel { cleared_phases: 0, finished: true };
        let echoes = Echoes {
            keys: 3,
            season: Some(KeySeason {
                schedule: ScheduleId { id: 31, repeat: 2 },
                best_act: 10,
                taken: BTreeSet::from([EchoKeyId(1)]),
            }),
            levels: BTreeMap::from([(EchoLevelId(2), halfway), (EchoLevelId(7), won)]),
            viewed: BTreeSet::from([EchoLevelId(2)]),
            view_mark: 0b10,
        };

        let mut bytes = Vec::new();
        to_bin(&echoes).encode(&mut bytes);

        let decoded = EchoCompBin::decode(&bytes).unwrap();
        assert_eq!(from_bin(decoded), echoes);
    }
}
