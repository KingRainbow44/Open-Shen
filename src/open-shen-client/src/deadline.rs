//! A job on its own thread, waited for up to a deadline.

use std::io;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum DeadlineError {
    #[error("no worker thread ({0})")]
    Thread(io::Error),
    #[error("no answer within {0:?}")]
    Passed(Duration),
    #[error("the worker thread panicked")]
    Panicked,
}

/// Past `deadline` the job runs on, detached, and its result is dropped.
pub fn run<T: Send + 'static>(
    name: &str,
    deadline: Duration,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, DeadlineError> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // Ignored: the receiver is gone only once the deadline has passed.
            let _ = sender.send(job());
        })
        .map_err(DeadlineError::Thread)?;
    receiver.recv_timeout(deadline).map_err(|e| match e {
        RecvTimeoutError::Timeout => DeadlineError::Passed(deadline),
        // The sender drops while a panicking job unwinds.
        RecvTimeoutError::Disconnected => DeadlineError::Panicked,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_result_in_time_is_returned() {
        let result = run("test", Duration::from_secs(60), || 7);
        assert_eq!(result.unwrap(), 7);
    }

    #[test]
    fn a_job_still_running_at_the_deadline_is_reported_as_passed() {
        let (release, wait) = mpsc::channel::<()>();
        let deadline = Duration::from_millis(20);
        let result = run("test", deadline, move || wait.recv());
        assert!(matches!(result, Err(DeadlineError::Passed(passed)) if passed == deadline));
        drop(release);
    }

    #[test]
    fn a_panicking_job_is_reported_as_a_panic_not_as_the_deadline() {
        let result = run("test", Duration::from_secs(60), || -> u8 {
            panic!("job failed")
        });
        assert!(matches!(result, Err(DeadlineError::Panicked)));
    }
}
