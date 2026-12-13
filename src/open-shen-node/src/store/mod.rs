mod chooser;
pub(crate) mod epoch;
pub(crate) mod homes;
pub(crate) mod kv;
pub(crate) mod online;
pub(crate) mod registry;
pub(crate) mod tracked;

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::{Identity, Incarnation, Region, Sender, ServerId, ServiceKind};
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::{debug, warn};

use crate::store::epoch::{EpochClock, HomeEpoch, LoginEpoch};
use crate::store::homes::HomeEntry;
use crate::store::online::{PlayerEntry, PlayerState, ReportedState};
use crate::store::registry::ServerRegistry;
use crate::store::tracked::Tracked;

/// Uids named in one re-announce's refusal warning. The counts cover the rest.
const MAX_LOGGED_REFUSALS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreConfig {
    pub server_ttl: Duration,
    pub pending_login_ttl: Duration,
    pub recovery_window: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Recovering { until: Instant },
    Serving,
}

/// The only holder of node state.
///
/// Every call is synchronous and takes `now` from the caller.
pub struct NodeStore {
    pub(crate) incarnation: Incarnation,
    pub(crate) region: Region,
    pub(crate) config: StoreConfig,
    pub(crate) mode: Mode,
    pub(crate) servers: ServerRegistry,
    pub(crate) players: Tracked<Uid, PlayerEntry>,
    pub(crate) homes: Tracked<Uid, HomeEntry>,
    /// Hold expiry per uid, independent of `players`.
    pub(crate) holds: Tracked<Uid, Instant>,
    pub(crate) epochs: EpochClock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreChange {
    ServerUp(Identity),
    ServerDown {
        identity: Identity,
        reason: DownReason,
        players_purged: u32,
        homes_purged: u32,
    },
    RecoveryFinished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownReason {
    Unregistered = 1,
    HeartbeatMissed = 2,
    ProbeFailed = 3,
    Restarted = 4,
}

impl DownReason {
    pub const ALL: [Self; 4] = [
        Self::Unregistered,
        Self::HeartbeatMissed,
        Self::ProbeFailed,
        Self::Restarted,
    ];

    /// `ServerChangedNotify.down_reason`.
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unregistered => "unregistered",
            Self::HeartbeatMissed => "heartbeat_missed",
            Self::ProbeFailed => "probe_failed",
            Self::Restarted => "restarted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnouncedPlayer {
    pub uid: Uid,
    /// `Online` or `SaveWait`. `Offline` only moves the epoch clock.
    pub state: ReportedState,
    pub epoch: LoginEpoch,
    pub gate: Option<(ServerId, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnouncedHome {
    pub owner: Uid,
    pub epoch: HomeEpoch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReannounceOutcome {
    pub conflicting_players: Vec<Uid>,
    pub conflicting_homes: Vec<Uid>,
    /// Players the announcer won from another game, which must be kicked there.
    pub displaced_players: Vec<(ServerId, Uid)>,
    /// Homes won from another game, with that game's epoch, to drop there.
    pub displaced_homes: Vec<(ServerId, Uid, HomeEpoch)>,
    /// Was nothing taken because this copy hasn't seen the announcer register yet?
    pub unregistered: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlineCount {
    /// `Online` entries in every game. Pending and save-wait ones are not players in the world.
    pub total: u32,
    /// Lowest game id first.
    pub games: Vec<GameCount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameCount {
    pub game: ServerId,
    pub online: u32,
    pub save_wait: u32,
}

impl NodeStore {
    /// An empty store, recovering, whose first epoch is `first_epoch`.
    pub fn new(
        region: Region,
        incarnation: Incarnation,
        config: StoreConfig,
        now: Instant,
        first_epoch: u64,
    ) -> Self {
        Self {
            incarnation,
            region,
            config,
            mode: Mode::Recovering { until: now + config.recovery_window },
            servers: ServerRegistry::default(),
            players: Tracked::default(),
            homes: Tracked::default(),
            holds: Tracked::default(),
            epochs: EpochClock::new(first_epoch),
        }
    }

    pub fn incarnation(&self) -> Incarnation {
        self.incarnation
    }

    pub fn region(&self) -> &Region {
        &self.region
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Forgets `partition`'s players, homes and holds without writing anything for them.
    pub(crate) fn forget_partition(&mut self, map: PartitionMap, partition: Partition) {
        let gone = |uid: &Uid| map.of_uid(*uid) == partition;
        self.players.forget(gone);
        self.homes.forget(gone);
        self.holds.forget(gone);
    }

    pub fn expire(&mut self, now: Instant) -> Vec<StoreChange> {
        let mut changes = self.expire_servers(now);
        self.expire_logins(now);
        if let Mode::Recovering { until } = self.mode
            && until <= now
        {
            self.mode = Mode::Serving;
            changes.push(StoreChange::RecoveryFinished);
        }

        changes
    }

    pub fn reannounce(
        &mut self,
        game: &Sender,
        players: &[AnnouncedPlayer],
        homes: &[AnnouncedHome],
    ) -> ReannounceOutcome {
        let mut outcome = ReannounceOutcome::default();
        let held = self.servers.get(game.kind, game.id);
        let held = held.map(|record| record.identity.incarnation);
        if game.kind != ServiceKind::Game || held != Some(game.incarnation) {
            debug!(
                "re-announce from unregistered game {} ignored",
                game.id.get()
            );
            // An older process is superseded; a newer or unknown one announces again later.
            outcome.unregistered = held.is_none_or(|held| held < game.incarnation);
            return outcome;
        }

        let (mut refused_players, mut refused_homes) = (Vec::new(), Vec::new());
        for player in players {
            self.reannounce_player(game, player, &mut outcome, &mut refused_players);
        }

        for home in homes {
            self.reannounce_home(game, home, &mut outcome, &mut refused_homes);
        }

        if !refused_players.is_empty() || !refused_homes.is_empty() {
            let (id, players, homes) = (game.id.get(), refused_players.len(), refused_homes.len());
            refused_players.truncate(MAX_LOGGED_REFUSALS);
            refused_homes.truncate(MAX_LOGGED_REFUSALS);
            warn!(
                "game {id}: refused players {refused_players:?} ({players} in all) and homes of \
                 {refused_homes:?} ({homes} in all), 2^32 past the epoch clock"
            );
        }

        outcome
    }

    /// Takes one announced player, unless its epoch is past the clock's lead or another game wins.
    fn reannounce_player(
        &mut self,
        game: &Sender,
        player: &AnnouncedPlayer,
        outcome: &mut ReannounceOutcome,
        refused: &mut Vec<u32>,
    ) {
        let observed = self.epochs.observe(player.epoch.get());
        let state = match player.state {
            ReportedState::Online => PlayerState::Online,
            ReportedState::SaveWait => PlayerState::SaveWait,
            ReportedState::Offline => return,
        };

        if !observed {
            self.refuse_player(game, player, outcome, refused);
            return;
        }

        let existing = self
            .players
            .get(&player.uid)
            .map(|entry| (entry.game, entry.epoch));
        if let Some((holder, epoch)) = existing
            && self.servers.is_game(holder)
        {
            if keeps_existing(holder, epoch, game.id, player.epoch) {
                if holder != game.id {
                    outcome.conflicting_players.push(player.uid);
                }

                return;
            }

            if holder != game.id {
                outcome.displaced_players.push((holder, player.uid));
            }
        }

        let entry = PlayerEntry {
            state,
            epoch: player.epoch,
            game: game.id,
            gate: player.gate,
            pending: None,
            nickname: String::new(),
        };
        self.players.insert(player.uid, entry);
    }

    /// Refuses a player whose epoch is past the clock's lead, seating it as save-wait unless kept.
    fn refuse_player(
        &mut self,
        game: &Sender,
        player: &AnnouncedPlayer,
        outcome: &mut ReannounceOutcome,
        refused: &mut Vec<u32>,
    ) {
        outcome.conflicting_players.push(player.uid);
        refused.push(player.uid.0);

        let kept = self.players.get(&player.uid).is_some_and(|entry| {
            self.servers.is_game(entry.game)
                && (entry.game != game.id || entry.state == PlayerState::Pending)
        });
        if !kept {
            // The game kicks it, then its save-wait and offline carry this epoch.
            let entry = PlayerEntry {
                state: PlayerState::SaveWait,
                epoch: player.epoch,
                game: game.id,
                gate: None,
                pending: None,
                nickname: String::new(),
            };
            self.players.insert(player.uid, entry);
        }
    }

    /// Takes one announced home, unless its epoch is past the clock's lead or another game wins.
    fn reannounce_home(
        &mut self,
        game: &Sender,
        home: &AnnouncedHome,
        outcome: &mut ReannounceOutcome,
        refused: &mut Vec<u32>,
    ) {
        if !self.epochs.observe(home.epoch.get()) {
            outcome.conflicting_homes.push(home.owner);
            refused.push(home.owner.0);
            if self
                .homes
                .get(&home.owner)
                .is_some_and(|entry| entry.game == game.id)
            {
                self.homes.remove(&home.owner);
            }

            return;
        }

        let existing = self
            .homes
            .get(&home.owner)
            .map(|entry| (entry.game, entry.epoch));
        if let Some((holder, epoch)) = existing
            && self.servers.is_game(holder)
        {
            if keeps_existing(holder, epoch, game.id, home.epoch) {
                if holder != game.id {
                    outcome.conflicting_homes.push(home.owner);
                }

                return;
            }

            if holder != game.id {
                outcome.displaced_homes.push((holder, home.owner, epoch));
            }
        }

        let entry = HomeEntry { game: game.id, epoch: home.epoch };
        self.homes.insert(home.owner, entry);
    }

    /// Counts only the uids `counted` keeps.
    pub fn online_count(&self, counted: impl Fn(Uid) -> bool) -> OnlineCount {
        let mut per_game: BTreeMap<ServerId, GameCount> = BTreeMap::new();
        let entries = self.players.iter().filter(|(uid, _)| counted(**uid));
        for (_, entry) in entries {
            let count = per_game.entry(entry.game).or_insert(GameCount {
                game: entry.game,
                online: 0,
                save_wait: 0,
            });
            match entry.state {
                PlayerState::Online => count.online += 1,
                PlayerState::SaveWait => count.save_wait += 1,
                PlayerState::Pending => {}
            }
        }

        let games: Vec<GameCount> = per_game
            .into_values()
            .filter(|count| count.online + count.save_wait > 0)
            .collect();
        let total = games.iter().map(|count| count.online).sum();

        OnlineCount { total, games }
    }

    /// Drops every player and home entry on `game`.
    ///
    /// Returns how many of each went.
    pub(crate) fn purge_game(&mut self, game: ServerId) -> (u32, u32) {
        self.purge_game_entries(game, None)
    }

    /// The committed entries on `game` now, so a later purge leaves the ones added since.
    pub(crate) fn game_entries(&self, game: ServerId) -> GameEntries {
        let mut entries = GameEntries::default();
        for (uid, entry) in self.players.iter() {
            if entry.game == game && entry.pending.is_none() {
                entries.players.insert((*uid, entry.epoch));
            }
            let previous = entry.pending.as_ref().and_then(|p| p.previous.as_ref());
            if let Some(previous) = previous.filter(|previous| previous.game == game) {
                entries.players.insert((*uid, previous.epoch));
            }
        }
        for (owner, home) in self.homes.iter() {
            if home.game == game {
                entries.homes.insert((*owner, home.epoch));
            }
        }

        entries
    }

    /// `purge_game`, limited to the entries in `only` when given.
    pub(crate) fn purge_game_entries(
        &mut self,
        game: ServerId,
        only: Option<&GameEntries>,
    ) -> (u32, u32) {
        let player_gone = |uid: Uid, epoch: LoginEpoch| {
            only.is_none_or(|only| only.players.contains(&(uid, epoch)))
        };
        let home_gone = |owner: Uid, epoch: HomeEpoch| {
            only.is_none_or(|only| only.homes.contains(&(owner, epoch)))
        };
        let (players, homes) = (self.players.len(), self.homes.len());
        self.players
            .retain(|uid, entry| entry.game != game || !player_gone(*uid, entry.epoch));
        let replaced_on_game = |uid: Uid, entry: &PlayerEntry| {
            let previous = entry.pending.as_ref().and_then(|p| p.previous.as_ref());
            previous
                .is_some_and(|previous| previous.game == game && player_gone(uid, previous.epoch))
        };
        let orphaned: Vec<Uid> = self
            .players
            .iter()
            .filter(|(uid, entry)| replaced_on_game(**uid, entry))
            .map(|(uid, _)| *uid)
            .collect();
        for uid in orphaned {
            if let Some(pending) = self.players.get_mut(&uid).and_then(|e| e.pending.as_mut()) {
                pending.previous = None;
            }
        }

        self.homes
            .retain(|owner, entry| entry.game != game || !home_gone(*owner, entry.epoch));
        let purged =
            |before: usize, after: usize| u32::try_from(before - after).unwrap_or(u32::MAX);

        (
            purged(players, self.players.len()),
            purged(homes, self.homes.len()),
        )
    }
}

/// One game's committed players and homes, by uid and epoch, read before a purge.
#[derive(Debug, Default)]
pub(crate) struct GameEntries {
    players: HashSet<(Uid, LoginEpoch)>,
    homes: HashSet<(Uid, HomeEpoch)>,
}

/// Whether the held entry beats the announced one: the higher epoch wins.
///
/// On a tie the entry already held stays, unless the announcer holds it.
fn keeps_existing<E: Ord>(holder: ServerId, held: E, announcer: ServerId, announced: E) -> bool {
    match holder == announcer {
        true => held > announced,
        false => held >= announced,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::time::Duration;

    use open_shen_transport::{
        Identity, Incarnation, Region, Scope, Sender, ServerId, ServiceKind,
    };
    use open_shen_types::Uid;
    use tokio::time::Instant;

    use super::{Mode, NodeStore, StoreConfig};
    use crate::store::epoch::LoginEpoch;
    use crate::store::online::LoginIntent;

    pub(crate) const SERVER_TTL: Duration = Duration::from_secs(15);
    pub(crate) const PENDING_TTL: Duration = Duration::from_secs(60);
    pub(crate) const RECOVERY: Duration = Duration::from_secs(10);
    pub(crate) const GATE: ServerId = sid(100);

    pub(crate) const fn sid(value: u32) -> ServerId {
        ServerId::new(value).expect("test ids are nonzero")
    }

    pub(crate) fn region() -> Region {
        Region::new("dev").unwrap()
    }

    pub(crate) fn config() -> StoreConfig {
        StoreConfig {
            server_ttl: SERVER_TTL,
            pending_login_ttl: PENDING_TTL,
            recovery_window: RECOVERY,
        }
    }

    pub(crate) fn recovering(now: Instant) -> NodeStore {
        NodeStore::new(region(), Incarnation::random(), config(), now, 1_000_000)
    }

    pub(crate) fn serving(now: Instant) -> NodeStore {
        let mut store = recovering(now);
        store.mode = Mode::Serving;
        store
    }

    pub(crate) fn identity(kind: ServiceKind, id: u32) -> Identity {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(region()),
        };
        Identity::new(scope, kind, sid(id)).unwrap()
    }

    /// One incarnation up.
    ///
    /// Two `Incarnation::random()` in one ms order randomly.
    pub(crate) fn restarted(identity: &Identity) -> Identity {
        let incarnation = Incarnation::new(identity.incarnation.get() + 1).unwrap();
        Identity { incarnation, ..identity.clone() }
    }

    pub(crate) fn sender(identity: &Identity) -> Sender {
        Sender {
            scope: identity.scope.clone(),
            kind: identity.kind,
            id: identity.id,
            incarnation: identity.incarnation,
        }
    }

    /// Registers game `id` with no endpoints, no commands and no load.
    pub(crate) fn add_game(store: &mut NodeStore, id: u32, now: Instant) -> Identity {
        let game = identity(ServiceKind::Game, id);
        store.register(game.clone(), Vec::new(), Vec::new(), now);
        game
    }

    /// A fresh login for `uid` through `GATE`, committed by the game it was sent to.
    pub(crate) fn log_in(store: &mut NodeStore, uid: u32, now: Instant) -> (ServerId, LoginEpoch) {
        let grant = store
            .login_begin(GATE, uid, Uid(uid), LoginIntent::Fresh, now)
            .expect("the login is granted");
        store
            .login_commit(grant.game, Uid(uid), grant.epoch)
            .expect("the login commits");
        (grant.game, grant.epoch)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{Load, ServerState, ServiceKind};

    use super::testing::*;
    use super::*;
    use crate::store::online::{LoginIntent, LoginRefusal, PlayerState, StatusUpdate};

    #[test]
    fn logins_are_refused_while_recovering_and_served_after_the_window() {
        let start = Instant::now();
        let mut store = recovering(start);
        add_game(&mut store, 1, start);

        let early = store.login_begin(GATE, 1, Uid(7), LoginIntent::Fresh, start);
        let changes = store.expire(start + RECOVERY + Duration::from_millis(1));
        let later = store.login_begin(GATE, 1, Uid(7), LoginIntent::Fresh, start + RECOVERY);

        assert_eq!(early.err(), Some(LoginRefusal::Recovering));
        assert_eq!(changes, [StoreChange::RecoveryFinished]);
        assert_eq!(store.mode(), Mode::Serving);
        assert_eq!(later.unwrap().game, sid(1));
    }

    #[test]
    fn reannounce_restores_the_online_map() {
        let now = Instant::now();
        let mut store = recovering(now);
        let game = add_game(&mut store, 1, now);
        let epoch = LoginEpoch::new(5_000_000).unwrap();
        let players = [
            AnnouncedPlayer {
                uid: Uid(7),
                state: ReportedState::Online,
                epoch,
                gate: Some((GATE, 3)),
            },
            AnnouncedPlayer {
                uid: Uid(8),
                state: ReportedState::SaveWait,
                epoch,
                gate: None,
            },
        ];
        let homes = [AnnouncedHome {
            owner: Uid(7),
            epoch: HomeEpoch::new(5_000_001).unwrap(),
        }];

        let outcome = store.reannounce(&sender(&game), &players, &homes);

        assert_eq!(outcome, ReannounceOutcome::default());
        let online = store.locate(Uid(7)).unwrap();
        assert_eq!(
            (online.state, online.game, online.epoch, online.gate),
            (PlayerState::Online, sid(1), epoch, Some((GATE, 3)))
        );
        assert_eq!(store.locate(Uid(8)).unwrap().state, PlayerState::SaveWait);
        assert_eq!(store.home_locate(Uid(7)), Some(sid(1)));
        assert!(store.epochs.issue() > 5_000_001);
    }

    #[test]
    fn reannounce_conflict_keeps_the_higher_epoch_and_reports_the_loser() {
        let now = Instant::now();
        let mut store = recovering(now);
        let (first, second) = (add_game(&mut store, 1, now), add_game(&mut store, 2, now));
        let announce = |uid, epoch| AnnouncedPlayer {
            uid: Uid(uid),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(epoch).unwrap(),
            gate: None,
        };
        let home = |owner, epoch| AnnouncedHome {
            owner: Uid(owner),
            epoch: HomeEpoch::new(epoch).unwrap(),
        };
        store.reannounce(
            &sender(&first),
            &[announce(7, 10), announce(8, 30)],
            &[home(7, 10), home(8, 30)],
        );

        let outcome = store.reannounce(
            &sender(&second),
            &[announce(7, 20), announce(8, 20)],
            &[home(7, 20), home(8, 20)],
        );

        assert_eq!(outcome.conflicting_players, [Uid(8)]);
        assert_eq!(outcome.displaced_players, [(sid(1), Uid(7))]);
        assert_eq!(outcome.conflicting_homes, [Uid(8)]);
        let dropped = (sid(1), Uid(7), HomeEpoch::new(10).unwrap());
        assert_eq!(outcome.displaced_homes, [dropped]);
        assert_eq!(store.locate(Uid(7)).unwrap().game, sid(2));
        assert_eq!(store.locate(Uid(8)).unwrap().game, sid(1));
        assert_eq!(store.home_locate(Uid(7)), Some(sid(2)));
        assert_eq!(store.home_locate(Uid(8)), Some(sid(1)));
    }

    #[test]
    fn reannounce_refuses_epochs_more_than_2_pow_32_above_the_clock() {
        let now = Instant::now();
        let mut store = recovering(now);
        let game = add_game(&mut store, 1, now);
        let far = store.epochs.issue() + (1 << 32) + 10;
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(far).unwrap(),
            gate: None,
        };
        let home = AnnouncedHome { owner: Uid(8), epoch: HomeEpoch::new(far).unwrap() };

        let outcome = store.reannounce(&sender(&game), &[player], &[home]);

        assert_eq!(outcome.conflicting_players, [Uid(7)]);
        assert_eq!(outcome.conflicting_homes, [Uid(8)]);
        assert_eq!(store.locate(Uid(7)).unwrap().state, PlayerState::SaveWait);
        assert_eq!(store.home_locate(Uid(8)), None);
        assert!(store.epochs.issue() < far);
    }

    #[test]
    fn reannounce_refuses_the_same_entries_in_either_order() {
        let now = Instant::now();
        let refused = |order: [usize; 2]| {
            let mut store = recovering(now);
            let game = add_game(&mut store, 1, now);
            let limit = store.epochs.lead_limit();
            let entries =
                [(7, limit), (8, limit + (1 << 31))].map(|(uid, epoch)| AnnouncedPlayer {
                    uid: Uid(uid),
                    state: ReportedState::Online,
                    epoch: LoginEpoch::new(epoch).unwrap(),
                    gate: None,
                });
            let players = order.map(|index| entries[index]);
            let outcome = store.reannounce(&sender(&game), &players, &[]);
            (outcome.conflicting_players, store.locate(Uid(7)).is_some())
        };

        assert_eq!(refused([0, 1]), (vec![Uid(8)], true));
        assert_eq!(refused([1, 0]), (vec![Uid(8)], true));
    }

    #[test]
    fn reannounce_refuses_the_same_entries_across_requests_in_either_order() {
        let now = Instant::now();
        let refused = |order: [usize; 2]| {
            let mut store = recovering(now);
            let game = add_game(&mut store, 1, now);
            let limit = store.epochs.lead_limit();
            let entries =
                [(7, limit), (8, limit + (1 << 31))].map(|(uid, epoch)| AnnouncedPlayer {
                    uid: Uid(uid),
                    state: ReportedState::Online,
                    epoch: LoginEpoch::new(epoch).unwrap(),
                    gate: None,
                });
            let mut conflicting = Vec::new();
            for index in order {
                let outcome = store.reannounce(&sender(&game), &[entries[index]], &[]);
                conflicting.extend(outcome.conflicting_players);
            }
            (conflicting, store.locate(Uid(7)).map(|entry| entry.epoch))
        };

        let accepted = Some(LoginEpoch::new(1_000_000 + (1 << 32)).unwrap());
        assert_eq!(refused([0, 1]), (vec![Uid(8)], accepted));
        assert_eq!(refused([1, 0]), (vec![Uid(8)], accepted));
    }

    #[test]
    fn reannounce_takes_an_epoch_2_pow_32_above_the_clock_and_refuses_one_more() {
        let now = Instant::now();
        let mut store = recovering(now);
        let game = add_game(&mut store, 1, now);
        let edge = 1_000_000 + (1 << 32);
        let players = [(7, edge), (8, edge + 1)].map(|(uid, epoch)| AnnouncedPlayer {
            uid: Uid(uid),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(epoch).unwrap(),
            gate: None,
        });

        let outcome = store.reannounce(&sender(&game), &players, &[]);

        assert_eq!(outcome.conflicting_players, [Uid(8)]);
        assert_eq!(store.locate(Uid(7)).unwrap().state, PlayerState::Online);
        assert_eq!(store.epochs.issue(), edge + 1);
    }

    #[test]
    fn reannounce_observes_offline_epochs_under_the_cap_and_nothing_else() {
        let now = Instant::now();
        let mut store = recovering(now);
        let game = add_game(&mut store, 1, now);
        let far = store.epochs.lead_limit() + 10;
        let offline = |uid, epoch| AnnouncedPlayer {
            uid: Uid(uid),
            state: ReportedState::Offline,
            epoch: LoginEpoch::new(epoch).unwrap(),
            gate: None,
        };

        let outcome = store.reannounce(
            &sender(&game),
            &[offline(7, 5_000_000), offline(8, far)],
            &[],
        );

        assert_eq!(outcome, ReannounceOutcome::default());
        assert!(store.locate(Uid(7)).is_none());
        let next = store.epochs.issue();
        assert!(next > 5_000_000 && next < far, "{next}");
    }

    #[test]
    fn a_refused_entry_another_live_game_holds_is_kept_and_reported() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (_, held) = log_in(&mut store, 7, now);
        let other = add_game(&mut store, 2, now);
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(store.epochs.lead_limit() + 10).unwrap(),
            gate: None,
        };

        let outcome = store.reannounce(&sender(&other), &[player], &[]);

        assert_eq!(outcome.conflicting_players, [Uid(7)]);
        let entry = store.locate(Uid(7)).unwrap();
        assert_eq!((entry.game, entry.epoch), (sid(1), held));
    }

    #[test]
    fn a_refused_entry_the_announcer_holds_waits_for_its_offline() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        let far = LoginEpoch::new(store.epochs.lead_limit() + 10).unwrap();
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: far,
            gate: Some((GATE, 3)),
        };

        let outcome = store.reannounce(&sender(&game), &[player], &[]);

        assert_eq!(outcome.conflicting_players, [Uid(7)]);
        let entry = store.locate(Uid(7)).unwrap();
        let kicked = (entry.state, entry.game, entry.epoch, entry.gate);
        assert_eq!(kicked, (PlayerState::SaveWait, sid(1), far, None));
        let offline = StatusUpdate {
            uid: Uid(7),
            state: ReportedState::Offline,
            epoch: far,
        };
        store.player_status(sid(1), &[offline]);
        assert!(store.locate(Uid(7)).is_none());
    }

    #[test]
    fn a_refused_save_wait_player_stays_on_its_game_without_moving_the_clock() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let game = add_game(&mut store, 2, now);
        let far = LoginEpoch::new(store.epochs.lead_limit() + 10).unwrap();
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::SaveWait,
            epoch: far,
            gate: None,
        };

        let outcome = store.reannounce(&sender(&game), &[player], &[]);

        assert_eq!(outcome.conflicting_players, [Uid(7)]);
        let entry = store.locate(Uid(7)).unwrap();
        assert_eq!((entry.state, entry.game), (PlayerState::SaveWait, sid(2)));
        let transfer = LoginIntent::TransferToHome(Uid(9));
        let refusal = store.login_begin(GATE, 3, Uid(7), transfer, now).err();
        assert_eq!(refusal, Some(LoginRefusal::StillOnlineElsewhere(sid(2))));
        assert!(store.epochs.issue() < far.get());
    }

    #[test]
    fn a_refused_home_the_announcer_holds_is_dropped() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);
        store.home_claim(sid(1), Uid(7));
        let home = AnnouncedHome {
            owner: Uid(7),
            epoch: HomeEpoch::new(store.epochs.lead_limit() + 10).unwrap(),
        };

        let outcome = store.reannounce(&sender(&game), &[], &[home]);

        assert_eq!(outcome.conflicting_homes, [Uid(7)]);
        assert_eq!(store.home_locate(Uid(7)), None);
    }

    #[test]
    fn a_refused_player_does_not_stop_their_home_merging() {
        let now = Instant::now();
        let mut store = recovering(now);
        let game = add_game(&mut store, 1, now);
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(store.epochs.lead_limit() + 10).unwrap(),
            gate: None,
        };
        let home = AnnouncedHome {
            owner: Uid(7),
            epoch: HomeEpoch::new(5_000_000).unwrap(),
        };

        let outcome = store.reannounce(&sender(&game), &[player], &[home]);

        assert_eq!(outcome.conflicting_players, [Uid(7)]);
        assert!(outcome.conflicting_homes.is_empty());
        assert_eq!(store.locate(Uid(7)).unwrap().state, PlayerState::SaveWait);
        assert_eq!(store.home_locate(Uid(7)), Some(sid(1)));
    }

    #[test]
    fn reannounce_from_an_unregistered_game_is_ignored() {
        let now = Instant::now();
        let mut store = recovering(now);
        let stranger = identity(ServiceKind::Game, 9);
        let player = AnnouncedPlayer {
            uid: Uid(7),
            state: ReportedState::Online,
            epoch: LoginEpoch::new(10).unwrap(),
            gate: None,
        };

        store.reannounce(&sender(&stranger), &[player], &[]);

        assert!(store.locate(Uid(7)).is_none());
    }

    #[test]
    fn online_count_splits_online_and_save_wait_per_game() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        let (game, epoch) = log_in(&mut store, 8, now);
        let save_wait = StatusUpdate { uid: Uid(8), state: ReportedState::SaveWait, epoch };
        store.player_status(game, &[save_wait]);
        add_game(&mut store, 2, now);
        let draining = (Load::default(), ServerState::Draining);
        store.heartbeat(&sender(&first), draining.0, draining.1, now);
        log_in(&mut store, 9, now);
        store
            .login_begin(GATE, 4, Uid(10), LoginIntent::Fresh, now)
            .unwrap();

        let count = store.online_count(|_| true);

        assert_eq!(count.total, 2);
        let per_game = [(sid(1), 1, 1), (sid(2), 1, 0)]
            .map(|(game, online, save_wait)| GameCount { game, online, save_wait });
        assert_eq!(count.games, per_game);
    }
}
