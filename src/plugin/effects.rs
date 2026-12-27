//! What blocks give off by themselves because a plugin said so (`set-block-effects`, API 0.117):
//! the flame of a torch, the smoke of a chimney, the hum of a machine. The server shows it to who is
//! near, now and then, as Java clients do on their own for the game's blocks.

use super::sparks::{self, Burst, Options};
use super::{BlockEffect, GivenOff};
use crate::command::reader::Reader;
use crate::command::snbt::parse_compound;
use crate::data::blocks::registry;
use crate::data::items;
use crate::data::places::is_other;
use crate::game::command_out::CmdEvent;
use crate::game::particle::{self, Particle};
use crate::world::dim::Dim;
use crate::world::follow::States;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// So many kinds of blocks one plugin can give effects, and so many effects each.
const MOST_KINDS: usize = 256;
const MOST_EFFECTS: usize = 16;
/// The rarest an effect can be: once an hour.
const RAREST: u32 = 72_000;
/// As far from its block an effect can be, in blocks each way.
const REACH: f64 = 4.0;
/// So many particles one can show at once.
const MOST_AT_ONCE: u32 = 64;

/// Players this near see an effect as often as it says,
pub const NEAR: f64 = 16.0;
/// and those this near a quarter as often. (Java clients show no particles further away.)
pub const FAR: f64 = 32.0;

type Place = [i32; 3];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum What {
    Own(String, Options),
    Game(Particle),
    Sound { id: String, range: Option<f32>, category: u8, volume: f32, pitch: f32 },
}

impl What {
    /// A sound of a plugin's own, or one of the game's, which goes into this category.
    pub fn sound(id: String, volume: f32, pitch: f32, category: u8) -> What {
        let all = super::content::get();
        let own = all.as_ref().and_then(|c| c.sound(&id));
        let (range, category) = (own.map(|s| s.range as f32), own.map_or(category, |s| super::sounds::category(s.category)));
        What::Sound { id, range, category, volume, pitch }
    }

    pub fn told(&self, pos: [f64; 3], spread: [f32; 3], speed: f32, count: i32, seed: i64) -> CmdEvent {
        match self {
            What::Own(id, Options { tint, scale, given }) => {
                CmdEvent::Burst(Burst { id: id.clone(), tint: *tint, scale: *scale, force: false, pos, spread, speed, count, given: given.clone() })
            }
            What::Game(particle) => CmdEvent::Particle { particle: particle.clone(), force: false, pos, delta: spread, speed, count },
            What::Sound { id, range, category, volume, pitch } => {
                CmdEvent::Sound { id: id.clone(), range: *range, category: *category, pos, volume: *volume, pitch: *pitch, seed }
            }
        }
    }

    /// How far away players are told of it.
    pub fn range(&self) -> f64 {
        match self {
            What::Sound { range, volume, .. } => range.unwrap_or(16.0) as f64 * volume.max(1.0) as f64,
            _ => FAR,
        }
    }
}

/// One effect, checked.
struct Effect {
    what: What,
    count: i32,
    speed: f32,
    spread: [f64; 3],
    /// From the middle of the block, as it is made.
    at: [f64; 3],
    one_in: u32,
}

/// The same for one state of a block, turned as the block is.
#[derive(Clone)]
pub struct Shown {
    effect: Arc<Effect>,
    /// From the lower corner of the block.
    at: [f64; 3],
    spread: [f32; 3],
    pub one_in: u32,
    /// How far it reaches.
    pub range: f64,
}

impl Shown {
    /// What a player is told when the block at `p` gives it off.
    pub fn event(&self, p: Place, seed: i64) -> CmdEvent {
        self.told(std::array::from_fn(|i| p[i] as f64 + self.at[i]), self.spread, seed)
    }

    /// The same for a block of a moving structure: `out` says where a point of the structure is in
    /// the world, and `turned` which way one of its ways goes.
    pub fn on_structure(&self, p: Place, out: impl Fn([f64; 3]) -> [f64; 3], turned: impl Fn([f64; 3]) -> [f64; 3], seed: i64) -> CmdEvent {
        // (Its points are counted from the middle of a block.)
        let pos = out(std::array::from_fn(|i| p[i] as f64 + self.at[i] - 0.5));
        let spread = if self.effect.count == 0 { turned(self.spread.map(f64::from)).map(|v| v as f32) } else { self.spread };
        self.told(pos, spread, seed)
    }

    fn told(&self, pos: [f64; 3], spread: [f32; 3], seed: i64) -> CmdEvent {
        self.effect.what.told(pos, spread, self.effect.speed, self.effect.count, seed)
    }

    pub fn is_sound(&self) -> bool {
        matches!(self.effect.what, What::Sound { .. })
    }
}

struct Kind {
    plugin: String,
    blocks: String,
    states: States,
    effects: Vec<Arc<Effect>>,
}

/// The blocks of a chunk that give something off, as they were a moment ago.
pub struct Found {
    pub at: u64,
    pub places: Arc<[(Place, u16)]>,
}

/// All that blocks give off.
#[derive(Default)]
pub struct Effects {
    kinds: Vec<Kind>,
    all: States,
    /// By state, made when one is first seen.
    shown: FxHashMap<u16, Arc<[Shown]>>,
    pub found: FxHashMap<(Dim, i32, i32), Found>,
}

impl Effects {
    #[inline]
    pub fn any(&self) -> bool {
        !self.kinds.is_empty()
    }

    pub fn states(&self) -> &States {
        &self.all
    }

    pub fn clear(&mut self) {
        *self = Effects::default();
    }

    pub fn forget(&mut self, plugin: &str) {
        self.kinds.retain(|k| k.plugin != plugin);
        self.changed();
    }

    /// The blocks a plugin names so give this off from now on, and nothing it said before of the same.
    pub fn set(&mut self, plugin: &str, blocks: &str, effects: Vec<BlockEffect>) -> Result<(), String> {
        let states = states_of(blocks)?;
        if effects.len() > MOST_EFFECTS {
            return Err(format!("{} effects are more than the {MOST_EFFECTS} that blocks can have", effects.len()));
        }
        let effects = effects.into_iter().map(|e| read(e).map(Arc::new)).collect::<Result<Vec<_>, _>>()?;
        let said = |k: &Kind| k.plugin == plugin && k.blocks == blocks;
        if !effects.is_empty() && !self.kinds.iter().any(said) && self.kinds.iter().filter(|k| k.plugin == plugin).count() >= MOST_KINDS {
            return Err(format!("a plugin can give effects to {MOST_KINDS} kinds of blocks"));
        }
        self.kinds.retain(|k| !said(k));
        if !effects.is_empty() {
            self.kinds.push(Kind { plugin: plugin.into(), blocks: blocks.into(), states, effects });
        }
        self.changed();
        Ok(())
    }

    fn changed(&mut self) {
        self.all = States::default();
        self.kinds.iter().for_each(|k| self.all.add_all(&k.states));
        self.shown.clear();
        self.found.clear();
    }

    /// What a block in this state gives off.
    pub fn of(&mut self, state: u16) -> Arc<[Shown]> {
        let kinds = &self.kinds;
        let make = || kinds.iter().filter(|k| k.states.has(state)).flat_map(|k| &k.effects).map(|e| shown(e, state)).collect();
        self.shown.entry(state).or_insert_with(make).clone()
    }
}

fn read(e: BlockEffect) -> Result<Effect, String> {
    if !(1..=RAREST).contains(&e.every) {
        return Err(format!("an effect comes once in 1 to {RAREST} ticks, not {}", e.every));
    }
    let at = [e.at.x, e.at.y, e.at.z].map(|v| v - 0.5);
    if at.iter().any(|v| !(-REACH..=REACH).contains(v)) {
        return Err(format!("an effect is at most {REACH} blocks from the middle of its block"));
    }
    let one_in = e.every;
    match e.what {
        GivenOff::Particles(p) => {
            let spread = [p.spread.x, p.spread.y, p.spread.z];
            if p.count > MOST_AT_ONCE {
                return Err(format!("{} particles at once are more than {MOST_AT_ONCE}", p.count));
            }
            if !p.speed.is_finite() || spread.iter().any(|v| !v.is_finite() || v.abs() > 16.0) {
                return Err("particles are spread out by numbers of blocks, at most 16".into());
            }
            Ok(Effect { what: particles(&p.particle)?, count: p.count as i32, speed: p.speed, spread, at, one_in })
        }
        GivenOff::Sound(s) => {
            let (id, volume, pitch) = (with_space(&s.sound), s.volume, s.pitch);
            if !super::content::names_something(&id) {
                return Err(format!("\"{}\" is no id of a sound (such as minecraft:block.fire.ambient)", s.sound));
            }
            if !(volume > 0.0 && volume <= 4.0) || !(0.5..=2.0).contains(&pitch) {
                return Err(format!("a sound's volume is up to 4 and its pitch 0.5 to 2, not {volume} and {pitch}"));
            }
            let what = What::sound(id, volume, pitch, super::sounds::category(super::SoundCategory::Block));
            Ok(Effect { what, count: 0, speed: 0.0, spread: [0.0; 3], at, one_in })
        }
    }
}

/// The particle a text names, with its options after the name as in `spawn-particle`.
pub(super) fn particles(text: &str) -> Result<What, String> {
    let (name, options) = text.split_at(text.find('{').unwrap_or(text.len()));
    let name = &*super::own_names::particle(name.trim());
    let wrong = |e: String| format!("bad options for {name}: {e}");
    let read = |s: &str| parse_compound(&mut Reader::new(s)).map_err(|e| wrong(e.msg().to_plain()));
    let options = Some(options.trim()).filter(|o| !o.is_empty()).map(read).transpose()?;
    let id = with_space(name);
    if let Some(own) = super::content::get().and_then(|c| c.particle(&id)) {
        let options = sparks::options(options.as_ref(), own.effect.is_some()).map_err(wrong)?;
        return Ok(What::Own(id, options));
    }
    let ty = particle::by_name(&id).ok_or_else(|| super::near::particle(name))?;
    Ok(What::Game(particle::parse(ty, options.as_ref()).map_err(wrong)?.asked_for()))
}

fn with_space(id: &str) -> String {
    if id.contains(':') { id.into() } else { format!("minecraft:{id}") }
}

/// The states of blocks named as for `follow-blocks`, with values of their properties after the name
/// if they are to have those: `gems:burner[lit=true]`.
fn states_of(blocks: &str) -> Result<States, String> {
    let (kind, rest) = blocks.split_once('[').unwrap_or((blocks, "]"));
    let wanted = rest.strip_suffix(']').ok_or_else(|| format!("there is no ] at the end of {blocks}"))?;
    let wanted = wanted.split(',').filter(|w| !w.trim().is_empty()).map(|w| {
        let (name, value) = w.split_once('=').ok_or_else(|| format!("\"{w}\" in {blocks} says no value"))?;
        Ok((name.trim(), value.trim()))
    });
    let wanted = wanted.collect::<Result<Vec<_>, String>>()?;
    let (r, mut states, mut some) = (registry(), States::default(), false);
    super::changes::blocks_of(&[kind.trim().to_string()], |id, block| {
        if r.info(block.default).has(crate::data::blocks::flag::AIR) {
            return Err(format!("{id} gives nothing off"));
        }
        for state in block.base..block.base + block.state_count() {
            if !is_other(state) && wanted.iter().all(|(name, value)| r.prop(state, name) == Some(value)) {
                states.add(state);
                some = true;
            }
        }
        Ok(())
    })?;
    if some { Ok(states) } else { Err(format!("no block is ever {blocks}")) }
}

/// An effect as one state of a block gives it off.
fn shown(effect: &Arc<Effect>, state: u16) -> Shown {
    let r = registry();
    let torch = items::block_extra(r.block_index(state)).class == items::TORCH;
    let facing = r.prop(state, "facing").or_else(|| r.prop(state, "axis")).unwrap_or("north");
    let (mut at, spread) = if torch { (effect.at, effect.spread) } else { (turned(effect.at, facing), turned(effect.spread, facing)) };
    if torch && facing != "up" {
        // (As far as the flame of a torch on a wall is from that of one on the ground.)
        let to_wall = turned([0.0, 0.22, 0.27], facing);
        at = std::array::from_fn(|i| at[i] + to_wall[i]);
    }
    // (How far they are spread out is a size; with a count of 0 it is the way one flies.)
    let spread = if effect.count == 0 { spread } else { spread.map(f64::abs) };
    Shown { effect: effect.clone(), at: at.map(|v| v + 0.5), spread: spread.map(|v| v as f32), one_in: effect.one_in, range: effect.what.range() }
}

/// A way or a point from the middle of a block that is made with its front to the north, once it
/// faces this way or lies along this axis: as its model is turned.
fn turned([x, y, z]: [f64; 3], facing: &str) -> [f64; 3] {
    match facing {
        "east" => [-z, y, x],
        "south" => [-x, y, -z],
        "west" => [z, y, -x],
        "up" => [x, -z, y],
        "down" => [x, z, -y],
        "x" => [y, z, x],
        "z" => [x, z, -y],
        _ => [x, y, z],
    }
}
