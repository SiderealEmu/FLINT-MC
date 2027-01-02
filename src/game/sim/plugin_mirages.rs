//! What only one player sees, or only a few: blocks a plugin shows in place of the real ones
//! (`show-blocks`), and entities that only some players are sent (`set-seen-by`).

use super::plugins::{api_pos, block_state, game_dim, state_string};
use super::*;
use crate::game::mirage::Sea;
use crate::plugin::{self as pl, Ev};
use crate::world::dim::Dim;
use std::collections::BTreeMap;

/// How many blocks one player can be shown at a time.
const MOST: usize = 65536;
/// In how many chunks one player can be shown another sea.
const MOST_SEAS: usize = 16384;
/// In how many their leaves can shake as in a storm.
const MOST_STORMY: usize = 1024;

impl Player {
    /// What plugins show them at a place, if it is something else than there is.
    pub fn shown_at(&self, dim: Dim, pos: [i32; 3]) -> Option<u16> {
        let sea = || self.seas.get(&(dim, ChunkPos::of_block(pos[0], pos[2])))?.at(pos);
        self.mirages.get(&(dim, pos)).copied().or_else(sea)
    }

    pub fn is_shown_things(&self) -> bool {
        !self.mirages.is_empty() || !self.seas.is_empty()
    }
}

/// And how many lights of one plugin.
const MOST_LIGHTS: usize = 256;

impl Sim {
    // ---------- blocks ----------

    /// Show a player blocks that are not there (None: the real one again). All of them or, when
    /// something is wrong with one, none.
    /// `now`: told and drawn as fast as can be, whatever it costs.
    pub(super) fn plug_show_blocks(&mut self, id: i32, blocks: &[pl::ShownBlock], now: bool) -> Result<(), String> {
        let mut list = Vec::with_capacity(blocks.len());
        // (Often the same block over and over.)
        let mut last: Option<(&str, u16)> = None;
        for b in blocks {
            let dim = game_dim(b.pos.dimension);
            if !(dim.min_y()..dim.max_y()).contains(&b.pos.y) || b.pos.x.unsigned_abs() >= 30_000_000 || b.pos.z.unsigned_abs() >= 30_000_000 {
                return Err(format!("{} {} {} is outside the world", b.pos.x, b.pos.y, b.pos.z));
            }
            let state = match (&b.block, last) {
                (None, _) => None,
                (Some(b), Some((name, state))) if b == name => Some(state),
                (Some(b), _) => {
                    let state = block_state(b)?;
                    last = Some((b, state));
                    Some(state)
                }
            };
            list.push(((dim, [b.pos.x, b.pos.y, b.pos.z]), state));
        }
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let new = list.iter().filter(|(at, state)| state.is_some() && !p.mirages.contains_key(at)).count();
        if p.mirages.len() + new > MOST {
            return Err(format!("one player can be shown {MOST} blocks at most"));
        }
        let here = p.snap.dim;
        let mut tell = Vec::new();
        for (at, state) in list {
            let was = match state {
                Some(state) => p.mirages.insert(at, state),
                None => p.mirages.remove(&at),
            };
            if was != state && at.0 == here {
                tell.push((at.1, state, was));
            }
        }
        self.tell_mirages(id, tell, now);
        Ok(())
    }

    /// Show a player the sea of some chunks higher or lower than it is.
    pub(super) fn plug_show_sea(&mut self, id: i32, chunks: &[pl::ShownSea]) -> Result<(), String> {
        self.show_seas(id, chunks.iter().map(|c| (c, None)))
    }

    /// The same with something on top of it here and there.
    pub(super) fn plug_show_covered_sea(&mut self, id: i32, covers: &[String], chunks: &[pl::CoveredSea]) -> Result<(), String> {
        let covers = covers.iter().map(|b| block_state(b)).collect::<Result<Vec<u16>, String>>()?;
        let mut list = Vec::with_capacity(chunks.len());
        for c in chunks {
            let cover = match c.cover.len() {
                0 => None,
                256 => {
                    let mut states = Box::new([crate::data::generated::AIR; 256]);
                    for (state, n) in states.iter_mut().zip(&c.cover).filter(|(_, n)| **n > 0) {
                        *state = *covers.get(*n as usize - 1).ok_or_else(|| format!("there is no cover {n}, only {}", covers.len()))?;
                    }
                    states.iter().any(|s| *s != crate::data::generated::AIR).then_some(states)
                }
                n => return Err(format!("the cover of a chunk has 256 places, not {n}")),
            };
            list.push((&c.sea, cover));
        }
        self.show_seas(id, list.into_iter())
    }

    fn show_seas<'a>(&mut self, id: i32, chunks: impl Iterator<Item = (&'a pl::ShownSea, Option<Box<[u16; 256]>>)>) -> Result<(), String> {
        let mut list = Vec::with_capacity(chunks.size_hint().0);
        for (c, cover) in chunks {
            let (dim, x, z) = (game_dim(c.chunk.dimension), c.chunk.x, c.chunk.z);
            let (low, high) = c.heights.iter().fold((0, 0), |(l, h), v| (v.div_euclid(8).min(l), v.div_euclid(8).max(h)));
            let inside = |y: i64| (dim.min_y() as i64..dim.max_y() as i64).contains(&y);
            if x.unsigned_abs() >= 1_875_000 || z.unsigned_abs() >= 1_875_000 || !inside(c.y as i64 + low as i64) || !inside(c.y as i64 + high as i64 + 2) {
                return Err(format!("the sea at {} of chunk {x} {z} is outside the world", c.y));
            }
            let sea = match <[i8; 256]>::try_from(&c.heights[..]) {
                Ok(high) => (cover.is_some() || high.iter().any(|h| *h != 0)).then(|| Arc::new(Sea { y: c.y, high, cover })),
                Err(_) if c.heights.is_empty() => None,
                Err(_) => return Err(format!("the sea of a chunk has 256 heights, not {}", c.heights.len())),
            };
            list.push(((dim, ChunkPos { x, z }), sea));
        }
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let new = list.iter().filter(|(at, sea)| sea.is_some() && !p.seas.contains_key(at)).count();
        if p.seas.len() + new > MOST_SEAS {
            return Err(format!("one player can be shown another sea in {MOST_SEAS} chunks at most"));
        }
        let here = p.snap.dim;
        let mut tell = Vec::new();
        for (at, sea) in list {
            let was = match &sea {
                Some(sea) => p.seas.insert(at, sea.clone()),
                None => p.seas.remove(&at),
            };
            if was != sea && at.0 == here {
                tell.push((at.1, sea));
            }
        }
        if !tell.is_empty() {
            p.send(Event::Seas(tell.into()));
        }
        Ok(())
    }

    /// A player sees the sea as it is again.
    pub(super) fn plug_still_sea(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.seas.is_empty()) else { return };
        let here = p.snap.dim;
        let gone = std::mem::take(&mut p.seas);
        p.send(Event::Seas(gone.into_keys().filter(|(dim, _)| *dim == here).map(|(_, at)| (at, None)).collect()));
    }

    /// The chunks whose leaves a player sees shake as in a storm from now on.
    pub(super) fn plug_show_storm_leaves(&mut self, id: i32, chunks: &[pl::ChunkPos]) -> Result<(), String> {
        if chunks.len() > MOST_STORMY {
            return Err(format!("leaves can shake in {MOST_STORMY} chunks at most for one player"));
        }
        if !chunks.is_empty() && !crate::data::leaves::can_storm() {
            return Err("leaves do not move here: no plugin's content has them do so (`leaves-in-wind`), or the game's pictures of them could not be had".into());
        }
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let now = chunks.iter().map(|c| (game_dim(c.dimension), ChunkPos { x: c.x, z: c.z })).collect();
        let was = std::mem::replace(&mut p.storm_leaves, now);
        let now = Self::storm_in(p, p.snap.dim);
        if now.len() != was.iter().filter(|(dim, _)| *dim == p.snap.dim).count() || now.iter().any(|at| !was.contains(&(p.snap.dim, *at))) {
            p.send(Event::StormLeaves(Arc::new(now)));
        }
        Ok(())
    }

    /// Their leaves only move as they do everywhere.
    pub(super) fn plug_calm_leaves(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| !p.storm_leaves.is_empty()) {
            let _ = self.plug_show_storm_leaves(id, &[]);
        }
    }

    fn storm_in(p: &Player, dim: Dim) -> std::collections::HashSet<ChunkPos> {
        p.storm_leaves.iter().filter(|(d, _)| *d == dim).map(|(_, at)| *at).collect()
    }

    /// A player sees everything as it is again.
    pub(super) fn plug_show_real(&mut self, id: i32) {
        self.plug_still_sea(id);
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.mirages.is_empty()) else { return };
        let here = p.snap.dim;
        let gone = std::mem::take(&mut p.mirages);
        let tell = gone.into_iter().filter(|((dim, _), _)| *dim == here).map(|((_, pos), was)| (pos, None, Some(was))).collect();
        self.tell_mirages(id, tell, false);
    }

    /// They see what is at these places again.
    pub(super) fn plug_show_these_real(&mut self, id: i32, at: &[(Dim, [i32; 3])]) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let here = p.snap.dim;
        let gone = at.iter().filter_map(|a| Some((a, p.mirages.remove(a)?)));
        let tell = gone.filter(|((dim, _), _)| *dim == here).map(|((_, pos), was)| (*pos, None, Some(was))).collect();
        self.tell_mirages(id, tell, false);
    }

    /// Tells a player of places: what they are shown there now, and what they were. `at_once`: in one go, as
    /// far as the real ones hold nothing of their own.
    fn tell_mirages(&mut self, id: i32, list: Vec<([i32; 3], Option<u16>, Option<u16>)>, at_once: bool) {
        if list.is_empty() {
            return;
        }
        self.enter_player(id);
        // Water in the second layer (of Bedrock's blocks) is only spoken of where there is or was some.
        let mut list: Vec<_> = list
            .into_iter()
            .map(|(pos, now, was)| {
                let loaded = || self.world.is_loaded(ChunkPos::of_block(pos[0], pos[2]));
                let real = || loaded().then(|| self.world.get_block(pos[0], pos[1], pos[2]));
                let wet = |state: Option<u16>| state.or_else(real).is_none_or(crate::world::encode::bedrock_water_layer);
                (pos, now, wet(now) || wet(was))
            })
            .collect();
        if at_once {
            let holds = |pos: [i32; 3]| {
                let loaded = self.world.is_loaded(ChunkPos::of_block(pos[0], pos[2]));
                loaded && self.block_resent_event(pos, self.world.get_block(pos[0], pos[1], pos[2])).is_some()
            };
            let (slow, now): (Vec<_>, Vec<_>) = list.into_iter().partition(|(pos, state, _)| state.is_none() && holds(*pos));
            if let Some(p) = self.players.get(&id).filter(|_| !now.is_empty()) {
                p.send(Event::MiragesNow(now.into()));
            }
            if slow.is_empty() {
                return;
            }
            list = slow;
        }
        let real: Vec<([i32; 3], bool)> = list.iter().filter(|(_, state, _)| state.is_none()).map(|&(pos, _, layer)| (pos, layer)).collect();
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Mirages(list.into()));
        }
        // The real ones, with what is in them (a sign's words).
        let mut plain: BTreeMap<[i32; 3], Vec<(u16, u16, bool)>> = BTreeMap::new();
        for (pos, layer) in real {
            if !self.world.is_loaded(ChunkPos::of_block(pos[0], pos[2])) {
                continue;
            }
            let state = self.world.get_block(pos[0], pos[1], pos[2]);
            if self.block_resent_event(pos, state).is_some() {
                self.resend_block(id, pos);
            } else {
                plain.entry(SectionChange::section_of(pos)).or_default().push((SectionChange::pack(pos), state, layer));
            }
        }
        // (Those of a section go together: a plugin may show whole waves of them.)
        let Some(p) = self.players.get(&id) else { return };
        for (section, blocks) in plain {
            let change = SectionChange::new(section, blocks);
            p.send(match change.blocks[..] {
                [(at, state, layer)] => {
                    let [x, y, z] = change.pos(at);
                    Event::BlockChanged { x, y, z, state, layer }
                }
                _ => Event::BlocksChanged(change),
            });
        }
    }

    /// A player is in another dimension now: their connection hears what they are shown there.
    pub(super) fn mirages_there(&self, p: &Player, dim: Dim) {
        let list: Vec<_> = p.mirages.iter().filter(|((d, _), _)| *d == dim).map(|(&(_, pos), &state)| (pos, Some(state), true)).collect();
        if !list.is_empty() {
            p.send(Event::Mirages(list.into()));
        }
        let seas: Vec<_> = p.seas.iter().filter(|((d, _), _)| *d == dim).map(|(&(_, at), sea)| (at, Some(sea.clone()))).collect();
        if !seas.is_empty() {
            p.send(Event::Seas(seas.into()));
        }
        let storm = Self::storm_in(p, dim);
        if !storm.is_empty() {
            p.send(Event::StormLeaves(Arc::new(storm)));
        }
        let lights = Self::lights_in(p, dim);
        if !lights.is_empty() {
            p.send(Event::Lights(Arc::new(lights)));
        }
        Self::drawings_there(p, dim);
    }

    /// What a player is shown in place of the block at `pos` of the level they are in.
    fn mirage(&self, id: i32, pos: [i32; 3]) -> Option<u16> {
        let p = self.players.get(&id).filter(|p| p.is_shown_things())?;
        p.shown_at(p.snap.dim, pos)
    }

    /// Whether the player is shown something else than there is anywhere in this box.
    pub(super) fn mirage_near(&self, p: &Player, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let dim = p.snap.dim;
        let end = (dim, [hi[0], i32::MAX, i32::MAX]);
        let blocks = || p.mirages.range((dim, [lo[0], i32::MIN, i32::MIN])..=end).any(|(&(_, at), _)| (0..3).all(|a| (lo[a]..=hi[a]).contains(&at[a])));
        let sea = |x: i32, z: i32| {
            let Some(s) = p.seas.get(&(dim, ChunkPos { x, z })) else { return false };
            s.differs([lo[0].max(x * 16), lo[1].max(s.y - 16), lo[2].max(z * 16)], [hi[0].min(x * 16 + 15), hi[1].min(s.y + 16), hi[2].min(z * 16 + 15)])
        };
        let seas = || (lo[0] >> 4..=hi[0] >> 4).any(|x| (lo[2] >> 4..=hi[2] >> 4).any(|z| sea(x, z)));
        !p.mirages.is_empty() && blocks() || !p.seas.is_empty() && seas()
    }

    /// Whether a boat's driver is shown other blocks around it than there are: then it floats on the
    /// water that their game sees, though the real one may be over it.
    pub(super) fn floats_on_shown(&self, vehicle: i32) -> bool {
        let Some(m) = self.mobs.list.get(&vehicle).filter(|m| crate::game::mob::vehicle::boat::is_boat(m.ty)) else { return false };
        let Some(p) = m.controller.and_then(|c| self.players.get(&c)) else { return false };
        let bb = m.bb();
        self.mirage_near(p, bb.min.map(|v| v.floor() as i32), bb.max.map(|v| v.ceil() as i32))
    }

    /// A player digs. True when it is at a block that only they are shown: the plugins hear of it,
    /// and nothing else comes of it.
    pub(super) fn mirage_dug(&mut self, id: i32, pos: [i32; 3], action: Dig) -> bool {
        let shown = self.mirage(id, pos);
        let (now, world) = (self.tick, self.world.clone());
        if let Some(p) = self.players.get_mut(&id) {
            let begins = shown.filter(|_| action == Dig::Start);
            p.at_mirage = begins.map(|state| (now, p.gamemode != 1 && destroy_progress(&world, p, state) < 1.0));
        }
        let Some(state) = shown else { return false };
        if action == Dig::Abort {
            return true;
        }
        // Their game takes it for broken now, or soon will.
        self.resend_block(id, pos);
        if action == Dig::Start {
            self.mirage_clicked(id, pos, state, true);
        }
        true
    }

    /// The same for the button that uses things.
    pub(super) fn mirage_used(&mut self, id: i32, hand: u8, pos: [i32; 3], face: u8) -> bool {
        let Some(state) = self.mirage(id, pos) else { return false };
        // Their game may have put a block against it.
        self.resend_block(id, pos);
        self.resend_block(id, commands::face_step(pos, face.min(5)));
        if hand == 0 {
            self.mirage_clicked(id, pos, state, false);
        }
        true
    }

    fn mirage_clicked(&mut self, id: i32, pos: [i32; 3], state: u16, attack: bool) {
        if !self.plugins.wants(Ev::ShownBlockClick) {
            return;
        }
        let far = |p: &Player| p.dead || p.gamemode == 3 || !in_reach(p, pos[0], pos[1], pos[2], self.s.combat.block_reach_buffer);
        if self.players.get(&id).is_none_or(far) {
            return;
        }
        let Some(player) = self.api_player(id) else { return };
        let (at, block) = (api_pos(pos, self.dim()), state_string(state));
        self.with_plugins(|rt, h| rt.on_shown_block_click(h, &player, at, &block, attack));
    }

    // ---------- lights ----------

    /// The lights a plugin shows a player from now on, in place of those it showed before.
    pub(super) fn plug_show_lights(&mut self, plugin: &str, id: i32, lights: Vec<pl::ShownLight>) -> Result<(), String> {
        if lights.len() > MOST_LIGHTS {
            return Err(format!("{} lights are more than the {MOST_LIGHTS} one player can be shown", lights.len()));
        }
        if let Some(l) = lights.iter().find(|l| !(1..=15).contains(&l.level)) {
            return Err(format!("a light of {} is not between 1 and 15", l.level));
        }
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let was = Self::lights_in(p, p.snap.dim);
        if lights.is_empty() {
            p.lights.remove(plugin);
        } else {
            p.lights.insert(plugin.into(), lights);
        }
        let now = Self::lights_in(p, p.snap.dim);
        if was != now {
            p.send(Event::Lights(Arc::new(now)));
        }
        Ok(())
    }

    /// What a player is shown of all plugins' lights in a dimension: where there are two, the brighter.
    pub(super) fn lights_in(p: &Player, dim: Dim) -> crate::game::mirage::Lights {
        let mut out = crate::game::mirage::Lights::new();
        for l in p.lights.values().flatten().filter(|l| game_dim(l.pos.dimension) == dim) {
            let level = out.entry([l.pos.x, l.pos.y, l.pos.z]).or_default();
            *level = l.level.max(*level);
        }
        if let Some(Lid::Blocks(over)) = &p.lid {
            out.extend(over.iter().map(|&at| (at, crate::game::mirage::LID)));
        }
        out
    }

    /// The plugins stop.
    pub(super) fn plug_lights_out(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.lights.is_empty()) else { return };
        p.lights.clear();
        p.send(Event::Lights(Arc::new(Self::lights_in(p, p.snap.dim))));
    }

    // ---------- entities ----------

    /// Let only these players see an entity (None: everybody).
    pub(super) fn plug_set_seen_by(&mut self, id: i32, players: Option<Vec<String>>) -> Result<(), String> {
        if self.players.contains_key(&id) {
            return Err("that is a player: hide-player and keep-out-of-view are for those".into());
        }
        let by = match players {
            None => None,
            Some(list) => {
                let mut uuids = Vec::with_capacity(list.len());
                for u in &list {
                    uuids.push(Uuid::parse_str(u).map_err(|_| format!("{u} is not a UUID"))?);
                }
                uuids.sort_unstable();
                uuids.dedup();
                Some(Arc::<[Uuid]>::from(uuids))
            }
        };
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        match (self.mobs.list.get_mut(&id), self.entities.get_mut(&id)) {
            (Some(m), _) => m.seen_by = by,
            (None, Some(e)) if by.is_some() || e.more.is_some() => e.more_mut().seen_by = by,
            _ => {}
        }
        Ok(())
    }

    /// Whether the world keeps an entity, or it is gone when its chunk goes out of play.
    pub(super) fn plug_set_saved(&mut self, id: i32, saved: bool) -> Result<(), String> {
        if self.players.contains_key(&id) {
            return Err("that is a player".into());
        }
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        match (self.mobs.list.get_mut(&id), self.entities.get_mut(&id)) {
            (Some(m), _) => m.unsaved = !saved,
            (None, Some(e)) if !saved || e.more.is_some() => e.more_mut().unsaved = !saved,
            _ => {}
        }
        Ok(())
    }

    /// The plugins stop, and what they made for the moment goes with them.
    pub(super) fn plugin_entities_clear(&mut self) {
        self.plugin_entities_go(|_| true);
    }

    /// The same for some of them.
    pub(super) fn plugin_entities_go(&mut self, which: impl Fn(i32) -> bool) {
        self.each_level(|s| {
            for m in s.mobs.list.values_mut().filter(|m| m.unsaved && which(m.id)) {
                m.removed = true;
            }
            let mut gone: Vec<i32> = s.entities.iter().filter(|(id, e)| e.unsaved() && which(**id)).map(|(id, _)| *id).collect();
            gone.sort_unstable();
            for id in &gone {
                s.remove_light(*id);
            }
            if !gone.is_empty() {
                s.broadcast(Event::EntitiesRemoved(gone));
            }
        });
    }

    pub(super) fn plug_seen_by(&mut self, id: i32) -> Option<Vec<String>> {
        if self.players.contains_key(&id) || !self.plug_find(id) {
            return None;
        }
        let by = match self.mobs.list.get(&id) {
            Some(m) => m.seen_by.as_ref(),
            None => self.entities.get(&id)?.seen_by(),
        };
        Some(by?.iter().map(|u| u.to_string()).collect())
    }
}
