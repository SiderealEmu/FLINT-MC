//! `flint --new-plugin <folder> [java | kotlin]`: a folder to write a plugin in, ready to build.
//!
//! The folder gets a copy of the SDK this Flint was made with (Rust's if no other language is said), so what is built there
//! fits this server, the guide is at hand, and nobody fetches Flint's whole history for it.
//! Run once more on the same folder, the command renews that copy and nothing else.

mod java;

use super::runtime::{API, API_VERSION};
use std::path::Path;

const SDK_CARGO: &str = include_str!("../../plugin-sdk/Cargo.toml");
const SDK_CODE: &str = include_str!("../../plugin-sdk/src/lib.rs");
const SDK_AREA: &str = include_str!("../../plugin-sdk/src/area.rs");
const SDK_COMMAND: &str = include_str!("../../plugin-sdk/src/command.rs");
const SDK_BUILDING: &str = include_str!("../../plugin-sdk/src/building.rs");
const SDK_TCP: &str = include_str!("../../plugin-sdk/src/tcp.rs");
const SDK_SETTINGS: &str = include_str!("../../plugin-sdk/src/settings.rs");
const SDK_WORDS: &str = include_str!("../../plugin-sdk/src/words.rs");
const SDK_LAND: &str = include_str!("../../plugin-sdk/src/land.rs");
const GUIDE: &str = include_str!("../../plugin-sdk/README.md");
/// The chapters of the guide, which its first page has a table of.
const CHAPTERS: &[(&str, &str)] = &[
    ("events.md", include_str!("../../plugin-sdk/guide/events.md")),
    ("texts.md", include_str!("../../plugin-sdk/guide/texts.md")),
    ("screens.md", include_str!("../../plugin-sdk/guide/screens.md")),
    ("players.md", include_str!("../../plugin-sdk/guide/players.md")),
    ("items.md", include_str!("../../plugin-sdk/guide/items.md")),
    ("blocks.md", include_str!("../../plugin-sdk/guide/blocks.md")),
    ("machines.md", include_str!("../../plugin-sdk/guide/machines.md")),
    ("mobs.md", include_str!("../../plugin-sdk/guide/mobs.md")),
    ("land.md", include_str!("../../plugin-sdk/guide/land.md")),
    ("game.md", include_str!("../../plugin-sdk/guide/game.md")),
    ("sounds.md", include_str!("../../plugin-sdk/guide/sounds.md")),
    ("server.md", include_str!("../../plugin-sdk/guide/server.md")),
    ("data.md", include_str!("../../plugin-sdk/guide/data.md")),
    ("examples.md", include_str!("../../plugin-sdk/guide/examples.md")),
    ("paper.md", include_str!("../../plugin-sdk/guide/paper.md")),
];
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

/// The guide, with links that lead to Flint's pages where the copy does not have what they are about.
fn guide() -> String {
    let guide = text(GUIDE).replace("](../", &format!("]({PAGES}/"));
    ELSEWHERE.iter().fold(guide, |g, d| g.replace(&format!("]({d}"), &format!("]({PAGES}/plugin-sdk/{d}")))
}

/// What of the SDK is not in a plugin's folder.
const ELSEWHERE: [&str; 5] = ["examples", "js/", "python/", "java/", "defaults.json"];

/// The chapters, by their names in the copy, with links as in [`guide`].
fn chapters() -> impl Iterator<Item = (String, String)> {
    CHAPTERS.iter().map(|(name, chapter)| {
        let chapter = text(chapter).replace("](../../", &format!("]({PAGES}/"));
        let chapter = ELSEWHERE.iter().fold(chapter, |c, d| c.replace(&format!("](../{d}"), &format!("]({PAGES}/plugin-sdk/{d}")));
        (format!("guide/{name}"), chapter)
    })
}

/// The files of the SDK's copy.
fn sdk() -> Vec<(String, String)> {
    let cargo = text(SDK_CARGO);
    // Without the examples and how those are built.
    let cargo = cargo.split_once("\n# The SDK and the example plugins build together").map_or(cargo.as_str(), |(own, _)| own);
    [
        ("Cargo.toml", cargo.to_string()),
        ("src/lib.rs", text(SDK_CODE)),
        ("src/area.rs", text(SDK_AREA)),
        ("src/command.rs", text(SDK_COMMAND)),
        ("src/building.rs", text(SDK_BUILDING)),
        ("src/tcp.rs", text(SDK_TCP)),
        ("src/settings.rs", text(SDK_SETTINGS)),
        ("src/words.rs", text(SDK_WORDS)),
        ("src/land.rs", text(SDK_LAND)),
        ("wit/flint.wit", text(API)),
        ("README.md", guide()),
        ("LICENSE-MIT", text(SDK_MIT)),
        ("LICENSE-APACHE", text(SDK_APACHE)),
    ]
    .into_iter()
    .map(|(name, text)| (name.to_string(), text))
    .chain(chapters())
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
# (The names of functions stay in, for what `/plugins times <plugin> 10` and the log say about it.)
strip = "debuginfo"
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
//! the server's `plugins` folder and type `/plugins reload changed`.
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
pub fn make(folder: &Path, language: Option<&str>) -> Result<String, String> {
    let kotlin = match language.map(str::to_lowercase).as_deref() {
        None | Some("rust") => None,
        Some("java") => Some(false),
        Some("kotlin") => Some(true),
        Some("javascript" | "js" | "typescript" | "ts") => return Err(format!("for JavaScript and TypeScript see {PAGES}/plugin-sdk/js/README.md")),
        Some("python") => return Err(format!("for Python see {PAGES}/plugin-sdk/python/README.md")),
        Some(other) => return Err(format!("no plugins are made in \"{other}\" this way: rust, java or kotlin")),
    };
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
        let read = |name: &str| std::fs::read_to_string(folder.join(SDK).join(name)).unwrap_or_default();
        let rust = read("Cargo.toml").contains("name = \"flint-plugin\"");
        if !rust && !read("settings.gradle.kts").contains("rootProject.name = \"flint-plugin\"") {
            return Err(format!("{shown} is not empty: name a new folder, or one that was made this way to renew the SDK in it"));
        }
        let api = read("wit/flint.wit");
        let old = api.lines().find_map(|l| l.strip_prefix("package flint:plugin@")).map_or("?", |v| v.trim_end_matches(';'));
        write(if rust { sdk() } else { java::sdk() })?;
        return Ok(format!("{shown}/{SDK} is the SDK of plugin API {API_VERSION} now (it was {old}); nothing else was changed"));
    }
    let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let id = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let good = id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
    if !good || id == SDK {
        return Err(format!("\"{id}\" cannot be a plugin's name, which the folder's is: a small letter first, then a to z, 0 to 9, _ and -"));
    }
    if let Some(kotlin) = kotlin {
        let files = java::plugin(&id, kotlin);
        let code = files.iter().find(|f| f.0.starts_with("src/")).map_or("src", |f| &f.0).to_string();
        write(files)?;
        write(java::sdk())?;
        return Ok(format!(
            "{shown} is a plugin now, for plugin API {API_VERSION}. It says hello; the code is in {shown}/{code}, the guide in {shown}/{SDK}/README.md. Next:\n  \
             cd {shown}\n  gradle build\n  flint --test-plugin\nand put build/{id}.wasm into the server's plugins folder. (That takes a JDK, 21 or newer, from \
             https://aws.amazon.com/corretto and Gradle from https://gradle.org/install. IntelliJ IDEA has both: open the folder with it.)"
        ));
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
        for d in ["src", "wit", "guide"] {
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
        links_lead_somewhere(&files, "README.md");
    }

    /// Where a link of a page leads to, both seen from the same folder.
    fn from(page: &str, link: &str) -> String {
        let mut way: Vec<&str> = page.split('/').collect();
        way.pop();
        for part in link.split('/') {
            match part {
                ".." => drop(way.pop()),
                part => way.push(part),
            }
        }
        way.join("/")
    }

    /// The links of the pages in a copy lead to files that are in it, or to Flint's own pages.
    fn links_lead_somewhere(files: &std::collections::HashMap<String, String>, first: &str) {
        assert!(files[&format!("{SDK}/{first}")].contains("](https://github.com/SiderealEmu/FLINT-MC/blob/main/plugin-sdk/"));
        let pages = files.iter().filter(|(name, _)| **name == format!("{SDK}/{first}") || name.contains("/guide/"));
        for (page, text) in pages {
            for link in text.split("](").skip(1).filter_map(|l| l.split([')', '#']).next()) {
                let there = from(page, link);
                let there = link.is_empty() || link.starts_with("http") || files.contains_key(&there) || !link.contains(['.', '/']);
                assert!(there || files.keys().any(|f| f.starts_with(&(from(page, link) + "/"))), "{page} has a link to {link}");
                if let Some(ours) = link.strip_prefix(PAGES) {
                    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).join(&ours[1..]).exists(), "{page} has a link to {link}");
                }
            }
        }
    }

    /// The part of a page's address that leads to a heading, as GitHub makes it.
    fn anchor(heading: &str) -> String {
        let kept = heading.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'));
        kept.map(|c| if c == ' ' { '-' } else { c.to_ascii_lowercase() }).collect()
    }

    /// The table under "What a plugin can do" names every part of every chapter once, and links to
    /// a part of the guide lead to one that is there, whatever page of ours they are on.
    #[test]
    fn the_guide_lists_what_is_in_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |page: &str| text(&std::fs::read_to_string(root.join(page)).unwrap());
        let mut guide = vec!["plugin-sdk/README.md".to_string()];
        guide.extend(CHAPTERS.iter().map(|(name, _)| format!("plugin-sdk/guide/{name}")));
        let mut parts = std::collections::HashSet::new();
        for page in &guide {
            for heading in read(page).lines().filter(|l| l.starts_with("##")) {
                assert!(parts.insert((page.clone(), anchor(heading.trim_start_matches('#').trim()))), "{page} has two parts called \"{heading}\"");
            }
        }

        let mut pages = guide.clone();
        pages.extend(["README.md", "TODO.md", "companion/README.md"].map(String::from));
        pages.extend(["java", "js", "python"].map(|l| format!("plugin-sdk/{l}/README.md")));
        let docs = std::fs::read_dir(root.join("docs")).unwrap().map(|f| format!("docs/{}", f.unwrap().file_name().to_string_lossy()));
        pages.extend(docs.filter(|f| f.ends_with(".md")));
        for page in &pages {
            for link in read(page).split("](").skip(1).filter_map(|l| l.split(')').next()) {
                let Some((there, part)) = link.split_once('#') else { continue };
                let there = if there.is_empty() { page.clone() } else { from(page, there) };
                assert!(!guide.contains(&there) || parts.contains(&(there.clone(), part.to_string())), "{page}: {there} has no part #{part}");
            }
        }

        let first = read(&guide[0]);
        let (_, table) = first.split_once("\n## What a plugin can do\n").unwrap();
        let (table, _) = table.split_once("\n## ").unwrap();
        for (name, chapter) in CHAPTERS.iter().filter(|c| c.0 != "examples.md") {
            for part in text(chapter).lines().filter_map(|l| l.strip_prefix("## ")) {
                assert_eq!(table.matches(&format!("[{part}](guide/{name}#{})", anchor(part))).count(), 1, "the table does not name \"{part}\" once");
            }
        }
        assert!(table.contains("](guide/examples.md)"));
    }

    /// All there is of the SDK for Java and Kotlin is in its copy, too.
    #[test]
    fn the_copy_has_the_whole_java_sdk() {
        fn walk(dir: &Path, name: &str, into: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap() {
                let f = f.unwrap();
                let own = f.file_name().to_string_lossy().into_owned();
                let whole = if name.is_empty() { own.clone() } else { format!("{name}/{own}") };
                if !f.file_type().unwrap().is_dir() {
                    into.push(whole);
                } else if !["build", ".gradle", ".kotlin", "examples", ".idea"].contains(&own.as_str()) {
                    walk(&f.path(), &whole, into);
                }
            }
        }
        let mut have = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/java"), "", &mut have);
        have.extend(["GUIDE.md", "LICENSE-APACHE", "LICENSE-MIT", "defaults.json", "wit/flint.wit"].map(String::from));
        have.extend(CHAPTERS.iter().map(|(name, _)| format!("guide/{name}")));
        have.sort();
        let files: std::collections::HashMap<_, _> = java::sdk().into_iter().collect();
        let mut copied: Vec<String> = files.keys().map(|n| n[SDK.len() + 1..].to_string()).collect();
        copied.sort();
        assert_eq!(have, copied);
        links_lead_somewhere(&files, "README.md");
        links_lead_somewhere(&files, "GUIDE.md");
    }

    #[test]
    fn a_new_plugins_folder_in_java() {
        let dir = std::env::temp_dir().join(format!("flint-starter-java-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (language, code) in [("java", "src/main/java/rubyshop/RubyShopPlugin.java"), ("Kotlin", "src/main/kotlin/rubyshop/RubyShopPlugin.kt")] {
            let folder = dir.join(language).join("ruby-shop");
            let said = make(&folder, Some(language)).unwrap();
            assert!(said.contains(code) && said.contains("build/ruby-shop.wasm"), "{said}");
            let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
            assert!(read("settings.gradle.kts").contains("\nrootProject.name = \"ruby-shop\"\n"));
            assert_eq!(read("settings.gradle.kts").matches("includeBuild(\"flint-plugin\")").count(), 2);
            assert!(read("build.gradle.kts").contains("main = \"rubyshop.RubyShopPlugin\""));
            assert!(read(code).starts_with("package rubyshop") && read(code).contains("class RubyShopPlugin") && !read(code).contains("HelloPlugin"));
            assert!(!crate::playtest::script::Script::read(&read("tests/hello.test")).unwrap().tests.is_empty());

            // Once more, and it need not be said again which language it is.
            std::fs::write(folder.join(code), "// mine").unwrap();
            std::fs::write(folder.join("flint-plugin/wit/flint.wit"), "package flint:plugin@0.60.0;\n").unwrap();
            let said = make(&folder, None).unwrap();
            assert!(said.contains("(it was 0.60.0)"), "{said}");
            assert!(read(code) == "// mine" && read("flint-plugin/wit/flint.wit").contains(API_VERSION));
        }
        assert!(make(&dir.join("x"), Some("cobol")).unwrap_err().contains("rust, java or kotlin"));
        let _ = std::fs::remove_dir_all(&dir);
        // A package has no name that is a word of the language.
        let first = |id: &str| java::plugin(id, false)[2].0.clone();
        assert_eq!(first("new"), "src/main/java/newplugin/NewPlugin.java");
        assert_eq!(first("my-plugin"), "src/main/java/myplugin/MyPlugin.java");
    }

    #[test]
    fn a_new_plugins_folder() {
        let dir = std::env::temp_dir().join(format!("flint-starter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("ruby-shop");
        let said = make(&folder, None).unwrap();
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
        let api = folder.join("flint-plugin/wit/flint.wit");
        std::fs::write(&api, read("flint-plugin/wit/flint.wit").replace(API_VERSION, "0.60.0")).unwrap();
        let said = make(&folder, None).unwrap();
        assert!(said.contains("(it was 0.60.0)"), "{said}");
        assert_eq!(read("src/lib.rs"), "// mine");
        assert!(read("flint-plugin/wit/flint.wit").contains(API_VERSION));

        // Not over somebody's files, and not under a name no plugin can have.
        assert!(make(&dir, None).unwrap_err().contains("is not empty"));
        assert!(make(&dir.join("Ruby Shop"), None).unwrap_err().contains("cannot be a plugin's name"));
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
