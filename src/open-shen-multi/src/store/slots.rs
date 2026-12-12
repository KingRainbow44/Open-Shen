use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio::time::Instant;

use crate::metrics;
use crate::service::MultiService;
use crate::store::blobs::{StoreError, Versioned};

pub struct Slot<T> {
    /// `None` until loaded. Set it back to `None` to evict, as a stale save must.
    pub state: Option<Versioned<T>>,
    pub touched: Instant,
}

/// Per-key cache of loaded records, one async lock per key, swept when idle.
pub struct Slots<K, T> {
    map: Mutex<HashMap<K, Arc<AsyncMutex<Slot<T>>>>>,
    idle: Duration,
    service: MultiService,
}

pub type SlotGuard<T> = OwnedMutexGuard<Slot<T>>;

impl<K: Copy + Eq + Hash + Ord, T> Slots<K, T> {
    /// `service` labels the slot metrics.
    pub fn new(service: MultiService, idle: Duration) -> Self {
        Self { map: Mutex::new(HashMap::new()), idle, service }
    }

    /// Locks `key`'s slot, loading it with `load` when empty.
    ///
    /// A failed load leaves it empty.
    pub async fn lock<F, Fut>(&self, key: K, load: F) -> Result<SlotGuard<T>, StoreError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Versioned<T>, StoreError>>,
    {
        let mut guard = self.slot(key).lock_owned().await;
        guard.touched = Instant::now();
        if guard.state.is_none() {
            guard.state = Some(load().await?);
            metrics::slot_loaded(self.service);
        }

        Ok(guard)
    }

    /// Locks two different keys, lower first, so two players editing each other never deadlock.
    pub async fn lock_pair<F, Fut>(
        &self,
        a: K,
        b: K,
        load: F,
    ) -> Result<(SlotGuard<T>, SlotGuard<T>), StoreError>
    where
        F: Fn(K) -> Fut,
        Fut: Future<Output = Result<Versioned<T>, StoreError>>,
    {
        assert!(a != b, "a slot pair needs two different keys");
        let (low, high) = (a.min(b), a.max(b));
        let low_guard = self.lock(low, || load(low)).await?;
        let high_guard = self.lock(high, || load(high)).await?;

        if a < b {
            Ok((low_guard, high_guard))
        } else {
            Ok((high_guard, low_guard))
        }
    }

    /// Drops slots nobody holds or waits on that were untouched for the idle time.
    pub fn sweep(&self, now: Instant) -> usize {
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        let before = map.len();
        map.retain(|_, slot| {
            if Arc::strong_count(slot) > 1 {
                return true;
            }
            let Ok(slot) = slot.try_lock() else {
                return true;
            };

            now.saturating_duration_since(slot.touched) < self.idle
        });

        let evicted = before - map.len();
        metrics::slots_evicted(self.service, evicted);
        metrics::slots_cached(self.service, -(evicted as f64));

        evicted
    }

    /// Drops every slot whose key `moved` picks, held or not.
    pub fn evict(&self, moved: impl Fn(&K) -> bool) {
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        let before = map.len();
        map.retain(|key, _| !moved(key));

        let evicted = before - map.len();
        metrics::slots_evicted(self.service, evicted);
        metrics::slots_cached(self.service, -(evicted as f64));
    }

    fn slot(&self, key: K) -> Arc<AsyncMutex<Slot<T>>> {
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = map.entry(key).or_insert_with(|| {
            metrics::slots_cached(self.service, 1.0);
            Arc::new(AsyncMutex::new(Slot {
                state: None,
                touched: Instant::now(),
            }))
        });

        Arc::clone(slot)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use open_shen_data::DataVersion;
    use open_shen_transport::BrokerError;

    use super::*;

    const IDLE: Duration = Duration::from_secs(600);

    fn loaded(value: u32) -> Result<Versioned<u32>, StoreError> {
        Ok(Versioned { value, version: DataVersion(1) })
    }

    fn counting(
        loads: &AtomicU32,
    ) -> impl FnOnce() -> std::future::Ready<Result<Versioned<u32>, StoreError>> {
        move || {
            loads.fetch_add(1, Ordering::Relaxed);
            std::future::ready(loaded(7))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slot_loads_once_and_keeps_its_value_while_cached() {
        let (slots, loads) = (
            Slots::<u32, u32>::new(MultiService::Mail, IDLE),
            AtomicU32::new(0),
        );
        let mut guard = slots.lock(1, counting(&loads)).await.unwrap();
        guard.state.as_mut().unwrap().value = 8;
        drop(guard);

        let guard = slots.lock(1, counting(&loads)).await.unwrap();
        assert_eq!(guard.state.as_ref().unwrap().value, 8);
        assert_eq!(loads.load(Ordering::Relaxed), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_load_leaves_the_slot_empty_for_the_next_call() {
        let slots = Slots::<u32, u32>::new(MultiService::Mail, IDLE);
        let failed = slots
            .lock(1, || async { Err(StoreError::Broker(BrokerError::Closed)) })
            .await;
        assert!(failed.is_err());
        let guard = slots.lock(1, || async { loaded(3) }).await.unwrap();
        assert_eq!(guard.state.as_ref().unwrap().value, 3);
    }

    #[tokio::test(start_paused = true)]
    async fn idle_slots_are_swept_and_reloaded_on_next_use() {
        let (slots, loads) = (
            Slots::<u32, u32>::new(MultiService::Mail, IDLE),
            AtomicU32::new(0),
        );
        drop(slots.lock(1, counting(&loads)).await.unwrap());
        let held = slots.lock(2, counting(&loads)).await.unwrap();
        assert_eq!(slots.sweep(Instant::now()), 0);

        tokio::time::advance(IDLE).await;
        assert_eq!(slots.sweep(Instant::now()), 1);
        drop(held);

        drop(slots.lock(1, counting(&loads)).await.unwrap());
        assert_eq!(loads.load(Ordering::Relaxed), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn two_players_locking_each_other_at_once_do_not_deadlock() {
        let slots = Arc::new(Slots::<u32, u32>::new(MultiService::Mail, IDLE));
        let mut tasks = tokio::task::JoinSet::new();
        for round in 0..50 {
            let slots = Arc::clone(&slots);
            let (a, b) = if round % 2 == 0 { (1, 2) } else { (2, 1) };
            tasks.spawn(async move {
                let (first, second) = slots
                    .lock_pair(a, b, |key| async move { loaded(key) })
                    .await
                    .unwrap();
                tokio::task::yield_now().await;
                let values = (
                    first.state.as_ref().unwrap().value,
                    second.state.as_ref().unwrap().value,
                );
                assert_eq!(values, (a, b));
            });
        }

        let joined = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(task) = tasks.join_next().await {
                task.unwrap();
            }
        });
        joined.await.expect("no lock_pair deadlocks");
    }
}
