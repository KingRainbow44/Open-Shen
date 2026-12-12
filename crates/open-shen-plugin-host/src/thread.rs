//! Thread instances: one per plugin per thread, lent to whichever world calls on that thread.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::instance::{Clock, PluginInstance};
use crate::plugin::LoadedPlugin;
use crate::wit::types::InstanceKind;

static NEXT_THREAD: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static NUMBER: u32 = NEXT_THREAD.fetch_add(1, Ordering::Relaxed);
    static PARKED: RefCell<Vec<Parked>> = const { RefCell::new(Vec::new()) };
}

/// A plugin's instance on this thread, none while it is lent out.
struct Parked {
    plugin: Arc<LoadedPlugin>,
    instance: Option<Box<PluginInstance>>,
}

/// This thread's instance of a plugin, lent for one call and parked again on drop.
pub struct ThreadInstance {
    instance: Option<Box<PluginInstance>>,
}

impl LoadedPlugin {
    /// Lends this thread's instance to a call of `world`; None while it is already out.
    pub fn thread_instance(self: &Arc<Self>, clock: &Clock, world: u64) -> Option<ThreadInstance> {
        let mut instance = PARKED.with_borrow_mut(|parked| lend(parked, self, clock))?;
        instance.serve(world);

        Some(ThreadInstance { instance: Some(instance) })
    }
}

fn lend(
    parked: &mut Vec<Parked>,
    plugin: &Arc<LoadedPlugin>,
    clock: &Clock,
) -> Option<Box<PluginInstance>> {
    if let Some(slot) = parked
        .iter_mut()
        .find(|slot| Arc::ptr_eq(&slot.plugin, plugin))
    {
        return slot.instance.take();
    }

    let kind = InstanceKind::Thread(NUMBER.with(|number| *number));
    parked.push(Parked { plugin: Arc::clone(plugin), instance: None });

    Some(Box::new(plugin.instance(kind, clock.clone())))
}

impl ThreadInstance {
    /// Drops the instance instead of parking it, so the thread's next call makes a fresh one.
    pub fn discard(mut self) {
        let Some(instance) = self.instance.take() else {
            return;
        };

        let _ = PARKED.try_with(|parked| {
            let mut parked = parked.borrow_mut();
            parked.retain(|slot| !Arc::ptr_eq(&slot.plugin, instance.plugin()));
        });
    }
}

impl Drop for ThreadInstance {
    fn drop(&mut self) {
        let Some(instance) = self.instance.take() else {
            return;
        };

        let _ = PARKED.try_with(|parked| {
            let mut parked = parked.borrow_mut();
            let slot = parked
                .iter_mut()
                .find(|slot| Arc::ptr_eq(&slot.plugin, instance.plugin()));
            if let Some(slot) = slot {
                slot.instance = Some(instance);
            }
        });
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
}
