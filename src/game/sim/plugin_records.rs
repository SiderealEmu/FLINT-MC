//! What the game keeps count of, and where things are, for plugins (plugin API 0.64):
//! statistics, advancements, respawn points, world borders, biomes, light, loot tables, and
//! looking for structures, biomes and points of interest.

use super::bed::Spawn;
use super::commands::{border, locate, predicate::LootCtx};
use super::plugin_tops::Asked;
use super::plugins::{api_dim, api_stack, game_dim};
use super::*;
use crate::data::start_files::full;
use crate::game::mob::poi::{self, Kind, Record};
use crate::game::stats::{self, Stat};
use crate::plugin::{self as pl, own_names};
use crate::world::worldgen::structure;

const GONE: &str = "that player is not online";

/// The points of interest a name or a tag stands for.
fn points(what: &str) -> Result<Vec<Kind>, String> {
    let kinds: Vec<Kind> = ids("point_of_interest_type", what)?.iter().filter_map(|id| Kind::from_name(id)).collect();
    if kinds.is_empty() {
        let all: Vec<&str> = poi::ALL.iter().map(|k| k.name()).collect();
        return Err(format!("there is no kind of point of interest {what}: there are {}", all.join(", ")));
    }
    Ok(kinds)
}

/// The nearest whole numbers of a place, as a block.
fn block_of(at: &pl::Location) -> [i32; 3] {
    [at.x, at.y, at.z].map(|v| v.floor() as i32)
}

/// A block somewhere the world reaches.
fn in_world(at: pl::BlockPos) -> Result<[i32; 3], String> {
    let there = [at.x, at.z].iter().all(|v| v.unsigned_abs() <= 30_000_000) && (-10_000..=10_000).contains(&at.y);
    if there { Ok([at.x, at.y, at.z]) } else { Err("the world does not reach that far".into()) }
}

/// A block's middle, at its floor.
fn on_block(d: Dim, [x, y, z]: [i32; 3], yaw: f32, pitch: f32) -> pl::Location {
    pl::Location { dimension: api_dim(d), x: x as f64 + 0.5, y: y as f64, z: z as f64 + 0.5, yaw, pitch }
}

fn api_border(b: border::Shape) -> pl::Border {
    let most = |v: i64| v.clamp(0, u32::MAX as i64) as u32;
    pl::Border {
        center_x: b.center[0],
        center_z: b.center[1],
        size: b.size,
        moves: b.moves.map(|(to, ticks)| pl::BorderMove { to, ticks: most(ticks) }),
        warning_blocks: most(b.warning_blocks as i64),
        warning_ticks: most(b.warning_time as i64),
        safe_blocks: b.safe_zone,
        damage_per_block: b.damage_per_block,
    }
}

fn game_border(b: &pl::Border) -> border::Shape {
    let most = |v: u32| v.min(i32::MAX as u32) as i32;
    border::Shape {
        center: [b.center_x, b.center_z],
        size: b.size,
        moves: b.moves.map(|m| (m.to, m.ticks as i64)),
        warning_blocks: most(b.warning_blocks),
        warning_time: most(b.warning_ticks),
        safe_zone: b.safe_blocks,
        damage_per_block: b.damage_per_block,
    }
}

/// The ids of a data pack's tag (`#...`), or the one id.
fn ids(kind: &str, what: &str) -> Result<Vec<String>, String> {
    match what.strip_prefix('#') {
        Some(tag) => locate::tag_entries(kind, tag).ok_or_else(|| format!("there is no tag {what}")),
        None => Ok(vec![what.to_string()]),
    }
}

impl Sim {
    // ---------- statistics ----------

    pub(super) fn plug_statistic(&self, id: i32, kind: &str, what: &str) -> Result<i32, String> {
        let asked = Asked::read(kind, what)?;
        self.players.get(&id).map(|p| asked.of(&p.stats)).ok_or_else(|| GONE.into())
    }

    pub(super) fn plug_statistics(&self, id: i32) -> Vec<(String, String, i32)> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let named = |(s, n): (Stat, i32)| Some((stats::TYPES[s.ty as usize].to_string(), full(s.value_name()?), n));
        p.stats.all().into_iter().filter(|(_, n)| *n != 0).filter_map(named).collect()
    }

    pub(super) fn plug_set_statistic(&mut self, id: i32, kind: &str, what: &str, value: i32) -> Result<(), String> {
        let Asked::One(stat) = Asked::read(kind, what)? else { return Err(format!("which one of `{kind}`?")) };
        let was = self.plug_statistic(id, kind, what)?;
        if value < 0 {
            return Err("a statistic is 0 or more".into());
        }
        // Scores that follow it go up and down with it, as they do when it is awarded.
        if value != was {
            let by = value.saturating_sub(was);
            self.award_stat(id, stat, by);
            // (Plugins hear of what players do, not of this.)
            self.plugin_counts(id, stat, by.saturating_neg());
        }
        Ok(())
    }

    // ---------- advancements ----------

    pub(super) fn plug_advancements(&mut self) -> Vec<pl::Advancement> {
        self.adv_refresh();
        let tree = &self.cmd.adv.tree;
        let told = |a: &crate::game::advancement::Advancement| {
            let d = a.display.as_ref()?;
            Some(pl::Advancement {
                id: full(&a.id),
                title: d.title.to_plain(),
                description: d.description.to_plain(),
                parent: a.parent.map(|p| full(&tree.list[p].id)),
                criteria: a.criteria.clone(),
                hidden: d.hidden,
            })
        };
        tree.list.iter().filter_map(told).collect()
    }

    /// An advancement's place in the tree, for a player who is here.
    fn plug_adv(&mut self, id: i32, advancement: &str) -> Result<usize, String> {
        self.adv_refresh();
        if !self.cmd.adv.has_player(id) {
            return Err(GONE.into());
        }
        let tree = &self.cmd.adv.tree;
        let advancement = &*own_names::own(advancement, |n| tree.get(&full(n)).is_some());
        tree.get(&full(advancement)).ok_or_else(|| crate::plugin::near::of("advancement", advancement, "advancement"))
    }

    pub(super) fn plug_advancement(&mut self, id: i32, advancement: &str) -> Result<pl::AdvancementProgress, String> {
        let i = self.plug_adv(id, advancement)?;
        let adv = &self.cmd.adv;
        let (has, lacks) = adv.tree.list[i].criteria.iter().cloned().partition(|c| adv.crit_state(id, i, c) == Some(true));
        Ok(pl::AdvancementProgress { done: adv.is_done(id, i), has, lacks })
    }

    pub(super) fn plug_set_advancement(&mut self, id: i32, advancement: &str, step: Option<&str>, has: bool) -> Result<bool, String> {
        let i = self.plug_adv(id, advancement)?;
        let a = &self.cmd.adv.tree.list[i];
        let steps = match step {
            Some(s) => {
                let place = a.criterion(s).ok_or_else(|| format!("{advancement} has no step {s}, only {}", a.criteria.join(", ")))?;
                place..place + 1
            }
            None if has && self.cmd.adv.is_done(id, i) => return Ok(false),
            None => 0..a.criteria.len(),
        };
        let mut changed = false;
        for c in steps {
            changed |= if has { self.award(id, i, c) } else { self.revoke(id, i, c) };
        }
        Ok(changed)
    }

    // ---------- where players come back, and the world's spawn ----------

    pub(super) fn plug_respawn_point(&self, id: i32) -> Option<pl::Location> {
        let s = Spawn::of(self.players.get(&id)?)?;
        Some(on_block(s.dim, s.pos, s.yaw, s.pitch))
    }

    pub(super) fn plug_set_respawn_point(&mut self, id: i32, to: Option<pl::Location>) -> Result<(), String> {
        if !self.players.contains_key(&id) {
            return Err(GONE.into());
        }
        let spawn = to.map(|to| self.plug_spawnable(&to).map(|(dim, pos)| Spawn { dim, pos, yaw: to.yaw, pitch: to.pitch, forced: true })).transpose()?;
        self.set_respawn(id, spawn, false);
        Ok(())
    }

    /// A place somebody may start at: in a dimension this world has, between its floor and
    /// its ceiling.
    fn plug_spawnable(&self, to: &pl::Location) -> Result<(Dim, [i32; 3]), String> {
        let (d, pos) = (game_dim(to.dimension), block_of(to));
        if !d.there() || !(d.min_y()..d.max_y()).contains(&pos[1]) {
            return Err("outside the world".into());
        }
        Ok((d, pos))
    }

    pub(super) fn plug_set_spawn(&mut self, to: pl::Location) -> Result<(), String> {
        let (dim, pos) = self.plug_spawnable(&to)?;
        self.move_world_spawn(crate::world::SpawnPoint { dim, pos, yaw: crate::game::mob::wrap_degrees(to.yaw), pitch: to.pitch.clamp(-90.0, 90.0) });
        Ok(())
    }

    // ---------- borders ----------

    pub(super) fn plug_border(&self, d: pl::Dimension) -> Option<pl::Border> {
        let d = game_dim(d);
        d.there().then(|| api_border(self.border_shape(d)))
    }

    pub(super) fn plug_set_border(&mut self, d: pl::Dimension, to: &pl::Border) -> Result<(), String> {
        let d = game_dim(d);
        if !d.there() {
            return Err(format!("this world has no {}", d.key()));
        }
        self.set_border_shape(d, &game_border(to));
        Ok(())
    }

    pub(super) fn plug_player_border(&self, id: i32) -> Option<pl::Border> {
        self.own_border_shape(id).map(api_border)
    }

    pub(super) fn plug_set_player_border(&mut self, id: i32, to: Option<&pl::Border>) -> Result<(), String> {
        if !self.players.contains_key(&id) {
            return Err(GONE.into());
        }
        self.set_own_border(id, to.map(game_border).as_ref());
        Ok(())
    }

    // ---------- the land ----------

    pub(super) fn plug_set_biome(&mut self, from: pl::BlockPos, to: pl::BlockPos, biome: &str) -> Result<u32, String> {
        if from.dimension != to.dimension {
            return Err("the corners are in different dimensions".into());
        }
        let biome = &*own_names::own(biome, |n| registry().biome(n).is_some());
        let biome = registry().biome(biome).ok_or_else(|| crate::plugin::near::of("biome", biome, "worldgen/biome"))?;
        let (from, to) = (self.plug_block(from)?, self.plug_block(to)?);
        self.fill_biomes(from, to, biome, None).map(|(n, ..)| n as u32).map_err(|e| e.msg().to_plain())
    }

    pub(super) fn plug_light(&mut self, pos: pl::BlockPos) -> Option<pl::LightLevel> {
        let [x, y, z] = self.plug_peek(pos.dimension).then(|| self.plug_block(pos).ok()).flatten()?;
        let level = |v: i32| v.clamp(0, 15) as u8;
        let (block, sky) = (self.world.block_light(x, y, z), self.world.sky_light(x, y, z));
        Some(pl::LightLevel { block: level(block as i32), sky: level(sky as i32), now: level(self.max_local_raw_brightness([x, y, z])) })
    }

    pub(super) fn plug_roll_loot(&mut self, table: &str, at: pl::Location, who: Option<i32>, luck: f32) -> Result<Vec<pl::ItemStack>, String> {
        let table = &*own_names::loot_table(table);
        if !crate::game::loot::exists("loot_table", table) {
            return Err(crate::plugin::near::of("loot table", table, "loot_table"));
        }
        if who.is_some_and(|id| self.entity_position(id).is_none()) {
            return Err("no such entity".into());
        }
        self.plug_enter(at.dimension)?;
        let at = LootCtx { this: who, origin: Some([at.x, at.y, at.z]), luck, random: self.sequences.dice(), ..Default::default() };
        Ok(self.roll_loot(table, at).iter().filter_map(api_stack).collect())
    }

    pub(super) fn plug_points_of_interest(&mut self, near: pl::BlockPos, radius: u32, what: &str) -> Result<Vec<pl::PointOfInterest>, String> {
        let kinds = points(what)?;
        self.plug_enter(near.dimension)?;
        let found = self.points_near(&kinds, in_world(near)?, radius.min(pl::POINTS_FAR) as i32);
        let told = |r: &Record| pl::PointOfInterest {
            id: full(r.kind.name()),
            pos: pl::BlockPos { dimension: near.dimension, x: r.pos[0], y: r.pos[1], z: r.pos[2] },
            taken: (r.kind.max_tickets() - r.free_tickets()).max(0) as u32,
            free: r.free_tickets().max(0) as u32,
        };
        Ok(found.iter().map(told).collect())
    }

    /// The search itself asks nothing but the world generator and the disk: it runs on a thread of its own.
    pub(super) fn plug_find_place(&mut self, near: pl::BlockPos, kind: pl::PlaceKind, what: &str) -> Result<pl::Finder, String> {
        let dimension = near.dimension;
        self.plug_enter(dimension)?;
        let (world, origin) = (self.world.clone(), [near.x, near.y, near.z]);
        let place = move |id: &str, [x, y, z]: [i32; 3]| pl::FoundPlace { id: full(id), pos: pl::BlockPos { dimension, x, y, z } };
        Ok(match kind {
            pl::PlaceKind::Structure => {
                let reg = structure::registry();
                let what = &*own_names::own(what, |n| reg.def(n).is_some());
                let wanted: Vec<usize> = ids("worldgen/structure", what)?.iter().filter_map(|id| reg.def(id)).collect();
                if wanted.is_empty() {
                    return Err(crate::plugin::near::of("structure", what, "worldgen/structure"));
                }
                Box::new(move || locate::nearest_structure(&world, &wanted, origin).map(|([x, _, z], i)| place(&reg.defs[i].full_id(), [x, 0, z])))
            }
            pl::PlaceKind::Biome => {
                let r = registry();
                let what = &*own_names::own(what, |n| r.biome(n).is_some());
                let wanted: Vec<u8> = ids("worldgen/biome", what)?.iter().filter_map(|id| r.biome(id)).collect();
                if wanted.is_empty() {
                    return Err(crate::plugin::near::of("biome", what, "worldgen/biome"));
                }
                Box::new(move || locate::nearest_biome(&world, &wanted, origin).map(|(pos, b)| place(r.biomes[b as usize].0, pos)))
            }
            pl::PlaceKind::PointOfInterest => {
                let find = self.find_closest_poi(points(what)?, in_world(near)?, 256);
                Box::new(move || find().map(|(pos, kind)| place(kind.name(), pos)))
            }
        })
    }
}
