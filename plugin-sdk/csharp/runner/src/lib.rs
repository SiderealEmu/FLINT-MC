//! Runs plugins in C#: starts .NET's own runtime in the plugin's sandbox (Mono, whose interpreter needs no code to be made
//! as it runs), gives it the plugin's assemblies, and brings calls over between the server and `Flint.Entry` (`../sdk`).
//!
//! It knows nothing of the plugin API. `../tool` adds to a copy of it what the server calls and what the plugin calls, the
//! assemblies and the text of the API, and gives [`flint_call`] and [`flint_files`] what they do.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};

mod libc;
mod room;

include!(concat!(env!("OUT_DIR"), "/native.rs"));

type Ptr = *mut c_void;
type Text = *const c_char;
/// What a called function is given, as Mono's interpreter keeps it.
pub enum Given {}
type Caller = unsafe extern "C" fn(*const (), *mut Given);

unsafe extern "C" {
    fn mono_wasm_interp_method_args_get_iarg(with: *mut Given, i: c_int) -> i32;
    fn mono_wasm_interp_method_args_get_larg(with: *mut Given, i: c_int) -> i64;
    fn mono_wasm_interp_method_args_get_darg(with: *mut Given, i: c_int) -> f64;
    fn mono_wasm_interp_method_args_get_farg(with: *mut Given, i: c_int) -> f32;
    fn mono_wasm_interp_method_args_get_retval(with: *mut Given) -> Ptr;
    fn mono_wasm_install_interp_to_native_callback(find: unsafe extern "C" fn(Text) -> Ptr);
    fn mono_wasm_install_get_native_to_interp_tramp(find: unsafe extern "C" fn(Ptr, Ptr) -> Ptr);
    fn mono_dl_fallback_register(
        load: unsafe extern "C" fn(Text, c_int, *mut Text, Ptr) -> Ptr,
        find: unsafe extern "C" fn(Ptr, Text, *mut Text, Ptr) -> Ptr,
        close: Ptr,
        with: Ptr,
    ) -> Ptr;
    fn mono_jit_set_aot_mode(mode: c_int);
    fn mono_icall_table_init();
    fn mono_ee_interp_init(options: Text);
    fn mono_marshal_ilgen_init();
    fn mono_method_builder_ilgen_init();
    fn mono_sgen_mono_ilgen_init();
    fn mono_gc_params_set(settings: Text);
    fn mono_trace_init();
    fn mono_trace_set_log_handler(say: unsafe extern "C" fn(Text, Text, Text, c_int, Ptr), with: Ptr);
    fn mono_debug_init(format: c_int);
    fn mono_jit_init_version(name: Text, version: Text) -> Ptr;
    fn mono_thread_current() -> Ptr;
    fn mono_thread_set_main(thread: Ptr);
    fn monovm_initialize(count: c_int, names: *const Text, values: *const Text) -> c_int;
    fn mono_bundled_resources_add_assembly_resource(id: Text, name: Text, data: *const u8, length: u32, free: unsafe extern "C" fn(Ptr, Ptr), with: Ptr);
    fn mono_bundled_resources_add_assembly_symbol_resource(id: Text, data: *const u8, length: u32, free: unsafe extern "C" fn(Ptr, Ptr), with: Ptr);
    fn mono_assembly_name_new(name: Text) -> Ptr;
    fn mono_assembly_load(name: Ptr, folder: Text, status: *mut c_int) -> Ptr;
    fn mono_assembly_get_image(assembly: Ptr) -> Ptr;
    fn mono_class_from_name(image: Ptr, space: Text, name: Text) -> Ptr;
    fn mono_class_get_method_from_name(class: Ptr, name: Text, takes: c_int) -> Ptr;
    fn mono_runtime_invoke(method: Ptr, this: Ptr, given: *mut Ptr, thrown: *mut Ptr) -> Ptr;
    fn mono_print_unhandled_exception(thrown: Ptr);
    fn mono_add_internal_call(name: Text, function: Ptr);
    fn mono_domain_get() -> Ptr;
    fn mono_string_new_utf16(domain: Ptr, text: *const u16, length: i32) -> Ptr;
}

/// `MONO_AOT_MODE_INTERP_ONLY`
const INTERPRETER: c_int = 8;
/// `MONO_DEBUG_FORMAT_MONO`: places in the code are told by files and lines.
const LINES: c_int = 1;

// ----- what the server calls -----

/// Room for the numbers that a function of the server's or the plugin's takes, 8 bytes each. The first is also what it
/// gives back.
static mut NUMBERS: [i64; 20] = [0; 20];

/// Called once, before all else. (Whoever calls the constructors keeps the linker from doing that at every call.) The plugin's
/// file has it as `_initialize`, unless the Rust that made this brought such a function itself, as newer ones do.
#[unsafe(no_mangle)]
pub extern "C" fn flint_initialize() {
    unsafe extern "C" {
        fn __wasm_call_ctors();
    }
    unsafe { __wasm_call_ctors() }
}

#[unsafe(no_mangle)]
pub extern "C" fn flint_numbers() -> *mut i64 {
    &raw mut NUMBERS as *mut i64
}

/// The server calls the plugin's function with this number, whose arguments are at `numbers`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flint_called(mut which: i32, numbers: *mut i64) {
    static mut CALL: Ptr = null_mut();
    unsafe {
        if CALL.is_null() {
            CALL = start();
        }
        let (mut numbers, mut thrown) = (numbers as i32, null_mut());
        let mut given = [&raw mut which as Ptr, &raw mut numbers as Ptr];
        mono_runtime_invoke(CALL, null_mut(), given.as_mut_ptr(), &mut thrown);
        // (`Flint.Entry` catches everything. What comes here, the runtime cannot go on after.)
        if !thrown.is_null() {
            mono_print_unhandled_exception(thrown);
            std::process::abort();
        }
    }
}

/// Calls the server's function with this number. (What it does is added by `../tool`.)
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn flint_call(which: i32, numbers: *mut i64) {
    std::hint::black_box((which, numbers));
}

/// Where the plugin's assemblies are: how many, and of each where its name and its content begin and how long that is,
/// counted from there. (`../tool` adds them.)
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn flint_files() -> *const u32 {
    std::hint::black_box(null())
}

// ----- the runtime -----

fn c(text: &str) -> Text {
    CString::new(text).unwrap().into_raw()
}

/// Starts .NET. Returns the method that hears all the server's calls.
unsafe fn start() -> Ptr {
    let settings = [
        ("APP_CONTEXT_BASE_DIRECTORY", "/"),
        ("RUNTIME_IDENTIFIER", "wasi-wasm"),
        // (What languages and time zones there are would be 2 MB more.)
        ("System.Globalization.Invariant", "true"),
        ("System.TimeZoneInfo.Invariant", "true"),
        ("System.Diagnostics.StackTrace.IsSupported", "true"),
    ];
    let (names, values): (Vec<Text>, Vec<Text>) = settings.iter().map(|&(name, value)| (c(name), c(value))).unzip();
    unsafe {
        monovm_initialize(names.len() as c_int, names.as_ptr(), values.as_ptr());
        let files = flint_files();
        let at = |offset: u32| files.cast::<u8>().add(offset as usize);
        for file in std::slice::from_raw_parts(files.add(1).cast::<[u32; 3]>(), *files as usize) {
            let [name, content, length] = *file;
            let id = at(name).cast();
            let name = CStr::from_ptr(id).to_str().unwrap();
            if let Some(of) = name.strip_suffix(".pdb") {
                mono_bundled_resources_add_assembly_symbol_resource(c(&format!("{of}.dll")), at(content), length, keep, null_mut());
            } else {
                mono_bundled_resources_add_assembly_resource(id, id, at(content), length, keep, null_mut());
            }
        }
        mono_dl_fallback_register(library, function, null_mut(), null_mut());
        mono_wasm_install_get_native_to_interp_tramp(from_outside);
        mono_wasm_install_interp_to_native_callback(caller_of);
        mono_jit_set_aot_mode(INTERPRETER);
        mono_icall_table_init();
        mono_ee_interp_init(c"".as_ptr());
        mono_marshal_ilgen_init();
        mono_method_builder_ilgen_init();
        mono_sgen_mono_ilgen_init();
        mono_trace_init();
        mono_trace_set_log_handler(say, null_mut());
        mono_debug_init(LINES);
        if let Some(heap) = for_objects() {
            mono_gc_params_set(c(&format!("max-heap-size={heap}")));
        }
        mono_jit_init_version(c"flint".as_ptr(), null());
        mono_thread_set_main(mono_thread_current());
        mono_add_internal_call(c"Flint.Host::Call".as_ptr(), flint_call as Ptr);
        mono_add_internal_call(c"Flint.Host::Text".as_ptr(), text as Ptr);
        mono_add_internal_call(c"Flint.Host::Utf8".as_ptr(), utf8 as Ptr);
        mono_add_internal_call(c"Flint.Host::Release".as_ptr(), room::release as Ptr);
        mono_add_internal_call(c"Flint.Host::Wake".as_ptr(), to_wake as Ptr);
        mono_add_internal_call(c"Flint.Host::Main".as_ptr(), main as Ptr);

        let mut status = 0;
        let assembly = mono_assembly_load(mono_assembly_name_new(c"Flint.Plugin".as_ptr()), null(), &mut status);
        assert!(!assembly.is_null(), "the plugin's file has no Flint.Plugin.dll ({status})");
        let class = mono_class_from_name(mono_assembly_get_image(assembly), c"Flint".as_ptr(), c"Entry".as_ptr());
        assert!(!class.is_null(), "Flint.Plugin.dll has no Flint.Entry");
        let method = mono_class_get_method_from_name(class, c"Call".as_ptr(), 2);
        assert!(!method.is_null(), "Flint.Entry has no Call");
        method
    }
}

/// How many bytes of the memory that the server lets the plugin have are for .NET's objects. When those are full, whoever
/// wants a large one more is told so with an `OutOfMemoryException`, which a plugin can live with. When the memory itself is
/// full, Mono may be in the middle of tidying up, and ends. (An older server does not say how much memory there is.)
fn for_objects() -> Option<usize> {
    const PAGE: usize = 65536;
    /// What Mono needs besides: some 10 MB for itself from the start, and the rest while it works.
    const BESIDES: usize = 16 << 20;
    /// Mono takes no less: four times what it has for new objects.
    const LEAST: usize = 16 << 20;
    let all: usize = std::env::var("FLINT_MAX_MEMORY").ok()?.parse().ok()?;
    let left = all.checked_sub(core::arch::wasm32::memory_size(0) * PAGE + BESIDES)?;
    (left >= LEAST).then_some(left / PAGE * PAGE)
}

unsafe extern "C" fn keep(_: Ptr, _: Ptr) {}

/// What Mono finds wrong is printed, which goes to the server's log. After some of it Mono cannot go on, and leaves it to
/// whoever listens to end the program: it would stand still for good.
unsafe extern "C" fn say(_domain: Text, _level: Text, message: Text, fatal: c_int, _with: Ptr) {
    if !message.is_null() {
        println!("{}", unsafe { CStr::from_ptr(message) }.to_string_lossy().trim());
    }
    if fatal != 0 {
        std::process::abort();
    }
}

/// .NET's classes ask for libraries of the system.
unsafe extern "C" fn library(name: Text, _flags: c_int, _error: *mut Text, _with: Ptr) -> Ptr {
    let known = [c"libSystem.Native", CLOCK, c"wasi:io/poll@0.2.0"];
    let which = if name.is_null() { None } else { known.iter().position(|k| *k == unsafe { CStr::from_ptr(name) }) };
    which.map_or(0, |i| i + 1) as Ptr
}

unsafe extern "C" fn function(_library: Ptr, name: Text, _error: *mut Text, _with: Ptr) -> Ptr {
    match unsafe { CStr::from_ptr(name) }.to_str().unwrap_or("") {
        "subscribe-duration" => wake as Ptr,
        "[resource-drop]pollable" => forget as Ptr,
        name => NATIVE.binary_search_by_key(&name, |f| f.0).map_or(null_mut(), |i| NATIVE[i].1 as Ptr),
    }
}

/// Where .NET asks to be woken. (`Task.Delay` and the like. The names are those of a component's imports.)
const CLOCK: &CStr = c"wasi:clocks/monotonic-clock@0.2.0";
/// In how many nanoseconds that is to be, if it asked for it. `Flint.Elsewhere` sees to it.
static mut WAKE: i64 = -1;

unsafe extern "C" fn wake(after: i64) -> i32 {
    unsafe { WAKE = after };
    1
}

unsafe extern "C" fn forget(_: i32) {}

unsafe extern "C" fn to_wake() -> *mut i64 {
    &raw mut WAKE
}

unsafe extern "C" fn caller_of(kind: Text) -> Ptr {
    let kind = unsafe { CStr::from_ptr(kind) };
    match caller(kind.to_bytes()) {
        Some(call) => call as Ptr,
        None => panic!("nothing calls functions of the kind {kind:?}"),
    }
}

/// Methods that code outside .NET is to call: there is none.
unsafe extern "C" fn from_outside(_method: Ptr, _with: Ptr) -> Ptr {
    null_mut()
}

// ----- what `Flint.Host` asks for -----

/// A text of the server's as one of .NET's.
unsafe extern "C" fn text(at: *const u8, length: i32) -> Ptr {
    let bytes = if length == 0 { &[] } else { unsafe { std::slice::from_raw_parts(at, length as usize) } };
    let mut own = [0u16; 256];
    if bytes.len() <= own.len() && bytes.is_ascii() {
        own.iter_mut().zip(bytes).for_each(|(to, &from)| *to = from as u16);
        return unsafe { mono_string_new_utf16(mono_domain_get(), own.as_ptr(), length) };
    }
    let wide: Vec<u16> = String::from_utf8_lossy(bytes).encode_utf16().collect();
    unsafe { mono_string_new_utf16(mono_domain_get(), wide.as_ptr(), wide.len() as i32) }
}

/// The name of the plugin's own assembly, the first of the files.
unsafe extern "C" fn main() -> Ptr {
    unsafe {
        let files = flint_files();
        let name = CStr::from_ptr(files.cast::<u8>().add(*files.add(1) as usize).cast()).to_bytes();
        text(name.as_ptr(), name.len() as i32 - ".dll".len() as i32)
    }
}

/// Writes a text of .NET's as the server wants it, for which there have to be 3 bytes for each of its characters.
/// Returns how many it took.
unsafe extern "C" fn utf8(text: *const u16, length: i32, to: *mut u8) -> i32 {
    let all = if length == 0 { &[] } else { unsafe { std::slice::from_raw_parts(text, length as usize) } };
    let mut n = 0;
    for c in char::decode_utf16(all.iter().copied()) {
        let mut four = [0; 4];
        // (Half a character is none.)
        let part = c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut four).as_bytes();
        unsafe { to.add(n).copy_from_nonoverlapping(part.as_ptr(), part.len()) };
        n += part.len();
    }
    n as i32
}
