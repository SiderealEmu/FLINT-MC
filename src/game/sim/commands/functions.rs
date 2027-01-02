//! Functions: data pack `.mcfunction` files and function tags (vanilla
//! `ServerFunctionLibrary`/`ServerFunctionManager`), macros, `/function`, `/return`,
//! `/schedule` (vanilla `TimerQueue`, saved in `data/minecraft/scheduled_events.dat`),
//! `/reload` and `/datapack`, and the `#minecraft:load` and `#minecraft:tick` tags.
//!
//! How they run, in which order and what `return` ends: chain.rs.

use super::packdata::{File, Kind, load_data, marks};
use super::packs::{self, Pack, Raw};
use super::share::Share;
use super::*;
use crate::command::args::NbtPath;
use crate::game::crew;
use crate::game::features::Features;
use crate::game::plugin_packs;
use crate::memory::Cold;
use crate::nbt::{Compound, Tag};
use rustc_hash::FxHashMap;
use smallvec::{SmallVec, smallvec};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) type Body = Arc<Commands>;

/// What a command was read from, for `/debug function`: nobody else asks.
#[derive(Clone)]
pub(in crate::game::sim) enum Words {
    /// A typed one's, or one's that was made of a macro.
    Own(Arc<str>),
    /// Those of a data pack's function are kept as a whole, and long ones on the disk.
    InFile(Arc<Written>, u32),
}

pub(in crate::game::sim) struct Written {
    all: Cold,
    /// Where each line ends.
    ends: Box<[u32]>,
}

impl Words {
    pub fn read(&self) -> Cow<'_, str> {
        match self {
            Words::Own(s) => Cow::Borrowed(s),
            Words::InFile(w, line) => {
                let line = *line as usize;
                let from = if line == 0 { 0 } else { w.ends[line - 1] as usize };
                let read = w.all.part(from, w.ends[line] as usize - from).unwrap_or_default();
                Cow::Owned(String::from_utf8_lossy(&read).into_owned())
            }
        }
    }
}

/// One command of a function: its text and its parse.
#[derive(Clone)]
pub(in crate::game::sim) struct Line {
    pub text: Words,
    /// (Lines share those that they have in common.)
    pub stages: Arc<[Arc<Stage>]>,
    /// What runs the last of them.
    pub run: Runner,
    /// What that may change (`share`).
    pub changes: super::share::Kinds,
    pub gates: super::quick::Gates,
}

/// The commands of a function.
pub(super) struct Commands {
    pub id: Arc<str>,
    lines: Vec<Line>,
    /// What each line has in common with those around it (empty: nothing).
    shares: Box<[Share]>,
    /// Made of a macro: a number for the names of its arguments (`List.hashCode`), which is
    /// in the name that `/debug function` writes.
    pub made: Option<i32>,
}

impl std::ops::Deref for Commands {
    type Target = [Line];
    fn deref(&self) -> &[Line] {
        &self.lines
    }
}

impl Commands {
    pub fn new(id: Arc<str>, lines: Vec<Line>, made: Option<i32>) -> Commands {
        Commands { id, shares: super::share::shares(&lines), lines, made }
    }

    /// What a line has in common with those around it, if anything.
    #[inline]
    pub fn share(&self, line: u32) -> Option<Share> {
        self.shares.get(line as usize).copied().filter(|s| s.same != 0 || s.keep != 0)
    }
}

enum Entry {
    Cmd(Line),
    /// A `$` line: text segments around the variables (indices into `params`).
    Macro { segs: Vec<String>, vars: Vec<usize> },
}

/// Functions to run, nearly always one, and what they do with the arguments given.
pub(super) type Called = SmallVec<[Body; 1]>;

pub(in crate::game::sim) struct Function {
    pub id: Arc<str>,
    /// A function without macro lines, parsed once.
    plain: Option<Body>,
    /// The lines of any other.
    entries: Vec<Entry>,
    params: Vec<String>,
    /// `File::mark` of what it was read from.
    mark: u64,
}

impl Function {
    pub fn is_macro(&self) -> bool {
        self.plain.is_none()
    }
}

#[derive(Clone)]
struct Event {
    trigger: i64,
    /// The function id, or `#` and the tag.
    id: String,
    tag: bool,
    name: String,
    seq: u64,
}

pub(in crate::game::sim) struct Functions {
    dir: PathBuf,
    level: u8,
    /// The world's experiments: packs that need others stay off.
    pub features: Features,
    pub packs: Vec<Pack>,
    pub selected: Vec<String>,
    pub fns: FxHashMap<Arc<str>, Arc<Function>>,
    pub tags: FxHashMap<String, Vec<String>>,
    /// Run `#minecraft:load` on the next tick.
    post_reload: bool,
    events: Vec<Event>,
    seq: u64,
    events_dirty: bool,
    /// What was made of macro functions lately.
    macros: super::made::Macros,
    /// Advancement files from the enabled packs, until the advancements are made of them
    /// (`adv_refresh`), and a counter bumped by every reload so that they are.
    pub adv_files: BTreeMap<String, serde_json::Value>,
    pub generation: u64,
    /// Vanilla's command tree with the plugins' commands (None: there are none). Packs are read
    /// before plugins start: `settled` says that they have.
    tree: Option<Arc<Tree>>,
    settled: bool,
    /// Functions that could not be read (id, text and why): a plugin may bring the commands
    /// they miss. And the function tags' files, for when it does.
    unread: Vec<Unread>,
    tag_files: TagFiles,
    /// The command tree at the last load: functions may have been read with it.
    read_by: Option<Arc<Tree>>,
    /// What tells the packs' other files (tags, loot tables and so on) from any others, with
    /// `items::overlay_load` after they were read; and what was told of them.
    data: Option<(u64, u64)>,
    told: Vec<String>,
    /// The same when not all of it could be read.
    tags_told: Vec<String>,
    /// Packs of plugins with files that cannot be read: they do not count until there are others in their place.
    left_out: Vec<String>,
    /// Since which `generation` those are the same.
    pub data_since: u64,
    /// What tells the packs' structure templates from any others.
    templates: Option<u64>,
}

/// A function that could not be read.
/// The beginning of what is wrong: some of it repeats a whole file.
pub(super) fn shortly(why: &str) -> String {
    match why.char_indices().nth(300) {
        Some((at, _)) => format!("{}...", &why[..at]),
        None => why.into(),
    }
}

/// What cannot be read of the files that `/reload` reads, in the packs that the world in `dir` starts with: how many
/// packs there are besides the game's own, a line for each thing, and whether all of them count. Nothing is written.
pub(super) fn look_over(dir: &Path) -> (usize, Vec<String>, bool) {
    let features = crate::game::features::saved(dir);
    let found = packs::discover(dir, false);
    let (enabled, disabled) = packs::read_selection(dir);
    let mut counts = packs::select(&found, &enabled, &disabled, features, true);
    let many = counts.iter().filter(|id| found.iter().any(|p| &p.id == *id && !p.feature_pack) && *id != "vanilla").count();
    let mut f = Functions::blank(dir, 2, features);
    let mut out = Vec::new();
    while let Err(errors) = f.load_packs(&found, &counts) {
        let broken: Vec<(&Pack, String)> =
            whose(&errors, &f.tags_told).into_iter().filter_map(|(id, why)| Some((found.iter().find(|p| p.id == id && id != "vanilla" && counts.contains(&p.id))?, why))).collect();
        for (p, first) in &broken {
            let first = shortly(&first.strip_prefix("minecraft:").unwrap_or(first).replacen(&format!(" (data pack {})", p.id), "", 1));
            let what = if p.of_plugin() { "would be left out" } else { "would switch off all data packs" };
            out.push(format!("Data pack {}: {what}: {first}", p.id));
        }
        if broken.is_empty() {
            out.push(format!("Data packs: {}", errors.first().map_or("cannot be read".into(), |e| shortly(e))));
            return (many, out, false);
        }
        let broken: Vec<String> = broken.iter().map(|(p, _)| p.id.clone()).collect();
        counts.retain(|id| !broken.contains(id));
    }
    let good = out.is_empty();
    if let Some(Unread { id, why, .. }) = f.unread.first() {
        let more = if f.unread.len() > 1 { format!(", and {} more", f.unread.len() - 1) } else { String::new() };
        out.push(format!("Data packs: a function cannot be read (unless a plugin has the command): {id}: {}{more}", shortly(why)));
    }
    (many, out, good)
}

/// Which packs brought what is wrong, and the first thing for each: `errors` of the registries, and what was `told` of the
/// tags meanwhile. A tag that cannot be read takes files along that are good, the game's own too: if nobody else is to
/// blame, it is whoever put something into a tag that is not there.
fn whose(errors: &[String], told: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in errors {
        if let Some((pack, _)) = e.split_once(" (data pack ").and_then(|(_, rest)| rest.split_once("):")) {
            out.entry(pack.to_string()).or_insert_with(|| e.clone());
        }
    }
    if out.keys().any(|id| id != "vanilla") {
        return out;
    }
    // (What is missing may be another tag, which is somebody else's doing then.)
    for of_tags in [false, true] {
        for e in told {
            let missing = e.split_once(" as it is missing following references: ").map_or("", |(_, list)| list);
            for (what, pack) in missing.split("), ").filter_map(|one| one.split_once(" (from ")).filter(|(what, _)| what.starts_with('#') == of_tags) {
                let why = || format!("tag {}: there is no {what}", e.strip_prefix("Couldn't load tag ").and_then(|e| e.split(' ').next()).unwrap_or_default());
                out.entry(pack.trim_end_matches(')').to_string()).or_insert_with(why);
            }
        }
        if out.keys().any(|id| id != "vanilla") {
            break;
        }
    }
    out
}

/// What the owner is told of a plugin's pack that is left out.
fn without(pack: &str) -> String {
    let plugin = pack.strip_prefix(plugin_packs::PREFIX).unwrap_or(pack);
    format!("{plugin} has data pack files that this version of the game cannot read, so none of its functions, recipes, loot, tags and advancements count")
}

struct Unread {
    id: String,
    mark: u64,
    text: String,
    why: String,
}

impl Functions {
    /// As if a data pack brought it.
    #[cfg(test)]
    pub fn add_advancement(&mut self, id: &str, file: serde_json::Value) {
        self.adv_files.insert(id.to_string(), file);
        self.generation += 1;
        self.data_since = self.generation;
    }

    #[cfg(test)]
    pub fn has(&self, id: &str) -> bool {
        self.fns.contains_key(id)
    }

    /// The plugins whose data packs do not count, a line for each.
    pub fn plugins_left_out(&self) -> Vec<String> {
        self.left_out.iter().map(|id| without(id)).collect()
    }

    /// Whether a scheduled call comes by then.
    pub fn due_by(&self, now: i64) -> bool {
        self.events.iter().any(|e| e.trigger <= now)
    }

    pub fn load(dir: &Path, level: u8, features: Features) -> Functions {
        let mut f = Functions::blank(dir, level, features);
        f.load_events();
        f.reload(None);
        f
    }

    /// None yet.
    pub(super) fn blank(dir: &Path, level: u8, features: Features) -> Functions {
        Functions {
            dir: dir.to_path_buf(),
            level,
            features,
            packs: Vec::new(),
            selected: Vec::new(),
            fns: Default::default(),
            tags: Default::default(),
            post_reload: true,
            events: Vec::new(),
            seq: 0,
            events_dirty: false,
            macros: Default::default(),
            adv_files: BTreeMap::new(),
            generation: 0,
            tree: None,
            settled: false,
            unread: Vec::new(),
            tag_files: BTreeMap::new(),
            read_by: None,
            data: None,
            told: Vec::new(),
            tags_told: Vec::new(),
            left_out: Vec::new(),
            data_since: 0,
            templates: None,
        }
    }

    /// Find the packs again, choose the enabled ones (level.dat's plus any new pack nobody disabled), and load
    /// their functions and tags. With a `selection` (from `/datapack`) it stays with the packs that are known:
    /// a new one is not one that somebody turned off, and the next `/reload` turns it on.
    /// False: a pack file could not be read, and (like vanilla) nothing changed, not even
    /// which packs are enabled. At startup Flint then goes on with the vanilla pack alone
    /// (vanilla refuses to start; its `--safeMode` does the same). If it is a plugin's pack, only that
    /// one is left out, until its files are others.
    pub fn reload(&mut self, selection: Option<Vec<String>>) -> bool {
        self.reload_new(selection, &[])
    }

    /// The same when these packs of plugins have other files than before, or are there for the first time: if they
    /// cannot be read, they are left out.
    pub fn reload_new(&mut self, selection: Option<Vec<String>>, new: &[String]) -> bool {
        // (At the start `start_packs` has told of them.)
        let known = selection.is_some();
        let found = if known { std::mem::take(&mut self.packs) } else { packs::discover(&self.dir, self.generation != 0) };
        let (enabled, disabled) = packs::read_selection(&self.dir);
        let sel: Vec<String> = match selection {
            Some(s) => s.into_iter().filter(|id| found.iter().any(|p| &p.id == id)).collect(),
            None => packs::select(&found, &enabled, &disabled, self.features, self.generation == 0),
        };
        let first = self.generation == 0;
        let mut left_out: Vec<String> = self.left_out.iter().filter(|id| !new.contains(id) && sel.contains(id)).cloned().collect();
        let mut counts: Vec<String> = sel.iter().filter(|id| !left_out.contains(id)).cloned().collect();
        let mut loaded = self.load_packs(&found, &counts);
        while let Err(errors) = &loaded {
            // One broken pack among the plugins does not take all the others with it.
            let may_go = |p: &Pack| p.of_plugin() && counts.contains(&p.id) && (first || new.contains(&p.id));
            let whose = whose(errors, &self.tags_told);
            let broken: Vec<String> = found.iter().filter(|p| may_go(p) && whose.contains_key(&p.id)).map(|p| p.id.clone()).collect();
            if broken.is_empty() {
                break;
            }
            log::error!("Registry loading errors:\n{}", errors.join("\n"));
            for id in &broken {
                log::error!("{}: the files are named above", without(id));
            }
            counts.retain(|id| !broken.contains(id));
            left_out.extend(broken);
            loaded = self.load_packs(&found, &counts);
        }
        if let Err(errors) = loaded {
            log::error!("Registry loading errors:\n{}", errors.join("\n"));
            if !first {
                log::warn!("Failed to execute reload: keeping the old data");
                if known {
                    self.packs = found;
                }
                return false;
            }
            log::error!("Failed to load datapacks: starting with the vanilla data pack only. Fix the data packs above (vanilla would not start with them)");
            let vanilla = vec!["vanilla".to_string()];
            if let Err(e) = self.load_packs(&found, &vanilla) {
                log::error!("The vanilla data pack failed too: {}", e.join("; "));
            }
            self.packs = found;
            self.selected = vanilla;
            self.left_out = left_out;
            return false;
        }
        let off: Vec<String> = found.iter().filter(|p| !sel.contains(&p.id)).map(|p| p.id.clone()).collect();
        if sel != enabled || off != disabled {
            packs::write_selection(&self.dir, &sel, &off);
        }
        self.packs = found;
        self.selected = counts;
        self.left_out = left_out;
        true
    }

    /// Which packs there are now (`PackRepository.reload`). Those that have gone are not among the enabled any more.
    fn look_for_packs(&mut self, tell: bool) {
        self.packs = packs::discover(&self.dir, tell);
        let there = &self.packs;
        self.selected.retain(|id| there.iter().any(|p| &p.id == id));
    }

    /// Plugins with other commands are about to come: what is wrong with functions is told when they are there.
    pub fn commands_come(&mut self) {
        self.settled = false;
    }

    /// Read the selected packs' files (later packs override earlier ones; tags merge unless
    /// they say `replace`). The registries vanilla reloads as a whole (loot tables, item
    /// modifiers, predicates, number providers, advancements) must all read, or nothing is
    /// changed and the errors come back; a function that fails to parse is only left out.
    /// What is as it was at the last load is not read again. The game waits for this (as in
    /// vanilla), so the crew helps with it.
    fn load_packs(&mut self, found: &[Pack], selected: &[String]) -> Result<(), Vec<String>> {
        let packs::Counting { files, gone, gone_templates, ignored, .. } = packs::counting(found, selected);
        ignored.iter().for_each(|why| log::warn!("{why}"));
        let mut files: Vec<File> = files.into_iter().filter_map(|(path, stack)| File::of(&path, stack)).collect();
        for (f, mark) in crew::map(&files, 32, File::mark).into_iter().enumerate() {
            files[f].mark = mark;
        }
        let (mut fns, mut tag_files, mut structures, mut data) = (Vec::new(), BTreeMap::new(), Vec::new(), Vec::new());
        for f in files {
            match f.kind {
                Kind::Function => fns.push(f),
                Kind::FunctionTag => {
                    for (at, raw) in &f.stack {
                        let read = super::packtags::read_file(raw);
                        if let Err((e, _)) = &read {
                            let (ns, name) = f.id.split_once(':').unwrap_or(("minecraft", &f.id));
                            log::error!("Couldn't read tag list {} from {ns}:tags/function/{name}.json in data pack {}: {e}", f.id, selected[*at]);
                        }
                        if !matches!(read, Err((_, false))) {
                            tag_files.entry(f.id.clone()).or_insert_with(Vec::new).extend(read.ok().map(|v| (selected[*at].as_str().into(), v)));
                        }
                    }
                }
                Kind::Structure => structures.push(f),
                _ => data.push(f),
            }
        }

        // Everything the functions name is the same: those that did not change either stay as they are.
        let vanilla_at = selected.iter().position(|s| s == "vanilla");
        let overlay = crate::data::items::overlay_load;
        let mark = marks(&data, (selected, &gone));
        let same = self.data == Some((mark, overlay()));
        if same {
            self.told.iter().for_each(|e| log::error!("{e}"));
        } else {
            let mut told = Vec::new();
            let read = load_data(data, selected, vanilla_at, &gone, &mut told, self.data.is_none());
            // The tags its conditions name may be others now. (What it held before is never freed.)
            if self.data.is_none_or(|(_, before)| before != overlay()) {
                crate::game::enchant_fx::reload();
            }
            // (If not all of it can be read, what was told of the tags may say why.)
            self.adv_files = read.inspect_err(|_| self.tags_told.clone_from(&told))?;
            // (They may name advancements of the packs, which come to life in the next tick.)
            advcmd::expect(&self.adv_files);
            (self.data, self.told, self.data_since) = (Some((mark, overlay())), told, self.generation + 1);
        }

        let kept = same && match (&self.read_by, &self.tree) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let (mut before, unread) = (std::mem::take(&mut self.fns), std::mem::take(&mut self.unread));
        let mut unread: HashMap<String, Unread> = unread.into_iter().map(|u| (u.id.clone(), u)).collect();
        let mut todo = Vec::new();
        for mut f in fns {
            if kept && before.get(&*f.id).is_some_and(|old| old.mark == f.mark) {
                self.fns.extend(before.remove_entry(&*f.id));
            } else if kept && let Some(old) = unread.remove(&f.id).filter(|old| old.mark == f.mark) {
                self.unread.push(old);
            } else if let Some((_, raw)) = f.stack.pop() {
                todo.push((f.id, f.mark, raw));
            }
        }
        // (To take thousands of functions apart takes a while.)
        let before = parking_lot::Mutex::new(before);
        crew::crew().later(1, move |_| before.lock().clear());
        (self.tag_files, self.read_by) = (tag_files, self.tree.clone());
        self.read_functions(todo);
        if self.settled {
            self.tell_unread();
        }

        use crate::world::worldgen::structure::template;
        let mark = marks(&structures, (vanilla_at, gone_templates.iter().collect::<std::collections::BTreeSet<_>>()));
        let templates = (self.templates != Some(mark)).then(|| {
            let read = crew::map(&structures, 8, |f| f.stack.first().and_then(|(_, raw)| raw.keep()));
            template::PackTemplates { files: structures.iter().zip(read).filter_map(|(f, bytes)| Some((f.id.clone(), bytes?))).collect(), vanilla_off: vanilla_at.is_none(), gone: gone_templates }
        });
        self.templates = Some(mark);
        template::set_sources(self.dir.join("generated"), templates);
        self.macros = Default::default();
        self.post_reload = true;
        self.generation += 1;
        if !self.fns.is_empty() {
            log::info!("Loaded {} functions and {} function tags from {} data packs", self.fns.len(), self.tags.len(), selected.len());
        }
        Ok(())
    }

    /// Read functions (id, `File::mark` and what is in them). The number of those that could be.
    fn read_functions(&mut self, files: Vec<(String, u64, Raw)>) -> usize {
        let own = self.tree.clone();
        let tree = own.as_deref().unwrap_or_else(|| tree());
        let ctx = ParseCtx::new(self.level);
        let pool = SharedPool::default();
        let read = crew::map(&files, 8, |(id, mark, raw)| {
            let bytes = raw.read().map_err(|e| (String::new(), e))?;
            // (To look for what is no UTF-8 takes longer than to see that nothing is.)
            let text = std::str::from_utf8(&bytes).map_or_else(|_| String::from_utf8_lossy(&bytes), Cow::Borrowed);
            let read = parse_function(id, &text, tree, &ctx, &pool);
            read.map(|f| Arc::new(Function { mark: *mark, ..f })).map_err(|why| (text.into_owned(), why))
        });
        let mut good = 0;
        self.fns.reserve(files.len());
        for ((id, mark, _), read) in files.into_iter().zip(read) {
            match read {
                Ok(f) => {
                    self.fns.insert(f.id.clone(), f);
                    good += 1;
                }
                Err((text, why)) => self.unread.push(Unread { id, mark, text, why }),
            }
        }
        self.unread.sort_by(|a, b| a.id.cmp(&b.id));
        self.tags = resolve_tags(&self.tag_files, &self.fns);
        good
    }

    fn tell_unread(&self) {
        for Unread { id, why, .. } in &self.unread {
            log::error!("Failed to load function {id}: {why}");
        }
    }

    /// The plugins' commands are these now: functions may use them. (One that names a command
    /// which is gone fails when it comes to it.)
    pub fn plugin_commands(&mut self, tree: Option<Arc<Tree>>) {
        (self.tree, self.macros) = (tree, Default::default());
        let first = !std::mem::replace(&mut self.settled, true);
        let unread = std::mem::take(&mut self.unread);
        let read = if unread.is_empty() { 0 } else { self.read_functions(unread.into_iter().map(|u| (u.id, u.mark, Raw::Read(u.text.into_bytes()))).collect()) };
        if read > 0 {
            log::info!("Loaded {read} functions that use commands of plugins");
        }
        if first {
            self.tell_unread();
        }
    }

    fn events_path(&self) -> PathBuf {
        self.dir.join("data/minecraft/scheduled_events.dat")
    }

    fn load_events(&mut self) {
        let Ok(root) = crate::world::read_gzip_nbt(&self.events_path()) else { return };
        let Some(list) = root.compound("data").and_then(|d| d.list("events")) else { return };
        for e in list {
            let Tag::Compound(e) = e else { continue };
            let (Some(trigger), Some(id), Some(cb)) = (e.long("trigger_time"), e.str("id"), e.compound("callback")) else { continue };
            let tag = cb.str("type") == Some("minecraft:function_tag");
            let Some(name) = cb.str("id") else { continue };
            self.schedule(trigger, id.to_string(), tag, name.to_string());
        }
    }

    /// What was to come is somebody else's to do.
    pub fn forget_events(&mut self) {
        self.events.clear();
    }

    /// `TimerQueue.schedule`: what is already to come at that very time does not come twice.
    fn schedule(&mut self, trigger: i64, id: String, tag: bool, name: String) {
        if !self.events.iter().any(|e| e.trigger == trigger && e.id == id) {
            self.seq += 1;
            self.events.push(Event { trigger, id, tag, name, seq: self.seq });
        }
    }

    pub fn save(&mut self) {
        if !self.events_dirty {
            return;
        }
        let mut list = Vec::new();
        let mut sorted = self.events.clone();
        sorted.sort_by_key(|e| (e.trigger, e.seq));
        for e in sorted {
            let mut cb = Compound::new();
            cb.insert("type", Tag::String(if e.tag { "minecraft:function_tag" } else { "minecraft:function" }.into()));
            cb.insert("id", Tag::String(e.name.clone()));
            let mut c = Compound::new();
            c.insert("trigger_time", Tag::Long(e.trigger));
            c.insert("id", Tag::String(e.id.clone()));
            c.insert("callback", Tag::Compound(cb));
            list.push(Tag::Compound(c));
        }
        let mut data = Compound::new();
        data.insert("events", Tag::List(10, list));
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(data));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        let path = self.events_path();
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match crate::world::write_gzip_nbt(&path, &root) {
            Ok(()) => self.events_dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", path.display()),
        }
    }

    /// What `/schedule clear` can take back (it reads no `#`).
    pub fn scheduled(&self) -> impl Iterator<Item = &String> {
        self.events.iter().map(|e| &e.id).filter(|id| !id.starts_with('#'))
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.fns.keys().map(|id| &**id)
    }

    /// The function tags, without their `#`.
    pub fn tag_names(&self) -> impl Iterator<Item = &String> {
        self.tags.keys()
    }
}

/// `BufferedReader.readLine`: a line ends with "\n", "\r" or both.
fn lines(mut text: &str) -> Vec<&str> {
    let mut list = Vec::new();
    while !text.is_empty() {
        let at = text.bytes().position(|b| matches!(b, b'\n' | b'\r')).unwrap_or(text.len());
        list.push(&text[..at]);
        text = text[at..].strip_prefix("\r\n").or_else(|| text.get(at + 1..)).unwrap_or("");
    }
    list
}

/// `String.trim`: what is not above a space goes, and nothing else (a no-break space stays).
fn trim(line: &str) -> &str {
    line.trim_matches(|c| c <= ' ')
}

/// Vanilla `CommandFunction.fromLines`.
fn parse_function(id: &str, text: &str, tree: &Tree, ctx: &ParseCtx, pool: &SharedPool) -> Result<Function, String> {
    let lines = lines(text);
    let mut entries = Vec::new();
    let mut params: Vec<String> = Vec::new();
    let (mut all, mut ends) = (String::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        let number = i + 1;
        let mut line = trim(lines[i]).to_string();
        while line.ends_with('\\') {
            i += 1;
            if i == lines.len() {
                return Err("Line continuation at end of file".into());
            }
            line.pop();
            line.push_str(trim(lines[i]));
        }
        i += 1;
        if line.len() > 2_000_000 {
            return Err(format!("Command too long: {} characters", line.len()));
        }
        let Some(first) = line.chars().next() else { continue };
        match first {
            '#' => {}
            '/' => {
                if line[1..].starts_with('/') {
                    return Err(format!("Unknown or invalid command '{line}' on line {number} (if you intended to make a comment, use '#' not '//')"));
                }
                let name: String = line[1..].chars().take_while(|c| crate::command::reader::Reader::is_unquoted(*c)).collect();
                return Err(format!("Unknown or invalid command '{line}' on line {number} (did you mean '{name}'? Do not use a preceding forwards slash.)"));
            }
            '$' => {
                let (segs, names) = template(&line[1..]).map_err(|e| format!("Can't parse function line {number}: '{}': {e}", &line[1..]))?;
                let vars = names
                    .into_iter()
                    .map(|n| match params.iter().position(|p| *p == n) {
                        Some(i) => i,
                        None => {
                            params.push(n);
                            params.len() - 1
                        }
                    })
                    .collect();
                entries.push(Entry::Macro { segs, vars });
            }
            _ => {
                let parts = dispatch::parse_parts(tree, &line, ctx).map_err(|e| format!("Whilst parsing command on line {number}: {}", e.message()))?;
                all.push_str(&line);
                ends.push(all.len() as u32);
                let line = Arc::from(line);
                let stages = pool.share(&line, parts);
                entries.push(Entry::Cmd(Line::of(line, stages)));
            }
        }
    }
    let written = Arc::new(Written { all: Cold::new(all.into_bytes()), ends: ends.into() });
    let lines = entries.iter_mut().filter_map(|e| if let Entry::Cmd(l) = e { Some(l) } else { None });
    lines.zip(0..).for_each(|(l, n)| l.text = Words::InFile(written.clone(), n));
    let mut plain = None;
    if params.is_empty() && entries.iter().all(|e| matches!(e, Entry::Cmd(_))) {
        // (Not collected in place, which would keep the room that `entries` had left over.)
        let mut lines = Vec::with_capacity(entries.len());
        lines.extend(entries.drain(..).filter_map(|e| if let Entry::Cmd(l) = e { Some(l) } else { None }));
        plain = Some(Arc::new(Commands::new(id.into(), lines, None)));
    }
    entries.shrink_to_fit();
    Ok(Function { id: id.into(), plain, entries, params, mark: 0 })
}

/// Vanilla `StringTemplate.fromString`: text segments and `$(name)` variables.
pub(in crate::game) fn template(s: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let mut segs = Vec::new();
    let mut vars = Vec::new();
    let mut start = 0;
    let mut i = s.find('$');
    while let Some(at) = i {
        if at + 1 < s.len() && s.as_bytes()[at + 1] == b'(' {
            segs.push(s[start..at].to_string());
            let end = s[at + 1..].find(')').map(|e| e + at + 1).ok_or("Unterminated macro variable")?;
            let name = &s[at + 2..end];
            if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(format!("Invalid macro variable name '{name}'"));
            }
            vars.push(name.to_string());
            start = end + 1;
            i = s[start..].find('$').map(|x| x + start);
        } else {
            i = s[at + 1..].find('$').map(|x| x + at + 1);
        }
    }
    if start == 0 {
        return Err("No variables in macro".into());
    }
    if start != s.len() {
        segs.push(s[start..].to_string());
    }
    Ok((segs, vars))
}

/// Vanilla `MacroFunction.stringify`.
fn stringify(tag: &Tag) -> String {
    use crate::command::snbt::tag_zero;
    fn decimal(v: f64) -> String {
        // DecimalFormat("#") with at most 15 fraction digits: no exponent, no trailing zeros
        // and no zero in front of the point either (`.5`).
        if v.is_infinite() {
            return if v > 0.0 { "∞" } else { "-∞" }.into();
        }
        let mut s = v.to_string();
        if s.split_once('.').is_some_and(|(_, f)| f.len() > 15) {
            s = format!("{v:.15}");
            s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
        }
        match s.strip_prefix('-') {
            Some(p) if p.starts_with("0.") => format!("-{}", &p[1..]),
            None if s.starts_with("0.") => s[1..].into(),
            _ => s,
        }
    }
    match tag {
        Tag::Float(v) => decimal(tag_zero(*v as f64)),
        Tag::Double(v) => decimal(tag_zero(*v)),
        Tag::Byte(v) => (*v as i32).to_string(),
        Tag::Short(v) => (*v as i32).to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::String(s) => s.clone(),
        other => crate::command::snbt::to_snbt(other),
    }
}

/// The files of each function tag, each with the pack it is from.
type TagFiles = BTreeMap<String, Vec<(Arc<str>, serde_json::Value)>>;

/// Entries of a function tag: whom it names, whether that must be there, and the pack that says so.
type Entries<'a> = Vec<(String, bool, &'a str)>;

/// Vanilla `TagLoader`: merge each tag's files, then expand `#tag` references. A tag with
/// a missing required reference is left out.
fn resolve_tags(files: &TagFiles, fns: &FxHashMap<Arc<str>, Arc<Function>>) -> FxHashMap<String, Vec<String>> {
    let mut raw: BTreeMap<String, Entries> = BTreeMap::new();
    for (id, list) in files {
        let mut entries: Entries = Vec::new();
        for (from, v) in list {
            if v.get("replace").and_then(|r| r.as_bool()).unwrap_or(false) {
                entries.clear();
            }
            for e in v.get("values").and_then(|x| x.as_array()).into_iter().flatten() {
                let (s, required) = match e {
                    serde_json::Value::String(s) => (s.clone(), true),
                    serde_json::Value::Object(o) => (o.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(), o.get("required").and_then(|x| x.as_bool()).unwrap_or(true)),
                    _ => continue,
                };
                let s = match s.strip_prefix('#') {
                    Some(t) => format!("#{}", norm(t)),
                    None => norm(&s),
                };
                entries.push((s, required, from));
            }
        }
        raw.insert(id.clone(), entries);
    }
    fn expand(id: &str, raw: &BTreeMap<String, Entries>, fns: &FxHashMap<Arc<str>, Arc<Function>>, stack: &mut Vec<String>, done: &mut HashMap<String, Option<Vec<String>>>) -> Option<Vec<String>> {
        if let Some(r) = done.get(id) {
            return r.clone();
        }
        if stack.iter().any(|s| s == id) {
            return None;
        }
        stack.push(id.to_string());
        let mut out: Vec<String> = Vec::new();
        let mut missing = Vec::new();
        for (e, required, from) in raw.get(id).into_iter().flatten() {
            if let Some(t) = e.strip_prefix('#') {
                match raw.contains_key(t).then(|| expand(t, raw, fns, stack, done)).flatten() {
                    Some(list) => {
                        for f in list {
                            if !out.contains(&f) {
                                out.push(f);
                            }
                        }
                    }
                    None if *required => missing.push(format!("{e} (from {from})")),
                    None => {}
                }
            } else if fns.contains_key(&**e) {
                if !out.contains(e) {
                    out.push(e.clone());
                }
            } else if *required {
                missing.push(format!("{e} (from {from})"));
            }
        }
        stack.pop();
        let r = if missing.is_empty() {
            Some(out)
        } else {
            log::error!("Couldn't load tag {id} as it is missing following references: {}", missing.join(", "));
            None
        };
        done.insert(id.to_string(), r.clone());
        r
    }
    let mut done = HashMap::new();
    let mut out = FxHashMap::default();
    for id in raw.keys() {
        if let Some(list) = expand(id, &raw, fns, &mut Vec::new(), &mut done) {
            out.insert(id.clone(), list);
        }
    }
    out
}

fn norm(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// An NBT tag type's name (vanilla `TagType.getName`).
fn type_name(t: &Tag) -> &'static str {
    match t {
        Tag::Byte(_) => "BYTE",
        Tag::Short(_) => "SHORT",
        Tag::Int(_) => "INT",
        Tag::Long(_) => "LONG",
        Tag::Float(_) => "FLOAT",
        Tag::Double(_) => "DOUBLE",
        Tag::ByteArray(_) => "BYTE[]",
        Tag::String(_) => "STRING",
        Tag::List(..) => "LIST",
        Tag::Compound(_) => "COMPOUND",
        Tag::IntArray(_) => "INT[]",
        Tag::LongArray(_) => "LONG[]",
    }
}

impl Sim {
    // ---------- running ----------

    /// Vanilla `FunctionCommand.modifySenderForExecution`: quiet, at least level 2.
    /// A trace (`/debug function`) always accepts output, so it stays loud.
    /// (`shared` is the source itself: it goes on if nothing about it changes.)
    pub(super) fn function_source(src: &Source, shared: Option<&Arc<Source>>) -> Arc<Source> {
        if let Some(s) = shared.filter(|s| s.silent && s.level >= 2 && s.told.is_empty()) {
            return s.clone();
        }
        let Source { origin, level, entity, pos, rot, eyes, silent, dim, .. } = *src;
        Arc::new(Source { origin, level: level.max(2), entity, pos, rot, eyes, silent: silent || origin != Origin::Trace, told: Default::default(), dim })
    }

    /// The source tick, load and scheduled functions run as (vanilla `getGameLoopSender`).
    fn loop_source(&self) -> Source {
        let mut s = self.server_source(Origin::Quiet);
        s.level = self.cmd.admin.settings.function_permission_level;
        s.silent = true;
        s
    }

    /// A function's commands for these macro arguments (vanilla `instantiate`).
    pub(super) fn instantiate(&mut self, f: &Arc<Function>, args: Option<&Compound>) -> Result<Body, Text> {
        if let Some(b) = &f.plain {
            return Ok(b.clone());
        }
        let Some(args) = args else { return Err(Text::tr("commands.function.error.missing_arguments", vec![t(&f.id)])) };
        let mut values = Vec::with_capacity(f.params.len());
        for p in &f.params {
            let Some(v) = args.get(p) else { return Err(Text::tr("commands.function.error.missing_argument", vec![t(&f.id), t(p)])) };
            values.push(stringify(v));
        }
        if let Some(body) = self.cmd.fns.macros.find(&f.id, &values) {
            return Ok(body);
        }
        let own = self.cmd.fns.tree.clone();
        let tree = own.as_deref().unwrap_or_else(|| tree());
        let ctx = ParseCtx::new(self.cmd.admin.settings.function_permission_level);
        let mut out: Vec<Line> = Vec::with_capacity(f.entries.len());
        let last = self.cmd.fns.macros.last(&f.id);
        let mut pool = Pool::default();
        for e in &f.entries {
            match e {
                Entry::Cmd(l) => out.push(l.clone()),
                // One whose values are those of the last time is the same line again.
                Entry::Macro { vars, .. } if let Some((was, body)) = last && vars.iter().all(|&v| was[v] == values[v]) => out.push(body[out.len()].clone()),
                Entry::Macro { segs, vars } => {
                    let mut line = String::new();
                    for (i, &v) in vars.iter().enumerate() {
                        line.push_str(&segs[i]);
                        line.push_str(&values[v]);
                    }
                    if segs.len() > vars.len() {
                        line.push_str(&segs[segs.len() - 1]);
                    }
                    match dispatch::parse_parts(tree, &line, &ctx) {
                        Ok(parts) => {
                            let line = Arc::from(line);
                            let stages = pool.share(&line, parts);
                            out.push(Line::of(line, stages));
                        }
                        Err(err) => return Err(Text::tr("commands.function.error.parse", vec![t(&f.id), t(&line), t(err.message())])),
                    }
                }
            }
        }
        let made = f.params.iter().fold(1i32, |h, v| h.wrapping_mul(31).wrapping_add(super::hashorder::java_hash(v)));
        let body: Body = Arc::new(Commands::new(f.id.clone(), out, Some(made)));
        self.cmd.fns.macros.keep(&f.id, values, body.clone());
        Ok(body)
    }

    /// The functions a `function` argument names: (name, functions).
    pub(super) fn function_arg<'a>(&self, a: &Args<'a>, name: &str) -> CResult<(&'a str, SmallVec<[Arc<Function>; 1]>)> {
        match a.get(name) {
            Some(Arg::TagId(tag)) => {
                let list = self.cmd.fns.tags.get(tag).ok_or_else(|| CmdError::tr("arguments.function.tag.unknown", vec![t(tag)]))?;
                Ok((tag, list.iter().filter_map(|id| self.cmd.fns.fns.get(&**id).cloned()).collect()))
            }
            Some(Arg::Id(id)) => {
                let f = self.cmd.fns.fns.get(&**id).ok_or_else(|| CmdError::tr("arguments.function.unknown", vec![t(id)]))?;
                Ok((id, smallvec![f.clone()]))
            }
            _ => Err(CmdError::key("arguments.function.unknown")),
        }
    }

    /// `/function`'s macro arguments: a compound, or `with <block|entity|storage> ... [path]`.
    fn function_args(&mut self, a: &Args, src: &Source) -> CResult<Option<Compound>> {
        if let Some(Arg::Compound(c)) = a.get("arguments") {
            return Ok(Some(c.clone()));
        }
        let p = a.path();
        let Some(i) = p.iter().position(|x| *x == "with") else { return Ok(None) };
        let kind = p.get(i + 1).copied().unwrap_or("storage");
        let target = self.data_target(a, kind, "source", src)?;
        let Some(Arg::Path(path)) = a.get("path") else { return Ok(Some(self.data_get_root(&target)?)) };
        self.with_data(&target, Some(path), |root| single_compound(path, root)).map(Some)
    }

    pub(super) fn cmd_function(&mut self, frame: &Arc<chain::Frame>, a: &Args, src: &Source, shared: Option<&Arc<Source>>, alone: bool, returning: bool) -> CResult<()> {
        let (name, list) = self.function_arg(a, "name")?;
        if list.is_empty() {
            return Err(CmdError::tr("commands.function.scheduled.no_functions", vec![t(&name)]));
        }
        let args = self.function_args(a, src)?;
        if list.len() == 1 {
            ok!(self, src, Text::tr("commands.function.scheduled.single", vec![t(&list[0].id)]), true);
        } else {
            let names = Text::list(list.iter().map(|f| t(&f.id)).collect());
            ok!(self, src, Text::tr("commands.function.scheduled.multiple", vec![names]), true);
        }
        self.chain_functions(frame, &list, args.as_ref(), src, shared, alone, returning)
    }

    // ---------- ticking ----------

    /// Vanilla `ServerFunctionManager.tick`: `#minecraft:load` once after loading or a
    /// reload, then `#minecraft:tick`.
    pub(in crate::game::sim) fn tick_functions(&mut self) {
        if self.helps() {
            // (Once for the whole world, and that is done by the lead.)
            self.cmd.fns.post_reload = false;
            return;
        }
        if std::mem::take(&mut self.cmd.fns.post_reload) {
            self.run_tag("minecraft:load");
        }
        self.run_tag("minecraft:tick");
    }

    fn run_tag(&mut self, tag: &str) {
        let Some(list) = self.cmd.fns.tags.get(tag).cloned() else { return };
        for id in list {
            self.run_function_id(&id);
        }
    }

    /// Run a function as the game loop does, in a chain of its own.
    fn run_function_id(&mut self, id: &str) {
        let src = self.loop_source();
        self.run_function_as(id, &src);
    }

    /// Run a function with the given source (`ServerFunctionManager.execute`): at once, or
    /// after the command that brought it about.
    pub(in crate::game::sim) fn run_function_as(&mut self, id: &str, src: &Source) {
        let Some(f) = self.cmd.fns.fns.get(id).cloned() else { return };
        let Ok(body) = self.instantiate(&f, None) else { return };
        self.with_whole_level(|s| s.chain_function(body, src));
    }

    /// `RunFunction` of an enchantment: by an entity, where the effect takes place.
    pub(in crate::game::sim) fn fx_function(&mut self, id: &str, by: i32, pos: [f64; 3]) {
        if !self.cmd.fns.fns.contains_key(id) {
            log::error!("Enchantment run_function effect failed for non-existent function {id}");
            return;
        }
        let Some(e) = self.ent(by) else { return };
        let dim = self.dim();
        let src = Source { entity: Some(by), level: 2, silent: true, pos, rot: e.rot, dim, ..self.server_source(Origin::Quiet) };
        self.run_function_as(id, &src);
        self.enter(dim);
    }

    /// Vanilla `TimerQueue.tick`: run every scheduled call that is due.
    pub(in crate::game::sim) fn tick_schedule(&mut self) {
        let now = self.game_time() as i64;
        loop {
            let due = self.cmd.fns.events.iter().enumerate().filter(|(_, e)| e.trigger <= now).min_by_key(|(_, e)| (e.trigger, e.seq)).map(|(i, _)| i);
            let Some(i) = due else { break };
            let e = self.cmd.fns.events.remove(i);
            self.cmd.fns.events_dirty = true;
            if e.tag {
                let list = self.cmd.fns.tags.get(&e.name).cloned().unwrap_or_default();
                for id in list {
                    self.run_function_id(&id);
                }
            } else {
                self.run_function_id(&e.name);
            }
        }
    }

    // ---------- /schedule, /reload, /datapack ----------

    pub(super) fn cmd_schedule(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        if a.path().get(1) == Some(&"clear") {
            let id = a.str("function").unwrap_or("").to_string();
            let before = self.cmd.fns.events.len();
            self.cmd.fns.events.retain(|e| e.id != id);
            let n = before - self.cmd.fns.events.len();
            if n == 0 {
                return Err(CmdError::tr("commands.schedule.cleared.failure", vec![t(&id)]));
            }
            self.cmd.fns.events_dirty = true;
            ok!(self, src, Text::tr("commands.schedule.cleared.success", vec![t(n), t(&id)]), true);
            return Ok(n as i32);
        }
        let time = a.int("time").unwrap_or(0);
        if time == 0 {
            return Err(CmdError::key("commands.schedule.same_tick"));
        }
        let (name, tag) = match a.get("function") {
            Some(Arg::TagId(tag)) => {
                if !self.cmd.fns.tags.contains_key(tag) {
                    return Err(CmdError::tr("arguments.function.tag.unknown", vec![t(tag)]));
                }
                (tag.clone(), true)
            }
            Some(Arg::Id(id)) => {
                let f = self.cmd.fns.fns.get(&**id).ok_or_else(|| CmdError::tr("arguments.function.unknown", vec![t(id)]))?;
                if f.is_macro() {
                    return Err(CmdError::key("commands.schedule.macro"));
                }
                (id.to_string(), false)
            }
            _ => return Err(CmdError::key("arguments.function.unknown")),
        };
        let trigger = self.game_time() as i64 + time as i64;
        let key = if tag { format!("#{name}") } else { name.clone() };
        // No mode, or `replace`, drops earlier calls with the same id.
        if !a.has("append") {
            self.cmd.fns.events.retain(|e| e.id != key);
        }
        self.cmd.fns.schedule(trigger, key, tag, name.clone());
        self.cmd.fns.events_dirty = true;
        let msg = if tag { "commands.schedule.created.tag" } else { "commands.schedule.created.function" };
        ok!(self, src, Text::tr(msg, vec![t(&name), t(time), t(trigger)]), true);
        Ok(trigger.rem_euclid(i32::MAX as i64) as i32)
    }

    /// Vanilla `PlayerList.reloadResources`: everyone gets the new tags, the item property
    /// sets and stonecutter list, and their recipe book again (`sendInitialRecipeBook`).
    /// Recipe books keep recipes by number: data pack recipes may have new numbers now.
    pub(in crate::game::sim) fn packs_reloaded(&mut self, before: &'static crate::game::recipe::Recipes) {
        self.each_level(|s| {
            s.world.forget_all_walks();
            s.forget_scene();
        });
        self.plugins.tags_changed();
        self.broadcast_all(crate::game::Event::Tags(crate::data::java_tags_or_vanilla()));
        let after = crate::game::recipe::recipes();
        let renumber = !std::ptr::eq(before, after);
        let map = |set: &std::collections::HashSet<u16>| -> std::collections::HashSet<u16> {
            set.iter().filter_map(|&i| before.list.get(i as usize).and_then(|r| after.by_key.get(&r.key)).copied()).collect()
        };
        for p in self.players.all_mut() {
            if renumber {
                p.book.known = map(&p.book.known);
                p.book.highlight = map(&p.book.highlight);
            }
            p.send(crate::game::Event::UpdateRecipes);
            let recipes = p.book.known.iter().map(|&r| (r, p.book.highlight.contains(&r))).collect();
            p.send(crate::game::Event::RecipeBook { settings: p.book.settings, recipes });
        }
        self.dialogs_offered();
        self.resend_command_lists();
    }

    pub(super) fn cmd_reload(&mut self, _a: &Args, src: &Source) -> CResult<i32> {
        ok!(self, src, Text::key("commands.reload.success"), true);
        let before = crate::game::recipe::recipes();
        // (Data packs lie in the plugins folder as well.)
        let (packs, changed) = plugin_packs::look_again().map_or((None, Vec::new()), |(packs, changed)| (Some(plugin_packs::put(packs)), changed));
        // Those that did not count may do so now. If another one is broken, everything stays as it was, as with the
        // world's own.
        let chance: Vec<String> = changed.iter().filter(|id| self.cmd.fns.left_out.contains(id)).cloned().collect();
        if self.cmd.fns.reload_new(None, &chance) {
            self.packs_reloaded(before);
            self.plugin_packs_told(&changed);
        } else {
            if !changed.is_empty() {
                plugin_packs::tell_waits("what names something of that cannot be read before");
            }
            packs.map(plugin_packs::put);
            // (The new ones are known now all the same.)
            self.cmd.fns.look_for_packs(false);
            self.fail(src, Text::key("commands.reload.failure"));
        }
        Ok(0)
    }

    pub(super) fn cmd_datapack(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        match p.get(1).copied() {
            Some("list") => {
                // `PackRepository.reload`: the list finds new packs (enable and disable only
                // know the packs found by the last list or reload).
                self.cmd.fns.look_for_packs(true);
                let fresh = &self.cmd.fns.packs;
                let enabled: Vec<&Pack> = self.cmd.fns.selected.iter().filter_map(|id| fresh.iter().find(|p| &p.id == id)).collect();
                // Packs that need experiments this world lacks are not listed.
                let world = self.cmd.fns.features;
                let mut available: Vec<&Pack> = fresh.iter().filter(|p| !self.cmd.fns.selected.contains(&p.id) && p.features.within(world)).collect();
                available.sort_by(|a, b| a.id.cmp(&b.id));
                let on = (enabled.len(), Text::list(enabled.iter().map(|p| p.chat_link(true)).collect()));
                let off = (available.len(), Text::list(available.iter().map(|p| p.chat_link(false)).collect()));
                let mut n = 0;
                if p.get(2) != Some(&"available") {
                    if on.0 == 0 {
                        ok!(self, src, Text::key("commands.datapack.list.enabled.none"), false);
                    } else {
                        ok!(self, src, Text::tr("commands.datapack.list.enabled.success", vec![t(on.0), on.1]), false);
                    }
                    n += on.0;
                }
                if p.get(2) != Some(&"enabled") {
                    if off.0 == 0 {
                        ok!(self, src, Text::key("commands.datapack.list.available.none"), false);
                    } else {
                        ok!(self, src, Text::tr("commands.datapack.list.available.success", vec![t(off.0), off.1]), false);
                    }
                    n += off.0;
                }
                Ok(n as i32)
            }
            Some(op @ ("enable" | "disable")) => {
                let id = a.str("name").unwrap_or("").to_string();
                let Some(pack) = self.cmd.fns.packs.iter().find(|p| p.id == id) else { return Err(CmdError::tr("commands.datapack.unknown", vec![t(&id)])) };
                let link = pack.chat_link(true);
                let (wants, feature_pack, of_plugin) = (pack.features, pack.feature_pack, pack.of_plugin());
                let mut sel = self.cmd.fns.selected.clone();
                let on = sel.contains(&id);
                // Vanilla `DataPackCommand.getPack`: the state first, then the experiments.
                if on == (op == "enable") {
                    let key = if on { "commands.datapack.enable.failed" } else { "commands.datapack.disable.failed" };
                    return Err(CmdError::tr(key, vec![t(&id)]));
                }
                let world = self.cmd.fns.features;
                if op == "enable" && self.cmd.fns.left_out.contains(&id) {
                    return Err(CmdError::new(Text::plain(format!("The pack '{id}' has files that cannot be read (/plugins says more): /reload lets it count again when it has in order"))));
                }
                if op == "disable" && of_plugin {
                    let plugin = &id[plugin_packs::PREFIX.len()..];
                    return Err(CmdError::new(Text::plain(format!("The pack '{id}' belongs to a plugin: /plugins off {plugin} takes both away"))));
                }
                if op == "disable" && feature_pack && wants != Features::VANILLA {
                    return Err(CmdError::tr("commands.datapack.disable.failed.feature", vec![t(&id)]));
                }
                if !wants.within(world) {
                    return Err(CmdError::tr("commands.datapack.enable.failed.no_flags", vec![t(&id), t(world.missing(wants))]));
                }
                if op == "enable" {
                    match p.get(3).copied() {
                        Some("first") => sel.insert(0, id.clone()),
                        Some(pos @ ("before" | "after")) => {
                            let other = a.str("existing").unwrap_or("");
                            let Some(i) = sel.iter().position(|s| s == other) else {
                                return Err(CmdError::tr("commands.datapack.unknown", vec![t(other)]));
                            };
                            sel.insert(if pos == "before" { i } else { i + 1 }, id.clone());
                        }
                        _ => sel.push(id.clone()),
                    }
                    ok!(self, src, Text::tr("commands.datapack.modify.enable", vec![link]), true);
                } else {
                    sel.retain(|s| *s != id);
                    // Vanilla shows the pack as enabled (green) in this message too.
                    ok!(self, src, Text::tr("commands.datapack.modify.disable", vec![link]), true);
                }
                let n = sel.len() as i32;
                // `ReloadCommand.reloadPacks`: no "Reloading!" line, unlike /reload.
                let before = crate::game::recipe::recipes();
                if self.cmd.fns.reload(Some(sel)) {
                    self.packs_reloaded(before);
                } else {
                    self.fail(src, Text::key("commands.reload.failure"));
                }
                Ok(n)
            }
            Some("create") => {
                let description = self.resolve_text(a.text("description").unwrap_or(&Text::empty()), src, src.entity, 0)?;
                let id = a.str("id").unwrap_or("").to_string();
                if id.is_empty() || id == "." || id == ".." || id.chars().any(|c| "/\\:*?\"<>|".contains(c) || c.is_control()) {
                    return Err(CmdError::tr("commands.datapack.create.invalid_name", vec![t(&id)]));
                }
                let stem = id.split('.').next().unwrap_or("").to_ascii_uppercase();
                let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
                    || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
                if reserved || id.ends_with('.') || id.ends_with(' ') {
                    return Err(CmdError::tr("commands.datapack.create.invalid_full_name", vec![t(&id)]));
                }
                let dir = self.cmd.fns.dir.join("datapacks").join(&id);
                if dir.exists() {
                    return Err(CmdError::tr("commands.datapack.create.already_exists", vec![t(&id)]));
                }
                let meta = serde_json::json!({ "pack": { "description": packs::tag_to_json(&description.0), "max_format": packmeta::DATA_FORMAT.0, "min_format": packmeta::DATA_FORMAT.0 } });
                let made = std::fs::create_dir_all(dir.join("data")).and_then(|_| std::fs::write(dir.join("pack.mcmeta"), serde_json::to_string_pretty(&meta).unwrap_or_default()));
                if let Err(e) = made {
                    log::warn!("Failed to create pack at {}: {e}", dir.display());
                    return Err(CmdError::tr("commands.datapack.create.io_failure", vec![t(&id)]));
                }
                ok!(self, src, Text::tr("commands.datapack.create.success", vec![t(&id)]), true);
                Ok(1)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }
}

/// The one compound a path finds (vanilla `DataCommands.getSingleTag` for function
/// arguments).
fn single_compound(path: &NbtPath, root: &Tag) -> CResult<Compound> {
    let found = super::data::path_get_checked(path, root)?;
    if found.len() > 1 {
        return Err(CmdError::key("commands.data.get.multiple"));
    }
    match found.into_iter().next().map(std::borrow::Cow::into_owned) {
        Some(Tag::Compound(c)) => Ok(c),
        Some(other) => Err(CmdError::tr("commands.function.error.argument_not_compound", vec![t(type_name(&other))])),
        None => Err(CmdError::key("commands.data.get.multiple")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_like_vanilla() {
        let (s, v) = template("say $(a) and $(b)!").unwrap();
        assert_eq!(s, vec!["say ", " and ", "!"]);
        assert_eq!(v, vec!["a", "b"]);
        assert!(template("say hi").is_err());
        assert!(template("say $(a").is_err());
        assert!(template("say $(a-b)").is_err());
    }

    #[test]
    fn macro_values_like_vanilla() {
        assert_eq!(stringify(&Tag::Double(2.0)), "2");
        assert_eq!(stringify(&Tag::Double(1.5)), "1.5");
        assert_eq!(stringify(&Tag::Double(0.5)), ".5");
        assert_eq!(stringify(&Tag::Double(-0.25)), "-.25");
        assert_eq!(stringify(&Tag::Double(-1e-20)), "-0");
        assert_eq!(stringify(&Tag::Double(-0.0)), "0");
        assert_eq!(stringify(&Tag::Double(1.0e20)), "100000000000000000000");
        assert_eq!(stringify(&Tag::Float(0.1)), ".100000001490116");
        assert_eq!(stringify(&Tag::Byte(3)), "3");
        assert_eq!(stringify(&Tag::Int(7)), "7");
        assert_eq!(stringify(&Tag::Long(9)), "9");
        assert_eq!(stringify(&Tag::String("a b".into())), "a b");
    }

    #[test]
    fn parses_functions() {
        let tree = tree();
        let ctx = ParseCtx::new(2);
        let f = parse_function("t:a", "# comment\n\nsay hi\nscoreboard players \\\n  set x y 1\n$say $(v)\n", tree, &ctx, &SharedPool::default()).unwrap();
        assert!(f.is_macro());
        assert_eq!(f.params, vec!["v"]);
        assert_eq!(f.entries.len(), 3);
        assert!(parse_function("t:b", "/say hi", tree, &ctx, &SharedPool::default()).err().unwrap().contains("preceding forwards slash"));
        assert!(parse_function("t:c", "notacommand", tree, &ctx, &SharedPool::default()).err().unwrap().contains("line 1"));
        assert!(parse_function("t:d", "say hi", tree, &ctx, &SharedPool::default()).unwrap().plain.is_some());
        // Lines may end as they did on old Macs.
        assert_eq!(parse_function("t:e", "say hi\rsay \\\r\n\t ho\r\nseed\r", tree, &ctx, &SharedPool::default()).unwrap().plain.unwrap().len(), 3);
        // Each line knows its text, wherever that lies.
        let long = format!("data merge storage t:h {{a:\"{}\"}}", "o".repeat(700));
        let f = parse_function("t:h", &format!("say h\u{e9}\n{long}\nsay \\\n  end"), tree, &ctx, &SharedPool::default()).unwrap().plain.unwrap();
        assert_eq!(f.iter().map(|l| l.text.read()).collect::<Vec<_>>(), ["say h\u{e9}", &long, "say end"]);
        assert_eq!(lines("a\n\rb\r\n\r"), ["a", "", "b", ""]);
        // What Java does not trim is part of the command.
        assert!(parse_function("t:f", "seed\u{a0}", tree, &ctx, &SharedPool::default()).is_err());
        assert!(parse_function("t:g", "\u{feff}seed", tree, &ctx, &SharedPool::default()).is_err());
    }

    /// A world with these functions and the objective `s`.
    fn with_functions(name: &str, list: &[(&str, &str)]) -> crate::game::sim::redstone_tests::TestSim {
        let mut s = crate::game::sim::redstone_tests::sim(name);
        for (id, text) in list {
            let f = parse_function(id, text, tree(), &ParseCtx::new(2), &SharedPool::default()).unwrap();
            s.cmd.fns.fns.insert((*id).into(), Arc::new(f));
        }
        s.console_command("scoreboard objectives add s dummy", false);
        s
    }

    fn score(s: &mut Sim, who: &str) -> Option<i32> {
        s.console_command(&format!("scoreboard players get {who} s"), false).concat().split(" has ").nth(1)?.split(' ').next()?.parse().ok()
    }

    /// `/loot replace block` with more slots than there are after the first: vanilla looks at no
    /// end, so it breaks off there with what it had put already, and nothing after it runs.
    #[test]
    fn loot_past_a_containers_last_slot_breaks_off() {
        let mut s = with_functions("loot-past-the-end", &[
            ("t:put", "loot replace block 0 -60 0 container.26 3 loot minecraft:blocks/dirt\nscoreboard players add #ran s 1\n"),
        ]);
        let cmd = |s: &mut Sim, c: &str| s.console_command(c, false).concat();
        cmd(&mut s, "setblock 0 -60 0 chest");
        let said = cmd(&mut s, "function t:put");
        assert_eq!((score(&mut s, "#ran"), said.as_str()), (None, "Running function t:putAn unexpected error occurred while trying to execute that command"));
        assert!(cmd(&mut s, "data get block 0 -60 0 Items").contains("Slot: 26b"));
        let unexpected = "An unexpected error occurred while trying to execute that command";
        for (block, slot, with, says) in [
            ("furnace", 2, "minecraft:blocks/dirt", unexpected),
            ("brewing_stand", 4, "minecraft:blocks/dirt", "Dropped 0 items"),
            ("chiseled_bookshelf", 5, "minecraft:blocks/dirt", "Dropped 0 items"),
            ("jukebox", 0, "minecraft:blocks/dirt", "Dropped 0 items"),
            // (It says it took all three, and has the first.)
            ("decorated_pot", 0, "minecraft:blocks/dirt", "Dropped 3 items"),
            ("shulker_box", 26, "minecraft:blocks/dirt", unexpected),
        ] {
            cmd(&mut s, "setblock 0 -60 0 air");
            cmd(&mut s, &format!("setblock 0 -60 0 {block}"));
            assert_eq!(cmd(&mut s, &format!("loot replace block 0 -60 0 container.{slot} 3 loot {with}")), says, "{block}");
        }
    }

    /// A selector's box that takes in the chunk section 2,097,151 from the middle (blocks 33554416 to
    /// 33554431) is where vanilla's search breaks off, and the function with it.
    #[test]
    fn a_search_too_wide_breaks_off() {
        let mut s = with_functions("search-too-wide", &[
            ("t:wide", "execute if entity @e[distance=..40000000] run say hi\nscoreboard players add #ran s 1\n"),
        ]);
        let cmd = |s: &mut Sim, c: &str| s.console_command(c, false).concat();
        let unexpected = "An unexpected error occurred while trying to execute that command";
        cmd(&mut s, "summon marker 0 0 0");
        for (of, wide) in [
            ("distance=..33554412", false), ("distance=..33554413", true), ("distance=..60000000", true), ("distance=..999999999999", true), ("distance=33554500..", false),
            ("x=0,dx=-33554400", false), ("x=0,dx=-33554450", true), ("x=0,dx=33554450", true), ("x=33554434,dx=0", false), ("x=33554424,dx=0", true), ("x=2147483648,dx=0", false),
            ("dy=99999999999", false), ("dz=99999999999", false),
        ] {
            let said = cmd(&mut s, &format!("execute positioned 0 0 0 if entity @e[{of}]"));
            assert_eq!(said == unexpected, wide, "{of}: {said}");
            assert_ne!(cmd(&mut s, &format!("execute positioned 0 0 0 if entity @a[{of}]")), unexpected, "{of}: players are looked at one by one");
        }
        assert_eq!(cmd(&mut s, "execute positioned 0 0 0 run function t:wide"), format!("Running function t:wide{unexpected}"));
        assert_eq!(score(&mut s, "#ran"), None);
        assert_eq!(cmd(&mut s, "scoreboard players add #ran s 1"), "Added 1 to [s] for #ran (now 1)");
    }

    /// What vanilla puts into the chest from the same random sequence: a tag stands for its
    /// items in the order it lists them, and the items inside another item are made one after
    /// the other, each with its own chance before the next one's.
    #[test]
    fn loot_draws_in_vanillas_order() {
        let mut s = with_functions("loot-order", &[]);
        let mut roll = |salt: i32, table: &str| {
            for c in [&*format!("random reset t:u {salt} false false"), "setblock 0 -60 0 air", "setblock 0 -60 0 chest"] {
                s.console_command(c, false);
            }
            s.console_command(&format!("loot insert 0 -60 0 loot {{{table},random_sequence:\"t:u\"}}"), false);
            s.console_command("data get block 0 -60 0 Items", false).concat()
        };
        let planks = roll(3, r##"pools:[{rolls:1,entries:[{type:tag,items:"#planks"}]},{rolls:6,entries:[{type:tag,items:"#planks",expand:true}]}]"##);
        let planks: Vec<&str> = planks.split("minecraft:").skip(1).map(|p| p.split('_').next().unwrap()).collect();
        assert_eq!(planks, ["oak", "spruce", "birch", "jungle", "acacia", "dark", "pale", "crimson", "warped", "mangrove", "bamboo", "cherry", "poplar"]);
        for (salt, eggs, apple) in [(0, 16, false), (1, 7, true), (2, 8, false), (3, 15, true), (4, 8, true), (5, 10, true)] {
            let inside = roll(salt, "pools:[{rolls:1,entries:[{type:item,name:stick}],modifier:{type:set_contents,component:container,entries:[{type:sequence,children:[\
                {type:item,name:egg,modifier:{type:set_count,count:{type:uniform,min:1,max:16}}},{type:item,name:apple,condition:{type:random_chance,chance:0.5}}]}]}}]");
            assert!(inside.contains(&format!("count: {eggs}, id: \"minecraft:egg\"")), "{salt}: {inside}");
            assert_eq!(inside.contains("minecraft:apple"), apple, "{salt}: {inside}");
        }
    }

    /// A result stored in scores that only the game writes ends everything (vanilla throws).
    #[test]
    fn storing_in_a_read_only_objective_ends_it_all() {
        let mut s = with_functions("store-read-only", &[
            ("t:in", "execute store result score #x h run scoreboard players add #ran s 1\nscoreboard players add #ran s 1\n"),
            ("t:out", "function t:in\nscoreboard players add #ran s 1\n"),
        ]);
        s.console_command("scoreboard objectives add h health", false);
        let said = s.console_command("function t:out", false).concat();
        assert_eq!((score(&mut s, "#ran"), said.as_str()), (Some(1), "Running function t:outAn unexpected error occurred while trying to execute that command"));
        assert!(s.console_command("scoreboard players get #x h", false).concat().contains("has 0 "));
        s.console_command("scoreboard players add #ran s 1", false);
        assert_eq!(score(&mut s, "#ran"), Some(2));
        // Nor is the next one told of the result.
        s.console_command("execute store result score #y h store result score #late s run seed", false);
        assert!(s.console_command("scoreboard players get #y h", false).concat().contains("has 0 "));
        assert_eq!(score(&mut s, "#late"), None);
    }

    /// `execute store` keeps what its path made on the way also where the value found no place;
    /// `/data modify` does not (both as vanilla).
    #[test]
    fn a_store_keeps_the_way_to_nowhere() {
        let mut s = with_functions("store-nowhere", &[]);
        let mut said = |c: &str| s.console_command(c, false).concat();
        said("summon marker 0 1 0 {Tags:[m],data:{k:1}}");
        for (to, name) in [("storage t:new", "Storage t:new"), ("entity @e[tag=m,limit=1]", "Marker")] {
            let at = if name == "Marker" { "data." } else { "" };
            said(&format!("data modify {to} {at}x.y[2] set value 1"));
            assert!(!said(&format!("data get {to}")).contains("x: "), "{name}");
            said(&format!("execute store result {to} {at}a.b[2] int 1 run seed"));
            assert!(said(&format!("data get {to}")).contains("a: {b: []}"), "{name}");
        }
    }

    /// `return run` ends the function before its command runs: also when that fails. A
    /// function that returned nothing leaves nothing to `execute store`, one whose command
    /// failed 0; if there was no such command (a macro without its arguments), nothing again.
    #[test]
    fn return_run_ends_the_function_first() {
        let mut s = with_functions("return-run", &[
            ("t:fails", "return run scoreboard players get #nobody s\nscoreboard players add #after s 1\n"),
            ("t:wants", "$say $(a)\n"),
            ("t:asks", "return run function t:wants\nscoreboard players add #after s 1\n"),
            ("t:none", "return run execute if score #nobody s matches 1 run return 5\nscoreboard players add #after s 1\n"),
            ("t:silent", "scoreboard players add #ran s 1\n"),
            ("t:first", "execute as @e[tag=many] run return run scoreboard players add #ran s 1\nscoreboard players add #after s 1\n"),
        ]);
        for (f, left) in [("fails", 0), ("asks", 5), ("none", 0), ("silent", 5)] {
            s.console_command("scoreboard players set #r s 5", false);
            s.console_command(&format!("execute store result score #r s run function t:{f}"), false);
            assert_eq!((score(&mut s, "#r"), score(&mut s, "#after")), (Some(left), None), "{f}");
        }
        // Of several only the first one's command runs.
        for x in 0..3 {
            s.console_command(&format!("summon marker {x} 1 0 {{Tags:[many]}}"), false);
        }
        s.console_command("scoreboard players set #ran s 10", false);
        s.console_command("execute store result score #r s run function t:first", false);
        assert_eq!((score(&mut s, "#r"), score(&mut s, "#ran"), score(&mut s, "#after")), (Some(11), Some(11), None));
    }

    /// Lines that begin the same way work that out once (`share`). Random functions do all that
    /// they do where each line stands for itself, and end at the same command of the chain.
    #[test]
    fn shared_beginnings_change_nothing() {
        const PARTS: &[&str] = &[
            "as @e[tag=many,sort=nearest]", "as @e[tag=odd,sort=nearest]", "at @s", "if score #a s matches 1..2", "if score #a s matches 3", "unless score @s s matches 1..",
            "if score #a s < #b s", "if data storage t:t x", "if data storage t:t {x:1}", "unless entity @e[tag=odd]", "if entity @s[scores={s=1..}]", "positioned ~1 ~ ~",
            "if block ~ -61 ~ stone", "in the_nether", "store result score #b s", "store success storage t:t x int 1", "if function t:one", "if predicate {type:random_chance,chance:1}",
            "as @s[tag=many]", "if entity @s[nbt={Tags:[odd]}]", "rotated 10 20", "align xz", "as @e[tag=many,sort=nearest,limit=1]", "if score #none s matches 1",
        ];
        const ENDS: &[&str] = &[
            "scoreboard players add #a s 1", "scoreboard players remove #a s 2", "scoreboard players add @s s 1", "scoreboard players set #a s 1", "tag @s add odd", "tag @s remove odd",
            "data modify storage t:t x set value 1", "data remove storage t:t x", "setblock ~ -61 ~ stone", "setblock ~ -61 ~ dirt", "tp @s ~1 ~ ~", "function t:inner", "return 3",
            "return run scoreboard players get #a s", "return fail", "particle flame ~ ~ ~", "scoreboard players get #a s", "function t:last", "tag @s add many", "kill @s",
        ];
        let mut r = fastrand::Rng::with_seed(std::env::var("SHARE").ok().and_then(|s| s.parse().ok()).unwrap_or(7));
        let mut made = |lines: usize| {
            let (mut text, mut parts) = (String::new(), Vec::<&str>::new());
            for i in 0..lines {
                if r.u8(..8) == 0 {
                    text.push_str("scoreboard players add #a s 1\n");
                }
                // Most of what the line before began with, and something of its own.
                parts.truncate(if r.u8(..4) == 0 { r.usize(..=parts.len()) } else { parts.len().saturating_sub(r.usize(..3)) });
                for _ in 0..r.usize(..3) {
                    parts.push(PARTS[r.usize(..PARTS.len())]);
                }
                let end = if r.u8(..3) == 0 { ENDS[r.usize(..ENDS.len())].to_string() } else { format!("data modify storage t:t l append value {i}") };
                // (`store` wants a command, a condition may be the end.)
                match parts.last() {
                    None => text.push_str(if end.starts_with("return") { "function t:one" } else { &end }),
                    Some(p) if (p.starts_with("if") || p.starts_with("unless")) && !p.contains("function") && r.u8(..9) == 0 => text.push_str(&format!("execute {}", parts.join(" "))),
                    Some(_) => text.push_str(&format!("execute {} run {end}", parts.join(" "))),
                }
                text.push('\n');
            }
            text
        };
        let (mut shared, mut passed) = (0, 0);
        for round in 0..150 {
            let texts = [("t:outer", made(24)), ("t:inner", made(10)), ("t:last", made(6)), ("t:one", "return 1\n".to_string())];
            let list: Vec<(&str, &str)> = texts.iter().map(|(a, b)| (*a, b.as_str())).collect();
            let limit = [5000, 300, 60, 17][round % 4];
            let mut ran = |alone: bool| {
                let mut s = with_functions(&format!("shared-{round}-{alone}"), &list);
                for f in s.cmd.fns.fns.values_mut() {
                    let body = Arc::get_mut(f).and_then(|f| Arc::get_mut(f.plain.as_mut()?)).expect("nobody runs it");
                    shared += body.shares.iter().filter(|s| s.same > 0).count();
                    if alone {
                        body.shares = Box::default();
                        // (Nor does any of them take the quick way.)
                        body.lines.iter_mut().for_each(|l| (l.gates, l.run) = (Default::default(), super::super::runner(l.stages.last().unwrap().command())));
                    }
                }
                for c in ["scoreboard players set #a s 1", "scoreboard players set #b s 3", "data modify storage t:t l set value []"] {
                    s.console_command(c, false);
                }
                for x in 0..3 {
                    s.console_command(&format!("summon marker {x} 1 0 {{Tags:[many],UUID:[I;1,2,3,{x}]}}"), false);
                }
                s.console_command(&format!("gamerule max_command_sequence_length {limit}"), false);
                s.console_command("gamerule max_command_forks 40", false);
                let mut said = s.console_command("execute positioned 0 1 0 run function t:outer", false).concat();
                let left = s.cmd.chain.left();
                s.console_command("gamerule max_command_sequence_length 65536", false);
                for c in ["data get storage t:t", "scoreboard players get #a s", "scoreboard players get #b s", "execute as @e[type=marker,sort=nearest] run data get entity @s", "scoreboard players list"] {
                    said.push_str(&s.console_command(c, false).concat());
                    said.push('\n');
                }
                passed += said.matches("Tags").count();
                (left, said)
            };
            let (a, b) = (ran(false), ran(true));
            assert_eq!(a, b, "round {round}, limit {limit}:\n{}", list.iter().map(|(n, t)| format!("--- {n}\n{t}")).collect::<String>());
        }
        assert!(shared > 5000 && passed > 300, "{shared} {passed}");
    }

    /// Sums with scores come to the same quickly and the long way, mistakes included.
    #[test]
    fn sums_come_to_the_same_both_ways() {
        let mut dice = fastrand::Rng::with_seed(5);
        let edges = [0, 1, -1, 7, -7, i32::MAX, i32::MIN, 100];
        let ops = ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"];
        let mut line = || {
            let mut one = || ["#a", "#b", "$c", "p1000", "P1000", "none", "@s"][dice.usize(..7)];
            let (a, b) = (one(), one());
            let n = edges[dice.usize(..edges.len())];
            let (x, y) = (["x", "y", "s", "health", "gone"][dice.usize(..5)], ["x", "y"][dice.usize(..2)]);
            match dice.u8(..7) {
                0 => format!("scoreboard players set {a} {x} {n}"),
                1 => format!("scoreboard players add {a} {x} {}", n.max(0)),
                2 => format!("scoreboard players remove {a} {x} {}", n.max(0)),
                3 => format!("execute store result score #r y store success score #r x run scoreboard players get {a} {x}"),
                4 => format!("execute if score {a} {x} matches {}..{} unless score {b} {y} >= {a} {y} run scoreboard players add #hits y 1", n.min(5), n.max(5)),
                5 => format!("execute unless score {a} {x} = {b} {y} run function t:one"),
                _ => format!("scoreboard players operation {a} {x} {} {b} {y}", ops[dice.usize(..ops.len())]),
            }
        };
        let text: String = (0..1500).map(|_| line() + "\n").collect();
        let scores = |quick: bool| {
            let mut s = with_functions(&format!("sums-{quick}"), &[("t:sums", &text), ("t:one", "scoreboard players add #called s 1\n")]);
            for l in s.cmd.fns.fns.values_mut().flat_map(|f| Arc::get_mut(f).and_then(|f| Arc::get_mut(f.plain.as_mut()?)).unwrap().lines.iter_mut()).filter(|_| !quick) {
                (l.gates, l.run) = (Default::default(), super::super::runner(l.stages.last().unwrap().command()));
            }
            let (tester, mut events) = crate::game::sim::environment_tests::join(&mut s, [3.5, -60.0, 3.5]);
            let name = s.players[&tester].snap.name.to_string();
            for c in ["objectives add x dummy", "objectives add y dummy", "objectives add health health", "objectives setdisplay sidebar x", "objectives setdisplay list y"] {
                s.console_command(&format!("scoreboard {c}"), false);
            }
            s.console_command(&format!("execute as {name} run function t:sums"), false);
            s.console_command("execute positioned 0 1 0 summon marker run function t:sums", false);
            assert!(s.players.get(&tester).is_some());
            let b = &s.cmd.scores;
            let mut all: Vec<String> = b.objectives.iter().flat_map(|o| o.scores.iter().map(move |(h, v)| (o, h, v.value))).filter(|(_, h, _)| matches!(h, Holder::Name(_))).map(|(o, h, v)| format!("{} {h} {v}", o.name)).collect();
            all.sort();
            let mut told = 0;
            while let Ok(ev) = events.try_recv() {
                told += matches!(&*ev, crate::game::Event::Cmd(ev) if matches!(&**ev, crate::game::command_out::CmdEvent::Score { .. })) as i32;
            }
            (all, s.cmd.chain.left(), told)
        };
        let (quick, long) = (scores(true), scores(false));
        assert_eq!(quick, long);
        assert!(quick.0.len() > 15 && quick.2 > 300, "{quick:?}");
    }

    /// What a function calls is done before its next line, for each of several entities and
    /// however deep it goes; `if function` asks for all of them before anything is run.
    #[test]
    fn functions_run_in_their_order() {
        let mut s = with_functions("function-order", &[
            ("t:a", "function t:b\ndata modify storage t:t l append value a\n"),
            ("t:b", "execute as @e[tag=many,sort=nearest] run function t:c\ndata modify storage t:t l append value b\n"),
            ("t:c", "data modify storage t:t l append from entity @s data.n\n"),
            ("t:d", "execute as @e[tag=many,sort=nearest] if function t:e run function t:c\n"),
            ("t:e", "data modify storage t:t l append value e\nreturn 1\n"),
            ("t:deep", "scoreboard players add #n s 1\nfunction t:deep\n"),
            ("t:one", "return 1\n"),
        ]);
        s.cmd.fns.tags.insert("t:both".into(), vec!["t:one".into(), "t:one".into()]);
        for x in 0..2 {
            s.console_command(&format!("execute positioned 0 1 0 run summon marker {x} 1 0 {{Tags:[many],data:{{n:{x}}}}}"), false);
        }
        let mut order = |f: &str| {
            s.console_command("data modify storage t:t l set value []", false);
            s.console_command(&format!("execute positioned 0 1 0 run function {f}"), false);
            s.console_command("data get storage t:t l", false).concat().split(": ").nth(1).map(str::to_string)
        };
        assert_eq!(order("t:a").as_deref(), Some("[0, 1, \"b\", \"a\"]"));
        assert_eq!(order("t:d").as_deref(), Some("[\"e\", \"e\", 0, 1]"));
        // Each of several entities has a sum of its own.
        s.console_command("execute as @e[tag=many] store result score @s s run function #t:both", false);
        assert!(s.console_command("scoreboard players get @e[tag=many,limit=1,sort=furthest] s", false).concat().contains(" has 2 "));
        assert!(s.console_command("scoreboard players get @e[tag=many,limit=1,sort=nearest] s", false).concat().contains(" has 2 "));
        // 65,536 calls deep, and each call and command counts.
        s.console_command("function t:deep", false);
        assert_eq!(score(&mut s, "#n"), Some(32768));
    }

    /// A function that kills what it runs as, empties it or sends it to another dimension goes
    /// on as that same entity (vanilla's commands hold the object), which nobody else finds.
    #[test]
    fn a_function_goes_on_as_what_it_killed() {
        let after = "execute store success storage t:t me byte 1 if entity @s\n\
            data modify storage t:t tags set from entity @s Tags\n\
            execute store success storage t:t tagged byte 1 run tag @s add late\n\
            execute store result storage t:t found int 1 if entity @e[tag=late]\n\
            scoreboard players set @s s 3\n\
            execute store result storage t:t score int 1 run scoreboard players get @s s\n\
            execute at @s run summon marker ~ ~1 ~ {Tags:[left]}\n";
        let f = |first: &str| format!("{first}\n{after}");
        let (kill, empty, away) = (f("kill @s"), f("data merge entity @s {Item:{id:air}}"), f("execute in the_nether run tp @s 0 100 0"));
        let mut s = with_functions("function-after-kill", &[("t:kill", &kill), ("t:empty", &empty), ("t:away", &away), ("t:new", after)]);
        s.console_command("forceload add 0 0", false);
        let item = "summon item 3.5 -60 3.5 {Item:{id:stone},Tags:[a]}";
        for (made, run, tags) in [
            (item, "execute as @e[tag=a] run function t:kill", "[\"a\"]"),
            ("summon marker 3.5 -60 3.5 {Tags:[a]}", "execute as @e[tag=a] run function t:kill", "[\"a\"]"),
            (item, "execute as @e[tag=a] run function t:empty", "[\"a\"]"),
            (item, "execute as @e[tag=a] run function t:away", "[\"a\"]"),
            ("data modify storage t:t tags set value []", "execute positioned 3.5 -60 3.5 summon item run function t:new", "[]"),
        ] {
            s.console_command(made, false);
            s.console_command(run, false);
            let mut ask = |c: &str| s.console_command(c, false).concat();
            let got: Vec<String> = ["me", "tagged", "found", "score", "tags"].iter().map(|k| ask(&format!("data get storage t:t {k}")).split(": ").nth(1).unwrap_or("").to_string()).collect();
            assert_eq!(got, ["1b", "1b", "0", "3", tags], "{made} / {run}");
            assert_eq!(ask("data get entity @e[tag=left,limit=1] Pos").split(": ").nth(1), Some("[3.5d, -59.0d, 3.5d]"), "{made} / {run}");
            assert!(ask("scoreboard players list").contains("There are 1 tracked"), "{run}: {}", ask("scoreboard players list"));
            assert_eq!(ask("execute if entity @e[tag=late]"), "Test failed");
            s.console_command("scoreboard players reset * s", false);
            s.console_command("kill @e", false);
            s.run_tick();
            assert!(s.mobs.scoreless.is_empty());
        }
    }

    /// An item with nothing in it is there until its next tick, and may be filled again.
    #[test]
    fn an_emptied_item_goes_in_its_tick() {
        let mut s = with_functions("function-empty-item", &[]);
        s.console_command("forceload add 0 0", false);
        s.console_command("summon item 3.5 -60 3.5 {Item:{id:stone}}", false);
        let mut ask = |c: &str| s.console_command(c, false).concat();
        ask("item replace entity @e[type=item] contents with air");
        assert_eq!(ask("data get entity @e[type=item,limit=1] Item"), "Found no elements matching Item");
        ask("item replace entity @e[type=item] contents with dirt");
        s.run_tick();
        let mut ask = |c: &str| s.console_command(c, false).concat();
        assert!(ask("data get entity @e[type=item,limit=1] Item.id").contains("minecraft:dirt"));
        ask("item replace entity @e[type=item] contents with air");
        s.run_tick();
        assert_eq!(s.console_command("execute if entity @e[type=item]", false).concat(), "Test failed");
    }

    /// A function scheduled for the next tick runs in the next tick, after the game time has
    /// moved on: a cactus it puts where none can stand is there until the tick after.
    #[test]
    fn scheduled_functions_run_inside_the_tick() {
        let mut s = crate::game::sim::redstone_tests::sim("scheduled");
        let f = parse_function("t:a", "setblock 0 1 0 cactus\n", tree(), &ParseCtx::new(2), &SharedPool::default()).unwrap();
        s.cmd.fns.fns.insert("t:a".into(), Arc::new(f));
        s.console_command("schedule function t:a 1t", false);
        let there = |s: &Sim| registry().block_of(s.bs([0, 1, 0])).name;
        assert_eq!(there(&s), "air");
        s.run(1);
        assert_eq!(there(&s), "cactus");
        s.run(1);
        assert_eq!(there(&s), "air");
    }

    /// All levels have the overworld's time, also those that have not ticked yet, or do not tick.
    #[test]
    fn all_levels_have_one_time() {
        let times = "execute store result score here s run time query gametime\nexecute in the_nether store result score there s run time query gametime\n";
        let mut s = with_functions("one-time", &[("t:a", times), ("t:b", "execute in the_nether run schedule function t:a 2t\n")]);
        s.console_command("execute in the_nether run time query gametime", false);
        s.run_tick();
        let now = s.world.game_time() as i32;
        s.console_command("schedule function t:b 2t", false);
        for (tick, want) in [(1, None), (2, None), (3, None), (4, Some(now + 4)), (5, Some(now + 4))] {
            s.run_tick();
            assert_eq!([score(&mut s, "here"), score(&mut s, "there")], [want; 2], "after {tick} ticks");
        }
    }

    /// `append` twice for the same time is one call, as in vanilla's table of them.
    #[test]
    fn scheduled_twice_for_one_time_runs_once() {
        let mut s = with_functions("scheduled-twice", &[("t:a", "scoreboard players add ran s 1\n"), ("t:b", "scoreboard players add ran s 100\n")]);
        for c in ["schedule function t:a 2t append", "schedule function t:a 2t append", "schedule function t:b 2t append", "schedule function t:a 3t append"] {
            s.console_command(c, false);
        }
        assert_eq!(s.cmd.fns.events.len(), 3);
        s.run(2);
        assert_eq!(score(&mut s, "ran"), Some(101));
        s.run(1);
        assert_eq!(score(&mut s, "ran"), Some(102));
    }

    /// `#minecraft:tick` runs before the clocks go on, and not at all while the game is frozen.
    #[test]
    fn functions_tick_with_the_game() {
        let mut s = with_functions("tick-functions", &[("t:tick", "scoreboard players add ran s 1\nexecute store result score day s run time query day\n")]);
        s.cmd.fns.tags.insert("minecraft:tick".into(), vec!["t:tick".into()]);
        s.console_command("time set 100", false);
        (0..3).for_each(|_| s.run_tick());
        assert_eq!((score(&mut s, "ran"), score(&mut s, "day")), (Some(3), Some(102)));
        assert!(s.console_command("time query day", false).concat().contains("103"));
        s.console_command("tick freeze", false);
        (0..3).for_each(|_| s.run_tick());
        assert_eq!(score(&mut s, "ran"), Some(3));
        s.console_command("tick step 2", false);
        (0..4).for_each(|_| s.run_tick());
        assert_eq!((score(&mut s, "ran"), score(&mut s, "day")), (Some(5), Some(104)));
    }
}
