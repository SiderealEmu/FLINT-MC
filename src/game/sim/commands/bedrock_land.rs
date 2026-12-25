//! Bedrock's commands about pieces of land (`bedrock_own`): `/tickingarea`, areas that go on with
//! nobody near, which Java does chunk by chunk with `/forceload`, and `/structure`, which saves
//! and places what Java's structure blocks and `/place template` do.

use super::bedrock_own::fail;
use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;
use crate::world::worldgen::feature::level::P;
use crate::world::worldgen::structure::piece::{Mirror, Rotation};
use crate::world::worldgen::structure::template;

/// As many areas as a world can have, chunks as an area, and chunks as a circle's radius.
const MOST_AREAS: usize = 10;
const MOST_CHUNKS: i64 = 100;
const WIDEST: i32 = 4;
/// The largest box `/structure save` takes.
const LARGEST: [i32; 3] = [64, 384, 64];

/// One of `/tickingarea`'s areas, in chunks.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) struct TickingArea {
    pub name: String,
    pub shape: Shape,
    /// It is there as soon as the world is. (Flint loads all of them then.)
    pub preload: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::game::sim) enum Shape {
    Box { from: (i32, i32), to: (i32, i32) },
    Circle { at: (i32, i32), radius: i32 },
}

impl TickingArea {
    /// Who keeps its chunks, among plugins (whose ids have no blank).
    pub fn holder(&self) -> String {
        format!("{AREA}{}", self.name)
    }

    pub fn chunks(&self) -> Vec<(i32, i32)> {
        match self.shape {
            Shape::Box { from, to } => (from.0..=to.0).flat_map(|x| (from.1..=to.1).map(move |z| (x, z))).collect(),
            Shape::Circle { at, radius } => {
                let near = move |x: i32, z: i32| x * x + z * z <= radius * radius;
                (-radius..=radius).flat_map(|x| (-radius..=radius).filter(move |&z| near(x, z)).map(move |z| (at.0 + x, at.1 + z))).collect()
            }
        }
    }

    pub fn write(&self) -> Compound {
        let (kind, numbers) = match self.shape {
            Shape::Box { from, to } => ("box", vec![from.0, from.1, to.0, to.1]),
            Shape::Circle { at, radius } => ("circle", vec![at.0, at.1, radius]),
        };
        let mut c = Compound::new();
        c.insert("name", Tag::String(self.name.clone()));
        c.insert("preload", Tag::Byte(self.preload as i8));
        c.insert(kind, Tag::IntArray(numbers));
        c
    }

    /// None when a file says something else than Flint wrote.
    pub fn read(c: &Compound) -> Option<TickingArea> {
        let shape = match (c.get("box"), c.get("circle")) {
            (Some(Tag::IntArray(b)), _) => {
                let &[x, z, tx, tz] = &b[..] else { return None };
                let wide = |a: i32, b: i32| b as i64 - a as i64 + 1;
                let fits = wide(x, tx) > 0 && wide(z, tz) > 0 && wide(x, tx).saturating_mul(wide(z, tz)) <= MOST_CHUNKS;
                fits.then_some(Shape::Box { from: (x, z), to: (tx, tz) })?
            }
            (_, Some(Tag::IntArray(b))) => {
                let &[x, z, radius] = &b[..] else { return None };
                (0..=WIDEST).contains(&radius).then_some(Shape::Circle { at: (x, z), radius })?
            }
            _ => return None,
        };
        Some(TickingArea { name: c.str("name")?.to_string(), shape, preload: c.int("preload").unwrap_or(0) != 0 })
    }

    fn told(&self) -> String {
        let early = if self.preload { ", there from the start" } else { "" };
        match self.shape {
            Shape::Box { from, to } => format!("- {}: {} {} to {} {}{early}", self.name, from.0 << 4, from.1 << 4, (to.0 << 4) + 15, (to.1 << 4) + 15),
            Shape::Circle { at, radius } => format!("- {} (circle): {} {}, {radius} chunks around it{early}", self.name, (at.0 << 4) + 8, (at.1 << 4) + 8),
        }
    }
}

/// What the holders of ticking areas begin with.
pub(in crate::game::sim) const AREA: &str = "/tickingarea ";

impl Sim {
    pub(super) fn cmd_tickingarea(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let d = src.dim.index();
        let count = |s: &Sim| s.forced.by_dim.iter().map(|f| f.areas().len()).sum::<usize>();
        let chunk = |s: &Sim, name: &str| s.arg_block_pos(a, name, src).map(|p| (p[0] >> 4, p[2] >> 4));
        let how = a.path().get(1).copied().unwrap_or("");
        // Those a line is about: of a name, or those that reach a place.
        let meant = |s: &Sim| -> CResult<Vec<TickingArea>> {
            let all = s.forced.by_dim[d].areas();
            let some: Vec<TickingArea> = match a.str("name") {
                Some(name) => all.iter().filter(|x| x.name == name).cloned().collect(),
                None => {
                    let c = chunk(s, "position")?;
                    all.iter().filter(|x| x.chunks().contains(&c)).cloned().collect()
                }
            };
            if some.is_empty() { fail("There is no such ticking area in this dimension") } else { Ok(some) }
        };
        let list = |of: &[TickingArea]| of.iter().map(|x| format!("\n{}", x.told())).collect::<String>();
        match how {
            "add" => {
                let shape = if a.has("circle") {
                    let radius = a.int("radius").unwrap_or(0);
                    if !(0..=WIDEST).contains(&radius) {
                        return fail(format!("The radius of a ticking area is {WIDEST} chunks at most"));
                    }
                    Shape::Circle { at: chunk(self, "center")?, radius }
                } else {
                    let (f, t) = (chunk(self, "from")?, chunk(self, "to")?);
                    let (from, to) = ((f.0.min(t.0), f.1.min(t.1)), (f.0.max(t.0), f.1.max(t.1)));
                    if (to.0 - from.0 + 1) as i64 * (to.1 - from.1 + 1) as i64 > MOST_CHUNKS {
                        return fail(format!("A ticking area has {MOST_CHUNKS} chunks at most"));
                    }
                    Shape::Box { from, to }
                };
                if count(self) >= MOST_AREAS {
                    return fail(format!("There are {MOST_AREAS} ticking areas already, as many as there can be"));
                }
                let taken = |s: &Sim, n: &str| s.forced.by_dim.iter().any(|f| f.areas().iter().any(|x| x.name == n));
                let name = match a.str("name") {
                    Some(n) if taken(self, n) => return fail(format!("There is a ticking area {n} already")),
                    Some(n) => n.to_string(),
                    None => (0..).map(|n| format!("Area{n}")).find(|n| !taken(self, n)).unwrap_or_default(),
                };
                let area = TickingArea { name, shape, preload: a.bool("preload").unwrap_or(false) };
                let line = format!("Added a ticking area\n{}", area.told());
                self.forced.by_dim[d].add_area(area);
                self.in_dim(src.dim, |s| s.keep_forced_loaded());
                let n = count(self);
                ok!(self, src, Text::plain(format!("{line}\n{n} of {MOST_AREAS} in use")), true);
                Ok(n as i32)
            }
            "remove" | "remove_all" => {
                let gone = if how == "remove" { meant(self)? } else { self.forced.by_dim[d].areas().to_vec() };
                if gone.is_empty() {
                    return fail("There are no ticking areas in this dimension");
                }
                for x in &gone {
                    self.forced.by_dim[d].remove_area(&x.name);
                }
                let line = format!("Removed{}\n{} of {MOST_AREAS} in use", list(&gone), count(self));
                ok!(self, src, Text::plain(line), true);
                Ok(gone.len() as i32)
            }
            "preload" => {
                let some = meant(self)?;
                let Some(on) = a.bool("preload") else {
                    let n = some.iter().filter(|x| x.preload).count();
                    ok!(self, src, Text::plain(format!("Ticking areas{}", list(&some))), false);
                    return Ok(n as i32);
                };
                for x in &some {
                    self.forced.by_dim[d].preload_area(&x.name, on);
                }
                let some: Vec<TickingArea> = some.into_iter().map(|x| TickingArea { preload: on, ..x }).collect();
                ok!(self, src, Text::plain(format!("Changed{}", list(&some))), true);
                Ok(some.len() as i32)
            }
            _ => {
                let everywhere = a.has("all-dimensions");
                let mut line = String::new();
                for dim in Dim::all().filter(|x| everywhere || *x == src.dim) {
                    let areas = self.forced.by_dim[dim.index()].areas();
                    if !areas.is_empty() {
                        line += &format!("\n{}:{}", dim.key(), list(areas));
                    }
                }
                if line.is_empty() {
                    return fail(if everywhere { "There are no ticking areas" } else { "There are no ticking areas in this dimension" });
                }
                let n = count(self);
                ok!(self, src, Text::plain(format!("{}\n{n} of {MOST_AREAS} in use", line.trim_start())), false);
                Ok(n as i32)
            }
        }
    }

    pub(super) fn cmd_structure(&mut self, a: &Args, words: &[&str], src: &Source) -> CResult<i32> {
        let how = a.path().get(1).copied().unwrap_or("");
        // A name without a namespace is among the player's own.
        let typed = a.str("name").unwrap_or("");
        let bare = !words.get(2).is_some_and(|w| w.contains(':'));
        let name = if bare { typed.replacen("minecraft:", "mystructure:", 1) } else { typed.to_string() };
        match how {
            "save" => {
                let (from, to) = (self.arg_block_pos(a, "from", src)?, self.arg_block_pos(a, "to", src)?);
                let lo: [i32; 3] = std::array::from_fn(|i| from[i].min(to[i]));
                let size: [i32; 3] = std::array::from_fn(|i| i32::try_from(from[i].abs_diff(to[i])).unwrap_or(i32::MAX).saturating_add(1));
                if (0..3).any(|i| size[i] > LARGEST[i]) {
                    let [x, y, z] = LARGEST;
                    return fail(format!("That is {} x {} x {} blocks, more than {x} x {y} x {z}", size[0], size[1], size[2]));
                }
                self.arg_loaded_pos(a, "from", src)?;
                self.arg_loaded_pos(a, "to", src)?;
                let author = src.entity.map(|id| self.display_name(id).to_plain()).unwrap_or_default();
                // (Places where nothing is to change stand for structure voids.)
                let mut t = self.template_from_world(lo, size, a.bool("includeEntities").unwrap_or(true), &author, structblock::void());
                if a.bool("includeBlocks") == Some(false) {
                    t.palettes.clear();
                }
                template::store(&name, t);
                if a.str("saveMode") != Some("memory") && !template::save(&name) {
                    return fail(format!("{name} could not be written"));
                }
                ok!(self, src, Text::plain(format!("Saved {name}")), true);
            }
            "load" => {
                let Some(tpl) = template::find(&name) else { return fail(format!("There is no structure {name}")) };
                let turns = |n: usize| [Rotation::None, Rotation::Cw90, Rotation::Cw180, Rotation::Ccw90][n % 4];
                let turned = match a.str("rotation").unwrap_or("0_degrees") {
                    "90_degrees" => 1,
                    "180_degrees" => 2,
                    "270_degrees" => 3,
                    _ => 0,
                };
                // Mirrored both ways is turned halfway round.
                let (mirror, more) = match a.str("mirror").unwrap_or("none") {
                    "x" => (Mirror::FrontBack, 0),
                    "z" => (Mirror::LeftRight, 0),
                    "xz" => (Mirror::None, 2),
                    _ => (Mirror::None, 0),
                };
                let rotation = turns(turned + more);
                let to = self.arg_loaded_pos(a, "to", src)?;
                // However it is turned, its lowest corner comes to stand there.
                let settings = template::Settings { mirror, rotation, ..Default::default() };
                let bb = tpl.bounding_box_for(&settings, P::new(0, 0, 0));
                let pos = [to[0] - bb.min_x, to[1] - bb.min_y, to[2] - bb.min_z];
                let integrity = a.float("integrity").unwrap_or(100.0) / 100.0;
                let seed = a.str("seed").map_or(0, |s| s.parse().unwrap_or_else(|_| s.bytes().fold(7, |h: i64, b| h.wrapping_mul(31).wrapping_add(b as i64))));
                let (blocks, entities) = (a.bool("includeBlocks").unwrap_or(true), a.bool("includeEntities").unwrap_or(true));
                let only;
                let tpl = if blocks {
                    &*tpl
                } else {
                    only = template::Template { size: tpl.size, palettes: Vec::new(), entities: tpl.entities.clone(), author: tpl.author.clone() };
                    &only
                };
                if !self.place_template_at(tpl, pos, mirror, rotation, integrity, seed, false, !entities) {
                    return fail(format!("{name} could not be placed there"));
                }
                ok!(self, src, Text::plain(format!("Loaded {name}")), true);
            }
            _ => {
                if template::find(&name).is_none() {
                    return fail(format!("There is no structure {name}"));
                }
                // (One that a pack or the game has stays there.)
                template::forget(&name);
                if let Some(file) = template::generated_path(&name) {
                    let _ = std::fs::remove_file(file);
                }
                ok!(self, src, Text::plain(format!("Deleted {name}")), true);
            }
        }
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::super::forceload::ForcedLevels;
    use super::*;
    use crate::game::sim::redstone_tests::sim;

    #[test]
    fn ticking_areas_are_kept() {
        let mut s = sim("own-areas");
        let say = |s: &mut crate::game::sim::Sim, line: &str| s.console_command(line, false).join("\n");
        assert!(say(&mut s, "tickingarea add 0 0 0 16 0 31 here").ends_with("- here: 0 0 to 31 31\n1 of 10 in use"));
        assert!(say(&mut s, "tickingarea add 0 0 0 0 0 0 here").contains("already"));
        assert!(say(&mut s, "tickingarea add circle 100 0 100 2").contains("- Area0 (circle): 104 104, 2 chunks around it"));
        assert!(say(&mut s, "tickingarea add circle 100 0 100 5 wide").contains("4 chunks at most"));
        assert!(say(&mut s, "tickingarea add 0 0 0 400 0 400 large").contains("100 chunks at most"));
        assert!(s.forced.entities_tick((1, 1)) && s.forced.entities_tick((8, 6)) && !s.forced.entities_tick((8, 8)));
        // Plugins that stop don't take them along.
        s.forced.let_go();
        assert!(s.forced.entities_tick((1, 1)));
        assert!(say(&mut s, "tickingarea preload here true").contains("there from the start"));
        assert!(say(&mut s, "tickingarea list").contains("2 of 10 in use"));
        assert!(say(&mut s, "tickingarea remove 100 0 100").contains("Area0"));
        assert!(!s.forced.entities_tick((8, 6)));
        assert!(say(&mut s, "tickingarea remove nowhere").contains("no such"));
        assert!(say(&mut s, "tickingarea remove_all").ends_with("0 of 10 in use"));
        assert!(!s.forced.entities_tick((1, 1)));
        assert!(say(&mut s, "tickingarea list").contains("no ticking areas"));
    }

    #[test]
    fn a_new_start_finds_the_areas() {
        let dir = std::env::temp_dir().join(format!("flint-ticking-areas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut f = ForcedLevels::load(&dir);
        for (name, shape) in [("box", Shape::Box { from: (-1, 0), to: (3, 2) }), ("round", Shape::Circle { at: (9, 9), radius: 1 })] {
            f.add_area(TickingArea { name: name.into(), shape, preload: name == "box" });
        }
        f.save();
        let again = ForcedLevels::load(&dir);
        assert_eq!(again.areas(), f.areas());
        assert!(again.entities_tick((3, 2)) && again.entities_tick((9, 10)) && !again.entities_tick((10, 10)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn structures_are_saved_and_stand_where_they_are_loaded() {
        let mut s = sim("own-structure");
        let say = |s: &mut crate::game::sim::Sim, line: &str| s.console_command(line, false).join("\n");
        say(&mut s, "setblock 2 -60 2 stone");
        say(&mut s, "setblock 4 -60 2 oak_log");
        assert_eq!(say(&mut s, "structure save box 4 -60 2 2 -60 2 memory"), "Saved mystructure:box");
        assert!(say(&mut s, "structure save large 0 -60 0 100 -60 0").contains("more than"));
        let at = |s: &mut crate::game::sim::Sim, p: [i32; 3]| crate::data::blocks::registry().block_of(s.bs(p)).name;
        // Its lowest corner is where it was asked for, however it is turned and mirrored.
        for (how, stone, log) in [("", [8, -60, 8], [10, -60, 8]), ("90_degrees", [8, -60, 8], [8, -60, 10]), ("180_degrees", [10, -60, 8], [8, -60, 8]), ("0_degrees x", [10, -60, 8], [8, -60, 8]), ("180_degrees xz", [8, -60, 8], [10, -60, 8])] {
            say(&mut s, "fill 7 -60 7 11 -60 11 air");
            assert_eq!(say(&mut s, &format!("structure load box 8 -60 8 {how}")), "Loaded mystructure:box");
            assert_eq!([at(&mut s, stone), at(&mut s, log)], ["stone", "oak_log"], "{how}");
        }
        assert_eq!(say(&mut s, "structure delete box"), "Deleted mystructure:box");
        assert!(say(&mut s, "structure load box 8 -60 8").contains("no structure"));
    }
}
