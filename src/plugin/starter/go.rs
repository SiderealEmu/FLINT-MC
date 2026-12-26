//! `flint --new-plugin <folder> go`: what the folder of a plugin in Go has.

use super::{SDK, pages, text};

/// The files of `plugin-sdk/go`, by their names there.
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../plugin-sdk/go/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files! {
    ".gitignore"
    "flint/area.go"
    "flint/building.go"
    "flint/commands.go"
    "flint/data.go"
    "flint/land.go"
    "flint/memory.go"
    "flint/menus.go"
    "flint/places.go"
    "flint/plugin.go"
    "flint/settings.go"
    "flint/tasks.go"
    "flint/words.go"
    "flint-plugin/abi.go"
    "flint-plugin/generate.go"
    "flint-plugin/main.go"
    "flint-plugin/module.go"
    "flint-plugin/names.go"
    "flint-plugin/wit.go"
    "go.mod"
};
const PAGE: &str = include_str!("../../../plugin-sdk/go/README.md");

/// The example the first code is taken from. (It is built with every change of Flint, so this cannot grow stale.)
const HELLO: &str = include_str!("../../../plugin-sdk/go/examples/hello-go/main.go");
const HELLO_TESTS: &str = include_str!("../../../plugin-sdk/go/examples/hello-go/tests/hello.test");
/// The SDK's name as a module of Go's.
const MODULE: &str = "github.com/SiderealEmu/FLINT-MC/plugin-sdk/go";

/// The files of the SDK's copy.
pub fn sdk() -> Vec<(String, String)> {
    let mut all = pages("go", PAGE);
    all.extend(FILES.iter().map(|&(name, t)| (name.to_string(), text(t))));
    all.into_iter().map(|(name, text)| (format!("{SDK}/{name}"), text)).collect()
}

/// The plugin's own files.
pub fn plugin(id: &str) -> Vec<(String, String)> {
    let name: Vec<String> = id.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| w[..1].to_uppercase() + &w[1..]).collect();
    let code = text(HELLO).replace("\"hello-go\", \"Hello Go\"", &format!("\"{id}\", \"{}\"", name.join(" ")));
    let module = format!(
        "module example.com/{id}

go 1.24

require {MODULE} v0.0.0

// Flint's plugin SDK, as the server that made this folder has it. For what newer versions have:
// `flint --new-plugin <this folder>` with a newer Flint. Plugins go on running on newer servers without that.
replace {MODULE} => ./{SDK}

// go tool flint-plugin build
tool {MODULE}/flint-plugin
"
    );
    [("main.go", code), ("go.mod", module), ("tests/hello.test", text(HELLO_TESTS)), (".gitignore", "/*.wasm\n".into())]
        .map(|(name, text)| (name.to_string(), text))
        .into()
}
