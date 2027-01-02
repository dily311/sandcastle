//! Boa's buffer hook only covers ArrayBuffers. Account for ordinary strings,
//! collections, parser allocations and GC objects on the isolated JS thread
//! as well. Never fail or unwind inside GlobalAlloc (Rust aborts on OOM).
//! The VM checks the high-water mark at cooperative suspension points.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

const LIMIT: usize = 8 * 1024 * 1024;
const EXCEEDED: usize = usize::MAX;

thread_local! {
    static LIVE: Cell<Option<usize>> = const { Cell::new(None) };
}

pub(super) fn start() {
    LIVE.set(Some(0));
}

pub(super) fn exceeded() -> bool {
    LIVE.get() == Some(EXCEEDED)
}

#[cfg(feature = "heap-probe")]
thread_local! {static PROBE:Cell<Option<(usize,usize)>>=const{Cell::new(None)};}

/// Test-only synchronous high-water measurement, independent of JS limits.
#[cfg(feature = "heap-probe")]
pub fn measure_thread_heap<T>(initial: usize, work: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PROBE.set(None);
        }
    }
    let _reset = Reset;
    PROBE.set(Some((initial, initial)));
    let result = work();
    (result, PROBE.get().unwrap_or_default().1)
}
fn resize(old: usize, new: usize) {
    #[cfg(feature = "heap-probe")]
    let _ = PROBE.try_with(|slot| {
        if let Some((live, peak)) = slot.get() {
            let live = live.saturating_sub(old).saturating_add(new);
            slot.set(Some((live, peak.max(live))));
        }
    });
    let _ = LIVE.try_with(|live| {
        if let Some(bytes) = live.get().filter(|b| *b != EXCEEDED) {
            let next = bytes.saturating_sub(old).saturating_add(new);
            live.set(Some(if next > LIMIT { EXCEEDED } else { next }));
        }
    });
}

#[global_allocator]
static ALLOCATOR: MeteredSystem = MeteredSystem;

struct MeteredSystem;

// SAFETY: This wrapper passes the original layouts, pointers and sizes
// unchanged to System. The counter uses only non-allocating, non-dropping TLS.
unsafe impl GlobalAlloc for MeteredSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        resize(0, layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        resize(0, layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        resize(layout.size(), 0);
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        resize(layout.size(), size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}
