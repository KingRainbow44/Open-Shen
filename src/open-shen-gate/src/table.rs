use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use open_shen_kcp::Conv;
use open_shen_proto::Version;
use open_shen_transport::ServerId;
use open_shen_transport::tunnel::SessionId;
use open_shen_types::{AccountId, Uid};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::session::SessionInput;

/// Every live session of this gate by the id game servers see.
pub struct SessionTable {
    inner: RwLock<Sessions>,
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
    /// Set once by routing after the token check.
    pub uid: OnceLock<Uid>,
    /// Set once by routing after sdk verified the token.
    pub account: OnceLock<AccountId>,
    /// 0 is none; `ServerId` is never 0.
    game: AtomicU32,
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

    pub fn game(&self) -> Option<ServerId> {
        ServerId::new(self.game.load(Ordering::Acquire))
    }

    pub fn set_game(&self, game: Option<ServerId>) {
        self.game
            .store(game.map_or(0, ServerId::get), Ordering::Release);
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
            inner: RwLock::new(Sessions {
                by_id: HashMap::new(),
                next,
            }),
        }
    }

    /// `peer` is only the value before the first message; the udp task keeps it current.
    pub(crate) fn insert(
        &self,
        conv: Conv,
        peer: SocketAddr,
        inbox: mpsc::Sender<SessionInput>,
    ) -> Arc<SessionHandle> {
        let mut sessions = self.write();
        let id = sessions.allocate();
        let handle = Arc::new(SessionHandle {
            id,
            conv,
            peer: Mutex::new(peer),
            inbox,
            version: OnceLock::new(),
            uid: OnceLock::new(),
            account: OnceLock::new(),
            game: AtomicU32::new(0),
            gone: CancellationToken::new(),
        });
        sessions.by_id.insert(id, handle.clone());
        handle
    }

    pub fn get(&self, id: SessionId) -> Option<Arc<SessionHandle>> {
        self.read().by_id.get(&id).cloned()
    }

    pub fn remove(&self, id: SessionId) {
        self.write().by_id.remove(&id);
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
    /// Counts from 1, skipping 0 and ids still live after a wrap; the table caps far below 2^32.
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

    fn insert(table: &SessionTable) -> Arc<SessionHandle> {
        table.insert(conv(9), peer(5000), mpsc::channel(1).0)
    }

    #[test]
    fn session_ids_start_at_one_and_skip_ids_in_use_on_wrap() {
        let table = SessionTable::default();
        assert_eq!(insert(&table).id.get(), 1);
        assert_eq!(insert(&table).id.get(), 2);

        let table = SessionTable::starting_at(u32::MAX);
        assert_eq!(insert(&table).id.get(), u32::MAX);
        assert_eq!(insert(&table).id.get(), 1);
        let second = insert(&table);
        assert_eq!(second.id.get(), 2);
        table.remove(SessionId::new(1).unwrap());
        table.write().next = u32::MAX;
        assert_eq!(insert(&table).id.get(), 1);
        assert_eq!(insert(&table).id.get(), 3);
        assert_eq!(table.len(), 4);
    }

    #[test]
    fn removed_sessions_are_gone_from_get_and_snapshot() {
        let table = SessionTable::default();
        let first = insert(&table);
        let second = insert(&table);
        table.remove(first.id);
        assert!(table.get(first.id).is_none());
        assert_eq!(table.get(second.id).unwrap().id, second.id);
        let ids: Vec<_> = table.snapshot().iter().map(|handle| handle.id).collect();
        assert_eq!(ids, [second.id]);
    }

    #[test]
    fn a_session_without_a_routed_game_reports_none() {
        let handle = insert(&SessionTable::default());
        assert_eq!(handle.game(), None);
        let game = ServerId::new(4).unwrap();
        handle.set_game(Some(game));
        assert_eq!(handle.game(), Some(game));
        handle.set_game(None);
        assert_eq!(handle.game(), None);
    }

    #[test]
    fn set_peer_replaces_the_address_peer_reports() {
        let handle = insert(&SessionTable::default());
        assert_eq!(handle.peer(), peer(5000));
        handle.set_peer(peer(6000));
        assert_eq!(handle.peer(), peer(6000));
    }
}
