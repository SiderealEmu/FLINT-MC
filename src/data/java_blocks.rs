//! What a plain Java client is shown for each block state.
//!
//! A Java client knows vanilla's block states and nothing else, so a block a plugin adds
//! (`blocks::Custom`) borrows the look of a vanilla state the game does not need: the
//! resource pack Flint sends gives that state the plugin block's model. The server keeps
//! the real states; only what is sent differs.
//!
//! - A solid block borrows one of the note block's states. A note block looks the same in
//!   all of its 1,350 (instrument, note, powered), and the client uses only the note, for
//!   the colour of the particle it draws when the block plays. So real note blocks are
//!   shown as the harp, unpowered, with their note (25 states), and the others are free.
//! - A note block is dark inside and hides what is behind it, whatever its model looks
//!   like, so a block that sight and light go through borrows a state of a block they go
//!   through too: leaves. A leaf block looks the same at every distance from its log and
//!   whether it is persistent, which is the server's business alone, so real leaves are
//!   shown in their default state and the other 13 of each of the 14 kinds are free (the
//!   waterlogged ones are left alone: the client draws water in them). What a leaf block
//!   does by itself on a client stays: water drips from it in the rain, and most kinds let
//!   a leaf fall now and then. The kinds are used in the order of how little they do.
//! - A block that is not drawn at all needs one state however it is turned.
//!
//! Without plugin blocks nothing is translated.

use super::blocks::{BlockDef, Look, Registry, registry};
use std::sync::OnceLock;

/// The vanilla block whose spare states carry solid plugin blocks.
pub const CARRIER: &str = "note_block";

/// The ones whose spare states carry plugin blocks that light goes through. Spruce drops
/// no leaves; cherry drops ten times as many as the rest.
const OPEN_CARRIERS: [&str; 14] = [
    "spruce_leaves",
    "azalea_leaves",
    "flowering_azalea_leaves",
    "red_poplar_leaves",
    "orange_poplar_leaves",
    "yellow_poplar_leaves",
    "birch_leaves",
    "oak_leaves",
    "jungle_leaves",
    "acacia_leaves",
    "dark_oak_leaves",
    "mangrove_leaves",
    "pale_oak_leaves",
    "cherry_leaves",
];

/// How many states of solid plugin blocks can have a look of their own on Java: the note
/// block's 1,350 less the 25 real note blocks are shown as. (A constant, so that it can be
/// asked before the block registry is built.)
pub const CAPACITY: usize = 1325;
/// The same for plugin blocks that light goes through.
pub const OPEN_CAPACITY: usize = OPEN_CARRIERS.len() * 13;

/// How many carrier states a plugin block takes that can stand `ways` ways.
pub fn carriers_needed(look: Look, ways: usize) -> usize {
    if look == Look::Unseen { 1 } else { ways }
}

/// The state real blocks of a carrier's kind are shown as, for one of its states: itself
/// for a state that cannot be spared.
fn kept(reg: &Registry, carrier: &BlockDef, state: u16) -> u16 {
    if carrier.name == CARRIER {
        let harp = reg.with_prop(state, "instrument", "harp");
        reg.with_prop(harp, "powered", "false")
    } else if reg.prop(state, "waterlogged") == Some("true") {
        state
    } else {
        carrier.default
    }
}

fn states_of(b: &BlockDef) -> std::ops::Range<u16> {
    b.base..b.base + b.state_count()
}

/// The states of a carrier that plugin blocks can borrow, in state order.
fn spare<'a>(reg: &'a Registry, name: &str) -> impl Iterator<Item = u16> + 'a {
    let b = reg.block(name);
    b.into_iter().flat_map(move |b| states_of(b).filter(move |&s| kept(reg, b, s) != s))
}

/// The state that carries each plugin state, in the order of the plugin states, for blocks
/// given as their look and the number of ways they stand. None past the last spare state.
fn assign(reg: &Registry, blocks: impl Iterator<Item = (Look, usize)>) -> Vec<Option<u16>> {
    let mut solid = spare(reg, CARRIER);
    let mut open = OPEN_CARRIERS.iter().flat_map(|name| spare(reg, name));
    let mut out = Vec::new();
    for (look, ways) in blocks {
        let mut next = || if look.open() { open.next() } else { solid.next() };
        if look == Look::Unseen {
            let one = next();
            out.extend(std::iter::repeat_n(one, ways));
        } else {
            out.extend(std::iter::repeat_with(next).take(ways));
        }
    }
    out
}

/// For every state the state a Java client is sent, or None when nothing is translated.
fn table() -> Option<&'static [u16]> {
    static T: OnceLock<Option<Box<[u16]>>> = OnceLock::new();
    T.get_or_init(|| {
        let reg = registry();
        if reg.state_count() == reg.vanilla_states {
            return None;
        }
        let mut shown: Vec<u16> = (0..reg.state_count() as u32).map(|s| s as u16).collect();
        let carried = assign(reg, reg.custom().map(|(c, _, _)| (c.look, c.turn.states())));
        for (s, carrier) in (reg.vanilla_states..).zip(carried) {
            // Past the last spare state a plugin block looks like the block it copies.
            let Some(carrier) = carrier else {
                shown[s] = reg.template_of(s as u16).unwrap_or(0);
                continue;
            };
            shown[s] = carrier;
            // Real blocks of that kind keep off the states that are borrowed.
            let b = reg.block_of(carrier);
            if shown[carrier as usize] == carrier {
                for s in states_of(b) {
                    shown[s as usize] = kept(reg, b, s);
                }
            }
        }
        Some(shown.into_boxed_slice())
    })
    .as_deref()
}

/// The translation as a table indexed by state, or None when nothing is translated (no
/// plugin blocks): for encoders that go through many states.
#[inline]
pub fn shown_table() -> Option<&'static [u16]> {
    table()
}

/// The state a Java client is sent for `state`.
#[inline]
pub fn shown(state: u16) -> u16 {
    match table() {
        None => state,
        Some(t) => t.get(state as usize).copied().unwrap_or(state),
    }
}

/// The light a plugin block gives that a Java client does not know of, because the state
/// it is shown gives less (a note block gives none): 0 for every other state.
#[inline]
pub fn hidden_glow(state: u16) -> u8 {
    let reg = registry();
    if !reg.is_custom(state) {
        return 0;
    }
    let light = reg.info(state).emission;
    if light > reg.info(shown(state)).emission { light } else { 0 }
}

/// The faintest such light among the plugin blocks, or None when none of them glows:
/// then no Java client ever needs light from the server.
pub fn faintest_glow() -> Option<u8> {
    static T: OnceLock<Option<u8>> = OnceLock::new();
    *T.get_or_init(|| {
        let reg = registry();
        (reg.vanilla_states..reg.state_count()).map(|s| hidden_glow(s as u16)).filter(|&l| l > 0).min()
    })
}

/// A state's properties as a resource pack's blockstates file names them.
fn variant(reg: &Registry, state: u16) -> String {
    reg.props(state).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
}

/// A vanilla block that carries plugin blocks, for the resource pack.
pub struct Carrier {
    /// Its name, which is also its own model's.
    pub name: &'static str,
    /// Every one of its states by its resource pack name, with the plugin state it carries
    /// (its index among all plugin states; the first, for a block that is not drawn) if it
    /// carries one.
    pub variants: Vec<(String, Option<usize>)>,
}

/// The carriers in use for plugin blocks given as `assign` takes them.
pub fn carriers(blocks: impl Iterator<Item = (Look, usize)>) -> Vec<Carrier> {
    let reg = registry();
    let mut by_state = std::collections::BTreeMap::new();
    for (i, state) in assign(reg, blocks).into_iter().enumerate() {
        if let Some(state) = state {
            by_state.entry(state).or_insert(i);
        }
    }
    let mut used: Vec<u16> = by_state.keys().map(|&s| reg.block_index(s)).collect();
    used.dedup();
    used.into_iter()
        .map(|b| &reg.blocks[b as usize])
        .map(|b| Carrier { name: b.name, variants: states_of(b).map(|s| (variant(reg, s), by_state.get(&s).copied())).collect() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::{TEST_SHAFT, TEST_WINDOW};

    /// The blocks every test build has, as `assign` takes them.
    fn blocks() -> impl Iterator<Item = (Look, usize)> {
        registry().custom().map(|(c, _, _)| (c.look, c.turn.states()))
    }

    #[test]
    fn there_are_as_many_spare_states_as_plugins_are_told() {
        let reg = registry();
        assert_eq!(reg.block(CARRIER).unwrap().state_count(), 1350);
        assert_eq!(spare(reg, CARRIER).count(), CAPACITY);
        assert_eq!(OPEN_CARRIERS.iter().flat_map(|name| spare(reg, name)).count(), OPEN_CAPACITY);
        // Every kind of leaves there is, and light goes through every spare state.
        assert_eq!(reg.blocks.iter().filter(|b| b.name.ends_with("_leaves") && b.props.iter().any(|p| p.name == "distance")).count(), OPEN_CARRIERS.len());
        for s in OPEN_CARRIERS.iter().flat_map(|name| spare(reg, name)) {
            let i = reg.info(s);
            assert_eq!((i.dampening, i.emission, i.has(crate::data::blocks::flag::CAN_OCCLUDE)), (1, 0, false));
            assert_eq!(reg.prop(s, "waterlogged"), Some("false"));
            assert_eq!(i.shape, reg.info(crate::data::generated::STONE).shape, "a full cube to walk on");
        }
        // Past the last one there is nothing left, and nothing is given twice.
        let many = assign(reg, [(Look::SeeThrough, OPEN_CAPACITY + 2), (Look::Solid, 3)].into_iter());
        assert_eq!(many.iter().filter(|s| s.is_none()).count(), 2);
        assert_eq!(many.iter().flatten().collect::<std::collections::BTreeSet<_>>().len(), OPEN_CAPACITY + 3);
    }

    /// Real note blocks keep their note and lose what the client does not need; solid
    /// plugin blocks each get a spare note block state of their own.
    #[test]
    fn plugin_blocks_borrow_spare_note_block_states() {
        let reg = registry();
        let note = reg.block(CARRIER).unwrap();
        let t = shown_table().expect("test builds have plugin blocks");
        assert_eq!(t.len(), reg.state_count());

        // every vanilla state but the carriers' is sent as it is
        for s in 0..reg.vanilla_states as u16 {
            if ![CARRIER, "spruce_leaves"].contains(&reg.block_of(s).name) {
                assert_eq!(shown(s), s);
            }
        }
        // a note block: same note, harp, unpowered
        let real = reg
            .state("note_block", |k| {
                Some(match k {
                    "instrument" => "bass",
                    "note" => "7",
                    _ => "true",
                })
            })
            .unwrap();
        let sent = shown(real);
        assert_eq!((reg.prop(sent, "instrument"), reg.prop(sent, "note"), reg.prop(sent, "powered")), (Some("harp"), Some("7"), Some("false")));
        assert_eq!(shown(sent), sent);

        // plugin blocks: distinct note block states that no real note block is shown as
        // (the test crate turns six ways: six states, each with a carrier of its own)
        let custom: Vec<u16> = (reg.vanilla_states as u16..reg.state_count() as u16).filter(|&s| reg.info(s).dampening == 15).collect();
        assert_eq!(custom.len(), 8);
        let sent: Vec<u16> = custom.iter().map(|&s| shown(s)).collect();
        assert_eq!(sent.iter().collect::<std::collections::BTreeSet<_>>().len(), 8);
        let all = carriers(blocks());
        assert_eq!(all.iter().map(|c| c.name).collect::<Vec<_>>(), ["spruce_leaves", CARRIER]);
        let all = &all[1].variants;
        assert_eq!(all.len(), 1350);
        assert_eq!(all.iter().filter(|(_, c)| c.is_some()).count(), 8);
        for (k, &s) in sent.iter().enumerate() {
            assert_eq!(reg.block_of(s).name, CARRIER);
            assert_ne!(kept(reg, note, s), s);
            // the pack gives the plugin block's model to the state the block is sent as
            assert_eq!(all.iter().find(|(_, c)| *c == Some(k)).unwrap().0, variant(reg, s));
        }
        assert!(all.iter().any(|(v, c)| v == "instrument=harp,note=0,powered=false" && c.is_none()));
    }

    /// Blocks that light goes through borrow leaves; one that is not drawn needs a single
    /// state for all its ways. Real leaves of that kind are shown in their default state.
    #[test]
    fn open_plugin_blocks_borrow_spare_leaves() {
        let reg = registry();
        let leaves = reg.block("spruce_leaves").unwrap();
        let state = |distance: &'static str, persistent: &'static str, wet: &'static str| {
            reg.state("spruce_leaves", |k| Some([distance, persistent, wet][["distance", "persistent", "waterlogged"].iter().position(|p| *p == k).unwrap()]))
                .unwrap()
        };
        let shaft = reg.block(TEST_SHAFT).unwrap();
        let window = reg.block(TEST_WINDOW).unwrap().default;
        let carrier = shown(shaft.default);
        assert!(states_of(shaft).all(|s| shown(s) == carrier));
        assert_ne!(shown(window), carrier);
        for s in [carrier, shown(window)] {
            assert_eq!(reg.block_of(s).name, "spruce_leaves");
            assert_eq!(shown(s), leaves.default, "real leaves keep off it");
        }
        assert_eq!(shown(state("3", "true", "false")), leaves.default);
        assert_eq!(shown(leaves.default), leaves.default);
        assert_eq!(shown(state("3", "true", "true")), state("3", "true", "true"), "wet leaves are as they are");
        assert_eq!(shown(reg.block("oak_leaves").unwrap().base), reg.block("oak_leaves").unwrap().base, "a kind that carries nothing is not touched");
        // The pack: the shaft's first state (after eight solid ones) and the window's.
        let all = carriers(blocks());
        let leaf = &all[0].variants;
        assert_eq!(leaf.len(), 28);
        let carried: Vec<_> = leaf.iter().filter_map(|(v, c)| Some((v.clone(), (*c)?))).collect();
        assert_eq!(carried, [(variant(reg, carrier), 8), (variant(reg, shown(window)), 11)]);
        assert_eq!(variant(reg, carrier), "distance=1,persistent=true,waterlogged=false");
    }
}
