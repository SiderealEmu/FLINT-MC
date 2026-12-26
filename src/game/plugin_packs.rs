//! The data pack files plugins bring (`content.world-files` in the plugin API). Each
//! plugin's are a data pack of their own, `plugin/<id>`, right above the vanilla one, so
//! whatever reads data packs reads them too: world generation and dimensions at the start,
//! loot tables, tags, recipes and functions with every `/reload`.
//!
//! They are settled before anything reads the packs. Besides whole files a plugin can
//! give merge patches for the files read at the start (`start_files::REGISTRIES`): several
//! plugins then change different parts of the same one. What those files say counts from one
//! start to the next (`waits`); of the others new ones can take their place (`put`).

use crate::data::start_files::REGISTRIES;
use crate::memory::Cold;
use crate::plugin::{WorldFile, WorldFileMode, addons};
use parking_lot::RwLock;
use serde_json::Value;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

/// What the ids of plugins' packs begin with.
pub const PREFIX: &str = "plugin/";

/// One plugin's files.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginPack {
    /// The pack's id, `plugin/<plugin id>`.
    pub id: String,
    pub name: String,
    /// Whole files, by path below `data/`.
    pub files: BTreeMap<String, Cold>,
    /// Merge patches, in the plugin's order.
    pub merges: Vec<(String, Vec<u8>)>,
    /// What it takes away of the packs below it, as a `pack.mcmeta` says it (only for a data pack that is a plugin).
    pub filter: Option<Value>,
    /// The data pack in the plugins folder that it is, and nothing else.
    pub from: Option<Source>,
}

/// The files of a data pack: where each is, its length, when it was written.
pub type Look = Vec<(PathBuf, u64, Option<SystemTime>)>;

/// Where a data pack lies that is a plugin, and how its files looked when it was read.
#[derive(Clone, Debug)]
pub struct Source {
    pub file: PathBuf,
    pub look: Look,
}

/// (A pack is the same with the same things in it.)
impl PartialEq for Source {
    fn eq(&self, _: &Source) -> bool {
        true
    }
}

/// Whether a file only counts when the server starts.
fn at_start(path: &str) -> Option<&'static str> {
    let rest = path.split_once('/')?.1;
    let rest = rest.strip_prefix("tags/").unwrap_or(rest);
    REGISTRIES.into_iter().find(|reg| rest.strip_prefix(reg).is_some_and(|r| r.starts_with('/')))
}

impl PluginPack {
    pub fn new(plugin: &str, name: &str, files: Vec<WorldFile>) -> Self {
        let mut p =
            PluginPack { id: format!("{PREFIX}{plugin}"), name: name.to_string(), files: BTreeMap::new(), merges: Vec::new(), filter: None, from: None };
        for f in files {
            match f.mode {
                WorldFileMode::Replace => {
                    p.files.insert(f.path, f.contents.into());
                }
                WorldFileMode::Merge => p.merges.push((f.path, f.contents)),
            }
        }
        p
    }

    /// A file Flint makes for the plugin. A tag's adds to the one the plugin brings itself.
    pub fn add(&mut self, path: String, json: Value) {
        let whole = match self.files.get(&path).and_then(|have| serde_json::from_slice::<Value>(&have.read().ok()?).ok()) {
            Some(Value::Object(mut have)) if path.split('/').nth(1) == Some("tags") => {
                if let (Some(Value::Array(old)), Some(new)) = (have.get_mut("values"), json["values"].as_array()) {
                    old.extend(new.iter().cloned());
                }
                Value::Object(have)
            }
            _ => json,
        };
        self.files.insert(path, whole.to_string().into_bytes().into());
        self.from = None;
    }

    /// What of it only counts when the server starts.
    fn start(&self) -> (BTreeMap<&str, &Cold>, &[(String, Vec<u8>)], Option<&Value>) {
        (self.files.iter().filter(|(p, _)| at_start(p).is_some()).map(|(p, b)| (p.as_str(), b)).collect(), &self.merges, self.filter.as_ref())
    }

    /// The kinds of files it has of those.
    fn only_at_start(&self) -> BTreeSet<&'static str> {
        let (files, merges, _) = self.start();
        files.into_keys().chain(merges.iter().map(|(p, _)| p.as_str())).filter_map(at_start).collect()
    }

    /// Whether newly made land depends on its files.
    pub fn shapes_land(&self) -> bool {
        let paths = self.files.keys().chain(self.merges.iter().map(|(p, _)| p));
        paths.into_iter().any(|p| matches!(p.split('/').nth(1), Some("worldgen" | "dimension" | "dimension_type" | "structure")))
    }

    /// The plugin's id.
    pub fn plugin(&self) -> &str {
        &self.id[PREFIX.len()..]
    }
}

/// Where plugins' files get in each other's way, for the owner: one line for each two
/// plugins and file. The packs stand in the order they are applied. `goes_with(a, b)`: b
/// says itself that it goes with a, so what it puts in the place of a's is meant.
pub fn clashes<P: Borrow<PluginPack>>(packs: &[P], goes_with: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let packs: Vec<&PluginPack> = packs.iter().map(P::borrow).collect();
    let mut out = Vec::new();
    for (i, b) in packs.iter().enumerate() {
        for a in packs[..i].iter().filter(|a| !goes_with(a.plugin(), b.plugin())) {
            let (one, two) = (a.plugin(), b.plugin());
            // (Tags add up.)
            for (path, bytes) in b.files.iter().filter(|(p, _)| p.split('/').nth(1) != Some("tags")) {
                if a.files.get(path).is_some_and(|have| have != bytes) {
                    out.push(format!("{one} and {two} both bring a {path}: the one of {two} counts"));
                } else if a.merges.iter().any(|(p, _)| p == path) {
                    out.push(format!("{two} brings a {path} of its own, so what {one} changes in the game's is lost"));
                }
            }
            let mut both: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for (path, pb) in &b.merges {
                for (_, pa) in a.merges.iter().filter(|(p, _)| p == path) {
                    if let (Ok(pa), Ok(pb)) = (serde_json::from_slice(pa), serde_json::from_slice(pb)) {
                        differing(&pa, &pb, &mut String::new(), both.entry(path).or_default());
                    }
                }
            }
            for (path, mut keys) in both.into_iter().filter(|(_, k)| !k.is_empty()) {
                let more = keys.len().saturating_sub(3);
                keys.truncate(3);
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                out.push(format!("{one} and {two} both change {}{more} in {path}: what {two} says counts", keys.join(", ")));
            }
        }
    }
    out
}

/// The places two merge patches both set, to different things.
fn differing(a: &Value, b: &Value, at: &mut String, out: &mut Vec<String>) {
    let (Value::Object(x), Value::Object(y)) = (a, b) else {
        if a != b && !out.contains(at) {
            out.push(at.clone());
        }
        return;
    };
    for (k, v) in y {
        if let Some(have) = x.get(k) {
            let len = at.len();
            if len > 0 {
                at.push('.');
            }
            at.push_str(k);
            differing(have, v, at, out);
            at.truncate(len);
        }
    }
}

/// The plugins that bring or change a file: an entry of a registry ("worldgen/biome",
/// "gems:cave").
pub fn who_has(reg: &str, id: &str) -> Vec<String> {
    let (ns, name) = id.split_once(':').unwrap_or(("minecraft", id));
    let path = format!("{ns}/{reg}/{name}.json");
    get().iter().filter(|p| p.files.contains_key(&path) || p.merges.iter().any(|(m, _)| *m == path)).map(|p| p.plugin().to_string()).collect()
}

type Packs = Vec<Arc<PluginPack>>;

/// As they are now.
static PACKS: RwLock<Packs> = RwLock::new(Vec::new());
/// As they were when the server started.
static STARTED: OnceLock<Packs> = OnceLock::new();

/// Settle the plugins' packs, once, before the data packs are read.
pub fn install(packs: Vec<PluginPack>) {
    let packs: Packs = packs.into_iter().map(Arc::new).collect();
    if STARTED.set(packs.clone()).is_err() {
        log::error!("the plugins' data pack files were already in place");
        return;
    }
    *PACKS.write() = packs;
}

/// Whether they have been settled. (Not where a test asks plugins for their files and no server has started.)
pub fn settled() -> bool {
    STARTED.get().is_some()
}

/// The plugins' packs, in the order of the plugins.
pub fn get() -> Vec<Arc<PluginPack>> {
    PACKS.read().clone()
}

/// Let others take their place, for whoever reads the data packs next (`Functions::reload`). Those there were come
/// back, for if these cannot be read.
pub fn put(packs: Vec<Arc<PluginPack>>) -> Vec<Arc<PluginPack>> {
    std::mem::replace(&mut *PACKS.write(), packs)
}

/// Read those again that are data packs in the plugins folder and whose files are others now, for `/reload`: all packs
/// with these among them, and the ids of those that say something else than before. None: nobody touched the files.
pub fn look_again() -> Option<(Vec<Arc<PluginPack>>, Vec<String>)> {
    let mut packs = get();
    let (mut some, mut changed) = (false, Vec::new());
    for p in &mut packs {
        let Some(Source { file, look }) = &p.from else { continue };
        let now = addons::look(file);
        if now == *look {
            continue;
        }
        let rest = match addons::data_pack(file) {
            Ok(rest) => rest,
            Err(why) => {
                log::error!("{} has changed but {why}: what it said before still counts", file.display());
                continue;
            }
        };
        let from = Some(Source { file: file.clone(), look: now });
        let new = PluginPack { filter: rest.filter, from, ..PluginPack::new(p.plugin(), &p.name, rest.world) };
        if **p != new {
            changed.push(p.id.clone());
        }
        (*p, some) = (Arc::new(new), true);
    }
    some.then_some((packs, changed))
}

/// The kinds of files (`dimension`, `worldgen/biome`) that only count when the server starts and that these packs have
/// others of than it started with.
pub fn waits<P: Borrow<PluginPack>>(packs: &[P]) -> BTreeSet<&'static str> {
    waits_since(STARTED.get().map_or(&[][..], |s| s.as_slice()), packs)
}

fn waits_since<P: Borrow<PluginPack>>(had: &[Arc<PluginPack>], packs: &[P]) -> BTreeSet<&'static str> {
    let mut out: BTreeSet<_> = packs.iter().flat_map(|new| waits_in(had, new.borrow())).collect();
    for old in had.iter().filter(|old| !packs.iter().any(|p| p.borrow().id == old.id)) {
        out.extend(old.only_at_start());
    }
    // (The one that comes last counts.)
    let order = |all: &mut dyn Iterator<Item = &PluginPack>| all.filter(|p| !p.only_at_start().is_empty()).map(|p| p.id.clone()).collect::<Vec<_>>();
    if out.is_empty() && order(&mut had.iter().map(|p| &**p)) != order(&mut packs.iter().map(P::borrow)) {
        out.insert("the order of the packs");
    }
    out
}

/// What of one of these packs waits in that way, `had` being the ones the server started with.
fn waits_in(had: &[Arc<PluginPack>], new: &PluginPack) -> BTreeSet<&'static str> {
    let Some(old) = had.iter().find(|p| p.id == new.id) else {
        return new.only_at_start().into_iter().chain(new.filter.as_ref().map(|_| FILTER)).collect();
    };
    let ((a, merges_a, filter_a), (b, merges_b, filter_b)) = (old.start(), new.start());
    let files = b.iter().filter(|(p, c)| a.get(*p) != Some(c)).chain(a.iter().filter(|(p, _)| !b.contains_key(*p)));
    let mut out: BTreeSet<_> = files.filter_map(|(p, _)| at_start(p)).collect();
    if merges_a != merges_b {
        out.extend(merges_a.iter().chain(merges_b).filter(|m| !(merges_a.contains(m) && merges_b.contains(m))).filter_map(|(p, _)| at_start(p)));
    }
    if filter_a != filter_b {
        out.insert(FILTER);
    }
    out
}

/// What a `pack.mcmeta` takes away of other packs, as `waits` names it.
const FILTER: &str = "the filter in pack.mcmeta";

/// Packs that plugins bring now, after a reload.
pub struct Fits {
    /// Those that can count while the server runs, in their order.
    pub packs: Vec<Arc<PluginPack>>,
    /// Those that wait for the next start, and what for. All of what they say does, since the rest of it may be about that: what a
    /// function gives out has an enchantment that is not there. (Until then it is as it was, if they were there.)
    pub wait: Vec<(String, BTreeSet<&'static str>)>,
    /// Whether they say something else than the ones there are.
    pub differ: bool,
}

/// Which of these can take the place of those there are.
pub fn fit(new: Vec<PluginPack>) -> Fits {
    let started = STARTED.get().map_or(&[][..], |s| s.as_slice());
    fit_after(started, &get(), new)
}

fn fit_after(started: &[Arc<PluginPack>], have: &[Arc<PluginPack>], new: Vec<PluginPack>) -> Fits {
    let (mut packs, mut wait) = (Vec::new(), Vec::new());
    for p in new {
        let waits = waits_in(started, &p);
        if waits.is_empty() {
            packs.push(Arc::new(p));
            continue;
        }
        wait.push((p.plugin().to_string(), waits));
        // (`/reload` need not look at these files again.)
        packs.extend(have.iter().find(|had| had.id == p.id).map(|had| Arc::new(PluginPack { from: p.from, ..PluginPack::clone(had) })));
    }
    let differ = packs != have;
    Fits { packs, wait, differ }
}

/// Say in the log what of the packs there are only counts from the next start on, and what comes of that.
pub fn tell_waits(so: &str) {
    let waits: Vec<_> = waits(&get()).into_iter().collect();
    if !waits.is_empty() {
        log::warn!("plugins: some of what their data packs say only counts from the next start of the server on ({}): {so}", waits.join(", "));
    }
}

/// Apply a JSON merge patch (RFC 7396).
pub fn merge(to: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *to = patch.clone();
        return;
    };
    if !to.is_object() {
        *to = Value::Object(Default::default());
    }
    let o = to.as_object_mut().unwrap();
    for (k, v) in p {
        if v.is_null() {
            o.remove(k);
        } else {
            merge(o.entry(k.as_str()).or_insert(Value::Null), v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack(id: &str, whole: &[(&str, Value)], part: &[(&str, Value)]) -> PluginPack {
        let file = |mode| move |(path, v): &(&str, Value)| WorldFile { path: path.to_string(), contents: v.to_string().into_bytes(), mode };
        PluginPack::new(id, id, whole.iter().map(file(WorldFileMode::Replace)).chain(part.iter().map(file(WorldFileMode::Merge))).collect())
    }

    #[test]
    fn owners_hear_of_files_in_each_others_way() {
        const LAND: &str = "minecraft/worldgen/noise_settings/overworld.json";
        const CAVE: &str = "minecraft/worldgen/biome/deep_dark.json";
        const TAG: &str = "minecraft/tags/worldgen/biome/is_forest.json";
        let hills = pack(
            "hills",
            &[(CAVE, json!({"a": 1})), (TAG, json!({"values": ["hills:wood"]}))],
            &[(LAND, json!({"sea_level": 40, "noise_router": {"depth": 1, "erosion": 2}, "gone": null}))],
        );
        // Different parts of a file, the same thing said twice, and tags go together.
        let moors = pack(
            "moors",
            &[(CAVE, json!({"a": 1})), (TAG, json!({"values": ["moors:wood"]}))],
            &[(LAND, json!({"material_rule": {"type": "x"}, "noise_router": {"continents": 1, "erosion": 2}, "gone": null}))],
        );
        assert_eq!(clashes(&[hills.clone(), moors], |_, _| false), Vec::<String>::new());
        let flood =
            pack("flood", &[(CAVE, json!({"a": 2}))], &[(LAND, json!({"sea_level": 100, "noise_router": {"depth": 3, "erosion": 5}, "gone": {"back": 1}}))]);
        assert_eq!(
            clashes(&[hills.clone(), flood.clone()], |_, _| false),
            [
                format!("hills and flood both bring a {CAVE}: the one of flood counts"),
                format!("hills and flood both change gone, noise_router.depth, noise_router.erosion and 1 more in {LAND}: what flood says counts"),
            ]
        );
        // The one that comes after says that it goes with the other: it means to.
        assert_eq!(clashes(&[hills.clone(), flood], |a, b| (a, b) == ("hills", "flood")), Vec::<String>::new());
        let own = pack("own", &[(LAND, json!({"sea_level": 1}))], &[]);
        assert_eq!(
            clashes(&[hills.clone(), own.clone()], |_, _| false),
            [format!("own brings a {LAND} of its own, so what hills changes in the game's is lost")]
        );
        // The other way round, one changes a part of what the other brings.
        assert_eq!(clashes(&[own, hills], |_, _| false), Vec::<String>::new());
    }

    /// What only counts from the next start on, and whose doing it is that something does.
    #[test]
    fn what_waits_for_the_next_start() {
        const LAND: &str = "minecraft/worldgen/noise_settings/overworld.json";
        const WOODS: &str = "minecraft/tags/worldgen/biome/is_forest.json";
        const LOOT: &str = "hills/loot_table/x.json";
        let had = |packs: &[PluginPack]| packs.iter().cloned().map(Arc::new).collect::<Vec<_>>();
        let waits = |old: &[PluginPack], new: &[PluginPack]| waits_since(&had(old), new).into_iter().collect::<Vec<_>>();
        let hills = pack("hills", &[(LOOT, json!(1)), (WOODS, json!({"values": ["hills:wood"]}))], &[(LAND, json!({"sea_level": 40}))]);
        let looted = pack("hills", &[(LOOT, json!(2)), (WOODS, json!({"values": ["hills:wood"]}))], &[(LAND, json!({"sea_level": 40}))]);
        assert_eq!(waits(&[hills.clone()], &[looted.clone()]), Vec::<&str>::new());
        let shop = pack("shop", &[("shop/recipe/x.json", json!(1)), ("shop/tags/item/x.json", json!({"values": []}))], &[]);
        assert_eq!(waits(&[hills.clone()], &[shop.clone(), hills.clone()]), Vec::<&str>::new());
        assert_eq!(waits(&[shop.clone(), hills.clone()], &[hills.clone()]), Vec::<&str>::new());
        assert_eq!(waits(&[], &[hills.clone()]), ["worldgen/biome", "worldgen/noise_settings"]);
        assert_eq!(waits(&[hills.clone()], &[shop]), ["worldgen/biome", "worldgen/noise_settings"]);
        let higher = pack("hills", &[(WOODS, json!({"values": ["hills:wood"]}))], &[(LAND, json!({"sea_level": 41}))]);
        assert_eq!(waits(&[hills.clone()], &[higher]), ["worldgen/noise_settings"]);
        let bare = pack("hills", &[], &[(LAND, json!({"sea_level": 40}))]);
        assert_eq!(waits(&[hills.clone()], &[bare.clone()]), ["worldgen/biome"]);
        assert_eq!(waits(&[bare], &[hills.clone()]), ["worldgen/biome"]);
        let picky = PluginPack { filter: Some(json!({"filter": {"block": []}})), ..looted };
        assert_eq!(waits(&[hills.clone()], &[picky]), ["the filter in pack.mcmeta"]);
        let moors = pack("moors", &[], &[(LAND, json!({"sea_level": 50}))]);
        assert_eq!(waits(&[hills.clone(), moors.clone()], &[moors, hills]), ["the order of the packs"]);
    }

    /// A pack with something that has to wait waits as a whole, and the others do not wait for it.
    #[test]
    fn packs_wait_one_by_one() {
        let enchant = |level: u8| pack("e", &[("e/enchantment/x.json", json!(level)), ("e/function/x.mcfunction", json!(level))], &[]);
        let shop = |n: u8| pack("shop", &[("shop/recipe/x.json", json!(n))], &[]);
        let arcs = |packs: &[PluginPack]| packs.iter().cloned().map(Arc::new).collect::<Vec<_>>();
        let waits = |f: &Fits| f.wait.iter().map(|(id, what)| format!("{id}: {what:?}")).collect::<Vec<_>>();
        let started = arcs(&[enchant(1), shop(1)]);
        let f = fit_after(
            &started,
            &started,
            vec![enchant(2), shop(2), pack("new", &[("n/dimension/x.json", json!(1)), ("n/function/x.mcfunction", json!(1))], &[])],
        );
        assert_eq!((f.packs.as_slice(), f.differ), (arcs(&[enchant(1), shop(2)]).as_slice(), true));
        assert_eq!(waits(&f), [r#"e: {"enchantment"}"#, r#"new: {"dimension"}"#]);
        // Once more, and nothing changes.
        let f = fit_after(&started, &f.packs, vec![enchant(2), shop(2)]);
        assert!(!f.differ && f.wait.len() == 1);
        // One that was switched off meanwhile is as it was at the start: it has not to wait.
        let f = fit_after(&started, &arcs(&[shop(2)]), vec![enchant(1), shop(2)]);
        assert_eq!((f.packs, f.wait.len(), f.differ), (arcs(&[enchant(1), shop(2)]), 0, true));
    }

    /// The examples of RFC 7396 that say something about objects.
    #[test]
    fn merge_patches() {
        for (mut to, patch, want) in [
            (json!({"a": "b"}), json!({"a": "c"}), json!({"a": "c"})),
            (json!({"a": "b"}), json!({"b": "c"}), json!({"a": "b", "b": "c"})),
            (json!({"a": "b", "b": "c"}), json!({"a": null}), json!({"b": "c"})),
            (json!({"a": ["b"]}), json!({"a": "c"}), json!({"a": "c"})),
            (json!({"a": {"b": "c"}}), json!({"a": {"b": "d", "c": null}}), json!({"a": {"b": "d"}})),
            (json!({"a": [1, 2]}), json!({"a": [3]}), json!({"a": [3]})),
            (json!({"e": 1}), json!({"a": {"bb": {"ccc": null}}}), json!({"e": 1, "a": {"bb": {}}})),
            (json!([1, 2]), json!({"a": "b"}), json!({"a": "b"})),
        ] {
            merge(&mut to, &patch);
            assert_eq!(to, want);
        }
    }
}
