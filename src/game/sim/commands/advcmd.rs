//! Advancements: loading them from the data packs, each player's progress (vanilla
//! `PlayerAdvancements`, saved as `<world>/players/advancements/<uuid>.json`), rewards,
//! chat announcements, the update packets, and `/advancement grant|revoke`.

use super::entity::Tracker;
use super::*;
use crate::game::advancement::{self as adv, Advancement, Display, Frame, Rewards, Tree};
use crate::game::command_out::CmdEvent;
use crate::game::component_format::{file_text, template};
use crate::game::item::ItemStack;
use crate::game::predicate::json_tag;
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

use super::triggers::{self, Crit, Triggers};

fn ns(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

// ---------------------------------------------------------------- loading

/// One advancement file: the advancement, its parent, and what its criteria listen for by
/// trigger.
struct Loaded {
    adv: Advancement,
    parent: Option<String>,
    criteria: Vec<(usize, Crit)>,
}

/// The loot tables of a set of them: ids, or tables that are written out.
fn tables(set: &serde_json::Value) -> Vec<serde_json::Value> {
    use serde_json::Value;
    let one = |v: &Value| match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => crate::game::predicate::tag_members("loot_table", &ns(tag)).unwrap_or_default().into_iter().map(Value::String).collect(),
            None => vec![Value::String(ns(s))],
        },
        _ => vec![v.clone()],
    };
    match set {
        Value::Array(l) => l.iter().flat_map(one).collect(),
        v => one(v),
    }
}

/// Read one file (`Advancement.CODEC`; a pack's are as `advancement_format` has read them).
fn parse(id: &str, v: &serde_json::Value) -> Result<Loaded, String> {
    let o = v.as_object().ok_or("not an object")?;
    let parent = match o.get("parent") {
        Some(p) => Some(ns(p.as_str().ok_or("parent is not an id")?)),
        None => None,
    };
    let display = match o.get("display") {
        Some(d) => Some(Box::new(parse_display(d)?)),
        None => None,
    };
    let crit = o.get("criteria").and_then(|c| c.as_object()).ok_or("No key criteria")?;
    let requirements: Vec<Vec<&str>> = match o.get("requirements") {
        Some(r) => r
            .as_array()
            .ok_or("requirements is not a list")?
            .iter()
            .map(|l| l.as_array().map(|l| l.iter().filter_map(|s| s.as_str()).collect()).ok_or("requirement is not a list"))
            .collect::<Result<_, _>>()?,
        None => crit.keys().map(|c| vec![c.as_str()]).collect(),
    };
    let mut names: Vec<String> = Vec::with_capacity(crit.len());
    let mut place: HashMap<&str, u16> = HashMap::new();
    let mut lists: Vec<Vec<u16>> = Vec::with_capacity(requirements.len());
    for r in &requirements {
        let mut list = Vec::with_capacity(r.len());
        for &n in r {
            list.push(*place.entry(n).or_insert_with(|| {
                names.push(n.to_string());
                (names.len() - 1) as u16
            }));
        }
        lists.push(list);
    }
    let criteria = crit.iter().filter_map(|(n, c)| triggers::read(id, n, place[n.as_str()] as usize, c)).collect();
    let rewards = match o.get("rewards") {
        Some(r) => Rewards {
            experience: r.get("experience").and_then(|e| e.as_i64()).unwrap_or(0) as i32,
            loot: r.get("loot").map(tables).unwrap_or_default(),
            recipes: r.get("recipes").and_then(|l| l.as_array()).map(|l| l.iter().filter_map(|s| s.as_str().map(ns)).collect()).unwrap_or_default(),
            function: r.get("function").and_then(|f| f.as_str()).map(ns),
        },
        None => Rewards::default(),
    };
    let telemetry = o.get("sends_telemetry_event").and_then(|b| b.as_bool()).unwrap_or(false);
    let adv = Advancement { id: id.into(), parent: None, children: Vec::new(), display, criteria: names, requirements: lists, first: 0, rewards, telemetry, x: 0.0, y: 0.0 };
    Ok(Loaded { adv, parent, criteria })
}

fn parse_display(d: &serde_json::Value) -> Result<Display, String> {
    let icon = match d.get("icon") {
        Some(serde_json::Value::String(s)) => {
            let mut c = Compound::new();
            c.insert("id", Tag::String(s.clone()));
            ItemStack::from_nbt(&c)
        }
        // (Read as an item is anywhere: JSON has no arrays of ints, as a head's profile has one.)
        Some(o @ serde_json::Value::Object(_)) => {
            let as_file = json_tag(o);
            match template(&as_file).val.unwrap_or(as_file) {
                Tag::Compound(c) => ItemStack::from_nbt(&c),
                _ => ItemStack::default(),
            }
        }
        _ => return Err("No key icon".into()),
    };
    if icon.is_empty() {
        return Err("Unknown icon item".into());
    }
    let title = file_text(d.get("title").ok_or("No key title")?);
    let description = file_text(d.get("description").ok_or("No key description")?);
    let frame = match d.get("frame").and_then(|f| f.as_str()).unwrap_or("task") {
        "task" => Frame::Task,
        "challenge" => Frame::Challenge,
        "goal" => Frame::Goal,
        other => return Err(format!("Unknown frame {other}")),
    };
    let flag = |k: &str, def: bool| d.get(k).and_then(|b| b.as_bool()).unwrap_or(def);
    Ok(Display {
        icon,
        title,
        description,
        background: d.get("background").and_then(|b| b.as_str()).map(ns),
        frame,
        show_toast: flag("show_toast", true),
        announce: flag("announce_to_chat", true),
        hidden: flag("hidden", false),
    })
}

/// The advancements there are, and where vanilla's are found.
fn all_files(pack_files: &BTreeMap<String, serde_json::Value>) -> BTreeMap<String, Option<&'static str>> {
    let mut files: BTreeMap<String, Option<&'static str>> = BTreeMap::new();
    for path in crate::data::items::datapack_list("advancement/") {
        let name = path.trim_start_matches("advancement/").trim_end_matches(".json");
        files.insert(format!("minecraft:{name}"), Some(path));
    }
    for id in pack_files.keys() {
        files.entry(id.clone()).or_insert(None);
    }
    files
}

/// What `load_tree` will load can be named in commands from now on.
pub(super) fn expect(pack_files: &BTreeMap<String, serde_json::Value>) {
    *adv::ids().write() = Arc::new(all_files(pack_files).into_keys().map(Arc::from).collect());
}

/// Every advancement: the vanilla ones, then the enabled packs' (a pack's file replaces
/// one with the same id). Files are read one at a time, so that only what is kept from
/// them takes memory.
fn load_tree(pack_files: &BTreeMap<String, serde_json::Value>) -> (Tree, Triggers) {
    let files = all_files(pack_files);
    let mut pending = Vec::with_capacity(files.len());
    let mut criteria = HashMap::with_capacity(files.len());
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_by(|a, b| crate::data::start_files::id_order(&a.0, &b.0));
    for (id, vanilla) in files {
        let from_pack = pack_files.get(&id).map(Cow::Borrowed);
        let Some(v) = from_pack.or_else(|| crate::data::items::datapack_json(vanilla?).map(Cow::Owned)) else { continue };
        match parse(&id, &v) {
            Ok(l) => {
                criteria.insert(id, l.criteria);
                pending.push((l.adv, l.parent));
            }
            Err(e) => log::error!("Couldn't load advancement {id}: {e}"),
        }
    }
    let tree = Tree::build(pending);
    log::info!("Loaded {} advancements", tree.list.len());
    *adv::ids().write() = Arc::new(tree.by_id.keys().cloned().collect());
    let triggers = triggers::build(&tree, criteria);
    (tree, triggers)
}

// ---------------------------------------------------------------- progress

/// A set of small numbers, one bit each.
#[derive(Clone, Default)]
struct Bits(Box<[u64]>);

impl Bits {
    fn new(n: usize) -> Bits {
        Bits(vec![0; n.div_ceil(64)].into())
    }
    fn get(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }
    fn set(&mut self, i: usize, on: bool) {
        let bit = 1 << (i % 64);
        if on { self.0[i / 64] |= bit } else { self.0[i / 64] &= !bit }
    }
}

/// One player's `AdvancementProgress` of every advancement. Vanilla keeps a map of all
/// criterion names for each advancement and player; here the names are in the tree, the
/// player has a bit for each criterion and the times (ms since 1970) of those obtained.
#[derive(Clone, Default)]
struct Progress {
    /// (Shared with the levels while they are apart.)
    got: Arc<Got>,
    times: BTreeMap<u32, i64>,
    /// How often something changed.
    changes: u64,
}

/// What a player has already.
#[derive(Default, Clone)]
pub(in crate::game::sim) struct Got {
    /// By criterion number.
    criteria: Bits,
    /// By advancement: every requirement is met.
    done: Bits,
}

impl Got {
    /// Whether criterion `number` (of advancement `i`) still listens: neither it nor its
    /// advancement is done (`PlayerAdvancements.registerListeners`).
    pub fn listening(&self, i: usize, number: u32) -> bool {
        !self.criteria.get(number as usize) && !self.done.get(i)
    }
}

impl Progress {
    /// The progress file (`asData`, Gson's pretty print).
    fn to_json(&self, tree: &Tree) -> String {
        // The times are in the order of the tree: those of one advancement are together.
        let mut started: Vec<(usize, Vec<(&str, i64)>)> = Vec::new();
        for (&n, &time) in &self.times {
            let i = tree.owner(n);
            let name = tree.list[i].criteria[(n - tree.list[i].first) as usize].as_str();
            match started.last_mut() {
                Some((last, list)) if *last == i => list.push((name, time)),
                _ => started.push((i, vec![(name, time)])),
            }
        }
        let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let mut out = String::from("{\n");
        for (i, times) in started {
            let a = &tree.list[i];
            out.push_str(&format!("  {}: {{\n    \"criteria\": {{", q(&a.id)));
            let crits: Vec<String> = times.iter().map(|(n, d)| format!("\n      {}: {}", q(n), q(&format_date(*d)))).collect();
            out.push_str(&crits.join(","));
            out.push_str(&format!("\n    }},\n    \"done\": {}\n  }},\n", self.is_done(i)));
        }
        out.push_str(&format!("  \"DataVersion\": {}\n}}", crate::data::generated::DATA_VERSION));
        out
    }

    fn new(tree: &Tree) -> Progress {
        Progress { got: Arc::new(Got { criteria: Bits::new(tree.criteria), done: Bits::new(tree.list.len()) }), times: BTreeMap::new(), changes: 0 }
    }
    fn has(&self, a: &Advancement, place: usize) -> bool {
        self.got.criteria.get(a.first as usize + place)
    }
    fn is_done(&self, i: usize) -> bool {
        self.got.done.get(i)
    }
    /// Obtain criterion `place` of advancement `i` (or take it away).
    fn set(&mut self, tree: &Tree, i: usize, place: usize, time: Option<i64>) {
        let a = &tree.list[i];
        let n = a.first + place as u32;
        self.changes += 1;
        Arc::make_mut(&mut self.got).criteria.set(n as usize, time.is_some());
        match time {
            Some(t) => self.times.insert(n, t),
            None => self.times.remove(&n),
        };
        let done = !a.requirements.is_empty() && a.requirements.iter().all(|r| r.iter().any(|&p| self.has(a, p as usize)));
        Arc::make_mut(&mut self.got).done.set(i, done);
    }
    /// When each criterion of `a` was obtained.
    fn times_of(&self, a: &Advancement) -> Vec<Option<i64>> {
        (0..a.criteria.len() as u32).map(|p| self.times.get(&(a.first + p)).copied()).collect()
    }
}

fn now_ms() -> i64 {
    crate::journal::date().as_millis() as i64
}

/// Vanilla's obtained-time format `yyyy-MM-dd HH:mm:ss Z` (written in UTC).
fn format_date(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} +0000", rem / 3600, rem / 60 % 60, rem % 60)
}

fn parse_date(s: &str) -> Option<i64> {
    let (date, rest) = s.split_once(' ')?;
    let (time, zone) = rest.split_once(' ')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(|p| p.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let sign = if zone.starts_with('-') { -1 } else { 1 };
    let z = zone.trim_start_matches(['+', '-']);
    if z.len() != 4 {
        return None;
    }
    let offset = sign * (z[..2].parse::<i64>().ok()? * 3600 + z[2..].parse::<i64>().ok()? * 60);
    // Howard Hinnant's days_from_civil.
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + se - offset) * 1000)
}

/// One player's advancements (vanilla `PlayerAdvancements`).
pub(in crate::game::sim) struct PlayerAdv {
    uuid: Uuid,
    progress: Progress,
    visible: Bits,
    changed: BTreeSet<usize>,
    /// Other than their file says.
    unsaved: bool,
    roots: BTreeSet<usize>,
    first: bool,
    tab: Option<usize>,
    /// What the triggers that watch the player from tick to tick saw last.
    track: triggers::Track,
}

/// The loaded advancements and every online player's progress.
pub(in crate::game::sim) struct Advancements {
    pub tree: Arc<Tree>,
    players: rustc_hash::FxHashMap<i32, PlayerAdv>,
    generation: u64,
    /// Every criterion's conditions, by trigger (triggers.rs).
    pub trig: Arc<Triggers>,
}

impl Advancements {
    pub fn new() -> Self {
        Advancements { tree: Arc::new(Tree::default()), players: Default::default(), generation: u64::MAX, trig: Arc::new(Triggers::default()) }
    }

    pub fn has_player(&self, id: i32) -> bool {
        self.players.contains_key(&id)
    }

    /// What `id` has already.
    pub fn got(&self, id: i32) -> Option<&Arc<Got>> {
        self.players.get(&id).map(|p| &p.progress.got)
    }

    /// How often `id`'s progress changed since their advancements were loaded.
    pub fn changes(&self, id: i32) -> Option<u64> {
        self.players.get(&id).map(|p| p.progress.changes)
    }

    /// Whether `id`'s client does not know everything yet.
    pub fn has_news(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.first || !p.roots.is_empty() || !p.changed.is_empty())
    }

    /// Whether `id` knew just as many recipes at the last look.
    pub fn knows_recipes(&self, id: i32, n: usize) -> bool {
        self.players.get(&id).is_some_and(|p| p.track.recipes.len() == n)
    }

    pub fn track(&mut self, id: i32) -> Option<&mut triggers::Track> {
        self.players.get_mut(&id).map(|p| &mut p.track)
    }

    /// Whether `player` has finished advancement `i` (selectors' `advancements=`).
    pub fn is_done(&self, player: i32, i: usize) -> bool {
        self.players.get(&player).is_some_and(|p| p.progress.is_done(i))
    }

    /// Whether advancement `i` is on `player`'s screen of advancements.
    pub fn is_seen(&self, player: i32, i: usize) -> bool {
        self.players.get(&player).is_some_and(|p| p.visible.get(i))
    }

    /// How many of the requirements of advancement `i` a player has met.
    pub fn met(&self, player: i32, i: usize) -> usize {
        let a = &self.tree.list[i];
        let Some(p) = self.players.get(&player) else { return 0 };
        a.requirements.iter().filter(|r| r.iter().any(|&c| p.progress.has(a, c as usize))).count()
    }

    /// Whether `player` has criterion `name` of advancement `i` (None: no such criterion).
    pub fn crit_state(&self, player: i32, i: usize, name: &str) -> Option<bool> {
        let a = &self.tree.list[i];
        let place = a.criterion(name)?;
        Some(self.players.get(&player).is_some_and(|p| p.progress.has(a, place)))
    }
}

pub(in crate::game::sim) fn path(dir: &std::path::Path, uuid: &Uuid) -> std::path::PathBuf {
    dir.join("players/advancements").join(format!("{}.json", uuid.hyphenated()))
}

impl PlayerAdv {
    fn new(uuid: Uuid, tree: &Tree) -> Self {
        PlayerAdv { uuid, progress: Progress::new(tree), visible: Bits::new(tree.list.len()), changed: BTreeSet::new(), unsaved: false, roots: BTreeSet::new(), first: true, tab: None, track: triggers::Track::default() }
    }

    /// Read the player's file (`load` + `applyFrom`).
    fn load(&mut self, tree: &Tree, file: &std::path::Path) {
        let Ok(text) = crate::files::read_text(file) else { return };
        let json: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                log::error!("Couldn't parse player advancements in {}: {e}", file.display());
                return;
            }
        };
        let Some(o) = json.as_object() else { return };
        for (id, v) in o {
            if id == "DataVersion" {
                continue;
            }
            let Some(i) = tree.get(id) else {
                log::warn!("Ignored advancement '{id}' in progress file {} - it doesn't exist anymore?", file.display());
                continue;
            };
            if let Some(c) = v.get("criteria").and_then(|c| c.as_object()) {
                for (name, date) in c {
                    // Criteria that the advancement no longer has are left out.
                    if let (Some(place), Some(time)) = (tree.list[i].criterion(name), date.as_str().and_then(parse_date)) {
                        self.progress.set(tree, i, place, Some(time));
                    }
                }
            }
            self.changed.insert(i);
            self.roots.insert(tree.root(i));
        }
    }
}

impl Sim {
    /// A player joined: read their progress. (Vanilla also awards advancements without
    /// criteria here, but no longer loads any.)
    pub(in crate::game::sim) fn adv_join(&mut self, id: i32) {
        self.adv_refresh();
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        let tree = self.cmd.adv.tree.clone();
        let mut pa = PlayerAdv::new(uuid, &tree);
        pa.load(&tree, &path(&self.world.dir, &uuid));
        pa.track.recipes = self.players.get(&id).map(|p| p.book.known.clone()).unwrap_or_default();
        self.cmd.adv.players.insert(id, pa);
    }

    /// A player left: save their progress.
    pub(in crate::game::sim) fn adv_leave(&mut self, id: i32) {
        if let Some(pa) = self.cmd.adv.players.remove(&id) {
            write_file(&path(&self.world.dir, &pa.uuid), pa.progress, self.cmd.adv.tree.clone());
        }
    }

    /// Save the progress of every online player whose file is out of date.
    pub(in crate::game::sim) fn adv_save_all(&mut self) {
        let adv = &mut self.cmd.adv;
        for pa in adv.players.values_mut() {
            if std::mem::take(&mut pa.unsaved) {
                write_file(&path(&self.world.dir, &pa.uuid), pa.progress.clone(), adv.tree.clone());
            }
        }
    }

    /// Load the advancements again after a data pack reload (`PlayerAdvancements.reload`:
    /// players' progress is saved and read back against the new set).
    pub(in crate::game::sim) fn adv_refresh(&mut self) {
        if self.cmd.adv.generation == self.cmd.fns.generation {
            return;
        }
        let had_tree = self.cmd.adv.generation != u64::MAX;
        if had_tree {
            self.adv_save_all();
        }
        let now = self.cmd.fns.generation;
        let before = std::mem::replace(&mut self.cmd.adv.generation, now);
        // (Often a reload brings other functions only.)
        if !had_tree || before < self.cmd.fns.data_since {
            // (Nobody else asks for the files, and as JSON they take ten times what they are.)
            let files = std::mem::take(&mut self.cmd.fns.adv_files);
            let (tree, trig) = load_tree(&files);
            self.cmd.adv.tree = Arc::new(tree);
            self.cmd.adv.trig = Arc::new(trig);
        }
        let tree = self.cmd.adv.tree.clone();
        if had_tree {
            let ids: Vec<i32> = self.cmd.adv.players.keys().copied().collect();
            for id in ids {
                let Some((uuid, track)) = self.cmd.adv.players.get_mut(&id).map(|p| (p.uuid, std::mem::take(&mut p.track))) else { continue };
                let mut pa = PlayerAdv::new(uuid, &tree);
                pa.track = track;
                (pa.track.asked, pa.track.asked_in) = Default::default();
                pa.load(&tree, &path(&self.world.dir, &uuid));
                self.cmd.adv.players.insert(id, pa);
            }
        }
    }

    /// Every tick, after the players' own turns: the triggers of `doTick` (triggers.rs; those of
    /// `ServerPlayer.tick` and what the client is told: `players_are_asked`).
    pub(in crate::game::sim) fn tick_advancements(&mut self) {
        self.adv_refresh();
        self.adv_fire_later();
        let mut ids: Vec<i32> = self.cmd.adv.players.keys().copied().filter(|&id| !self.has_ended(id)).collect();
        ids.sort_unstable();
        for id in ids {
            if self.has_land(id) {
                self.turn_ends(id);
                if self.players.get(&id).is_some_and(|p| !p.body_gone()) {
                    self.adv_new_recipes(id);
                }
            }
        }
    }

    /// `flushDirty(player, true)`, if there is anything new. (Side by side with other levels it is known
    /// how the tick began.)
    pub(in crate::game::sim) fn adv_news(&mut self, id: i32) {
        let any = match self.without_cmd() {
            Some(a) => a.away.iter().any(|p| p.id == id && p.adv_news),
            None => self.cmd.adv.has_news(id),
        };
        if any {
            self.adv_flush(id, true);
        }
    }

    /// `flushDirty`: tabs whose visibility may have changed, and the progress of visible
    /// advancements, as one update packet.
    fn adv_flush(&mut self, id: i32, show: bool) {
        let tree = self.cmd.adv.tree.clone();
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return };
        if !pa.first && pa.roots.is_empty() && pa.changed.is_empty() {
            return;
        }
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for root in std::mem::take(&mut pa.roots) {
            let (progress, visible, changed) = (&pa.progress, &mut pa.visible, &mut pa.changed);
            tree.visibility(root, &|i| progress.is_done(i), &mut |i, show| {
                if visible.get(i) == show {
                    return;
                }
                visible.set(i, show);
                if show {
                    // What comes into view is sent with its progress.
                    added.push(i);
                    changed.insert(i);
                } else {
                    removed.push(tree.list[i].id.clone());
                }
            });
        }
        let mut progress = Vec::new();
        for i in std::mem::take(&mut pa.changed) {
            if pa.visible.get(i) {
                progress.push((i, pa.progress.times_of(&tree.list[i])));
            }
        }
        let reset = pa.first;
        pa.first = false;
        if show && !reset {
            let done: Vec<usize> = progress.iter().map(|p| p.0).filter(|i| pa.progress.is_done(*i)).collect();
            self.adv_toasts(id, &tree, &done);
        }
        if progress.is_empty() && added.is_empty() && removed.is_empty() {
            return;
        }
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Advancements { reset, tree, added, removed, progress, show })));
        }
    }

    /// `award`: grant one criterion; rewards and the chat announcement when that finishes
    /// the advancement. False if the criterion (its place in the advancement) was already
    /// done.
    pub(in crate::game::sim) fn award(&mut self, id: i32, i: usize, criterion: usize) -> bool {
        let tree = self.cmd.adv.tree.clone();
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return false };
        if pa.progress.has(&tree.list[i], criterion) {
            return false;
        }
        let was_done = pa.progress.is_done(i);
        pa.progress.set(&tree, i, criterion, Some(now_ms()));
        pa.unsaved = true;
        pa.changed.insert(i);
        if !was_done && pa.progress.is_done(i) {
            pa.roots.insert(tree.root(i));
            let title = tree.list[i].display.as_ref().map(|d| d.title.to_plain());
            self.plugin_advancement(id, &tree.list[i].id, title);
            self.grant_rewards(id, i);
            if let Some(d) = &tree.list[i].display {
                if d.announce && self.rules.bool("show_advancement_messages") {
                    let name = self.display_name(id);
                    let msg = Text::tr(&format!("chat.type.advancement.{}", d.frame.name()), vec![name, tree.list[i].name()]);
                    self.broadcast_message(msg);
                }
            }
        }
        true
    }

    /// `revoke`: take one criterion away. False if it was not done.
    pub(in crate::game::sim) fn revoke(&mut self, id: i32, i: usize, criterion: usize) -> bool {
        let tree = self.cmd.adv.tree.clone();
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return false };
        if !pa.progress.has(&tree.list[i], criterion) {
            return false;
        }
        let was_done = pa.progress.is_done(i);
        pa.progress.set(&tree, i, criterion, None);
        pa.unsaved = true;
        pa.changed.insert(i);
        if was_done && !pa.progress.is_done(i) {
            pa.roots.insert(tree.root(i));
        }
        true
    }

    /// Whether an advancement has to do with whoever gets it and nothing around them.
    pub(in crate::game::sim) fn gives_to_one_only(&self, advancement: &str) -> bool {
        let tree = &self.cmd.adv.tree;
        tree.get(&ns(advancement)).is_none_or(|i| tree.list[i].rewards.loot.is_empty() && tree.list[i].rewards.function.is_none())
    }

    /// `AdvancementRewards.grant`: experience, loot, recipes and a function.
    fn grant_rewards(&mut self, id: i32, i: usize) {
        let tree = self.cmd.adv.tree.clone();
        let r = &tree.list[i].rewards;
        let Some(p) = self.players.get_mut(&id) else { return };
        if r.experience != 0 {
            p.give_xp(r.experience);
            p.xp_dirty = true;
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        for table in &r.loot {
            let at = super::predicate::LootCtx { this: Some(id), origin: Some(pos), random: self.sequences.dice(), ..Default::default() };
            let got = match table {
                serde_json::Value::String(id) => self.roll_loot(id, at),
                written => self.with_loot(at, |ctx| crate::game::loot::roll_json(written, ctx)),
            };
            let gifts = !got.is_empty();
            for stack in got {
                let Some(p) = self.players.get_mut(&id) else { return };
                let left = p.add_item(stack);
                if left.is_empty() {
                    self.gift_sound(id);
                } else {
                    self.drop_gift(id, left);
                }
            }
            if gifts {
                self.tell_inventory(id);
            }
        }
        if !r.recipes.is_empty() {
            let book = crate::game::recipe::recipes();
            let list: Vec<u16> = r.recipes.iter().filter_map(|k| book.by_key.get(k.as_str()).or_else(|| book.by_key.get(k.trim_start_matches("minecraft:"))).copied()).collect();
            self.learn_recipes(id, &list);
        }
        if let Some(f) = &r.function {
            if let Some(mut src) = self.player_source(id) {
                src.silent = true;
                src.level = 2;
                self.run_function_as(f, &src);
            }
        }
    }

    /// The client opened a tab of the advancement screen (`setSelectedTab`).
    pub(in crate::game::sim) fn adv_seen_tab(&mut self, id: i32, tab: &str) {
        let tree = self.cmd.adv.tree.clone();
        let Some(i) = tree.get(tab) else { return };
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return };
        let old = pa.tab;
        pa.tab = (tree.list[i].parent.is_none() && tree.list[i].display.is_some()).then_some(i);
        if old != pa.tab {
            let sel = pa.tab.map(|t| tree.list[t].id.clone());
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::AdvancementTab(sel))));
            }
        }
    }

    // ------------------------------------------------------------ the command

    pub(super) fn cmd_advancement(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        self.adv_refresh();
        let path = a.path();
        let grant = path.get(1) == Some(&"grant");
        let targets = self.arg_players(a, "targets", src)?;
        let tree = self.cmd.adv.tree.clone();
        let mode = path.get(3).copied().unwrap_or("everything");
        if mode == "everything" {
            // In the order of the registry, not the tree's.
            let mut all: Vec<usize> = (0..tree.list.len()).collect();
            all.sort_by(|&a, &b| crate::data::start_files::id_order(&tree.list[a].id, &tree.list[b].id));
            // Only `grant everything` hides toasts and chat (vanilla passes false there).
            return self.adv_perform(src, &targets, grant, &all, !grant);
        }
        let id = ns(a.str("advancement").unwrap_or(""));
        let Some(target) = tree.get(&id) else {
            return Err(CmdError::tr("argument.resource.not_found", vec![t(&id), t("minecraft:advancement")]));
        };
        if mode == "only" {
            if let Some(criterion) = a.str("criterion") {
                return self.adv_perform_criterion(src, &targets, grant, target, criterion);
            }
        }
        let (parents, children) = match mode {
            "through" => (true, true),
            "from" => (false, true),
            "until" => (true, false),
            _ => (false, false),
        };
        let mut list = Vec::new();
        if parents {
            let mut p = tree.list[target].parent;
            while let Some(i) = p {
                list.push(i);
                p = tree.list[i].parent;
            }
        }
        list.push(target);
        if children {
            fn add(tree: &Tree, i: usize, out: &mut Vec<usize>) {
                for &c in &tree.list[i].children {
                    out.push(c);
                    add(tree, c, out);
                }
            }
            add(&tree, target, &mut list);
        }
        self.adv_perform(src, &targets, grant, &list, true)
    }

    /// Grant or revoke whole advancements (`Action.perform`).
    fn adv_perform(&mut self, src: &Source, targets: &[i32], grant: bool, list: &[usize], show: bool) -> CResult<i32> {
        let tree = self.cmd.adv.tree.clone();
        let mut tr = Tracker::new();
        for &id in targets {
            if !show {
                self.adv_flush(id, true);
            }
            let mut n = 0;
            for &i in list {
                let a = &tree.list[i];
                // A finished advancement is not granted again, even if criteria are left.
                let Some(p) = self.cmd.adv.players.get(&id).map(|pa| &pa.progress).filter(|p| !(grant && p.is_done(i))) else { continue };
                let change: Vec<usize> = (0..a.criteria.len()).filter(|&c| p.has(a, c) != grant).collect();
                for &c in &change {
                    if grant { self.award(id, i, c) } else { self.revoke(id, i, c) };
                }
                if !change.is_empty() {
                    n += 1;
                }
            }
            if !show {
                self.adv_flush(id, false);
            }
            tr.track(id, n);
        }
        if self.unheard(src) {
            return tr.quietly();
        }
        let key = if grant { "grant" } else { "revoke" };
        if list.len() == 1 {
            let name = tree.list[list[0]].name();
            if tr.total() == 0 {
                return Err(if targets.len() == 1 {
                    CmdError::tr(format!("commands.advancement.{key}.one.to.one.failure"), vec![name, self.display_name(targets[0])])
                } else {
                    CmdError::tr(format!("commands.advancement.{key}.one.to.many.failure"), vec![name, t(targets.len())])
                });
            }
            let n2 = name.clone();
            self.respond(src, &tr, true, true, None, |p, _| Text::tr(&format!("commands.advancement.{key}.one.to.one.success"), vec![name.clone(), p]), |c, _| Text::tr(&format!("commands.advancement.{key}.one.to.many.success"), vec![n2.clone(), t(c)]))
        } else {
            let count = list.len();
            if tr.total() == 0 {
                return Err(if targets.len() == 1 {
                    CmdError::tr(format!("commands.advancement.{key}.many.to.one.failure"), vec![t(count), self.display_name(targets[0])])
                } else {
                    CmdError::tr(format!("commands.advancement.{key}.many.to.many.failure"), vec![t(count), t(targets.len())])
                });
            }
            self.respond(src, &tr, true, true, None, |p, _| Text::tr(&format!("commands.advancement.{key}.many.to.one.success"), vec![t(count), p]), |c, _| Text::tr(&format!("commands.advancement.{key}.many.to.many.success"), vec![t(count), t(c)]))
        }
    }

    /// Grant or revoke one criterion (`performCriterion`).
    fn adv_perform_criterion(&mut self, src: &Source, targets: &[i32], grant: bool, i: usize, criterion: &str) -> CResult<i32> {
        let tree = self.cmd.adv.tree.clone();
        let Some(place) = tree.list[i].criterion(criterion) else {
            return Err(CmdError::tr("commands.advancement.criterionNotFound", vec![tree.list[i].name(), t(criterion)]));
        };
        let mut tr = Tracker::new();
        for &id in targets {
            let ok = if grant { self.award(id, i, place) } else { self.revoke(id, i, place) };
            tr.track(id, ok as i32);
        }
        if self.unheard(src) {
            return tr.quietly();
        }
        let name = tree.list[i].name();
        let key = if grant { "grant" } else { "revoke" };
        if tr.total() == 0 {
            return Err(if targets.len() == 1 {
                CmdError::tr(format!("commands.advancement.{key}.criterion.to.one.failure"), vec![t(criterion), name, self.display_name(targets[0])])
            } else {
                CmdError::tr(format!("commands.advancement.{key}.criterion.to.many.failure"), vec![t(criterion), name, t(targets.len())])
            });
        }
        let n2 = name.clone();
        self.respond(
            src,
            &tr,
            true,
            true,
            None,
            |p, _| Text::tr(&format!("commands.advancement.{key}.criterion.to.one.success"), vec![t(criterion), name.clone(), p]),
            |c, _| Text::tr(&format!("commands.advancement.{key}.criterion.to.many.success"), vec![t(criterion), n2.clone(), t(c)]),
        )
    }
}

fn write_file(path: &std::path::Path, progress: Progress, tree: Arc<Tree>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = crate::files::write_made(path, move || progress.to_json(&tree).into()) {
        log::error!("Couldn't save player advancements to {}: {e}", path.display());
    }
}

/// The vanilla advancements, for other modules' tests.
#[cfg(test)]
pub(super) fn load_tree_for_tests() -> (Tree, Triggers) {
    load_tree(&BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clients get texts as the game writes them, not as the file has them.
    #[test]
    fn texts_are_written_shortly() {
        let d = parse_display(&serde_json::json!({"icon": {"id": "stone"}, "title": {"text": "", "extra": [{"text": "a"}, {"text": "b", "color": "red"}]}, "description": {"text": "..."}})).unwrap();
        assert_eq!(d.description.0, Tag::String("...".into()));
        let Tag::List(_, extra) = d.title.0.as_compound().unwrap().get("extra").unwrap() else { panic!() };
        assert_eq!(extra.len(), 2);
    }

    /// A file's text is told as the game writes it: short, and with the ids of an item in it in full.
    #[test]
    fn texts_of_files_are_told_as_vanillas() {
        assert_eq!(file_text(&serde_json::json!({"text": "Foo"})).0, Tag::String("Foo".into()));
        let head = serde_json::json!({"action": "show_item", "id": "player_head", "components": {"profile": {"id": [1, 2, 3, 4]}}});
        let t = file_text(&serde_json::json!({"text": "h", "hover_event": head})).0;
        let event = t.as_compound().and_then(|c| c.compound("hover_event")).unwrap();
        assert_eq!(event.str("id"), Some("minecraft:player_head"));
        let profile = event.compound("components").and_then(|c| c.compound("minecraft:profile")).unwrap();
        assert_eq!(profile.get("id"), Some(&Tag::IntArray(vec![1, 2, 3, 4])));
    }

    /// A head's skin comes with it: its profile has an array of ints, which a file writes as a list.
    #[test]
    fn heads_as_icons_keep_their_skins() {
        let skin = serde_json::json!({"id": [2120219433, -281328181, -1324650444, -2004341079], "properties": [{"name": "textures", "value": "eyJ0"}]});
        let d = parse_display(&serde_json::json!({"icon": {"id": "player_head", "components": {"profile": skin}}, "title": "a", "description": "b"})).unwrap();
        let profile = d.icon.component("profile").and_then(|p| p.as_compound()).unwrap();
        assert!(matches!(profile.get("id"), Some(Tag::IntArray(_))));
        assert!(profile.list("properties").is_some_and(|l| l.len() == 1));
    }

    #[test]
    fn dates_round_trip() {
        let ms = 1_797_729_312_000;
        let s = format_date(ms);
        assert_eq!(parse_date(&s), Some(ms));
        assert_eq!(parse_date("2026-12-20 04:35:12 -0500"), parse_date("2026-12-20 09:35:12 +0000"));
    }

    #[test]
    fn vanilla_advancements_load() {
        let (t, _) = load_tree(&BTreeMap::new());
        assert_eq!(t.list.len(), 1919);
        let root = t.get("minecraft:story/root").unwrap();
        assert!(t.list[root].display.is_some());
        let mine = t.get("minecraft:story/mine_stone").unwrap();
        assert_eq!(t.list[mine].parent, Some(root));
        assert_eq!(t.list[root].x, 0.0);
    }

    /// Progress is one bit for each criterion; the saved file holds what was obtained.
    #[test]
    fn progress_is_kept_by_criterion_number() {
        let t = Arc::new(load_tree(&BTreeMap::new()).0);
        let i = t.get("minecraft:adventure/adventuring_time").unwrap();
        let a = &t.list[i];
        assert!(a.criteria.len() > 50);
        let mut pa = PlayerAdv::new(Uuid::nil(), &t);
        let last = a.criteria.len() - 1;
        for place in 0..last {
            pa.progress.set(&t, i, place, Some(1000));
        }
        assert!(!pa.progress.is_done(i));
        pa.progress.set(&t, i, last, Some(2000));
        assert!(pa.progress.is_done(i));
        assert_eq!(pa.progress.times_of(a)[last], Some(2000));
        // Its neighbours in the row of criteria have nothing.
        assert!(!pa.progress.got.criteria.get(a.first as usize + last + 1));
        assert!(pa.progress.times_of(&t.list[i + 1]).iter().all(Option::is_none));

        pa.progress.set(&t, i, 0, None);
        assert!(!pa.progress.is_done(i));
        let dir = std::env::temp_dir().join(format!("flint-adv-progress-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.json");
        write_file(&file, pa.progress.clone(), t.clone());
        let mut back = PlayerAdv::new(Uuid::nil(), &t);
        back.load(&t, &file);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back.progress.times, pa.progress.times);
        assert_eq!(back.progress.got.criteria.0, pa.progress.got.criteria.0);
        assert!(!back.progress.is_done(i));
        assert_eq!(back.changed.iter().copied().collect::<Vec<_>>(), vec![i]);
    }
}
