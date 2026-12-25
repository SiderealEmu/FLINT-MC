//! How heavy a plugin is on a server, as its author says: a number from 1 to 10, for owners to go
//! by (`/plugins <plugin>`, `/plugins menu`). What it really takes is `times.rs`'s to tell.

use std::path::Path;
use wasmparser::{Parser, Payload};

/// The part of a plugin's file that says it (`flint_plugin::impact!`): the number as text. It is
/// outside the plugin API, so that a plugin built for any version of it can have one.
const SECTION: &str = "flint:impact";
pub const MOST: u8 = 10;

fn read(text: &[u8]) -> Option<u8> {
    std::str::from_utf8(text).ok()?.trim().parse().ok().filter(|n| (1..=MOST).contains(n))
}

/// What a plugin's file says. None: nothing, or nothing that is such a number.
fn stated(wasm: &[u8]) -> Option<u8> {
    // (Also in the modules inside: compilers put it there.)
    Parser::new(0).parse_all(wasm).map_while(Result::ok).find_map(|part| match part {
        Payload::CustomSection(s) if s.name() == SECTION => Some(read(s.data())),
        _ => None,
    })?
}

pub fn of_file(file: &Path) -> Option<u8> {
    stated(&std::fs::read(file).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_encoder::{Component, CustomSection, Module, ModuleSection};

    fn plugin(text: &str) -> Vec<u8> {
        let mut module = Module::new();
        module.section(&CustomSection { name: "producers".into(), data: b"".into() });
        module.section(&CustomSection { name: SECTION.into(), data: text.as_bytes().into() });
        let mut whole = Component::new();
        whole.section(&ModuleSection(&module));
        whole.finish()
    }

    #[test]
    fn a_plugins_file_says_how_heavy_it_is() {
        let said = ["1", "5", "10\n", "", "0", "11", "-3", "heavy", "5 or so"].map(|text| stated(&plugin(text)));
        assert_eq!(said, [Some(1), Some(5), Some(10), None, None, None, None, None, None]);
        assert_eq!((stated(b"no plugin"), stated(&Component::new().finish())), (None, None));
    }
}
