//! The world borders (vanilla `WorldBorder`): every dimension has its own, saved as
//! `data/minecraft/world_border.dat` in the dimension's folder, and `/worldborder` changes
//! the one where it is run.

use super::*;
use crate::game::command_out::BorderOp;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;
use std::path::{Path, PathBuf};

/// `5.999997E7F`: a float, as vanilla has it.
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
}

pub(in crate::game::sim) struct Border {
    pub center: [f64; 2],
    pub damage_per_block: f64,
    pub safe_zone: f64,
    pub warning_time: i32,
    pub warning_blocks: i32,
    size: f64,
    lerp: Option<Lerp>,
    path: PathBuf,
    dirty: bool,
    /// How far from 0 the border's edges may be (vanilla `absoluteMaxSize`, server.properties
    /// max-world-size).
    pub max: i32,
}

/// Every dimension's border. `cmd.border` reads as the active level's (`enter` in levels.rs
/// keeps `active` in step).
pub(in crate::game::sim) struct Borders {
    by_dim: Vec<Border>,
    pub active: usize,
}

impl std::ops::Deref for Borders {
    type Target = Border;
    fn deref(&self) -> &Border {
        &self.by_dim[self.active]
    }
}

impl std::ops::DerefMut for Borders {
    fn deref_mut(&mut self) -> &mut Border {
        &mut self.by_dim[self.active]
    }
}

impl Borders {
    /// `max`: how far from 0 any border may reach (max-world-size). A file Flint wrote before
    /// at `<world>/data/minecraft/world_border.dat` is the overworld's.
    pub fn load(world: &Path, max: i32) -> Borders {
        let load = |d: Dim| {
            let path = d.folder(world).join(FILE);
            let old = world.join(FILE);
            let mut b = if d == Dim::Overworld && !path.exists() && old.exists() { Border { dirty: true, ..Border::load(&old) } } else { Border::load(&path) };
            b.path = path;
            b.max = max;
            b
        };
        Borders { by_dim: Dim::every().map(load).collect(), active: Dim::Overworld.index() }
    }

    pub fn of(&self, d: Dim) -> &Border {
        &self.by_dim[d.index()]
    }

    pub fn save(&mut self) {
        self.by_dim.iter_mut().for_each(Border::save);
    }

    /// One tick of the moving ones.
    pub fn tick(&mut self) {
        self.by_dim.iter_mut().for_each(Border::tick);
    }
}

const FILE: &str = "data/minecraft/world_border.dat";

impl Border {
    fn load(path: &Path) -> Border {
        let mut b =
            Border { center: [0.0; 2], damage_per_block: 0.2, safe_zone: 5.0, warning_time: 300, warning_blocks: 5, size: MAX_SIZE, lerp: None, path: path.into(), dirty: false, max: ABSOLUTE_MAX };
        let Ok(root) = crate::world::read_gzip_nbt(&b.path) else { return b };
        let Some(d) = root.compound("data") else { return b };
        let f = |k: &str, def: f64| d.float(k).unwrap_or(def);
        b.center = [f("center_x", 0.0).clamp(-MAX_CENTER, MAX_CENTER), f("center_z", 0.0).clamp(-MAX_CENTER, MAX_CENTER)];
        b.damage_per_block = f("damage_per_block", 0.2);
        b.safe_zone = f("safe_zone", 5.0);
        b.warning_blocks = d.int("warning_blocks").unwrap_or(5) as i32;
        b.warning_time = d.int("warning_time").unwrap_or(300) as i32;
        b.size = f("size", MAX_SIZE);
        let lerp_time = d.int("lerp_time").unwrap_or(0);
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
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(d));
        root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(&self.path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", self.path.display()),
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
            let l = Lerp { from, to, duration: ticks as f64, progress: ticks };
            self.size = Self::lerp_size(&l);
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
            self.size = Self::lerp_size(&l);
            self.lerp = if l.progress <= 0 { None } else { Some(l) };
            if self.lerp.is_none() {
                self.size = l.to;
            }
            self.dirty = true;
        }
    }

    pub fn bounds(&self) -> [f64; 4] {
        let m = self.max as f64;
        let h = self.size / 2.0;
        [(self.center[0] - h).clamp(-m, m), (self.center[1] - h).clamp(-m, m), (self.center[0] + h).clamp(-m, m), (self.center[1] + h).clamp(-m, m)]
    }

    /// Distance from a point to the nearest edge (negative outside).
    pub fn distance(&self, x: f64, z: f64) -> f64 {
        let [x0, z0, x1, z1] = self.bounds();
        (x - x0).min(x1 - x).min(z - z0).min(z1 - z)
    }

    /// Vanilla `clampVec3ToBound`: a point moved just inside the border.
    pub fn clamp(&self, x: f64, z: f64) -> (f64, f64) {
        let [x0, z0, x1, z1] = self.bounds();
        let e = 1.0e-5_f32 as f64;
        (x.clamp(x0, x1 - e), z.clamp(z0, z1 - e))
    }

    pub fn contains(&self, x: f64, z: f64) -> bool {
        let [x0, z0, x1, z1] = self.bounds();
        x >= x0 && x < x1 && z >= z0 && z < z1
    }

    pub fn init_op(&self) -> BorderOp {
        BorderOp::Init { center: self.center, old: self.size, new: self.lerp_target(), lerp: self.lerp_time(), max: self.max, warning_blocks: self.warning_blocks, warning_time: self.warning_time }
    }
}

impl Sim {
    fn border_send(&self, op: BorderOp) {
        self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::Border(op))));
    }

    /// The border as a joining player first sees it.
    pub(in crate::game::sim) fn border_sync(&self, id: i32) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(command_out::CmdEvent::Border(self.cmd.border.init_op()))));
        }
    }

    /// The active level's players past the safe zone of its border take damage.
    pub(in crate::game::sim) fn border_damage(&mut self) {
        let b = &*self.cmd.border;
        if b.damage_per_block <= 0.0 {
            return;
        }
        let hurt: Vec<(i32, f32)> = self
            .players
            .values()
            .filter(|p| !p.dead && p.gamemode != 1 && p.gamemode != 3)
            .filter_map(|p| {
                let d = b.distance(p.snap.pos.x, p.snap.pos.z) + b.safe_zone;
                (d < 0.0).then(|| (p.snap.id, ((-d * b.damage_per_block).floor() as i64).max(1) as f32))
            })
            .collect();
        for (id, amount) in hurt {
            self.hurt(id, amount, DamageKind::OutsideBorder, None, 0.0);
        }
    }

    pub(super) fn cmd_worldborder(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let f2 = |v: f64| t(format!("{v:.2}"));
        let secs = |ticks: i64| t(format!("{:.2}", ticks as f64 / 20.0));
        match (p.get(1).copied(), p.get(2).copied()) {
            (Some("get"), _) => {
                let size = self.cmd.border.size();
                self.ok(src, Text::tr("commands.worldborder.get", vec![t(format!("{size:.0}"))]), false);
                Ok((size + 0.5).floor() as i32)
            }
            (Some(op @ ("set" | "add")), _) => {
                let n = a.double("distance").unwrap_or(0.0);
                let current = self.cmd.border.size();
                let target = if op == "add" { current + n } else { n };
                // `add` extends the remaining lerp time, like vanilla.
                let ticks = match a.int("time") {
                    Some(t) if op == "add" => self.cmd.border.lerp_time() + t as i64,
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
                    return Err(CmdError::tr("commands.worldborder.set.failed.big", vec![jd(MAX_SIZE as f32 as f64)]));
                }
                let shown = t(format!("{target:.1}"));
                if ticks > 0 {
                    self.cmd.border.lerp_between(from, target, ticks);
                    self.border_send(BorderOp::Lerp { old: from, new: target, ticks });
                    let key = if target > from { "commands.worldborder.set.grow" } else { "commands.worldborder.set.shrink" };
                    self.ok(src, Text::tr(key, vec![shown, secs(ticks)]), true);
                } else {
                    self.cmd.border.lerp_between(target, target, 0);
                    self.border_send(BorderOp::Size(target));
                    self.ok(src, Text::tr("commands.worldborder.set.immediate", vec![shown]), true);
                }
                Ok((target - from) as i32)
            }
            (Some("center"), _) => {
                let c = self.arg_vec2(a, "pos", src)?;
                let (x, z) = (c[0], c[1]);
                if self.cmd.border.center == [x, z] {
                    return Err(CmdError::key("commands.worldborder.center.failed"));
                }
                if x.abs() > MAX_CENTER || z.abs() > MAX_CENTER {
                    return Err(CmdError::tr("commands.worldborder.set.failed.far", vec![jd(MAX_CENTER)]));
                }
                self.cmd.border.center = [x, z];
                self.cmd.border.dirty = true;
                self.border_send(BorderOp::Center([x, z]));
                self.ok(src, Text::tr("commands.worldborder.center.success", vec![f2(x as f32 as f64), f2(z as f32 as f64)]), true);
                Ok(0)
            }
            (Some("damage"), Some("amount")) => {
                let v = a.float("damagePerBlock").unwrap_or(0.0) as f32 as f64;
                if self.cmd.border.damage_per_block == v {
                    return Err(CmdError::key("commands.worldborder.damage.amount.failed"));
                }
                self.cmd.border.damage_per_block = v;
                self.cmd.border.dirty = true;
                self.ok(src, Text::tr("commands.worldborder.damage.amount.success", vec![f2(v)]), true);
                Ok(v as i32)
            }
            (Some("damage"), Some("buffer")) => {
                let v = a.float("distance").unwrap_or(0.0) as f32 as f64;
                if self.cmd.border.safe_zone == v {
                    return Err(CmdError::key("commands.worldborder.damage.buffer.failed"));
                }
                self.cmd.border.safe_zone = v;
                self.cmd.border.dirty = true;
                self.ok(src, Text::tr("commands.worldborder.damage.buffer.success", vec![f2(v)]), true);
                Ok(v as i32)
            }
            (Some("warning"), Some("time")) => {
                let v = a.int("time").unwrap_or(0);
                if self.cmd.border.warning_time == v {
                    return Err(CmdError::key("commands.worldborder.warning.time.failed"));
                }
                self.cmd.border.warning_time = v;
                self.cmd.border.dirty = true;
                self.border_send(BorderOp::WarningTime(v));
                self.ok(src, Text::tr("commands.worldborder.warning.time.success", vec![secs(v as i64)]), true);
                Ok(v)
            }
            (Some("warning"), Some("distance")) => {
                let v = a.int("distance").unwrap_or(0);
                if self.cmd.border.warning_blocks == v {
                    return Err(CmdError::key("commands.worldborder.warning.distance.failed"));
                }
                self.cmd.border.warning_blocks = v;
                self.cmd.border.dirty = true;
                self.border_send(BorderOp::WarningBlocks(v));
                self.ok(src, Text::tr("commands.worldborder.warning.distance.success", vec![t(v)]), true);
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
    fn moves_like_vanilla() {
        let mut b = Border::load(Path::new("/nonexistent"));
        assert_eq!(b.size(), MAX_SIZE);
        b.lerp_between(100.0, 50.0, 10);
        assert_eq!(b.size(), 100.0);
        for _ in 0..5 {
            b.tick();
        }
        assert_eq!(b.size(), 75.0);
        assert_eq!(b.lerp_time(), 5);
        for _ in 0..5 {
            b.tick();
        }
        assert_eq!(b.size(), 50.0);
        assert_eq!(b.lerp_time(), 0);
        assert!(b.contains(24.9, -25.0) && !b.contains(25.0, 0.0));
        assert_eq!(b.distance(0.0, 20.0), 5.0);
        assert_eq!(b.distance(30.0, 0.0), -5.0);
    }
}
