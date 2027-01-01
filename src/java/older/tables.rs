//! What each older version numbers and names differently (`src/assets/older.z`, made by
//! tools/older/gen.py). A version's tables are read when the first player on it joins.

use crate::net::buf::Reader;
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

static ASSET: &[u8] = include_bytes!("../../assets/older.z");

/// No such entry.
pub const NONE: u16 = 0xffff;

/// The states of a connection that number their packets apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Login,
    Configuration,
    Play,
}

/// The numbers of one registry: ours to theirs (its closest relative where the version lacks
/// an entry) and theirs to ours.
#[derive(Default, Debug)]
pub struct Numbers {
    pub there: Vec<u16>,
    pub back: Vec<u16>,
    /// Their entries that no name of ours stands for, or another one.
    pub others: Vec<(u16, &'static str)>,
}

impl Numbers {
    pub fn there(&self, n: i32) -> Option<i32> {
        self.there.get(usize::try_from(n).ok()?).filter(|&&n| n != NONE).map(|&n| n as i32)
    }

    pub fn back(&self, n: i32) -> Option<i32> {
        self.back.get(usize::try_from(n).ok()?).filter(|&&n| n != NONE).map(|&n| n as i32)
    }
}

/// A value of a mob: its number there, where ours comes from and how it is turned into theirs
/// (`entity::Turn`).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub there: u8,
    pub ours: u8,
    pub how: u8,
}

/// A tag that is gone today, with what is in it: the version's numbers, or names where the
/// server numbers a registry.
pub struct GoneTag {
    pub registry: &'static str,
    pub name: &'static str,
    pub entries: Vec<&'static str>,
}

/// A registry the server fills, as the version has it.
pub struct Filled {
    /// The version numbers its entries itself: the server does not send them.
    pub numbered: bool,
    pub entries: Vec<&'static str>,
}

pub struct Tables {
    pub protocol: i32,
    /// Its place among the versions, oldest first.
    place: u8,
    /// The packets by number, ours and theirs, and theirs by name.
    outgoing: [Vec<u16>; 3],
    incoming: [Vec<u16>; 3],
    named: [HashMap<&'static str, u16>; 3],
    /// What the client may send, by their numbers.
    asked: [Vec<&'static str>; 3],
    pub states: Vec<u16>,
    numbers: HashMap<&'static str, Numbers>,
    pub filled: HashMap<&'static str, Filled>,
    /// The numbers of the registries the server fills, by the order Flint sends them in.
    sent: HashMap<&'static str, Numbers>,
    pub serializers: Vec<u16>,
    /// By our entity type.
    pub fields: Vec<Vec<Field>>,
    pub gone_tags: Vec<GoneTag>,
    /// The states whose looks are entities in this version (`java_blocks::apart_without`).
    pub apart: Option<Box<[bool]>>,
}

/// Every version that may join, oldest first: the protocol and where its section is.
fn index() -> &'static [(i32, usize, usize, usize)] {
    static I: OnceLock<Vec<(i32, usize, usize, usize)>> = OnceLock::new();
    I.get_or_init(|| {
        let n = ASSET[0] as usize;
        let mut at = 1 + n * 10;
        (0..n)
            .map(|i| {
                let b = &ASSET[1 + i * 10..];
                let size = u32::from_le_bytes(b[2..6].try_into().unwrap()) as usize;
                let len = u32::from_le_bytes(b[6..10].try_into().unwrap()) as usize;
                at += len;
                (u16::from_le_bytes([b[0], b[1]]) as i32, at - len, len, size)
            })
            .collect()
    })
}

/// The protocols of the older versions that may join, oldest first.
pub fn protocols() -> impl Iterator<Item = i32> {
    let all = index();
    all[..all.len() - 1].iter().map(|v| v.0)
}

/// Read a version's tables, once. None for a version that cannot join.
pub fn of(protocol: i32) -> Option<&'static Tables> {
    static T: OnceLock<Vec<OnceLock<Tables>>> = OnceLock::new();
    let i = protocols().position(|p| p == protocol)?;
    let all = T.get_or_init(|| protocols().map(|_| OnceLock::new()).collect());
    Some(all[i].get_or_init(|| Tables::read(i)))
}

fn section(i: usize) -> &'static [u8] {
    let (_, at, len, size) = index()[i];
    let mut b = Vec::with_capacity(size);
    flate2::read::ZlibDecoder::new(&ASSET[at..at + len]).read_to_end(&mut b).expect("older.z");
    b.leak()
}

struct In(Reader<'static>);

impl In {
    fn u8(&mut self) -> u8 {
        self.0.u8().expect("older.z")
    }

    fn u16(&mut self) -> usize {
        self.0.u16_le().expect("older.z") as usize
    }

    fn text(&mut self) -> &'static str {
        let n = self.u16();
        std::str::from_utf8(self.0.take(n).expect("older.z")).expect("older.z")
    }

    fn names(&mut self) -> Vec<&'static str> {
        let s = self.text();
        if s.is_empty() { Vec::new() } else { s.split('\n').collect() }
    }

    fn numbers(&mut self) -> Vec<u16> {
        let n = self.u16();
        let (low, high) = (self.0.take(n).expect("older.z"), self.0.take(n).expect("older.z"));
        let mut last = 0xffffu16;
        low.iter()
            .zip(high)
            .map(|(&l, &h)| {
                last = last.wrapping_add(1).wrapping_add(u16::from_le_bytes([l, h]));
                last
            })
            .collect()
    }

    /// The packets of login, configuration and play: to the client, then from it.
    fn packets(&mut self) -> [[Vec<&'static str>; 2]; 3] {
        let mut out: [[Vec<&'static str>; 2]; 3] = Default::default();
        for _ in 0..self.u8() {
            let (state, side) = self.text().split_once(' ').expect("older.z");
            let names = self.names();
            if let Some(i) = ["login", "configuration", "play"].iter().position(|&s| s == state) {
                out[i][(side == "serverbound") as usize] = names;
            }
        }
        out
    }
}

/// The first version with a text, for the keys that came after the oldest one.
fn since() -> &'static HashMap<&'static str, u8> {
    static S: OnceLock<HashMap<&'static str, u8>> = OnceLock::new();
    S.get_or_init(|| {
        let mut now = In(Reader::new(section(index().len() - 1)));
        now.packets();
        now.names();
        (1..index().len() as u8).flat_map(|i| now.names().into_iter().map(move |k| (k, i))).collect()
    })
}

/// Packets that go by another name in older versions.
const RENAMED: &[(&str, &str)] = &[
    ("login_finished", "game_profile"),
    ("setup_compression", "login_compression"),
    ("key", "hello"),
    ("custom_query_answer", "custom_query"),
    ("mount_screen_open", "horse_screen_open"),
    ("set_held_slot", "set_carried_item"),
    ("resource_pack_push", "resource_pack"),
    ("punch", "swing"),
    ("spectator_action", "spectate_entity"),
];

impl Tables {
    fn read(i: usize) -> Tables {
        let mut now = In(Reader::new(section(index().len() - 1)));
        let ours = now.packets();
        let mut b = In(Reader::new(section(i)));
        let _name = b.text();
        let protocol = b.u16() as i32;
        let theirs = b.packets();
        let mut outgoing: [Vec<u16>; 3] = Default::default();
        let mut incoming: [Vec<u16>; 3] = Default::default();
        let mut named: [HashMap<&'static str, u16>; 3] = Default::default();
        for phase in 0..3 {
            named[phase] = theirs[phase][0].iter().enumerate().map(|(i, &n)| (n, i as u16)).collect();
            let find = |l: &[&str], name: &str| {
                let other = RENAMED.iter().find(|r| r.0 == name).map(|r| r.1);
                l.iter().position(|&n| n == name).or_else(|| l.iter().position(|&n| Some(n) == other)).map_or(NONE, |i| i as u16)
            };
            outgoing[phase] = ours[phase][0].iter().map(|n| find(&theirs[phase][0], n)).collect();
            incoming[phase] = vec![NONE; theirs[phase][1].len()];
            for (i, n) in ours[phase][1].iter().enumerate() {
                let to = find(&theirs[phase][1], n);
                if to != NONE {
                    incoming[phase][to as usize] = i as u16;
                }
            }
        }
        let asked = theirs.map(|[_, s]| s);
        let mut states = b.numbers();
        if protocol < super::V26_2 {
            // (These draw beds by themselves, by their colour alone, not with the block's model.)
            for (carrier, bed) in crate::data::java_blocks::carried_beds() {
                states[carrier as usize] = states[bed as usize];
            }
        }
        // (A state that a block of ours has to itself is that block's there, too, unless the version lacks it.)
        let lacks = |state: u16| states.iter().filter(|&&n| n == states[state as usize]).count() > 1;
        let (gone, apart) = crate::data::java_blocks::apart_without(lacks);
        for (carrier, none) in gone {
            states[carrier as usize] = states[none as usize];
        }
        let numbers = (0..b.u8()).map(|_| (b.text(), Numbers { there: b.numbers(), back: b.numbers(), others: b.names().iter().filter_map(|l| l.split_once('=')).map(|(n, name)| (n.parse().expect("older.z"), name)).collect() })).collect();
        let mut filled = HashMap::new();
        let mut sent = HashMap::new();
        for _ in 0..b.u8() {
            let registry = b.text();
            let numbered = b.u8() != 0;
            let entries = b.names();
            let relatives: HashMap<&str, &str> = b.names().iter().filter_map(|l| l.split_once('=')).collect();
            // What the server sends keeps Flint's order (`config::registry` drops the others),
            // what the version numbers itself has its own.
            let ours = crate::data::java_registry(registry);
            let known = |n: &str| entries.contains(&n);
            let order: Vec<&str> = if numbered { entries.clone() } else { ours.iter().copied().filter(|n| known(n)).collect() };
            let at = |n: &str| order.iter().position(|&e| e == n);
            let there: Vec<u16> = ours
                .iter()
                .map(|&n| at(n).or_else(|| relatives.get(n).and_then(|r| at(r))).or(if order.is_empty() { None } else { Some(0) }).map_or(NONE, |i| i as u16))
                .collect();
            let back = order.iter().map(|&n| ours.iter().position(|&o| o == n).map_or(NONE, |i| i as u16)).collect();
            sent.insert(registry, Numbers { there, back, others: Vec::new() });
            filled.insert(registry, Filled { numbered, entries });
        }
        let serializers = b.numbers();
        let kinds = crate::data::items::ENTITY_TYPES.len();
        let fields = (0..kinds).map(|_| (0..b.u8()).map(|_| Field { there: b.u8(), ours: b.u8(), how: b.u8() }).collect()).collect();
        let gone_tags = (0..b.u16()).map(|_| GoneTag { registry: b.text(), name: b.text(), entries: b.names() }).collect();
        Tables { protocol, place: i as u8, outgoing, incoming, named, asked, states, numbers, filled, sent, serializers, fields, gone_tags, apart }
    }

    /// Their number of one of our packets to the client.
    pub fn outgoing(&self, phase: Phase, id: i32) -> Option<i32> {
        self.outgoing[phase as usize].get(usize::try_from(id).ok()?).filter(|&&n| n != NONE).map(|&n| n as i32)
    }

    /// Our number of one of their packets to the server.
    pub fn incoming(&self, phase: Phase, id: i32) -> Option<i32> {
        self.incoming[phase as usize].get(usize::try_from(id).ok()?).filter(|&&n| n != NONE).map(|&n| n as i32)
    }

    /// The name of one of their packets to the server.
    pub fn asked(&self, phase: Phase, id: i32) -> Option<&'static str> {
        self.asked[phase as usize].get(usize::try_from(id).ok()?).copied()
    }

    /// The number of a packet to the client that only they have.
    pub fn named(&self, phase: Phase, name: &str) -> Option<i32> {
        self.named[phase as usize].get(name).map(|&n| n as i32)
    }

    /// The numbers of a registry (without `minecraft:`).
    pub fn numbers(&self, registry: &str) -> Option<&Numbers> {
        self.numbers.get(registry).or_else(|| self.sent.get(registry))
    }

    /// Their number of an entry of ours, or of what stands in for it.
    pub fn number(&self, registry: &str, ours: i32) -> Option<i32> {
        self.numbers(registry)?.there(ours)
    }

    /// Our number of one of their entries.
    pub fn our_number(&self, registry: &str, theirs: i32) -> Option<i32> {
        self.numbers(registry)?.back(theirs)
    }

    /// Their number of an entry that has another name today, or none.
    pub fn only_there(&self, registry: &str, name: &str) -> Option<i32> {
        self.numbers(registry)?.others.iter().find(|o| o.1 == name).map(|o| o.0 as i32)
    }

    /// What they call one of their entries, by its number (`names`: ours, in our order).
    pub fn their_name(&self, registry: &str, names: &[&'static str], theirs: i32) -> Option<&'static str> {
        let n = self.numbers(registry)?;
        n.others.iter().find(|o| o.0 as i32 == theirs).map(|o| o.1).or_else(|| names.get(n.back(theirs)? as usize).copied())
    }

    /// Whether the version has an entry of ours itself, not only something like it.
    pub fn exact(&self, registry: &str, ours: i32) -> Option<i32> {
        self.number(registry, ours).filter(|&n| self.our_number(registry, n) == Some(ours))
    }

    /// Whether the version has no words for a key of today.
    pub fn lacks_text(&self, key: &str) -> bool {
        since().get(key).is_some_and(|&s| s > self.place)
    }

    /// Whether the version knows a registry's entry by this name.
    pub fn knows(&self, registry: &str, name: &str) -> bool {
        self.filled.get(registry).is_some_and(|f| f.entries.contains(&name))
    }

    pub fn state(&self, ours: i32) -> i32 {
        // (Blocks that plugins add are sent as spare states of vanilla's: `java_blocks::shown`.)
        self.states.get(ours as usize).copied().unwrap_or(0) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_version_reads() {
        for p in protocols() {
            let t = of(p).unwrap();
            assert_eq!(t.protocol, p);
            assert_eq!(t.states.len(), crate::data::blocks::registry().vanilla_states as usize, "{p}");
            assert_eq!(t.state(0), 0);
            assert!(t.outgoing(Phase::Play, crate::java::packets::cb::LEVEL_CHUNK_WITH_LIGHT).is_some());
            let items = t.numbers("item").unwrap();
            assert!(items.there.iter().all(|&n| n != NONE), "{p}: items without a stand-in");
            assert!(t.numbers("entity_type").unwrap().there.iter().all(|&n| n != NONE), "{p}: mobs without a stand-in");
            assert!(t.numbers("worldgen/biome").is_some() || p < 766);
        }
        assert!(of(762).is_none() && of(crate::java::PROTOCOL).is_none());
    }
}
