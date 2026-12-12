//! Sliding windows counted in a KV bucket every sdk shares, with this sdk's own count as fallback.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::mem;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use open_shen_bootstrap::per_host;
use open_shen_protobuf::Message;
use open_shen_transport::kv::{Kv, KvError};
use open_shen_transport::proto::{LimitAttempt, LimitAttemptsBin};
use open_shen_types::UnixMillis;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tracing::{debug, warn};

/// Past this, a KV call counts as an outage and this sdk's own count decides alone.
pub const SHARED_TIMEOUT: Duration = Duration::from_millis(500);

/// How long one failed KV call keeps every key on this sdk's own count.
pub const BREAKER_COOLDOWN: Duration = Duration::from_secs(5);

/// How long a refusal the KV gave stands without asking again; a clear elsewhere waits this long.
pub const REFUSAL_TTL: Duration = Duration::from_secs(2);

/// Past this many keys, each doubling drops the ones whose attempts left their window.
const PRUNE_ABOVE: usize = 1 << 16;

/// Compare-and-set rounds before a reservation is refused as contended.
const CAS_ATTEMPTS: usize = 8;

static SHARED_FAILURES: AtomicU32 = AtomicU32::new(0);

/// One counted attempt; the id keeps two in the same millisecond apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Attempt {
    at: UnixMillis,
    id: u64,
}

/// A sliding window per key, cheap to clone.
#[derive(Clone)]
pub struct Windows {
    inner: Arc<Inner>,
}

struct Inner {
    kv: Option<Kv>,
    keys: Mutex<HashMap<String, Local>>,
    /// Set by a failed KV call; until then every key counts here alone.
    open_until: Mutex<Option<Instant>>,
    next_id: AtomicU64,
}

/// This sdk's view of one key.
struct Local {
    window: Duration,
    /// In flight, or never written to the KV: always counted.
    unshared: Vec<Attempt>,
    /// Written to the KV as well: counted only while the KV can't be asked.
    shared: Vec<Attempt>,
    /// When the KV last refused, trusted until the `Instant`.
    refused: Option<(Instant, UnixMillis)>,
}

/// What the KV said about a reservation.
enum Verdict {
    Admitted,
    Refused(Vec<Attempt>),
    Unavailable,
}

enum Pending {
    /// Counted here only, or already settled.
    Local,
    /// Written to the KV once kept, so a success never waits on it.
    Deferred,
    Reserving(JoinHandle<Verdict>),
}

/// An attempt counted up front: `keep` a failure, `clear` or `release` a success.
///
/// Each says `Err(retry_after_secs)` when the KV refused it after all; dropping it releases it.
#[must_use]
pub struct Reserved {
    inner: Arc<Inner>,
    key: String,
    attempt: Attempt,
    limit: usize,
    window: Duration,
    pending: Pending,
    settled: bool,
}

impl Windows {
    /// Counted by this sdk alone, `shared` `None`, or in `shared` as well.
    pub fn new(shared: Option<Kv>) -> Self {
        let inner = Inner {
            kv: shared,
            keys: Mutex::default(),
            open_until: Mutex::default(),
            next_id: AtomicU64::new(RandomState::new().hash_one(0u8)),
        };

        Self { inner: Arc::new(inner) }
    }

    /// Writes the attempt to the KV at once, so parallel guesses on every sdk share one budget.
    pub fn reserve(
        &self,
        key: String,
        limit: usize,
        window: Duration,
        now: UnixMillis,
    ) -> Result<Reserved, u64> {
        let (attempt, others) = self.inner.admit(&key, limit, window, now)?;
        let pending = if self.inner.shares() {
            let inner = self.inner.clone();
            let key = key.clone();
            Pending::Reserving(tokio::spawn(async move {
                inner
                    .reserve_shared(&key, attempt, &others, limit, window)
                    .await
            }))
        } else {
            Pending::Local
        };

        Ok(self.reserved(key, attempt, (limit, window), pending))
    }

    /// Like `reserve`, but writes the attempt to the KV only once kept, in the background.
    pub fn reserve_deferred(
        &self,
        key: String,
        limit: usize,
        window: Duration,
        now: UnixMillis,
    ) -> Result<Reserved, u64> {
        let (attempt, _) = self.inner.admit(&key, limit, window, now)?;
        let pending = if self.inner.kv.is_some() {
            Pending::Deferred
        } else {
            Pending::Local
        };

        Ok(self.reserved(key, attempt, (limit, window), pending))
    }

    /// Wipes the key everywhere, in the background.
    pub fn clear(&self, key: String) {
        self.inner.lock().remove(&key);
        self.inner.spawn_delete(key);
    }

    /// Drops keys whose attempts all left their window.
    pub fn prune(&self, now: UnixMillis) {
        prune(&mut self.inner.lock(), now);
    }

    fn reserved(
        &self,
        key: String,
        attempt: Attempt,
        (limit, window): (usize, Duration),
        pending: Pending,
    ) -> Reserved {
        let inner = self.inner.clone();

        Reserved {
            inner,
            key,
            attempt,
            limit,
            window,
            pending,
            settled: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn kv(&self) -> Option<&Kv> {
        self.inner.kv.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn tracked(&self) -> usize {
        self.inner.lock().len()
    }
}

impl Reserved {
    /// A failure: it stays counted.
    pub async fn keep(mut self) -> Result<(), u64> {
        let deferred = matches!(self.pending, Pending::Deferred);
        let settled = self.settle().await;
        let mut keys = self.inner.lock();
        let Some(local) = keys.get_mut(&self.key) else {
            return settled.map(drop);
        };

        local.forget(self.attempt.id);
        match settled {
            Ok(true) => local.shared.push(self.attempt),
            Ok(false) => local.unshared.push(self.attempt),
            Err(_) => {}
        }
        drop(keys);

        if deferred {
            let inner = self.inner.clone();
            let (key, attempt) = (self.key.clone(), self.attempt);
            let (limit, window) = (self.limit, self.window);
            tokio::spawn(async move { inner.share_kept(&key, attempt, limit, window).await });
        }

        settled.map(drop)
    }

    /// A success that wipes the key's attempts, here and in the KV, without waiting on the wipe.
    pub async fn clear(mut self) -> Result<(), u64> {
        let settled = self.settle().await;
        if settled.is_err() {
            self.forget();
        } else {
            self.inner.lock().remove(&self.key);
            self.inner.spawn_delete(self.key.clone());
        }

        settled.map(drop)
    }

    /// A success that takes back only this attempt, without waiting on the KV to.
    pub async fn release(mut self) -> Result<(), u64> {
        let settled = self.settle().await;
        self.forget();
        if settled == Ok(true) {
            self.inner
                .spawn_remove(self.key.clone(), self.attempt.id, None);
        }

        settled.map(drop)
    }

    /// `Ok(true)` once the attempt is in the KV, `Ok(false)` when this sdk's count decided.
    async fn settle(&mut self) -> Result<bool, u64> {
        // Awaited in place, so a caller dropped mid-wait still leaves `Drop` the task to undo.
        let verdict = match &mut self.pending {
            Pending::Reserving(task) => Some(task.await.unwrap_or(Verdict::Unavailable)),
            Pending::Local | Pending::Deferred => None,
        };
        self.pending = Pending::Local;
        self.settled = true;
        let Some(verdict) = verdict else {
            return Ok(false);
        };

        match verdict {
            Verdict::Admitted => Ok(true),
            Verdict::Refused(live) => {
                let freed_at = freed_at(&live, self.limit, self.window);
                Err(self.inner.refuse(&self.key, freed_at, self.attempt.at))
            }
            Verdict::Unavailable => self.inner.recount(&self.key, self.attempt, self.limit),
        }
    }

    fn forget(&self) {
        if let Some(local) = self.inner.lock().get_mut(&self.key) {
            local.forget(self.attempt.id);
        }
    }
}

impl Drop for Reserved {
    fn drop(&mut self) {
        if self.settled {
            return;
        }

        self.forget();
        if let Pending::Reserving(task) = mem::replace(&mut self.pending, Pending::Local) {
            let key = mem::take(&mut self.key);
            self.inner.spawn_remove(key, self.attempt.id, Some(task));
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Local>> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Is there a KV, and has it answered since its last failure's cooldown?
    fn shares(&self) -> bool {
        let open_until = *self
            .open_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        self.kv.is_some() && open_until.is_none_or(|until| Instant::now() >= until)
    }

    /// The local check: a fresh refusal from the KV, then the attempts this sdk counts.
    fn admit(
        &self,
        key: &str,
        limit: usize,
        window: Duration,
        now: UnixMillis,
    ) -> Result<(Attempt, Vec<Attempt>), u64> {
        let alone = !self.shares();
        let mut keys = self.lock();
        if keys.len() > PRUNE_ABOVE && keys.len().is_power_of_two() {
            prune(&mut keys, now);
        }

        let local = keys
            .entry(key.to_owned())
            .or_insert_with(|| Local::new(window));
        local.prune(now);
        if let Some((until, freed_at)) = local.refused
            && Instant::now() < until
        {
            return Err(secs_until(freed_at, now));
        }

        let counted = local.counted(alone);
        if counted.len() >= limit {
            return Err(retry_after(&counted, limit, window, now));
        }

        let attempt = Attempt {
            at: now,
            id: self.next_id.fetch_add(1, Ordering::Relaxed),
        };
        let others = local.unshared.clone();
        local.unshared.push(attempt);

        Ok((attempt, others))
    }

    /// With the KV out, every attempt this sdk remembers decides, the shared ones included.
    fn recount(&self, key: &str, attempt: Attempt, limit: usize) -> Result<bool, u64> {
        let keys = self.lock();
        let Some(local) = keys.get(key) else {
            return Ok(false);
        };

        let mut counted = local.counted(true);
        counted.retain(|other| other.id != attempt.id);
        if counted.len() < limit {
            return Ok(false);
        }

        Err(retry_after(&counted, limit, local.window, attempt.at))
    }

    /// Remembers the refusal for `REFUSAL_TTL`.
    fn refuse(&self, key: &str, freed_at: UnixMillis, now: UnixMillis) -> u64 {
        if let Some(local) = self.lock().get_mut(key) {
            local.refused = Some((Instant::now() + REFUSAL_TTL, freed_at));
        }

        secs_until(freed_at, now)
    }

    async fn reserve_shared(
        &self,
        key: &str,
        attempt: Attempt,
        others: &[Attempt],
        limit: usize,
        window: Duration,
    ) -> Verdict {
        let Some(kv) = &self.kv else {
            return Verdict::Unavailable;
        };

        let reserved = cas_reserve(kv, key, attempt, others, limit, window);
        match bounded(reserved).await {
            Ok(None) => Verdict::Admitted,
            Ok(Some(live)) => Verdict::Refused(live),
            Err(error) => {
                self.trip("a reservation", &error);
                Verdict::Unavailable
            }
        }
    }

    /// A deferred failure, written now; it moves to the shared list once the KV holds it.
    async fn share_kept(&self, key: &str, attempt: Attempt, limit: usize, window: Duration) {
        if !self.shares() {
            return;
        }

        let verdict = self.reserve_shared(key, attempt, &[], limit, window).await;
        match verdict {
            Verdict::Admitted => {
                if let Some(local) = self.lock().get_mut(key) {
                    local.forget(attempt.id);
                    local.shared.push(attempt);
                }
            }
            Verdict::Refused(live) => {
                self.refuse(key, freed_at(&live, limit, window), attempt.at);
            }
            Verdict::Unavailable => {}
        }
    }

    /// Takes `id` back out of the KV, once `reserving` (when given) put it there.
    fn spawn_remove(
        self: &Arc<Self>,
        key: String,
        id: u64,
        reserving: Option<JoinHandle<Verdict>>,
    ) {
        let inner = self.clone();
        tokio::spawn(async move {
            if let Some(task) = reserving
                && !matches!(task.await, Ok(Verdict::Admitted))
            {
                return;
            }

            let Some(kv) = &inner.kv else {
                return;
            };
            if let Err(error) = bounded(cas_remove(kv, &key, id)).await {
                inner.trip("a release", &error);
            }
        });
    }

    fn spawn_delete(self: &Arc<Self>, key: String) {
        let inner = self.clone();
        tokio::spawn(async move {
            let Some(kv) = &inner.kv else {
                return;
            };
            if let Err(error) = bounded(kv.delete(&key, None)).await {
                inner.trip("a clear", &error);
            }
        });
    }

    fn trip(&self, doing: &str, error: &KvError) {
        *self
            .open_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + BREAKER_COOLDOWN);

        let count = SHARED_FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!(
                "limits fell back to this sdk's own count for {BREAKER_COOLDOWN:?}, {doing} \
                 failed ({count} so far): {error}"
            );
        }
    }
}

impl Local {
    fn new(window: Duration) -> Self {
        Self {
            window,
            unshared: Vec::new(),
            shared: Vec::new(),
            refused: None,
        }
    }

    fn counted(&self, alone: bool) -> Vec<Attempt> {
        let mut counted = self.unshared.clone();
        if alone {
            counted.extend(&self.shared);
        }

        counted
    }

    fn forget(&mut self, id: u64) {
        self.unshared.retain(|attempt| attempt.id != id);
    }

    fn prune(&mut self, now: UnixMillis) {
        let window = self.window;
        self.unshared
            .retain(|attempt| in_window(attempt.at, now, window));
        self.shared
            .retain(|attempt| in_window(attempt.at, now, window));
    }

    fn is_idle(&self) -> bool {
        let refused = self
            .refused
            .is_some_and(|(until, _)| Instant::now() < until);

        self.unshared.is_empty() && self.shared.is_empty() && !refused
    }
}

fn prune(keys: &mut HashMap<String, Local>, now: UnixMillis) {
    keys.retain(|_, local| {
        local.prune(now);
        !local.is_idle()
    });
}

/// `None` once the attempt is in, or every live attempt when the key is full or too contended.
async fn cas_reserve(
    kv: &Kv,
    key: &str,
    attempt: Attempt,
    others: &[Attempt],
    limit: usize,
    window: Duration,
) -> Result<Option<Vec<Attempt>>, KvError> {
    let mut live = Vec::new();
    for _ in 0..CAS_ATTEMPTS {
        let entry = kv.get(key).await?;
        let mut stored = entry
            .as_ref()
            .map_or_else(Vec::new, |entry| decode(&entry.value));
        stored.retain(|stored| in_window(stored.at, attempt.at, window));

        live = stored.clone();
        let unseen = others.iter().filter(|other| !stored.contains(other));
        live.extend(unseen.filter(|other| in_window(other.at, attempt.at, window)));
        if live.len() >= limit {
            return Ok(Some(live));
        }

        stored.push(attempt);
        let value = encode(&stored);
        let written = match entry {
            Some(entry) => kv.update(key, value.into(), entry.revision).await,
            None => kv.create(key, value.into()).await,
        };
        match written {
            Ok(_) => return Ok(None),
            Err(KvError::Conflict | KvError::Exists) => {}
            Err(error) => return Err(error),
        }
    }

    debug!("refused an attempt on {key}, its compare-and-set lost {CAS_ATTEMPTS} times");
    live.push(attempt);

    Ok(Some(live))
}

async fn cas_remove(kv: &Kv, key: &str, id: u64) -> Result<(), KvError> {
    for _ in 0..CAS_ATTEMPTS {
        let Some(entry) = kv.get(key).await? else {
            return Ok(());
        };

        let mut stored = decode(&entry.value);
        let before = stored.len();
        stored.retain(|stored| stored.id != id);
        if stored.len() == before {
            return Ok(());
        }

        let written = if stored.is_empty() {
            kv.delete(key, Some(entry.revision)).await
        } else {
            kv.update(key, encode(&stored).into(), entry.revision).await
        };
        match written {
            Ok(_) => return Ok(()),
            Err(KvError::Conflict) => {}
            Err(error) => return Err(error),
        }
    }

    debug!("left a released attempt on {key}, its compare-and-set lost {CAS_ATTEMPTS} times");

    Ok(())
}

/// A value that doesn't decode counts as no attempts; the next write overwrites it.
fn decode(value: &[u8]) -> Vec<Attempt> {
    match LimitAttemptsBin::decode(value) {
        Ok(stored) => stored
            .attempts
            .into_iter()
            .map(|attempt| Attempt { at: UnixMillis(attempt.at_ms), id: attempt.id })
            .collect(),
        Err(error) => {
            warn!("dropped an unreadable limit value: {error}");
            Vec::new()
        }
    }
}

fn encode(attempts: &[Attempt]) -> Vec<u8> {
    let attempts = attempts
        .iter()
        .map(|attempt| LimitAttempt {
            at_ms: attempt.at.0,
            id: attempt.id,
            ..LimitAttempt::default()
        })
        .collect();
    let value = LimitAttemptsBin { attempts, ..LimitAttemptsBin::default() };

    value.encode_to_vec()
}

/// Fixed-width hex, since an address holds `:` and a key can't; IPv6 by its /64.
pub fn address_key(prefix: &str, address: IpAddr) -> String {
    match per_host(address) {
        IpAddr::V4(address) => format!("{prefix}.{:08x}", u32::from(address)),
        IpAddr::V6(address) => format!("{prefix}.{:032x}", u128::from(address)),
    }
}

async fn bounded<T>(call: impl Future<Output = Result<T, KvError>>) -> Result<T, KvError> {
    tokio::time::timeout(SHARED_TIMEOUT, call)
        .await
        .unwrap_or(Err(KvError::TimedOut(SHARED_TIMEOUT)))
}

/// When the oldest of the newest `limit` attempts leaves the window.
fn freed_at(attempts: &[Attempt], limit: usize, window: Duration) -> UnixMillis {
    let mut times: Vec<UnixMillis> = attempts.iter().map(|attempt| attempt.at).collect();
    times.sort_unstable();

    times
        .get(times.len().saturating_sub(limit.max(1)))
        .map_or(UnixMillis(0), |&at| at.saturating_add(window))
}

fn retry_after(attempts: &[Attempt], limit: usize, window: Duration, now: UnixMillis) -> u64 {
    secs_until(freed_at(attempts, limit, window), now)
}

fn secs_until(at: UnixMillis, now: UnixMillis) -> u64 {
    at.saturating_since(now).as_millis().div_ceil(1000) as u64
}

fn in_window(at: UnixMillis, now: UnixMillis, window: Duration) -> bool {
    at.saturating_add(window) > now
}
