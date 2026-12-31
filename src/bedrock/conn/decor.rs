//! Item frames and paintings for Bedrock clients.
//!
//! Bedrock has no item frame entity: a frame is a block (`minecraft:frame`,
//! `minecraft:glow_frame`) with a block actor holding its item. The server's frames are
//! entities as in Java, so this client is shown each one as such a block where the frame
//! hangs, and its clicks and punches on that block are passed on as a click and a hit on
//! the entity (the mapping Geyser uses). Paintings are entities on both, but Bedrock adds
//! them with a packet of their own (AddPainting) that names the picture.
//!
//! A plugin's painting is one of the game's own as far as clicks and blows go, with an actor
//! over it that wears the plugin's picture (`plugin::arts`).

use super::*;
use crate::bedrock::mobs::tag_actor;
use crate::game::item::ItemStack;
use crate::game::mob::decor;
use crate::game::mob::track::{MobSpawn, MobUpdate};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::nbt::{Compound, Tag};

type BlockAt = (i32, i32, i32);

/// A frame or painting this client is shown.
pub(super) enum Decor {
    Frame { glow: bool, pos: BlockAt, dir: u8, item: ItemStack, rotation: i32 },
    /// `pos`: its middle; `block`: where it hangs.
    Painting { pos: [f64; 3], block: [i32; 3], dir: u8, variant: i32 },
}

/// What the client holds of them.
#[derive(Default)]
pub(super) struct Decors {
    shown: HashMap<i32, Decor>,
    /// The frame shown in a block (the last one shown there: Bedrock has room for one).
    pub(super) frame_at: HashMap<BlockAt, i32>,
    /// The frame block the punch under way already hit.
    hit: Option<BlockAt>,
    /// The last click on a frame block (clients repeat a click while the button is held).
    clicked: [Option<(BlockAt, Instant)>; 2],
}

impl Decors {
    /// Forget them all (the client is leaving the dimension); the ids of those that are
    /// actors there, for removing.
    pub(super) fn take_actors(&mut self) -> Vec<i64> {
        let ids = self.actors();
        *self = Decors::default();
        ids
    }

    /// The ids of those that are actors on the client (the paintings).
    pub(super) fn actors(&self) -> Vec<i64> {
        let of = |(id, d): (&i32, &Decor)| match d {
            Decor::Painting { variant, .. } => [Some(*id as i64), overlay(*variant).map(|_| tag_actor(*id) as i64)],
            Decor::Frame { .. } => [None; 2],
        };
        let mut ids: Vec<i64> = self.shown.iter().flat_map(of).flatten().collect();
        ids.sort_unstable();
        ids
    }
}

/// A Bedrock block's network id: the FNV-1a hash of its state as little-endian NBT, the
/// way the block palette's hashes are made (`tools/gen_assets.py`).
fn block_hash(name: &str, states: &[(&str, StateValue)]) -> u32 {
    fn s(d: &mut Vec<u8>, v: &str) {
        d.extend_from_slice(&(v.len() as u16).to_le_bytes());
        d.extend_from_slice(v.as_bytes());
    }
    let mut d = vec![0x0a, 0, 0];
    d.push(8);
    s(&mut d, "name");
    s(&mut d, name);
    d.push(0x0a);
    s(&mut d, "states");
    for (k, v) in states {
        match v {
            StateValue::Byte(b) => {
                d.push(1);
                s(&mut d, k);
                d.push(*b);
            }
            StateValue::Int(i) => {
                d.push(3);
                s(&mut d, k);
                d.extend_from_slice(&i.to_le_bytes());
            }
        }
    }
    d.extend_from_slice(&[0, 0]);
    d.iter().fold(0x811c_9dc5u32, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

enum StateValue {
    Byte(u8),
    Int(i32),
}

/// The frame block for a facing (`facing_direction` counts as Java's directions do).
pub fn frame_block(glow: bool, dir: u8, map: bool) -> u32 {
    static T: std::sync::OnceLock<[u32; 24]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        std::array::from_fn(|i| {
            let (glow, dir, map) = (i >= 12, (i % 12 / 2) as i32, i % 2 == 1);
            let name = if glow { "minecraft:glow_frame" } else { "minecraft:frame" };
            block_hash(
                name,
                &[
                    ("facing_direction", StateValue::Int(dir)),
                    ("item_frame_map_bit", StateValue::Byte(map as u8)),
                    ("item_frame_photo_bit", StateValue::Byte(0)),
                ],
            )
        })
    });
    t[glow as usize * 12 + dir.min(5) as usize * 2 + map as usize]
}

/// The frame's block actor: its place, and the item with its turn when it holds one.
fn frame_actor(glow: bool, pos: BlockAt, item: &ItemStack, rotation: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String(if glow { "GlowItemFrame" } else { "ItemFrame" }.into()));
    c.insert("x", Tag::Int(pos.0));
    c.insert("y", Tag::Int(pos.1));
    c.insert("z", Tag::Int(pos.2));
    c.insert("BlockEntityVersion", Tag::Int(0));
    if let Some(i) = crate::bedrock::item_disk_nbt(item) {
        c.insert("Item", Tag::Compound(i));
        c.insert("ItemDropChance", Tag::Float(1.0));
        c.insert("ItemRotation", Tag::Float((rotation.rem_euclid(8) * 45) as f32));
    }
    c
}

/// Bedrock's name for a painting: the older pictures are spelled `SkullAndRoses`, the
/// newer ones as in Java.
pub(crate) fn motive(variant: i32) -> String {
    const OLD: [&str; 30] = [
        "kebab",
        "aztec",
        "alban",
        "aztec2",
        "bomb",
        "plant",
        "wasteland",
        "wanderer",
        "graham",
        "pool",
        "courbet",
        "sunset",
        "sea",
        "creebet",
        "match",
        "bust",
        "stage",
        "void",
        "skull_and_roses",
        "wither",
        "fighters",
        "skeleton",
        "donkey_kong",
        "pointer",
        "pigscene",
        "burning_skull",
        "earth",
        "wind",
        "water",
        "fire",
    ];
    let name = stand_in(variant);
    if !OLD.contains(&name) {
        return name.to_string();
    }
    name.split('_').map(|w| w[..1].to_ascii_uppercase() + &w[1..]).collect()
}

/// A plugin's painting, whose picture goes over the one Bedrock's game hangs there.
fn overlay(variant: i32) -> Option<&'static crate::plugin::arts::Painting> {
    crate::plugin::content::get()?.painting(decor::variant_name(variant))
}

/// The picture shown for a painting: itself, or for one a data pack brought, which Bedrock
/// does not know, the largest of the game's own that fits in its place.
fn stand_in(variant: i32) -> &'static str {
    let name = decor::variant_name(variant);
    let games = |name: &str| !name.contains(':') && crate::vanilla::datapack().get(&format!("painting_variant/{name}")).is_some();
    if games(name) {
        return name;
    }
    let (w, h) = decor::painting_size(variant);
    let own = crate::data::java_registry("painting_variant").iter().enumerate().filter(|(_, n)| games(n));
    let fits = own.filter_map(|(i, n)| {
        let (a, b) = decor::painting_size(i as i32);
        (a <= w && b <= h).then_some((a * b, *n))
    });
    fits.max().map_or("kebab", |(_, n)| n)
}

fn frame_of(m: &MobSpawn) -> Decor {
    let pos = (m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32);
    let (item, rotation) = frame_data(&m.data);
    Decor::Frame { glow: m.ty == ty::GLOW_ITEM_FRAME, pos, dir: decor::from_3d(m.data.get(meta::HANGING_ENTITY_DIRECTION).as_int()), item, rotation }
}

fn frame_data(data: &crate::game::mob::data::Synced) -> (ItemStack, i32) {
    let item = match data.get(meta::ITEM_FRAME_ITEM) {
        crate::game::mob::data::Value::Item(s) => s.clone(),
        _ => ItemStack::EMPTY,
    };
    (item, data.get(meta::ITEM_FRAME_ROTATION).as_int())
}

fn painting_of(m: &MobSpawn) -> Decor {
    let block = [m.pos[0].floor() as i32, m.pos[1].floor() as i32, m.pos[2].floor() as i32];
    let dir = decor::from_3d(m.data.get(meta::HANGING_ENTITY_DIRECTION).as_int());
    let variant = m.data.get(meta::PAINTING_PAINTING_VARIANT).as_int();
    Decor::Painting { pos: middle(block, dir, variant), block, dir, variant }
}

/// A picture's middle, flat against the wall: where Java's entity is too.
fn middle(block: [i32; 3], dir: u8, variant: i32) -> [f64; 3] {
    let bb = decor::painting_box(block, dir, variant);
    std::array::from_fn(|i| (bb.min[i] + bb.max[i]) / 2.0)
}

impl Conn {
    /// Show a frame or painting. False for every other mob.
    pub(super) fn show_decor(&mut self, m: &MobSpawn) -> bool {
        let d = match m.ty {
            ty::ITEM_FRAME | ty::GLOW_ITEM_FRAME => frame_of(m),
            ty::PAINTING => painting_of(m),
            _ => return false,
        };
        self.hide_decor(m.id);
        if let Decor::Frame { pos, .. } = &d {
            self.decor.frame_at.insert(*pos, m.id);
        }
        self.decor.shown.insert(m.id, d);
        self.send_decor(m.id);
        true
    }

    /// The packets that show one: the frame's block and block actor, or the painting.
    fn send_decor(&mut self, id: i32) {
        match self.decor.shown.get(&id) {
            Some(Decor::Frame { glow, pos, dir, item, rotation }) => {
                // A map covers the whole face of its frame (`item_frame_map_bit`).
                let map = !item.is_empty() && item.info().name == "filled_map" && decor::framed_map(item).is_some();
                let (pos, block) = (*pos, frame_block(*glow, *dir, map));
                let actor = frame_actor(*glow, pos, item, *rotation);
                if !self.loaded.contains(&ChunkPos::of_block(pos.0, pos.2)) {
                    // It is sent with its chunk (`decor_in_chunks`).
                    return;
                }
                self.send(UPDATE_BLOCK, |b| {
                    b.block_pos(pos.0, pos.1, pos.2);
                    b.uvar(block);
                    b.uvar(0b11); // neighbours | network
                    b.uvar(0);
                });
                // A frame hung under water: the frame block takes the water's place in the
                // first layer, so the water goes to the second one.
                let under = crate::game::fluid::of(self.world.get_block(pos.0, pos.1, pos.2));
                if under.kind == data::behavior::WATER && under.source {
                    let water = data::java_to_bedrock()[data::generated::WATER as usize];
                    self.send(UPDATE_BLOCK, |b| {
                        b.block_pos(pos.0, pos.1, pos.2);
                        b.uvar(water);
                        b.uvar(0b11);
                        b.uvar(1);
                    });
                }
                self.send(BLOCK_ACTOR_DATA, |b| {
                    b.block_pos(pos.0, pos.1, pos.2);
                    crate::nbt::write_bedrock_network(&actor, b);
                });
            }
            Some(Decor::Painting { pos, dir, variant, .. }) => {
                let (pos, title, over) = (*pos, motive(*variant), overlay(*variant));
                // South 0, west 1, north 2, east 3: Java's horizontal numbering.
                let facing = decor::dir_2d(*dir);
                self.send(ADD_PAINTING, |b| {
                    b.zz64(id as i64);
                    b.uvar64(id as u64);
                    b.vec3(pos[0] as f32, pos[1] as f32, pos[2] as f32);
                    b.zz32(facing);
                    b.str(&title);
                });
                if let Some(p) = over {
                    let foot = [pos[0] as f32, (pos[1] - p.size.1 as f64 / 2.0) as f32, pos[2] as f32];
                    let (packet, body) = crate::bedrock::mobs::picture(tag_actor(id), &p.actor, foot, facing as f32 * 90.0);
                    self.send(packet, |b| b.extend_from_slice(&body));
                }
            }
            None => {}
        }
    }

    /// Take a frame or painting away again. False when this client was not shown one
    /// under the id.
    pub(super) fn hide_decor(&mut self, id: i32) -> bool {
        match self.decor.shown.remove(&id) {
            Some(Decor::Frame { pos, .. }) => {
                if self.decor.frame_at.get(&pos) == Some(&id) {
                    self.decor.frame_at.remove(&pos);
                    if self.decor.hit == Some(pos) {
                        self.decor.hit = None;
                    }
                    // Whatever the world has there shows again.
                    if self.loaded.contains(&ChunkPos::of_block(pos.0, pos.2)) {
                        let state = self.world.get_block(pos.0, pos.1, pos.2);
                        self.update_block(pos.0, pos.1, pos.2, state, true);
                    }
                }
                true
            }
            Some(Decor::Painting { variant, .. }) => {
                self.take_down(id, variant);
                true
            }
            None => false,
        }
    }

    /// The packets that take a painting off the wall.
    fn take_down(&mut self, id: i32, variant: i32) {
        self.send(REMOVE_ACTOR, |b| b.zz64(id as i64));
        if overlay(variant).is_some() {
            self.send(REMOVE_ACTOR, |b| b.zz64(tag_actor(id) as i64));
        }
    }

    /// A change to a shown frame or painting. False when the id is not one of them.
    pub(super) fn decor_update(&mut self, u: &MobUpdate) -> bool {
        let id = u.id();
        let Some(d) = self.decor.shown.get_mut(&id) else { return false };
        // (Java's teleports say where its middle is; the block it hangs in comes with its next update.)
        if matches!(u, MobUpdate::Move { path, .. } if path.put.is_some()) {
            return true;
        }
        match (u, d) {
            (MobUpdate::Data { data, .. }, Decor::Frame { dir, item, rotation, .. }) => {
                let (new_item, new_rotation) = frame_data(data);
                let new_dir = decor::from_3d(data.get(meta::HANGING_ENTITY_DIRECTION).as_int());
                if (new_dir, new_rotation) != (*dir, *rotation) || new_item != *item {
                    (*dir, *item, *rotation) = (new_dir, new_item, new_rotation);
                    self.send_decor(id);
                }
            }
            (MobUpdate::Move { to, pos: true, .. } | MobUpdate::Move { to, sync: true, .. }, Decor::Frame { pos, .. }) => {
                let new = (to[0].floor() as i32, to[1].floor() as i32, to[2].floor() as i32);
                let old = *pos;
                if new != old {
                    *pos = new;
                    if self.decor.frame_at.get(&old) == Some(&id) {
                        self.decor.frame_at.remove(&old);
                        if self.loaded.contains(&ChunkPos::of_block(old.0, old.2)) {
                            let state = self.world.get_block(old.0, old.1, old.2);
                            self.update_block(old.0, old.1, old.2, state, true);
                        }
                    }
                    self.decor.frame_at.insert(new, id);
                    self.send_decor(id);
                }
            }
            (MobUpdate::Move { to, pos: true, .. } | MobUpdate::Move { to, sync: true, .. }, Decor::Painting { pos, block, dir, variant }) => {
                *block = to.map(|c| c.floor() as i32);
                let new = middle(*block, *dir, *variant);
                // Only a painting that really moved is taken down and put up again.
                if new != *pos {
                    *pos = new;
                    let variant = *variant;
                    self.take_down(id, variant);
                    self.send_decor(id);
                }
            }
            (MobUpdate::Data { data, .. }, Decor::Painting { pos, block, dir, variant }) => {
                let new = (decor::from_3d(data.get(meta::HANGING_ENTITY_DIRECTION).as_int()), data.get(meta::PAINTING_PAINTING_VARIANT).as_int());
                let old = (*dir, *variant);
                if new != old {
                    (*dir, *variant) = new;
                    *pos = middle(*block, new.0, new.1);
                    self.take_down(id, old.1);
                    self.send_decor(id);
                }
            }
            _ => {}
        }
        true
    }

    /// Chunks were sent: the frames in them go on top (a chunk comes as the world has it,
    /// without them).
    pub(super) fn decor_in_chunks(&mut self, chunks: &[ChunkPos]) {
        if self.decor.frame_at.is_empty() {
            return;
        }
        let mut ids: Vec<i32> = self.decor.frame_at.iter().filter(|(p, _)| chunks.contains(&ChunkPos::of_block(p.0, p.2))).map(|(_, id)| *id).collect();
        ids.sort_unstable();
        for id in ids {
            self.send_decor(id);
        }
    }

    /// The world's block where a frame is shown is air (now): the frame shows, not the air.
    /// False when there is no frame.
    pub(super) fn decor_block_changed(&mut self, pos: BlockAt) -> bool {
        let Some(&id) = self.decor.frame_at.get(&pos) else { return false };
        self.send_decor(id);
        true
    }

    /// A click on a block: on a frame's block it is a click on the frame.
    pub(super) fn frame_click(&mut self, pos: BlockAt, hand: u8) -> bool {
        let Some(&target) = self.decor.frame_at.get(&pos) else { return false };
        let now = Instant::now();
        // The same click again (clients send it twice, and again while the button is held).
        let last = self.decor.clicked[hand as usize].replace((pos, now));
        let repeat = last.is_some_and(|(p, t)| p == pos && now.duration_since(t) < Duration::from_millis(150));
        if !repeat && self.stage == Stage::Playing {
            self.game.send(ToGame::InteractEntity { id: self.id, target, hand, at: [0.0; 3] });
        }
        true
    }

    /// A step of breaking a block: on a frame's block it is one hit on the frame for the
    /// whole punch, however long the button is held.
    pub(super) fn frame_dig(&mut self, pos: BlockAt, action: i32) -> bool {
        let ends = matches!(action, ACTION_ABORT_BREAK | ACTION_PREDICT_DESTROY_BLOCK);
        let Some(&target) = self.decor.frame_at.get(&pos) else {
            if ends || action == ACTION_START_BREAK {
                self.decor.hit = None;
            }
            return false;
        };
        if !matches!(action, ACTION_START_BREAK | ACTION_CONTINUE_DESTROY_BLOCK | ACTION_CRACK_BREAK | ACTION_ABORT_BREAK | ACTION_PREDICT_DESTROY_BLOCK) {
            return false;
        }
        if (action == ACTION_START_BREAK || self.decor.hit != Some(pos)) && self.stage == Stage::Playing {
            self.acts_now();
            self.game.send(ToGame::Attack { id: self.id, target });
        }
        self.decor.hit = if ends { None } else { Some(pos) };
        if action == ACTION_PREDICT_DESTROY_BLOCK {
            // The client took the block away on its own: a frame still there shows again.
            self.send_decor(target);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hash is the one the block palette was built with.
    #[test]
    fn block_hashes_match_the_palette() {
        // Java's state 0 is air.
        assert_eq!(block_hash("minecraft:air", &[]), crate::data::java_to_bedrock()[0]);
        // Six facings of two frames with and without a map: all different.
        let mut all: Vec<u32> = (0..24).map(|i| frame_block(i >= 12, (i % 12 / 2) as u8, i % 2 == 1)).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 24);
    }

    #[test]
    fn painting_names() {
        assert_eq!(motive(decor::variant_id("skull_and_roses").unwrap()), "SkullAndRoses");
        assert_eq!(motive(decor::variant_id("aztec2").unwrap()), "Aztec2");
        assert_eq!(motive(decor::variant_id("prairie_ride").unwrap()), "prairie_ride");
    }
}
