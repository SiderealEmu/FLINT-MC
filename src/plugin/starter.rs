//! `flint --new-plugin <folder> [java | kotlin | js | ts | python | go | csharp]`: a folder to write a plugin in, ready to build.
//!
//! The folder gets a copy of the SDK this Flint was made with (Rust's if no other language is said), so what is built there
//! fits this server, the guide is at hand, and nobody fetches Flint's whole history for it.
//! Run once more on the same folder, the command renews that copy and nothing else.

mod csharp;
mod github;
mod go;
mod java;
mod js;
mod python;
mod script;

use super::runtime::{API, API_VERSION};
use super::scripts;
use std::path::Path;

const SDK_CARGO: &str = include_str!("../../plugin-sdk/Cargo.toml");
const SDK_CODE: &str = include_str!("../../plugin-sdk/src/lib.rs");
const SDK_AREA: &str = include_str!("../../plugin-sdk/src/area.rs");
const SDK_COMMAND: &str = include_str!("../../plugin-sdk/src/command.rs");
const SDK_BUILDING: &str = include_str!("../../plugin-sdk/src/building.rs");
const SDK_TASKS: &str = include_str!("../../plugin-sdk/src/tasks.rs");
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
    ("packs.md", include_str!("../../plugin-sdk/guide/packs.md")),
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
const DEFAULTS: &str = include_str!("../../plugin-sdk/defaults.json");
const SDK_MIT: &str = include_str!("../../plugin-sdk/LICENSE-MIT");
const SDK_APACHE: &str = include_str!("../../plugin-sdk/LICENSE-APACHE");
/// The example the first code is taken from (the examples are built with every change of
/// Flint, so this cannot grow stale).
const HELLO: &str = include_str!("../../plugin-sdk/examples/hello/src/lib.rs");
/// And its tests (`flint --test-plugin`).
const HELLO_TESTS: &str = include_str!("../../plugin-sdk/examples/hello/tests/hello.test");
const AGENTS: &str = include_str!("starter/agents.md");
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
const ELSEWHERE: [&str; 8] = ["packs/", "examples", "csharp/", "go/", "js/", "python/", "java/", "defaults.json"];

/// The chapters, by their names in the copy, with links as in [`guide`].
fn chapters() -> impl Iterator<Item = (String, String)> {
    CHAPTERS.iter().map(|(name, chapter)| {
        let chapter = text(chapter).replace("](../../", &format!("]({PAGES}/"));
        let chapter = ELSEWHERE.iter().fold(chapter, |c, d| c.replace(&format!("](../{d}"), &format!("]({PAGES}/plugin-sdk/{d}")));
        (format!("guide/{name}"), chapter)
    })
}

/// What the SDK's copy in another language has besides that SDK: its page, the guide for all languages (in one folder there,
/// so that is GUIDE.md), the plugin API and the licences.
fn pages(language: &str, page: &str) -> Vec<(String, String)> {
    let ours = format!("]({PAGES}/plugin-sdk/{language}/");
    let page = text(page)
        .replace("](../README.md", "](GUIDE.md")
        .replace("](../wit/", "](wit/")
        .replace("](../guide/", "](guide/")
        .replace("](../", &format!("]({PAGES}/plugin-sdk/"))
        .replace("](examples/", &format!("{ours}examples/"));
    let own = format!("{ours}README.md");
    let mut all = vec![("README.md".to_string(), page), ("GUIDE.md".to_string(), guide().replace(&own, "](README.md"))];
    all.extend(chapters().map(|(name, chapter)| (name, chapter.replace("](../README.md", "](../GUIDE.md").replace(&own, "](../README.md"))));
    let rest = [("defaults.json", DEFAULTS), ("wit/flint.wit", API), ("LICENSE-MIT", SDK_MIT), ("LICENSE-APACHE", SDK_APACHE)];
    all.extend(rest.map(|(name, t)| (name.to_string(), text(t))));
    all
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
        ("src/tasks.rs", text(SDK_TASKS)),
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
# (The names of functions stay in, for what `plugins times <plugin> 10` and the log say about it.)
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

/// The languages, as far as their folders differ.
#[derive(Clone, Copy, PartialEq)]
enum Language {
    Rust,
    Java,
    Kotlin,
    JavaScript,
    TypeScript,
    Python,
    Go,
    CSharp,
}

impl Language {
    fn named(name: &str) -> Option<Language> {
        Some(match name.to_lowercase().as_str() {
            "rust" => Language::Rust,
            "java" => Language::Java,
            "kotlin" => Language::Kotlin,
            "javascript" | "js" => Language::JavaScript,
            "typescript" | "ts" => Language::TypeScript,
            "python" | "py" => Language::Python,
            "go" | "golang" => Language::Go,
            "csharp" | "c#" | "cs" => Language::CSharp,
            _ => return None,
        })
    }

    /// Which SDK is in a plugin's folder.
    fn of(folder: &Path) -> Option<Language> {
        [
            ("Cargo.toml", "name = \"flint-plugin\"", Language::Rust),
            ("settings.gradle.kts", "rootProject.name = \"flint-plugin\"", Language::Java),
            ("package.json", "\"name\": \"flint-plugin\"", Language::JavaScript),
            ("pyproject.toml", "name = \"flint-plugin\"", Language::Python),
            ("go.mod", "FLINT-MC/plugin-sdk/go", Language::Go),
            ("Flint.Plugin.targets", "<Project>", Language::CSharp),
        ]
        .into_iter()
        .find(|(file, says, _)| std::fs::read_to_string(folder.join(SDK).join(file)).is_ok_and(|t| t.contains(says)))
        .map(|l| l.2)
    }

    /// The files of the SDK's copy.
    fn sdk(self) -> Vec<(String, String)> {
        match self {
            Language::Rust => sdk(),
            Language::Java | Language::Kotlin => java::sdk(),
            Language::JavaScript | Language::TypeScript => js::sdk(),
            Language::Python => python::sdk(),
            Language::Go => go::sdk(),
            Language::CSharp => csharp::sdk(),
        }
    }

    /// What there is of it that is no text.
    fn bytes(self) -> Result<Option<(String, Vec<u8>)>, String> {
        if self == Language::CSharp { csharp::runner().map(Some) } else { Ok(None) }
    }

    /// The plugin's own files, the code first (or whichever begins with `src/`).
    fn plugin(self, id: &str) -> Vec<(String, String)> {
        match self {
            Language::Rust => plugin(id),
            Language::Java | Language::Kotlin => java::plugin(id, self == Language::Kotlin),
            Language::JavaScript | Language::TypeScript => js::plugin(id, self == Language::TypeScript),
            Language::Python => python::plugin(id),
            Language::Go => go::plugin(id),
            Language::CSharp => csharp::plugin(id),
        }
    }

    /// How a call of the API is spelled in it, and what the SDK's own page is about.
    fn says(self) -> (&'static str, &'static str) {
        match self {
            Language::Rust => ("`set_health`", "the guide: how plugins are written, and what they can do."),
            Language::Java => ("`setHealth`", "how plugins are written in Java."),
            Language::Kotlin => ("`setHealth`", "how plugins are written in Java and Kotlin."),
            Language::JavaScript => ("`setHealth`", "how plugins are written in JavaScript."),
            Language::TypeScript => ("`setHealth`", "how plugins are written in JavaScript and TypeScript."),
            Language::Python => ("`set_health`", "how plugins are written in Python."),
            Language::Go => ("`SetHealth`", "how plugins are written in Go."),
            Language::CSharp => ("`SetHealth`", "how plugins are written in C#."),
        }
    }

    /// What to type to build a plugin, what that makes, and where the tools for it are from.
    fn build(self, id: &str) -> (&'static str, String, &'static str) {
        match self {
            Language::Rust => {
                ("cargo build --release", format!("target/wasm32-wasip2/release/{}.wasm", id.replace('-', "_")), "Rust is from https://rustup.rs.")
            }
            Language::Java | Language::Kotlin => (
                "gradle build",
                format!("build/{id}.wasm"),
                "That takes a JDK, 21 or newer, from https://aws.amazon.com/corretto and Gradle from https://gradle.org/install. IntelliJ IDEA has \
                 both: open the folder with it.",
            ),
            Language::JavaScript | Language::TypeScript => {
                ("npm install\n  npm run build", format!("{id}.wasm"), "npm comes with Node.js, 20 or newer, from https://nodejs.org.")
            }
            Language::Python => (
                "python3 -m venv .venv\n  . .venv/bin/activate\n  pip install ./flint-plugin\n  flint-plugin build",
                format!("{id}.wasm"),
                "Python is from https://www.python.org, 3.11 or newer. On Windows it is `python`, and `.venv\\Scripts\\activate` for the second line.",
            ),
            Language::Go => ("go tool flint-plugin build", format!("{id}.wasm"), "Go is from https://go.dev/dl, 1.24 or newer."),
            Language::CSharp => {
                ("dotnet build", format!("bin/{id}.wasm"), "That takes the .NET SDK, 10 or newer, from https://dotnet.microsoft.com/download.")
            }
        }
    }
}

/// `AGENTS.md`, for whoever works on the plugin and has not seen Flint before, coding agents above all.
fn agents(language: Language, id: &str, code: &str) -> String {
    let ((build, made, tools), (spelled, page)) = (language.build(id), language.says());
    let build: Vec<&str> = build.lines().map(str::trim).collect();
    let guide = if language == Language::Rust { "README.md" } else { "GUIDE.md" };
    let parts = [
        ("{build}", build.join("\n")),
        ("{made}", made),
        ("{tools}", tools.to_string()),
        ("{spelled}", spelled.to_string()),
        ("{page}", page.to_string()),
        ("{guide}", guide.to_string()),
        ("{code}", code.to_string()),
        ("{sdk}", SDK.to_string()),
        ("{id}", id.to_string()),
    ];
    parts.into_iter().fold(text(AGENTS), |t, (from, to)| t.replace(from, &to))
}

/// Make the folder, or renew the SDK in one that was made before. Says what was done and what
/// comes next.
pub fn make(folder: &Path, language: Option<&str>) -> Result<String, String> {
    if language.is_none() && scripts::is_script(folder) {
        return script::make(folder);
    }
    let language = match language {
        None => None,
        Some(name) => Some(Language::named(name).ok_or_else(|| format!("no plugins are made in \"{name}\" this way: rust, java, kotlin, js, ts, python, go or csharp"))?),
    };
    let shown = folder.display();
    let there = std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some());
    let put = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, bytes));
        made.map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    let write = |files: Vec<(String, String)>| files.iter().try_for_each(|(name, text)| put(name, text.as_bytes()));
    if there {
        let Some(here) = Language::of(folder) else {
            return Err(format!("{shown} is not empty: name a new folder, or one that was made this way to renew the SDK in it"));
        };
        let api = std::fs::read_to_string(folder.join(SDK).join("wit/flint.wit")).unwrap_or_default();
        let old = api.lines().find_map(|l| l.strip_prefix("package flint:plugin@")).map_or("?", |v| v.trim_end_matches(';'));
        let bytes = here.bytes()?;
        write(here.sdk())?;
        bytes.iter().try_for_each(|(name, b)| put(name, b))?;
        // (Python's is not used where it lies.)
        let then = if here == Language::Python { format!(". `pip install ./{SDK}` puts it to use") } else { String::new() };
        return Ok(format!("{shown}/{SDK} is the SDK of plugin API {API_VERSION} now (it was {old}); nothing else was changed{then}"));
    }
    let full = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let id = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let good = id.starts_with(|c: char| c.is_ascii_lowercase()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'));
    if !good || id == SDK {
        return Err(format!("\"{id}\" cannot be a plugin's name, which the folder's is: a small letter first, then a to z, 0 to 9, _ and -"));
    }
    let language = language.unwrap_or(Language::Rust);
    let mut files = language.plugin(&id);
    files.push(github::workflow(language, &id));
    let code = files.iter().find(|f| f.0.starts_with("src/")).or(files.first()).map_or("", |f| &f.0).to_string();
    files.push(("AGENTS.md".into(), agents(language, &id, &code)));
    // (Claude Code reads this one.)
    files.push(("CLAUDE.md".into(), "@AGENTS.md\n".into()));
    let bytes = language.bytes()?;
    write(files)?;
    write(language.sdk())?;
    bytes.iter().try_for_each(|(name, b)| put(name, b))?;
    let (build, file, tools) = language.build(&id);
    Ok(format!(
        "{shown} is a plugin now, for plugin API {API_VERSION}. It says hello; the code is in {shown}/{code}, the guide in {shown}/{SDK}/README.md. Next:\n  \
         cd {shown}\n  {build}\n  flint --test-plugin\nand put {file} into the server's plugins folder. ({tools})\nOn GitHub, .github/workflows/plugin.yml builds and tests it after \
         every push, and publishes it."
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
        pages.extend(["csharp", "go", "java", "js", "python"].map(|l| format!("plugin-sdk/{l}/README.md")));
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

    /// All there is of the SDKs for other languages is in their copies, too.
    #[test]
    fn the_copies_have_the_whole_sdks() {
        fn walk(dir: &Path, name: &str, into: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap() {
                let f = f.unwrap();
                let own = f.file_name().to_string_lossy().into_owned();
                let whole = if name.is_empty() { own.clone() } else { format!("{name}/{own}") };
                if !f.file_type().unwrap().is_dir() {
                    into.push(whole);
                } else if !own.ends_with(".egg-info") && !NOT.contains(&own.as_str()) {
                    walk(&f.path(), &whole, into);
                }
            }
        }
        // (What is made there by building, what is for the SDKs' own tests, and what Flint itself has to run scripts.)
        const NOT: [&str; 15] = [
            "build", "scripts", ".gradle", ".kotlin", "examples", ".idea", "node_modules", "test", "tests", "__pycache__", ".venv", "runner", "made", "bin", "obj",
        ];
        const FILES: [&str; 4] = ["flint-plugin.d.ts", "package-lock.json", ".gitignore", "flint/layout.txt"];
        let all =
            [(Language::Java, "java"), (Language::TypeScript, "js"), (Language::Python, "python"), (Language::Go, "go"), (Language::CSharp, "csharp")];
        for (language, folder) in all {
            let mut have = Vec::new();
            walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk").join(folder), "", &mut have);
            have.retain(|f| !FILES.contains(&f.as_str()) && !f.ends_with(".pyi") && !f.starts_with("flint/api_") && !f.ends_with("_test.go"));
            have.extend(["GUIDE.md", "LICENSE-APACHE", "LICENSE-MIT", "defaults.json", "wit/flint.wit", ".gitignore"].map(String::from));
            have.extend(CHAPTERS.iter().map(|(name, _)| format!("guide/{name}")));
            have.sort();
            let files: std::collections::HashMap<_, _> = language.sdk().into_iter().collect();
            let mut copied: Vec<String> = files.keys().map(|n| n[SDK.len() + 1..].to_string()).collect();
            copied.sort();
            assert_eq!(have, copied);
            links_lead_somewhere(&files, "README.md");
            links_lead_somewhere(&files, "GUIDE.md");
        }
    }

    #[test]
    fn a_new_plugins_folder_in_a_script_language() {
        let dir = std::env::temp_dir().join(format!("flint-starter-scripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (language, code, project) in
            [("js", "plugin.js", "package.json"), ("TypeScript", "plugin.ts", "package.json"), ("python", "plugin.py", "pyproject.toml")]
        {
            let folder = dir.join(language).join("ruby-shop");
            let said = make(&folder, Some(language)).unwrap();
            assert!(said.contains(&format!("the code is in {}/{code}, ", folder.display())) && said.contains("\nand put ruby-shop.wasm into "), "{said}");
            let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
            assert!(read(project).contains("\"ruby-shop\"") && !read(project).contains("my-plugin"), "{}", read(project));
            if project == "package.json" {
                let project: serde_json::Value = serde_json::from_str(&read(project)).unwrap();
                assert_eq!((project["main"].as_str(), project["devDependencies"]["flint-plugin"].as_str()), (Some(code), Some("file:flint-plugin")));
                let config: serde_json::Value = serde_json::from_str(&read(if code == "plugin.ts" { "tsconfig.json" } else { "jsconfig.json" })).unwrap();
                assert_eq!(config["compilerOptions"]["checkJs"].as_bool(), (code == "plugin.js").then_some(true));
            }
            assert!(!crate::playtest::script::Script::read(&read("tests/hello.test")).unwrap().tests.is_empty());
            assert!(read("AGENTS.md").contains(&format!("The code is in `{code}`, and the build makes `ruby-shop.wasm`.")) && read("CLAUDE.md") == "@AGENTS.md\n");

            std::fs::write(folder.join(code), "mine").unwrap();
            std::fs::write(folder.join("flint-plugin/wit/flint.wit"), "package flint:plugin@0.60.0;\n").unwrap();
            let said = make(&folder, None).unwrap();
            assert!(said.contains("(it was 0.60.0)") && said.contains("pip install") == (language == "python"), "{said}");
            assert!(read(code) == "mine" && read("flint-plugin/wit/flint.wit").contains(API_VERSION));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What coding agents read first is there for every language, and leads to pages and parts of them that there are.
    #[test]
    fn agents_are_told_where_things_are() {
        use Language::*;
        for language in [Rust, Java, Kotlin, JavaScript, TypeScript, Python, Go, CSharp] {
            let (files, page) = (language.sdk(), agents(language, "ruby-shop", "the/code"));
            let read = |name: &str| files.iter().find(|f| f.0 == name).map(|f| f.1.clone());
            assert!(!page.contains(['{', '}']) && page.starts_with("# ruby-shop, ") && page.contains("`the/code`"), "{page}");
            let mut links = 0;
            for link in page.split("](").skip(1).filter_map(|l| l.split(')').next()) {
                let (file, part) = link.split_once('#').unwrap_or((link, ""));
                let there = read(file).unwrap_or_else(|| panic!("no {file}"));
                assert!(part.is_empty() || there.lines().any(|l| l.starts_with('#') && anchor(l.trim_start_matches('#').trim()) == part), "{link}");
                links += 1;
            }
            assert_eq!(links, 3);
            for name in ["wit/flint.wit", "guide/events.md", "guide/data.md"] {
                assert!(page.contains(&format!("`{SDK}/{name}`")) && read(&format!("{SDK}/{name}")).is_some());
            }
        }
    }

    #[test]
    fn a_new_plugins_folder_in_go() {
        let folder = std::env::temp_dir().join(format!("flint-starter-go-{}", std::process::id())).join("ruby-shop");
        let _ = std::fs::remove_dir_all(&folder);
        let said = make(&folder, Some("go")).unwrap();
        assert!(said.contains("/main.go, ") && said.contains("\n  go tool flint-plugin build\n") && said.contains("\nand put ruby-shop.wasm into "), "{said}");
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert!(read("main.go").contains("flint.NewPluginInfo(\"ruby-shop\", \"Ruby Shop\", ") && !read("main.go").contains("hello-go"));
        assert!(read("go.mod").starts_with("module example.com/ruby-shop\n") && read("flint-plugin/go.mod").starts_with("module github.com/"));
        assert!(!crate::playtest::script::Script::read(&read("tests/hello.test")).unwrap().tests.is_empty());

        std::fs::write(folder.join("main.go"), "mine").unwrap();
        std::fs::write(folder.join("flint-plugin/wit/flint.wit"), "package flint:plugin@0.60.0;\n").unwrap();
        assert!(make(&folder, None).unwrap().contains("(it was 0.60.0)"));
        assert!(read("main.go") == "mine" && read("flint-plugin/wit/flint.wit").contains(API_VERSION));
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn a_new_plugins_folder_in_csharp() {
        let folder = std::env::temp_dir().join(format!("flint-starter-csharp-{}", std::process::id())).join("ruby-shop");
        let _ = std::fs::remove_dir_all(&folder);
        let made = make(&folder, Some("C#"));
        if made.as_ref().is_err_and(|e| e.contains("built without")) {
            assert!(std::env::var_os("FLINT_REQUIRE_CSHARP_PLUGIN").is_none() && !folder.exists(), "bash plugin-sdk/csharp/runner/build.sh");
            return;
        }
        let said = made.unwrap();
        assert!(said.contains("/RubyShopPlugin.cs, ") && said.contains("\n  dotnet build\n") && said.contains("\nand put bin/ruby-shop.wasm into "), "{said}");
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert!(read("RubyShopPlugin.cs").contains("class RubyShopPlugin : Plugin\n"));
        let project = read("ruby-shop.csproj");
        assert!(project.contains("<Title>Ruby Shop</Title>") && project.contains("\"flint-plugin/Flint.Plugin.targets\"") && !project.contains(".."));
        assert!(std::fs::read(folder.join("flint-plugin/runner.wasm")).unwrap().starts_with(b"\0asm"));
        assert!(!crate::playtest::script::Script::read(&read("tests/hello.test")).unwrap().tests.is_empty());

        std::fs::write(folder.join("RubyShopPlugin.cs"), "mine").unwrap();
        std::fs::write(folder.join("flint-plugin/runner.wasm"), "old").unwrap();
        std::fs::write(folder.join("flint-plugin/wit/flint.wit"), "package flint:plugin@0.60.0;\n").unwrap();
        assert!(make(&folder, None).unwrap().contains("(it was 0.60.0)"));
        assert!(read("RubyShopPlugin.cs") == "mine" && read("flint-plugin/wit/flint.wit").contains(API_VERSION));
        assert!(std::fs::read(folder.join("flint-plugin/runner.wasm")).unwrap().starts_with(b"\0asm"));
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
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
        assert!(make(&dir.join("x"), Some("cobol")).unwrap_err().contains("rust, java, kotlin, js, ts, python, go or csharp"));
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
