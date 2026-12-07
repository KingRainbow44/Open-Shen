use std::collections::HashMap;
use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use open_shen_kcp::{Conv, Token};
use open_shen_proto::Version;
use open_shen_transport::ServerId;
use open_shen_transport::tunnel::SessionId;
use open_shen_types::{AccountId, Uid};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use crate::metrics as gate_metrics;
use crate::session::SessionInput;

/// Every live session of this gate by the id game servers see.
pub struct SessionTable {
    inner: RwLock<Sessions>,
    /// The live session count, sent under the write lock so updates never arrive out of order.
    load: watch::Sender<usize>,
}

struct Sessions {
    by_id: HashMap<SessionId, Arc<SessionHandle>>,
    next: u32,
}

pub struct SessionHandle {
    pub id: SessionId,
    pub conv: Conv,
    peer: Mutex<SocketAddr>,
    pub(crate) inbox: mpsc::Sender<SessionInput>,
    /// Set once by detection.
    pub version: OnceLock<Version>,
    /// Set once by detection from a verified ticket.
    ///
    /// The game gets it with the session open.
    pub client_version: OnceLock<String>,
    /// Set once by routing after the token check.
    pub uid: OnceLock<Uid>,
    /// Set once by routing to the claimed account, before sdk verifies the token.
    pub account: OnceLock<AccountId>,
    /// sdk's `AccountInfo.updated_at_ms` at the token check.
    ///
    /// An older ban or delete kicks nothing.
    pub account_updated_at: AtomicU64,
    /// Set once by the udp task at connect.
    ///
    /// The game gets it as the login's `client_token`.
    pub kcp_token: OnceLock<Token>,
    /// 0 is none, since `ServerId` is never 0.
    game: AtomicU32,
    /// KCP's smoothed round trip in ms, written by the udp task on each delivered message.
    rtt_ms: AtomicU32,
    /// Cancelled when KCP closed the conv, even if the inbox was too full to say so.
    pub(crate) gone: CancellationToken,
}

impl SessionHandle {
    /// The client's current address, which KCP moves to each accepted datagram's source.
    pub fn peer(&self) -> SocketAddr {
        *self.peer.lock().expect("peer lock is never poisoned")
    }

    pub(crate) fn set_peer(&self, peer: SocketAddr) {
        *self.peer.lock().expect("peer lock is never poisoned") = peer;
    }

    pub fn rtt_ms(&self) -> u32 {
        self.rtt_ms.load(Ordering::Relaxed)
    }

    pub(crate) fn set_rtt(&self, srtt: Duration) {
        let rtt_ms = u32::try_from(srtt.as_millis()).unwrap_or(u32::MAX);
        self.rtt_ms.store(rtt_ms, Ordering::Relaxed);
    }

    pub fn game(&self) -> Option<ServerId> {
        ServerId::new(self.game.load(Ordering::Acquire))
    }

    pub fn set_game(&self, game: Option<ServerId>) {
        self.game
            .store(game.map_or(0, ServerId::get), Ordering::Release);
    }
}

/// A session's place in the table.
///
/// Dropping it, a panicking task included, removes the entry.
pub(crate) struct SessionLease {
    table: Arc<SessionTable>,
    handle: Arc<SessionHandle>,
}

impl Deref for SessionLease {
    type Target = Arc<SessionHandle>;

    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        self.table.remove(self.handle.id);
        gate_metrics::session_closed(self.handle.version.get().map(|version| version.name()));
    }
}

impl Default for SessionTable {
    fn default() -> Self {
        Self::starting_at(1)
    }
}

impl SessionTable {
    fn starting_at(next: u32) -> Self {
        Self {
            inner: RwLock::new(Sessions { by_id: HashMap::new(), next }),
            load: watch::Sender::new(0),
        }
    }

    /// `peer` is only the value before the first message.
    ///
    /// The udp task keeps it current.
    pub(crate) fn insert(
        self: &Arc<Self>,
        conv: Conv,
        peer: SocketAddr,
        inbox: mpsc::Sender<SessionInput>,
    ) -> SessionLease {
        let mut sessions = self.write();
        let id = sessions.allocate();
        let handle = Arc::new(SessionHandle {
            id,
            conv,
            peer: Mutex::new(peer),
            inbox,
            version: OnceLock::new(),
            client_version: OnceLock::new(),
            uid: OnceLock::new(),
            account: OnceLock::new(),
            account_updated_at: AtomicU64::new(0),
            kcp_token: OnceLock::new(),
            rtt_ms: AtomicU32::new(0),
            game: AtomicU32::new(0),
            gone: CancellationToken::new(),
        });

        sessions.by_id.insert(id, handle.clone());
        self.load.send_replace(sessions.by_id.len());
        drop(sessions);
        gate_metrics::session_opened();

        SessionLease { table: self.clone(), handle }
    }

    /// Changes on every open and close, for the load report.
    pub fn load(&self) -> watch::Receiver<usize> {
        self.load.subscribe()
    }

    pub fn get(&self, id: SessionId) -> Option<Arc<SessionHandle>> {
        self.read().by_id.get(&id).cloned()
    }

    fn remove(&self, id: SessionId) {
        let mut sessions = self.write();
        sessions.by_id.remove(&id);
        self.load.send_replace(sessions.by_id.len());
    }

    pub fn len(&self) -> usize {
        self.read().by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn snapshot(&self) -> Vec<Arc<SessionHandle>> {
        self.read().by_id.values().cloned().collect()
    }

    fn read(&self) -> RwLockReadGuard<'_, Sessions> {
        self.inner
            .read()
            .expect("session table lock is never poisoned")
    }

    fn write(&self) -> RwLockWriteGuard<'_, Sessions> {
        self.inner
            .write()
            .expect("session table lock is never poisoned")
    }
}

impl Sessions {
    /// Counts from 1, skipping 0 and ids still live after a wrap.
    ///
    /// The table caps far below 2^32.
    fn allocate(&mut self) -> SessionId {
        loop {
            let candidate = self.next;
            self.next = self.next.wrapping_add(1);
            if let Some(id) = SessionId::new(candidate)
                && !self.by_id.contains_key(&id)
            {
                return id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(value: u32) -> Conv {
        Conv::new(value).unwrap()
    }

    fn peer(port: u16) -> SocketAddr {
        SocketAddr::from(([10, 0, 0, 1], port))
    }

    fn insert(table: &Arc<SessionTable>) -> SessionLease {
        table.insert(conv(9), peer(5000), mpsc::channel(1).0)
    }

    #[test]
    fn session_ids_start_at_one_and_skip_ids_in_use_on_wrap() {
        let table = Arc::new(SessionTable::default());
        let first = insert(&table);
        let second = insert(&table);
        assert_eq!((first.id.get(), second.id.get()), (1, 2));

        let table = Arc::new(SessionTable::starting_at(u32::MAX));
        let last = insert(&table);
        assert_eq!(last.id.get(), u32::MAX);
        let wrapped = insert(&table);
        assert_eq!(wrapped.id.get(), 1);
        let second = insert(&table);
        assert_eq!(second.id.get(), 2);
        drop(wrapped);
        table.write().next = u32::MAX;
        let reused = insert(&table);
        assert_eq!(reused.id.get(), 1);
        let third = insert(&table);
        assert_eq!(third.id.get(), 3);
        assert_eq!(table.len(), 4);
    }

    #[test]
    fn removed_sessions_are_gone_from_get_and_snapshot() {
        let table = Arc::new(SessionTable::default());
        let first = insert(&table);
        let second = insert(&table);
        let first_id = first.id;
        drop(first);
        assert!(table.get(first_id).is_none());
        assert_eq!(table.get(second.id).unwrap().id, second.id);
        let ids: Vec<_> = table.snapshot().iter().map(|handle| handle.id).collect();
        assert_eq!(ids, [second.id]);
    }

    #[test]
    fn a_lease_dropped_by_a_panic_removes_its_session() {
        let table = Arc::new(SessionTable::default());
        let lease = insert(&table);
        let id = lease.id;
        let panicked = std::thread::spawn(move || {
            let _lease = lease;
            panic!("session task bug");
        })
        .join();
        assert!(panicked.is_err());
        assert!(table.get(id).is_none());
        assert!(table.is_empty());
    }

    #[test]
    fn a_session_without_a_routed_game_reports_none() {
        let table = Arc::new(SessionTable::default());
        let handle = insert(&table);
        assert_eq!(handle.game(), None);
        let game = ServerId::new(4).unwrap();
        handle.set_game(Some(game));
        assert_eq!(handle.game(), Some(game));
        handle.set_game(None);
        assert_eq!(handle.game(), None);
    }

    #[test]
    fn the_load_watch_follows_inserts_and_lease_drops() {
        let table = Arc::new(SessionTable::default());
        let mut load = table.load();
        assert_eq!(*load.borrow_and_update(), 0);
        let first = insert(&table);
        let second = insert(&table);
        assert!(load.has_changed().unwrap());
        assert_eq!(*load.borrow_and_update(), 2);
        drop(first);
        assert_eq!(*load.borrow_and_update(), 1);
        drop(second);
        assert_eq!(*load.borrow_and_update(), 0);
    }

    #[test]
    fn set_peer_replaces_the_address_peer_reports() {
        let table = Arc::new(SessionTable::default());
        let handle = insert(&table);
        assert_eq!(handle.peer(), peer(5000));
        handle.set_peer(peer(6000));
        assert_eq!(handle.peer(), peer(6000));
    }
}
