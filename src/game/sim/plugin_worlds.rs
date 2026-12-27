//! Worlds plugins make and remove while the server runs, and the chunks they keep loaded
//! (plugin API 0.46).
//!
//! A made world is a dimension like any other from the moment it is there: commands, portals'
//! rules, saving and both editions' clients know it by what `Dim` says. What it is made of is
//! kept in `world::made`. One that a plugin wants gone goes at the end of a tick, when nothing
//! of the game is in the middle of anything there.

use super::*;
use crate::plugin::{self as pl, words};
use crate::world::dim::Dim;
use crate::world::made::Made;
use crate::world::worldgen::own as lands;
use crate::world::{copy, dimgen};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// How many chunks one plugin can keep loaded.
const HELD: usize = 1024;
/// How many blocks a plugin can set with one call.
const FILL: i64 = 32_768;

/// A chunk and the dimension it is in.
type HeldChunk = (Dim, i32, i32);

/// The world a plugin means, if it is there (still).
fn there(d: pl::Dimension) -> Result<Dim, String> {
    let known = plugins::game_dim(d);
    let same = plugins::api_dim(known) == d;
    if same && known.there() { Ok(known) } else { Err("there is no such world (any more)".into()) }
}

/// A superflat dimension's generator, as data packs write it.
fn flat(layers: &[pl::FlatLayer], biome: &str, w: &pl::NewWorld) -> Value {
    let layers: Vec<Value> = layers.iter().map(|l| json!({"block": namespaced(&l.block), "height": l.height})).collect();
    let mut settings = json!({"layers": layers, "biome": namespaced(biome), "features": false, "lakes": false});
    if !w.structures {
        settings["structure_overrides"] = json!([]);
    } else if !w.structure_sets.is_empty() {
        settings["structure_overrides"] = json!(sets(w));
    }
    json!({"type": "minecraft:flat", "settings": settings})
}

fn namespaced(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// The only sets of structures a world is to have, as data packs name them.
fn sets(w: &pl::NewWorld) -> Vec<String> {
    let name = |s: &String| match s.strip_prefix('#') {
        Some(tag) => format!("#{}", namespaced(tag)),
        None => namespaced(s),
    };
    w.structure_sets.iter().map(name).collect()
}

/// Have a generator build only the sets of structures that are named, if any are.
fn only_sets(generator: &mut Value, w: &pl::NewWorld) {
    let kind = generator["type"].as_str().map(|t| t.trim_start_matches("minecraft:").to_string());
    if w.structure_sets.is_empty() || !w.structures {
        return;
    }
    match kind.as_deref() {
        Some("noise") => generator[dimgen::SETS] = json!(sets(w)),
        Some("flat") => generator["settings"]["structure_overrides"] = json!(sets(w)),
        Some("flint:plugin") => generator["structures"] = json!(sets(w)),
        _ => {}
    }
}

impl Sim {
    /// What a world is to be made of.
    fn plan_world(&self, plugin: &str, w: &pl::NewWorld) -> Result<Made, String> {
        let kind = w.dimension_type.as_deref().map(namespaced);
        let biome = w.biome.as_deref();
        let of = |generator: Value| json!({"type": kind.as_deref().unwrap_or("minecraft:overworld"), "generator": generator});
        if let Some(b) = biome
            && registry().biome(&namespaced(b)).is_none()
        {
            return Err(format!("unknown biome {b}"));
        }
        if let Some(none) = sets(w).into_iter().find(|s| crate::world::worldgen::structure::sets_named(std::slice::from_ref(s)).is_empty()) {
            return Err(format!("there is no set of structures {none}"));
        }
        let own = self.worlds.overworld.seed();
        let (stem, seed) = match &w.ground {
            pl::WorldGround::Empty => (of(flat(&[], biome.unwrap_or("the_void"), w)), own),
            pl::WorldGround::Flat(layers) => (of(flat(layers, biome.unwrap_or("plains"), w)), own),
            pl::WorldGround::Like(d) => {
                let d = there(*d)?;
                let like = self.worlds.made_of(d).ok_or_else(|| format!("nothing says what {} is made of", d.key()))?;
                let mut stem = like.stem;
                if let Some(k) = &kind {
                    stem["type"] = json!(k);
                }
                if let Some(b) = biome {
                    let g = &mut stem["generator"];
                    match g["type"].as_str().map(|t| t.trim_start_matches("minecraft:")) {
                        Some("noise") => g["biome_source"] = json!({"type": "minecraft:fixed", "biome": namespaced(b)}),
                        Some("flat") => g["settings"]["biome"] = json!(namespaced(b)),
                        _ => return Err(format!("{} cannot be given another biome", d.key())),
                    }
                }
                only_sets(&mut stem["generator"], w);
                (stem, like.seed)
            }
            pl::WorldGround::Copy(_) if kind.is_some() || biome.is_some() || w.seed.is_some() => {
                return Err("a copy is what the other world is: it has no dimension type, biome or seed of its own".into());
            }
            pl::WorldGround::Copy(d) => {
                let d = there(*d)?;
                return self.worlds.made_of(d).ok_or_else(|| format!("nothing says what {} is made of", d.key()));
            }
            pl::WorldGround::Own(_) if biome.is_some() => return Err("a land of one's own says itself which biomes there are".into()),
            pl::WorldGround::Own(l) => {
                let biomes: Vec<String> = l.biomes.iter().map(|b| namespaced(b)).collect();
                let mut g = lands::Plan::to_json(plugin, &l.land, &biomes, l.features);
                if l.caves {
                    g["caves"] = json!(true);
                }
                if let Some(y) = l.sea_level {
                    g["sea_level"] = json!(y);
                }
                if w.structures {
                    g["structures"] = json!(true);
                    only_sets(&mut g, w);
                }
                (of(g), own)
            }
            pl::WorldGround::Generator(_) if biome.is_some() => return Err("a generator says itself which biomes there are".into()),
            pl::WorldGround::Generator(text) => {
                let mut g = serde_json::from_str(text).map_err(|e| format!("the generator is no JSON: {e}"))?;
                only_sets(&mut g, w);
                (of(g), own)
            }
        };
        Ok(Made { stem, seed: w.seed.unwrap_or(seed), structures: w.structures, number: 0, copying: false })
    }

    /// The world a plugin asks for: the one it has of that name, else a new one.
    pub(super) fn plug_create_world(&mut self, plugin: &str, w: &pl::NewWorld) -> Result<Dim, String> {
        words::check_file_name(&w.name, "a world")?;
        let key = format!("{plugin}:{}", w.name);
        if let Some(d) = Dim::from_key(&key) {
            if self.plugins.doomed.contains(&d) {
                return Err(format!("{key} is being removed: a new one can have the name from the next tick on"));
            }
            return Ok(d);
        }
        let made = self.plan_world(plugin, w)?;
        let d = if let pl::WorldGround::Copy(from) = &w.ground {
            let from = there(*from)?;
            let d = self.copy_world(&key, made, from)?;
            log::info!("{plugin} makes the world {key}, a copy of {}", from.key());
            d
        } else {
            let d = self.worlds.make(&key, made, None)?;
            log::info!("{plugin} made the world {key}");
            self.fresh_level(d);
            d
        };
        Ok(d)
    }

    /// A new world with everything that is in `from` now.
    fn copy_world(&mut self, key: &str, made: Made, from: Dim) -> Result<Dim, String> {
        if self.plugins.doomed.contains(&from) {
            return Err(format!("{} is being removed", from.key()));
        }
        // (One that is only just being made: it has to be there first.)
        if self.worlds.opening(from) {
            self.worlds.get(from);
        }
        let dir = self.worlds.overworld.dir.clone();
        let back = self.dim();
        let open = self.worlds.opened(from).is_some();
        let mut unsaved = Vec::new();
        if open {
            // (Its chunks are saved by the thread that copies them.)
            self.enter(from);
            unsaved = self.write_mobs(false);
            self.save_level();
        }
        let size = copy::saved(&from.folder(&dir));
        let (done, entities) = std::sync::mpsc::channel();
        let made = if size > copy::LIMIT {
            Err(format!("{} is too large to be copied: {} MB are saved of it, and {} are the most", from.key(), size >> 20, copy::LIMIT >> 20))
        } else {
            self.worlds.make(key, made, Some(copy::Source { from, entities: open.then_some(entities) }))
        };
        if let (Ok(d), true) = (&made, open) {
            self.mob_store().copy(d.folder(&dir), unsaved, done);
        }
        self.enter(back);
        let d = made?;
        self.fresh_level(d);
        self.cmd.borders.copy(from, d);
        self.border_moved(d);
        self.plugins.copies.push(d);
        Ok(d)
    }

    /// Worlds that should have become copies and did not are removed again.
    pub(super) fn plugin_copies_tick(&mut self) {
        for d in std::mem::take(&mut self.plugins.copies) {
            if self.worlds.copying(d) {
                self.plugins.copies.push(d);
            } else if let Some(e) = self.worlds.copy_failed(d)
                && d.there()
            {
                log::error!("{} could not be made a copy of another world, so it goes again: {e}", d.key());
                self.plugins.doomed.push(d);
            }
        }
    }

    /// What the game keeps for each dimension starts from nothing in `d`.
    pub(super) fn fresh_level(&mut self, d: Dim) {
        self.levels[d.index()] = None;
        self.players.sleep[d.index()] = Default::default();
        let dir = self.worlds.overworld.dir.clone();
        self.forced.renew(&dir, d);
        self.cmd.borders.renew(&dir, d);
        self.border_moved(d);
        let here = |at: &(Dim, [i32; 3])| at.0 != d;
        self.gateways.retain(|at, _| here(at));
        let p = &mut self.plugins;
        p.contents.retain(|at| here(at));
        p.arrived.retain(|at| at.0 != d);
        p.cracks.retain(|c| c.dim != d);
        p.awaited.iter_mut().for_each(|a| a.chunks.retain(|c| c.0 != d));
        p.awaited.retain(|a| !a.chunks.is_empty());
        p.renewals.retain(|r| r.dim != d);
        p.redstone.heard.retain(|at, _| here(at));
        p.redstone.given.retain(|at, _| here(at));
        p.redstone.sides.retain(|at, _| here(at));
    }

    /// A plugin wants one of its worlds gone: it goes with this tick.
    pub(super) fn plug_remove_world(&mut self, plugin: &str, d: Dim) -> Result<(), String> {
        if !d.there() {
            return Err("there is no such world (any more)".into());
        }
        if !d.is_spare() || d.key().split_once(':').is_none_or(|(p, _)| p != plugin) {
            return Err(format!("{} is not a world of this plugin's", d.key()));
        }
        if self.world.spawn_as_set().dim == d {
            return Err(format!("the world spawn is in {}: put it somewhere else first (/setworldspawn)", d.key()));
        }
        if !self.plugins.doomed.contains(&d) {
            self.plugins.doomed.push(d);
        }
        Ok(())
    }

    /// The worlds plugins want gone go, but for those in `not`.
    pub(super) fn plugin_worlds_go(&mut self, not: &[Dim]) {
        let back = self.dim();
        self.enter(Dim::Overworld);
        for d in std::mem::take(&mut self.plugins.doomed) {
            if not.contains(&d) || !d.there() {
                continue;
            }
            // (Not in the middle of being copied.)
            if self.worlds.copying(d) {
                self.plugins.doomed.push(d);
                continue;
            }
            // Everyone in it goes to the world spawn. (Plugins hear of it, and may answer by
            // sending somebody back: then the world is tried again a tick later.)
            let mut ids: Vec<i32> = self.players.all().filter(|p| p.snap.dim == d).map(|p| p.snap.id).collect();
            ids.sort_unstable();
            if !ids.is_empty() && self.world.spawn_as_set().dim == d {
                log::error!("{} is not removed: the world spawn is there now", d.key());
                continue;
            }
            for id in ids {
                self.send_to_spawn(id, d);
            }
            self.enter(Dim::Overworld);
            if self.players.any_in(d) {
                self.plugins.doomed.push(d);
                continue;
            }
            if self.levels[d.index()].is_some() {
                self.enter(d);
                self.level_bars_go();
                self.mobs.close_store();
                self.enter(Dim::Overworld);
            }
            self.levels[d.index()] = None;
            match self.worlds.unmake(d) {
                Ok(()) => log::info!("The world {} is gone", d.key()),
                Err(e) => log::error!("Removing the world {}: {e}", d.key()),
            }
            self.fresh_level(d);
        }
        self.enter(if back.there() { back } else { Dim::Overworld });
    }

    /// Put a player who is in `from` at the world spawn.
    pub(super) fn send_to_spawn(&mut self, id: i32, from: Dim) {
        let Some((dead, credits)) = self.players.get(&id).map(|p| (p.dead, p.portal.won_game)) else { return };
        if credits {
            self.credits_respawn(id);
        } else if dead {
            self.respawn(id);
        }
        // (Whoever just came back to life may be out of there already.)
        if self.players.get(&id).is_some_and(|p| p.snap.dim == from) {
            let (to, [x, y, z], yaw, pitch) = self.respawn_in_world();
            self.change_dimension(id, to, Pos { x, y, z, yaw, pitch, on_ground: true }, false);
        }
    }

    // ---------- chunks plugins keep loaded ----------

    /// Keep chunks going for a plugin, wherever the players are.
    pub(super) fn plug_hold_chunks(&mut self, plugin: &str, chunks: &[pl::ChunkPos]) -> Result<(), String> {
        let list: Vec<HeldChunk> = chunks.iter().map(|c| (plugins::game_dim(c.dimension), c.x, c.z)).collect();
        for &(d, x, z) in &list {
            if !d.there() || self.plugins.doomed.contains(&d) {
                return Err("there is no such world".into());
            }
            if x.unsigned_abs() >= 1_875_000 || z.unsigned_abs() >= 1_875_000 {
                return Err(format!("chunk {x} {z} is outside the world"));
            }
        }
        let by_dim = &self.forced.by_dim;
        let new = list.iter().collect::<BTreeSet<_>>().into_iter().filter(|(d, x, z)| !by_dim[d.index()].holds(plugin, (*x, *z))).count();
        let held: usize = by_dim.iter().map(|f| f.held_by(plugin)).sum();
        if held + new > HELD {
            return Err(format!("a plugin can keep {HELD} chunks loaded, and this would make {}", held + new));
        }
        self.hold_all(plugin, &list, true);
        if !list.is_empty() {
            self.plugins.awaited.push(pl::Awaited { plugin: plugin.to_string(), chunks: list });
        }
        Ok(())
    }

    fn hold_all(&mut self, plugin: &str, list: &[HeldChunk], on: bool) {
        let mut by_dim: BTreeMap<Dim, Vec<(i32, i32)>> = BTreeMap::new();
        list.iter().for_each(|&(d, x, z)| by_dim.entry(d).or_default().push((x, z)));
        for (d, chunks) in by_dim {
            self.forced.by_dim[d.index()].hold(plugin, &chunks, on);
        }
    }

    pub(super) fn plug_release_chunks(&mut self, plugin: &str, chunks: &[pl::ChunkPos]) {
        let list: Vec<HeldChunk> = chunks.iter().map(|c| (plugins::game_dim(c.dimension), c.x, c.z)).filter(|c| c.0.there()).collect();
        self.hold_all(plugin, &list, false);
        // (Nobody waits for what is given up.)
        let given_up: BTreeSet<HeldChunk> = list.into_iter().collect();
        for a in self.plugins.awaited.iter_mut().filter(|a| a.plugin == plugin) {
            a.chunks.retain(|c| !given_up.contains(c));
        }
        self.plugins.awaited.retain(|a| !a.chunks.is_empty());
    }

    /// Bring in the chunks plugins wait for, and tell them of those that are there with all who
    /// live in them.
    pub(super) fn plugin_chunks_tick(&mut self) {
        let back = self.place();
        let mut ready = Vec::new();
        for a in std::mem::take(&mut self.plugins.awaited) {
            let mut missing = 0;
            // (All of them are asked for, not just the first that is missing.)
            for &(d, x, z) in &a.chunks {
                if self.worlds.opening(d) {
                    missing += 1;
                    continue;
                }
                // (To the area it is in, or to the whole level.)
                let corner = [x as f64 * 16.0, z as f64 * 16.0];
                if !self.goes_between(d, corner, corner.map(|v| v + 15.0)) || self.dim() != d {
                    self.enter(d);
                }
                missing += !(self.world.load_if_ready(ChunkPos { x, z }) && self.entities_loaded((x, z))) as usize;
            }
            if missing == 0 { ready.push(a) } else { self.plugins.awaited.push(a) }
        }
        self.go_back(back);
        for a in ready {
            let chunks: Vec<pl::ChunkPos> = a.chunks.iter().map(|&(d, x, z)| pl::ChunkPos { dimension: plugins::api_dim(d), x, z }).collect();
            self.with_plugins(|rt, h| rt.on_chunks_ready(h, &a.plugin, &chunks));
        }
    }

    /// `/fill` for plugins.
    pub(super) fn plug_fill_blocks(&mut self, from: pl::BlockPos, to: pl::BlockPos, block: &str) -> Result<u32, String> {
        if from.dimension != to.dimension {
            return Err("the corners are in two dimensions".into());
        }
        let (a, b) = (self.plug_block(from)?, self.plug_block(to)?);
        let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
        let volume: i64 = (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product();
        if volume > FILL {
            return Err(format!("{volume} blocks are too many at a time: at most {FILL}"));
        }
        let mut chunks = (lo[0] >> 4..=hi[0] >> 4).flat_map(|x| (lo[2] >> 4..=hi[2] >> 4).map(move |z| ChunkPos { x, z }));
        if !chunks.all(|c| self.world.is_loaded(c)) {
            return Err("not all of it is loaded".into());
        }
        let block = super::plugins::block_input(block)?;
        let mut changed = Vec::new();
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let old = self.world.get_block(x, y, z);
                    if self.place_input(&block, [x, y, z], false) {
                        changed.push(([x, y, z], old));
                    }
                }
            }
        }
        for &(at, old) in &changed {
            self.update_neighbours_on_block_set(at, old);
        }
        self.send_block_changes();
        Ok(changed.len() as u32)
    }

    /// The plugins stop: nothing is kept loaded for them any more.
    pub(super) fn plugin_chunks_clear(&mut self) {
        self.plugins.awaited.clear();
        self.plugins.renewals.clear();
        self.forced.by_dim.iter_mut().for_each(|f| f.let_go());
    }

    /// Whether the game has something to do for plugins' worlds though nobody is online.
    pub(super) fn plugin_worlds_wait(&self) -> bool {
        !self.plugins.awaited.is_empty() || !self.plugins.renewals.is_empty() || !self.plugins.doomed.is_empty() || !self.plugins.copies.is_empty()
    }
}
