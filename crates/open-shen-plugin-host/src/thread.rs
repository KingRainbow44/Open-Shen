//! Thread instances: one per plugin per thread, lent to whichever world calls on that thread.

use std::num::NonZeroU32;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::instance::{Clock, PluginInstance};
use crate::plugin::LoadedPlugin;
use crate::wit::types::InstanceKind;

static NEXT_THREAD: AtomicU32 = AtomicU32::new(0);
/// Past the default call and start deadlines, so only a stuck host outlasts it.
const ASKER_WAIT: Duration = Duration::from_millis(100);

thread_local! {
    static NUMBER: u32 = NEXT_THREAD.fetch_add(1, Ordering::Relaxed);
}

/// A plugin's thread instances, by the number of the thread each belongs to.
#[derive(Default)]
pub(crate) struct ThreadSlots(Vec<Slot>);

struct Slot {
    thread: u32,
    /// None while it's lent out.
    instance: Option<Box<PluginInstance>>,
    /// The thread it's lent to while out: its own, or one answering its asker.
    borrower: u32,
}

enum Lend {
    Parked(Box<PluginInstance>),
    /// Out on the asking thread's own stack, so no wait brings it back.
    OnOurStack,
    /// Out on another thread.
    Away,
    Missing,
}

impl ThreadSlots {
    fn lend(&mut self, thread: u32, borrower: u32) -> Lend {
        let Some(slot) = self.0.iter_mut().find(|slot| slot.thread == thread) else {
            return Lend::Missing;
        };

        match slot.instance.take() {
            Some(instance) => {
                slot.borrower = borrower;
                Lend::Parked(instance)
            }
            None if slot.borrower == borrower => Lend::OnOurStack,
            None => Lend::Away,
        }
    }

    /// Drops every parked instance; each holds its plugin alive.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

/// A thread's instance of a plugin, lent for one call and parked again on drop.
pub struct ThreadInstance {
    thread: u32,
    instance: Option<Box<PluginInstance>>,
}

impl LoadedPlugin {
    /// Lends this thread's instance to a call of `world`.
    ///
    /// None while it's already on this thread's stack, or away past `asker_wait`.
    pub fn thread_instance(self: &Arc<Self>, clock: &Clock, world: u64) -> Option<ThreadInstance> {
        let thread = this_thread();
        let instance = match self.lend_waiting(thread) {
            Lend::Parked(instance) => instance,
            Lend::OnOurStack | Lend::Away => return None,
            Lend::Missing => {
                let slot = Slot { thread, instance: None, borrower: thread };
                self.threads().0.push(slot);
                Box::new(self.instance(InstanceKind::Thread(thread), clock.clone()))
            }
        };

        Some(ThreadInstance::lent(thread, instance, world))
    }

    /// Lends thread `thread`'s instance to answer its call in `world`, waiting while it's away.
    ///
    /// None once that instance is gone, since whatever awaited the answer went with it.
    pub fn asking_instance(&self, thread: u32, world: u64) -> Option<ThreadInstance> {
        match self.lend_waiting(thread) {
            Lend::Parked(instance) => Some(ThreadInstance::lent(thread, instance, world)),
            Lend::OnOurStack | Lend::Away | Lend::Missing => None,
        }
    }

    /// Thread `thread`'s instance for this thread, waiting while another thread has it.
    fn lend_waiting(&self, thread: u32) -> Lend {
        let borrower = this_thread();
        let (started, wait) = (Instant::now(), self.asker_wait());
        loop {
            match self.threads().lend(thread, borrower) {
                Lend::Away if started.elapsed() < wait => thread::yield_now(),
                lent => return lent,
            }
        }
    }

    /// The operator's longer deadline stretches the wait, since a call may run that long.
    fn asker_wait(&self) -> Duration {
        let deadline_ms = self.config().deadline_ms.map_or(0, NonZeroU32::get);
        ASKER_WAIT.max(Duration::from_millis(deadline_ms.into()))
    }
}

/// The number this thread's instances go by.
fn this_thread() -> u32 {
    NUMBER.with(|number| *number)
}

impl ThreadInstance {
    fn lent(thread: u32, mut instance: Box<PluginInstance>, world: u64) -> Self {
        instance.serve(world);

        Self { thread, instance: Some(instance) }
    }

    /// Drops the instance instead of parking it, so the thread's next call makes a fresh one.
    pub fn discard(mut self) {
        let Some(instance) = self.instance.take() else {
            return;
        };

        let thread = self.thread;
        instance
            .plugin()
            .threads()
            .0
            .retain(|slot| slot.thread != thread);
    }
}

impl Drop for ThreadInstance {
    fn drop(&mut self) {
        let Some(instance) = self.instance.take() else {
            return;
        };

        let plugin = Arc::clone(instance.plugin());
        let mut slots = plugin.threads();
        // If the host dropped already, its slots are gone and the instance goes with them.
        if let Some(slot) = slots.0.iter_mut().find(|slot| slot.thread == self.thread) {
            slot.instance = Some(instance);
        }
    }
}

impl Deref for ThreadInstance {
    type Target = PluginInstance;

    fn deref(&self) -> &PluginInstance {
        self.instance
            .as_ref()
            .expect("only `discard` and `drop` take it")
    }
}

impl DerefMut for ThreadInstance {
    fn deref_mut(&mut self) -> &mut PluginInstance {
        self.instance
            .as_mut()
            .expect("only `discard` and `drop` take it")
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;
    use crate::testing::{Loaded, clock};
    use crate::wit::host::Host as _;
    use crate::wit::storage::Host as _;

    fn address(instance: &ThreadInstance) -> *const PluginInstance {
        ptr::from_ref(&**instance)
    }

    #[test]
    fn two_worlds_on_one_thread_share_its_instance_and_each_is_named_on_its_call() {
        let loaded = Loaded::new("thread-shared", "noop", &[]);
        let context = |world: u64| {
            let mut instance = loaded.plugin().thread_instance(&clock(), world).unwrap();
            let context = instance.call(|_, store| Ok(store.data_mut().context()));

            (address(&instance), context.unwrap())
        };

        let (first, in_first) = context(1);
        let (second, in_second) = context(2);

        assert!(ptr::eq(first, second));
        assert_eq!(in_first.world, Some(1));
        assert_eq!(in_second.world, Some(2));
        assert!(matches!(in_second.instance, InstanceKind::Thread(_)));
    }

    #[test]
    fn world_local_rows_keep_two_worlds_on_one_thread_apart() {
        let loaded = Loaded::new("thread-world-local", "noop", &[]);
        let set = |world: u64, value: u8| {
            let mut instance = loaded.plugin().thread_instance(&clock(), world).unwrap();
            instance
                .call(|_, store| Ok(store.data_mut().world_set("hits".into(), Some(vec![value]))))
        };
        let get = |world: u64| {
            let mut instance = loaded.plugin().thread_instance(&clock(), world).unwrap();
            let read = instance.call(|_, store| Ok(store.data_mut().world_get("hits".into())));
            read.unwrap().unwrap()
        };

        assert!(matches!(set(1, 3), Ok(Ok(()))));
        assert!(matches!(set(2, 4), Ok(Ok(()))));

        assert_eq!(get(1), Some(vec![3]));
        assert_eq!(get(2), Some(vec![4]));
    }

    #[test]
    fn an_instance_out_for_a_call_is_not_lent_again() {
        let loaded = Loaded::new("thread-busy", "noop", &[]);
        let outer = loaded.plugin().thread_instance(&clock(), 1);

        assert!(outer.is_some());
        assert!(loaded.plugin().thread_instance(&clock(), 2).is_none());
        drop(outer);
        assert!(loaded.plugin().thread_instance(&clock(), 2).is_some());
    }

    #[test]
    fn an_instance_away_is_waited_for_as_long_as_the_operators_longer_deadline() {
        let at_default = Loaded::with("thread-wait-default", "noop", &[], |operator| {
            operator.deadline_ms = None;
        });
        let slow = Loaded::with("thread-wait-slow", "noop", &[], |operator| {
            operator.deadline_ms = NonZeroU32::new(500);
        });

        assert_eq!(at_default.plugin().asker_wait(), ASKER_WAIT);
        assert_eq!(slow.plugin().asker_wait(), Duration::from_millis(500));
    }

    #[test]
    fn a_discarded_instance_is_made_again_on_the_next_call() {
        let loaded = Loaded::new("thread-discard", "noop", &[]);
        let mut instance = loaded.plugin().thread_instance(&clock(), 1).unwrap();
        instance.call(|_, _| Ok(())).unwrap();
        instance.discard();

        let fresh = loaded.plugin().thread_instance(&clock(), 1).unwrap();

        assert!(!fresh.is_live());
    }

    #[test]
    fn another_thread_gets_an_instance_of_its_own() {
        let loaded = Loaded::new("thread-own", "noop", &[]);
        let here = loaded.plugin().thread_instance(&clock(), 1).unwrap().kind();

        let plugin = Arc::clone(loaded.plugin());
        let there = std::thread::spawn(move || plugin.thread_instance(&clock(), 1).unwrap().kind());
        let there = there.join().unwrap();

        assert!(matches!(here, InstanceKind::Thread(_)));
        assert_ne!(format!("{here:?}"), format!("{there:?}"));
    }

    #[test]
    fn an_answer_on_another_thread_reaches_the_instance_that_asked() {
        let loaded = Loaded::new("thread-asker", "noop", &[]);
        let mut asking = loaded.plugin().thread_instance(&clock(), 1).unwrap();
        asking.call(|_, _| Ok(())).unwrap();
        let (asked, thread) = (address(&asking), this_thread());
        drop(asking);

        let plugin = Arc::clone(loaded.plugin());
        let answered = std::thread::spawn(move || {
            let instance = plugin.asking_instance(thread, 2).unwrap();
            (address(&instance) as usize, instance.is_live())
        });
        let (answered, live) = answered.join().unwrap();

        assert_eq!(answered, asked as usize);
        assert!(live);
    }

    #[test]
    fn a_call_waits_while_its_threads_instance_answers_on_another_thread() {
        let loaded = Loaded::new("thread-lent-away", "noop", &[]);
        let mut asking = loaded.plugin().thread_instance(&clock(), 1).unwrap();
        asking.call(|_, _| Ok(())).unwrap();
        let (asked, thread) = (address(&asking), this_thread());
        drop(asking);

        let plugin = Arc::clone(loaded.plugin());
        let (lent, lent_rx) = std::sync::mpsc::channel();
        let answering = std::thread::spawn(move || {
            let instance = plugin.asking_instance(thread, 2).unwrap();
            lent.send(()).unwrap();
            std::thread::sleep(ASKER_WAIT / 10);
            drop(instance);
        });
        lent_rx.recv().unwrap();

        let called = loaded.plugin().thread_instance(&clock(), 1);
        answering.join().unwrap();

        let called = called.expect("the call waited for its instance to come back");
        assert!(ptr::eq(address(&called), asked));
    }

    #[test]
    fn an_answer_to_an_asker_out_on_this_thread_gives_up_at_once() {
        let loaded = Loaded::new("thread-asker-out", "noop", &[]);
        let _asking = loaded.plugin().thread_instance(&clock(), 1).unwrap();
        let started = Instant::now();

        let answered = loaded.plugin().asking_instance(this_thread(), 2);

        assert!(answered.is_none());
        assert!(started.elapsed() < ASKER_WAIT);
    }

    #[test]
    fn an_answer_for_a_discarded_or_unknown_asker_finds_none() {
        let loaded = Loaded::new("thread-asker-gone", "noop", &[]);
        let asking = loaded.plugin().thread_instance(&clock(), 1).unwrap();
        let thread = this_thread();
        asking.discard();

        assert!(loaded.plugin().asking_instance(thread, 1).is_none());
        assert!(loaded.plugin().asking_instance(u32::MAX, 1).is_none());
    }
}
