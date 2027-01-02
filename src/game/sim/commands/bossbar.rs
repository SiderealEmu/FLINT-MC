//! Custom boss bars (`/bossbar`, vanilla `CustomBossEvents`), saved in
//! `data/minecraft/custom_boss_events.dat`.

use super::command_out::{BossOp, CmdEvent};
use super::*;
use crate::nbt::{Compound, Tag};
use std::path::{Path, PathBuf};

pub(in crate::game::sim) const COLORS: [&str; 7] = ["pink", "blue", "red", "green", "yellow", "purple", "white"];
/// The chat colour each bar colour shows its name in.
const COLOR_TEXT: [&str; 7] = ["red", "blue", "dark_red", "green", "yellow", "dark_blue", "white"];
pub(in crate::game::sim) const STYLES: [&str; 5] = ["progress", "notched_6", "notched_10", "notched_12", "notched_20"];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bar {
    pub id: String,
    /// The client's handle for the bar (new each run, like vanilla).
    pub uuid: Uuid,
    pub name: Text,
    pub visible: bool,
    pub value: i32,
    pub max: i32,
    pub color: u8,
    pub style: u8,
    pub darken: bool,
    pub music: bool,
    pub fog: bool,
    /// Who sees it (kept while they are offline).
    pub players: Vec<Uuid>,
}

impl Bar {
    fn new(id: &str, name: Text) -> Bar {
        Bar { id: id.to_string(), uuid: crate::game::ids::new_uuid(), name, visible: true, value: 0, max: 100, color: 6, style: 0, darken: false, music: false, fog: false, players: Vec::new() }
    }
    pub fn progress(&self) -> f32 {
        (self.value as f32 / self.max as f32).clamp(0.0, 1.0)
    }
    pub fn flags(&self) -> u8 {
        self.darken as u8 | (self.music as u8) << 1 | (self.fog as u8) << 2
    }
    /// `[Name]` in the bar's colour (vanilla `CustomBossEvent.getDisplayName`).
    fn display(&self) -> Text {
        Text::tr("chat.square_brackets", vec![self.name.clone()]).color(COLOR_TEXT[self.color as usize]).hover(Text::plain(self.id.clone())).insertion(&self.id)
    }
    fn add_op(&self) -> BossOp {
        BossOp::Add { name: self.name.clone(), progress: self.progress(), color: self.color, style: self.style, flags: self.flags() }
    }
}

#[derive(Default)]
pub(in crate::game::sim) struct Bars {
    pub bars: Vec<Bar>,
    path: PathBuf,
    dirty: bool,
}

impl Bars {
    pub fn load(dir: &Path) -> Bars {
        let mut b = Bars { path: dir.join("data/minecraft/custom_boss_events.dat"), ..Default::default() };
        let Ok(root) = crate::world::read_gzip_nbt(&b.path) else { return b };
        let Some(data) = root.compound("data") else { return b };
        for (id, v) in &data.0 {
            let Tag::Compound(c) = v else { continue };
            let mut bar = Bar::new(id, c.get("Name").map(|t| Text(t.clone())).unwrap_or_default());
            bar.visible = c.flag("Visible");
            bar.value = c.int("Value").unwrap_or(0) as i32;
            bar.max = c.int("Max").unwrap_or(100) as i32;
            bar.color = c.str("Color").and_then(|s| COLORS.iter().position(|x| *x == s)).unwrap_or(6) as u8;
            bar.style = c.str("Overlay").and_then(|s| STYLES.iter().position(|x| *x == s)).unwrap_or(0) as u8;
            bar.darken = c.flag("DarkenScreen");
            bar.music = c.flag("PlayBossMusic");
            bar.fog = c.flag("CreateWorldFog");
            if let Some(list) = c.list("Players") {
                bar.players = list.iter().filter_map(|t| if let Tag::IntArray(a) = t { select::ints_uuid(a) } else { None }).collect();
            }
            b.bars.push(bar);
        }
        b.settle();
        b
    }

    /// In the order of vanilla's `HashMap` of ids (`Identifier.hashCode`): bars are listed
    /// and shown to players who join in it.
    fn settle(&mut self) {
        use crate::nbt::{java_hash_sort, java_string_hash, java_table_size};
        let cap = java_table_size(self.bars.len());
        java_hash_sort(&mut self.bars, cap, |b| {
            let (space, path) = b.id.split_once(':').unwrap_or(("minecraft", &b.id));
            java_string_hash(space).wrapping_mul(31).wrapping_add(java_string_hash(path))
        });
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut data = Compound::new();
        for bar in &self.bars {
            let mut c = Compound::new();
            c.insert("Name", bar.name.0.clone());
            if bar.visible {
                c.insert("Visible", Tag::Byte(1));
            }
            if bar.value != 0 {
                c.insert("Value", Tag::Int(bar.value));
            }
            if bar.max != 100 {
                c.insert("Max", Tag::Int(bar.max));
            }
            if bar.color != 6 {
                c.insert("Color", Tag::String(COLORS[bar.color as usize].into()));
            }
            if bar.style != 0 {
                c.insert("Overlay", Tag::String(STYLES[bar.style as usize].into()));
            }
            for (k, v) in [("DarkenScreen", bar.darken), ("PlayBossMusic", bar.music), ("CreateWorldFog", bar.fog)] {
                if v {
                    c.insert(k, Tag::Byte(1));
                }
            }
            if !bar.players.is_empty() {
                c.insert("Players", Tag::List(11, bar.players.iter().map(|u| Tag::IntArray(select::uuid_ints(*u))).collect()));
            }
            data.insert(bar.id.clone(), Tag::Compound(c));
        }
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(data));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Bar> {
        self.bars.iter().find(|b| b.id == id)
    }
}

impl Sim {
    /// Online players a bar shows to.
    fn bar_viewers(&self, bar: &Bar) -> Vec<i32> {
        let mut ids: Vec<i32> = self.players.all().filter(|p| bar.players.contains(&p.snap.uuid)).map(|p| p.snap.id).collect();
        ids.sort_unstable(); // (vanilla: a set of entities)
        ids
    }

    fn bar_send(&self, bar: &Bar, op: BossOp) {
        if !bar.visible || bar.players.is_empty() {
            return;
        }
        let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: bar.uuid, op })));
        for id in self.bar_viewers(bar) {
            if let Some(p) = self.players.get(&id) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// The bars are like this now, as the lead has them. The players here hear what is new.
    pub(in crate::game::sim) fn bars_are(&mut self, new: &[Bar]) {
        let old = std::mem::replace(&mut self.cmd.bars.bars, new.to_vec());
        let sees = |b: Option<&Bar>, who: &Uuid| b.is_some_and(|b| b.visible && b.players.contains(who));
        let mut ids: Vec<Uuid> = old.iter().chain(new).map(|b| b.uuid).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let (was, is) = (old.iter().find(|b| b.uuid == id), new.iter().find(|b| b.uuid == id));
            if was == is {
                continue;
            }
            for p in self.players.all() {
                let ops = match (was, is, sees(was, &p.snap.uuid), sees(is, &p.snap.uuid)) {
                    (_, Some(b), false, true) => vec![b.add_op()],
                    (_, _, true, false) => vec![BossOp::Remove],
                    (Some(a), Some(b), true, true) => [
                        (a.progress() != b.progress()).then(|| BossOp::Progress(b.progress())),
                        (a.name != b.name).then(|| BossOp::Name(b.name.clone())),
                        ((a.color, a.style) != (b.color, b.style)).then_some(BossOp::Style { color: b.color, style: b.style }),
                        (a.flags() != b.flags()).then(|| BossOp::Flags(b.flags())),
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                    _ => continue,
                };
                ops.into_iter().for_each(|op| p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: id, op }))));
            }
        }
    }

    /// Boss bars a joining player was on.
    pub(in crate::game::sim) fn bossbar_sync(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        for bar in self.cmd.bars.bars.iter().filter(|b| b.visible && b.players.contains(&p.snap.uuid)) {
            p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: bar.uuid, op: bar.add_op() })));
        }
    }

    /// `execute store ... bossbar <id> value|max`.
    pub(in crate::game::sim) fn store_bossbar(&mut self, id: &str, max: bool, v: i32) {
        if let Some(i) = self.cmd.bars.bars.iter().position(|b| b.id == id) {
            self.bar_number(i, max, v);
        }
    }

    /// Another value or maximum. False if it is the one it has.
    fn bar_number(&mut self, i: usize, max: bool, v: i32) -> bool {
        let bars = &mut self.cmd.bars;
        let bar = &mut bars.bars[i];
        let before = bar.progress();
        if std::mem::replace(if max { &mut bar.max } else { &mut bar.value }, v) == v {
            return false;
        }
        bars.dirty = true;
        let bar = &self.cmd.bars.bars[i];
        if bar.progress() != before {
            self.bar_send(bar, BossOp::Progress(bar.progress()));
        }
        true
    }

    pub(super) fn bar_arg(&self, a: &Args) -> CResult<usize> {
        let id = a.str("id").unwrap_or("");
        self.cmd.bars.bars.iter().position(|b| b.id == id).ok_or_else(|| CmdError::tr("commands.bossbar.unknown", vec![t(id)]))
    }

    pub(super) fn cmd_bossbar(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        match p.get(1).copied().unwrap_or("") {
            "list" => {
                let names: Vec<Text> = self.cmd.bars.bars.iter().map(Bar::display).collect();
                let n = names.len() as i32;
                if n == 0 {
                    ok!(self, src, Text::key("commands.bossbar.list.bars.none"), false);
                } else {
                    ok!(self, src, Text::tr("commands.bossbar.list.bars.some", vec![t(n), Text::list(names)]), false);
                }
                Ok(n)
            }
            "add" => {
                let id = a.str("id").unwrap_or("").to_string();
                if self.cmd.bars.get(&id).is_some() {
                    return Err(CmdError::tr("commands.bossbar.create.failed", vec![t(&id)]));
                }
                let name = self.resolve_text(a.text("name").unwrap_or(&Text::empty()), src, src.entity, 0)?;
                let bar = Bar::new(&id, name);
                let msg = Text::tr("commands.bossbar.create.success", vec![bar.display()]);
                self.cmd.bars.bars.push(bar);
                self.cmd.bars.settle();
                self.cmd.bars.dirty = true;
                ok!(self, src, msg, true);
                Ok(self.cmd.bars.bars.len() as i32)
            }
            "remove" => {
                let i = self.bar_arg(a)?;
                let bar = self.cmd.bars.bars.remove(i);
                self.bar_send(&bar, BossOp::Remove);
                self.cmd.bars.dirty = true;
                ok!(self, src, Text::tr("commands.bossbar.remove.success", vec![bar.display()]), true);
                Ok(self.cmd.bars.bars.len() as i32)
            }
            "get" => {
                let bar = &self.cmd.bars.bars[self.bar_arg(a)?];
                let d = if src.silent { Text::empty() } else { bar.display() };
                match p.get(3).copied().unwrap_or("") {
                    "value" => {
                        let value = bar.value;
                        ok!(self, src, Text::tr("commands.bossbar.get.value", vec![d, t(value)]), true);
                        Ok(value)
                    }
                    "max" => {
                        let max = bar.max;
                        ok!(self, src, Text::tr("commands.bossbar.get.max", vec![d, t(max)]), true);
                        Ok(max)
                    }
                    "visible" => {
                        let visible = bar.visible;
                        let key = if visible { "commands.bossbar.get.visible.visible" } else { "commands.bossbar.get.visible.hidden" };
                        ok!(self, src, Text::tr(key, vec![d]), true);
                        Ok(visible as i32)
                    }
                    _ => {
                        let viewers = self.bar_viewers(bar);
                        if viewers.is_empty() {
                            ok!(self, src, Text::tr("commands.bossbar.get.players.none", vec![d]), true);
                        } else {
                            let names = viewers.iter().map(|&id| self.display_name(id)).collect();
                            ok!(self, src, Text::tr("commands.bossbar.get.players.some", vec![d, t(viewers.len()), Text::list(names)]), true);
                        }
                        Ok(viewers.len() as i32)
                    }
                }
            }
            "set" => self.bossbar_set(a, &p, src),
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    fn bossbar_set(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        let i = self.bar_arg(a)?;
        let what = p.get(3).copied().unwrap_or("");
        if let "value" | "max" = what {
            let v = a.int(what).unwrap_or(0);
            let max = what == "max";
            if !self.bar_number(i, max, v) {
                return Err(CmdError::key(if max { "commands.bossbar.set.max.unchanged" } else { "commands.bossbar.set.value.unchanged" }));
            }
            let key = if max { "commands.bossbar.set.max.success" } else { "commands.bossbar.set.value.success" };
            ok!(self, src, Text::tr(key, vec![self.cmd.bars.bars[i].display(), t(v)]), true);
            return Ok(v);
        }
        let bar = self.cmd.bars.bars[i].clone();
        let mut new = bar.clone();
        let (key, result) = match what {
            "name" => {
                new.name = self.resolve_text(a.text("name").unwrap_or(&Text::empty()), src, src.entity, 0)?;
                if new.name == bar.name {
                    return Err(CmdError::key("commands.bossbar.set.name.unchanged"));
                }
                self.bar_send(&new, BossOp::Name(new.name.clone()));
                ("commands.bossbar.set.name.success", 0)
            }
            "color" => {
                new.color = COLORS.iter().position(|c| p.get(4) == Some(c)).unwrap_or(6) as u8;
                if new.color == bar.color {
                    return Err(CmdError::key("commands.bossbar.set.color.unchanged"));
                }
                self.bar_send(&new, BossOp::Style { color: new.color, style: new.style });
                ("commands.bossbar.set.color.success", 0)
            }
            "style" => {
                new.style = STYLES.iter().position(|s| p.get(4) == Some(s)).unwrap_or(0) as u8;
                if new.style == bar.style {
                    return Err(CmdError::key("commands.bossbar.set.style.unchanged"));
                }
                self.bar_send(&new, BossOp::Style { color: new.color, style: new.style });
                ("commands.bossbar.set.style.success", 0)
            }
            "visible" => {
                let v = a.bool("visible").unwrap_or(true);
                if v == bar.visible {
                    return Err(CmdError::key(if v { "commands.bossbar.set.visibility.unchanged.visible" } else { "commands.bossbar.set.visibility.unchanged.hidden" }));
                }
                new.visible = true;
                self.bar_send(&new, if v { new.add_op() } else { BossOp::Remove });
                new.visible = v;
                (if v { "commands.bossbar.set.visible.success.visible" } else { "commands.bossbar.set.visible.success.hidden" }, 0)
            }
            _ => {
                let targets = if a.has("targets") { self.arg_players_opt(a, "targets", src)? } else { Vec::new() };
                let uuids: Vec<Uuid> = targets.iter().filter_map(|id| self.players.get(id)).map(|p| p.snap.uuid).collect();
                let removed: Vec<Uuid> = bar.players.iter().filter(|u| !uuids.contains(u)).copied().collect();
                let added: Vec<Uuid> = uuids.iter().filter(|u| !bar.players.contains(u)).copied().collect();
                if removed.is_empty() && added.is_empty() {
                    return Err(CmdError::key("commands.bossbar.set.players.unchanged"));
                }
                if bar.visible {
                    let ev = |op| Arc::new(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: bar.uuid, op })));
                    for p in self.players.all() {
                        if removed.contains(&p.snap.uuid) {
                            let _ = p.tx.send(ev(BossOp::Remove));
                        } else if added.contains(&p.snap.uuid) {
                            let _ = p.tx.send(ev(bar.add_op()));
                        }
                    }
                }
                new.players.retain(|u| !removed.contains(u));
                new.players.extend(added);
                self.cmd.bars.bars[i] = new.clone();
                self.cmd.bars.dirty = true;
                let viewers = self.bar_viewers(&new);
                if viewers.is_empty() {
                    ok!(self, src, Text::tr("commands.bossbar.set.players.success.none", vec![new.display()]), true);
                } else {
                    let names = targets.iter().map(|&id| self.display_name(id)).collect();
                    ok!(self, src, Text::tr("commands.bossbar.set.players.success.some", vec![new.display(), t(targets.len()), Text::list(names)]), true);
                }
                return Ok(viewers.len() as i32);
            }
        };
        self.cmd.bars.bars[i] = new.clone();
        self.cmd.bars.dirty = true;
        ok!(self, src, Text::tr(key, vec![new.display()]), true);
        Ok(result)
    }
}
