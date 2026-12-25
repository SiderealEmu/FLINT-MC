//! The world border of each dimension (vanilla `WorldBorder`, saved as
//! `data/minecraft/world_border.dat` in the dimension's folder) and `/worldborder`. What its
//! edges stop is in world/border.rs.

use super::*;
use crate::game::command_out::BorderOp;
use crate::nbt::{Compound, Tag};
use crate::world::border::Edges;
use crate::world::dim::Dim;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_SIZE: f64 = 5.999997E7_f32 as f64;
const MAX_CENTER: f64 = 2.9999984E7;
pub(super) const ABSOLUTE_MAX: i32 = 29_999_984;

/// A size change in progress (vanilla `MovingBorderExtent`).
#[derive(Clone, Copy)]
struct Lerp {
    from: f64,
    to: f64,
    duration: f64,
    /// Ticks left.
    progress: i64,
    /// The size a tick ago: where the edges still are for everything the server does.
    before: f64,
}

#[derive(Clone)]
pub(in crate::game::sim) struct Border {
    pub center: [f64; 2],
    pub damage_per_block: f64,
    pub safe_zone: f64,
    pub warning_time: i32,
    pub warning_blocks: i32,
    size: f64,
    lerp: Option<Lerp>,
    /// The dimension's folder.
    dir: PathBuf,
    dirty: bool,
    /// How far from 0 the border's edges may be (vanilla `absoluteMaxSize`, server.properties
    /// max-world-size).
    pub max: i32,
}

impl Border {
    fn load(world: &Path, d: Dim, max: i32) -> Border {
        let dir = d.folder(world);
        let read = |dir: &Path| crate::world::read_gzip_nbt(&dir.join("data/minecraft/world_border.dat"));
        // (Worlds of older Flint versions have the Overworld's next to level.dat.)
        let saved = read(&dir).or_else(|e| if d == Dim::Overworld { read(world) } else { Err(e) });
        let mut b = Border { center: [0.0; 2], damage_per_block: 0.2, safe_zone: 5.0, warning_time: 300, warning_blocks: 5, size: MAX_SIZE, lerp: None, dir, dirty: false, max };
        let Ok(root) = saved else { return b };
        let Some(d) = root.compound("data") else { return b };
        let f = |k: &str, def: f64| d.float(k).unwrap_or(def);
        b.center = [f("center_x", 0.0).clamp(-MAX_CENTER, MAX_CENTER), f("center_z", 0.0).clamp(-MAX_CENTER, MAX_CENTER)];
        b.damage_per_block = f("damage_per_block", 0.2);
        b.safe_zone = f("safe_zone", 5.0);
        b.warning_blocks = d.int("warning_blocks").unwrap_or(5) as i32;
        b.warning_time = d.int("warning_time").unwrap_or(300) as i32;
        b.size = f("size", MAX_SIZE);
        let lerp_time = d.long("lerp_time").unwrap_or(0);
        if lerp_time > 0 {
            b.lerp_between(b.size, f("lerp_target", b.size), lerp_time);
        }
        b
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut d = Compound::new();
        d.insert("center_x", Tag::Double(self.center[0]));
        d.insert("center_z", Tag::Double(self.center[1]));
        d.insert("damage_per_block", Tag::Double(self.damage_per_block));
        d.insert("safe_zone", Tag::Double(self.safe_zone));
        d.insert("warning_blocks", Tag::Int(self.warning_blocks));
        d.insert("warning_time", Tag::Int(self.warning_time));
        d.insert("size", Tag::Double(self.size));
        d.insert("lerp_time", Tag::Long(self.lerp_time()));
        d.insert("lerp_target", Tag::Double(self.lerp_target()));
        match crate::world::write_saved_data(&self.dir, "world_border", d) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save the world border in {}: {e}", self.dir.display()),
        }
    }

    pub fn size(&self) -> f64 {
        self.size
    }
    pub fn lerp_time(&self) -> i64 {
        self.lerp.map_or(0, |l| l.progress)
    }
    pub fn lerp_target(&self) -> f64 {
        self.lerp.map_or(self.size, |l| l.to)
    }

    fn lerp_between(&mut self, from: f64, to: f64, ticks: i64) {
        if from == to {
            self.size = to;
            self.lerp = None;
        } else {
            let mut l = Lerp { from, to, duration: ticks as f64, progress: ticks, before: from };
            self.size = Self::lerp_size(&l);
            l.before = self.size;
            self.lerp = Some(l);
        }
        self.dirty = true;
    }

    fn lerp_size(l: &Lerp) -> f64 {
        let t = (l.duration - l.progress as f64) / l.duration;
        if t < 1.0 { l.from + t * (l.to - l.from) } else { l.to }
    }

    /// One tick of a moving border.
    fn tick(&mut self) {
        if let Some(mut l) = self.lerp {
            l.progress -= 1;
            l.before = self.size;
            self.size = Self::lerp_size(&l);
            self.lerp = if l.progress <= 0 { None } else { Some(l) };
            if self.lerp.is_none() {
                self.size = l.to;
            }
            self.dirty = true;
        }
    }

    /// Where it is now for everything the server does (`getMinX(0)` and its like).
    pub fn edges(&self) -> Edges {
        let m = self.max as f64;
        let h = self.lerp.map_or(self.size, |l| l.before) / 2.0;
        Edges { min: self.center.map(|c| (c - h).clamp(-m, m)), max: self.center.map(|c| (c + h).clamp(-m, m)) }
    }

    fn init_op(&self, own: bool) -> BorderOp {
        BorderOp::Init {
            center: self.center,
            old: self.size,
            new: self.lerp_target(),
            lerp: self.lerp_time(),
            max: self.max,
            warning_blocks: self.warning_blocks,
            warning_time: self.warning_time,
            own: own.then(|| self.edges()),
        }
    }

    /// What plugins are told of it.
    fn shape(&self) -> Shape {
        Shape {
            center: self.center,
            size: self.size,
            moves: self.lerp.map(|l| (l.to, l.progress)),
            warning_blocks: self.warning_blocks,
            warning_time: self.warning_time,
            safe_zone: self.safe_zone,
            damage_per_block: self.damage_per_block,
        }
    }

    fn take_shape(&mut self, s: &Shape) {
        self.center = s.center;
        (self.warning_blocks, self.warning_time) = (s.warning_blocks, s.warning_time);
        (self.safe_zone, self.damage_per_block) = (s.safe_zone, s.damage_per_block);
        match s.moves.filter(|(_, ticks)| *ticks > 0) {
            Some((to, ticks)) => self.lerp_between(s.size, to, ticks),
            None => {
                let to = s.moves.map_or(s.size, |(to, _)| to);
                self.lerp_between(to, to, 0);
            }
        }
    }
}

/// All there is to say of a border, at once: what plugins read and set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::game::sim) struct Shape {
    pub center: [f64; 2],
    pub size: f64,
    /// The size it goes to, and in how many ticks.
    pub moves: Option<(f64, i64)>,
    pub warning_blocks: i32,
    pub warning_time: i32,
    pub safe_zone: f64,
    pub damage_per_block: f64,
}

/// Java's `String.format("%.Nf", v)`, which rounds a half up (Rust: to the even digit).
fn java_fixed(v: f64, places: usize) -> String {
    let shown = format!("{:?}", v.abs());
    let Some((whole, part)) = shown.split_once('.').filter(|(_, p)| p.len() > places && p.bytes().all(|b| b.is_ascii_digit())) else {
        return format!("{v:.places$}");
    };
    let up = part.as_bytes()[places] >= b'5';
    let Ok(digits) = format!("{whole}{}", &part[..places]).parse::<u128>() else { return format!("{v:.places$}") };
    let mut out = format!("{:0>1$}", digits + up as u128, places + 1);
    if places > 0 {
        out.insert(out.len() - places, '.');
    }
    if v.is_sign_negative() { format!("-{out}") } else { out }
}

/// The border of every dimension, and those that plugins gave single players for themselves:
/// each holds in one dimension, in place of that dimension's.
pub(in crate::game::sim) struct Borders(Vec<Border>, BTreeMap<i32, (Dim, Border)>);

impl Borders {
    pub fn load(world: &Path, max: i32) -> Borders {
        Borders(Dim::every().map(|d| Border::load(world, d, max.clamp(1, ABSOLUTE_MAX))).collect(), BTreeMap::new())
    }

    pub fn save(&mut self) {
        self.0.iter_mut().for_each(Border::save);
    }

    /// Another dimension has this one's place: its border is its own.
    pub fn renew(&mut self, world: &Path, d: Dim) {
        let b = &mut self.0[d.index()];
        *b = Border::load(world, d, b.max);
    }

    /// Dimension `to` gets the border `from` has.
    pub fn copy(&mut self, from: Dim, to: Dim) {
        let b = self.0[from.index()].clone();
        let dir = std::mem::take(&mut self.0[to.index()].dir);
        self.0[to.index()] = Border { dir, dirty: true, ..b };
    }

    pub fn of(&self, d: Dim) -> &Border {
        &self.0[d.index()]
    }

    /// The border player `id` has for themself in dimension `d`.
    pub fn own(&self, id: i32, d: Dim) -> Option<&Border> {
        self.1.get(&id).filter(|(of, _)| *of == d).map(|(_, b)| b)
    }

    pub fn none_own(&self) -> bool {
        self.1.is_empty()
    }

    /// A player left.
    pub fn forget(&mut self, id: i32) {
        self.1.remove(&id);
    }
}

impl Sim {
    /// Tells everything in dimension `d` where its border is now.
    pub(in crate::game::sim) fn border_moved(&self, d: Dim) {
        self.worlds.overworld.set_border(d, self.cmd.borders.of(d).edges());
    }

    fn border_send(&self, d: Dim, op: BorderOp) {
        let ev = Arc::new(Event::Cmd(Arc::new(command_out::CmdEvent::Border(op))));
        for p in self.players.all().filter(|p| p.snap.dim == d && self.cmd.borders.own(p.snap.id, d).is_none()) {
            let _ = p.tx.send(ev.clone());
        }
    }

    /// The border of the dimension a player comes into, as they first see it.
    pub(in crate::game::sim) fn border_sync(&self, id: i32) {
        if let Some(p) = self.players.get(&id) {
            p.send(self.border_event(id, p.snap.dim));
        }
    }

    /// The border player `id` has in dimension `d`, whole.
    pub(in crate::game::sim) fn border_event(&self, id: i32, d: Dim) -> Event {
        let own = self.cmd.borders.own(id, d);
        Event::Cmd(Arc::new(command_out::CmdEvent::Border(own.unwrap_or_else(|| self.cmd.borders.of(d)).init_op(own.is_some()))))
    }

    /// Where the land ends for player `id` in the dimension at hand.
    pub(in crate::game::sim) fn border_for(&self, id: i32) -> Edges {
        if self.knows().is_some_and(|s| s.common_borders) {
            return self.world.border();
        }
        self.cmd.borders.own(id, self.dim()).map_or_else(|| self.world.border(), Border::edges)
    }

    /// The border of dimension `d`, for plugins.
    pub(in crate::game::sim) fn border_shape(&self, d: Dim) -> Shape {
        self.cmd.borders.of(d).shape()
    }

    pub(in crate::game::sim) fn set_border_shape(&mut self, d: Dim, to: &Shape) {
        self.cmd.borders.0[d.index()].take_shape(to);
        self.border_moved(d);
        self.border_send(d, self.cmd.borders.of(d).init_op(false));
    }

    /// The border player `id` has for themself where they are.
    pub(in crate::game::sim) fn own_border_shape(&self, id: i32) -> Option<Shape> {
        self.cmd.borders.own(id, self.players.get(&id)?.snap.dim).map(Border::shape)
    }

    /// Give player `id` a border of their own where they are, or take it away.
    pub(in crate::game::sim) fn set_own_border(&mut self, id: i32, to: Option<&Shape>) {
        let Some(d) = self.players.get(&id).map(|p| p.snap.dim) else { return };
        match to {
            Some(to) => {
                let mut b = self.cmd.borders.of(d).clone();
                b.take_shape(to);
                self.cmd.borders.1.insert(id, (d, b));
            }
            None => self.cmd.borders.forget(id),
        }
        self.border_sync(id);
    }

    /// The plugins stop: everybody has the dimensions' borders again.
    pub(in crate::game::sim) fn end_own_borders(&mut self) {
        for id in std::mem::take(&mut self.cmd.borders.1).into_keys() {
            self.border_sync(id);
        }
    }

    /// Every border moves on, also in dimensions where nobody is.
    pub(in crate::game::sim) fn tick_borders(&mut self) {
        for d in Dim::every() {
            let b = &mut self.cmd.borders.0[d.index()];
            if b.lerp.is_some() {
                b.tick();
                self.border_moved(d);
            }
        }
        for (id, (d, b)) in &mut self.cmd.borders.1 {
            if b.lerp.is_some() {
                b.tick();
                if let Some(p) = self.players.get(id).filter(|p| p.snap.dim == *d && p.snap.edition == Edition::Bedrock) {
                    p.send(Event::Cmd(Arc::new(command_out::CmdEvent::Border(BorderOp::Own(b.edges())))));
                }
            }
        }
    }

    /// The harm player `id` with this box takes from being past the border's safe zone
    /// (`LivingEntity.baseTick`).
    pub(in crate::game::sim) fn border_harm(&self, id: i32, x: f64, z: f64, body: &crate::game::physics::Aabb) -> Option<f32> {
        let edges = self.border_for(id);
        if edges.contains_box(body) {
            return None;
        }
        let b = self.cmd.borders.own(id, self.dim()).unwrap_or_else(|| self.cmd.borders.of(self.dim()));
        let past = -(edges.distance(x, z) + b.safe_zone);
        (past > 0.0 && b.damage_per_block > 0.0).then(|| ((past * b.damage_per_block).floor() as i32).max(1) as f32)
    }

    /// A client moves its player from where the game has it to `to`: no further than the
    /// border's walls (`handleMovePlayer` moves the player itself and puts back whoever
    /// came out elsewhere). Clients stop at them on their own, Bedrock's at the barriers it
    /// is shown (bedrock/conn/border.rs); this is for those that get past.
    pub(in crate::game::sim) fn border_stop(&self, id: i32, to: Pos) -> Pos {
        use crate::game::{collide::Who, mob::motion, physics::Aabb};
        const SLACK: f64 = 0.05;
        let Some(p) = self.players.get(&id).filter(|p| p.gamemode != 3) else { return to };
        let from = p.snap.pos;
        let mv = [to.x - from.x, to.y - from.y, to.z - from.z];
        let body = p.bb();
        let area = motion::expand_towards(&body, mv);
        let walls: Vec<Aabb> = Who::player(p).walls(self.border_for(id), &area).collect();
        let goes = motion::collide_with(mv, &body, &walls);
        let past = (goes[0] - mv[0]).abs().max((goes[2] - mv[2]).abs());
        if past == 0.0 {
            return to;
        }
        let stopped = Pos { x: from.x + goes[0], z: from.z + goes[2], ..to };
        if past > SLACK {
            p.send(Event::Teleport(stopped));
        }
        stopped
    }

    pub(super) fn cmd_worldborder(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let d = src.dim;
        let i = d.index();
        let f2 = |v: f64| t(java_fixed(v, 2));
        let secs = |ticks: i64| f2(ticks as f64 / 20.0);
        match (p.get(1).copied(), p.get(2).copied()) {
            (Some("get"), _) => {
                let size = self.cmd.borders.0[i].size();
                ok!(self, src, Text::tr("commands.worldborder.get", vec![t(java_fixed(size, 0))]), false);
                Ok((size + 0.5).floor() as i32)
            }
            (Some(op @ ("set" | "add")), _) => {
                let n = a.double("distance").unwrap_or(0.0);
                let current = self.cmd.borders.0[i].size();
                let target = if op == "add" { current + n } else { n };
                // `add` extends the remaining lerp time, like vanilla.
                let ticks = match a.int("time") {
                    Some(t) if op == "add" => self.cmd.borders.0[i].lerp_time() + t as i64,
                    Some(t) => t as i64,
                    None => 0,
                };
                let from = current;
                if from == target {
                    return Err(CmdError::key("commands.worldborder.set.failed.nochange"));
                }
                if target < 1.0 {
                    return Err(CmdError::key("commands.worldborder.set.failed.small"));
                }
                if target > MAX_SIZE {
                    return Err(CmdError::tr("commands.worldborder.set.failed.big", vec![jd(MAX_SIZE)]));
                }
                let shown = t(java_fixed(target, 1));
                if ticks > 0 {
                    self.cmd.borders.0[i].lerp_between(from, target, ticks);
                    self.border_moved(d);
                    self.border_send(d, BorderOp::Lerp { old: from, new: target, ticks });
                    let key = if target > from { "commands.worldborder.set.grow" } else { "commands.worldborder.set.shrink" };
                    ok!(self, src, Text::tr(key, vec![shown, secs(ticks)]), true);
                } else {
                    self.cmd.borders.0[i].lerp_between(target, target, 0);
                    self.border_moved(d);
                    self.border_send(d, BorderOp::Size(target));
                    ok!(self, src, Text::tr("commands.worldborder.set.immediate", vec![shown]), true);
                }
                Ok((target - from) as i32)
            }
            (Some("center"), _) => {
                let c = self.arg_vec2(a, "pos", src)?;
                let (x, z) = (c[0], c[1]);
                if self.cmd.borders.0[i].center == [x, z] {
                    return Err(CmdError::key("commands.worldborder.center.failed"));
                }
                if x.abs() > MAX_CENTER || z.abs() > MAX_CENTER {
                    return Err(CmdError::tr("commands.worldborder.set.failed.far", vec![jd(MAX_CENTER)]));
                }
                self.cmd.borders.0[i].center = [x, z];
                self.cmd.borders.0[i].dirty = true;
                self.border_moved(d);
                self.border_send(d, BorderOp::Center([x, z]));
                ok!(self, src, Text::tr("commands.worldborder.center.success", vec![f2(x as f32 as f64), f2(z as f32 as f64)]), true);
                Ok(0)
            }
            (Some("damage"), Some("amount")) => {
                let v = a.float("damagePerBlock").unwrap_or(0.0) as f32 as f64;
                if self.cmd.borders.0[i].damage_per_block == v {
                    return Err(CmdError::key("commands.worldborder.damage.amount.failed"));
                }
                self.cmd.borders.0[i].damage_per_block = v;
                self.cmd.borders.0[i].dirty = true;
                ok!(self, src, Text::tr("commands.worldborder.damage.amount.success", vec![f2(v)]), true);
                Ok(v as i32)
            }
            (Some("damage"), Some("buffer")) => {
                let v = a.float("distance").unwrap_or(0.0) as f32 as f64;
                if self.cmd.borders.0[i].safe_zone == v {
                    return Err(CmdError::key("commands.worldborder.damage.buffer.failed"));
                }
                self.cmd.borders.0[i].safe_zone = v;
                self.cmd.borders.0[i].dirty = true;
                ok!(self, src, Text::tr("commands.worldborder.damage.buffer.success", vec![f2(v)]), true);
                Ok(v as i32)
            }
            (Some("warning"), Some("time")) => {
                let v = a.int("time").unwrap_or(0);
                if self.cmd.borders.0[i].warning_time == v {
                    return Err(CmdError::key("commands.worldborder.warning.time.failed"));
                }
                self.cmd.borders.0[i].warning_time = v;
                self.cmd.borders.0[i].dirty = true;
                self.border_send(d, BorderOp::WarningTime(v));
                ok!(self, src, Text::tr("commands.worldborder.warning.time.success", vec![secs(v as i64)]), true);
                Ok(v)
            }
            (Some("warning"), Some("distance")) => {
                let v = a.int("distance").unwrap_or(0);
                if self.cmd.borders.0[i].warning_blocks == v {
                    return Err(CmdError::key("commands.worldborder.warning.distance.failed"));
                }
                self.cmd.borders.0[i].warning_blocks = v;
                self.cmd.borders.0[i].dirty = true;
                self.border_send(d, BorderOp::WarningBlocks(v));
                ok!(self, src, Text::tr("commands.worldborder.warning.distance.success", vec![t(v)]), true);
                Ok(v)
            }
            _ => Err(CmdError::key("command.unknown.command")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_like_vanillas() {
        let of = |v: f64, places| java_fixed(v, places);
        assert_eq!((of(60.5, 0), of(50.5, 0), of(50.4, 0), of(59999968.0, 0)), ("61".into(), "51".into(), "50".into(), "59999968".into()));
        assert_eq!((of(0.125, 2), of(-0.125, 2), of(9.995, 2), of(2.0, 2), of(0.05, 1)), ("0.13".into(), "-0.13".into(), "10.00".into(), "2.00".into(), "0.1".into()));
    }

    #[test]
    fn moves_like_vanilla() {
        let mut b = Border::load(Path::new("/nonexistent"), Dim::Overworld, ABSOLUTE_MAX);
        assert_eq!(b.size(), MAX_SIZE);
        b.lerp_between(100.0, 50.0, 10);
        assert_eq!(b.size(), 100.0);
        for _ in 0..5 {
            b.tick();
        }
        assert_eq!(b.size(), 75.0);
        assert_eq!(b.lerp_time(), 5);
        // What it stops is where it was a tick ago.
        assert_eq!(b.edges(), Edges { min: [-40.0; 2], max: [40.0; 2] });
        for _ in 0..5 {
            b.tick();
        }
        assert_eq!(b.size(), 50.0);
        assert_eq!(b.lerp_time(), 0);
        assert_eq!(b.edges(), Edges { min: [-25.0; 2], max: [25.0; 2] });
    }
}
