//! Hands the memory of stopped worlds back to the OS.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::debug;

/// One trim covers every world that stops within this long of the first.
const TRIM_AFTER: Duration = Duration::from_secs(5);
/// glibc locks each arena while it trims, so a busy server trims at most this often.
const TRIM_GAP: Duration = Duration::from_secs(60);

static TRIMMER: Trimmer = Trimmer::new();

struct Trimmer {
    pending: AtomicBool,
    /// Only the holder of `pending` touches it.
    last: Mutex<Option<Instant>>,
}

/// Clears `pending` however the trim task ends, a dropped runtime included.
struct Pending(&'static Trimmer);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.pending.store(false, Ordering::Release);
    }
}

pub(super) fn after_world_stop(shutdown: CancellationToken) {
    TRIMMER.after_stop(shutdown, release);
}

impl Trimmer {
    const fn new() -> Self {
        Self {
            pending: AtomicBool::new(false),
            last: Mutex::new(None),
        }
    }

    /// Trims the heap `TRIM_AFTER` after the first stop and `TRIM_GAP` after the last trim.
    ///
    /// Stops while a trim is due share it.
    fn after_stop(&'static self, shutdown: CancellationToken, release: fn()) {
        if self.pending.swap(true, Ordering::AcqRel) {
            return;
        }

        let pending = Pending(self);
        let soon = Instant::now() + TRIM_AFTER;
        let last = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let due = last.map_or(soon, |last| soon.max(last + TRIM_GAP));
        tokio::spawn(async move {
            tokio::select! {
                () = tokio::time::sleep_until(due) => {}
                () = shutdown.cancelled() => return,
            }

            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            drop(pending);

            if let Err(error) = tokio::task::spawn_blocking(release).await {
                debug!("heap trim failed: {error}");
            }
        });
    }
}

/// glibc keeps most freed pages in its arenas until asked to hand them back.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn release() {
    // SAFETY: `malloc_trim` only walks glibc's own arenas and is safe from any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn release() {}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::*;

    static TRIMS: AtomicU32 = AtomicU32::new(0);

    fn count_trim() {
        TRIMS.fetch_add(1, Ordering::Relaxed);
    }

    fn trims() -> u32 {
        TRIMS.load(Ordering::Relaxed)
    }

    #[tokio::test(start_paused = true)]
    async fn stops_inside_the_gap_wait_for_it_and_share_one_trim() {
        static TRIMMER: Trimmer = Trimmer::new();
        let shutdown = CancellationToken::new();
        let start = Instant::now();

        TRIMMER.after_stop(shutdown.clone(), count_trim);
        tokio::time::sleep_until(start + TRIM_AFTER * 2).await;
        assert_eq!(trims(), 1);

        TRIMMER.after_stop(shutdown.clone(), count_trim);
        TRIMMER.after_stop(shutdown.clone(), count_trim);
        tokio::time::sleep_until(start + TRIM_AFTER + TRIM_GAP - Duration::from_secs(1)).await;
        assert_eq!(trims(), 1);

        tokio::time::sleep_until(start + TRIM_AFTER + TRIM_GAP + Duration::from_secs(1)).await;
        assert_eq!(trims(), 2);

        let later = start + TRIM_GAP * 4;
        tokio::time::sleep_until(later).await;
        TRIMMER.after_stop(shutdown.clone(), count_trim);
        tokio::time::sleep_until(later + TRIM_AFTER + Duration::from_secs(1)).await;
        assert_eq!(trims(), 3);
    }
}
