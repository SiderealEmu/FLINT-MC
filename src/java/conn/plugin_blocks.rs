//! Blocks plugins add, as a plain Java client meets them.
//!
//! The client is shown a plugin block as a spare state of a note block, or of leaves when
//! light goes through it (`data::java_blocks`), with the plugin's model from the resource
//! pack, so to the client it *is* that block: it would dig it at that block's speed.
//! While a survival player digs a plugin block the server therefore does the digging: the
//! client's own digging is stopped (its block breaking speed is set to nothing for the
//! time), the server counts the progress with the block's real hardness and the player's
//! real tool, shows the cracks, and breaks the block when it is through.
//!
//! What lies flat may be shown as a tripwire or a kelp, which break at a touch: such a client
//! takes it for gone at once and goes on with what is behind it, until it hears that the block is
//! still there. It digs nothing until then (`slow_tap`), and finds the block as slow as any other
//! when it is back.
//!
//! A client with the optional Flint companion mod (`companion/` in the repository) is
//! told during configuration which states are which plugin blocks
//! (`companion_table`), answers that it knows them (`companion_hello`), and from then on
//! digs them itself at their real speed and plays their own sounds and light: the
//! server neither stops its digging nor does the digging for it. A plain client
//! discards the table unread (vanilla drops custom payloads it has no codec for).

use super::*;
use crate::data::blocks::registry;

/// The channel of the table of plugin blocks a companion mod is sent.
pub(super) const COMPANION_TABLE: &str = "flint:blocks";
/// The channel the companion mod answers on, with the table version it read.
const COMPANION_HELLO: &str = "flint:hello";
/// The channel of the shapes of those that have others than what carries them, and their layout's
/// version.
pub(super) const COMPANION_SHAPES: &str = "flint:shapes";
const SHAPES_VERSION: i32 = 1;

/// The version of the table this server writes: 1 when note block states carry every
/// plugin block, 2 when leaves carry some, 3 when blocks of smaller shapes do too, 4 when
/// plants do, 5 when copper stairs and slabs do, 6 when doors, trapdoors and fence gates do, 7 when
/// walls and copper bars do, 8 when pressure plates, tied tripwires and kelp do, 9 when vines, chains,
/// lanterns and shelves do, 10 when buttons and tripwire hooks do, 11 when beds do (a mod that only knows an earlier
/// one would skip those and dig them as what carries them). The mod answers with it only when it can
/// read it.
pub(super) fn companion_version() -> i32 {
    static V: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let version = |c: &crate::data::blocks::Custom| match c.body() {
        b if matches!(b.shape, crate::data::blocks::Shape::Bed(_)) => 11,
        b if b.shape.is_fixed() => 10,
        b if b.climbs || b.shape.is_hung() || b.shape == crate::data::blocks::Shape::Panel => 9,
        b if b.shape.is_plant() => 4,
        b if b.shape.is_flat() || b.shape == crate::data::blocks::Shape::Fluid => 8,
        b if crate::plugin::fences::is_joined(b.shape) => 7,
        b if b.shape.has_power() => 6,
        b if b.shape.properties().is_some() => 5,
        b if b.shape != crate::data::blocks::Shape::Cube => 3,
        b if b.look.open() => 2,
        _ => 1,
    };
    *V.get_or_init(|| registry().custom().map(|(c, _, _)| version(c)).max().unwrap_or(1))
}

/// The body of the configuration custom payload that tells a companion mod about the
/// plugin blocks: None when plugins add none. The version, the number of
/// entries, and for each plugin block state (one for a block, or one for each way a
/// block that turns can stand, unless the client is shown the same state for all of them)
/// its block's id, the state the client is shown, the
/// vanilla state it is made from (its sounds), its hardness, its light, the tool whose
/// `mineable/` tag it is in ("" for none), a vanilla state in the tool-material tags it is
/// in (-1 for none: `data::items::tier_witness`), and whether only the right tool gets
/// its drops. (A state shown as one that real vanilla blocks have too, for want of a spare one,
/// is not among them.) Those are the facts the server's own digging goes by
/// (`destroy_progress` in game/sim.rs), so the two agree on how long a dig takes.
pub(super) fn companion_table() -> Option<Vec<u8>> {
    let r = registry();
    let blocks: Vec<_> = r.custom().collect();
    if blocks.is_empty() {
        return None;
    }
    // The states of each block that look different to the client.
    let entries: Vec<_> = blocks
        .into_iter()
        .map(|(custom, template, _)| {
            let def = r.block(custom.name).expect("a plugin block");
            let mut states: Vec<u16> = (def.base..def.base + def.state_count()).collect();
            states.retain(|&s| crate::data::java_blocks::is_known_by_look(s));
            // (Those that look the same need not follow each other: a trapdoor's with redstone
            // power and without have others between them, that are in water.)
            let mut seen = std::collections::BTreeSet::new();
            states.retain(|&s| seen.insert(shown(s)));
            (custom, template, states)
        })
        .collect();
    let count: usize = entries.iter().map(|(_, _, states)| states.len()).sum();
    let mut b = Vec::with_capacity(16 + count * 40);
    b.str(COMPANION_TABLE);
    b.var(companion_version());
    b.var(count as i32);
    for (custom, template, states) in entries {
        for state in states {
            let info = r.info(state);
            b.str(custom.name);
            b.var(shown(state) as i32);
            b.var(template as i32);
            b.f32_be(info.hardness);
            b.u8(info.emission);
            b.str(custom.tool.unwrap_or(""));
            let witness = crate::data::items::tier_witness(custom.tier).and_then(|name| r.block(name)).map_or(-1, |w| w.default as i32);
            b.var(witness);
            b.bool(info.has(crate::data::blocks::flag::REQUIRES_TOOL));
        }
    }
    Some(b)
}

/// The table of a server whose plugins have no blocks any more.
pub(super) fn no_blocks() -> Vec<u8> {
    let mut b = Vec::new();
    b.str(COMPANION_TABLE);
    b.var(1);
    b.var(0);
    b
}

/// What one sees the edges of and aims at (its outline), and what one runs into, of a state by
/// itself. (What a position does to a vanilla plant's outline, it does not to what the pack draws
/// of a plugin's.) On the server a ladder, a fence and a wall have the form of what carries them,
/// so that it agrees with a plain client on where a player can be: that stays so for what one runs
/// into, but the edges are those of what the pack draws.
fn companion_shape(state: u16) -> [&'static [[f32; 6]]; 2] {
    use crate::data::blocks::{Shape, custom_of};
    let r = registry();
    let lent = custom_of(state).is_some_and(|c| matches!(c.body().shape, Shape::Ladder | Shape::Fence | Shape::Wall));
    let seen = if lent { r.like(state).unwrap_or(state) } else { state };
    [crate::data::outlines::unmoved(seen), &r.shapes[r.info(state).shape as usize]]
}

/// The body of the configuration custom payload that tells the companion mod which plugin blocks
/// have another shape than what carries them: a ladder on a vine, a fence on a wall, a lever on a
/// sugar cane. (A plain client aims at its carrier's.) None when there are none. The version, the
/// shapes (the boxes of each, from corner to corner), and for each state the client is sent which of
/// them is its outline and which one it is run into with. A channel of its own, as a mod that knows
/// no shapes goes on reading the table.
pub(super) fn companion_shapes() -> Option<Vec<u8>> {
    let r = registry();
    let mut seen = std::collections::BTreeSet::new();
    let mut shapes: Vec<&[[f32; 6]]> = Vec::new();
    let mut entries = Vec::new();
    for state in (r.vanilla_states as u16..r.state_count() as u16).filter(|&s| crate::data::java_blocks::is_known_by_look(s)) {
        let carrier = shown(state);
        let own = companion_shape(state);
        if !seen.insert(carrier) || own == companion_shape(carrier) {
            continue;
        }
        let places = own.map(|boxes| {
            shapes.iter().position(|&s| s == boxes).unwrap_or_else(|| {
                shapes.push(boxes);
                shapes.len() - 1
            })
        });
        entries.push((carrier, places));
    }
    if entries.is_empty() {
        return None;
    }
    let mut b = Vec::new();
    b.str(COMPANION_SHAPES);
    b.var(SHAPES_VERSION);
    b.var(shapes.len() as i32);
    for boxes in &shapes {
        b.var(boxes.len() as i32);
        boxes.iter().flatten().for_each(|&v| b.f32_be(v));
    }
    b.var(entries.len() as i32);
    for (carrier, places) in entries {
        b.var(carrier as i32);
        places.iter().for_each(|&p| b.var(p as i32));
    }
    Some(b)
}

/// The table version a configuration custom payload says the companion mod read, if it
/// is the mod's answer.
pub(super) fn companion_hello(data: &[u8]) -> Option<i32> {
    let mut r = Reader::new(data);
    if r.str(256).ok()? != COMPANION_HELLO {
        return None;
    }
    r.var().ok()
}

/// The id the client is given for cracks the server draws for this player's own digging
/// (its own id is taken: the client clears that one itself every tick).
fn crack_id(player: i32) -> i32 {
    -1 - player
}

/// How long a client may go on with other blocks after it took one for gone at a tap, beside the
/// time its packets need: it is back on the block a tick or two after it hears that it is there.
const TAPPED: Duration = Duration::from_millis(250);

/// How long ago the arm of who still digs may have moved last, by then. It does each tick, and the
/// tap itself, which moves it as well, is longer ago.
const STILL: Duration = Duration::from_millis(150);

fn break_speed_attribute() -> u8 {
    crate::game::attribute::by_name("block_break_speed").unwrap_or(7)
}

impl Play {
    /// The client started to dig at `pos`. True when the block is a plugin's and the
    /// server digs it for this player (the caller then asks the game to finish the dig
    /// as soon as it is through, since the client never will).
    pub(super) fn begin_slow_dig(&mut self, pos: [i32; 3]) -> bool {
        self.end_slow_dig();
        self.slow_broke = None;
        let Some(state) = self.world.loaded_block(pos[0], pos[1], pos[2]) else { return false };
        if !self.digs_slowly(state) || self.mirages.at(pos).is_some() {
            return false;
        }
        self.slow_dig = Some(pos);
        if self.slow_tap.is_none() {
            self.send_break_speed(true);
            if registry().info(shown(state)).hardness == 0.0 {
                let there_and_back = Duration::from_millis(self.tune.tuner.latency_ms().unwrap_or(0) as u64);
                self.slow_tap = Some(std::time::Instant::now() + there_and_back + TAPPED);
            }
        }
        true
    }

    /// Whether the server does the digging of a block for this player.
    fn digs_slowly(&self, state: u16) -> bool {
        if self.gamemode != 0 || !registry().is_custom(state) {
            return false;
        }
        // The companion mod digs the plugin blocks it was told of at their own speed.
        if self.companion == companion_version() && crate::data::java_blocks::is_known_by_look(state) {
            return false;
        }
        // A plant breaks at a touch, as the one the client takes it for does.
        registry().info(shown(state)).hardness != 0.0 || registry().info(state).hardness != 0.0
    }

    /// The dig the server was doing is over (broken, given up, or the player is
    /// elsewhere): the client digs by itself again.
    pub(super) fn end_slow_dig(&mut self) {
        let Some(pos) = self.slow_dig.take() else { return };
        if self.slow_tap.is_none() {
            self.send_break_speed(false);
        }
        self.apart_cracks(self.id, pos, -1);
        let id = crack_id(self.id);
        self.c.send(cb::BLOCK_DESTRUCTION, |b| {
            b.var(id);
            b.block_pos(pos[0], pos[1], pos[2]);
            b.u8(255); // no cracks
        });
    }

    /// The time is over in which a client that took a block for gone was to come back to it. One
    /// that still swings its arm digs on. Any other has let go, and has not said so: to it there
    /// was nothing left to dig.
    pub(super) fn slow_tap_over(&mut self) {
        if self.slow_tap.is_none_or(|until| until > std::time::Instant::now()) {
            return;
        }
        self.slow_tap = None;
        match self.slow_dig {
            Some(_) if self.swung.is_some_and(|at| at.elapsed() < STILL) => {}
            Some([x, y, z]) => {
                self.end_slow_dig();
                self.game.send(ToGame::Dig { id: self.id, action: Dig::Abort, x, y, z, face: 0, seq: 0 });
            }
            None => self.send_break_speed(false),
        }
    }

    pub(super) fn in_slow_dig(&self) -> bool {
        self.slow_dig.is_some()
    }

    /// A block changed: if it is the one being dug, the dig is over. The break's
    /// particles and sound follow in `Event::BlockBroken`, which this player needs too.
    pub(super) fn slow_dig_block_changed(&mut self, pos: [i32; 3]) {
        if self.slow_dig == Some(pos) {
            self.slow_tap = None;
            self.end_slow_dig();
            self.slow_broke = Some(pos);
        }
    }

    /// Whether this player is to see and hear its own break of the block at `pos`: only
    /// when the server did the digging (otherwise the client has shown it already).
    pub(super) fn shows_own_break(&mut self, pos: [i32; 3], state: u16) -> bool {
        // (A block that takes several places breaks at the first, which nobody need have dug at,
        // and the client has seen nothing of it at the others.)
        crate::data::places::of(state).is_some() || self.slow_dig == Some(pos) || self.slow_broke.take_if(|p| *p == pos).is_some()
    }

    /// Where the cracks of the block at `pos` are seen: at the first place of one that takes
    /// several, which is the one that is drawn.
    pub(super) fn cracks_at(&self, pos: [i32; 3]) -> [i32; 3] {
        self.world.loaded_block(pos[0], pos[1], pos[2]).map_or(pos, |state| crate::data::places::first(pos, state))
    }

    /// The cracks of this player's own digging, drawn by the server during a slow dig.
    pub(super) fn own_break_progress(&mut self, pos: [i32; 3], stage: i8) {
        let at = self.cracks_at(pos);
        self.apart_cracks(self.id, at, stage);
        if self.slow_dig == Some(pos) {
            let (id, pos) = (crack_id(self.id), at);
            self.c.send(cb::BLOCK_DESTRUCTION, |b| {
                b.var(id);
                b.block_pos(pos[0], pos[1], pos[2]);
                b.u8(stage as u8);
            });
        }
    }

    /// The sight and sound of a plugin block breaking. The game's own effect for a
    /// breaking block (level event 2001) takes its sound from the block the client was
    /// shown, a note block or leaves say, so for a plugin block the server sends the two halves
    /// itself: the block's particles, which the client draws from the state's model
    /// (the plugin's, from the pack), and the block's own break sound. False for any
    /// other block: the caller sends the game's effect.
    pub(super) fn plugin_break_effect(&mut self, pos: [i32; 3], state: u16) -> bool {
        if !registry().is_custom(state) {
            return false;
        }
        let centre = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
        let particle = crate::game::particle::of_block(state);
        self.cmd_event(&crate::game::command_out::CmdEvent::Particle { particle, force: false, pos: centre, delta: [0.25; 3], speed: 0.0, count: 48 });
        if let Some(snd) = crate::data::sounds::block_sounds(state) {
            self.block_sound(pos, snd.break_sound, (snd.volume + 1.0) / 2.0, snd.pitch * 0.8);
        }
        true
    }

    /// The sound of a blow on the plugin block at `pos`, which someone digs, for the same reason:
    /// the game's own (level event 2020) is that of the block the client was shown. False when no
    /// plugin block is there.
    pub(super) fn plugin_hit_sound(&mut self, pos: [i32; 3]) -> bool {
        let Some(state) = self.world.loaded_block(pos[0], pos[1], pos[2]) else { return false };
        if !registry().is_custom(state) {
            return false;
        }
        if let Some(snd) = crate::data::sounds::block_sounds(state) {
            self.block_sound(pos, snd.hit, (snd.volume + 1.0) / 8.0, snd.pitch * 0.5);
        }
        true
    }

    /// A sound at a block, by the name of its event ("" for none).
    fn block_sound(&mut self, pos: [i32; 3], name: &str, volume: f32, pitch: f32) {
        if name.is_empty() {
            return;
        }
        self.c.send(cb::SOUND, |b| {
            super::sounds::put_sound(b, name);
            b.var(4); // SoundSource.BLOCKS
            for v in pos {
                b.i32_be(v * 8 + 4);
            }
            b.f32_be(volume);
            b.f32_be(pitch);
            b.i64_be(fastrand::i64(..));
        });
    }

    /// Light around glowing plugin blocks, as the server worked it out
    /// (`Sim::plugin_glow_keep`): the client lights its world itself, and to it such a
    /// block is a note block or leaves, which give none.
    pub(super) fn plugin_block_light(&mut self, list: &[(ChunkPos, i32, i32)]) {
        for &(pos, lo, hi) in list {
            if !self.loaded.contains(&pos) {
                continue;
            }
            let Some(data) = self.world.java_block_light(pos, lo, hi) else { continue };
            self.c.send(cb::LIGHT_UPDATE, |b| {
                b.var(pos.x);
                b.var(pos.z);
                b.bytes(&data);
            });
            self.light_sent(pos, std::time::Instant::now());
        }
    }

    /// Remember the player's real block breaking speed from an attribute update, and
    /// keep the client's at nothing while the server digs.
    pub(super) fn after_attributes(&mut self, list: &[crate::game::attribute::Attr]) {
        let id = break_speed_attribute();
        if let Some(a) = list.iter().find(|a| a.id == id) {
            self.break_speed = Some((a.base, a.mods.iter().map(|m| (m.id.clone(), m.amount, m.op)).collect()));
            if self.slow_dig.is_some() || self.slow_tap.is_some() {
                self.send_break_speed(true);
            }
        }
    }

    /// Tell the client its block breaking speed: nothing (`stopped`), or what it really is.
    fn send_break_speed(&mut self, stopped: bool) {
        let (id, attribute) = (self.id, break_speed_attribute());
        let real = if stopped { None } else { self.break_speed.clone() };
        self.c.send(cb::UPDATE_ATTRIBUTES, |b| {
            b.var(id);
            b.var(1);
            b.var(attribute as i32);
            match real {
                Some((base, mods)) => {
                    b.f64_be(base);
                    b.var(mods.len() as i32);
                    for (name, amount, op) in &mods {
                        b.str(name);
                        b.f64_be(*amount);
                        b.var(*op as i32);
                    }
                }
                None => {
                    b.f64_be(if stopped { 0.0 } else { 1.0 });
                    b.var(0);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table a companion mod gets, read back as the mod reads it: every test build has
    /// the test blocks (`data::blocks::TEST_CRATE` turns six ways and so has an entry for each;
    /// `TEST_SHAFT` lies three ways, but is shown the same).
    #[test]
    fn the_companion_mod_is_told_what_the_server_digs_by() {
        let r = registry();
        let data = companion_table().expect("test builds have plugin blocks");
        let mut rd = Reader::new(&data);
        assert_eq!(rd.str(64).unwrap(), "flint:blocks");
        assert_eq!(
            rd.var().unwrap(),
            11,
            "buttons, vines, shelves, a lightning rod, a sculk sensor, a sugar cane, waxed copper, doors, walls, pressure plates and beds carry some of them"
        );
        let count = rd.var().unwrap() as usize;
        let mut states: Vec<u16> = (r.vanilla_states as u16..r.state_count() as u16).collect();
        // (Doors look the same with redstone power and without, and walls in states none has by
        // itself as in others: the first of those that do is told. Two rails that found no room in water
        // are entities' looks there, and not told.)
        let mut told = std::collections::BTreeSet::new();
        states.retain(|&s| crate::data::java_blocks::is_known_by_look(s) && told.insert(shown(s)));
        let flat = 4 + 2 + 2 + 20 + 12 + 12;
        let green = 2 + 1 + 2 + 1;
        // A chain, a ladder, a lantern, a board and a vine.
        let hung = 6 + 8 + 4 + 16 + 1;
        // Of the bench the first of three places: that turned, in water and with its property.
        let bench = 4 * 2 * 2;
        // Entities show buttons, levers and torches on walls: the button on floors and ceilings, along
        // or across, in or out, the lever there four ways, and the torch on the ground.
        let fixed = 2 * 2 * 2 + 2 * 4 + 2;
        // Both halves of a bed, whether somebody is in it or not.
        let bed = 4 * 2;
        // (And two liquids of ten looks, and leaves in a storm, dry or wet.)
        let all = 2 + 32 + 6 + 80 + 80 + 32 + 32 + 146 + flat + green + hung + fixed + 2 * 10 + bench + bed;
        assert_eq!((count, states.len()), (all, all));
        let mut seen = Vec::new();
        for state in states {
            let id = rd.str(256).unwrap();
            let carrier = rd.var().unwrap();
            let template = rd.var().unwrap();
            let hardness = f32::from_bits(rd.i32_be().unwrap() as u32);
            let light = rd.u8().unwrap();
            let tool = rd.str(16).unwrap();
            let witness = rd.var().unwrap();
            let requires = rd.bool().unwrap();
            assert_eq!(id, r.block_of(state).name);
            assert_eq!(carrier, shown(state) as i32, "the state the client is shown");
            let carried_by = match (id, r.info(state).dampening) {
                (crate::data::blocks::TEST_AXLE, _) => "waxed_lightning_rod",
                (crate::data::blocks::TEST_STEP, _) => "sculk_sensor",
                (crate::data::blocks::TEST_HERB | crate::data::blocks::TEST_SAPLING, _) => "sugar_cane",
                (crate::data::blocks::TEST_SHRUB | crate::data::blocks::TEST_SPROUT, _) => "sugar_cane",
                (crate::data::blocks::TEST_HALVES, _) => "waxed_cut_copper_slab",
                (crate::data::blocks::TEST_STAIRS, _) => "waxed_cut_copper_stairs",
                (crate::data::blocks::TEST_DOOR, _) => "oak_door",
                (crate::data::blocks::TEST_GATE, _) => "oak_fence_gate",
                (crate::data::blocks::TEST_HATCH, _) => "iron_trapdoor",
                (crate::data::blocks::TEST_PANE, _) => "waxed_copper_bars",
                (crate::data::blocks::TEST_BED, _) => "magenta_bed",
                (crate::data::blocks::TEST_CHAIN, _) => "waxed_copper_chain",
                (crate::data::blocks::TEST_LANTERN, _) => "waxed_copper_lantern",
                (crate::data::blocks::TEST_PANEL, _) => "crimson_shelf",
                (crate::data::blocks::TEST_BUTTON, _) => "acacia_button",
                (crate::data::blocks::TEST_LEVER, _) if r.prop(state, "face") == Some("ceiling") => "weeping_vines",
                (crate::data::blocks::TEST_LEVER | crate::data::blocks::TEST_TORCH, _) => "sugar_cane",
                (crate::data::blocks::TEST_LADDER, _) if r.prop(state, "waterlogged") == Some("true") => "kelp",
                (crate::data::blocks::TEST_LADDER | crate::data::blocks::TEST_VINE, _) => "cave_vines",
                (crate::data::blocks::TEST_FENCE | crate::data::blocks::TEST_WALL, _) => {
                    let sides = crate::data::blocks::SIDES.map(|side| r.prop(state, side).is_some_and(|v| v != "false" && v != "none"));
                    let on = r.block_of(carrier as u16).name;
                    assert!(if sides == [false; 4] { on == "waxed_lightning_rod" } else { on.ends_with("_wall") }, "{id} on {on}");
                    on
                }
                (own, _) if r.custom().any(|(c, ..)| c.name == own && (c.shape.is_flat() || c.fluid.is_some())) => {
                    let on = r.block_of(carrier as u16).name;
                    let flat = ["light_weighted_pressure_plate", "heavy_weighted_pressure_plate", "tripwire"];
                    assert!(
                        if r.prop(state, "waterlogged") == Some("true") || matches!(r.prop(state, "level"), Some("0" | "9")) {
                            on == "kelp"
                        } else {
                            flat.contains(&on)
                        },
                        "{id} on {on}"
                    );
                    on
                }
                ("flint:storm_in_oak_leaves", _) => "oak_leaves",
                (_, 1) => "spruce_leaves",
                _ => "note_block",
            };
            assert_eq!(r.block_of(carrier as u16).name, carried_by, "{id}");
            assert_eq!(hardness, r.info(state).hardness);
            assert_eq!(light, r.info(state).emission);
            assert_eq!(requires, r.info(state).has(crate::data::blocks::flag::REQUIRES_TOOL));
            seen.push((id.to_string(), r.block_of(template as u16).name, tool.to_string(), (witness >= 0).then(|| r.block_of(witness as u16).name)));
        }
        assert!(rd.remaining() == 0, "nothing after the table");
        assert!(seen.contains(&(crate::data::blocks::TEST_STONE.to_string(), "stone", "pickaxe".to_string(), Some("diamond_ore"))), "{seen:?}");
        assert!(seen.contains(&(crate::data::blocks::TEST_PLANKS.to_string(), "oak_planks", "axe".to_string(), None)), "{seen:?}");
        assert!(seen.contains(&(crate::data::blocks::TEST_WINDOW.to_string(), "iron_block", "pickaxe".to_string(), None)), "{seen:?}");
        assert_eq!(seen.iter().filter(|s| s.0 == crate::data::blocks::TEST_CRATE).count(), 6, "{seen:?}");
        // The mod's answer, and anything else on that channel.
        let mut hello = Vec::new();
        hello.str("flint:hello");
        hello.var(1);
        assert_eq!(companion_hello(&hello), Some(1));
        let mut other = Vec::new();
        other.str("minecraft:brand");
        other.str("fabric");
        assert_eq!(companion_hello(&other), None);
    }

    /// With the shapes it is told of, a companion mod walks against every plugin block it knows, and
    /// aims at it, as the server does.
    #[test]
    fn the_companion_mod_is_told_of_shapes_that_carriers_do_not_have() {
        let r = registry();
        let data = companion_shapes().expect("some test blocks have other shapes than their carriers");
        let mut rd = Reader::new(&data);
        assert_eq!((rd.str(64).unwrap().to_string(), rd.var().unwrap()), ("flint:shapes".to_string(), SHAPES_VERSION));
        let mut shapes = Vec::new();
        for _ in 0..rd.var().unwrap() {
            let boxes: Vec<[f32; 6]> = (0..rd.var().unwrap()).map(|_| std::array::from_fn(|_| f32::from_bits(rd.i32_be().unwrap() as u32))).collect();
            assert!(boxes.iter().all(|b| (0..3).all(|a| b[a] < b[a + 3])), "{boxes:?}");
            assert!(!shapes.contains(&boxes), "each once");
            shapes.push(boxes);
        }
        let mut told = std::collections::BTreeMap::new();
        for _ in 0..rd.var().unwrap() {
            let carrier = rd.var().unwrap() as u16;
            let places = [rd.var().unwrap() as usize, rd.var().unwrap() as usize];
            assert!(told.insert(carrier, places).is_none(), "each state once");
        }
        assert_eq!(rd.remaining(), 0);
        let of = |s: u16| companion_shape(s).map(<[_]>::to_vec);
        let mut other = std::collections::BTreeSet::new();
        let mut seen = std::collections::BTreeSet::new();
        for s in (r.vanilla_states as u16..r.state_count() as u16).filter(|&s| crate::data::java_blocks::is_known_by_look(s)) {
            // (Some states of a wall look alike and are sent as one: it has the shape of the first.)
            if !seen.insert(shown(s)) {
                continue;
            }
            let there = told.get(&shown(s)).map_or_else(|| of(shown(s)), |places| places.map(|p| shapes[p].clone()));
            assert_eq!(there, of(s), "{} as {}", r.block_of(s).name, r.block_of(shown(s)).name);
            if told.contains_key(&shown(s)) {
                other.insert(r.block_of(s).name);
            }
        }
        assert!(told.keys().all(|s| seen.contains(s)), "no other states");
        println!("{} shapes for {} states of {other:?}, {} bytes", shapes.len(), told.len(), data.len());
        for name in [crate::data::blocks::TEST_LADDER, crate::data::blocks::TEST_FENCE] {
            assert!(other.contains(name), "{name}: {other:?}");
        }
        assert!(!other.contains(crate::data::blocks::TEST_STONE), "a cube on a cube");
        // One aims at a ladder as thin as vanilla's, and runs into it no more than into the vine.
        let north = |k: &str| match k {
            "facing" => Some("north"),
            _ => Some("false"),
        };
        let ladder = r.state(crate::data::blocks::TEST_LADDER, north).unwrap();
        let [aimed, met] = told[&shown(ladder)].map(|p| &shapes[p]);
        assert_eq!((aimed.as_slice(), met.len()), (&[[0.0, 0.0, 0.8125, 1.0, 1.0, 1.0]][..], 0));
    }
}
