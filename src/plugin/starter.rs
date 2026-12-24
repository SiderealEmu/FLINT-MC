//! `flint --new-plugin <folder>`: a folder to write a plugin in, ready to build.
//!
//! The folder gets a copy of the Rust SDK this Flint was made with, so what is built there
//! fits this server, the guide is at hand, and nobody fetches Flint's whole history for it.
//! Run once more on the same folder, the command renews that copy and nothing else.

use super::runtime::{API, API_VERSION};
use std::path::Path;

const SDK_CARGO: &str = include_str!("../../plugin-sdk/Cargo.toml");
const SDK_CODE: &str = include_str!("../../plugin-sdk/src/lib.rs");
const SDK_AREA: &str = include_str!("../../plugin-sdk/src/area.rs");
const SDK_COMMAND: &str = include_str!("../../plugin-sdk/src/command.rs");
const SDK_BUILDING: &str = include_str!("../../plugin-sdk/src/building.rs");
const SDK_TCP: &str = include_str!("../../plugin-sdk/src/tcp.rs");
const SDK_WORDS: &str = include_str!("../../plugin-sdk/src/words.rs");
const SDK_LAND: &str = include_str!("../../plugin-sdk/src/land.rs");
const GUIDE: &str = include_str!("../../plugin-sdk/README.md");
const SDK_MIT: &str = include_str!("../../plugin-sdk/LICENSE-MIT");
const SDK_APACHE: &str = include_str!("../../plugin-sdk/LICENSE-APACHE");
/// The example the first code is taken from (the examples are built with every change of
/// Flint, so this cannot grow stale).
const HELLO: &str = include_str!("../../plugin-sdk/examples/hello/src/lib.rs");
/// And its tests (`flint --test-plugin`).
const HELLO_TESTS: &str = include_str!("../../plugin-sdk/examples/hello/tests/hello.test");
/// Where the SDK is in the plugin's folder.
const SDK: &str = "flint-plugin";
/// Where the pages are that the guide links to.
const PAGES: &str = "https://github.com/SiderealEmu/FLINT-MC/blob/main";

/// A text of ours as it is written on every system (git may have given it other line ends).
fn text(s: &str) -> String {
    s.replace("\r\n", "\n")
}

/// The files of the SDK's copy.
fn sdk() -> Vec<(String, String)> {
    let cargo = text(SDK_CARGO);
    // Without the examples and how those are built.
    let cargo = cargo.split_once("\n# The SDK and the example plugins build together").map_or(cargo.as_str(), |(own, _)| own);
    let guide = text(GUIDE).replace("](../", &format!("]({PAGES}/"));
    let guide = ["examples/", "js/"].iter().fold(guide, |g, d| g.replace(&format!("]({d}"), &format!("]({PAGES}/plugin-sdk/{d}")));
    [
        ("Cargo.toml", cargo.to_string()),
        ("src/lib.rs", text(SDK_CODE)),
        ("src/area.rs", text(SDK_AREA)),
        ("src/command.rs", text(SDK_COMMAND)),
        ("src/building.rs", text(SDK_BUILDING)),
        ("src/tcp.rs", text(SDK_TCP)),
        ("src/words.rs", text(SDK_WORDS)),
        ("src/land.rs", text(SDK_LAND)),
        ("wit/flint.wit", text(API)),
        ("README.md", guide),
        ("LICENSE-MIT", text(SDK_MIT)),
        ("LICENSE-APACHE", text(SDK_APACHE)),
    ]
    .into_iter()
    .map(|(name, text)| (format!("{SDK}/{name}"), text))
    .collect()
}

/// The name of the Rust type that is the plugin: `gems` is `GemsPlugin`. (Without the last
/// word a plugin called `player` would hide the SDK's `Player`.)
fn type_name(id: &str) -> String {
    let words = id.split(['-', '_']).filter(|w| !w.is_empty());
    let name: String = words.map(|w| w[..1].to_uppercase() + &w[1..]).collect();
    if name.ends_with("Plugin") && name != "Plugin" { name } else { name + "Plugin" }
}

/// The plugin's own files.
fn plugin(id: &str) -> Vec<(String, String)> {
    let cargo = format!(
        r#"[package]
# The plugin's id: its commands are also /{id}:<command>, its items {id}:<item>
name = "{id}"
version = "0.1.0"
edition = "2024"
description = "What it does"
authors = []

[lib]
crate-type = ["cdylib"]

[dependencies]
# Flint's plugin API {API_VERSION}, as the server that made this folder has it. For what newer versions
# have: `flint --new-plugin <this folder>` with a newer Flint. Plugins go on running on newer
# servers without that.
flint-plugin = {{ path = "{SDK}" }}

[workspace]

[profile.release]
opt-level = "s"
lto = true
strip = true
"#
    );
    let file = id.replace('-', "_");
    let name = type_name(id);
    let hello = text(HELLO);
    let code = hello.split_once("use flint_plugin::prelude::*;").map_or(hello.as_str(), |(_, code)| code);
    let code = [
        ("struct Hello;", format!("struct {name};")),
        ("for Hello {", format!("for {name} {{")),
        ("Ok(Hello)", format!("Ok({name})")),
        ("export!(Hello)", format!("export!({name})")),
    ]
    .into_iter()
    .fold(code.to_string(), |code, (from, to)| code.replace(from, &to));
    let code = format!(
        r"//! A plugin for Flint: a welcome message and a `/hello` command, the same for Java and
//! Bedrock players.
//!
//! `cargo build --release` makes `target/wasm32-wasip2/release/{file}.wasm`. Put that file into
//! the server's `plugins` folder and type `/plugins reload`.
//!
//! `flint --test-plugin` in this folder plays the tests in `tests`, without a game, for Java and
//! for Bedrock.
//!
//! All that a plugin can do, with examples: `{SDK}/README.md`.

use flint_plugin::prelude::*;{code}"
    );
    // The target every plugin is built for, so that nobody has to say it, and rustup fetches it.
    let toolchain = "[toolchain]\nchannel = \"stable\"\ntargets = [\"wasm32-wasip2\"]\n";
    let config = "[build]\ntarget = \"wasm32-wasip2\"\n";
    [
        ("Cargo.toml", cargo.as_str()),
        ("src/lib.rs", &code),
        ("tests/hello.test", &text(HELLO_TESTS)),
        ("rust-toolchain.toml", toolchain),
        (".cargo/config.toml", config),
        (".gitignore", "/target\n"),
    ]
    .into_iter()
    .map(|(name, text)| (name.to_string(), text.to_string()))
    .collect()
}

/// Make the folder, or renew the SDK in one that was made before. Says what was done and what
/// comes next.
pub fn make(folder: &Path) -> Result<String, String> {
    let shown = folder.display();
    let there = std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some());
    let write = |files: Vec<(String, String)>| {
        files.iter().try_for_each(|(name, text)| {
            let path = folder.join(name);
            let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, text));
            made.map_err(|e| format!("cannot write {}: {e}", path.display()))
        })
    };
    if there {
        let has = std::fs::read_to_string(folder.join(SDK).join("Cargo.toml")).unwrap_or_default();
        if !has.contains("name = \"flint-plugin\"") {
            return Err(format!("{shown} is not empty: name a new folder, or one that was made this way to renew the SDK in it"));
        }
        let old = has.lines().find_map(|l| l.strip_prefix("version = ")).map_or("?", |v| v.trim_matches('"'));
        write(sdk())?;
        return Ok(format!("{shown}/{SDK} is the SDK of plugin API {API_VERSION} now (it was {old}); nothing else was changed"));
    }
    let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let id = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let good = id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
    if !good || id == SDK {
        return Err(format!("\"{id}\" cannot be a plugin's name, which the folder's is: a small letter first, then a to z, 0 to 9, _ and -"));
    }
    write(plugin(&id))?;
    write(sdk())?;
    Ok(format!(
        "{shown} is a plugin now, for plugin API {API_VERSION}. It says hello; the code is in {shown}/src/lib.rs, the guide in {shown}/{SDK}/README.md. Next:\n  \
         cd {shown}\n  cargo build --release\n  flint --test-plugin\nand put target/wasm32-wasip2/release/{}.wasm into the server's plugins folder. (Rust is from https://rustup.rs.)",
        id.replace('-', "_")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All there is of the SDK is in the copy, and no more.
    #[test]
    fn the_copy_has_the_whole_sdk() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk");
        for d in ["src", "wit"] {
            let mut have: Vec<String> =
                std::fs::read_dir(root.join(d)).unwrap().map(|f| format!("{SDK}/{d}/{}", f.unwrap().file_name().to_string_lossy())).collect();
            let mut copied: Vec<String> = sdk().into_iter().map(|(n, _)| n).filter(|n| n.starts_with(&format!("{SDK}/{d}/"))).collect();
            have.sort();
            copied.sort();
            assert_eq!(have, copied);
        }
        let files: std::collections::HashMap<_, _> = sdk().into_iter().collect();
        let cargo: toml::Table = files["flint-plugin/Cargo.toml"].parse().unwrap();
        assert_eq!(cargo["package"]["version"].as_str(), Some(API_VERSION));
        assert!(cargo.contains_key("dependencies") && !cargo.contains_key("workspace") && !cargo.contains_key("profile"));
        // The guide's links that led to other files of Flint's lead there still.
        let guide = &files["flint-plugin/README.md"];
        assert!(!guide.contains("](examples/") && !guide.contains("](js/") && !guide.contains("](../") && guide.contains("/blob/main/plugin-sdk/examples/"));
    }

    #[test]
    fn a_new_plugins_folder() {
        let dir = std::env::temp_dir().join(format!("flint-starter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("ruby-shop");
        let said = make(&folder).unwrap();
        assert!(said.contains("release/ruby_shop.wasm"), "{said}");
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        let cargo: toml::Table = read("Cargo.toml").parse().unwrap();
        assert_eq!(cargo["package"]["name"].as_str(), Some("ruby-shop"));
        assert_eq!(cargo["dependencies"]["flint-plugin"]["path"].as_str(), Some("flint-plugin"));
        read("rust-toolchain.toml").parse::<toml::Table>().unwrap();
        read(".cargo/config.toml").parse::<toml::Table>().unwrap();
        let code = read("src/lib.rs");
        assert!(code.contains("impl Plugin for RubyShopPlugin {") && code.contains("export!(RubyShopPlugin)") && !code.contains(" Hello "), "{code}");

        assert!(!crate::playtest::script::Script::read(&read("tests/hello.test")).unwrap().tests.is_empty());

        // Once more: only the SDK is written again.
        std::fs::write(folder.join("src/lib.rs"), "// mine").unwrap();
        let sdk = folder.join("flint-plugin/Cargo.toml");
        std::fs::write(&sdk, read("flint-plugin/Cargo.toml").replace(API_VERSION, "0.60.0")).unwrap();
        let said = make(&folder).unwrap();
        assert!(said.contains("(it was 0.60.0)"), "{said}");
        assert_eq!(read("src/lib.rs"), "// mine");
        assert!(read("flint-plugin/Cargo.toml").contains(API_VERSION));

        // Not over somebody's files, and not under a name no plugin can have.
        assert!(make(&dir).unwrap_err().contains("is not empty"));
        assert!(make(&dir.join("Ruby Shop")).unwrap_err().contains("cannot be a plugin's name"));
        assert!(!dir.join("Ruby Shop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_of_types() {
        assert_eq!(type_name("ruby-shop_2"), "RubyShop2Plugin");
        assert_eq!(type_name("my-plugin"), "MyPlugin");
        assert_eq!(type_name("plugin"), "PluginPlugin");
    }
}
