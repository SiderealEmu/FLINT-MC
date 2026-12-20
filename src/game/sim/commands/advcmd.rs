//! Advancements: loading them from the data packs, each player's progress (vanilla
//! `PlayerAdvancements`, saved as `<world>/players/advancements/<uuid>.json`), rewards,
//! chat announcements, the update packets, and `/advancement grant|revoke`.

use super::entity::Tracker;
use super::*;
use crate::game::advancement::{self as adv, Advancement, Display, Frame, Rewards, Tree};
use crate::game::command_out::CmdEvent;
use crate::game::item::ItemStack;
use crate::nbt::{Compound, Tag};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

/// Trigger types of 26.4.1 (registry `minecraft:trigger_type`).
const TRIGGERS: [&str; 58] = [
    "allay_drop_item_on_block", "any_block_use", "avoid_vibration", "bee_nest_destroyed", "bred_animals", "brewed_potion", "changed_dimension", "channeled_lightning",
    "construct_beacon", "consume_item", "crafter_recipe_crafted", "cured_zombie_villager", "default_block_use", "effects_changed", "enchanted_item", "enter_block",
    "entity_hurt_player", "entity_killed_player", "fall_after_explosion", "fall_from_height", "filled_bucket", "fishing_rod_hooked", "hero_of_the_village", "impossible",
    "inventory_changed", "item_durability_changed", "item_used_on_block", "kill_mob_near_sculk_catalyst", "killed_by_arrow", "levitation", "lightning_strike", "location",
    "nether_travel", "placed_block", "player_generates_container_loot", "player_hurt_entity", "player_interacted_with_entity", "player_killed_entity", "player_sheared_equipment",
    "recipe_crafted", "recipe_unlocked", "ride_entity_in_lava", "shot_crossbow", "slept_in_bed", "slide_down_block", "spear_mobs", "started_riding", "summoned_entity",
    "tame_animal", "target_hit", "thrown_item_picked_up_by_entity", "thrown_item_picked_up_by_player", "tick", "used_ender_eye", "used_totem", "using_item", "villager_trade",
    "voluntary_exile",
];

fn ns(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

// ---------------------------------------------------------------- loading

/// One advancement file (vanilla `Advancement.CODEC` and its validation).
fn parse(id: &str, v: &serde_json::Value) -> Result<(Advancement, Option<String>), String> {
    let o = v.as_object().ok_or("not an object")?;
    let parent = match o.get("parent") {
        Some(p) => Some(ns(p.as_str().ok_or("parent is not an id")?)),
        None => None,
    };
    let display = match o.get("display") {
        Some(d) => Some(parse_display(d)?),
        None => None,
    };
    let crit = o.get("criteria").and_then(|c| c.as_object()).ok_or("No key criteria")?;
    if crit.is_empty() {
        return Err("Advancement criteria cannot be empty".into());
    }
    let mut criteria = Vec::new();
    for (name, c) in crit {
        let trigger = c.get("trigger").and_then(|t| t.as_str()).ok_or_else(|| format!("{name}: No key trigger"))?;
        let short = trigger.strip_prefix("minecraft:").unwrap_or(trigger);
        if !TRIGGERS.contains(&short) {
            return Err(format!("{name}: Unknown registry key in ResourceKey[minecraft:root / minecraft:trigger_type]: {}", ns(trigger)));
        }
        criteria.push((name.clone(), c.clone()));
    }
    let requirements: Vec<Vec<String>> = match o.get("requirements") {
        Some(r) => r
            .as_array()
            .ok_or("requirements is not a list")?
            .iter()
            .map(|l| l.as_array().map(|l| l.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).ok_or("requirement is not a list"))
            .collect::<Result<_, _>>()?,
        None => criteria.iter().map(|c| vec![c.0.clone()]).collect(),
    };
    // `AdvancementRequirements.validate`: exactly the criteria, no empty list.
    let mut referenced: HashSet<&str> = HashSet::new();
    for r in &requirements {
        if r.is_empty() && criteria.is_empty() {
            return Err("Requirement entry cannot be empty".into());
        }
        referenced.extend(r.iter().map(String::as_str));
    }
    let expected: HashSet<&str> = criteria.iter().map(|c| c.0.as_str()).collect();
    if expected != referenced {
        return Err(format!("Advancement completion requirements did not exactly match specified criteria. Missing: {:?}. Unknown: {:?}", expected.difference(&referenced).collect::<Vec<_>>(), referenced.difference(&expected).collect::<Vec<_>>()));
    }
    let rewards = match o.get("rewards") {
        Some(r) => Rewards {
            experience: r.get("experience").and_then(|e| e.as_i64()).unwrap_or(0) as i32,
            loot: r.get("loot").and_then(|l| l.as_array()).map(|l| l.iter().filter_map(|s| s.as_str().map(ns)).collect()).unwrap_or_default(),
            recipes: r.get("recipes").and_then(|l| l.as_array()).map(|l| l.iter().filter_map(|s| s.as_str().map(ns)).collect()).unwrap_or_default(),
            function: r.get("function").and_then(|f| f.as_str()).map(ns),
        },
        None => Rewards::default(),
    };
    let is_root = parent.is_none();
    if let Some(d) = &display {
        if is_root && d.background.is_none() {
            return Err("Visible advancement roots must have background".into());
        }
        if !is_root && d.background.is_some() {
            return Err("Only advancement roots can have background".into());
        }
    }
    let name = match &display {
        Some(d) => decorate_name(d),
        None => Text::plain(id.to_string()),
    };
    let telemetry = o.get("sends_telemetry_event").and_then(|b| b.as_bool()).unwrap_or(false);
    Ok((Advancement { id: id.to_string(), parent: None, children: Vec::new(), display, criteria, requirements, rewards, telemetry, name, x: 0.0, y: 0.0 }, parent))
}

fn parse_display(d: &serde_json::Value) -> Result<Display, String> {
    let icon = match d.get("icon") {
        Some(serde_json::Value::String(s)) => {
            let mut c = Compound::new();
            c.insert("id", Tag::String(s.clone()));
            ItemStack::from_nbt(&c)
        }
        Some(o @ serde_json::Value::Object(_)) => match crate::world::worldgen::structure::template::json_to_nbt(o) {
            Tag::Compound(c) => ItemStack::from_nbt(&c),
            _ => ItemStack::default(),
        },
        _ => return Err("No key icon".into()),
    };
    if icon.is_empty() {
        return Err("Unknown icon item".into());
    }
    let title = packs::json_text(d.get("title").ok_or("No key title")?);
    let description = packs::json_text(d.get("description").ok_or("No key description")?);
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

/// `Advancement.decorateName`: the title in square brackets in the frame's colour, with the
/// title (coloured) and description on hover.
fn decorate_name(d: &Display) -> Text {
    let mut tip = d.title.clone().into_compound();
    if tip.get("color").is_none() {
        tip.insert("color", Tag::String(d.frame.color().into()));
    }
    let tooltip = Text(Tag::Compound(tip)).append(Text::plain("\n")).append(d.description.clone());
    let title = d.title.clone().hover(tooltip);
    Text::tr("chat.square_brackets", vec![title]).color(d.frame.color())
}

/// Every advancement: the vanilla ones, then the enabled packs' (a pack's file replaces
/// one with the same id).
fn load_tree(pack_files: &BTreeMap<String, Vec<u8>>) -> Tree {
    let mut files: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    for path in crate::data::items::datapack_list("advancement/") {
        let name = path.trim_start_matches("advancement/").trim_end_matches(".json");
        if let Some(v) = crate::data::items::datapack_json(path) {
            files.insert(format!("minecraft:{name}"), v);
        }
    }
    for (id, bytes) in pack_files {
        match serde_json::from_slice(bytes) {
            Ok(v) => {
                files.insert(id.clone(), v);
            }
            Err(e) => log::error!("Couldn't parse advancement {id}: {e}"),
        }
    }
    let mut pending = Vec::new();
    for (id, v) in &files {
        match parse(id, v) {
            Ok(p) => pending.push(p),
            Err(e) => log::error!("Couldn't load advancement {id}: {e}"),
        }
    }
    let tree = Tree::build(pending);
    log::info!("Loaded {} advancements", tree.list.len());
    *adv::ids().write() = Arc::new(tree.by_id.keys().cloned().collect());
    tree
}

/// The criteria the tick trigger awards: `minecraft:tick` with no `player` condition
/// (player predicates aren't evaluated yet, so those never fire).
fn tick_criteria(tree: &Tree) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, a) in tree.list.iter().enumerate() {
        for (name, c) in &a.criteria {
            let trigger = c.get("trigger").and_then(|t| t.as_str()).map(ns).unwrap_or_default();
            if trigger == "minecraft:tick" && c.get("conditions").and_then(|c| c.get("player")).is_none() {
                out.push((i, name.clone()));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- progress

/// `AdvancementProgress`: each criterion's time of completion (ms since 1970).
#[derive(Clone, Default)]
struct Progress {
    criteria: Vec<(String, Option<i64>)>,
}

impl Progress {
    /// `update`: keep the criteria the requirements name, add the missing ones.
    fn update(&mut self, names: &[String]) {
        self.criteria.retain(|c| names.contains(&c.0));
        for n in names {
            if !self.criteria.iter().any(|c| &c.0 == n) {
                self.criteria.push((n.clone(), None));
            }
        }
    }
    fn crit_done(&self, n: &str) -> bool {
        self.criteria.iter().any(|c| c.0 == n && c.1.is_some())
    }
    fn is_done(&self, a: &Advancement) -> bool {
        !a.requirements.is_empty() && a.requirements.iter().all(|r| r.iter().any(|n| self.crit_done(n)))
    }
    fn has_progress(&self) -> bool {
        self.criteria.iter().any(|c| c.1.is_some())
    }
    fn first_date(&self) -> Option<i64> {
        self.criteria.iter().filter_map(|c| c.1).min()
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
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
    progress: HashMap<usize, Progress>,
    visible: HashSet<usize>,
    changed: BTreeSet<usize>,
    roots: BTreeSet<usize>,
    first: bool,
    tab: Option<usize>,
}

/// The loaded advancements and every online player's progress.
pub(in crate::game::sim) struct Advancements {
    pub tree: Arc<Tree>,
    players: HashMap<i32, PlayerAdv>,
    generation: u64,
    /// Criteria with the `minecraft:tick` trigger and no player conditions, earned on
    /// every player tick while unfinished (vanilla's recipes/decorations/crafting_table).
    tick: Vec<(usize, String)>,
}

impl Advancements {
    pub fn new() -> Self {
        Advancements { tree: Arc::new(Tree::default()), players: HashMap::new(), generation: u64::MAX, tick: Vec::new() }
    }

    /// Whether `player` has finished advancement `i` (selectors' `advancements=`).
    pub fn is_done(&self, player: i32, i: usize) -> bool {
        self.players.get(&player).and_then(|p| p.progress.get(&i)).is_some_and(|pr| pr.is_done(&self.tree.list[i]))
    }

    /// Whether `player` has criterion `name` of advancement `i` (None: no such criterion).
    pub fn crit_state(&self, player: i32, i: usize, name: &str) -> Option<bool> {
        if !self.tree.list[i].requirements.iter().any(|r| r.iter().any(|n| n == name)) {
            return None;
        }
        Some(self.players.get(&player).and_then(|p| p.progress.get(&i)).is_some_and(|pr| pr.crit_done(name)))
    }
}

fn path(dir: &std::path::Path, uuid: &Uuid) -> std::path::PathBuf {
    dir.join("players/advancements").join(format!("{}.json", uuid.hyphenated()))
}

impl PlayerAdv {
    fn new(uuid: Uuid) -> Self {
        PlayerAdv { uuid, progress: HashMap::new(), visible: HashSet::new(), changed: BTreeSet::new(), roots: BTreeSet::new(), first: true, tab: None }
    }

    fn start(&mut self, tree: &Tree, i: usize) -> &mut Progress {
        self.progress.entry(i).or_insert_with(|| {
            let mut p = Progress::default();
            p.update(&tree.list[i].requirement_names());
            p
        })
    }

    /// Read the player's file (`load` + `applyFrom`).
    fn load(&mut self, tree: &Tree, file: &std::path::Path) {
        let Ok(text) = std::fs::read_to_string(file) else { return };
        let json: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                log::error!("Couldn't parse player advancements in {}: {e}", file.display());
                return;
            }
        };
        let Some(o) = json.as_object() else { return };
        let mut entries: Vec<(usize, Progress)> = Vec::new();
        for (id, v) in o {
            if id == "DataVersion" {
                continue;
            }
            let Some(i) = tree.get(id) else {
                log::warn!("Ignored advancement '{id}' in progress file {} - it doesn't exist anymore?", file.display());
                continue;
            };
            let mut p = Progress::default();
            if let Some(c) = v.get("criteria").and_then(|c| c.as_object()) {
                for (name, date) in c {
                    p.criteria.push((name.clone(), date.as_str().and_then(parse_date)));
                }
            }
            entries.push((i, p));
        }
        // Applied oldest first (`Data.forEach` sorts by first progress date).
        entries.sort_by_key(|(_, p)| p.first_date().unwrap_or(i64::MAX));
        for (i, mut p) in entries {
            p.update(&tree.list[i].requirement_names());
            self.progress.insert(i, p);
            self.changed.insert(i);
            self.roots.insert(tree.root(i));
        }
    }

    /// The progress file (`asData`, Gson's pretty print).
    fn to_json(&self, tree: &Tree) -> String {
        let mut done: Vec<(usize, &Progress)> = self.progress.iter().filter(|(_, p)| p.has_progress()).map(|(i, p)| (*i, p)).collect();
        done.sort_by_key(|e| e.0);
        let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let mut out = String::from("{\n");
        for (i, p) in done {
            let a = &tree.list[i];
            out.push_str(&format!("  {}: {{\n    \"criteria\": {{", q(&a.id)));
            let crits: Vec<String> = p.criteria.iter().filter_map(|(n, d)| d.map(|d| format!("\n      {}: {}", q(n), q(&format_date(d))))).collect();
            out.push_str(&crits.join(","));
            out.push_str(&format!("\n    }},\n    \"done\": {}\n  }},\n", p.is_done(a)));
        }
        out.push_str(&format!("  \"DataVersion\": {}\n}}", crate::data::generated::DATA_VERSION));
        out
    }
}

impl Sim {
    /// A player joined: read their progress, award criteria-less advancements.
    pub(in crate::game::sim) fn adv_join(&mut self, id: i32) {
        self.adv_refresh();
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        let tree = self.cmd.adv.tree.clone();
        let mut pa = PlayerAdv::new(uuid);
        pa.load(&tree, &path(&self.world.dir, &uuid));
        self.cmd.adv.players.insert(id, pa);
        self.adv_automatic(id);
    }

    /// `checkForAutomaticTriggers`: advancements without criteria are awarded on load.
    fn adv_automatic(&mut self, id: i32) {
        let tree = self.cmd.adv.tree.clone();
        for i in 0..tree.list.len() {
            if tree.list[i].criteria.is_empty() {
                self.award(id, i, "");
                self.grant_rewards(id, i);
            }
        }
    }

    /// A player left: save their progress.
    pub(in crate::game::sim) fn adv_leave(&mut self, id: i32) {
        if let Some(pa) = self.cmd.adv.players.remove(&id) {
            let file = path(&self.world.dir, &pa.uuid);
            let text = pa.to_json(&self.cmd.adv.tree);
            tokio::task::spawn_blocking(move || write_file(&file, &text));
        }
    }

    /// Save every online player's progress now.
    pub(in crate::game::sim) fn adv_save_all(&mut self) {
        for pa in self.cmd.adv.players.values() {
            write_file(&path(&self.world.dir, &pa.uuid), &pa.to_json(&self.cmd.adv.tree));
        }
    }

    /// Load the advancements again after a data pack reload (`PlayerAdvancements.reload`:
    /// players' progress is saved and read back against the new set).
    fn adv_refresh(&mut self) {
        if self.cmd.adv.generation == self.cmd.fns.generation {
            return;
        }
        let had_tree = self.cmd.adv.generation != u64::MAX;
        if had_tree {
            self.adv_save_all();
        }
        self.cmd.adv.generation = self.cmd.fns.generation;
        let tree = Arc::new(load_tree(&self.cmd.fns.adv_files));
        self.cmd.adv.tree = tree.clone();
        self.cmd.adv.tick = tick_criteria(&tree);
        if had_tree {
            let ids: Vec<i32> = self.cmd.adv.players.keys().copied().collect();
            for id in ids {
                let Some(uuid) = self.cmd.adv.players.get(&id).map(|p| p.uuid) else { continue };
                let mut pa = PlayerAdv::new(uuid);
                pa.load(&tree, &path(&self.world.dir, &uuid));
                self.cmd.adv.players.insert(id, pa);
                self.adv_automatic(id);
            }
        }
    }

    /// Every tick: send each player what changed (`flushDirty(player, true)`).
    pub(in crate::game::sim) fn tick_advancements(&mut self) {
        self.adv_refresh();
        let ids: Vec<i32> = self.cmd.adv.players.keys().copied().collect();
        for id in ids {
            self.adv_tick_trigger(id);
            self.adv_flush(id, true);
        }
    }

    /// `CriteriaTriggers.TICK.trigger(player)`: a criterion listens while neither it nor
    /// its advancement is done.
    fn adv_tick_trigger(&mut self, id: i32) {
        if self.cmd.adv.tick.is_empty() {
            return;
        }
        let tree = self.cmd.adv.tree.clone();
        let mut due = Vec::new();
        if let Some(pa) = self.cmd.adv.players.get(&id) {
            for (i, name) in &self.cmd.adv.tick {
                let open = match pa.progress.get(i) {
                    Some(p) => !p.is_done(&tree.list[*i]) && !p.crit_done(name),
                    None => true,
                };
                if open {
                    due.push((*i, name.clone()));
                }
            }
        }
        for (i, name) in due {
            self.award(id, i, &name);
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
            // The visibility test starts progress for every advancement of the tab
            // (`getOrStartProgress`), so those that come into view send theirs.
            let mut stack = vec![root];
            while let Some(i) = stack.pop() {
                pa.start(&tree, i);
                stack.extend(tree.list[i].children.iter().copied());
            }
            let progress = &pa.progress;
            let done = |i: usize| progress.get(&i).is_some_and(|p| p.is_done(&tree.list[i]));
            let mut changes = Vec::new();
            tree.visibility(root, &done, &mut |i, v| changes.push((i, v)));
            for (i, v) in changes {
                if v {
                    if pa.visible.insert(i) {
                        added.push(i);
                        if pa.progress.contains_key(&i) {
                            pa.changed.insert(i);
                        }
                    }
                } else if pa.visible.remove(&i) {
                    removed.push(tree.list[i].id.clone());
                }
            }
        }
        let mut progress = Vec::new();
        for i in std::mem::take(&mut pa.changed) {
            if pa.visible.contains(&i) {
                if let Some(p) = pa.progress.get(&i) {
                    progress.push((tree.list[i].id.clone(), p.criteria.clone()));
                }
            }
        }
        let reset = pa.first;
        pa.first = false;
        if progress.is_empty() && added.is_empty() && removed.is_empty() {
            return;
        }
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Advancements { reset, tree, added, removed, progress, show })));
        }
    }

    /// `award`: grant one criterion; rewards and the chat announcement when that finishes
    /// the advancement. False if the criterion was already done (or unknown).
    pub(in crate::game::sim) fn award(&mut self, id: i32, i: usize, criterion: &str) -> bool {
        let tree = self.cmd.adv.tree.clone();
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return false };
        let root = tree.root(i);
        let p = pa.start(&tree, i);
        let was_done = p.is_done(&tree.list[i]);
        let mut result = false;
        let mut finished = false;
        if let Some(c) = p.criteria.iter_mut().find(|c| c.0 == criterion && c.1.is_none()) {
            c.1 = Some(now_ms());
            result = true;
            finished = !was_done && p.is_done(&tree.list[i]);
            pa.changed.insert(i);
        }
        if finished {
            pa.roots.insert(root);
            self.grant_rewards(id, i);
            if let Some(d) = &tree.list[i].display {
                if d.announce && self.rules.bool("show_advancement_messages") {
                    let name = self.display_name(id);
                    let msg = Text::tr(&format!("chat.type.advancement.{}", d.frame.name()), vec![name, tree.list[i].name.clone()]);
                    self.broadcast_message(msg);
                }
            }
        }
        result
    }

    /// `revoke`: take one criterion away. False if it was not done.
    pub(in crate::game::sim) fn revoke(&mut self, id: i32, i: usize, criterion: &str) -> bool {
        let tree = self.cmd.adv.tree.clone();
        let Some(pa) = self.cmd.adv.players.get_mut(&id) else { return false };
        let root = tree.root(i);
        let p = pa.start(&tree, i);
        let was_done = p.is_done(&tree.list[i]);
        let mut result = false;
        if let Some(c) = p.criteria.iter_mut().find(|c| c.0 == criterion && c.1.is_some()) {
            c.1 = None;
            result = true;
        }
        let now_done = p.is_done(&tree.list[i]);
        if result {
            pa.changed.insert(i);
        }
        if was_done && !now_done {
            pa.roots.insert(root);
        }
        result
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
            let ctx = crate::game::loot::Ctx { origin: Some(pos), ..Default::default() };
            for stack in crate::game::loot::roll(table, &ctx) {
                let Some(p) = self.players.get_mut(&id) else { return };
                let left = p.inv.add(stack);
                if left.is_empty() {
                    let pitch = ((fastrand::f32() - fastrand::f32()) * 0.7 + 1.0) * 2.0;
                    self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.item.pickup", bedrock: "random.pop", pos, volume: 0.2, pitch });
                } else {
                    let eye = [pos[0], pos[1] + 1.32, pos[2]];
                    self.spawn_entity(eye, [0.0; 3], Body::Item { stack: left, pickup_delay: 0 });
                }
            }
        }
        if !r.recipes.is_empty() {
            let book = crate::game::recipe::recipes();
            let list: Vec<u16> = r.recipes.iter().filter_map(|k| book.by_key.get(k.as_str()).or_else(|| book.by_key.get(k.trim_start_matches("minecraft:"))).copied()).collect();
            if let Some(p) = self.players.get_mut(&id) {
                let changed = p.book.add(&list);
                if !changed.is_empty() {
                    p.send(Event::RecipesUnlocked(changed));
                }
            }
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
            let all: Vec<usize> = (0..tree.list.len()).collect();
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
                let changed = if grant {
                    let remaining: Vec<String> = match self.cmd.adv.players.get_mut(&id) {
                        Some(pa) => {
                            let p = pa.start(&tree, i);
                            if p.is_done(&tree.list[i]) { Vec::new() } else { p.criteria.iter().filter(|c| c.1.is_none()).map(|c| c.0.clone()).collect() }
                        }
                        None => Vec::new(),
                    };
                    let any = !remaining.is_empty();
                    for c in remaining {
                        self.award(id, i, &c);
                    }
                    any
                } else {
                    let completed: Vec<String> = match self.cmd.adv.players.get_mut(&id) {
                        Some(pa) => pa.start(&tree, i).criteria.iter().filter(|c| c.1.is_some()).map(|c| c.0.clone()).collect(),
                        None => Vec::new(),
                    };
                    let any = !completed.is_empty();
                    for c in completed {
                        self.revoke(id, i, &c);
                    }
                    any
                };
                if changed {
                    n += 1;
                }
            }
            if !show {
                self.adv_flush(id, false);
            }
            tr.track(id, n);
        }
        let key = if grant { "grant" } else { "revoke" };
        if list.len() == 1 {
            let name = tree.list[list[0]].name.clone();
            if tr.total() == 0 {
                return Err(if targets.len() == 1 {
                    CmdError::tr(&format!("commands.advancement.{key}.one.to.one.failure"), vec![name, self.display_name(targets[0])])
                } else {
                    CmdError::tr(&format!("commands.advancement.{key}.one.to.many.failure"), vec![name, t(targets.len())])
                });
            }
            let n2 = name.clone();
            self.respond(src, &tr, true, true, None, |p, _| Text::tr(&format!("commands.advancement.{key}.one.to.one.success"), vec![name.clone(), p]), |c, _| Text::tr(&format!("commands.advancement.{key}.one.to.many.success"), vec![n2.clone(), t(c)]))
        } else {
            let count = list.len();
            if tr.total() == 0 {
                return Err(if targets.len() == 1 {
                    CmdError::tr(&format!("commands.advancement.{key}.many.to.one.failure"), vec![t(count), self.display_name(targets[0])])
                } else {
                    CmdError::tr(&format!("commands.advancement.{key}.many.to.many.failure"), vec![t(count), t(targets.len())])
                });
            }
            self.respond(src, &tr, true, true, None, |p, _| Text::tr(&format!("commands.advancement.{key}.many.to.one.success"), vec![t(count), p]), |c, _| Text::tr(&format!("commands.advancement.{key}.many.to.many.success"), vec![t(count), t(c)]))
        }
    }

    /// Grant or revoke one criterion (`performCriterion`).
    fn adv_perform_criterion(&mut self, src: &Source, targets: &[i32], grant: bool, i: usize, criterion: &str) -> CResult<i32> {
        let tree = self.cmd.adv.tree.clone();
        let name = tree.list[i].name.clone();
        if !tree.list[i].has_criterion(criterion) {
            return Err(CmdError::tr("commands.advancement.criterionNotFound", vec![name, t(criterion)]));
        }
        let mut tr = Tracker::new();
        for &id in targets {
            let ok = if grant { self.award(id, i, criterion) } else { self.revoke(id, i, criterion) };
            tr.track(id, ok as i32);
        }
        let key = if grant { "grant" } else { "revoke" };
        if tr.total() == 0 {
            return Err(if targets.len() == 1 {
                CmdError::tr(&format!("commands.advancement.{key}.criterion.to.one.failure"), vec![t(criterion), name, self.display_name(targets[0])])
            } else {
                CmdError::tr(&format!("commands.advancement.{key}.criterion.to.many.failure"), vec![t(criterion), name, t(targets.len())])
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

fn write_file(path: &std::path::Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if let Err(e) = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)) {
        log::error!("Couldn't save player advancements to {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        let ms = 1_797_729_312_000;
        let s = format_date(ms);
        assert_eq!(parse_date(&s), Some(ms));
        assert_eq!(parse_date("2026-12-20 04:35:12 -0500"), parse_date("2026-12-20 09:35:12 +0000"));
    }

    #[test]
    fn vanilla_advancements_load() {
        let t = load_tree(&BTreeMap::new());
        assert_eq!(t.list.len(), 1919);
        let root = t.get("minecraft:story/root").unwrap();
        assert!(t.list[root].display.is_some());
        let mine = t.get("minecraft:story/mine_stone").unwrap();
        assert_eq!(t.list[mine].parent, Some(root));
        assert_eq!(t.list[root].x, 0.0);
    }
}
