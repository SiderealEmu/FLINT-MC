//! Plugins written in Java or Kotlin (`plugin-sdk/java`).
//!
//! TeaVM turns them into WebAssembly, but not into a component: what it makes is a module that asks
//! a browser's JavaScript for its memory, the clock and `Math`. Here such a module becomes a
//! component like every other plugin. Its memory is its own, the little it needs of the machine is an
//! interface of numbers (`RUNTIME`), and the plugin API it was built for is in the file as text (the
//! section `flint-wit`, which the SDK's build adds).

use std::collections::HashMap;
use wasm_encoder::reencode::Reencode;
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, EntityType, ExportKind, ExportSection, Function, FunctionSection, GlobalSection, GlobalType, ImportSection, Instruction,
    MemorySection, MemoryType, Module, NameMap, NameSection, ValType,
};
use wasmparser::{Name, Parser, Payload, TypeRef};
use wasmtime::component::Linker;
use wasmtime::{Caller, Func, RootScope, StoreContextMut, StructRef, StructRefPre, StructType, TypedFunc, WasmBacktrace};
use wit_parser::Resolve;

/// The section of a module that has the text of the plugin API it was built for.
const API_SECTION: &str = "flint-wit";

/// The room for a plugin's objects to begin with, in bytes. The engine uses one half of it at a time.
const HEAP: usize = 4 << 20;

/// What TeaVM's `Math`, `System` and `Date` ask of the machine, the SDK for exceptions, and
/// `Moved` for the plugin's objects.
const RUNTIME: &str = "
package flint:java;

interface runtime {
    sin: func(x: f64) -> f64;
    cos: func(x: f64) -> f64;
    tan: func(x: f64) -> f64;
    asin: func(x: f64) -> f64;
    acos: func(x: f64) -> f64;
    atan: func(x: f64) -> f64;
    exp: func(x: f64) -> f64;
    log: func(x: f64) -> f64;
    log10: func(x: f64) -> f64;
    pow: func(x: f64, y: f64) -> f64;
    atan2: func(y: f64, x: f64) -> f64;
    random: func() -> f64;
    current-time-millis: func() -> f64;
    nano-time: func() -> s64;
    /// The plugin's functions that are running, the innermost first, one in each line.
    trace: func() -> string;
    /// Has objects thrown away that nobody needs any more, and says how many bytes there is room for now.
    room: func() -> s64;
}
";

/// The part of WASI's `wasi:filesystem` that `java.io.File` needs (`plugin-sdk/java`, `Disk`).
const FILES: &str = "
package wasi:filesystem@0.2.0;

interface types {
    enum descriptor-type { unknown, block-device, character-device, directory, fifo, symbolic-link, regular-file, socket }
    flags descriptor-flags { read, write, file-integrity-sync, data-integrity-sync, requested-write-sync, mutate-directory }
    flags path-flags { symlink-follow }
    flags open-flags { create, directory, exclusive, truncate }
    record datetime { seconds: u64, nanoseconds: u32 }
    record descriptor-stat {
        %type: descriptor-type,
        link-count: u64,
        size: u64,
        data-access-timestamp: option<datetime>,
        data-modification-timestamp: option<datetime>,
        status-change-timestamp: option<datetime>,
    }
    record directory-entry { %type: descriptor-type, name: string }
    enum error-code {
        access, would-block, already, bad-descriptor, busy, deadlock, quota, exist, file-too-large,
        illegal-byte-sequence, in-progress, interrupted, invalid, io, is-directory, loop, too-many-links, message-size,
        name-too-long, no-device, no-entry, no-lock, insufficient-memory, insufficient-space, not-directory, not-empty,
        not-recoverable, unsupported, no-tty, no-such-device, overflow, not-permitted, pipe, read-only, invalid-seek,
        text-file-busy, cross-device,
    }
    resource descriptor {
        open-at: func(path-flags: path-flags, path: string, open-flags: open-flags, %flags: descriptor-flags) -> result<descriptor, error-code>;
        read: func(length: u64, offset: u64) -> result<tuple<list<u8>, bool>, error-code>;
        write: func(buffer: list<u8>, offset: u64) -> result<u64, error-code>;
        set-size: func(size: u64) -> result<_, error-code>;
        stat: func() -> result<descriptor-stat, error-code>;
        stat-at: func(path-flags: path-flags, path: string) -> result<descriptor-stat, error-code>;
        read-directory: func() -> result<directory-entry-stream, error-code>;
        create-directory-at: func(path: string) -> result<_, error-code>;
        remove-directory-at: func(path: string) -> result<_, error-code>;
        unlink-file-at: func(path: string) -> result<_, error-code>;
        rename-at: func(old-path: string, new-descriptor: borrow<descriptor>, new-path: string) -> result<_, error-code>;
    }
    resource directory-entry-stream {
        read-directory-entry: func() -> result<option<directory-entry>, error-code>;
    }
}

interface preopens {
    use types.{descriptor};
    get-directories: func() -> list<tuple<descriptor, string>>;
}
";

/// The functions of `RUNTIME` by what TeaVM calls them.
const ASKED: [(&str, &str, &str); 13] = [
    ("teavmMath", "sin", "sin"),
    ("teavmMath", "cos", "cos"),
    ("teavmMath", "tan", "tan"),
    ("teavmMath", "asin", "asin"),
    ("teavmMath", "acos", "acos"),
    ("teavmMath", "atan", "atan"),
    ("teavmMath", "exp", "exp"),
    ("teavmMath", "log", "log"),
    ("teavmMath", "log10", "log10"),
    ("teavmMath", "pow", "pow"),
    ("teavmMath", "atan2", "atan2"),
    ("teavmMath", "random", "random"),
    ("teavmDate", "currentTimeMillis", "current-time-millis"),
];

/// Whether a file is a WebAssembly module, and not a component.
fn is_module(wasm: &[u8]) -> bool {
    wasm.starts_with(b"\0asm\x01\0\0\0")
}

/// A plugin as a component: one in Java is made one, all others are already.
pub fn component(wasm: Vec<u8>) -> Result<Vec<u8>, String> {
    if !is_module(&wasm) {
        return Ok(wasm);
    }
    let api = section(&wasm, API_SECTION)?.ok_or("it is a WebAssembly module, not a component (nor a plugin in Java, as `gradle build` makes it)")?;
    let api = std::str::from_utf8(api).map_err(|_| format!("its section {API_SECTION} is no text"))?;
    let mut r = Resolve::default();
    let package = r.push_str("flint.wit", api).map_err(|e| format!("the plugin API it was built for cannot be read: {e:#}"))?;
    let version = r.packages[package].name.version.as_ref().ok_or("its plugin API has no version")?;
    let world = format!(
        "{RUNTIME}
        world java {{
            include flint:plugin/plugin@{version};
            import runtime;
            import wasi:filesystem/types@0.2.0;
            import wasi:filesystem/preopens@0.2.0;
        }}"
    );
    let wrong = |e| format!("the plugin API it was built for cannot be read: {e:#}");
    r.push_str("wasi.wit", FILES).map_err(wrong)?;
    let package = r.push_str("java.wit", &world).map_err(wrong)?;
    let world = r.packages[package].worlds["java"];
    super::older::component(settled(&wasm)?, &r, world)
}

/// What a custom section holds.
fn section<'a>(wasm: &'a [u8], name: &str) -> Result<Option<&'a [u8]>, String> {
    for part in Parser::new(0).parse_all(wasm) {
        if let Payload::CustomSection(s) = part.map_err(|e| format!("not WebAssembly: {e}"))?
            && s.name() == name
        {
            return Ok(Some(s.data()));
        }
    }
    Ok(None)
}

/// What is done about a function a module wants from JavaScript.
enum Wanted {
    /// It is there, under this module and name.
    There(String, String),
    /// It is so short that the module gets it itself.
    Here(Function),
}

fn wanted(module: &str, name: &str, ty: &wasmparser::FuncType) -> Result<Wanted, String> {
    use Instruction as I;
    let here = |code: &[I]| {
        let mut f = Function::new([]);
        code.iter().for_each(|i| {
            f.instruction(i);
        });
        f.instruction(&I::End);
        Ok(Wanted::Here(f))
    };
    let single = ty.params().first() == Some(&wasmparser::ValType::F32);
    match (module, name) {
        ("teavmMemory", "notifyHeapResized") | ("teavmConsole", "putcharStdout" | "putcharStderr") => here(&[]),
        ("teavm", "isnan") => here(&[I::LocalGet(0), I::LocalGet(0), if single { I::F32Ne } else { I::F64Ne }]),
        ("teavm", "isfinite") if single => here(&[I::LocalGet(0), I::F32Abs, I::F32Const(f32::INFINITY.into()), I::F32Lt]),
        ("teavm", "isfinite") => here(&[I::LocalGet(0), I::F64Abs, I::F64Const(f64::INFINITY.into()), I::F64Lt]),
        _ if !module.starts_with("teavm") && !module.starts_with("wasm:") && module != "env" => Ok(Wanted::There(module.into(), name.into())),
        _ => match ASKED.iter().find(|a| (a.0, a.1) == (module, name)) {
            Some(a) => Ok(Wanted::There("flint:java/runtime".into(), a.2.into())),
            None => Err(format!("it uses a part of Java that needs a browser ({module}.{name})")),
        },
    }
}

/// How many bytes an object of a type takes (as the engine lays them out: `wasmtime_environ::gc`).
#[derive(Clone, Copy)]
enum Size {
    /// None can be made of it.
    No,
    Struct(i64),
    /// What each has, and how much every element adds.
    Array(i64, i64),
}

impl Size {
    fn of(ty: &wasmparser::CompositeInnerType) -> Size {
        use wasmparser::CompositeInnerType as C;
        let bytes = |t: &wasmparser::FieldType| match t.element_type {
            wasmparser::StorageType::I8 => 1,
            wasmparser::StorageType::I16 => 2,
            wasmparser::StorageType::Val(wasmparser::ValType::I64 | wasmparser::ValType::F64) => 8,
            wasmparser::StorageType::Val(wasmparser::ValType::V128) => 16,
            _ => 4,
        };
        match ty {
            C::Struct(s) => {
                let end = s.fields.iter().fold(16i64, |at, f| (at + bytes(f) - 1) / bytes(f) * bytes(f) + bytes(f));
                Size::Struct((end + 15) & !15)
            }
            // (The header, the length, and what fills up the last sixteen bytes on average.)
            C::Array(a) => Size::Array(28, bytes(&a.0)),
            _ => Size::No,
        }
    }
}

/// Writes a module again with its functions at other numbers, and has it count the bytes of the
/// objects it makes. When it has used up the room there was, it asks for more (`room`).
///
/// The engine would look by itself for objects that nobody needs, whenever there is no room left. But it
/// makes the room larger only once that frees next to nothing, so a plugin that keeps much would spend all
/// its time on it long before.
struct Moved {
    functions: Vec<u32>,
    sizes: Vec<Size>,
    /// The function `room`.
    room: u32,
    /// The global with how many bytes there is still room for, and one that holds the length of an array for a moment.
    left: u32,
    length: u32,
}

impl Moved {
    /// What comes before an object of the type is made. The length of an array is the last thing on the stack.
    fn count(&self, ty: u32, length: Option<u32>) -> Vec<Instruction<'static>> {
        use Instruction as I;
        let mut out = match (self.sizes.get(ty as usize), length) {
            (Some(Size::Struct(all)), _) => vec![I::GlobalGet(self.left), I::I64Const(*all)],
            (Some(Size::Array(first, each)), Some(n)) => vec![I::GlobalGet(self.left), I::I64Const(first + each * n as i64)],
            (Some(Size::Array(first, each)), None) => vec![
                I::GlobalSet(self.length),
                I::GlobalGet(self.length),
                I::GlobalGet(self.left),
                I::GlobalGet(self.length),
                I::I64ExtendI32U,
                I::I64Const(*each),
                I::I64Mul,
                I::I64Const(*first),
                I::I64Add,
            ],
            _ => return Vec::new(),
        };
        out.extend([I::I64Sub, I::GlobalSet(self.left), I::GlobalGet(self.left), I::I64Const(0), I::I64LtS]);
        out.extend([I::If(BlockType::Empty), I::Call(self.room), I::GlobalSet(self.left), I::End]);
        out
    }
}

impl Reencode for Moved {
    type Error = std::convert::Infallible;

    fn function_index(&mut self, func: u32) -> Result<u32, wasm_encoder::reencode::Error<Self::Error>> {
        Ok(self.functions.get(func as usize).copied().unwrap_or(func))
    }

    fn parse_function_body(&mut self, code: &mut CodeSection, func: wasmparser::FunctionBody) -> Result<(), wasm_encoder::reencode::Error<Self::Error>> {
        use wasmparser::Operator as O;
        let mut f = self.new_function_with_parsed_locals(&func)?;
        let mut reader = func.get_operators_reader()?;
        while !reader.eof() {
            let op = reader.read()?;
            let counted = match op {
                O::StructNew { struct_type_index: t } | O::StructNewDefault { struct_type_index: t } => self.count(t, None),
                O::ArrayNewFixed { array_type_index: t, array_size } => self.count(t, Some(array_size)),
                O::ArrayNew { array_type_index: t }
                | O::ArrayNewDefault { array_type_index: t }
                | O::ArrayNewData { array_type_index: t, .. }
                | O::ArrayNewElem { array_type_index: t, .. } => self.count(t, None),
                _ => Vec::new(),
            };
            for i in &counted {
                f.instruction(i);
            }
            f.instruction(&self.instruction(op)?);
        }
        code.function(&f);
        Ok(())
    }
}

/// The module without what only a browser has: with a memory of its own, and wanting nothing but
/// the plugin API and `RUNTIME`.
fn settled(wasm: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("not what TeaVM makes: {e}");
    let parts: Vec<Payload> = Parser::new(0).parse_all(wasm).collect::<Result<_, _>>().map_err(|e| bad(&e))?;

    // What it wants.
    let mut types: Vec<Option<wasmparser::FuncType>> = Vec::new();
    let mut sizes = Vec::new();
    let (mut imports, mut globals) = (ImportSection::new(), GlobalSection::new());
    let (mut functions, mut code) = (FunctionSection::new(), CodeSection::new());
    let mut memory = None;
    // (Where each function that was wanted is now: true for one that is in the module.)
    let mut places: Vec<(bool, u32)> = Vec::new();
    let mut settings = HashMap::new();
    if let Some(s) = section(wasm, "teavm.memoryRequirements")? {
        settings = serde_json::from_slice::<HashMap<String, serde_json::Value>>(s).unwrap_or_default();
    }
    // Where its own data end. What is allocated comes after them.
    let data = settings.get("dataSize").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    for part in &parts {
        match part {
            Payload::TypeSection(s) => {
                for group in s.clone() {
                    for t in group.map_err(|e| bad(&e))?.into_types() {
                        sizes.push(Size::of(&t.composite_type.inner));
                        types.push(match t.composite_type.inner {
                            wasmparser::CompositeInnerType::Func(f) => Some(f),
                            _ => None,
                        });
                    }
                }
            }
            Payload::ImportSection(s) => {
                for i in s.clone().into_imports() {
                    let i = i.map_err(|e| bad(&e))?;
                    match i.ty {
                        TypeRef::Func(t) => {
                            let ty = types.get(t as usize).and_then(|t| t.as_ref()).ok_or_else(|| bad(&"an import without a type"))?;
                            match wanted(i.module, i.name, ty)? {
                                Wanted::There(module, name) => {
                                    places.push((false, places.iter().filter(|p| !p.0).count() as u32));
                                    imports.import(&module, &name, EntityType::Function(t));
                                }
                                Wanted::Here(f) => {
                                    places.push((true, functions.len()));
                                    functions.function(t);
                                    code.function(&f);
                                }
                            }
                        }
                        TypeRef::Memory(m) => memory = Some(m),
                        TypeRef::Global(_) => {
                            // (These come first among its globals, so all of them keep their numbers.)
                            let value = match i.name {
                                "heapOffset" => data.max(0) + 7 & !7,
                                "maxSize" => i32::MAX,
                                _ => return Err(format!("it uses a part of Java that needs a browser ({}.{})", i.module, i.name)),
                            };
                            globals.global(GlobalType { val_type: ValType::I32, mutable: false, shared: false }, &ConstExpr::i32_const(value));
                        }
                        _ => return Err(format!("it uses a part of Java that needs a browser ({}.{})", i.module, i.name)),
                    }
                }
            }
            _ => {}
        }
    }
    let room = places.iter().filter(|p| !p.0).count() as u32;
    imports.import("flint:java/runtime", "room", EntityType::Function(types.len() as u32));
    let there = room + 1;
    let mut numbers: Vec<u32> = places.iter().map(|&(here, n)| if here { there + n } else { n }).collect();
    let own: u32 = parts.iter().map(|p| if let Payload::FunctionSection(s) = p { s.count() } else { 0 }).sum();
    let first = there + functions.len();
    numbers.extend(first..first + own);
    let left = globals.len() + parts.iter().map(|p| if let Payload::GlobalSection(s) = p { s.count() } else { 0 }).sum::<u32>();
    let mut moved = Moved { functions: numbers, sizes, room, left, length: left + 1 };

    // The parts, in the order they have to have.
    let mut out = Module::new();
    let mut names = None;
    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    let mut memories = MemorySection::new();
    let least = memory.map_or(1, |m| m.initial);
    memories.memory(MemoryType { minimum: least, maximum: None, memory64: false, shared: false, page_size_log2: None });
    macro_rules! copied {
        ($section:ident, $parse:ident, $reader:expr) => {{
            let mut s = wasm_encoder::$section::new();
            moved.$parse(&mut s, $reader.clone()).map_err(|e| bad(&e))?;
            s
        }};
    }
    let (mut tables, mut tags, mut start, mut elements, mut count, mut segments) = (None, None, None, None, None, None);
    for part in &parts {
        match part {
            Payload::TypeSection(s) => {
                let mut all = copied!(TypeSection, parse_type_section, s);
                all.ty().function([], [ValType::I64]);
                out.section(&all);
            }
            Payload::FunctionSection(s) => {
                for t in s.clone() {
                    functions.function(t.map_err(|e| bad(&e))?);
                }
            }
            Payload::TableSection(s) => tables = Some(copied!(TableSection, parse_table_section, s)),
            Payload::TagSection(s) => tags = Some(copied!(TagSection, parse_tag_section, s)),
            Payload::GlobalSection(s) => {
                moved.parse_global_section(&mut globals, s.clone()).map_err(|e| bad(&e))?;
                let own = |val_type| GlobalType { val_type, mutable: true, shared: false };
                globals.global(own(ValType::I64), &ConstExpr::i64_const(0));
                globals.global(own(ValType::I32), &ConstExpr::i32_const(0));
            }
            Payload::ExportSection(s) => {
                for e in s.clone() {
                    let e = e.map_err(|e| bad(&e))?;
                    // (TeaVM's own are for its JavaScript.)
                    if e.kind == wasmparser::ExternalKind::Func && !e.name.starts_with("teavm") && e.name != "main" {
                        exports.export(e.name, ExportKind::Func, moved.function_index(e.index).map_err(|e| bad(&e))?);
                    }
                }
            }
            Payload::StartSection { func, .. } => start = Some(moved.function_index(*func).map_err(|e| bad(&e))?),
            Payload::ElementSection(s) => elements = Some(copied!(ElementSection, parse_element_section, s)),
            Payload::DataCountSection { count: n, .. } => count = Some(*n),
            Payload::CodeSectionEntry(body) => moved.parse_function_body(&mut code, body.clone()).map_err(|e| bad(&e))?,
            Payload::DataSection(s) => segments = Some(copied!(DataSection, parse_data_section, s)),
            Payload::CustomSection(s) if s.name() == "name" => names = Some(function_names(s, &mut moved)),
            _ => {}
        }
    }
    out.section(&imports).section(&functions);
    if let Some(s) = &tables {
        out.section(s);
    }
    out.section(&memories);
    if let Some(s) = &tags {
        out.section(s);
    }
    out.section(&globals).section(&exports);
    if let Some(function_index) = start {
        out.section(&wasm_encoder::StartSection { function_index });
    }
    if let Some(s) = &elements {
        out.section(s);
    }
    if let Some(count) = count {
        out.section(&wasm_encoder::DataCountSection { count });
    }
    out.section(&code);
    if let Some(s) = &segments {
        out.section(s);
    }
    if let Some(s) = &names {
        out.section(s);
    }
    Ok(out.finish())
}

/// The names of the functions, which stand in what the log says of errors.
fn function_names(s: &wasmparser::CustomSectionReader, moved: &mut Moved) -> NameSection {
    let mut names: Vec<(u32, &str)> = Vec::new();
    if let wasmparser::KnownCustom::Name(all) = s.as_known() {
        for part in all.into_iter().flatten() {
            if let Name::Function(map) = part {
                names.extend(map.into_iter().flatten().filter_map(|n| Some((moved.function_index(n.index).ok()?, n.name))));
            }
        }
    }
    names.sort_by_key(|n| n.0);
    let mut map = NameMap::new();
    names.iter().for_each(|(n, name)| map.append(*n, name));
    let mut section = NameSection::new();
    section.functions(&map);
    section
}

/// Gives plugins what `RUNTIME` says. `heap` is where a plugin's `Heap` is kept.
pub fn add_to_linker<T: 'static>(linker: &mut Linker<T>, heap: fn(&mut T) -> &mut Option<Heap>) -> wasmtime::Result<()> {
    let mut i = linker.instance("flint:java/runtime")?;
    let of_one: [(&str, fn(f64) -> f64); 9] = [
        ("sin", f64::sin),
        ("cos", f64::cos),
        ("tan", f64::tan),
        ("asin", f64::asin),
        ("acos", f64::acos),
        ("atan", f64::atan),
        ("exp", f64::exp),
        ("log", f64::ln),
        ("log10", f64::log10),
    ];
    for (name, f) in of_one {
        i.func_wrap(name, move |_, (x,): (f64,)| Ok((f(x),)))?;
    }
    i.func_wrap("pow", |_, (x, y): (f64, f64)| Ok((pow(x, y),)))?;
    i.func_wrap("atan2", |_, (y, x): (f64, f64)| Ok((y.atan2(x),)))?;
    let start = std::time::Instant::now();
    i.func_wrap("nano-time", move |_, (): ()| Ok((start.elapsed().as_nanos() as i64,)))?;
    i.func_wrap("trace", |store, (): ()| {
        let frames = WasmBacktrace::capture(&store);
        let names: Vec<&str> = frames.frames().iter().filter_map(|f| f.func_name()).collect();
        Ok((names.join("\n"),))
    })?;
    i.func_wrap("room", move |mut store: StoreContextMut<T>, (): ()| {
        let look = match heap(store.data_mut()).take() {
            Some(h) => h,
            None => Heap::new(&mut store)?,
        };
        let free = look.room(&mut store);
        *heap(store.data_mut()) = Some(look);
        Ok((free?,))
    })?;
    i.func_wrap("random", |_, (): ()| Ok((fastrand::f64(),)))?;
    i.func_wrap("current-time-millis", |_, (): ()| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Ok((now.map_or(0.0, |d| d.as_millis() as f64),))
    })
}

/// A plugin needs more memory for its objects than it may have.
#[derive(Debug)]
pub struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("its objects need more memory than it may have (`max_memory_mb` in [plugins])")
    }
}

impl std::error::Error for Full {}

/// The methods that were running, the innermost first, if the plugin's file has their names as those in Java do.
pub fn methods(e: &wasmtime::Error) -> Vec<String> {
    let Some(trace) = e.downcast_ref::<WasmBacktrace>() else { return Vec::new() };
    // (TeaVM's own have an @ in their names.)
    let named = trace
        .frames()
        .iter()
        .filter_map(|f| f.func_name()?.split_once("::").filter(|(class, method)| !class.starts_with("org.teavm.") && !method.contains('@')));
    named.map(|(class, method)| format!("{class}.{method}")).collect()
}

/// How to look at the room for a plugin's objects, which the engine looks after.
pub struct Heap {
    /// How many bytes there are, of which one half is used at a time. (Only a function that a module calls can ask.)
    size: TypedFunc<(), i64>,
    /// For objects that hold nothing. The engine puts one after the other, so a new one tells how much there is.
    nothing: StructRefPre,
}

impl Heap {
    fn new<T: 'static>(store: &mut StoreContextMut<T>) -> wasmtime::Result<Heap> {
        let size = Func::wrap(&mut *store, |plugin: Caller<T>| plugin.gc_heap_capacity() as i64).typed(&*store)?;
        let ty = StructType::new(store.engine(), [])?;
        Ok(Heap { size, nothing: StructRefPre::new(store, ty) })
    }

    /// How many bytes are taken of the half that is used, and how many it has.
    fn taken<T: 'static>(&self, store: &mut StoreContextMut<T>) -> wasmtime::Result<(usize, usize)> {
        let half = self.size.call(&mut *store, ())? as usize / 2;
        let mut here = RootScope::new(store);
        let at = StructRef::new(&mut here, &self.nothing, &[])?.to_anyref().to_raw(&mut here)? as usize;
        Ok((at % half.max(1), half))
    }

    /// Makes room: the objects that nobody needs any more go, and if the others take more than half of
    /// it, there will be twice as much. Says how many bytes the plugin may fill until it asks again.
    fn room<T: 'static>(&self, store: &mut StoreContextMut<T>) -> wasmtime::Result<i64> {
        let has = self.size.call(&mut *store, ())? as usize;
        if has < HEAP {
            // (It has to do with less where the owner allows no more.)
            let _ = store.gc_heap_grow((HEAP - has) as u64);
        }
        let (mut used, mut half) = self.taken(store)?;
        // (Unless the engine has just looked by itself.)
        if used > half / 2 {
            store.gc(None)?;
            (used, half) = self.taken(store)?;
            while used > half / 2 && store.gc_heap_grow(1).is_ok() {
                (used, half) = self.taken(store)?;
            }
            // (With little left it would do nothing but look for room from here on.)
            if used > half / 8 * 7 {
                return Err(wasmtime::Error::new(Full));
            }
        }
        // (It is to ask before the engine finds a half full: a plugin only counts about right.)
        Ok(half.saturating_sub(used + half / 16).max(half / 16) as i64)
    }
}

/// Java's `Math.pow`, which knows no answer to `1` to the power of infinity.
fn pow(x: f64, y: f64) -> f64 {
    if y.is_nan() || x.abs() == 1.0 && y.is_infinite() { f64::NAN } else { x.powf(y) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmtime::{Config, Engine, Linker as ModuleLinker, Store};
    use wit_parser::abi::{FlatTypes, WasmType};
    use wit_parser::{SizeAlign, Type, TypeDefKind};

    /// A module like those the SDK makes, with this text inside it.
    fn module(text: &str) -> Vec<u8> {
        let mut m = wat::parse_str(format!("(module {text})")).unwrap();
        wasm_encoder::Section::append_to(&wasm_encoder::CustomSection { name: API_SECTION.into(), data: super::super::runtime::API.as_bytes().into() }, &mut m);
        m
    }

    /// The SDK works out by itself how the API's types lie in memory (`plugin-sdk/java/tools`, `Abi`). Its list says the
    /// same as `wit-parser`. Skipped where the SDK is not built, unless FLINT_REQUIRE_JAVA_PLUGIN is set (CI).
    #[test]
    fn the_sdk_puts_everything_in_its_place() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin-sdk/java/sdk/build/generated/sources/flint/layout.txt");
        let Ok(list) = std::fs::read_to_string(file) else {
            assert!(std::env::var_os("FLINT_REQUIRE_JAVA_PLUGIN").is_none(), "build an example in Java: cd plugin-sdk/java/examples/contest && gradle build");
            return;
        };
        let mut r = Resolve::default();
        r.push_str("flint.wit", super::super::runtime::API).unwrap();
        let mut sizes = SizeAlign::default();
        sizes.fill(&r).unwrap();
        let mut wrong = Vec::new();
        let mut seen = 0;
        for line in list.lines() {
            let name = line.split(' ').next().unwrap();
            let (id, def) = r.types.iter().find(|(_, t)| t.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no type {name}"));
            let ty = Type::Id(id);
            let places: Vec<usize> = match &def.kind {
                TypeDefKind::Record(of) => sizes.field_offsets(of.fields.iter().map(|f| &f.ty)).iter().map(|p| p.0.size_wasm32()).collect(),
                TypeDefKind::Variant(v) => vec![sizes.payload_offset(v.tag(), v.cases.iter().map(|c| c.ty.as_ref())).size_wasm32()],
                _ => Vec::new(),
            };
            let mut flat = vec![WasmType::I32; 4096];
            let mut flat = FlatTypes::new(&mut flat);
            assert!(r.push_flat(&ty, &mut flat), "{name}");
            let numbers: String = flat
                .to_vec()
                .iter()
                .map(|t| match t {
                    WasmType::I64 | WasmType::PointerOrI64 => 'l',
                    WasmType::F32 => 'f',
                    WasmType::F64 => 'd',
                    _ => 'i',
                })
                .collect();
            let places = format!("{places:?}").replace(' ', "");
            let right = format!("{name} {} {} {places} {numbers}", sizes.size(&ty).size_wasm32(), sizes.align(&ty).align_wasm32());
            if line != right {
                wrong.push(format!("{line}\n  is {right}"));
            }
            seen += 1;
        }
        assert!(wrong.is_empty() && seen > 250, "{seen} types\n{}", wrong.join("\n"));
    }

    #[test]
    fn what_needs_a_browser_says_so() {
        // A plugin that is a component already stays as it is, and one of a module's own makes no sense without its API.
        let plain = wat::parse_str("(component)").unwrap();
        assert_eq!(component(plain.clone()).unwrap(), plain);
        assert!(component(wat::parse_str("(module)").unwrap()).is_err());
        let e = component(module(r#"(import "teavmJso" "get" (func (param i32) (result i32)))"#)).unwrap_err();
        assert!(e.contains("needs a browser (teavmJso.get)"), "{e}");
    }

    /// What the engine says is taken by objects is what the module has counted of them.
    #[test]
    fn a_plugin_counts_its_objects() {
        // (A little of every kind of field, in an order that leaves gaps.)
        let made = settled(&module(
            r#"
            (type $node (struct (field i8) (field i64) (field (ref null eq)) (field f64) (field i16) (field i32)))
            (type $small (struct (field i8)))
            (type $bytes (array (mut i8)))
            (type $longs (array (mut i64)))
            (type $refs (array (mut (ref null eq))))
            (global $keep (mut (ref null eq)) (ref.null eq))
            (func (export "make") (param $times i32)
                (loop $again
                    (global.set $keep (struct.new_default $node))
                    (global.set $keep (struct.new $small (i32.const 1)))
                    (global.set $keep (array.new_default $bytes (i32.const 100)))
                    (global.set $keep (array.new $longs (i64.const 7) (i32.const 9)))
                    (global.set $keep (array.new_fixed $refs 2 (ref.null eq) (ref.null eq)))
                    (br_if $again (local.tee $times (i32.sub (local.get $times) (i32.const 1))))))
            (func (export "keep") (param $times i32)
                (local $all (ref $refs))
                (local.set $all (array.new_default $refs (local.get $times)))
                (global.set $keep (local.get $all))
                (loop $again
                    (local.set $times (i32.sub (local.get $times) (i32.const 1)))
                    (array.set $refs (local.get $all) (local.get $times) (struct.new_default $node))
                    (br_if $again (local.get $times))))"#,
        ))
        .unwrap();
        #[derive(Default)]
        struct Asked {
            heap: Option<Heap>,
            times: u32,
            limits: Option<wasmtime::StoreLimits>,
        }
        let mut config = Config::new();
        config.wasm_function_references(true).wasm_gc(true).wasm_exceptions(true);
        let engine = Engine::new(&config).unwrap();
        let mut linker = ModuleLinker::<Asked>::new(&engine);
        linker
            .func_wrap("flint:java/runtime", "room", |mut plugin: Caller<Asked>| {
                let mut store = wasmtime::AsContextMut::as_context_mut(&mut plugin);
                store.data_mut().times += 1;
                let look = match store.data_mut().heap.take() {
                    Some(h) => h,
                    None => Heap::new(&mut store)?,
                };
                let free = look.room(&mut store);
                store.data_mut().heap = Some(look);
                free
            })
            .unwrap();
        let mut store = Store::new(&engine, Asked::default());
        store.data_mut().limits = Some(wasmtime::StoreLimitsBuilder::new().memory_size(64 << 20).build());
        store.limiter(|s| s.limits.as_mut().unwrap());
        let code = wasmtime::Module::new(&engine, &made).unwrap();
        let plugin = linker.instantiate(&mut store, &code).unwrap();
        let mut run = |name: &str, times: i32| {
            store.data_mut().times = 0;
            let end = plugin.get_typed_func::<i32, ()>(&mut store, name).unwrap().call(&mut store, times);
            (end, store.data().times, store.gc_heap_capacity())
        };
        // 16 to begin, then: 1, 8, 4, 8, 2 and 4 bytes where they fit; a length, 100; a length, 9 times 8; a length, 2 times 4.
        let each = 64 + 32 + 128 + 96 + 32;
        run("make", 1).0.unwrap();
        let (end, times, room) = run("make", 100_000);
        end.unwrap();
        assert_eq!(room, HEAP, "nothing of it was kept");
        let filled = 100_000 * each / (HEAP as u32 / 32 * 15);
        assert!((filled - 1..=filled + 1).contains(&times), "asked {times} times after filling the room {filled} times");

        // Those that are kept (13 MiB) have room, and it was not looked for more often than it became larger.
        let (end, times, room) = run("keep", 200_000);
        end.unwrap();
        assert!(room >= 32 << 20 && times < 12, "{room} bytes after {times} times");
        // More than there may be is an end, and not one that takes long.
        let (end, times, _) = run("keep", 1_000_000);
        let e = end.unwrap_err();
        assert!(e.is::<Full>() && times < 40, "{times} times: {e:?}");
    }

    #[test]
    fn powers_are_those_of_java() {
        assert!(pow(1.0, f64::INFINITY).is_nan() && pow(1.0, f64::NAN).is_nan() && pow(-1.0, f64::NEG_INFINITY).is_nan());
        assert_eq!((pow(f64::NAN, 0.0), pow(2.0, 10.0), pow(0.5, f64::INFINITY)), (1.0, 1024.0, 0.0));
    }
}
