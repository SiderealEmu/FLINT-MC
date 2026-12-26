//! Finds .NET's runtime for WebAssembly among NuGet's packages, links it, and writes the list of the system's functions
//! that .NET's own classes call.

use object::read::archive::ArchiveFile;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use wasmparser::{KnownCustom, Linking, Parser, Payload, SymbolInfo, TypeRef, ValType};

const PACKAGE: &str = "microsoft.netcore.app.runtime.mono.wasi-wasm";
/// Of what the runtime consists. (Of parts that come in two forms, the one that does nothing.)
const PARTS: &[&str] = &[
    "mono-ee-interp",
    "monosgen-2.0",
    "mono-icall-table",
    "mono-wasm-nosimd",
    "mono-component-debugger-stub-static",
    "mono-component-diagnostics_tracing-stub-static",
    "mono-component-hot_reload-stub-static",
    "mono-component-marshal-ilgen-static",
    "System.Native",
    "z",
];
/// Plugins reach the network by the server's calls alone.
const LEFT_OUT: &[&str] = &["pal_networking.c.obj", "pal_networkstatistics_wasm.c.obj", "pal_interfaceaddresses.c.obj", "pal_tcpstate.c.obj"];

fn main() {
    println!("cargo:rerun-if-env-changed=NUGET_PACKAGES");
    println!("cargo:rerun-if-changed=../dotnet.txt");
    let version = std::fs::read_to_string("../dotnet.txt").unwrap();
    let packages = std::env::var_os("NUGET_PACKAGES").map_or_else(|| std::env::home_dir().unwrap().join(".nuget/packages"), PathBuf::from);
    let native = packages.join(PACKAGE).join(version.trim()).join("runtimes/wasi-wasm/native");
    assert!(native.is_dir(), "there is no {}: `dotnet restore plugin-sdk/csharp/runner/pack.csproj` gets it", native.display());
    println!("cargo:rustc-link-search=native={}", native.display());
    for part in PARTS {
        println!("cargo:rustc-link-lib=static={part}");
    }
    println!("cargo:rustc-link-arg=-zstack-size=4194304");

    let system = functions_of(&native.join("libSystem.Native.a"), "SystemNative_", 100);
    // Mono's own functions are found by Mono itself (libmono-icall-table.a). Only what calls them is asked for.
    let own = functions_of(&native.join("libmonosgen-2.0.a"), "ves_icall_", 500);
    // (The last is of `wake` in src/lib.rs.)
    let kinds = system.values().chain(own.values()).cloned().chain(["IL".into()]).collect();
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("native.rs");
    std::fs::write(out, written(&system, &kinds)).unwrap();
}

/// The functions of a library whose names begin like this.
fn functions_of(library: &Path, begins: &str, least: usize) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let file = std::fs::read(library).unwrap();
    let archive = ArchiveFile::parse(&*file).unwrap();
    for member in archive.members() {
        let member = member.unwrap();
        let name = String::from_utf8_lossy(member.name());
        if !LEFT_OUT.contains(&&*name) {
            functions(member.data(&*file).unwrap(), &mut all);
        }
    }
    all.retain(|name, _| name.starts_with(begins));
    assert!(all.len() >= least, "{} has other names now: only {}", library.display(), all.len());
    all
}

/// The functions an object file has for others, each with its kind: a letter for what it returns and one for each thing
/// it takes, as Mono writes that.
fn functions(object: &[u8], all: &mut BTreeMap<String, String>) {
    let (mut kinds, mut imported, mut own) = (Vec::new(), 0, Vec::new());
    for part in Parser::new(0).parse_all(object) {
        match part.unwrap() {
            Payload::TypeSection(types) => {
                for t in types.into_iter_err_on_gc_types() {
                    let t = t.unwrap();
                    kinds.push(t.results().first().map_or('V', letter).to_string() + &t.params().iter().map(letter).collect::<String>());
                }
            }
            Payload::ImportSection(imports) => imported += imports.into_imports().filter(|i| matches!(i.as_ref().unwrap().ty, TypeRef::Func(_))).count(),
            Payload::FunctionSection(functions) => own.extend(functions.into_iter().map(|f| f.unwrap() as usize)),
            Payload::CustomSection(section) => {
                if let KnownCustom::Linking(linking) = section.as_known() {
                    for part in linking.into_iter() {
                        let Linking::SymbolTable(symbols) = part.unwrap() else { continue };
                        for symbol in symbols {
                            if let SymbolInfo::Func { flags, index, name: Some(name) } = symbol.unwrap()
                                && index as usize >= imported
                                && !flags.contains(wasmparser::SymbolFlags::BINDING_LOCAL)
                            {
                                all.insert(name.into(), kinds[own[index as usize - imported]].clone());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn letter(t: &ValType) -> char {
    match t {
        ValType::I32 => 'I',
        ValType::I64 => 'L',
        ValType::F32 => 'F',
        ValType::F64 => 'D',
        other => panic!("nothing of C has the type {other}"),
    }
}

fn rust(letter: char) -> &'static str {
    match letter {
        'I' => "i32",
        'L' => "i64",
        'F' => "f32",
        _ => "f64",
    }
}

fn written(all: &BTreeMap<String, String>, kinds: &BTreeSet<String>) -> String {
    let mut out = String::from("unsafe extern \"C\" {\n");
    for name in all.keys() {
        writeln!(out, "    fn {name}();").unwrap();
    }
    writeln!(out, "}}\n\n/// By their names.\npub static NATIVE: [(&str, unsafe extern \"C\" fn()); {}] = [", all.len()).unwrap();
    for name in all.keys() {
        writeln!(out, "    (\"{name}\", {name}),").unwrap();
    }
    out += "];\n\n/// What calls a function of such a kind with what the interpreter has for it.\npub fn caller(kind: &[u8]) -> Option<Caller> {\n    Some(match kind {\n";
    for kind in kinds {
        let takes: Vec<char> = kind.chars().skip(1).collect();
        let types = takes.iter().map(|&c| rust(c)).collect::<Vec<_>>().join(", ");
        let given = takes
            .iter()
            .enumerate()
            .map(|(i, c)| format!("mono_wasm_interp_method_args_get_{}arg(with, {i})", c.to_ascii_lowercase()))
            .collect::<Vec<_>>()
            .join(", ");
        let back = kind.chars().next().filter(|c| *c != 'V').map(rust);
        let to = back.map_or(String::new(), |r| format!(" -> {r}"));
        let call = format!("std::mem::transmute::<*const (), unsafe extern \"C\" fn({types}){to}>(f)({given})");
        let does = back.map_or(call.clone(), |r| format!("*mono_wasm_interp_method_args_get_retval(with).cast::<{r}>() = {call}"));
        let with = if does.contains("(with") { "with" } else { "_with" };
        writeln!(out, "        b\"{kind}\" => {{\n            unsafe extern \"C\" fn call(f: *const (), {with}: *mut Given) {{\n                unsafe {{ {does} }}\n            }}\n            call\n        }}").unwrap();
    }
    out + "        _ => return None,\n    })\n}\n"
}
