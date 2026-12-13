//! Hands the memory of stopped worlds back to the OS.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::debug;

/// One trim covers every world that stops within this long of the first.
const TRIM_AFTER: Duration = Duration::from_secs(5);

static PENDING: AtomicBool = AtomicBool::new(false);

/// Clears `PENDING` however the trim task ends, a dropped runtime included.
struct Pending;

impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.store(false, Ordering::Release);
    }
}

/// Trims the heap once the stops around this one are done, unless one is already due.
pub(super) fn after_world_stop(shutdown: CancellationToken) {
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }

    let pending = Pending;
    tokio::spawn(async move {
        let stopping = tokio::select! {
            () = tokio::time::sleep(TRIM_AFTER) => false,
            () = shutdown.cancelled() => true,
        };

        drop(pending);
        if stopping {
            return;
        }

        if let Err(error) = tokio::task::spawn_blocking(release).await {
            debug!("heap trim failed: {error}");
        }
    });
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
