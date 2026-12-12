use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::instance::{Clock, Fault, FaultKind, PluginInstance};
use crate::plugin::LoadedPlugin;
use crate::wit::host::TimerRepeat;
use crate::wit::messages::Message;
use crate::wit::types::InstanceKind;

/// Jobs that may wait for a plugin's service thread before posts are refused.
pub(crate) const SERVICE_QUEUE: usize = 1024;
const MAX_TIMERS: usize = 256;
const ONCE_FLOOR: Duration = Duration::from_millis(1);
/// So `MAX_TIMERS` repeating timers can't keep a world or a service thread busy.
pub(crate) const REPEAT_FLOOR: Duration = Duration::from_millis(50);
/// Past this, a start stuck in host code fails its load instead of the server's startup.
const START_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) enum ServiceJob {
    Message(Message),
    Run(Box<dyn FnOnce(&mut PluginInstance) + Send>),
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the plugin's service thread has stopped or its queue is full")]
pub struct ServiceStopped;

/// A plugin's service instance, on its own thread, stopped and joined on drop.
pub struct ServiceHandle {
    jobs: SyncSender<ServiceJob>,
    thread: Option<JoinHandle<()>>,
}

impl ServiceHandle {
    /// Returns once the service instance has run `init`.
    ///
    /// A fault there fails the spawn.
    pub(crate) fn spawn(plugin: Arc<LoadedPlugin>, clock: Clock) -> Result<Self, Fault> {
        let (jobs, inbox) = mpsc::sync_channel(SERVICE_QUEUE);
        plugin.set_service(jobs.clone());

        let (started_tx, started_rx) = mpsc::channel();
        let name = format!("plugin-{}", plugin.id());
        let thread = thread::Builder::new()
            .name(name)
            .spawn(move || {
                let mut instance = PluginInstance::new(plugin, InstanceKind::Service, clock);
                let started = instance.start();
                let ready = started.is_ok();
                let _ = started_tx.send(started);
                if ready {
                    serve(instance, inbox);
                }
            })
            .map_err(|error| Fault { kind: FaultKind::Create, detail: error.to_string() })?;

        let started = match started_rx.recv_timeout(START_TIMEOUT) {
            Ok(started) => started,
            Err(RecvTimeoutError::Timeout) => {
                let detail = format!("`init` gave no answer in {START_TIMEOUT:?}");
                return Err(Fault { kind: FaultKind::Deadline, detail });
            }
            Err(RecvTimeoutError::Disconnected) => Err(Fault {
                kind: FaultKind::Trap,
                detail: "the service thread panicked".into(),
            }),
        };
        if let Err(fault) = started {
            let _ = thread.join();
            return Err(fault);
        }

        Ok(Self { jobs, thread: Some(thread) })
    }

    /// Runs `job` on the service thread, after the jobs already queued.
    pub fn run(
        &self,
        job: impl FnOnce(&mut PluginInstance) + Send + 'static,
    ) -> Result<(), ServiceStopped> {
        self.jobs
            .try_send(ServiceJob::Run(Box::new(job)))
            .map_err(|_| ServiceStopped)
    }
}

impl Drop for ServiceHandle {
    fn drop(&mut self) {
        let _ = self.jobs.send(ServiceJob::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A full queue and a stopped thread both refuse the post.
pub(crate) fn post(jobs: &SyncSender<ServiceJob>, job: ServiceJob) -> Result<(), PostError> {
    match jobs.try_send(job) {
        Ok(()) => Ok(()),
        Err(TrySendError::Full(_)) => Err(PostError::Full),
        Err(TrySendError::Disconnected(_)) => Err(PostError::Stopped),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PostError {
    Full,
    Stopped,
}

/// Faults are logged and counted inside the instance, so the loop only keeps going.
fn serve(mut instance: PluginInstance, inbox: Receiver<ServiceJob>) {
    loop {
        let next_timer = instance
            .state_mut()
            .and_then(|state| state.timers.next_due());
        let job = match next_timer {
            Some(due) => match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match inbox.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            },
        };

        match job {
            Some(ServiceJob::Stop) => return,
            Some(ServiceJob::Message(message)) => {
                let _ = instance.on_message(&message);
            }
            Some(ServiceJob::Run(job)) => job(&mut instance),
            None => {}
        }

        fire_due_timers(&mut instance);
    }
}

fn fire_due_timers(instance: &mut PluginInstance) {
    let now = Instant::now();
    let due = match instance.state_mut() {
        Some(state) => state.timers.take_due(now),
        None => return,
    };
    for timer in due {
        let _ = instance.on_timer(timer.id, timer.tag);
    }
}

/// A service instance's timers, which go with the instance when a fault drops it.
#[derive(Debug, Default)]
pub(crate) struct Timers {
    last_id: u64,
    live: Vec<Timer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Timer {
    pub(crate) id: u64,
    pub(crate) tag: u64,
    due: Instant,
    every: Option<Duration>,
}

impl Timers {
    /// None when the instance already has `MAX_TIMERS` live.
    pub(crate) fn set(
        &mut self,
        now: Instant,
        delay: Duration,
        repeat: TimerRepeat,
        tag: u64,
    ) -> Option<u64> {
        if self.live.len() >= MAX_TIMERS {
            return None;
        }

        let every = match repeat {
            TimerRepeat::Once => None,
            TimerRepeat::Every => Some(delay),
        };
        self.last_id += 1;
        self.live
            .push(Timer { id: self.last_id, tag, due: now + delay, every });

        Some(self.last_id)
    }

    pub(crate) fn cancel(&mut self, id: u64) {
        self.live.retain(|timer| timer.id != id);
    }

    pub(crate) fn next_due(&self) -> Option<Instant> {
        self.live.iter().map(|timer| timer.due).min()
    }

    /// Removes the due timers, earliest first, and puts repeating ones back.
    pub(crate) fn take_due(&mut self, now: Instant) -> Vec<Timer> {
        let mut due: Vec<Timer> = self.live.extract_if(.., |timer| timer.due <= now).collect();
        due.sort_by_key(|timer| timer.due);

        for timer in &due {
            if let Some(every) = timer.every {
                self.live.push(Timer { due: timer.due + every, ..*timer });
            }
        }

        due
    }
}

/// `delay_ms` raised to the floor of its kind of timer, for every instance kind.
pub fn timer_delay(delay_ms: u64, repeat: TimerRepeat) -> Duration {
    let floor = match repeat {
        TimerRepeat::Once => ONCE_FLOOR,
        TimerRepeat::Every => REPEAT_FLOOR,
    };

    Duration::from_millis(delay_ms).max(floor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn due_timers_fire_earliest_first_and_a_once_timer_fires_once() {
        let start = Instant::now();
        let mut timers = Timers::default();
        let late = timers.set(start, ms(20), TimerRepeat::Once, 2).unwrap();
        let early = timers.set(start, ms(10), TimerRepeat::Once, 1).unwrap();
        assert_eq!(timers.next_due(), Some(start + ms(10)));

        assert!(timers.take_due(start + ms(5)).is_empty());
        let fired: Vec<_> = timers
            .take_due(start + ms(20))
            .iter()
            .map(|timer| timer.id)
            .collect();
        assert_eq!(fired, [early, late]);
        assert_eq!(timers.next_due(), None);
    }

    #[test]
    fn a_repeating_timer_comes_back_until_cancelled() {
        let start = Instant::now();
        let mut timers = Timers::default();
        let id = timers.set(start, ms(10), TimerRepeat::Every, 7).unwrap();

        assert_eq!(timers.take_due(start + ms(10)).len(), 1);
        assert_eq!(timers.next_due(), Some(start + ms(20)));

        timers.cancel(id);
        assert_eq!(timers.next_due(), None);
    }

    #[test]
    fn an_instance_holds_at_most_256_timers() {
        let start = Instant::now();
        let mut timers = Timers::default();
        for _ in 0..MAX_TIMERS {
            assert!(timers.set(start, ms(1), TimerRepeat::Once, 0).is_some());
        }
        assert_eq!(timers.set(start, ms(1), TimerRepeat::Once, 0), None);
    }

    #[test]
    fn a_timer_waits_at_least_the_floor_of_its_kind() {
        assert_eq!(timer_delay(0, TimerRepeat::Once), ONCE_FLOOR);
        assert_eq!(timer_delay(1, TimerRepeat::Every), REPEAT_FLOOR);
        assert_eq!(timer_delay(80, TimerRepeat::Every), ms(80));
    }
}
