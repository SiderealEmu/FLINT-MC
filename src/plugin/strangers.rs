//! What lies in the plugins folder and is made for other servers: a `.jar` for Paper, a mod, a script for Skript, an add-on for Bedrock. Whoever
//! moves here from Paper has a folder full of them. They do no harm, but who puts one there waits for something to happen:
//! so the server says what it is, and what does the same here if that is built in.

use super::runtime;
use crate::game::sim::ZipFile;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Where the guide tells what does here what well-known plugins do there.
const GUIDE: &str = "https://github.com/SiderealEmu/FLINT-MC/blob/main/plugin-sdk/guide/paper.md";

/// Flint's official plugins.
const OFFICIAL: &str = "https://github.com/SiderealEmu/FLINT-MC-PLUGINS";

/// A larger file is not looked into: what it is then is told by its ending.
const LARGEST: u64 = 200 << 20;

/// What a file is, where there may be several of them: one, and many.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Paper,
    Proxy,
    Fabric,
    Forge,
    Java,
    PocketMine,
    Skript,
    Modpack,
    AddOn,
}

impl Kind {
    fn said(self) -> (&'static str, &'static str) {
        match self {
            Kind::Paper => ("a plugin for Paper", "plugins for Paper"),
            Kind::Proxy => ("a plugin for a proxy", "plugins for a proxy"),
            Kind::Fabric => ("a mod for Fabric", "mods for Fabric"),
            Kind::Forge => ("a mod for Forge", "mods for Forge"),
            Kind::Java => ("a program in Java", "programs in Java"),
            Kind::PocketMine => ("a plugin for PocketMine", "plugins for PocketMine"),
            Kind::Skript => ("a script for Skript", "scripts for Skript"),
            Kind::Modpack => ("a modpack", "modpacks"),
            Kind::AddOn => ("an add-on or a pack for Bedrock's game", "add-ons or packs for Bedrock's game"),
        }
    }
}

/// What does the same here, by the names that the plugins and mods give themselves.
const HERE: [(&[&str], &str); 10] = [
    (&["luckperms", "permissionsex", "ultrapermissions", "groupmanager", "powerranks"], "Permissions, groups and ranks are built in: /perm"),
    (&["coreprotect", "prism", "logblock", "ledger"], "Who changed what, and how to take it back, is built in: /history"),
    (
        &["geyser-spigot", "geyser-fabric", "geyser-velocity", "floodgate", "viaversion", "viabackwards", "viarewind", "viafabric"],
        "Bedrock players and older versions of Java's game join Flint by themselves",
    ),
    (&["chunky"], "Flint can make land ahead by itself: [idle_terrain] in flint.toml"),
    (&["spark"], "What plugins cost is told by the server's console: plugins times"),
    (&["plugman", "plugmanx"], "Starting plugins anew is built in: /plugins reload"),
    (&["drivebackupv2", "backuper", "simplebackups", "textile_backup", "ftbbackups2", "fastback"], "Backups are built in: /backup"),
    (
        &["lithium", "ferritecore", "c2me", "krypton", "starlight", "scalablelux", "noisium", "alternate-current", "vmp", "moonrise", "modernfix"],
        "It makes Mojang's own server faster, and nothing is missing here without it",
    ),
    (&["essentials", "essentialsx"], "Flint's official plugins have an Essentials too"),
    (&["create"], "Flint's official plugins have a Create, for which players install nothing"),
];

/// What was found when the plugins were last loaded.
static FOUND: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Looks through the folder when the plugins are loaded, and tells the log what is new. `ids`: the plugins there are,
/// whose folders are their own.
pub fn look(folder: &Path, ids: &[String]) {
    let found = in_folder(folder, ids);
    let mut before = FOUND.lock();
    let new: Vec<&String> = found.iter().filter(|line| !before.contains(line)).collect();
    if !new.is_empty() {
        new.iter().for_each(|line| log::warn!("{line}"));
        log::warn!("{}", more());
    }
    *before = found;
}

/// A line for each thing in the folder that is no use here.
pub fn lines() -> Vec<String> {
    FOUND.lock().clone()
}

/// Where to go on from there.
pub fn more() -> String {
    format!("What does here what well-known plugins do there: {GUIDE} (Flint's official plugins: {OFFICIAL})")
}

/// What is in the folder that is made for others.
pub fn in_folder(folder: &Path, ids: &[String]) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| !runtime::is_plugin(p)).collect();
    files.sort();
    let mut told = Vec::new();
    // (Many of a kind are told in one breath.)
    let mut others: BTreeMap<Kind, Vec<String>> = BTreeMap::new();
    for path in files {
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() {
            if !ids.contains(&file) && path.join("pack.mcmeta").is_file() {
                told.push(format!("The folder {file} has a pack in it. Flint takes it as a plugin if it is called {file}.zip"));
            }
            continue;
        }
        let ending = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let (kind, name) = match ending.as_str() {
            "jar" => in_a_jar(&path),
            "phar" => (Kind::PocketMine, None),
            "sk" => (Kind::Skript, None),
            "mrpack" => (Kind::Modpack, None),
            "mcaddon" | "mcpack" => (Kind::AddOn, None),
            "rar" | "7z" | "tar" | "gz" | "tgz" | "xz" => {
                told.push(format!("{file} is packed in a way that Flint does not read: unpack it, and put what is in it into this folder"));
                continue;
            }
            "rs" | "py" | "go" | "java" | "kt" | "cs" => {
                told.push(format!("{file} is the source code of a plugin, which has to be built first: then there is a .wasm file"));
                continue;
            }
            _ => continue,
        };
        let name = name.unwrap_or_else(|| before_the_version(&file).to_string()).to_lowercase();
        match HERE.iter().find(|(names, _)| names.contains(&name.as_str())) {
            Some((_, here)) => told.push(format!("{file} is {}, which Flint cannot run. {here}", kind.said().0)),
            None => others.entry(kind).or_default().push(file),
        }
    }
    told.extend(others.into_iter().map(|(kind, files)| match &files[..] {
        [file] => format!("{file} is {}, which Flint cannot run", kind.said().0),
        [files @ .., last] => format!("{} and {last} are {}, which Flint cannot run", files.join(", "), kind.said().1),
        [] => String::new(),
    }));
    told
}

/// `EssentialsX` of `EssentialsX-2.21.0.jar`.
fn before_the_version(file: &str) -> &str {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    let version = name.char_indices().skip(1).find(|&(i, c)| c.is_ascii_digit() && name[..i].ends_with(['-', '_', ' ', 'v']));
    version.map_or(name, |(i, _)| name[..i].trim_end_matches(['v', '-', '_', ' ']))
}

/// What a `.jar` is, and what it calls itself.
fn in_a_jar(file: &Path) -> (Kind, Option<String>) {
    let zip = std::fs::metadata(file).ok().filter(|m| m.len() <= LARGEST).and_then(|_| ZipFile::new(std::fs::read(file).ok()?).ok());
    let Some(zip) = zip else { return (Kind::Java, None) };
    let text = |wanted: &str| {
        let at = zip.files().position(|(name, _)| name == wanted)?;
        Some(String::from_utf8_lossy(&zip.read_up_to(at, 64 << 10)?).into_owned())
    };
    // (Many are for several servers at once.)
    for (kind, file, key) in [
        (Kind::Paper, "paper-plugin.yml", "name:"),
        (Kind::Paper, "plugin.yml", "name:"),
        (Kind::Fabric, "fabric.mod.json", "\"id\""),
        (Kind::Fabric, "quilt.mod.json", "\"id\""),
        (Kind::Forge, "META-INF/neoforge.mods.toml", "modId"),
        (Kind::Forge, "META-INF/mods.toml", "modId"),
        (Kind::Proxy, "velocity-plugin.json", "\"id\""),
        (Kind::Proxy, "bungee.yml", "name:"),
    ] {
        if let Some(text) = text(file) {
            return (kind, named(&text, key));
        }
    }
    (Kind::Java, None)
}

/// The word behind the first `key` that begins a line, or stands in an object: `name: Essentials`, `"id": "lithium",`, `modId="create"`.
fn named(text: &str, key: &str) -> Option<String> {
    let after =
        text.match_indices(key).find(|(at, _)| text[..*at].trim_end_matches([' ', '\t']).ends_with(['\n', '{', ',']) || text[..*at].trim().is_empty())?;
    let word = text[after.0 + key.len()..].trim_start_matches([' ', '\t', ':', '=']);
    let word = word.trim_start_matches(['"', '\'']).split(['"', '\'', '\n', '\r', ',', '#']).next()?.trim();
    (!word.is_empty() && word.len() <= 64).then(|| word.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::zip::Zip;

    #[test]
    fn what_is_for_other_servers_is_named() {
        let dir = std::env::temp_dir().join(format!("flint-strangers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let jar = |name: &str, files: &[(&str, &str)]| {
            let mut zip = Zip::new();
            files.iter().for_each(|(name, text)| zip.file(name, text.as_bytes()));
            std::fs::write(dir.join(name), zip.finish()).unwrap();
        };
        assert_eq!(in_folder(&dir, &[]), [""; 0]);
        jar("LuckPerms-Bukkit-5.5.jar", &[("plugin.yml", "main: a.b\r\nname: LuckPerms\r\nversion: 5\r\n"), ("fabric.mod.json", "{}")]);
        jar("Zones.jar", &[("paper-plugin.yml", "name: 'Zones'\n")]);
        jar("Alone-1.2.jar", &[("plugin.yml", "x-name: Chunky\nname: Alone # mine\n")]);
        jar("lithium-fabric-0.15.jar", &[("fabric.mod.json", "{ \"schemaVersion\": 1,\n  \"id\": \"lithium\", \"version\": \"0.15\" }")]);
        jar("create.jar", &[("META-INF/mods.toml", "modLoader = \"x\"\n[[mods]]\nmodId=\"create\" #mandatory\n")]);
        jar("server.jar", &[("a/B.class", "")]);
        std::fs::write(dir.join("spark-1.10.119-bukkit.jar"), "no jar at all").unwrap();
        for name in ["hello.sk", "Marsh.mcaddon", "all.tar.gz", "shop.py", "notes.txt", "off.txt", "shop.wasm", "old.jar.disabled"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        for name in ["cool", "mine", "empty"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        ["cool", "mine"].iter().for_each(|name| std::fs::write(dir.join(name).join("pack.mcmeta"), "{}").unwrap());
        assert_eq!(
            in_folder(&dir, &["mine".into()]),
            [
                "LuckPerms-Bukkit-5.5.jar is a plugin for Paper, which Flint cannot run. Permissions, groups and ranks are built in: /perm",
                "all.tar.gz is packed in a way that Flint does not read: unpack it, and put what is in it into this folder",
                "The folder cool has a pack in it. Flint takes it as a plugin if it is called cool.zip",
                "create.jar is a mod for Forge, which Flint cannot run. Flint's official plugins have a Create, for which players install nothing",
                "lithium-fabric-0.15.jar is a mod for Fabric, which Flint cannot run. It makes Mojang's own server faster, and nothing is missing here without it",
                "shop.py is the source code of a plugin, which has to be built first: then there is a .wasm file",
                "spark-1.10.119-bukkit.jar is a program in Java, which Flint cannot run. What plugins cost is told by the server's console: plugins times",
                "Alone-1.2.jar and Zones.jar are plugins for Paper, which Flint cannot run",
                "server.jar is a program in Java, which Flint cannot run",
                "hello.sk is a script for Skript, which Flint cannot run",
                "Marsh.mcaddon is an add-on or a pack for Bedrock's game, which Flint cannot run",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_are_not_part_of_a_name() {
        for (file, name) in
            [("EssentialsX-2.21.0.jar", "EssentialsX"), ("Chunky_v1.4.jar", "Chunky"), ("c2me.jar", "c2me"), ("8ball.jar", "8ball"), ("é-1.jar", "é")]
        {
            assert_eq!(before_the_version(file), name);
        }
    }
}
