//! What Mono's libraries want of C's and the sandbox's own library lacks.

use super::Ptr;
use std::ffi::c_int;
use std::ptr::{null_mut, write_bytes};

unsafe extern "C" {
    fn aligned_alloc(align: usize, size: usize) -> Ptr;
    fn free(at: Ptr);
    fn pread(file: c_int, to: Ptr, length: usize, at: i64) -> isize;
}

const PAGE: usize = 65536;
/// `MAP_FAILED`
const FAILED: Ptr = -1isize as Ptr;

/// A file in memory is a copy of it. (Mono takes its own memory in other ways.)
#[unsafe(no_mangle)]
unsafe extern "C" fn mmap(_at: Ptr, length: usize, _allowed: c_int, _flags: c_int, file: c_int, from: i64) -> Ptr {
    unsafe {
        let length = length.next_multiple_of(PAGE);
        let new = aligned_alloc(PAGE, length);
        if new.is_null() {
            return FAILED;
        }
        write_bytes(new.cast::<u8>(), 0, length);
        let mut done = 0;
        while file >= 0 && done < length {
            match pread(file, new.add(done), length - done, from + done as i64) {
                n @ 1.. => done += n as usize,
                _ => break,
            }
        }
        new
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn munmap(at: Ptr, _length: usize) -> c_int {
    unsafe { free(at) };
    0
}

/// There is one thread, so nobody waits for anybody, and memory cannot be guarded.
macro_rules! fine {
    ($($name:ident($($given:ident),*);)*) => {
        $(#[unsafe(no_mangle)] extern "C" fn $name($(_: $given),*) -> c_int { 0 })*
    };
}
fine! {
    sem_init(i32, i32, i32);
    sem_destroy(i32);
    sem_post(i32);
    sem_wait(i32);
    sem_trywait(i32);
    sem_timedwait(i32, i32);
    mprotect(i32, i32, i32);
}

/// Signals and the state of a thread that was stopped by one: there are none.
macro_rules! never {
    ($($name:ident($($given:ident),*);)*) => {
        $(#[unsafe(no_mangle)] extern "C" fn $name($(_: $given),*) { unreachable!(stringify!($name)) })*
    };
}
never! {
    mono_chain_signal_to_default_sigsegv_handler();
    mono_dump_native_crash_info(i32, i32, i32);
    mono_post_native_crash_handler(i32, i32, i32, i32);
    mono_runtime_setup_stat_profiler();
}

#[unsafe(no_mangle)]
extern "C" fn mono_arch_ip_from_context(_: i32) -> Ptr {
    null_mut()
}

#[unsafe(no_mangle)]
extern "C" fn mono_chain_signal(_: i32, _: i32, _: i32) -> c_int {
    0
}

#[unsafe(no_mangle)]
extern "C" fn mono_thread_state_init_from_handle(_: i32, _: i32, _: i32) -> c_int {
    0
}

/// Nobody looks up the names of computers here.
#[unsafe(no_mangle)]
extern "C" fn gai_strerror(_: c_int) -> *const std::ffi::c_char {
    c"no network".as_ptr()
}
