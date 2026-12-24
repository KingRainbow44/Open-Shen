//! One run's battlefields: each one's kept win, and what another win does to them.

use std::collections::BTreeSet;

use open_shen_types::{AvatarId, Guid};

use crate::proto::LeyLineRoundBin;

/// How a battlefield was won: the time, the team and what it wore.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundRecord {
    pub cost_time_s: u32,
    pub avatars: Vec<AvatarId>,
    /// The team's weapons and artifacts, which no other battlefield may use from Menacing up.
    pub equips: Vec<Guid>,
}

impl RoundRecord {
    fn shares_with(&self, other: &Self) -> bool {
        let avatar = self.avatars.iter().any(|id| other.avatars.contains(id));
        avatar || self.equips.iter().any(|guid| other.equips.contains(guid))
    }

    fn same_team(&self, other: &Self) -> bool {
        let avatars = |record: &Self| record.avatars.iter().copied().collect::<BTreeSet<_>>();
        let equips = |record: &Self| record.equips.iter().copied().collect::<BTreeSet<_>>();

        avatars(self) == avatars(other) && equips(self) == equips(other)
    }
}

/// Whether the difficulty lets one character fight on several battlefields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamUse {
    Shared,
    /// From Menacing (4) up.
    Exclusive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoundWin {
    /// The battlefield holds its fastest win.
    Kept,
    /// The settle page asks before the win replaces a record or wipes those of `resets`.
    NeedsCommit { resets: Vec<u32> },
}

/// Battlefields count from 1, as the client's rounds do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rounds(Vec<Option<RoundRecord>>);

impl Rounds {
    pub fn new(count: usize) -> Self {
        Self(vec![None; count])
    }

    /// A saved round past `count` is dropped.
    pub(super) fn from_bins(count: usize, bins: &[LeyLineRoundBin]) -> Self {
        let mut rounds = Self::new(count);
        for bin in bins {
            let record = RoundRecord {
                cost_time_s: bin.cost_time_s,
                avatars: bin.avatar_ids.iter().copied().map(AvatarId).collect(),
                equips: bin.equip_guids.iter().copied().map(Guid).collect(),
            };
            rounds.put(bin.round, record);
        }

        rounds
    }

    pub(super) fn to_bins(&self) -> Vec<LeyLineRoundBin> {
        let bin = |(round, record): (u32, &RoundRecord)| LeyLineRoundBin {
            round,
            cost_time_s: record.cost_time_s,
            avatar_ids: record.avatars.iter().map(|id| id.0).collect(),
            equip_guids: record.equips.iter().map(|guid| guid.0).collect(),
            ..LeyLineRoundBin::default()
        };

        self.iter()
            .filter_map(|(round, record)| Some(bin((round, record?))))
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, Option<&RoundRecord>)> {
        (1..).zip(self.0.iter().map(Option::as_ref))
    }

    pub fn get(&self, round: u32) -> Option<&RoundRecord> {
        self.slot(round).and_then(|slot| self.0[slot].as_ref())
    }

    pub fn holds(&self, round: u32) -> bool {
        self.slot(round).is_some()
    }

    fn slot(&self, round: u32) -> Option<usize> {
        let slot = usize::try_from(round.checked_sub(1)?).ok()?;
        (slot < self.0.len()).then_some(slot)
    }

    fn put(&mut self, round: u32, record: RoundRecord) {
        if let Some(slot) = self.slot(round) {
            self.0[slot] = Some(record);
        }
    }

    /// The whole challenge's time, once every battlefield is won.
    pub fn total_s(&self) -> Option<u32> {
        let times: Option<Vec<u32>> = self
            .0
            .iter()
            .map(|record| record.as_ref().map(|record| record.cost_time_s))
            .collect();
        times
            .filter(|times| !times.is_empty())
            .map(|times| times.iter().sum())
    }

    pub fn win(&mut self, round: u32, record: &RoundRecord, team_use: TeamUse) -> RoundWin {
        let kept = self.get(round);
        if team_use == TeamUse::Exclusive {
            let resets = self.sharing(round, record);
            let replaces = kept.is_some_and(|kept| !kept.same_team(record));
            if replaces || !resets.is_empty() {
                return RoundWin::NeedsCommit { resets };
            }
        }

        if kept.is_none_or(|kept| record.cost_time_s < kept.cost_time_s) {
            self.put(round, record.clone());
        }

        RoundWin::Kept
    }

    /// The other battlefields won with a character or an equipment of `record`.
    fn sharing(&self, round: u32, record: &RoundRecord) -> Vec<u32> {
        self.iter()
            .filter(|(other, _)| *other != round)
            .filter(|(_, kept)| kept.is_some_and(|kept| kept.shares_with(record)))
            .map(|(other, _)| other)
            .collect()
    }

    /// The player took the win: it replaces the battlefield's record and wipes the sharing ones.
    pub fn commit(&mut self, round: u32, record: RoundRecord) -> Vec<u32> {
        let resets = self.sharing(round, &record);
        self.reset(&resets);
        self.put(round, record);

        resets
    }

    pub fn reset(&mut self, rounds: &[u32]) {
        for round in rounds {
            if let Some(slot) = self.slot(*round) {
                self.0[slot] = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATTLEFIELDS: usize = 3;

    fn record(cost_time_s: u32, avatars: &[u32], equips: &[u64]) -> RoundRecord {
        RoundRecord {
            cost_time_s,
            avatars: avatars.iter().copied().map(AvatarId).collect(),
            equips: equips.iter().copied().map(Guid).collect(),
        }
    }

    fn times(rounds: &Rounds) -> Vec<Option<u32>> {
        let time = |record: Option<&RoundRecord>| record.map(|record| record.cost_time_s);
        rounds.iter().map(|(_, record)| time(record)).collect()
    }

    #[test]
    fn a_shared_difficulty_keeps_the_fastest_win_of_each_battlefield_unasked() {
        let mut rounds = Rounds::new(BATTLEFIELDS);

        for (round, time) in [(1, 90), (1, 120), (2, 60), (1, 40)] {
            let win = rounds.win(round, &record(time, &[1, 2], &[9]), TeamUse::Shared);
            assert_eq!(win, RoundWin::Kept);
        }

        assert_eq!(times(&rounds), [Some(40), Some(60), None]);
    }

    #[test]
    fn the_total_time_stands_once_every_battlefield_is_won() {
        let mut rounds = Rounds::new(BATTLEFIELDS);
        rounds.win(1, &record(10, &[1], &[]), TeamUse::Shared);
        rounds.win(3, &record(30, &[1], &[]), TeamUse::Shared);
        assert_eq!(rounds.total_s(), None);

        rounds.win(2, &record(20, &[1], &[]), TeamUse::Shared);

        assert_eq!(rounds.total_s(), Some(60));
        assert_eq!(Rounds::new(0).total_s(), None);
    }

    #[test]
    fn an_exclusive_win_with_its_own_team_again_keeps_the_faster_time_unasked() {
        let mut rounds = Rounds::new(BATTLEFIELDS);
        rounds.win(1, &record(90, &[1, 2], &[8, 9]), TeamUse::Exclusive);

        let slower = rounds.win(1, &record(100, &[2, 1], &[9, 8]), TeamUse::Exclusive);
        let faster = rounds.win(1, &record(70, &[1, 2], &[8, 9]), TeamUse::Exclusive);

        assert_eq!((slower, faster), (RoundWin::Kept, RoundWin::Kept));
        assert_eq!(times(&rounds), [Some(70), None, None]);
    }

    #[test]
    fn an_exclusive_win_with_another_team_or_gear_asks_and_changes_nothing() {
        let mut rounds = Rounds::new(BATTLEFIELDS);
        rounds.win(1, &record(90, &[1, 2], &[8]), TeamUse::Exclusive);
        let before = rounds.clone();
        let asked = RoundWin::NeedsCommit { resets: Vec::new() };

        let other_team = rounds.win(1, &record(50, &[3], &[8]), TeamUse::Exclusive);
        let other_gear = rounds.win(1, &record(50, &[1, 2], &[7]), TeamUse::Exclusive);

        assert_eq!((other_team, other_gear), (asked.clone(), asked));
        assert_eq!(rounds, before);
    }

    #[test]
    fn a_committed_win_wipes_the_battlefields_sharing_a_character_or_an_equipment() {
        let mut rounds = Rounds::new(BATTLEFIELDS);
        rounds.win(1, &record(10, &[1], &[7]), TeamUse::Exclusive);
        rounds.win(2, &record(20, &[2], &[8]), TeamUse::Exclusive);
        let shares_both = record(30, &[1], &[8]);

        let win = rounds.win(3, &shares_both, TeamUse::Exclusive);
        assert_eq!(win, RoundWin::NeedsCommit { resets: vec![1, 2] });
        assert_eq!(times(&rounds), [Some(10), Some(20), None]);

        assert_eq!(rounds.commit(3, shares_both), [1, 2]);
        assert_eq!(times(&rounds), [None, None, Some(30)]);
    }

    #[test]
    fn a_battlefield_outside_the_level_holds_nothing() {
        let mut rounds = Rounds::new(BATTLEFIELDS);

        rounds.win(0, &record(10, &[1], &[]), TeamUse::Shared);
        rounds.win(4, &record(10, &[1], &[]), TeamUse::Shared);

        assert!(!rounds.holds(0) && !rounds.holds(4) && rounds.holds(3));
        assert_eq!(times(&rounds), [None, None, None]);
    }

    #[test]
    fn the_battlefields_round_trip_through_the_save() {
        let mut rounds = Rounds::new(BATTLEFIELDS);
        rounds.win(2, &record(20, &[2, 5], &[8, 1 << 40]), TeamUse::Shared);

        assert_eq!(Rounds::from_bins(BATTLEFIELDS, &rounds.to_bins()), rounds);
    }
}
