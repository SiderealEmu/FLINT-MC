//! Plugins that come as a WebAssembly module and not as a component: those in Java or Kotlin
//! (`java.rs`), and those of every other language whose compiler makes modules for WASI's first
//! version, as Go does (`plugin-sdk/go`). Here they become components like all others. The plugin API
//! they were built for is in the file as text (the section `flint-wit`, which the SDK's build adds).

use super::java;
use wasi_preview1_component_adapter_provider::{WASI_SNAPSHOT_PREVIEW1_ADAPTER_NAME as WASI, WASI_SNAPSHOT_PREVIEW1_REACTOR_ADAPTER as ADAPTER};
use wasmparser::{Parser, Payload};
use wit_component::{ComponentEncoder, StringEncoding, embed_component_metadata};
use wit_parser::{Resolve, WorldId};

/// The section of a module that has the text of the plugin API it was built for.
pub const API_SECTION: &str = "flint-wit";

/// Whether a file is a WebAssembly module, and not a component.
pub fn is_module(wasm: &[u8]) -> bool {
    wasm.starts_with(b"\0asm\x01\0\0\0")
}

/// A plugin as a component: a module is made one, all others are already.
pub fn component(wasm: Vec<u8>) -> Result<Vec<u8>, String> {
    if !is_module(&wasm) {
        return Ok(wasm);
    }
    let api = section(&wasm, API_SECTION)?.ok_or("not a WebAssembly component: it is a module, and none that one of Flint's SDKs made")?;
    let api = std::str::from_utf8(api).map_err(|_| format!("its section {API_SECTION} is no text"))?;
    let mut r = Resolve::default();
    let package = r.push_str("flint.wit", api).map_err(|e| format!("the plugin API it was built for cannot be read: {e:#}"))?;
    if imports_from(&wasm, "teavm")? {
        return java::component(&wasm, r, package);
    }
    let world = *r.packages[package].worlds.get("plugin").ok_or("its plugin API has no world for plugins")?;
    wrapped(wasm, &r, world)
}

/// A core module as a component of the world it was made for. What it asks of WASI's first version
/// is translated by wasmtime's adapter, which becomes a part of it.
pub fn wrapped(mut module: Vec<u8>, r: &Resolve, world: WorldId) -> Result<Vec<u8>, String> {
    let wasi = imports_from(&module, WASI)?;
    embed_component_metadata(&mut module, r, world, StringEncoding::UTF8, false).map_err(|e| format!("{e:#}"))?;
    let mut encoder = ComponentEncoder::default();
    encoder.validate(cfg!(debug_assertions)).module(&module).map_err(|e| format!("{e:#}"))?;
    if wasi {
        encoder.adapter(WASI, ADAPTER).map_err(|e| format!("{e:#}"))?;
    }
    encoder.encode().map_err(|e| format!("{e:#}"))
}

/// Whether a module wants something from others whose names begin like this.
fn imports_from(wasm: &[u8], name: &str) -> Result<bool, String> {
    for part in Parser::new(0).parse_all(wasm) {
        if let Payload::ImportSection(all) = part.map_err(wrong)? {
            for import in all.into_imports() {
                if import.map_err(wrong)?.module.starts_with(name) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// What a section of the file's own has.
pub fn section<'a>(wasm: &'a [u8], name: &str) -> Result<Option<&'a [u8]>, String> {
    for part in Parser::new(0).parse_all(wasm) {
        if let Payload::CustomSection(s) = part.map_err(wrong)?
            && s.name() == name
        {
            return Ok(Some(s.data()));
        }
    }
    Ok(None)
}

fn wrong(e: wasmparser::BinaryReaderError) -> String {
    format!("not WebAssembly: {e}")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use wit_parser::abi::{FlatTypes, WasmType};
    use wit_parser::{SizeAlign, Type, TypeDefKind};

    /// The SDKs for Java, Go and C# work out by themselves how the API's types lie in memory. Such a list of one says the
    /// same as `wit-parser`.
    pub fn in_its_place(file: &str, required: &str, how: &str) {
        let Ok(list) = std::fs::read_to_string(file) else {
            assert!(std::env::var_os(required).is_none(), "make {file}: {how}");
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
    fn the_go_sdk_puts_everything_in_its_place() {
        let list = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin-sdk/go/flint/layout.txt");
        in_its_place(list, "FLINT_REQUIRE_GO_PLUGIN", "cd plugin-sdk/go && go run ./flint-plugin layout > flint/layout.txt");
    }

    #[test]
    fn the_csharp_sdk_puts_everything_in_its_place() {
        let list = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin-sdk/csharp/sdk/made/layout.txt");
        in_its_place(list, "FLINT_REQUIRE_CSHARP_PLUGIN", "dotnet build plugin-sdk/csharp/examples/hello-csharp");
    }

    #[test]
    fn only_a_module_changes() {
        let plain = wat::parse_str("(component)").unwrap();
        assert_eq!(component(plain.clone()).unwrap(), plain);
        // (One of a module's own makes no sense without its API.)
        assert!(component(wat::parse_str("(module)").unwrap()).unwrap_err().contains("none that one of Flint's SDKs made"));
    }
}
