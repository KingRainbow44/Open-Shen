//! Official `MirrorAvatar`s as state on the real avatars: the run's HP and energy, and their own.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::Guid;

use crate::progress::TowerProgress;

/// Official `resetMirrorAvatarCurProp` revives at or above this HP and kills below it.
const HP_LEFT: f32 = 0.01;

/// HP and energy as fractions of their max; a dead avatar holds HP 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvatarState {
    pub hp: f32,
    pub energy: f32,
}

impl AvatarState {
    /// Official `MirrorAvatar::initByAvatar`: alive with full HP and energy.
    pub const FULL: Self = Self {
        hp: 1.0,
        energy: 1.0,
    };

    /// `energy` is the current and max energy, `None` for an avatar without any.
    pub fn read(cur_hp: f32, max_hp: f32, alive: bool, energy: Option<(f32, f32)>) -> Self {
        let hp = if alive { ratio(cur_hp, max_hp) } else { 0.0 };
        let energy = energy.map_or(1.0, |(cur, max)| ratio(cur, max));
        Self { hp, energy }
    }

    pub fn alive_at(self, max_hp: f32) -> bool {
        self.hp * max_hp >= HP_LEFT
    }

    pub fn energy_at(self, max_energy: f32) -> f32 {
        self.energy * max_energy
    }
}

/// Saved: the real avatars' own values while a tower level holds them.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OverworldAvatars(pub BTreeMap<Guid, AvatarState>);

impl OverworldAvatars {
    /// An avatar's first values count; a later entry would read the run's values off it.
    pub fn keep(&mut self, read: BTreeMap<Guid, AvatarState>) {
        for (guid, state) in read {
            self.0.entry(guid).or_insert(state);
        }
    }

    pub fn take(&mut self) -> BTreeMap<Guid, AvatarState> {
        std::mem::take(&mut self.0)
    }
}

/// Official `resetCurLevelMirrorAvatarBeforeEnterLevel`: each team avatar, full unless carried.
pub fn level_start(run: &TowerProgress) -> Vec<(Guid, AvatarState)> {
    let team = run.teams.iter().flatten();
    team.map(|guid| {
        (
            *guid,
            run.mirror.get(guid).copied().unwrap_or(AvatarState::FULL),
        )
    })
    .collect()
}

fn ratio(cur: f32, max: f32) -> f32 {
    if max > 0.0 { cur / max } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HURT: AvatarState = AvatarState {
        hp: 0.25,
        energy: 0.5,
    };

    #[test]
    fn reading_takes_hp_and_energy_as_fractions_of_their_max() {
        let read = AvatarState::read(2500.0, 10_000.0, true, Some((40.0, 80.0)));

        assert_eq!(read, HURT);
        assert_eq!(read.energy_at(60.0), 30.0);
    }

    #[test]
    fn a_dead_avatar_reads_as_zero_hp() {
        let read = AvatarState::read(2500.0, 10_000.0, false, None);

        assert_eq!(read.hp, 0.0);
        assert!(!read.alive_at(10_000.0));
    }

    #[test]
    fn an_avatar_below_a_hundredth_of_hp_comes_back_dead() {
        let sliver = AvatarState {
            hp: 0.000_001,
            energy: 0.0,
        };

        assert!(!sliver.alive_at(1000.0));
        assert!(sliver.alive_at(100_000.0));
        assert!(AvatarState::FULL.alive_at(1.0));
    }

    #[test]
    fn an_avatar_keeps_its_first_overworld_values_until_taken() {
        let mut kept = OverworldAvatars::default();
        let full = AvatarState::FULL;

        kept.keep(BTreeMap::from([(Guid(7), HURT)]));
        kept.keep(BTreeMap::from([(Guid(7), full), (Guid(8), full)]));
        let taken = kept.take();

        assert_eq!(taken, BTreeMap::from([(Guid(7), HURT), (Guid(8), full)]));
        assert!(kept.take().is_empty());
    }

    #[test]
    fn the_level_start_lists_every_team_avatar_full_unless_carried() {
        let run = TowerProgress {
            teams: vec![vec![Guid(7), Guid(8)], vec![Guid(9)]],
            mirror: BTreeMap::from([(Guid(8), HURT), (Guid(1), HURT)]),
            ..TowerProgress::default()
        };

        let start = level_start(&run);

        let full = AvatarState::FULL;
        assert_eq!(start, [(Guid(7), full), (Guid(8), HURT), (Guid(9), full)]);
    }
}
