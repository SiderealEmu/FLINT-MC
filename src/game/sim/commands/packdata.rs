//! The files of data packs that are read again at every `/reload`: which there are, and reading
//! and checking all but the functions (functions.rs), many at a time.

use super::packs::Raw;
use super::{packcheck, packtags};
use crate::data::packed::Held;
use crate::game::codec::{self, Named};
use crate::game::crew;
use crate::game::loot;
use crate::game::predicate::{self, json_tag};
use crate::nbt::{Compound, Tag};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

pub(super) enum Kind {
    Function,
    FunctionTag,
    Structure,
    /// A tag of this registry.
    Tag(String),
    /// Predicates, number providers and the like (`predicate::PACK_DIRS`).
    Entry(&'static str),
    /// Loot tables, item modifiers and slot sources (`loot::PACK_DIRS`).
    Loot(&'static str),
    Advancement,
    Recipe,
}

/// A file that counts, or of a tag those of all packs.
pub(super) struct File {
    pub kind: Kind,
    /// "ns:name".
    pub id: String,
    /// Each with its pack's place in the selection.
    pub stack: Vec<(usize, Raw)>,
    /// `File::mark`, once it was asked for.
    pub mark: u64,
}

impl File {
    /// None: nothing is read of it here.
    pub fn of(path: &str, stack: Vec<(usize, Raw)>) -> Option<File> {
        let (ns, rest) = path.split_once('/')?;
        let (kind, name) = if let Some(name) = rest.strip_prefix("function/").and_then(|r| r.strip_suffix(".mcfunction")) {
            (Kind::Function, name)
        } else if let Some(name) = rest.strip_prefix("structure/").and_then(|r| r.strip_suffix(".nbt")) {
            (Kind::Structure, name)
        } else {
            let rest = rest.strip_suffix(".json")?;
            let named = |d: &str| rest.strip_prefix(d).and_then(|r| r.strip_prefix('/'));
            if let Some(name) = named("tags/function") {
                (Kind::FunctionTag, name)
            } else if let Some((reg, name)) = named("tags").and_then(packtags::split) {
                (Kind::Tag(reg.to_string()), name)
            } else if let Some(it) = predicate::PACK_DIRS.iter().find_map(|d| Some((Kind::Entry(d), named(d)?))) {
                it
            } else if let Some(it) = loot::PACK_DIRS.iter().find_map(|d| Some((Kind::Loot(d), named(d)?))) {
                it
            } else if let Some(name) = named("advancement") {
                (Kind::Advancement, name)
            } else {
                (Kind::Recipe, named("recipe")?)
            }
        };
        Some(File { kind, id: format!("{ns}:{name}"), stack, mark: 0 })
    }

    /// The registry's name in messages.
    fn dir(&self) -> &str {
        match &self.kind {
            Kind::Function | Kind::FunctionTag => "function",
            Kind::Structure => "structure",
            Kind::Tag(reg) => reg,
            Kind::Entry(dir) | Kind::Loot(dir) => dir,
            Kind::Advancement => "advancement",
            Kind::Recipe => "recipe",
        }
    }

    /// A number that is another one when what is in the file is.
    pub fn mark(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.stack.iter().for_each(|(at, raw)| (at, raw.mark()).hash(&mut h));
        h.finish()
    }
}

/// The same for many files (their marks are known) and what else they depend on.
pub(super) fn marks<'a>(files: impl IntoIterator<Item = &'a File>, more: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    more.hash(&mut h);
    for f in files {
        (std::mem::discriminant(&f.kind), f.dir(), &f.id, f.mark).hash(&mut h);
    }
    h.finish()
}

/// A JSON file that is neither a tag nor a function.
struct Json {
    dir: &'static str,
    id: String,
    pack: usize,
    /// None: it is no JSON.
    v: Option<Arc<Value>>,
}

impl Json {
    fn key(&self) -> String {
        format!("{}/{}", self.dir, self.id)
    }

    fn error(&self, packs: &[String], e: &str) -> String {
        format!("minecraft:{} {} (data pack {}): {e}", self.dir, self.id, packs[self.pack])
    }
}

/// What `made` makes of each file as it is read, if it can be; `names`: what they name that may
/// be in another of them.
fn check<R: Send>(files: &[Json], packs: &[String], names: &mut Named, errors: &mut Vec<String>, made: impl Fn(Value) -> R + Sync) -> Vec<Option<R>> {
    let read = crew::map(files, 4, |f| {
        let mut own = Named::new();
        let read = f.v.as_ref().map(|v| packcheck::file(f.dir, v, &mut own).map(&made));
        (read, own)
    });
    let mut out = Vec::with_capacity(files.len());
    for (f, (read, mut own)) in files.iter().zip(read) {
        names.append(&mut own);
        out.push(read.and_then(|r| r.map_err(|e| errors.push(f.error(packs, &e))).ok()));
    }
    out
}

/// Read all of `files` (no functions, function tags or structures), check them and put them in
/// place, or leave everything as it was and say what is wrong. The advancements come back.
/// `packs`: the selection; `gone`: vanilla's files that a pack takes away; `told`: what there is
/// to log about them; `first`: this is the start, which has already told what is wrong with the
/// tags of the registries it read.
pub(super) fn load_data(files: Vec<File>, packs: &[String], vanilla_at: Option<usize>, gone: &BTreeSet<&'static str>, told: &mut Vec<String>, first: bool) -> Result<BTreeMap<String, Value>, Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    let mut tell = |reg: &str, e: String| {
        if !(first && crate::data::start_files::REGISTRIES.contains(&reg)) {
            log::error!("{e}");
        }
        told.push(e);
    };
    let mut tag_lists: BTreeMap<(String, String), Vec<(usize, Value)>> = BTreeMap::new();
    let (mut entries, mut loot, mut advancements, mut recipes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let of_recipes = marks(files.iter().filter(|f| matches!(f.kind, Kind::Recipe)), (vanilla_at, gone));
    let read = crew::map(&files, 16, |f| {
        let tag = matches!(f.kind, Kind::Tag(_));
        let one = |raw: &Raw| if tag { packtags::read_file(raw) } else { raw.json().map_err(|e| (e, false)) };
        f.stack.iter().map(|(at, raw)| (*at, one(raw))).collect::<Vec<_>>()
    });
    for (f, read) in files.into_iter().zip(read) {
        let (list, dir) = match f.kind {
            Kind::Tag(reg) => {
                for (at, v) in read {
                    if let Err((e, _)) = &v {
                        let (ns, name) = f.id.split_once(':').unwrap_or(("minecraft", &f.id));
                        tell(&reg, format!("Couldn't read tag list {} from {ns}:tags/{reg}/{name}.json in data pack {}: {e}", f.id, packs[at]));
                    }
                    if !matches!(v, Err((_, false))) {
                        tag_lists.entry((reg.clone(), f.id.clone())).or_default().extend(v.ok().map(|v| (at, v)));
                    }
                }
                continue;
            }
            Kind::Entry(dir) => (&mut entries, dir),
            Kind::Loot(dir) => (&mut loot, dir),
            Kind::Advancement => (&mut advancements, "advancement"),
            Kind::Recipe => (&mut recipes, "recipe"),
            Kind::Function | Kind::FunctionTag | Kind::Structure => continue,
        };
        let Some((pack, v)) = read.into_iter().next() else { continue };
        let mut file = Json { dir, id: f.id, pack, v: None };
        match v {
            Ok(mut v) => {
                if dir == "loot_table" {
                    crate::plugin::loot::name_own_items(&mut v);
                }
                file.v = Some(Arc::new(v));
            }
            Err((e, _)) => errors.push(file.error(packs, &e)),
        }
        list.push(file);
    }
    for list in [&mut entries, &mut loot, &mut advancements, &mut recipes] {
        list.sort_by_cached_key(Json::key);
    }

    // What tags of these files need, the last ones that replace the rest.
    let mut names = Named::new();
    for ((reg, _), list) in &tag_lists {
        let Some(reg) = packtags::KINDS.into_iter().find(|kind| kind == reg) else { continue };
        let first = list.iter().rposition(|(_, file)| file.get("replace") == Some(&Value::Bool(true))).unwrap_or(0);
        names.extend(list[first..].iter().flat_map(|(_, file)| packtags::needs(file)).map(|id| (reg, false, id)));
    }

    // Install the new entries (references between them must resolve), check every file,
    // and put the old ones back if anything fails. Tags come first: the rest names them.
    let mut tags = packtags::merge(tag_lists, vanilla_at, gone, packs, &mut tell);
    packtags::settle(&mut tags, vanilla_at.is_some());
    tags.extend(gone.iter().filter(|p| packtags::KINDS.iter().any(|kind| p.strip_prefix(kind).is_some_and(|p| p.starts_with('/')))).map(|p| (p.to_string(), None)));
    if vanilla_at.is_none() {
        tags.extend(packtags::KINDS.iter().map(|kind| (format!("-{kind}/"), None)));
    }
    let old_tags = packtags::install(tags);
    let old_entries = predicate::pack_entries();
    let old_loot = loot::replace_pack_files(loot.iter().map(|f| (f.key(), f.v.clone().map(Held::Open))).collect());
    predicate::set_pack_entries(entries.iter().filter_map(|f| Some((f.key(), json_tag(f.v.as_ref()?)))));
    let read = check(&entries, packs, &mut names, &mut errors, |v| (json_tag(&v), Arc::new(v)));
    // The loot code reads predicates as JSON: it gets the packs' ones beside the tables.
    let mut ready = loot::PackFiles::new();
    let mut good = Vec::new();
    for (f, (tag, v)) in entries.iter().zip(read).filter_map(|(f, read)| Some((f, read?))) {
        if f.dir == "predicate" {
            ready.insert(f.key(), Some(Held::Open(v)));
        }
        good.push((f.key(), tag));
    }
    predicate::set_pack_entries(good.into_iter());
    let read = check(&loot, packs, &mut names, &mut errors, Arc::new);
    ready.extend(loot.iter().zip(read).filter_map(|(f, v)| Some((f.key(), Some(Held::Open(v?))))));
    // Recipes are read with the new tags.
    let read = check(&recipes, packs, &mut names, &mut errors, |v| json_tag(&v));
    let crafted: BTreeMap<String, Compound> = recipes.iter().zip(read).filter_map(|(f, t)| if let Some(Tag::Compound(c)) = t { Some((f.id.clone(), c)) } else { None }).collect();
    // Item tags decide what ingredients take, so changed tags need the recipes read again.
    let tags_changed = !crate::data::items::datapack_overlay_keys().is_empty();
    let old_recipes = crate::game::recipe::used();
    crate::game::recipe::install_known((tags_changed || !crafted.is_empty()).then_some(crafted), of_recipes);
    // Advancements name all of these.
    let read = check(&advancements, packs, &mut names, &mut errors, |v| v);
    let made: BTreeMap<String, Value> = advancements.iter().zip(read).filter_map(|(f, v)| Some((f.id.clone(), v?))).collect();

    let have: HashSet<String> = [&entries, &loot, &advancements, &recipes].into_iter().flatten().map(Json::key).collect();
    let broken = |errors: &[String]| -> HashSet<String> { errors.iter().filter_map(|e| Some(e.split_once(" (data pack ")?.0.to_string())).collect() };
    errors.extend(packtags::missed(|kind, name| have.contains(&format!("{kind}/minecraft:{name}")), gone, &broken(&errors), &mut names));
    let broken = broken(&errors);
    let missing = codec::unbound(&names, |reg, id| broken.contains(format!("minecraft:{reg} {id}").as_str()));
    errors.extend(missing.into_iter().map(|(reg, e)| format!("minecraft:root minecraft:{reg}: {e}")));
    if errors.is_empty() {
        ready = fitting_loot(ready, &entries, &mut errors);
    }
    if !errors.is_empty() {
        crate::game::recipe::put_back(old_recipes);
        predicate::restore_pack_entries(old_entries);
        loot::replace_pack_files(old_loot);
        loot::pack_files_settled();
        packtags::install(old_tags);
        return Err(errors);
    }
    // (Each is made ready from it when it is first used, and that is all.)
    let ready: Vec<(String, Option<Held>)> = ready.into_iter().collect();
    let packed = crew::map(&ready, 16, |(_, file)| file.as_ref().map(Held::packed));
    loot::replace_pack_files(ready.into_iter().map(|(key, _)| key).zip(packed).collect());
    loot::pack_files_settled();
    Ok(made)
}

/// The packs' loot data, once it is known that everything in it has what it asks for where
/// it is used, and that nothing holds itself (`VanillaRegistries.validateLootData`). A file
/// that takes the place of a vanilla one can break the others that use it, so all are
/// looked at then.
fn fitting_loot(files: loot::PackFiles, others: &[Json], errors: &mut Vec<String>) -> loot::PackFiles {
    const KINDS: [&str; 6] = ["predicate", "item_modifier", "slot_source", "loot_table", "context_float_provider", "context_int_provider"];
    let mut look: BTreeSet<(&'static str, String)> = Default::default();
    let mut replaced = false;
    for key in files.keys().cloned().chain(others.iter().map(Json::key)) {
        let Some((kind, id)) = key.split_once('/') else { continue };
        let Some(kind) = KINDS.iter().find(|k| **k == kind) else { continue };
        replaced |= id.strip_prefix("minecraft:").is_some_and(|id| crate::data::items::datapack_json(&format!("{kind}/{id}")).is_some());
        look.insert((kind, id.to_string()));
    }
    if replaced {
        look.extend(KINDS.iter().flat_map(|kind| loot::ids(kind).into_iter().map(move |id| (*kind, id))));
    }
    // (The files are read from where the game reads them.)
    let before = loot::replace_pack_files(files);
    let look: Vec<(&'static str, String)> = look.into_iter().collect();
    let wrong = crew::map(&look, 16, |(kind, id)| crate::game::loot_context::check_file(kind, id).err());
    errors.extend(look.iter().zip(wrong).filter_map(|((kind, id), e)| Some(format!("minecraft:{kind} {id}: {}", e?))));
    loot::replace_pack_files(before)
}
