use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;

use super::types::CodexType;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Codex {
    pub types: BTreeMap<CodexType, TypeData>,
    /// Animal codex id to kills, official `monster_killed_num_map_` summed per entry.
    pub killed: BTreeMap<u32, u32>,
    /// Official `last_read_pushtips_pair_`: codex id, then the client's type id.
    pub last_read_push_tip: Option<(u32, u32)>,
    /// The last official one-off data fix run, so each runs once.
    pub data_version: u32,
}

impl Codex {
    pub fn is_unlocked(&self, kind: CodexType, codex_id: u32) -> bool {
        self.types
            .get(&kind)
            .is_some_and(|data| data.unlocked.contains(&codex_id))
    }

    pub fn max_promote(&self, codex_id: u32) -> u32 {
        self.types
            .get(&CodexType::Weapon)
            .and_then(|weapon| weapon.weapon_max_promote.get(&codex_id))
            .copied()
            .unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeData {
    pub unlocked: BTreeSet<u32>,
    /// A subset of `unlocked`.
    pub viewed: BTreeSet<u32>,
    /// Weapon only: codex id to the highest promote level seen.
    pub weapon_max_promote: BTreeMap<u32, u32>,
}
