//! The `feature-achievement/achievements` and `feature-achievement/codex` save parts.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;

use crate::achievement::state::{AchievementId, Achievements, Entry, GoalId, Status};
use crate::codex::index::CodexIndex;
use crate::codex::state::{Codex, TypeData};
use crate::codex::types::CodexType;
use crate::proto::{AchievementBin, AchievementsCompBin, CodexCompBin, CodexTypeBin};

pub const ACHIEVEMENTS: PersistEntry = PersistEntry {
    tag: "feature-achievement/achievements",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<Achievements>,
    save: save_achievements,
    load: load_achievements,
};

pub const CODEX: PersistEntry = PersistEntry {
    tag: "feature-achievement/codex",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<Codex>,
    save: save_codex,
    load: load_codex,
};

fn save_achievements(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let state = cx.root().get::<Achievements>().cloned().unwrap_or_default();
    achievements_to_bin(&state).encode(out);
    Ok(())
}

fn load_achievements(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let state = achievements_from_bin(AchievementsCompBin::decode(bytes)?)?;
    cx.world().entity_mut(root).insert(state);
    Ok(())
}

fn save_codex(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let codex = cx.root().get::<Codex>().cloned().unwrap_or_default();
    codex_to_bin(&codex).encode(out);
    Ok(())
}

fn load_codex(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let world = cx.world();
    let codex = codex_from_bin(CodexCompBin::decode(bytes)?, world.resource::<CodexIndex>())?;
    world.entity_mut(root).insert(codex);
    Ok(())
}

fn achievements_to_bin(state: &Achievements) -> AchievementsCompBin {
    let achievements = state
        .entries
        .iter()
        .map(|(id, entry)| AchievementBin {
            id: id.0,
            status: entry.status.code(),
            finished_at_secs: entry.finished_at_secs,
            ..AchievementBin::default()
        })
        .collect();
    AchievementsCompBin {
        achievements,
        taken_goals: state.taken_goals.iter().map(|goal| goal.0).collect(),
        ..AchievementsCompBin::default()
    }
}

fn achievements_from_bin(bin: AchievementsCompBin) -> Result<Achievements, PartError> {
    let mut state = Achievements::default();
    for saved in bin.achievements {
        let status =
            Status::from_code(saved.status).ok_or(PartError::Invalid("achievement status"))?;
        let entry = Entry {
            status,
            finished_at_secs: saved.finished_at_secs,
        };
        state.entries.insert(AchievementId(saved.id), entry);
    }
    state.taken_goals = bin.taken_goals.into_iter().map(GoalId).collect();
    Ok(state)
}

fn codex_to_bin(codex: &Codex) -> CodexCompBin {
    let types = codex
        .types
        .iter()
        .map(|(kind, data)| CodexTypeBin {
            r#type: kind.code(),
            unlocked: data.unlocked.iter().copied().collect(),
            viewed: data.viewed.iter().copied().collect(),
            weapon_max_promote: data.weapon_max_promote.clone(),
            ..CodexTypeBin::default()
        })
        .collect();
    let (last_read_codex, last_read_type) = codex.last_read_push_tip.unwrap_or_default();

    CodexCompBin {
        types,
        killed: codex.killed.clone(),
        captured: codex.captured.clone(),
        last_read_codex,
        last_read_type,
        data_version: codex.data_version,
        recent_push_tips: codex.recent_push_tips.iter().copied().collect(),
        ..CodexCompBin::default()
    }
}

/// Official `init`: ids the index no longer knows are dropped.
fn codex_from_bin(bin: CodexCompBin, index: &CodexIndex) -> Result<Codex, PartError> {
    let mut codex = Codex::default();
    for saved in bin.types {
        let kind = CodexType::from_code(saved.r#type).ok_or(PartError::Invalid("codex type"))?;
        let known = |codex_id: &u32| index.knows(kind, *codex_id);
        let data = TypeData {
            unlocked: saved.unlocked.into_iter().filter(known).collect(),
            viewed: saved.viewed.into_iter().filter(known).collect(),
            weapon_max_promote: saved.weapon_max_promote,
        };
        codex.types.insert(kind, data);
    }
    codex.killed = bin.killed;
    codex.captured = bin.captured;
    codex.data_version = bin.data_version;
    codex.recent_push_tips = bin.recent_push_tips.into_iter().collect();
    if bin.last_read_codex != 0 {
        codex.last_read_push_tip = Some((bin.last_read_codex, bin.last_read_type));
    }
    Ok(codex)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    use super::*;
    use crate::codex::index::tests::{BIRD_CODEX, SLIME_CODEX, SWORD_CODEX, test_index};

    fn achievements() -> Achievements {
        let entry = |status| Entry {
            status,
            finished_at_secs: 1000,
        };
        Achievements {
            entries: BTreeMap::from([
                (AchievementId(81_001), entry(Status::Finished)),
                (AchievementId(81_002), entry(Status::RewardTaken)),
            ]),
            taken_goals: BTreeSet::from([GoalId(0), GoalId(1)]),
        }
    }

    fn codex() -> Codex {
        let animal = TypeData {
            unlocked: BTreeSet::from([SLIME_CODEX, BIRD_CODEX]),
            viewed: BTreeSet::from([BIRD_CODEX]),
            ..TypeData::default()
        };
        let weapon = TypeData {
            unlocked: BTreeSet::from([SWORD_CODEX]),
            weapon_max_promote: BTreeMap::from([(SWORD_CODEX, 3)]),
            ..TypeData::default()
        };
        Codex {
            types: BTreeMap::from([(CodexType::Animal, animal), (CodexType::Weapon, weapon)]),
            killed: BTreeMap::from([(SLIME_CODEX, 4)]),
            captured: BTreeMap::from([(BIRD_CODEX, 2)]),
            last_read_push_tip: Some((60_100_001, 6)),
            recent_push_tips: VecDeque::from([60_100_002, 60_100_001]),
            data_version: 208_001,
        }
    }

    #[test]
    fn both_parts_round_trip() {
        let mut bytes = Vec::new();
        achievements_to_bin(&achievements()).encode(&mut bytes);
        let loaded = achievements_from_bin(AchievementsCompBin::decode(&bytes[..]).unwrap());
        assert_eq!(loaded.unwrap(), achievements());

        let mut bytes = Vec::new();
        codex_to_bin(&codex()).encode(&mut bytes);
        let loaded = codex_from_bin(CodexCompBin::decode(&bytes[..]).unwrap(), &test_index());
        assert_eq!(loaded.unwrap(), codex());
    }

    #[test]
    fn both_parts_match_golden_bytes() {
        let entry = Entry {
            status: Status::Finished,
            finished_at_secs: 1000,
        };
        let state = Achievements {
            entries: BTreeMap::from([(AchievementId(81_001), entry)]),
            taken_goals: BTreeSet::from([GoalId(1)]),
        };
        let weapon = TypeData {
            unlocked: BTreeSet::from([5]),
            viewed: BTreeSet::from([5]),
            weapon_max_promote: BTreeMap::from([(5, 2)]),
        };
        let codex = Codex {
            types: BTreeMap::from([(CodexType::Weapon, weapon)]),
            killed: BTreeMap::from([(7, 3)]),
            captured: BTreeMap::new(),
            last_read_push_tip: Some((9, 6)),
            recent_push_tips: VecDeque::from([9, 8]),
            data_version: 208_001,
        };

        let mut achievement_bytes = Vec::new();
        achievements_to_bin(&state).encode(&mut achievement_bytes);
        let mut codex_bytes = Vec::new();
        codex_to_bin(&codex).encode(&mut codex_bytes);

        assert_eq!(
            achievement_bytes,
            [
                0x0a, 0x09, 0x08, 0xe9, 0xf8, 0x04, 0x10, 0x02, 0x18, 0xe8, 0x07, 0x12, 0x01, 0x01
            ]
        );
        assert_eq!(
            codex_bytes,
            [
                0x0a, 0x0e, 0x08, 0x02, 0x12, 0x01, 0x05, 0x1a, 0x01, 0x05, 0x22, 0x04, 0x08, 0x05,
                0x10, 0x02, 0x12, 0x04, 0x08, 0x07, 0x10, 0x03, 0x18, 0x09, 0x20, 0x06, 0x28, 0x81,
                0xd9, 0x0c, 0x32, 0x02, 0x09, 0x08
            ]
        );
    }

    #[test]
    fn ids_the_pack_lost_are_dropped_on_load() {
        let mut saved = codex();
        let animal = saved.types.get_mut(&CodexType::Animal).unwrap();
        animal.unlocked.insert(21_010_101);
        animal.viewed.insert(21_010_101);
        saved
            .types
            .entry(CodexType::Books)
            .or_default()
            .unlocked
            .insert(1);

        let loaded = codex_from_bin(codex_to_bin(&saved), &test_index()).unwrap();

        assert_eq!(
            loaded.types[&CodexType::Animal],
            codex().types[&CodexType::Animal]
        );
        assert!(loaded.types[&CodexType::Books].unlocked.is_empty());
    }

    #[test]
    fn an_unknown_status_or_type_fails_the_load() {
        let mut bin = achievements_to_bin(&achievements());
        bin.achievements[0].status = 1;
        assert!(achievements_from_bin(bin).is_err());

        let mut bin = codex_to_bin(&codex());
        bin.types[0].r#type = 0;
        assert!(codex_from_bin(bin, &test_index()).is_err());
    }
}
