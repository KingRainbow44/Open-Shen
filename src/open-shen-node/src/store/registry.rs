use std::cmp::Ordering as CmpOrdering;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_transport::proto::{CommandInfo, Endpoint};
use open_shen_transport::{
    Identity, Incarnation, Load, Sender, ServerId, ServerState, ServiceKind,
};
use tokio::time::Instant;
use tracing::warn;

use crate::store::tracked::mark;
use crate::store::{DownReason, GameEntries, NodeStore, StoreChange};

pub struct ServerRecord {
    pub identity: Identity,
    pub endpoints: Vec<Endpoint>,
    /// Game servers only. Empty for every other kind.
    pub commands: Vec<CommandInfo>,
    pub load: Load,
    /// Logins chosen here since its last heartbeat.
    pub optimistic: u32,
    pub state: ServerState,
    pub last_seen: Instant,
    /// Node's own stalls since `last_seen`, left out of the silence.
    pub forgiven: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeartbeatOutcome {
    Known,
    Unknown,
    Superseded,
}

/// A `Custom` route matches custom names only: a game runs a received one by name alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandMatch {
    NameOrAlias,
    NameOnly,
}

/// Whether `commands` lists stock rows, which otherwise only route `run` lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandListing {
    Custom,
    WithStock,
}

#[derive(Debug, PartialEq)]
pub struct RegisteredCommand<'a> {
    pub info: &'a CommandInfo,
    /// Lowest id first.
    pub servers: Vec<ServerId>,
    /// Did another of `servers` send this name with another row or tree?
    pub differs: bool,
}

type ServerKey = (ServiceKind, ServerId);

#[derive(Default)]
pub struct ServerRegistry {
    records: HashMap<ServerKey, ServerRecord>,
    /// Records to persist; load and liveness changes are left out.
    changed: HashMap<ServerKey, u64>,
}

impl ServerRegistry {
    pub(crate) fn restored(records: impl IntoIterator<Item = ServerRecord>) -> Self {
        let records = records
            .into_iter()
            .map(|record| ((record.identity.kind, record.identity.id), record))
            .collect();

        Self { records, changed: HashMap::new() }
    }

    pub(crate) fn take_changed(&mut self) -> HashMap<ServerKey, u64> {
        std::mem::take(&mut self.changed)
    }

    pub(crate) fn get(&self, kind: ServiceKind, id: ServerId) -> Option<&ServerRecord> {
        self.records.get(&(kind, id))
    }

    pub(crate) fn remove(&mut self, kind: ServiceKind, id: ServerId) -> Option<ServerRecord> {
        let removed = self.records.remove(&(kind, id))?;
        mark(&mut self.changed, (kind, id));

        Some(removed)
    }

    pub(crate) fn is_game(&self, id: ServerId) -> bool {
        self.records.contains_key(&(ServiceKind::Game, id))
    }

    pub(crate) fn games(&self) -> impl Iterator<Item = &ServerRecord> {
        self.records
            .values()
            .filter(|record| record.identity.kind == ServiceKind::Game)
    }

    pub(crate) fn add_optimistic(&mut self, game: ServerId, logins: u32) {
        if let Some(record) = self.records.get_mut(&(ServiceKind::Game, game)) {
            record.optimistic = record.optimistic.saturating_add(logins);
        }
    }

    /// Only a registered regional incarnation has a ping subject to probe.
    pub(crate) fn probe_wanted(
        &self,
        kind: ServiceKind,
        id: ServerId,
        incarnation: Incarnation,
    ) -> bool {
        !kind.is_global()
            && self
                .get(kind, id)
                .is_some_and(|record| record.identity.incarnation == incarnation)
    }

    /// Ids of every server whose last heartbeat is older than `ttl`.
    fn silent(&self, now: Instant, ttl: Duration) -> Vec<(ServiceKind, ServerId)> {
        let mut silent: Vec<_> = self
            .records
            .iter()
            .filter(|(_, record)| {
                let silence = now.saturating_duration_since(record.last_seen);
                silence.saturating_sub(record.forgiven) > ttl
            })
            .map(|(key, _)| *key)
            .collect();
        silent.sort_by_key(|(kind, id)| (*kind as u8, *id));

        silent
    }

    fn sorted_games(&self) -> Vec<&ServerRecord> {
        let mut games: Vec<_> = self.games().collect();
        games.sort_by_key(|record| record.identity.id);

        games
    }
}

/// The commands a server announced, dropped for every kind but a game.
fn game_commands(identity: &Identity, commands: Vec<CommandInfo>) -> Vec<CommandInfo> {
    match identity.kind {
        ServiceKind::Game => commands,
        kind => {
            if !commands.is_empty() {
                warn!(
                    "{} {} sent commands; only games have them",
                    kind.label(),
                    identity.id.get()
                );
            }
            Vec::new()
        }
    }
}

impl NodeStore {
    pub fn register(
        &mut self,
        identity: Identity,
        endpoints: Vec<Endpoint>,
        commands: Vec<CommandInfo>,
        now: Instant,
    ) -> Vec<StoreChange> {
        let commands = game_commands(&identity, commands);

        let key = (identity.kind, identity.id);
        let mut changes = Vec::new();
        if let Some(record) = self.servers.records.get_mut(&key) {
            match identity.incarnation.cmp(&record.identity.incarnation) {
                // An older process; its first heartbeat gets `Superseded`.
                CmpOrdering::Less => return changes,
                CmpOrdering::Equal => {
                    record.endpoints = endpoints;
                    record.commands = commands;
                    record.last_seen = now;
                    record.forgiven = Duration::ZERO;
                    mark(&mut self.servers.changed, key);
                    return changes;
                }
                CmpOrdering::Greater => {}
            }

            warn!(
                "{} {} re-registered: incarnation {} replaced by {}",
                identity.kind.label(),
                identity.id.get(),
                record.identity.incarnation.get(),
                identity.incarnation.get()
            );
            changes.extend(self.take_down(key, DownReason::Restarted));
        }

        let record = ServerRecord {
            identity: identity.clone(),
            endpoints,
            commands,
            load: Load::default(),
            optimistic: 0,
            state: ServerState::Live,
            last_seen: now,
            forgiven: Duration::ZERO,
        };

        self.servers.records.insert(key, record);
        mark(&mut self.servers.changed, key);
        changes.push(StoreChange::ServerUp(identity));

        changes
    }

    pub fn heartbeat(
        &mut self,
        sender: &Sender,
        load: Load,
        state: ServerState,
        now: Instant,
    ) -> HeartbeatOutcome {
        let Some(record) = self.servers.records.get_mut(&(sender.kind, sender.id)) else {
            return HeartbeatOutcome::Unknown;
        };

        match sender.incarnation.cmp(&record.identity.incarnation) {
            CmpOrdering::Less => return HeartbeatOutcome::Superseded,
            // The newer process re-registers; its load here would hide the restart.
            CmpOrdering::Greater => return HeartbeatOutcome::Unknown,
            CmpOrdering::Equal => {}
        }

        if record.state != state {
            mark(&mut self.servers.changed, (sender.kind, sender.id));
        }
        record.load = load;
        record.state = state;
        record.optimistic = 0;
        record.last_seen = now;
        record.forgiven = Duration::ZERO;

        HeartbeatOutcome::Known
    }

    /// Adds a record read from the store over an older incarnation this copy holds.
    ///
    /// Only the entries in `before`, read as the read began, go with the old one.
    pub(crate) fn learn(&mut self, record: ServerRecord, before: &GameEntries) {
        let key = (record.identity.kind, record.identity.id);
        let held = self.servers.get(key.0, key.1);
        match held.map(|held| held.identity.incarnation) {
            Some(incarnation) if incarnation >= record.identity.incarnation => return,
            Some(_) => {
                self.servers.remove(key.0, key.1);
                self.purge_game_entries(key.1, Some(before));
            }
            None => {}
        }
        self.servers.records.insert(key, record);
    }

    pub fn unregister(&mut self, sender: &Sender) -> Vec<StoreChange> {
        let key = (sender.kind, sender.id);
        match self.servers.get(sender.kind, sender.id) {
            Some(record) if record.identity.incarnation == sender.incarnation => self
                .take_down(key, DownReason::Unregistered)
                .into_iter()
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Global servers are never probed, so a probe failure naming one changes nothing.
    pub fn mark_down(
        &mut self,
        id: ServerId,
        kind: ServiceKind,
        incarnation: Incarnation,
        reason: DownReason,
    ) -> Vec<StoreChange> {
        if !self.servers.probe_wanted(kind, id, incarnation) {
            return Vec::new();
        }
        self.take_down((kind, id), reason).into_iter().collect()
    }

    /// A down another node's registry decided, applied unless that incarnation is gone already.
    pub(crate) fn apply_down(&mut self, identity: &Identity, reason: DownReason) {
        let current = self.servers.get(identity.kind, identity.id);
        if current.is_some_and(|record| record.identity.incarnation == identity.incarnation) {
            self.take_down((identity.kind, identity.id), reason);
        }
    }

    /// Marks every record, and every stored one gone, to be written.
    ///
    /// A stored incarnation this copy holds no newer one of is taken as stored.
    /// Returns the ups and downs `stored` lacks, what changed while no node kept the registry.
    pub(crate) fn take_registry(&mut self, stored: Vec<ServerRecord>) -> Vec<StoreChange> {
        let mut changes = Vec::new();
        let mut kept = Vec::new();
        for record in stored {
            let identity = record.identity.clone();
            let key = (identity.kind, identity.id);
            kept.push(identity.clone());
            let held = self.servers.get(key.0, key.1);
            match held.map(|held| held.identity.incarnation) {
                Some(held) if held == identity.incarnation => {}
                Some(held) if held > identity.incarnation => {
                    changes.push(StoreChange::ServerDown {
                        identity,
                        reason: DownReason::Unregistered,
                        players_purged: 0,
                        homes_purged: 0,
                    });
                }
                // A restart this copy missed: the old process's entries go with it.
                Some(_) => {
                    self.take_down(key, DownReason::Restarted);
                    self.servers.records.insert(key, record);
                }
                // A registration this copy missed.
                None => {
                    self.servers.records.insert(key, record);
                }
            }
        }

        let keys: Vec<ServerKey> = self.servers.records.keys().copied().collect();
        for key in keys {
            mark(&mut self.servers.changed, key);
            let identity = &self.servers.records[&key].identity;
            if !kept.contains(identity) {
                changes.push(StoreChange::ServerUp(identity.clone()));
            }
        }

        changes
    }

    /// Lowest kind, then lowest id first.
    pub fn list(&self, kind: Option<ServiceKind>) -> Vec<&ServerRecord> {
        let mut records: Vec<_> = self
            .servers
            .records
            .values()
            .filter(|record| kind.is_none_or(|kind| record.identity.kind == kind))
            .collect();
        records.sort_by_key(|record| (record.identity.kind as u8, record.identity.id));

        records
    }

    /// The region's merged command table, one row per name, each as its lowest game sent it.
    pub fn commands(&self, listing: CommandListing) -> Vec<RegisteredCommand<'_>> {
        let listed = |info: &&CommandInfo| listing == CommandListing::WithStock || !info.stock;
        let mut rows: Vec<RegisteredCommand<'_>> = Vec::new();
        let mut by_name: HashMap<&str, usize> = HashMap::new();
        for game in self.servers.sorted_games() {
            let id = game.identity.id;
            for info in game.commands.iter().filter(listed) {
                let Some(&index) = by_name.get(info.name.as_str()) else {
                    by_name.insert(&info.name, rows.len());
                    rows.push(RegisteredCommand { info, servers: vec![id], differs: false });
                    continue;
                };

                let row = &mut rows[index];
                if row.servers.last() == Some(&id) {
                    continue;
                }

                if differs(row.info, info) {
                    warn_conflict(&info.name, row.servers[0], id);
                    row.differs = true;
                }

                row.servers.push(id);
            }
        }

        rows.sort_by(|a, b| a.info.name.cmp(&b.info.name));

        rows
    }

    /// Lists the live game servers that registered `name`, lowest id first.
    ///
    /// A stock row is skipped under `NameOnly`.
    pub fn command_servers(&self, name: &str, matching: CommandMatch) -> Vec<ServerId> {
        let registered = |info: &CommandInfo| {
            let alias = || info.aliases.iter().any(|alias| alias == name);
            match matching {
                CommandMatch::NameOrAlias => info.name == name || alias(),
                CommandMatch::NameOnly => !info.stock && info.name == name,
            }
        };

        self.servers
            .sorted_games()
            .into_iter()
            .filter(|game| game.commands.iter().any(registered))
            .map(|game| game.identity.id)
            .collect()
    }

    /// Removes the record and, for a game, every player and home on it.
    fn take_down(
        &mut self,
        key: (ServiceKind, ServerId),
        reason: DownReason,
    ) -> Option<StoreChange> {
        let record = self.servers.remove(key.0, key.1)?;
        let (players_purged, homes_purged) = match key.0 {
            ServiceKind::Game => self.purge_game(key.1),
            _ => (0, 0),
        };

        Some(StoreChange::ServerDown {
            identity: record.identity,
            reason,
            players_purged,
            homes_purged,
        })
    }

    /// Forgives node's own stall, so it takes no server down.
    ///
    /// Past twice the TTL forgiven, silence counts again.
    pub(crate) fn forgive_stall(&mut self, stall: Duration, now: Instant) {
        let most = self.config.server_ttl.saturating_mul(2);
        for record in self.servers.records.values_mut() {
            let silence = now.saturating_duration_since(record.last_seen);
            record.forgiven = (record.forgiven + stall).min(silence).min(most);
        }
    }

    /// Servers silent past the ttl, each given a fresh ttl so a copy rechecks it once per ttl.
    pub(crate) fn recheck_silent(&mut self, now: Instant) -> Vec<Identity> {
        let silent = self.servers.silent(now, self.config.server_ttl);
        let mut rechecked = Vec::new();
        for key in silent {
            if let Some(record) = self.servers.records.get_mut(&key) {
                record.last_seen = now;
                record.forgiven = Duration::ZERO;
                rechecked.push(record.identity.clone());
            }
        }

        rechecked
    }

    pub(crate) fn expire_servers(&mut self, now: Instant) -> Vec<StoreChange> {
        let silent = self.servers.silent(now, self.config.server_ttl);
        let down = silent
            .into_iter()
            .filter_map(|key| self.take_down(key, DownReason::HeartbeatMissed));

        down.collect()
    }
}

/// Compares trees by hash, which leaves out summaries a newer build may reword.
fn differs(listed: &CommandInfo, other: &CommandInfo) -> bool {
    if listed.tree_hash == 0 || other.tree_hash == 0 {
        return listed != other;
    }

    listed.tree_hash != other.tree_hash
        || listed.name != other.name
        || listed.aliases != other.aliases
        || listed.usage != other.usage
        || listed.node != other.node
        || listed.target != other.target
        || listed.stock != other.stock
}

fn warn_conflict(name: &str, listed: ServerId, other: ServerId) {
    static CONFLICTS: AtomicU32 = AtomicU32::new(0);
    let count = CONFLICTS.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        let (listed, other) = (listed.get(), other.get());
        let detail = format!("listing {listed}'s ({count} so far)");
        warn!("command `{name}` differs on games {listed} and {other}, {detail}");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_transport::proto::{
        CommandArgType, CommandArgument, CommandLookupArg, CommandTargetRule, CommandTreeNode,
        command_arg_type, command_tree_node,
    };
    use open_shen_types::Uid;

    use super::*;
    use crate::store::chooser::choose;
    use crate::store::testing::*;

    fn endpoint(name: &str, address: &str) -> Endpoint {
        Endpoint {
            name: name.into(),
            address: address.into(),
            ..Endpoint::default()
        }
    }

    fn command(name: &str, aliases: &[&str], usage: &str) -> CommandInfo {
        CommandInfo {
            name: name.into(),
            aliases: aliases.iter().map(|alias| (*alias).into()).collect(),
            usage: usage.into(),
            node: format!("command.{name}"),
            target: CommandTargetRule::PLAYER,
            ..CommandInfo::default()
        }
    }

    fn game_with(store: &mut NodeStore, id: u32, commands: Vec<CommandInfo>) -> Identity {
        let game = identity(ServiceKind::Game, id);
        store.register(game.clone(), Vec::new(), commands, Instant::now());
        game
    }

    fn table(store: &NodeStore, listing: CommandListing) -> Vec<(String, String, Vec<ServerId>)> {
        let rows = store.commands(listing);
        let row = |row: RegisteredCommand<'_>| {
            let info = row.info;
            (info.name.clone(), info.usage.clone(), row.servers)
        };
        rows.into_iter().map(row).collect()
    }

    fn ids(records: &[&ServerRecord]) -> Vec<(ServiceKind, ServerId)> {
        let id = |record: &&ServerRecord| (record.identity.kind, record.identity.id);
        records.iter().map(id).collect()
    }

    #[test]
    fn new_server_registers_and_is_reported_up() {
        let now = Instant::now();
        let mut store = serving(now);
        let gate = identity(ServiceKind::Gate, 1);
        let kcp = vec![endpoint("kcp", "203.0.113.5:22101")];

        let changes = store.register(gate.clone(), kcp.clone(), Vec::new(), now);

        assert_eq!(changes, [StoreChange::ServerUp(gate.clone())]);
        let listed = store.list(Some(ServiceKind::Gate));
        assert_eq!(listed.len(), 1);
        assert_eq!((&listed[0].identity, &listed[0].endpoints), (&gate, &kcp));
        assert_eq!(listed[0].state, ServerState::Live);
    }

    #[test]
    fn servers_from_different_protocol_revisions_register_side_by_side() {
        let now = Instant::now();
        let mut store = serving(now);
        game_with(&mut store, 1, vec![command("give", &[], "give <item>")]);
        game_with(
            &mut store,
            2,
            vec![command("give", &[], "give <item> [count]")],
        );

        assert_eq!(
            ids(&store.list(None)),
            [(ServiceKind::Game, sid(1)), (ServiceKind::Game, sid(2))]
        );
        assert_eq!(
            store.command_servers("give", CommandMatch::NameOrAlias),
            [sid(1), sid(2)]
        );
    }

    #[test]
    fn a_global_server_is_listed_but_never_chosen_or_probed() {
        let now = Instant::now();
        let mut store = serving(now);
        let dispatch = identity(ServiceKind::Dispatch, 1);

        let changes = store.register(dispatch.clone(), Vec::new(), Vec::new(), now);

        assert_eq!(changes, [StoreChange::ServerUp(dispatch.clone())]);
        assert_eq!(ids(&store.list(None)), [(ServiceKind::Dispatch, sid(1))]);
        assert_eq!(choose(&store.servers), None);
        let wanted = store
            .servers
            .probe_wanted(dispatch.kind, dispatch.id, dispatch.incarnation);
        assert!(!wanted);
    }

    #[test]
    fn a_registered_regional_server_is_probed_only_for_its_own_incarnation() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);

        let servers = &store.servers;
        assert!(servers.probe_wanted(ServiceKind::Game, sid(1), game.incarnation));
        let other = restarted(&game).incarnation;
        assert!(!servers.probe_wanted(ServiceKind::Game, sid(1), other));
        assert!(!servers.probe_wanted(ServiceKind::Gate, sid(1), game.incarnation));
    }

    #[test]
    fn repeated_register_with_the_same_incarnation_changes_nothing() {
        let now = Instant::now();
        let mut store = serving(now);
        let gate = identity(ServiceKind::Gate, 1);
        store.register(gate.clone(), Vec::new(), Vec::new(), now);
        let moved = vec![endpoint("kcp", "203.0.113.6:22101")];

        let later = now + Duration::from_secs(10);
        let changes = store.register(gate, moved.clone(), Vec::new(), later);

        assert_eq!(changes, []);
        let record = store.list(None)[0];
        assert_eq!((&record.endpoints, record.last_seen), (&moved, later));
    }

    #[test]
    fn register_with_a_new_incarnation_purges_the_old_ones_players() {
        let now = Instant::now();
        let mut store = serving(now);
        let old = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        store.home_claim(sid(1), Uid(7));
        let new = restarted(&old);

        let changes = store.register(new.clone(), Vec::new(), Vec::new(), now);

        let down = StoreChange::ServerDown {
            identity: old,
            reason: DownReason::Restarted,
            players_purged: 1,
            homes_purged: 1,
        };
        assert_eq!(changes, [down, StoreChange::ServerUp(new)]);
        assert!(store.locate(Uid(7)).is_none());
        assert_eq!(store.home_locate(Uid(7)), None);
    }

    #[test]
    fn register_with_a_lower_incarnation_keeps_the_registered_one() {
        let now = Instant::now();
        let mut store = serving(now);
        let older = identity(ServiceKind::Game, 1);
        let newer = restarted(&older);
        store.register(newer.clone(), Vec::new(), Vec::new(), now);
        log_in(&mut store, 7, now);

        let changes = store.register(older.clone(), Vec::new(), Vec::new(), now);
        let stale = store.heartbeat(&sender(&older), Load::default(), ServerState::Live, now);

        assert_eq!(changes, []);
        assert_eq!(store.list(None)[0].identity, newer);
        assert_eq!(store.locate(Uid(7)).unwrap().game, sid(1));
        assert_eq!(stale, HeartbeatOutcome::Superseded);
    }

    fn record_of(identity: &Identity, now: Instant) -> ServerRecord {
        ServerRecord {
            identity: identity.clone(),
            endpoints: Vec::new(),
            commands: Vec::new(),
            load: Load::default(),
            optimistic: 0,
            state: ServerState::Live,
            last_seen: now,
            forgiven: Duration::ZERO,
        }
    }

    /// A copy that missed a restart's registration learns the new record from the store.
    #[test]
    fn a_learned_newer_incarnation_replaces_the_held_one_and_purges_its_players() {
        let now = Instant::now();
        let mut store = serving(now);
        let old = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        let new = restarted(&old);
        let before = store.game_entries(sid(1));

        store.learn(record_of(&new, now), &before);
        store.learn(record_of(&old, now), &before);

        assert_eq!(store.list(None)[0].identity, new);
        assert!(store.locate(Uid(7)).is_none());
    }

    /// Game 1's new process commits uid 8 on this copy while its record is being read.
    #[test]
    fn a_learned_restart_leaves_the_logins_committed_since_its_read_began() {
        let now = Instant::now();
        let mut store = serving(now);
        let old = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        let before = store.game_entries(sid(1));
        log_in(&mut store, 8, now);

        store.learn(record_of(&restarted(&old), now), &before);

        assert!(store.locate(Uid(7)).is_none());
        assert_eq!(store.locate(Uid(8)).map(|entry| entry.game), Some(sid(1)));
    }

    /// The last owner stored a restart and a registration this copy missed.
    #[test]
    fn a_takeover_keeps_each_stored_incarnation_unless_the_copy_holds_a_newer_one() {
        let now = Instant::now();
        let mut store = serving(now);
        let missed_restart = add_game(&mut store, 1, now);
        let stale = add_game(&mut store, 3, now);
        let newer = restarted(&stale);
        store.register(newer.clone(), Vec::new(), Vec::new(), now);
        let unknown = identity(ServiceKind::Game, 2);
        let restart = restarted(&missed_restart);
        let stored = [&restart, &unknown, &stale].map(|identity| record_of(identity, now));

        let changes = store.take_registry(stored.into());

        let down = StoreChange::ServerDown {
            identity: stale,
            reason: DownReason::Unregistered,
            players_purged: 0,
            homes_purged: 0,
        };
        assert_eq!(changes, [down, StoreChange::ServerUp(newer.clone())]);
        let held: Vec<_> = store
            .list(None)
            .iter()
            .map(|r| r.identity.clone())
            .collect();
        assert_eq!(held, [restart, unknown, newer]);
    }

    #[test]
    fn a_takeover_taking_a_restart_the_copy_missed_purges_the_old_processs_players() {
        let now = Instant::now();
        let mut store = serving(now);
        let old = add_game(&mut store, 1, now);
        log_in(&mut store, 7, now);
        store.home_claim(sid(1), Uid(7));
        let new = restarted(&old);

        store.take_registry(vec![record_of(&new, now)]);

        assert_eq!(store.list(None)[0].identity, new);
        assert!(store.locate(Uid(7)).is_none());
        assert_eq!(store.home_locate(Uid(7)), None);
    }

    #[test]
    fn heartbeat_from_a_newer_incarnation_asks_it_to_register() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);
        let load = Load { current: 3, max: 0 };

        let newer = restarted(&game);
        let outcome = store.heartbeat(&sender(&newer), load, ServerState::Draining, now);

        assert_eq!(outcome, HeartbeatOutcome::Unknown);
        let record = store.list(None)[0];
        assert_eq!(record.identity, game);
        assert_eq!(
            (record.load, record.state),
            (Load::default(), ServerState::Live)
        );
    }

    #[test]
    fn heartbeat_from_an_unknown_server_asks_it_to_register() {
        let now = Instant::now();
        let mut store = serving(now);
        let gate = identity(ServiceKind::Gate, 1);

        let outcome = store.heartbeat(&sender(&gate), Load::default(), ServerState::Live, now);

        assert_eq!(outcome, HeartbeatOutcome::Unknown);
    }

    #[test]
    fn heartbeat_from_an_older_incarnation_is_superseded() {
        let now = Instant::now();
        let mut store = serving(now);
        let old = add_game(&mut store, 1, now);
        let new = restarted(&old);
        store.register(new.clone(), Vec::new(), Vec::new(), now);
        let load = Load { current: 3, max: 0 };

        let stale = store.heartbeat(&sender(&old), load, ServerState::Live, now);
        let current = store.heartbeat(&sender(&new), load, ServerState::Draining, now);

        assert_eq!(
            (stale, current),
            (HeartbeatOutcome::Superseded, HeartbeatOutcome::Known)
        );
        let record = store.list(None)[0];
        assert_eq!((record.load, record.state), (load, ServerState::Draining));
    }

    #[test]
    fn server_silent_past_the_ttl_goes_down_and_its_players_are_purged() {
        let start = Instant::now();
        let mut store = serving(start);
        let game = add_game(&mut store, 1, start);
        log_in(&mut store, 7, start);
        let beat = start + Duration::from_secs(10);
        store.heartbeat(&sender(&game), Load::default(), ServerState::Live, beat);

        let quiet = store.expire(beat + SERVER_TTL);
        let gone = store.expire(beat + SERVER_TTL + Duration::from_millis(1));

        assert_eq!(quiet, []);
        let down = StoreChange::ServerDown {
            identity: game,
            reason: DownReason::HeartbeatMissed,
            players_purged: 1,
            homes_purged: 0,
        };
        assert_eq!(gone, [down]);
        assert!(store.locate(Uid(7)).is_none());
        assert!(store.list(None).is_empty());
    }

    #[test]
    fn repeated_node_stalls_forgive_at_most_twice_the_ttl() {
        let start = Instant::now();
        let mut store = serving(start);
        add_game(&mut store, 1, start);
        let mut now = start;
        for _ in 0..8 {
            now += Duration::from_secs(5);
            store.forgive_stall(Duration::from_secs(4), now);
        }

        let quiet = store.expire(now);
        let gone = store.expire(start + SERVER_TTL * 3 + Duration::from_millis(1));

        assert_eq!(quiet, []);
        assert_eq!(gone.len(), 1);
        assert!(store.list(None).is_empty());
    }

    #[test]
    fn unregister_takes_a_server_down_at_once() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);
        let stranger = restarted(&game);

        let ignored = store.unregister(&sender(&stranger));
        let changes = store.unregister(&sender(&game));

        assert_eq!(ignored, []);
        let down = StoreChange::ServerDown {
            identity: game,
            reason: DownReason::Unregistered,
            players_purged: 0,
            homes_purged: 0,
        };
        assert_eq!(changes, [down]);
        assert!(store.list(None).is_empty());
    }

    #[test]
    fn a_global_server_goes_down_only_on_a_missed_heartbeat_or_unregister() {
        let start = Instant::now();
        let mut store = serving(start);
        let sdk = identity(ServiceKind::Sdk, 1);
        store.register(sdk.clone(), Vec::new(), Vec::new(), start);

        let probed = store.mark_down(sdk.id, sdk.kind, sdk.incarnation, DownReason::ProbeFailed);
        let missed = store.expire(start + SERVER_TTL + Duration::from_millis(1));
        let later = start + Duration::from_secs(20);
        store.register(sdk.clone(), Vec::new(), Vec::new(), later);
        let unregistered = store.unregister(&sender(&sdk));

        assert_eq!(probed, []);
        let down = |reason| StoreChange::ServerDown {
            identity: sdk.clone(),
            reason,
            players_purged: 0,
            homes_purged: 0,
        };
        assert_eq!(missed, [down(DownReason::HeartbeatMissed)]);
        assert_eq!(unregistered, [down(DownReason::Unregistered)]);
    }

    #[test]
    fn probe_failure_takes_a_regional_server_down() {
        let now = Instant::now();
        let mut store = serving(now);
        let game = add_game(&mut store, 1, now);

        let stale = store.mark_down(
            game.id,
            game.kind,
            restarted(&game).incarnation,
            DownReason::ProbeFailed,
        );
        let changes = store.mark_down(
            game.id,
            game.kind,
            game.incarnation,
            DownReason::ProbeFailed,
        );

        assert_eq!(stale, []);
        let down = StoreChange::ServerDown {
            identity: game,
            reason: DownReason::ProbeFailed,
            players_purged: 0,
            homes_purged: 0,
        };
        assert_eq!(changes, [down]);
    }

    #[test]
    fn multi_endpoints_are_listed_verbatim() {
        let now = Instant::now();
        let mut store = serving(now);
        let multi = identity(ServiceKind::Multi, 1);
        let endpoints = vec![
            endpoint("services", "mail,social,activity"),
            endpoint("partitions", "0-3,7"),
        ];

        store.register(multi, endpoints.clone(), Vec::new(), now);

        assert_eq!(store.list(Some(ServiceKind::Multi))[0].endpoints, endpoints);
    }

    #[test]
    fn a_games_commands_are_listed_with_its_server_id() {
        let mut store = serving(Instant::now());
        game_with(&mut store, 3, vec![command("give", &["g"], "give <item>")]);

        assert_eq!(
            table(&store, CommandListing::Custom),
            [("give".into(), "give <item>".into(), vec![sid(3)])]
        );
    }

    #[test]
    fn a_command_on_two_games_lists_both_servers() {
        let mut store = serving(Instant::now());
        let give = command("give", &[], "give <item>");
        game_with(
            &mut store,
            2,
            vec![give.clone(), command("heal", &[], "heal")],
        );
        game_with(&mut store, 1, vec![give]);

        assert_eq!(
            table(&store, CommandListing::Custom),
            [
                ("give".into(), "give <item>".into(), vec![sid(1), sid(2)]),
                ("heal".into(), "heal".into(), vec![sid(2)]),
            ]
        );
    }

    #[test]
    fn command_servers_matches_aliases() {
        let mut store = serving(Instant::now());
        game_with(&mut store, 2, vec![command("give", &["g", "item"], "give")]);
        game_with(&mut store, 1, vec![command("give", &["g"], "give")]);

        assert_eq!(
            store.command_servers("give", CommandMatch::NameOrAlias),
            [sid(1), sid(2)]
        );
        assert_eq!(
            store.command_servers("g", CommandMatch::NameOrAlias),
            [sid(1), sid(2)]
        );
        assert_eq!(
            store.command_servers("item", CommandMatch::NameOrAlias),
            [sid(2)]
        );
        assert_eq!(store.command_servers("heal", CommandMatch::NameOrAlias), []);
    }

    #[test]
    fn a_name_only_match_skips_aliases() {
        let mut store = serving(Instant::now());
        game_with(&mut store, 1, vec![command("give", &["g"], "give")]);
        game_with(&mut store, 2, vec![command("g", &[], "g")]);

        assert_eq!(store.command_servers("g", CommandMatch::NameOnly), [sid(2)]);
        assert_eq!(
            store.command_servers("give", CommandMatch::NameOnly),
            [sid(1)]
        );
    }

    #[test]
    fn a_stock_command_routes_a_run_line_but_is_listed_only_on_request() {
        let mut store = serving(Instant::now());
        let stock = CommandInfo {
            stock: true,
            ..command("give", &["g"], "give <item>")
        };
        game_with(&mut store, 2, vec![stock.clone()]);
        game_with(&mut store, 1, vec![stock, command("rain", &[], "rain")]);

        assert_eq!(
            store.command_servers("g", CommandMatch::NameOrAlias),
            [sid(1), sid(2)]
        );
        assert_eq!(store.command_servers("give", CommandMatch::NameOnly), []);
        assert_eq!(
            table(&store, CommandListing::Custom),
            [("rain".into(), "rain".into(), vec![sid(1)])]
        );
        assert_eq!(
            table(&store, CommandListing::WithStock),
            [
                ("give".into(), "give <item>".into(), vec![sid(1), sid(2)]),
                ("rain".into(), "rain".into(), vec![sid(1)])
            ]
        );
    }

    #[test]
    fn a_tree_is_listed_as_its_game_sent_it() {
        let mut store = serving(Instant::now());
        let lookup = CommandLookupArg {
            key: "furniture_suite".into(),
            checked: true,
            ..CommandLookupArg::default()
        };
        let suite = CommandArgument {
            name: "suite".into(),
            arg_type: Some(CommandArgType {
                kind: Some(command_arg_type::Kind::Lookup(lookup)),
                ..CommandArgType::default()
            }),
            ..CommandArgument::default()
        };
        let decorate = CommandInfo {
            tree: vec![CommandTreeNode {
                kind: Some(command_tree_node::Kind::Argument(suite)),
                ..CommandTreeNode::default()
            }],
            tree_hash: 7,
            stock: true,
            ..command("decorate", &[], "decorate <suite>")
        };
        game_with(&mut store, 1, vec![decorate.clone()]);

        let rows = store.commands(CommandListing::WithStock);

        assert_eq!(
            rows,
            [RegisteredCommand {
                info: &decorate,
                servers: vec![sid(1)],
                differs: false
            }]
        );
    }

    #[test]
    fn a_reregister_replaces_the_command_list() {
        let mut store = serving(Instant::now());
        let game = game_with(&mut store, 1, vec![command("give", &[], "give")]);

        let heal = vec![command("heal", &[], "heal")];
        store.register(game, Vec::new(), heal, Instant::now());

        assert_eq!(
            table(&store, CommandListing::Custom),
            [("heal".into(), "heal".into(), vec![sid(1)])]
        );
        assert_eq!(store.command_servers("give", CommandMatch::NameOrAlias), []);
    }

    #[test]
    fn a_downed_games_commands_leave_the_table() {
        let mut store = serving(Instant::now());
        let game = game_with(&mut store, 1, vec![command("give", &[], "give")]);
        game_with(&mut store, 2, vec![command("heal", &[], "heal")]);

        store.unregister(&sender(&game));

        assert_eq!(
            table(&store, CommandListing::Custom),
            [("heal".into(), "heal".into(), vec![sid(2)])]
        );
        assert_eq!(store.command_servers("give", CommandMatch::NameOrAlias), []);
    }

    #[test]
    fn commands_from_a_non_game_server_are_ignored() {
        let now = Instant::now();
        let mut store = serving(now);
        let gate = identity(ServiceKind::Gate, 1);

        store.register(gate, Vec::new(), vec![command("give", &[], "give")], now);

        assert!(store.list(None)[0].commands.is_empty());
        assert!(store.commands(CommandListing::WithStock).is_empty());
    }

    #[test]
    fn conflicting_info_keeps_the_lowest_server_ids() {
        let mut store = serving(Instant::now());
        game_with(
            &mut store,
            2,
            vec![command("give", &[], "give <item> [count]")],
        );
        game_with(&mut store, 1, vec![command("give", &[], "give <item>")]);

        assert_eq!(
            table(&store, CommandListing::Custom),
            [("give".into(), "give <item>".into(), vec![sid(1), sid(2)])]
        );
    }

    #[test]
    fn a_row_another_game_sent_otherwise_is_marked() {
        let mut store = serving(Instant::now());
        game_with(&mut store, 1, vec![command("give", &[], "give <item>")]);
        game_with(
            &mut store,
            2,
            vec![command("give", &[], "give <item> [count]")],
        );
        game_with(&mut store, 3, vec![command("heal", &[], "heal")]);
        game_with(&mut store, 4, vec![command("heal", &[], "heal")]);

        let rows = store.commands(CommandListing::Custom);

        let marked: Vec<(&str, bool)> = rows
            .iter()
            .map(|row| (row.info.name.as_str(), row.differs))
            .collect();
        assert_eq!(marked, [("give", true), ("heal", false)]);
    }

    #[test]
    fn a_reworded_summary_is_no_conflict_but_another_tree_is() {
        let tree = vec![CommandTreeNode {
            summary: "Grant an item.".into(),
            ..CommandTreeNode::default()
        }];
        let give = CommandInfo {
            summary: "Grant an item.".into(),
            tree: tree.clone(),
            tree_hash: 7,
            ..command("give", &[], "give <item>")
        };
        let reworded = CommandInfo {
            summary: "Grant an item to a player.".into(),
            tree: vec![CommandTreeNode {
                summary: "Grant an item to a player.".into(),
                ..tree[0].clone()
            }],
            ..give.clone()
        };
        let regrown = CommandInfo { tree_hash: 8, ..give.clone() };

        assert!(!differs(&give, &reworded));
        assert!(differs(&give, &regrown));
    }
}
