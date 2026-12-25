//! What blocks give off by themselves because a plugin said so (`set-block-effects`): each player
//! is shown the flames, the smoke and the hum of those that are near.

use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::mob::decor::moving;
use crate::game::turn;
use crate::plugin::BlockEffect;
use crate::plugin::effects::{Effects, FAR, Found, NEAR, Shown};
use crate::world::follow::find;

/// What was found in a chunk is looked for again after so many ticks.
const LOOK_AGAIN: u64 = 20;
/// What moves is looked at every so many ticks.
const STRUCTURES_EVERY: u64 = 4;
/// So many blocks of a chunk can give something off.
const MOST_IN_CHUNK: usize = 4096;
/// A player is shown so many effects a tick at most.
const MOST_A_TICK: usize = 12;

impl Sim {
    pub(super) fn plug_set_block_effects(&mut self, plugin: &str, blocks: &str, effects: Vec<BlockEffect>) -> Result<(), String> {
        self.plugins.effects.set(plugin, blocks, effects)
    }

    /// Between two ticks of the levels. For the blocks of the world no level is made the active one,
    /// and for those of structures none that is split into areas is put together.
    pub(super) fn block_effects_tick(&mut self) {
        let mut who: Vec<(i32, Dim, [f64; 3])> = self.players.all().map(|p| (p.snap.id, p.snap.dim, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z])).collect();
        who.sort_by_key(|w| w.0);
        let mut shown = if self.tick % STRUCTURES_EVERY == 0 { self.structures_give_off(&who) } else { nothing_for(&who) };
        for ((id, dim, at), shown) in who.into_iter().zip(&mut shown) {
            if let Some(world) = self.worlds.opened(dim) {
                blocks_give_off(&world, dim, at, self.tick, &mut self.plugins.effects, shown);
            }
            // (Nobody counts the flames of a hundred torches.)
            while shown.len() > MOST_A_TICK {
                shown.swap_remove(fastrand::usize(..shown.len()));
            }
            let Some(p) = self.players.get(&id).filter(|_| !shown.is_empty()) else { continue };
            for event in shown.drain(..) {
                p.send(Event::Cmd(Arc::new(event)));
            }
        }
        if self.tick % 200 == 0 {
            let old = self.tick.saturating_sub(LOOK_AGAIN);
            self.plugins.effects.found.retain(|_, f| f.at >= old);
        }
    }

    /// What the blocks of moving structures show to each of these players.
    fn structures_give_off(&mut self, who: &[(i32, Dim, [f64; 3])]) -> Vec<Vec<CmdEvent>> {
        let mut shown = nothing_for(who);
        let back = self.place();
        for dim in self.open_levels() {
            if who.iter().any(|w| w.1 == dim) {
                self.in_each_area(dim, |s| s.structures_here_give_off(dim, who, &mut shown));
            }
        }
        self.go_back(back);
        shown
    }

    fn structures_here_give_off(&mut self, dim: Dim, who: &[(i32, Dim, [f64; 3])], shown: &mut [Vec<CmdEvent>]) {
        let effects = &mut self.plugins.effects;
        for id in self.mobs.moving.keys() {
            let Some(m) = self.mobs.list.get(id).filter(|m| !m.removed) else { continue };
            let Some(ship) = moving::of(m) else { continue };
            let reach = (FAR + ship.radius()).powi(2);
            if !who.iter().any(|w| w.1 == dim && apart(w.2, m.pos) <= reach) {
                continue;
            }
            let parts: Vec<([i32; 3], u16)> = ship.parts.iter().filter(|p| effects.states().has(p.state)).map(|p| (p.at, p.state)).collect();
            for (part, state) in parts {
                let middle = ship.out(m.pos, part.map(f64::from));
                for (w, shown) in who.iter().zip(shown.iter_mut()).filter(|(w, _)| w.1 == dim) {
                    let lots = |one_in| fastrand::u32(..one_in) < STRUCTURES_EVERY as u32;
                    for s in given_off(effects, state, apart(w.2, middle), lots) {
                        shown.push(s.on_structure(part, |p| ship.out(m.pos, p), |way| turn::turned(ship.turn, way), fastrand::i64(..)));
                    }
                }
            }
        }
    }
}

/// A list for each of them.
fn nothing_for<T>(who: &[T]) -> Vec<Vec<CmdEvent>> {
    who.iter().map(|_| Vec::new()).collect()
}

/// How far two points are apart, squared.
fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// Which of the effects of a block somebody is shown whose distance from it is this (squared):
/// `lots` draws one of so many.
fn given_off(effects: &mut Effects, state: u16, far: f64, lots: impl Fn(u32) -> bool) -> Vec<Shown> {
    if far > FAR * FAR {
        return Vec::new();
    }
    let one_in = |s: &Shown| if s.is_sound() || far <= NEAR * NEAR { s.one_in } else { s.one_in * 4 };
    effects.of(state).iter().filter(|s| far <= s.range * s.range && lots(one_in(s))).cloned().collect()
}

/// Draw by lot what the blocks of a world show to somebody at `at` this tick.
fn blocks_give_off(world: &World, dim: Dim, at: [f64; 3], tick: u64, effects: &mut Effects, shown: &mut Vec<CmdEvent>) {
    let chunks = |v: f64| (v - FAR).floor() as i32 >> 4..=(v + FAR).floor() as i32 >> 4;
    for (x, z) in chunks(at[0]).flat_map(|x| chunks(at[2]).map(move |z| (x, z))) {
        for &(p, state) in effects_in(world, (dim, x, z), tick, effects).iter() {
            let given = given_off(effects, state, apart(p.map(|v| v as f64 + 0.5), at), |one_in| fastrand::u32(..one_in) == 0);
            // (Not from a block that went since it was found.)
            if !given.is_empty() && world.get_block(p[0], p[1], p[2]) == state {
                shown.extend(given.iter().map(|s| s.event(p, fastrand::i64(..))));
            }
        }
    }
}

/// The blocks of a chunk that give something off, as they were a moment ago.
fn effects_in(world: &World, at: (Dim, i32, i32), tick: u64, effects: &mut Effects) -> Arc<[([i32; 3], u16)]> {
    if let Some(found) = effects.found.get(&at).filter(|f| tick < f.at + LOOK_AGAIN) {
        return found.places.clone();
    }
    let (_, x, z) = at;
    let states = effects.states();
    let places: Arc<[_]> = world.with_loaded_chunk(ChunkPos { x, z }, |c| find(c, [x, z], states, MOST_IN_CHUNK)).unwrap_or_default().into();
    effects.found.insert(at, Found { at: tick, places: places.clone() });
    places
}
