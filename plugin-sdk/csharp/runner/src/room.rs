//! Room for what the server hands over: the texts and lists that a call of its brings, or that it answers with. The plugin
//! makes .NET's values of them at once, so the same room serves for the next.

use std::alloc::{Layout, alloc};
use std::cell::UnsafeCell;

const OWN: usize = 64 << 10;

#[repr(align(16))]
struct Room {
    own: UnsafeCell<[u8; OWN]>,
    used: UnsafeCell<usize>,
    /// What did not fit, to be given back.
    large: UnsafeCell<Vec<(*mut u8, Layout)>>,
}

// (There is one thread.)
unsafe impl Sync for Room {}

static ROOM: Room = Room { own: UnsafeCell::new([0; OWN]), used: UnsafeCell::new(0), large: UnsafeCell::new(Vec::new()) };

/// The server asks for room. (It is the only one who asks with nothing old.)
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cabi_realloc(old: *mut u8, old_size: usize, align: usize, size: usize) -> *mut u8 {
    unsafe {
        let used = &mut *ROOM.used.get();
        let at = used.next_multiple_of(align);
        let new = if at + size <= OWN {
            *used = at + size;
            ROOM.own.get().cast::<u8>().add(at)
        } else {
            let layout = Layout::from_size_align(size.max(1), align).unwrap();
            let new = alloc(layout);
            assert!(!new.is_null(), "no memory left for what the server hands over");
            (*ROOM.large.get()).push((new, layout));
            new
        };
        new.copy_from_nonoverlapping(old, old_size.min(size));
        new
    }
}

/// What stands between .NET's calls for files, the clock and the like and those of a component keeps something for itself, twice
/// and for good. (Wasmtime's adapter for WASI; Flint puts it in between.)
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cabi_realloc_adapter(_old: *mut u8, _old_size: usize, align: usize, size: usize) -> *mut u8 {
    unsafe { alloc(Layout::from_size_align(size.max(1), align).unwrap()) }
}

/// What was handed over is not needed any more.
pub extern "C" fn release() {
    unsafe {
        *ROOM.used.get() = 0;
        for (at, layout) in (*ROOM.large.get()).drain(..) {
            std::alloc::dealloc(at, layout);
        }
    }
}
