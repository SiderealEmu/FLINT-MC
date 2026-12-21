//! What a plain Java client is shown for each block state.
//!
//! A Java client knows vanilla's block states and nothing else, so a block a plugin adds
//! (`blocks::Custom`) borrows the look of a vanilla state the game does not need: one of
//! the note block's. A note block looks the same in all of its 1,350 states (instrument,
//! note, powered), and the client uses only the note, for the colour of the particle it
//! draws when the block plays. So real note blocks are shown as the harp, unpowered, with
//! their note (25 states), and every other note block state is free to carry a plugin
//! block: the resource pack Flint sends gives each of those states the plugin block's
//! model. The server keeps the real states; only what is sent differs.
//!
//! Without plugin blocks nothing is translated.

use super::blocks::{Registry, registry};
use std::sync::OnceLock;

/// The vanilla block whose spare states carry plugin blocks.
pub const CARRIER: &str = "note_block";

/// Whether a note block state is one real note blocks are shown as.
fn kept(reg: &Registry, state: u16) -> bool {
    reg.prop(state, "instrument") == Some("harp") && reg.prop(state, "powered") == Some("false")
}

/// The note block states plugin blocks can borrow, in state order.
fn carriers(reg: &Registry) -> Vec<u16> {
    let Some(b) = reg.block(CARRIER) else { return Vec::new() };
    (b.base..b.base + b.state_count()).filter(|&s| !kept(reg, s)).collect()
}

/// For every state the state a Java client is sent, or None when nothing is translated.
fn table() -> Option<&'static [u16]> {
    static T: OnceLock<Option<Box<[u16]>>> = OnceLock::new();
    T.get_or_init(|| {
        let reg = registry();
        if reg.state_count() == reg.vanilla_states {
            return None;
        }
        let carriers = carriers(reg);
        let mut shown: Vec<u16> = (0..reg.state_count() as u32).map(|s| s as u16).collect();
        if let Some(b) = reg.block(CARRIER) {
            for s in b.base..b.base + b.state_count() {
                let harp = reg.with_prop(s, "instrument", "harp");
                shown[s as usize] = reg.with_prop(harp, "powered", "false");
            }
        }
        // One spare state for each plugin state (a block that turns has one for each way).
        for s in reg.vanilla_states..reg.state_count() {
            // Past the last spare state a plugin block looks like the block it copies.
            let template = reg.template_of(s as u16).unwrap_or(0);
            shown[s] = carriers.get(s - reg.vanilla_states).copied().unwrap_or(template);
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

/// How many plugin blocks can have a look of their own on Java: the note block's 1,350
/// states less the 25 real note blocks are shown as. (A constant, so that it can be
/// asked before the block registry is built.)
pub const CAPACITY: usize = 1325;

/// A state's properties as a resource pack's blockstates file names them.
fn variant(reg: &Registry, state: u16) -> String {
    reg.props(state).map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",")
}

/// Every note block state by its resource pack name, with the plugin block state it
/// carries (its index among the `states` plugin states, in state order) if it carries one.
pub fn carrier_variants(states: usize) -> Vec<(String, Option<usize>)> {
    let reg = registry();
    let Some(b) = reg.block(CARRIER) else { return Vec::new() };
    let mut k = 0;
    (b.base..b.base + b.state_count())
        .map(|s| {
            let carried = (!kept(reg, s)).then(|| {
                k += 1;
                k - 1
            });
            (variant(reg, s), carried.filter(|&i| i < states))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real note blocks keep their note and lose what the client does not need; plugin
    /// blocks (test builds have two) each get a spare note block state of their own.
    #[test]
    fn plugin_blocks_borrow_spare_note_block_states() {
        let reg = registry();
        let note = reg.block(CARRIER).unwrap();
        assert_eq!(note.state_count(), 1350);
        assert_eq!(carriers(reg).len(), CAPACITY);
        let t = shown_table().expect("test builds have plugin blocks");
        assert_eq!(t.len(), reg.state_count());

        // every vanilla state but the note block's is sent as it is
        for s in 0..reg.vanilla_states as u16 {
            if !(note.base..note.base + note.state_count()).contains(&s) {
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
        let custom: Vec<u16> = (reg.vanilla_states as u16..reg.state_count() as u16).collect();
        assert_eq!(custom.len(), 8);
        let sent: Vec<u16> = custom.iter().map(|&s| shown(s)).collect();
        assert_eq!(sent.iter().collect::<std::collections::BTreeSet<_>>().len(), 8);
        let all = carrier_variants(8);
        assert_eq!(all.len(), 1350);
        assert_eq!(all.iter().filter(|(_, c)| c.is_some()).count(), 8);
        for (k, &s) in sent.iter().enumerate() {
            assert_eq!(reg.block_of(s).name, CARRIER);
            assert!(!kept(reg, s));
            // the pack gives the plugin block's model to the state the block is sent as
            assert_eq!(all.iter().find(|(_, c)| *c == Some(k)).unwrap().0, variant(reg, s));
        }
        assert!(all.iter().any(|(v, c)| v == "instrument=harp,note=0,powered=false" && c.is_none()));
    }
}
