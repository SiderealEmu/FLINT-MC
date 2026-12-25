//! Data packs: the built-in `vanilla` pack, the built-in feature packs that turn on an
//! experiment, and the world's `datapacks` folder (folders and zip files, vanilla
//! `FolderRepositorySource`), which of them are enabled (level.dat `DataPacks`), and reading
//! their files (with `pack.mcmeta` overlays and filters).

use super::packmeta::{self, Filter};
use crate::game::features::{Features, Flag};
use crate::game::predicate::json_tag;
use crate::game::{codec, component_format, plugin_packs};
use crate::memory::Cold;
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use log::Level;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::Hasher;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(in crate::game::sim) struct Pack {
    /// `vanilla` or `file/<name>`.
    pub id: String,
    pub title: Text,
    pub description: Text,
    pub built_in: bool,
    /// The experiments the pack needs (pack.mcmeta `features.enabled`): it is only enabled
    /// in a world that has them.
    pub features: Features,
    /// A built-in feature pack (vanilla `PackSource.FEATURE`): never added by itself, and it
    /// cannot be disabled.
    pub feature_pack: bool,
    src: Src,
    /// Overlay directories that apply to this version, lowest priority first.
    overlays: Vec<String>,
    /// What it takes away of the packs below it.
    filter: Option<Filter>,
}

/// The files of the selected packs that count (`FallbackResourceManager`).
#[derive(Default)]
pub(in crate::game::sim) struct Counting {
    /// By path below `data/`: the file of the highest pack that has it, or of a tag those of all of
    /// them, each with its pack's place in the selection.
    pub files: BTreeMap<String, Vec<(usize, Raw)>>,
    /// What plugins change in a file that is still there (`Pack::merges`), with their place.
    pub merges: Vec<(usize, &'static str, &'static [u8])>,
    /// Vanilla's own files that a pack takes away ("recipe/stick", tags and all).
    pub gone: BTreeSet<&'static str>,
    /// Vanilla's structure templates that a pack takes away.
    pub gone_templates: HashSet<&'static str>,
    /// What is told of files that have no valid name: vanilla passes over them.
    pub ignored: Vec<String>,
}

/// A pack's file as it lies there: what is packed is unpacked by who wants to read it.
pub(in crate::game::sim) enum Raw {
    Read(Vec<u8>),
    /// A plugin's.
    Own(Cold),
    /// Which file of a zip file it is.
    Zipped(Arc<Zip>, usize),
}

impl Raw {
    /// Its bytes. Err: the zip file is damaged there.
    pub fn read(&self) -> Result<Cow<'_, [u8]>, String> {
        match self {
            Raw::Read(b) => Ok(Cow::Borrowed(b)),
            Raw::Own(b) => b.read().map(Cow::Owned).map_err(|e| format!("it cannot be read back: {e}")),
            Raw::Zipped(zip, at) => zip.read(*at).map(Cow::Owned).ok_or_else(|| "it cannot be unpacked: the zip file is damaged".into()),
        }
    }

    /// The file for later, None if it is damaged.
    pub fn keep(&self) -> Option<Cold> {
        match self {
            Raw::Own(b) => Some(b.clone()),
            _ => self.read().ok().map(|b| Cold::new(b.into_owned())),
        }
    }

    /// The JSON in it.
    pub fn json(&self) -> Result<serde_json::Value, String> {
        crate::data::packjson::read(&self.read()?).map_err(|e| e.to_string())
    }

    /// A number that tells it from what stood there before (what is packed is not unpacked for it).
    pub fn mark(&self) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        match self {
            Raw::Read(b) => h.write(b),
            Raw::Own(b) => h.write(&b.read().unwrap_or_default()),
            Raw::Zipped(zip, at) => {
                h.write_u16(zip.entries[*at].1);
                h.write(zip.packed(*at).unwrap_or_default());
            }
        }
        h.finish()
    }
}

/// Whether a file's path below `data/` is none (`Identifier.isValidNamespace`, `isValidPath`), and
/// the words for it, if it is told.
fn bad_name(path: &str, pack: &str) -> Option<Option<String>> {
    let fine = |s: &str, more: &str| s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c) || more.contains(c));
    match path.split_once('/') {
        Some((ns, _)) if !fine(ns, "") => Some(Some(format!("Non [a-z0-9_.-] character in namespace {ns} in pack {pack}, ignoring"))),
        // (A `.DS_Store` beside the namespaces.)
        None if !fine(path, "") => Some(Some(format!("Non [a-z0-9_.-] character in namespace {path} in pack {pack}, ignoring"))),
        Some((ns, rest)) if !fine(rest, "/") => Some(searched(path).then(|| format!("Invalid path in data pack {pack}: {ns}:{rest}, ignoring"))),
        _ => None,
    }
}

fn is_tag(path: &str) -> bool {
    path.split_once('/').is_some_and(|(_, rest)| rest.starts_with("tags/"))
}

/// Whether a file lies in a folder that is searched when packs are read. (Vanilla sees no other
/// ones: a `.DS_Store` beside them, a licence. Structures it looks up one by one.)
fn searched(path: &str) -> bool {
    use crate::data::start_files::REGISTRIES;
    use crate::game::{loot, predicate};
    let Some((_, rest)) = path.split_once('/') else { return false };
    let below = |dir: &str| rest.strip_prefix(dir).is_some_and(|r| r.starts_with('/'));
    if let Some(tag) = rest.strip_prefix("tags/") {
        return below("tags/function") || super::packtags::split(tag).is_some();
    }
    ["function", "advancement", "recipe"].iter().chain(&predicate::PACK_DIRS).chain(&loot::PACK_DIRS).chain(&REGISTRIES).any(|d| below(d))
}

/// Which files count, with these packs on, the last one on top.
pub(in crate::game::sim) fn counting(found: &[Pack], selected: &[String]) -> Counting {
    let mut out = Counting::default();
    let (data, templates) = (crate::vanilla::datapack(), crate::vanilla::structures());
    let mut vanilla_below = false;
    for (at, id) in selected.iter().enumerate() {
        let Some(pack) = found.iter().find(|p| &p.id == id) else { continue };
        if let Some(f) = &pack.filter {
            out.files.retain(|path, _| !f.takes(path));
            out.merges.retain(|(_, path, _)| !f.takes(path));
            if vanilla_below && f.has_namespace("minecraft") {
                out.gone.extend(data.names().filter(|n| f.has_path(&format!("{n}.json"))));
                out.gone_templates.extend(templates.names().filter(|n| f.has_path(&format!("structure/{n}.nbt"))));
            }
        }
        if matches!(pack.src, Src::BuiltIn) {
            vanilla_below = true;
            out.files.retain(|path, _| {
                let own = path.strip_prefix("minecraft/").filter(|_| !is_tag(path));
                !own.is_some_and(|p| p.strip_suffix(".json").is_some_and(|p| data.contains(p)) || p.strip_prefix("structure/").and_then(|p| p.strip_suffix(".nbt")).is_some_and(|p| templates.contains(p)))
            });
        }
        for (path, bytes) in pack.data_files() {
            if let Some(why) = bad_name(&path, id) {
                // (A namespace is told once.)
                out.ignored.extend(why.filter(|w| !out.ignored.contains(w)));
                continue;
            }
            let tag = is_tag(&path);
            let stack = out.files.entry(path).or_default();
            if !tag {
                stack.clear();
            }
            stack.push((at, bytes));
        }
        out.merges.extend(pack.merges().iter().map(|(path, bytes)| (at, path.as_str(), bytes.as_slice())));
    }
    out
}

enum Src {
    /// The vanilla pack: its files are the game's own (`vanilla::datapack`).
    BuiltIn,
    /// A feature pack, which comes with the game too.
    Experiment(Flag),
    Folder(PathBuf),
    Zip(PathBuf),
    /// What a plugin brings: its place in `plugin_packs::get`.
    Plugin(usize),
}

impl Pack {
    /// A plugin's files: on for as long as the plugin is there.
    pub fn of_plugin(&self) -> bool {
        matches!(self.src, Src::Plugin(_))
    }

    /// The changes to parts of files (JSON merge patches) that come after `data_files`.
    pub fn merges(&self) -> &'static [(String, Vec<u8>)] {
        match self.src {
            Src::Plugin(i) => &plugin_packs::get()[i].merges,
            _ => &[],
        }
    }

    /// Vanilla `Pack.getChatLink`: `[id (world)]` in green (enabled) or red, with the title
    /// and description on hover.
    pub fn chat_link(&self, enabled: bool) -> Text {
        let source = if self.feature_pack {
            "pack.source.feature"
        } else if self.built_in {
            "pack.source.builtin"
        } else {
            "pack.source.world"
        };
        let name = Text::tr("pack.nameAndSource", vec![Text::plain(self.id.clone()), Text::key(source)]).color("gray");
        let hover = Text::empty().append(self.title.clone()).append(Text::plain("\n")).append(self.description.clone());
        // The colour goes on the whole link, the brackets included.
        Text::tr("chat.square_brackets", vec![name]).color(if enabled { "green" } else { "red" }).insertion(&quote_if_needed(&self.id)).hover(hover)
    }

    /// Every file under `data/` by its path below `data/`; overlays replace base files.
    fn data_files(&self) -> BTreeMap<String, Raw> {
        let mut out = BTreeMap::new();
        let roots: Vec<String> = std::iter::once(String::new()).chain(self.overlays.iter().map(|o| format!("{o}/"))).collect();
        match &self.src {
            Src::BuiltIn => {}
            Src::Plugin(i) => out.extend(plugin_packs::get()[*i].files.iter().map(|(path, bytes)| (path.clone(), Raw::Own(bytes.clone())))),
            Src::Experiment(f) => {
                let all = crate::vanilla::experiments();
                for name in all.names() {
                    if let Some(rest) = name.strip_prefix(f.id()).and_then(|r| r.strip_prefix('/')) {
                        out.extend(all.get(name).map(|b| (format!("{rest}.json"), Raw::Read(b))));
                    }
                }
            }
            Src::Folder(dir) => {
                let mut paths = BTreeMap::new();
                for root in &roots {
                    let base = dir.join(root).join("data");
                    walk(&base, &base, &mut paths);
                }
                let paths: Vec<(String, PathBuf)> = paths.into_iter().collect();
                let read = crate::game::crew::map(&paths, 16, |(_, path)| std::fs::read(path));
                out.extend(paths.into_iter().zip(read).filter_map(|((name, _), read)| Some((name, Raw::Read(read.ok()?)))));
            }
            Src::Zip(path) => {
                let Ok(z) = Zip::open(path).map(Arc::new) else { return out };
                for root in &roots {
                    let prefix = format!("{root}data/");
                    // (Of two with the same name the first counts, so it comes last here.)
                    for (at, (name, ..)) in z.entries.iter().enumerate().rev() {
                        if let Some(rest) = name.strip_prefix(&prefix).filter(|rest| !rest.is_empty() && !rest.ends_with('/')) {
                            out.insert(rest.to_string(), Raw::Zipped(z.clone(), at));
                        }
                    }
                }
            }
        }
        out
    }
}

fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(base, &p, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.insert(rel, p);
        }
    }
}

/// Brigadier `StringArgumentType.escapeIfRequired`.
pub fn quote_if_needed(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "_-.+".contains(c)) {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// The built-in packs, the plugins' and the world's: `vanilla` first, then the plugins' in
/// their order, the rest sorted by id like vanilla's repository. `tell`: say in the log what is wrong
/// with those that are left out (they are looked for several times at a start).
pub(in crate::game::sim) fn discover(world: &Path, tell: bool) -> Vec<Pack> {
    let say = |level: Level, text: String| {
        if tell {
            log::log!(level, "{text}");
        }
    };
    let mut packs = vec![Pack {
        id: "vanilla".into(),
        title: Text::key("dataPack.vanilla.name"),
        description: Text::key("dataPack.vanilla.description"),
        built_in: true,
        features: Features::VANILLA,
        feature_pack: false,
        src: Src::BuiltIn,
        overlays: Vec::new(),
        filter: None,
    }];
    packs.extend(plugin_packs::get().iter().enumerate().map(|(i, p)| Pack {
        id: p.id.clone(),
        title: Text::plain(p.name.clone()),
        description: Text::plain(format!("What the plugin {} adds", p.name)),
        built_in: true,
        features: Features::VANILLA,
        feature_pack: false,
        src: Src::Plugin(i),
        overlays: Vec::new(),
        filter: None,
    }));
    let mut found: Vec<Pack> = Flag::ALL
        .into_iter()
        .map(|f| Pack {
            id: f.id().into(),
            title: Text::plain(f.id()),
            description: Text::key(&format!("dataPack.{}.description", f.id())),
            built_in: true,
            features: Features::VANILLA.with(f),
            feature_pack: true,
            src: Src::Experiment(f),
            overlays: Vec::new(),
            filter: None,
        })
        .collect();
    if let Ok(rd) = std::fs::read_dir(world.join("datapacks")) {
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            let id = format!("file/{name}");
            let meta = if p.is_dir() {
                std::fs::read(p.join("pack.mcmeta")).ok().map(|b| (b, Src::Folder(p.clone())))
            } else if name.ends_with(".zip") {
                let zip = Zip::open(&p);
                let meta = zip.as_ref().ok().and_then(|z| z.read(z.entries.iter().position(|(name, ..)| name == "pack.mcmeta")?));
                if meta.is_none() {
                    say(Level::Warn, format!("Missing metadata in pack {id}{}", zip.map_or_else(|e| format!(": {e}"), |z| hidden_meta(&z))));
                    continue;
                }
                meta.map(|b| (b, Src::Zip(p.clone())))
            } else {
                None
            };
            let Some((bytes, src)) = meta else {
                say(Level::Info, format!("Found non-pack entry '{}', ignoring", p.display()));
                continue;
            };
            let json = match crate::data::packjson::read_first(&bytes) {
                Ok(json) => json,
                Err(e) => {
                    say(Level::Warn, format!("Failed to read pack {id} metadata: {e}"));
                    continue;
                }
            };
            let Some(pack) = json.get("pack") else {
                say(Level::Warn, format!("Missing metadata in pack {id}"));
                continue;
            };
            // (Which versions the pack itself is for does not matter. Most packs made before 1.21.9 say it in a
            // way that is wrong by now, or not at all.)
            if let Err(e) = packmeta::versions(pack) {
                say(Level::Warn, format!("Error reading pack metadata, attempting fallback type: {id}: {e}"));
            }
            let read = || {
                let description = pack.get("description").ok_or("No key description")?;
                if let Some(e) = codec::of_json(|| component_format::text(&json_tag(description))).err {
                    return Err(e);
                }
                Ok((json_text(description), packmeta::overlays(&json)?, packmeta::features(&json)?))
            };
            let (description, overlays, features) = match read() {
                Ok(read) => read,
                Err(e) => {
                    say(Level::Warn, format!("Failed to read pack {id} metadata: {e}"));
                    continue;
                }
            };
            let filter = Filter::read(&json).unwrap_or_else(|e| {
                say(Level::Error, format!("Failed to get filter section from pack {id}: {e}"));
                None
            });
            found.push(Pack { id, title: Text::plain(name), description, built_in: false, features, feature_pack: false, src, overlays, filter });
        }
    }
    found.sort_by(|a, b| a.id.cmp(&b.id));
    packs.extend(found);
    packs
}

/// Where in a zip without a `pack.mcmeta` there is one after all: people zip the folder of a pack
/// instead of what is in it.
fn hidden_meta(zip: &Zip) -> String {
    let at = zip.entries.iter().filter_map(|(name, ..)| name.strip_suffix("/pack.mcmeta")).min_by_key(|folder| folder.len());
    at.map(|folder| format!(": its pack.mcmeta lies in the folder {folder}. Zip what is in that folder, not the folder itself")).unwrap_or_default()
}

/// A JSON text component as a Text.
pub fn json_text(v: &serde_json::Value) -> Text {
    Text(json_to_tag(v))
}

fn json_to_tag(v: &serde_json::Value) -> Tag {
    use serde_json::Value as V;
    match v {
        V::String(s) => Tag::String(s.clone()),
        V::Bool(b) => Tag::Byte(*b as i8),
        V::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        V::Array(a) => {
            let items: Vec<Tag> = a.iter().map(json_to_tag).collect();
            let ty = items.first().map_or(0, |t| t.id());
            if items.iter().all(|t| t.id() == ty) {
                Tag::List(ty, items)
            } else {
                // Mixed lists wrap each element, like 26.x saves them.
                let wrapped = items
                    .into_iter()
                    .map(|t| {
                        let mut c = Compound::new();
                        c.insert("", t);
                        Tag::Compound(c)
                    })
                    .collect();
                Tag::List(10, wrapped)
            }
        }
        V::Object(o) => {
            let mut c = Compound::new();
            for (k, v) in o {
                c.insert(k, json_to_tag(v));
            }
            Tag::Compound(c)
        }
        V::Null => Tag::String(String::new()),
    }
}

/// A text component as JSON (for `pack.mcmeta`).
pub fn tag_to_json(t: &Tag) -> serde_json::Value {
    use serde_json::Value as V;
    match t {
        Tag::String(s) => V::String(s.clone()),
        Tag::Byte(b) => V::Bool(*b != 0),
        Tag::Short(v) => V::from(*v),
        Tag::Int(v) => V::from(*v),
        Tag::Long(v) => V::from(*v),
        Tag::Float(v) => V::from(*v),
        Tag::Double(v) => V::from(*v),
        Tag::List(_, l) => V::Array(l.iter().map(tag_to_json).collect()),
        Tag::Compound(c) => V::Object(c.0.iter().map(|(k, v)| (k.to_string(), tag_to_json(v))).collect()),
        Tag::ByteArray(l) => V::Array(l.iter().map(|&n| V::from(n as i8)).collect()),
        Tag::IntArray(l) => V::Array(l.iter().map(|&n| V::from(n)).collect()),
        Tag::LongArray(l) => V::Array(l.iter().map(|&n| V::from(n)).collect()),
    }
}

static SAFE_MODE: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// Vanilla's `--safeMode`: this run loads the vanilla data pack only (and the feature packs
/// of the world's experiments).
pub fn set_safe_mode() {
    let _ = SAFE_MODE.set(());
}

pub fn safe_mode() -> bool {
    SAFE_MODE.get().is_some()
}

/// level.dat `DataPacks`: (enabled, disabled).
pub(in crate::game::sim) fn read_selection(world: &Path) -> (Vec<String>, Vec<String>) {
    let Ok(root) = crate::world::read_gzip_nbt(&world.join("level.dat")) else { return (vec!["vanilla".into()], Vec::new()) };
    let Some(dp) = root.compound("Data").and_then(|d| d.compound("DataPacks")) else { return (vec!["vanilla".into()], Vec::new()) };
    let strings = |k: &str| dp.list(k).map(|l| l.iter().filter_map(|t| if let Tag::String(s) = t { Some(s.clone()) } else { None }).collect()).unwrap_or_default();
    (strings("Enabled"), strings("Disabled"))
}

/// A world created just now starts with the configured pack lists (vanilla
/// `initial-enabled-packs` / `initial-disabled-packs`). The reload that follows drops the
/// enabled ids that don't exist and adds the packs nobody disabled.
pub(in crate::game::sim) fn init_selection(world: &Path, enabled: &[String], disabled: &[String]) {
    let found = discover(world, false);
    for id in enabled {
        if !found.iter().any(|p| &p.id == id) {
            log::warn!("Missing data pack {id}");
        }
    }
    write_selection(world, enabled, disabled);
}

pub(in crate::game::sim) fn write_selection(world: &Path, enabled: &[String], disabled: &[String]) {
    let list = |v: &[String]| Tag::List(8, v.iter().map(|s| Tag::String(s.clone())).collect());
    let r = crate::world::update_level_dat(world, |data| {
        let mut dp = data.compound("DataPacks").cloned().unwrap_or_default();
        dp.insert("Enabled", list(enabled));
        dp.insert("Disabled", list(disabled));
        data.insert("DataPacks", Tag::Compound(dp));
    });
    if let Err(e) = r {
        log::warn!("could not save the data pack list in level.dat: {e}");
    }
}

/// Vanilla `MinecraftServer.configurePackRepository` / `ReloadCommand.discoverNewPacks`:
/// the enabled packs that still exist, then every new pack nobody disabled (never a feature
/// pack). A pack that needs experiments the world lacks stays off; the feature pack of each
/// experiment the world has is always on (`enableForcedFeaturePacks`). The plugins' packs are
/// always on too, right above the vanilla one. The vanilla pack may be switched off while the
/// server runs; it does not start without (`start`).
pub(in crate::game::sim) fn select(packs: &[Pack], enabled: &[String], disabled: &[String], world: Features, start: bool) -> Vec<String> {
    let pack = |id: &str| packs.iter().find(|p| p.id == id);
    let mut out: Vec<String> = Vec::new();
    let safe = safe_mode();
    for id in enabled.iter().filter(|_| !safe) {
        match pack(id) {
            Some(p) if !p.features.within(world) => {
                log::warn!("Pack {id} requires features {} that are not enabled for this world, disabling pack.", world.missing(p.features));
            }
            Some(p) if !p.of_plugin() && !out.contains(id) => out.push(id.clone()),
            _ => {}
        }
    }
    if start && !out.iter().any(|id| id == "vanilla") {
        out.insert(0, "vanilla".into());
    }
    if !safe {
        let at = out.iter().position(|id| id == "vanilla").map_or(0, |at| at + 1);
        out.splice(at..at, packs.iter().filter(|p| p.of_plugin()).map(|p| p.id.clone()));
    }
    for p in packs.iter().filter(|_| !safe) {
        if !out.contains(&p.id) && !disabled.contains(&p.id) && !p.feature_pack && p.features.within(world) {
            out.push(p.id.clone());
        }
    }
    for flag in Flag::ALL.into_iter().filter(|f| world.has(*f)) {
        let provided = out.iter().filter_map(|id| pack(id)).any(|p| p.features.has(flag));
        if !provided && pack(flag.id()).is_some() {
            out.push(flag.id().to_string());
        }
    }
    out
}

// ---------- zip files ----------

/// Just enough of the zip format to read data packs: the central directory, stored and
/// deflated entries.
pub(in crate::game::sim) struct Zip {
    data: Vec<u8>,
    /// Name, method, where it begins, its size there, and unpacked.
    entries: Vec<(String, u16, usize, usize, usize)>,
}

impl Zip {
    fn open(path: &Path) -> std::io::Result<Zip> {
        let data = std::fs::read(path)?;
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not a zip file");
        let u16_at = |d: &[u8], i: usize| d.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let u32_at = |d: &[u8], i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
        // The end of central directory record sits in the last 64 KiB + 22 bytes.
        let min = data.len().saturating_sub(65_557);
        let eocd = (min..data.len().saturating_sub(21)).rev().find(|&i| data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]).ok_or_else(bad)?;
        let count = u16_at(&data, eocd + 10).ok_or_else(bad)?;
        let mut at = u32_at(&data, eocd + 16).ok_or_else(bad)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if data.get(at..at + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
                return Err(bad());
            }
            let method = u16_at(&data, at + 10).ok_or_else(bad)? as u16;
            let csize = u32_at(&data, at + 20).ok_or_else(bad)?;
            let usize_ = u32_at(&data, at + 24).ok_or_else(bad)?;
            let nlen = u16_at(&data, at + 28).ok_or_else(bad)?;
            let xlen = u16_at(&data, at + 30).ok_or_else(bad)?;
            let clen = u16_at(&data, at + 32).ok_or_else(bad)?;
            let local = u32_at(&data, at + 42).ok_or_else(bad)?;
            let name = String::from_utf8_lossy(data.get(at + 46..at + 46 + nlen).ok_or_else(bad)?).replace('\\', "/");
            entries.push((name, method, local, csize, usize_));
            at += 46 + nlen + xlen + clen;
        }
        Ok(Zip { data, entries })
    }

    /// A file's bytes as they are in the zip file.
    fn packed(&self, at: usize) -> Option<&[u8]> {
        let (d, &(_, _, local, csize, _)) = (&self.data, self.entries.get(at)?);
        if d.get(local..local + 4)? != [0x50, 0x4b, 0x03, 0x04] {
            return None;
        }
        let nlen = u16::from_le_bytes([d[local + 26], d[local + 27]]) as usize;
        let xlen = u16::from_le_bytes([d[local + 28], d[local + 29]]) as usize;
        let start = local + 30 + nlen + xlen;
        d.get(start..start + csize)
    }

    fn read(&self, at: usize) -> Option<Vec<u8>> {
        let (raw, &(_, method, .., size)) = (self.packed(at)?, self.entries.get(at)?);
        match method {
            0 => Some(raw.to_vec()),
            8 => {
                // (Nothing gets more than 1,032 times as long, whatever the zip file says.)
                let mut out = Vec::with_capacity(size.min(raw.len() * 1032));
                crate::net::deflate::inflate(false, raw, &mut out, usize::MAX).then_some(out)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_like_brigadier() {
        assert_eq!(quote_if_needed("file/my pack"), "\"file/my pack\"");
        assert_eq!(quote_if_needed("vanilla"), "vanilla");
    }

    #[test]
    fn new_packs_are_enabled_unless_disabled() {
        let mk = |id: &str| Pack { id: id.into(), title: Text::empty(), description: Text::empty(), built_in: false, features: Features::VANILLA, feature_pack: false, src: Src::BuiltIn, overlays: Vec::new(), filter: None };
        let packs = vec![mk("vanilla"), mk("file/a"), mk("file/b"), mk("file/c")];
        let sel = select(&packs, &["vanilla".into(), "file/gone".into(), "file/b".into()], &["file/c".into()], Features::VANILLA, true);
        assert_eq!(sel, vec!["vanilla", "file/b", "file/a"]);
    }

    /// A pack that does not say what it is, is none; it may say so with any kind of text.
    #[test]
    fn packs_say_what_they_are() {
        let dir = std::env::temp_dir().join(format!("flint-packs-said-{}", std::process::id()));
        let said = [
            ("a", r#"[{"translate": "a.b", "fallback": "What"}, " ", {"text": "by me", "color": "green"}]"#),
            ("b", r#""plain""#),
            ("c", r#"{"text": "one", "extra": ["two", {"text": "three", "bold": true}]}"#),
            ("d", "[]"),
            ("e", r#"{"foo": 1}"#),
            ("f", r#"["g", 5]"#),
        ];
        for (name, description) in said {
            let pack = dir.join("datapacks").join(name);
            std::fs::create_dir_all(&pack).unwrap();
            std::fs::write(pack.join("pack.mcmeta"), format!(r#"{{"pack": {{"description": {description}, "min_format": 129, "max_format": 129}}}}"#)).unwrap();
        }
        let ids: Vec<String> = discover(&dir, false).into_iter().filter_map(|p| Some(p.id.strip_prefix("file/")?.to_string())).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn files_without_a_valid_name_do_not_count() {
        let dir = std::env::temp_dir().join(format!("flint-packs-names-{}", std::process::id()));
        let pack = dir.join("datapacks/p");
        for path in ["ok.a-1/advancement/x copy.json", "ok.a-1/function/x_1.b-c.mcfunction", "No/function/y.mcfunction", "No/function/z.mcfunction"] {
            let path = pack.join("data").join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        std::fs::write(pack.join("data/.DS_Store"), "").unwrap();
        std::fs::write(pack.join("pack.mcmeta"), r#"{"pack": {"description": "", "min_format": 129, "max_format": 129}}"#).unwrap();
        let on = counting(&discover(&dir, false), &["file/p".into()]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(on.files.keys().collect::<Vec<_>>(), ["ok.a-1/function/x_1.b-c.mcfunction"]);
        let mut told = on.ignored;
        told.sort();
        assert_eq!(told, ["Invalid path in data pack file/p: ok.a-1:advancement/x copy.json, ignoring", "Non [a-z0-9_.-] character in namespace .DS_Store in pack file/p, ignoring", "Non [a-z0-9_.-] character in namespace No in pack file/p, ignoring"]);
    }

    /// Feature packs are never added by themselves, stay off without their experiment, and
    /// are put back on when the world has it.
    #[test]
    fn feature_packs_follow_the_world() {
        let dir = std::env::temp_dir().join(format!("flint-packs-{}", std::process::id()));
        let packs = discover(&dir, false);
        let ids: Vec<&str> = packs.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["vanilla", "minecart_improvements", "redstone_experiments", "trade_rebalance"]);
        let carts = Features::VANILLA.with(Flag::MinecartImprovements);
        assert_eq!(select(&packs, &["vanilla".into()], &[], Features::VANILLA, true), ["vanilla"]);
        assert_eq!(select(&packs, &["vanilla".into(), "minecart_improvements".into()], &[], Features::VANILLA, true), ["vanilla"]);
        assert_eq!(select(&packs, &["vanilla".into()], &[], carts, true), ["vanilla", "minecart_improvements"]);
        assert_eq!(select(&packs, &["vanilla".into(), "minecart_improvements".into(), "trade_rebalance".into()], &[], carts, true), ["vanilla", "minecart_improvements"]);
    }
}
