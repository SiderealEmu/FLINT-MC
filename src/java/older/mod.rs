//! Players on older Java versions. The server speaks today's version alone; for a client of
//! another one every packet is turned into what that version reads (and back) right where
//! packets go on the wire, so nothing else in the server has to know. A client of today's
//! version never comes here.
//!
//! What only has another number or another name comes out of tables (`tables`, made by
//! tools/older/gen.py from the reports of the versions); what has another shape is written
//! by hand, one place for each packet, with a condition for each version that changed it.

mod blocks;
mod commands;
mod config;
mod entity;
pub mod items;
mod play;
mod recipes;
mod registries;
pub mod rsa_key;
mod said;
mod screens;
mod tables;
mod tags;
pub mod text;
mod turn;
#[cfg(test)]
mod tests;

pub use said::PICK_SLOT;
#[cfg(test)]
pub use tables::protocols;
pub use tables::{Phase, Tables, of};

use crate::java::packets::cb;
use crate::nbt::Tag;
use crate::net::buf::{DResult, Put, Reader};
use std::collections::{HashMap, VecDeque};
use turn::{NOTHING, Turn};

/// The versions that may join, by what they speak, newest last.
const VERSIONS: &[(i32, &[&str])] = &[
    (763, &["1.20", "1.20.1"]),
    (764, &["1.20.2"]),
    (765, &["1.20.3", "1.20.4"]),
    (766, &["1.20.5", "1.20.6"]),
    (767, &["1.21", "1.21.1"]),
    (768, &["1.21.2", "1.21.3"]),
    (769, &["1.21.4"]),
    (770, &["1.21.5"]),
    (771, &["1.21.6"]),
    (772, &["1.21.7", "1.21.8"]),
    (773, &["1.21.9", "1.21.10"]),
    (774, &["1.21.11"]),
    (775, &["26.1", "26.1.1", "26.1.2"]),
    (776, &["26.2"]),
    (777, &["26.3"]),
    (778, &["26.4"]),
    (super::PROTOCOL, &[super::VERSION_NAME]),
];

/// The oldest that is finished.
const OLDEST: i32 = 763;

/// The oldest protocol that may join, by the settings (`java.oldest_version`).
pub fn oldest(setting: &str) -> i32 {
    match VERSIONS.iter().find(|v| v.1.contains(&setting.trim())) {
        Some(v) => v.0.max(OLDEST),
        None => {
            log::warn!("java.oldest_version: there is no Java version \"{setting}\" that Flint knows, so only {} can join", super::VERSION_NAME);
            super::PROTOCOL
        }
    }
}

/// What the version that speaks like this is called (the newest, where several do).
pub fn called(protocol: i32) -> &'static str {
    VERSIONS.iter().find(|v| v.0 == protocol).and_then(|v| v.1.last()).copied().unwrap_or(super::VERSION_NAME)
}

pub const V1_20_2: i32 = 764;
pub const V1_20_3: i32 = 765;
pub const V1_20_5: i32 = 766;
pub const V1_21: i32 = 767;
pub const V1_21_2: i32 = 768;
pub const V1_21_4: i32 = 769;
pub const V1_21_5: i32 = 770;
pub const V1_21_6: i32 = 771;
pub const V1_21_9: i32 = 773;
pub const V1_21_11: i32 = 774;
pub const V26_1: i32 = 775;
pub const V26_2: i32 = 776;
pub const V26_3: i32 = 777;
pub const V26_4: i32 = 778;

/// One client of an older version: between it and a server that knows of today's alone.
pub struct Older {
    t: &'static Tables,
    v: i32,
    /// The state of the connection, each way.
    out: Phase,
    inn: Phase,
    /// The player's own number.
    me: i32,
    /// The mobs the client knows, by their number: what they are for the server.
    kinds: HashMap<i32, u16>,
    /// Where experience orbs are, until it is known how much they are worth.
    orbs: HashMap<i32, [u8; 24]>,
    /// Packets that go out after the one being turned, whole.
    more: Vec<Vec<u8>>,
    time: i64,
    clocks: HashMap<&'static str, (i64, bool)>,
    dim: String,
    min_y: i32,
    seed: i64,
    /// Whether the registries without a counterpart were sent.
    filled: bool,
    pack: [u8; 16],
    /// What the client said, in today's words, not taken yet.
    pub waiting: VecDeque<(i32, Vec<u8>)>,
    turned: [f32; 2],
    keys: u8,
    clicked: [f64; 3],
    mount_y: f64,
    loaded: bool,
    /// The answer to a teleport that waits for the place the client is at then.
    answer: Option<Vec<u8>>,
    /// A move of 1.21.2 that may belong to an answer.
    moved: Option<Vec<u8>>,
    spectates: bool,
    /// How the recipe book stands (open and filtering, for each kind).
    book: [u8; 8],
    /// The stonecutter that is open, and what lies in it.
    cutter: Option<(i32, crate::game::ItemStack)>,
    /// The open screen whose values (how far a furnace is, say) the client has no place for.
    mute: Option<i32>,
    /// What 1.20.1 is told once it plays.
    held: Vec<(i32, Vec<u8>)>,
}

/// `Older::keep`.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Kept {
    pub protocol: i32,
    me: i32,
    kinds: Vec<(i32, u16)>,
    time: i64,
    clocks: Vec<(String, i64, bool)>,
    dim: String,
    keys: u8,
    turned: [f32; 2],
    spectates: bool,
    #[serde(default)]
    book: [u8; 8],
}

impl Older {
    /// None: the version cannot join.
    pub fn new(protocol: i32) -> Option<Box<Older>> {
        let t = of(protocol)?;
        Some(Box::new(Older {
            t,
            v: protocol,
            out: Phase::Login,
            inn: Phase::Login,
            me: -1,
            answer: None,
            moved: None,
            kinds: HashMap::new(),
            orbs: HashMap::new(),
            more: Vec::new(),
            time: 0,
            clocks: HashMap::new(),
            dim: "minecraft:overworld".into(),
            min_y: -64,
            seed: 0,
            filled: false,
            pack: [0; 16],
            waiting: VecDeque::new(),
            turned: [0.0; 2],
            keys: 0,
            clicked: [0.0; 3],
            mount_y: f64::NAN,
            loaded: false,
            spectates: false,
            book: [0; 8],
            cutter: None,
            mute: None,
            held: Vec::new(),
        }))
    }

    pub fn apart_table(&self) -> Option<&'static [bool]> {
        self.t.apart.as_deref()
    }

    pub fn protocol(&self) -> i32 {
        self.v
    }

    /// The world's seed: how biomes meet, which older clients work out from it.
    pub fn grows_from(&mut self, seed: i64) {
        self.seed = crate::world::worldgen::biome::zoom_seed(seed);
    }

    /// What the next process has to know of a client that stays on through a live update.
    pub fn keep(&self) -> Kept {
        let mut kinds: Vec<(i32, u16)> = self.kinds.iter().map(|(&i, &k)| (i, k)).collect();
        kinds.sort_unstable();
        let mut clocks: Vec<(String, i64, bool)> = self.clocks.iter().map(|(n, &(t, on))| (n.to_string(), t, on)).collect();
        clocks.sort_unstable();
        Kept { protocol: self.v, me: self.me, kinds, time: self.time, clocks, dim: self.dim.clone(), keys: self.keys, turned: self.turned, spectates: self.spectates, book: self.book }
    }

    /// Go on with a client that plays already.
    pub fn resume(k: &Kept) -> Option<Box<Older>> {
        let mut o = Self::new(k.protocol)?;
        (o.out, o.inn, o.me, o.loaded, o.filled) = (Phase::Play, Phase::Play, k.me, true, true);
        o.enter(&k.dim);
        o.kinds = k.kinds.iter().copied().collect();
        let names = crate::data::java_registry("world_clock");
        o.clocks = k.clocks.iter().filter_map(|(n, t, on)| Some((*names.iter().find(|&&c| c == n)?, (*t, *on)))).collect();
        (o.time, o.keys, o.turned, o.spectates, o.book) = (k.time, k.keys, k.turned, k.spectates, k.book);
        Some(o)
    }

    /// The client goes back to where it is told of the registries, and forgets the world. It says
    /// things of play until it answers.
    fn start_over(&mut self) {
        let Some(fresh) = Self::new(self.v) else { return };
        let waiting = std::mem::take(&mut self.waiting);
        *self = Older { out: Phase::Configuration, inn: self.inn, seed: self.seed, pack: self.pack, waiting, ..*fresh };
    }

    /// A packet of play that only they have, by its name.
    fn packet(&self, name: &str, f: impl FnOnce(&mut Vec<u8>)) -> DResult<Vec<u8>> {
        let mut b = Vec::new();
        b.var(self.t.named(Phase::Play, name).ok_or(NOTHING)?);
        f(&mut b);
        Ok(b)
    }

    /// The player is in this dimension now.
    fn enter(&mut self, name: &str) {
        // (After a death the client keeps its world, with all that is in it.)
        if self.dim == name {
            return;
        }
        self.dim = name.to_string();
        self.min_y = crate::world::dim::Dim::from_key(name).map_or(-64, |d| d.min_y());
        self.kinds.clear();
        self.orbs.clear();
    }

    /// Turn a packet of ours (number and content) into those of theirs, whole.
    pub fn outgoing(&mut self, body: &[u8]) -> Vec<Vec<u8>> {
        let mut r = Reader::new(body);
        let Ok(id) = r.var() else { return Vec::new() };
        match self.turned_out(id, r.rest()) {
            Ok(l) => l,
            Err(e) => {
                if e.0 != NOTHING.0 {
                    log::warn!("packet {id} ({:?}) for a client of protocol {}: {}", self.out, self.v, e.0);
                }
                std::mem::take(&mut self.more)
            }
        }
    }

    fn turned_out(&mut self, id: i32, data: &[u8]) -> DResult<Vec<Vec<u8>>> {
        let phase = self.out;
        if self.v < V1_20_2 && phase == Phase::Configuration {
            return self.configure_playing(id, data);
        }
        let there = self.t.outgoing(phase, id);
        // (Some packets become others: those are turned though they have no number.)
        let becomes = phase == Phase::Play && matches!(id, cb::ADD_ENTITY_MOTION | cb::ENTITY_POSITION_SYNC | cb::SET_CURSOR_ITEM | cb::SET_PLAYER_INVENTORY | cb::RECIPE_BOOK_ADD | cb::RECIPE_BOOK_REMOVE | cb::RECIPE_BOOK_SETTINGS | cb::RESET_SCORE);
        if there.is_none() && !becomes {
            self.unknown(id);
            return Ok(std::mem::take(&mut self.more));
        }
        let mut p = Turn::new(self.t, data, there.unwrap_or(0));
        let sent = match phase {
            Phase::Login => self.log_in(id, &mut p)?,
            Phase::Configuration => self.configure(id, &mut p)?,
            Phase::Play => {
                self.heard(id, &p);
                self.play(id, &mut p)?
            }
        };
        let more = std::mem::take(&mut self.more);
        if !sent {
            return Ok(more);
        }
        let mut l = Vec::with_capacity(1 + more.len());
        l.push(p.w);
        l.extend(more);
        if phase == Phase::Play && id == cb::LOGIN && !self.held.is_empty() {
            l.extend(self.held_back()?);
        }
        Ok(l)
    }

    fn log_in(&mut self, id: i32, p: &mut Turn) -> DResult<bool> {
        match id {
            cb::LOGIN_DISCONNECT => {
                let s = p.r.str(262144)?;
                let mut v = serde_json::from_str(s).map_or_else(|_| Tag::String(s.to_string()), |j| crate::world::worldgen::structure::template::json_to_nbt(&j));
                text::turn(p.t, &mut v);
                p.w.str(&text::json(&v));
            }
            cb::LOGIN_FINISHED => {
                p.bytes(16)?;
                p.str()?;
                p.list(|p| {
                    p.str()?;
                    p.str()?;
                    p.opt(|p| p.str().map(drop)).map(drop)
                })?;
                if p.v >= V26_2 {
                    p.bytes(16)?;
                }
                if p.v >= V26_4 {
                    p.rest();
                }
                if (V1_20_5..V1_21_2).contains(&p.v) {
                    p.w.bool(false); // packets with mistakes: no reason to go
                }
                p.r.rest();
                self.out = Phase::Configuration;
                if p.v < V1_20_2 {
                    // (It says nothing: it plays already.)
                    self.inn = Phase::Configuration;
                    self.waiting.push_back((crate::java::packets::sb::LOGIN_ACKNOWLEDGED, Vec::new()));
                }
            }
            _ => {}
        }
        p.rest();
        Ok(true)
    }
}

/// A value on the wire: it had a name, an empty one, before 1.20.2.
pub(super) fn nbt(t: &Tables, v: &Tag, b: &mut Vec<u8>) {
    let at = b.len();
    crate::nbt::write_network(v, b);
    if t.protocol < V1_20_2 && v.id() != 0 {
        b.splice(at + 1..at + 1, [0, 0]);
    }
}

/// A sound event by our number: theirs, or silence where nothing is like it.
pub fn sound(t: &Tables, n: i32, b: &mut Vec<u8>) {
    match t.number("sound_event", n) {
        Some(n) => b.var(n + 1),
        None => {
            b.var(0);
            b.str("minecraft:intentionally_empty");
            b.bool(false);
        }
    }
}

/// Before 1.21 what changes an attribute had a UUID, and a name that said nothing. Ours are
/// made from the id, which is the name; those that vanilla's client looks for have their own.
const MODIFIERS: &[(&str, u128)] = &[
    ("minecraft:base_attack_damage", 0xCB3F55D3_645C_4F38_A497_9C13A33DB5CF),
    ("minecraft:base_attack_speed", 0xFA233E1C_4180_4865_B01B_BCCE9785ACA3),
    ("minecraft:sprinting", 0x662A6B8D_DA3E_4C1C_8813_96EA6097278D),
];

pub fn modifier_uuid(id: &str) -> [u8; 16] {
    match MODIFIERS.iter().find(|m| m.0 == id) {
        Some(m) => m.1.to_be_bytes(),
        None => super::packets::md5(id.as_bytes()),
    }
}

/// The id of what a client says by UUID and name.
pub fn modifier_id(uuid: [u8; 16], name: &str) -> String {
    if let Some(m) = MODIFIERS.iter().find(|m| m.1.to_be_bytes() == uuid) {
        return m.0.to_string();
    }
    if name.contains(':') && modifier_uuid(name) == uuid {
        return name.to_string();
    }
    format!("minecraft:{:032x}", u128::from_be_bytes(uuid))
}
