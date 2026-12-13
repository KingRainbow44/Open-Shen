use std::time::Duration;

use open_shen_transport::ServerId;
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::debug;

use crate::store::chooser::choose;
use crate::store::epoch::LoginEpoch;
use crate::store::{Mode, NodeStore};

/// Holds longer than this are cut to it.
pub const MAX_HOLD: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    /// Node granted a login. The game has not committed it yet.
    Pending,
    Online,
    /// Logged out, the game still holds unsaved data.
    SaveWait,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerEntry {
    pub state: PlayerState,
    pub epoch: LoginEpoch,
    pub game: ServerId,
    /// Gate and the gate's session id, kept as the wire's `u32`.
    pub gate: Option<(ServerId, u32)>,
    pub pending: Option<PendingLogin>,
    /// Empty until the game reports it.
    pub nickname: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingLogin {
    pub deadline: Instant,
    /// Restored if the login never commits.
    pub previous: Option<Box<PlayerEntry>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginIntent {
    Fresh,
    TransferToPlayer(Uid),
    TransferToHome(Uid),
}

/// What the node owning a transfer target's partition said about it, asked before the login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remote {
    /// The host's game while it is online.
    Player(Option<ServerId>),
    /// The game hosting the home, and the owner's game while online.
    Home {
        hosted: Option<ServerId>,
        online: Option<ServerId>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginGrant {
    pub game: ServerId,
    pub epoch: LoginEpoch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginRefusal {
    Recovering,
    NoGameServer,
    TargetOffline,
    StillOnlineElsewhere(ServerId),
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldRefusal {
    Online,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitRefusal {
    Superseded { current: LoginEpoch },
    NotPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusUpdate {
    pub uid: Uid,
    pub state: ReportedState,
    pub epoch: LoginEpoch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportedState {
    Online,
    SaveWait,
    Offline,
}

impl NodeStore {
    pub fn login_begin(
        &mut self,
        gate: ServerId,
        session: u32,
        uid: Uid,
        intent: LoginIntent,
        now: Instant,
    ) -> Result<LoginGrant, LoginRefusal> {
        self.login_begin_with(gate, session, uid, intent, None, now)
    }

    /// `login_begin` for a transfer whose target another node's partition holds.
    pub fn login_begin_with(
        &mut self,
        gate: ServerId,
        session: u32,
        uid: Uid,
        intent: LoginIntent,
        remote: Option<Remote>,
        now: Instant,
    ) -> Result<LoginGrant, LoginRefusal> {
        if matches!(self.mode, Mode::Recovering { .. }) {
            return Err(LoginRefusal::Recovering);
        }

        if self.holds.get(&uid).is_some_and(|until| *until > now) {
            return Err(LoginRefusal::Held);
        }

        if self.live_entry(uid).is_none() {
            self.players.remove(&uid);
        }

        let game = self.login_target(uid, intent, remote)?;
        let epoch = self.epochs.next_login();

        let replaced = self.players.remove(&uid);
        let nickname = replaced
            .as_ref()
            .map(|entry| entry.nickname.clone())
            .unwrap_or_default();
        let previous = replaced.and_then(|entry| match entry.pending {
            Some(superseded) => superseded.previous,
            None => Some(Box::new(entry)),
        });
        let pending = PendingLogin {
            deadline: now + self.config.pending_login_ttl,
            previous,
        };

        let entry = PlayerEntry {
            state: PlayerState::Pending,
            epoch,
            game,
            gate: Some((gate, session)),
            pending: Some(pending),
            nickname,
        };

        self.players.insert(uid, entry);
        self.servers.add_optimistic(game, 1);

        Ok(LoginGrant { game, epoch })
    }

    pub fn login_commit(
        &mut self,
        game: ServerId,
        uid: Uid,
        epoch: LoginEpoch,
    ) -> Result<(), CommitRefusal> {
        let Some(entry) = self.players.get_mut(&uid) else {
            return Err(CommitRefusal::NotPending);
        };

        let current = entry.epoch;
        if current != epoch || entry.game != game {
            return Err(CommitRefusal::Superseded { current });
        }

        match entry.state {
            PlayerState::Pending => {
                entry.state = PlayerState::Online;
                entry.pending = None;
                Ok(())
            }
            PlayerState::Online => Ok(()),
            PlayerState::SaveWait => Err(CommitRefusal::Superseded { current }),
        }
    }

    /// `game` is the sender when a game aborts; it also drops a login that game committed.
    pub fn login_abort(&mut self, uid: Uid, epoch: LoginEpoch, game: Option<ServerId>) {
        let abort = self.players.get(&uid).is_some_and(|entry| {
            let committed = entry.state == PlayerState::Online && Some(entry.game) == game;
            entry.epoch == epoch && (entry.state == PlayerState::Pending || committed)
        });
        if abort {
            self.roll_back(uid);
        }
    }

    pub fn player_status(&mut self, game: ServerId, updates: &[StatusUpdate]) {
        for update in updates {
            let uid = update.uid;
            let Some(entry) = self.players.get_mut(&uid) else {
                debug!("status for {uid} ignored: no entry");
                continue;
            };

            if entry.epoch == update.epoch && entry.game == game {
                match settled(update.state) {
                    Some(state) if goes_back(entry.state, state) => {
                        debug!("{state:?} for {uid} in {:?} ignored", entry.state);
                    }
                    Some(state) => {
                        entry.state = state;
                        entry.pending = None;
                    }
                    None => {
                        self.players.remove(&uid);
                    }
                }

                continue;
            }

            // A relogin replaced this epoch; a rollback must restore what it is now.
            let replaced = entry.pending.as_mut().and_then(|pending| {
                let previous = pending.previous.as_ref();
                let matches = previous.is_some_and(|previous| {
                    previous.epoch == update.epoch && previous.game == game
                });
                matches.then_some(&mut pending.previous)
            });
            let Some(previous) = replaced else {
                debug!("stale status for {uid} from game {} ignored", game.get());
                continue;
            };

            match (settled(update.state), previous.as_mut()) {
                (Some(state), Some(previous)) if goes_back(previous.state, state) => {}
                (Some(state), Some(previous)) => previous.state = state,
                _ => *previous = None,
            }
        }
    }

    pub fn locate(&self, uid: Uid) -> Option<&PlayerEntry> {
        self.players.get(&uid)
    }

    /// What `player.locate` answers: a pending relogin shows the entry it would replace.
    pub fn located(&self, uid: Uid) -> Option<&PlayerEntry> {
        self.players.get(&uid).map(shown)
    }

    /// Takes the nickname only from the game holding the player, as any other one's is stale.
    pub fn set_nickname(&mut self, game: ServerId, uid: Uid, nickname: &str) {
        match self.players.get_mut(&uid) {
            Some(entry) if entry.game == game => nickname.clone_into(&mut entry.nickname),
            _ => debug!("nickname of {uid} from game {} ignored", game.get()),
        }
    }

    /// Online players whose nickname starts with `prefix` in any case, lowest uid first.
    ///
    /// A pending relogin counts as the entry it replaces.
    pub fn list_online(&self, prefix: &str, listed: impl Fn(Uid) -> bool) -> Vec<(Uid, &str)> {
        let prefix = prefix.to_lowercase();
        let mut online: Vec<(Uid, &str)> = self
            .players
            .iter()
            .filter(|(uid, _)| listed(**uid))
            .filter(|(_, entry)| shown(entry).state == PlayerState::Online)
            .filter(|(_, entry)| entry.nickname.to_lowercase().starts_with(&prefix))
            .map(|(uid, entry)| (*uid, entry.nickname.as_str()))
            .collect();
        online.sort_unstable_by_key(|(uid, _)| *uid);

        online
    }

    /// Each online player and its game. A pending relogin counts as the entry it replaces.
    pub fn online_games(&self) -> impl Iterator<Item = (Uid, ServerId)> + '_ {
        self.players
            .iter()
            .map(|(uid, entry)| (*uid, shown(entry)))
            .filter(|(_, entry)| entry.state == PlayerState::Online)
            .map(|(uid, entry)| (uid, entry.game))
    }

    pub fn hold(&mut self, uid: Uid, hold: Duration, now: Instant) -> Result<(), HoldRefusal> {
        if self.players.contains_key(&uid) {
            return Err(HoldRefusal::Online);
        }

        let until = now + hold.min(MAX_HOLD);
        let held = self.holds.get(&uid).map_or(until, |held| until.max(*held));
        self.holds.insert(uid, held);

        Ok(())
    }

    /// Rolls back pending logins past their deadline and drops passed holds.
    pub(crate) fn expire_logins(&mut self, now: Instant) {
        let due: Vec<Uid> = self
            .players
            .iter()
            .filter(|(_, entry)| {
                entry
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.deadline <= now)
            })
            .map(|(uid, _)| *uid)
            .collect();
        for uid in due {
            self.roll_back(uid);
        }
        self.holds.retain(|_, until| *until > now);
    }

    /// Restores the entry a pending login replaced, or removes the uid.
    fn roll_back(&mut self, uid: Uid) {
        let previous = self
            .players
            .remove(&uid)
            .and_then(|entry| entry.pending?.previous);
        if let Some(previous) = previous {
            self.players.insert(uid, *previous);
        }
    }

    /// The entry for `uid`, unless its game is no longer registered.
    fn live_entry(&self, uid: Uid) -> Option<&PlayerEntry> {
        let entry = self.players.get(&uid)?;
        self.servers.is_game(entry.game).then_some(entry)
    }

    fn login_target(
        &self,
        uid: Uid,
        intent: LoginIntent,
        remote: Option<Remote>,
    ) -> Result<ServerId, LoginRefusal> {
        let live = |game: Option<ServerId>| game.filter(|game| self.servers.is_game(*game));
        let target = match (intent, remote) {
            (LoginIntent::Fresh, _) => {
                return match self.players.get(&uid) {
                    Some(entry) => Ok(entry.game),
                    None => choose(&self.servers).ok_or(LoginRefusal::NoGameServer),
                };
            }
            (LoginIntent::TransferToPlayer(_), Some(Remote::Player(game))) => {
                live(game).ok_or(LoginRefusal::TargetOffline)?
            }
            (LoginIntent::TransferToPlayer(host), _) => {
                let host = self.live_entry(host);
                let host = host.filter(|entry| entry.state == PlayerState::Online);
                host.ok_or(LoginRefusal::TargetOffline)?.game
            }
            (LoginIntent::TransferToHome(_), Some(Remote::Home { hosted, online })) => {
                let chosen = || choose(&self.servers).ok_or(LoginRefusal::NoGameServer);
                live(hosted).or(live(online)).map_or_else(chosen, Ok)?
            }
            (LoginIntent::TransferToHome(owner), _) => self.home_target(owner)?,
        };

        if let Some(held) = self.players.get(&uid).and_then(unsaved_game)
            && held != target
        {
            return Err(LoginRefusal::StillOnlineElsewhere(held));
        }

        Ok(target)
    }

    /// The hosting game, else the owner's game while online, else the chooser's pick.
    fn home_target(&self, owner: Uid) -> Result<ServerId, LoginRefusal> {
        let hosted = self.homes.get(&owner).map(|home| home.game);
        if let Some(game) = hosted.filter(|game| self.servers.is_game(*game)) {
            return Ok(game);
        }

        let online = self
            .live_entry(owner)
            .filter(|entry| entry.state == PlayerState::Online);
        if let Some(entry) = online {
            return Ok(entry.game);
        }

        choose(&self.servers).ok_or(LoginRefusal::NoGameServer)
    }
}

/// `None` for `Offline`, which removes the entry.
fn settled(state: ReportedState) -> Option<PlayerState> {
    match state {
        ReportedState::Online => Some(PlayerState::Online),
        ReportedState::SaveWait => Some(PlayerState::SaveWait),
        ReportedState::Offline => None,
    }
}

/// Within one epoch a login only moves forward: pending, online, save-wait.
fn goes_back(from: PlayerState, to: PlayerState) -> bool {
    from == PlayerState::SaveWait && to == PlayerState::Online
}

/// The entry a pending relogin replaces, else the entry itself.
fn shown(entry: &PlayerEntry) -> &PlayerEntry {
    let previous = entry
        .pending
        .as_ref()
        .and_then(|pending| pending.previous.as_deref());
    previous.unwrap_or(entry)
}

/// The game holding the player's unsaved data, seen through a pending relogin.
fn unsaved_game(entry: &PlayerEntry) -> Option<ServerId> {
    match entry.state {
        PlayerState::Online | PlayerState::SaveWait => Some(entry.game),
        PlayerState::Pending => entry.pending.as_ref()?.previous.as_ref().map(|p| p.game),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{Identity, Load, ServerState, ServiceKind};

    use super::*;
    use crate::store::testing::*;

    const SESSION: u32 = 3;

    fn begin(
        store: &mut NodeStore,
        uid: u32,
        intent: LoginIntent,
        now: Instant,
    ) -> Result<LoginGrant, LoginRefusal> {
        store.login_begin(GATE, SESSION, Uid(uid), intent, now)
    }

    fn status(
        store: &mut NodeStore,
        game: ServerId,
        uid: u32,
        state: ReportedState,
        epoch: LoginEpoch,
    ) {
        let update = StatusUpdate { uid: Uid(uid), state, epoch };
        store.player_status(game, &[update]);
    }

    fn state(store: &NodeStore, uid: u32) -> Option<(PlayerState, ServerId)> {
        store
            .locate(Uid(uid))
            .map(|entry| (entry.state, entry.game))
    }

    fn drain(store: &mut NodeStore, game: &Identity) {
        let now = Instant::now();
        store.heartbeat(&sender(game), Load::default(), ServerState::Draining, now);
    }

    #[test]
    fn fresh_login_without_an_entry_goes_to_the_chosen_game() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);

        let grant = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        assert_eq!(grant.game, sid(1));
        let entry = store.locate(Uid(7)).unwrap();
        assert_eq!(
            (entry.state, entry.epoch, entry.gate),
            (PlayerState::Pending, grant.epoch, Some((GATE, SESSION)))
        );
        assert_eq!(entry.pending.as_ref().unwrap().deadline, now + PENDING_TTL);
    }

    #[test]
    fn fresh_login_without_a_game_server_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);

        let refused = begin(&mut store, 7, LoginIntent::Fresh, now);

        assert_eq!(refused, Err(LoginRefusal::NoGameServer));
    }

    #[test]
    fn fresh_login_while_online_goes_back_to_the_same_game() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        add_game(&mut store, 2, now);
        drain(&mut store, &first);

        let grant = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        assert_eq!(grant.game, sid(1));
        let previous = store
            .locate(Uid(7))
            .unwrap()
            .pending
            .clone()
            .unwrap()
            .previous;
        assert_eq!(previous.unwrap().state, PlayerState::Online);
    }

    #[test]
    fn fresh_login_while_in_save_wait_goes_back_to_the_same_game() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        add_game(&mut store, 2, now);
        drain(&mut store, &first);

        let grant = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        assert_eq!(grant.game, sid(1));
    }

    #[test]
    fn two_racing_logins_go_to_one_game_and_only_the_newer_commits() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        let older = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();
        add_game(&mut store, 2, now);
        drain(&mut store, &first);

        let newer = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();
        let stale = store.login_commit(older.game, Uid(7), older.epoch);
        let fresh = store.login_commit(newer.game, Uid(7), newer.epoch);

        assert_eq!((older.game, newer.game), (sid(1), sid(1)));
        assert!(newer.epoch > older.epoch);
        let current = newer.epoch;
        assert_eq!(stale, Err(CommitRefusal::Superseded { current }));
        assert_eq!(fresh, Ok(()));
        assert_eq!(state(&store, 7), Some((PlayerState::Online, sid(1))));
    }

    #[test]
    fn abort_of_the_newer_racing_login_restores_the_entry_before_both() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();
        let newer = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        store.login_abort(Uid(7), newer.epoch, None);

        assert_eq!(state(&store, 7), Some((PlayerState::Online, sid(1))));
    }

    #[test]
    fn commit_with_a_stale_epoch_is_superseded() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        let stale = LoginEpoch::new(epoch.get() - 1).unwrap();

        let refused = store.login_commit(game, Uid(7), stale);

        assert_eq!(refused, Err(CommitRefusal::Superseded { current: epoch }));
    }

    #[test]
    fn commit_from_another_game_is_superseded() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let grant = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        let refused = store.login_commit(sid(2), Uid(7), grant.epoch);

        let current = grant.epoch;
        assert_eq!(refused, Err(CommitRefusal::Superseded { current }));
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(1))));
    }

    #[test]
    fn commit_without_a_pending_login_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);

        let epoch = LoginEpoch::new(1).unwrap();
        let refused = store.login_commit(sid(1), Uid(7), epoch);

        assert_eq!(refused, Err(CommitRefusal::NotPending));
    }

    #[test]
    fn repeated_commit_of_the_same_epoch_succeeds() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);

        assert_eq!(store.login_commit(game, Uid(7), epoch), Ok(()));
        assert_eq!(state(&store, 7), Some((PlayerState::Online, sid(1))));
    }

    #[test]
    fn a_pending_relogin_is_located_on_the_entry_it_replaces() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();
        let fresh = begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();

        let relogin = store.located(Uid(7)).unwrap();
        let first = store.located(Uid(8)).unwrap();

        assert_eq!(
            (relogin.state, relogin.game, relogin.epoch, relogin.gate),
            (PlayerState::Online, game, epoch, Some((GATE, 7)))
        );
        assert_eq!(
            (first.state, first.epoch),
            (PlayerState::Pending, fresh.epoch)
        );
    }

    #[test]
    fn pending_login_past_its_deadline_restores_the_previous_entry() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (_, epoch) = log_in(&mut store, 7, now);
        begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();
        let later = now + Duration::from_secs(1);
        begin(&mut store, 7, LoginIntent::Fresh, later).unwrap();

        store.expire_logins(now + PENDING_TTL);
        assert_eq!(state(&store, 8), None);
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(1))));
        store.expire_logins(later + PENDING_TTL);

        let restored = store.locate(Uid(7)).unwrap();
        assert_eq!(
            (restored.state, restored.epoch),
            (PlayerState::Online, epoch)
        );
        assert!(restored.pending.is_none());
    }

    #[test]
    fn abort_restores_the_previous_entry() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (_, epoch) = log_in(&mut store, 7, now);
        let relogin = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();
        let fresh = begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();

        store.login_abort(Uid(7), epoch, None);
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(1))));
        store.login_abort(Uid(7), relogin.epoch, None);
        store.login_abort(Uid(8), fresh.epoch, None);

        let restored = store.locate(Uid(7)).unwrap();
        assert_eq!(
            (restored.state, restored.epoch),
            (PlayerState::Online, epoch)
        );
        assert_eq!(state(&store, 8), None);
    }

    #[test]
    fn status_with_a_stale_epoch_is_ignored() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        let stale = LoginEpoch::new(epoch.get() - 1).unwrap();

        status(&mut store, game, 7, ReportedState::Offline, stale);
        status(&mut store, sid(2), 7, ReportedState::Offline, epoch);

        assert_eq!(state(&store, 7), Some((PlayerState::Online, sid(1))));
    }

    #[test]
    fn offline_for_the_replaced_epoch_survives_an_aborted_relogin() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        let relogin = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        status(&mut store, game, 7, ReportedState::Offline, epoch);
        store.login_abort(Uid(7), relogin.epoch, None);

        assert_eq!(state(&store, 7), None);
        assert_eq!(store.hold(Uid(7), Duration::from_secs(5), now), Ok(()));
    }

    #[test]
    fn save_wait_for_the_replaced_epoch_is_restored_when_the_relogin_expires() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(1))));
        store.expire_logins(now + PENDING_TTL);

        let restored = store.locate(Uid(7)).unwrap();
        assert_eq!(
            (restored.state, restored.epoch),
            (PlayerState::SaveWait, epoch)
        );
    }

    /// A resent status can trail a newer one; a save-wait never goes back online in one epoch.
    #[test]
    fn an_online_status_never_takes_a_save_wait_back() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        let (_, other) = log_in(&mut store, 8, now);
        status(&mut store, game, 8, ReportedState::SaveWait, other);
        begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();

        status(&mut store, game, 7, ReportedState::Online, epoch);
        status(&mut store, game, 8, ReportedState::Online, other);
        store.expire_logins(now + PENDING_TTL);

        assert_eq!(state(&store, 7), Some((PlayerState::SaveWait, sid(1))));
        assert_eq!(state(&store, 8), Some((PlayerState::SaveWait, sid(1))));
    }

    /// The game aborts when its commit came back unsaved, though the commit may have landed.
    #[test]
    fn an_abort_from_the_holding_game_drops_a_login_it_committed() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        let (_, other) = log_in(&mut store, 8, now);

        store.login_abort(Uid(7), epoch, Some(game));
        store.login_abort(Uid(8), other, None);
        store.login_abort(Uid(8), other, Some(sid(2)));

        assert_eq!(state(&store, 7), None);
        assert_eq!(state(&store, 8), Some((PlayerState::Online, sid(1))));
    }

    #[test]
    fn offline_status_removes_the_entry() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);

        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        assert_eq!(state(&store, 7), Some((PlayerState::SaveWait, sid(1))));
        status(&mut store, game, 7, ReportedState::Offline, epoch);

        assert_eq!(state(&store, 7), None);
    }

    #[test]
    fn entry_on_a_dead_game_is_dropped_at_login() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        add_game(&mut store, 2, now);
        store.servers.remove(ServiceKind::Game, first.id);

        let grant = begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        assert_eq!(grant.game, sid(2));
        assert!(
            store
                .locate(Uid(7))
                .unwrap()
                .pending
                .clone()
                .unwrap()
                .previous
                .is_none()
        );
    }

    #[test]
    fn transfer_to_an_offline_host_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let pending = begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();

        let nobody = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(9)), now);
        let not_yet = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(8)), now);

        assert_eq!(nobody, Err(LoginRefusal::TargetOffline));
        assert_eq!(not_yet, Err(LoginRefusal::TargetOffline));
        assert_eq!(pending.game, sid(1));
    }

    #[test]
    fn transfer_while_still_online_on_another_game_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        add_game(&mut store, 2, now);
        drain(&mut store, &first);
        let (host_game, _) = log_in(&mut store, 8, now);
        let epoch = store.locate(Uid(7)).unwrap().epoch;

        let online = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(8)), now);
        status(&mut store, sid(1), 7, ReportedState::SaveWait, epoch);
        let save_wait = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(8)), now);

        assert_eq!(host_game, sid(2));
        let elsewhere = Err(LoginRefusal::StillOnlineElsewhere(sid(1)));
        assert_eq!((online, save_wait), (elsewhere, elsewhere));
    }

    #[test]
    fn transfer_during_a_relogin_over_unsaved_data_elsewhere_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        add_game(&mut store, 2, now);
        drain(&mut store, &first);
        log_in(&mut store, 8, now);
        begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        let refused = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(8)), now);

        assert_eq!(refused, Err(LoginRefusal::StillOnlineElsewhere(sid(1))));
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(1))));
    }

    #[test]
    fn transfer_after_the_guest_went_offline_goes_to_the_hosts_game() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        let (guest_game, epoch) = log_in(&mut store, 7, now);
        add_game(&mut store, 2, now);
        drain(&mut store, &first);
        log_in(&mut store, 8, now);
        status(&mut store, guest_game, 7, ReportedState::Offline, epoch);

        let grant = begin(&mut store, 7, LoginIntent::TransferToPlayer(Uid(8)), now).unwrap();

        assert_eq!(grant.game, sid(2));
        assert_eq!(state(&store, 7), Some((PlayerState::Pending, sid(2))));
    }

    #[test]
    fn home_transfer_goes_to_the_hosting_game_then_the_owners_then_the_chooser() {
        let now = Instant::now();
        let mut store = serving(now);
        let (first, second) = (add_game(&mut store, 1, now), add_game(&mut store, 2, now));
        let third = add_game(&mut store, 3, now);
        drain(&mut store, &second);
        drain(&mut store, &third);
        log_in(&mut store, 8, now);
        drain(&mut store, &first);
        store.heartbeat(&sender(&third), Load::default(), ServerState::Live, now);
        store.home_claim(sid(2), Uid(8));
        let to_home = LoginIntent::TransferToHome(Uid(8));

        let hosted = begin(&mut store, 7, to_home, now).unwrap();
        store.home_release(sid(2), Uid(8), store.homes[&Uid(8)].epoch);
        let owner = begin(&mut store, 6, to_home, now).unwrap();
        let epoch = store.locate(Uid(8)).unwrap().epoch;
        status(&mut store, sid(1), 8, ReportedState::Offline, epoch);
        let chosen = begin(&mut store, 5, to_home, now).unwrap();

        assert_eq!(
            (hosted.game, owner.game, chosen.game),
            (sid(2), sid(1), sid(3))
        );
    }

    #[test]
    fn a_transfer_to_another_partition_goes_to_the_live_game_its_owner_named() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        add_game(&mut store, 2, now);
        let mut begin_with = |uid, intent, remote| {
            let begun = store.login_begin_with(GATE, SESSION, Uid(uid), intent, Some(remote), now);
            begun.map(|grant| grant.game)
        };
        let (to_player, to_home) = (
            LoginIntent::TransferToPlayer(Uid(1)),
            LoginIntent::TransferToHome(Uid(1)),
        );
        let home = |hosted: Option<u32>, online: Option<u32>| Remote::Home {
            hosted: hosted.map(sid),
            online: online.map(sid),
        };

        let seen = [
            begin_with(7, to_player, Remote::Player(Some(sid(2)))),
            begin_with(8, to_player, Remote::Player(Some(sid(9)))),
            begin_with(9, to_player, Remote::Player(None)),
            begin_with(10, to_home, home(Some(9), Some(2))),
            begin_with(11, to_home, home(None, None)),
        ];

        let refused = Err(LoginRefusal::TargetOffline);
        assert_eq!(seen, [Ok(sid(2)), refused, refused, Ok(sid(2)), Ok(sid(1))]);
    }

    #[test]
    fn a_held_uid_refuses_logins_until_the_hold_expires() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        store.hold(Uid(7), Duration::from_secs(5), now).unwrap();

        let held = begin(
            &mut store,
            7,
            LoginIntent::Fresh,
            now + Duration::from_secs(4),
        );
        store.expire_logins(now + Duration::from_secs(5));
        let served = begin(
            &mut store,
            7,
            LoginIntent::Fresh,
            now + Duration::from_secs(5),
        );

        assert_eq!(held, Err(LoginRefusal::Held));
        assert_eq!(served.unwrap().game, sid(1));
        assert!(store.holds.is_empty());
    }

    #[test]
    fn a_second_hold_extends_the_first() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        store.hold(Uid(7), Duration::from_secs(5), now).unwrap();
        let later = now + Duration::from_secs(3);
        store.hold(Uid(7), Duration::from_secs(5), later).unwrap();

        let held = begin(
            &mut store,
            7,
            LoginIntent::Fresh,
            now + Duration::from_secs(6),
        );

        assert_eq!(held, Err(LoginRefusal::Held));
    }

    #[test]
    fn holding_an_online_uid_is_refused() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let (game, epoch) = log_in(&mut store, 7, now);
        begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();
        let online = store.hold(Uid(7), Duration::from_secs(5), now);
        let pending = store.hold(Uid(8), Duration::from_secs(5), now);
        status(&mut store, game, 7, ReportedState::SaveWait, epoch);
        let save_wait = store.hold(Uid(7), Duration::from_secs(5), now);

        let refused = Err(HoldRefusal::Online);
        assert_eq!((online, pending, save_wait), (refused, refused, refused));
        assert!(store.holds.is_empty());
    }

    #[test]
    fn a_hold_is_capped_at_sixty_seconds() {
        let now = Instant::now();
        let mut store = serving(now);

        store.hold(Uid(7), Duration::from_secs(600), now).unwrap();

        assert_eq!(store.holds[&Uid(7)], now + MAX_HOLD);
    }

    fn named(store: &mut NodeStore, uid: u32, nickname: &str, now: Instant) {
        let (game, _) = log_in(store, uid, now);
        store.set_nickname(game, Uid(uid), nickname);
    }

    fn listed(store: &NodeStore, prefix: &str) -> Vec<(u32, String)> {
        let online = store.list_online(prefix, |_| true).into_iter();
        online
            .map(|(uid, nickname)| (uid.0, nickname.to_owned()))
            .collect()
    }

    #[test]
    fn online_players_are_listed_by_a_nickname_prefix_in_any_case() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        named(&mut store, 9, "Lumine", now);
        named(&mut store, 7, "lucy", now);
        named(&mut store, 8, "Aether", now);

        let matched = listed(&store, "LU");

        assert_eq!(matched, [(7, "lucy".into()), (9, "Lumine".into())]);
    }

    #[test]
    fn an_empty_prefix_lists_every_online_player_named_or_not() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        named(&mut store, 9, "Aether", now);
        log_in(&mut store, 7, now);

        let matched = listed(&store, "");

        assert_eq!(matched, [(7, String::new()), (9, "Aether".into())]);
    }

    #[test]
    fn pending_and_save_wait_players_are_not_listed_online() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        begin(&mut store, 8, LoginIntent::Fresh, now).unwrap();
        let (game, epoch) = log_in(&mut store, 7, now);
        status(&mut store, game, 7, ReportedState::SaveWait, epoch);

        assert!(listed(&store, "").is_empty());
    }

    #[test]
    fn a_pending_relogin_is_listed_with_the_nickname_it_had() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        named(&mut store, 7, "Lumine", now);

        begin(&mut store, 7, LoginIntent::Fresh, now).unwrap();

        assert_eq!(listed(&store, "lum"), [(7, "Lumine".into())]);
    }

    #[test]
    fn a_committed_relogin_keeps_the_nickname() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        named(&mut store, 7, "Lumine", now);

        log_in(&mut store, 7, now);

        assert_eq!(listed(&store, ""), [(7, "Lumine".into())]);
    }

    #[test]
    fn a_nickname_from_a_game_not_holding_the_player_is_ignored() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        named(&mut store, 7, "Lumine", now);

        store.set_nickname(sid(2), Uid(7), "Aether");
        store.set_nickname(sid(1), Uid(9), "Paimon");

        assert_eq!(listed(&store, ""), [(7, "Lumine".into())]);
    }
}
