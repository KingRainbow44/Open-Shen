//! Node's online table as last fetched, which the `player` argument resolves against.

use std::cell::Cell;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use open_shen_commands::{OnlinePlayer, Players};
use open_shen_types::Uid;
use tokio::time::Instant;

/// A line that names a player fetches the table again once it is this old.
const MAX_AGE: Duration = Duration::from_secs(30);

/// Any player can chat a name nobody has, so a miss fetches the table at most this often.
const MISS_GAP: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct OnlineTable(RwLock<Arc<Snapshot>>);

#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    players: Vec<OnlinePlayer>,
    /// `None` until the first fetch.
    fetched: Option<Instant>,
}

/// A snapshot as one parse sees it, noting whether the parse asked it and what it lacked.
pub(crate) struct Watched<'a> {
    snapshot: &'a Snapshot,
    asked: Cell<bool>,
    missed: Cell<bool>,
}

impl OnlineTable {
    pub(crate) fn current(&self) -> Arc<Snapshot> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keeps `players` as fetched now.
    pub(crate) fn store(&self, players: Vec<OnlinePlayer>) -> Arc<Snapshot> {
        let snapshot = Arc::new(Snapshot { players, fetched: Some(Instant::now()) });
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = snapshot.clone();

        snapshot
    }
}

impl Snapshot {
    pub(crate) fn players(&self) -> &[OnlinePlayer] {
        &self.players
    }

    /// Never fetched, or fetched long enough ago that a line naming a player fetches again.
    pub(crate) fn old(&self) -> bool {
        self.older_than(MAX_AGE)
    }

    fn older_than(&self, age: Duration) -> bool {
        self.fetched.is_none_or(|at| at.elapsed() >= age)
    }
}

impl Players for Snapshot {
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        let prefix = prefix.to_lowercase();
        self.players
            .iter()
            .filter(|player| player.nickname.to_lowercase().starts_with(&prefix))
            .cloned()
            .collect()
    }

    fn known(&self, uid: Uid) -> bool {
        self.players.iter().any(|player| player.uid == uid)
    }
}

impl<'a> Watched<'a> {
    pub(crate) fn new(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            asked: Cell::new(false),
            missed: Cell::new(false),
        }
    }

    /// Whether the line should be read again on a fresh table, given whether it `failed`.
    pub(crate) fn stale(&self, failed: bool) -> bool {
        let old = self.asked.get() && self.snapshot.old();
        let missed = failed && self.missed.get() && self.snapshot.older_than(MISS_GAP);

        old || missed
    }
}

impl Players for Watched<'_> {
    /// A miss is a word no nickname equals, as the parser takes only an exact match.
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        let found = self.snapshot.online(prefix);
        let lowered = prefix.to_lowercase();
        let exact = found
            .iter()
            .any(|player| player.nickname.to_lowercase() == lowered);

        self.asked.set(true);
        self.missed.set(self.missed.get() || !exact);

        found
    }

    fn known(&self, uid: Uid) -> bool {
        let known = self.snapshot.known(uid);

        self.asked.set(true);
        self.missed.set(self.missed.get() || !known);

        known
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(uid: u32, nickname: &str) -> OnlinePlayer {
        OnlinePlayer { uid: Uid(uid), nickname: nickname.into() }
    }

    fn fetched() -> Arc<Snapshot> {
        let table = OnlineTable::default();

        table.store(vec![player(1, "Lumine"), player(2, "Paimon")])
    }

    #[tokio::test(start_paused = true)]
    async fn online_players_match_a_nickname_prefix_in_any_case() {
        let snapshot = fetched();

        assert_eq!(snapshot.online("LU"), [player(1, "Lumine")]);
        assert_eq!(snapshot.online("").len(), 2);
        assert!(snapshot.online("x").is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn any_uid_in_the_table_is_known_whichever_game_holds_it() {
        let snapshot = fetched();

        assert!(snapshot.known(Uid(2)));
        assert!(!snapshot.known(Uid(3)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_that_never_asked_for_a_player_never_fetches() {
        let empty = Snapshot::default();
        let watched = Watched::new(&empty);

        assert!(!watched.stale(true));
    }

    #[tokio::test(start_paused = true)]
    async fn the_first_line_naming_a_player_fetches_the_table() {
        let empty = Snapshot::default();
        let watched = Watched::new(&empty);

        watched.online("Lumine");

        assert!(watched.stale(false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_line_that_missed_a_player_fetches_at_most_once_per_gap() {
        let snapshot = fetched();
        let missed = |snapshot: &Snapshot, failed| {
            let watched = Watched::new(snapshot);
            watched.online("Venti");
            watched.stale(failed)
        };

        let at_once = missed(&snapshot, true);
        tokio::time::advance(MISS_GAP).await;
        let after_the_gap = missed(&snapshot, true);
        let parsed_anyway = missed(&snapshot, false);

        assert_eq!(
            [at_once, after_the_gap, parsed_anyway],
            [false, true, false]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_prefix_of_a_nickname_is_still_a_miss() {
        let snapshot = fetched();
        tokio::time::advance(MISS_GAP).await;
        let watched = Watched::new(&snapshot);

        watched.online("Lumi");

        assert!(watched.stale(true));
    }

    #[tokio::test(start_paused = true)]
    async fn a_hit_fetches_again_only_once_the_table_is_old() {
        let snapshot = fetched();
        let hit = |snapshot: &Snapshot| {
            let watched = Watched::new(snapshot);
            watched.online("lumine");
            watched.known(Uid(1));
            watched.stale(true)
        };

        let fresh = hit(&snapshot);
        tokio::time::advance(MAX_AGE).await;
        let old = hit(&snapshot);

        assert_eq!([fresh, old], [false, true]);
    }
}
