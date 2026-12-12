//! `emit_listened` with a counting allocator, its own binary so the count sees nothing else.

use std::alloc::{GlobalAlloc, Layout, System};
use std::any::TypeId;
use std::cell::Cell;

use open_shen_ecs::prelude::*;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call goes to `System` unchanged; the count is a thread-local `Cell`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: the caller's layout contract is passed on as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `System.alloc` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[derive(Debug)]
struct Spawned(u32);
impl Event for Spawned {}

fn world(listeners: PluginListeners) -> World {
    let mut world = World::new();
    world.init_resource::<SignalQueue>();
    world.insert_resource(listeners);

    world
}

fn allocations() -> usize {
    ALLOCATIONS.with(Cell::get)
}

#[test]
fn an_unlistened_event_is_never_built_queued_or_allocated() {
    let mut world = world(PluginListeners::default());
    let mut built = false;

    let before = allocations();
    emit_listened(&mut world, || {
        built = true;
        Spawned(1)
    });
    let allocated = allocations() - before;

    assert!(!built);
    assert_eq!(allocated, 0);
    assert!(world.resource::<SignalQueue>().is_empty());
}

#[test]
fn a_world_without_listeners_queues_nothing() {
    let mut world = World::new();
    world.init_resource::<SignalQueue>();

    emit_listened(&mut world, || Spawned(1));

    assert!(world.resource::<SignalQueue>().is_empty());
}

#[test]
fn a_listened_event_is_queued() {
    let mut world = world(PluginListeners::new([], [TypeId::of::<Spawned>()]));

    emit_listened(&mut world, || Spawned(1));

    assert!(!world.resource::<SignalQueue>().is_empty());
}
