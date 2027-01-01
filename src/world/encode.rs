//! Network encodings of a chunk column for both editions.
//!
//! Each edition's chunk packet is split into a per-chunk *head* (packet id + X/Z) and a
//! *tail* that only depends on the chunk contents. Tails are built and compressed once
//! and shared by every player; sending a chunk is then a handful of header bytes plus a
//! memcpy (see `net::deflate`).

use super::chunk::{Chunk, HM_MOTION_BLOCKING, HM_MOTION_BLOCKING_NO_LEAVES, HM_WORLD_SURFACE, Inside};
use super::relight;
use crate::data;
use crate::data::blocks::registry;
use crate::data::generated as ids;
use crate::nbt::{self, Tag};
use crate::net::buf::Put;
use crate::net::deflate::{SplicedTail, keep_buffer, take_buffer};

/// Plains in Bedrock's biome id space (fallback for biomes Bedrock lacks).
pub const BEDROCK_PLAINS: i32 = 1;

/// Java: everything after `id, x, z` in `level_chunk_with_light`, precompressed.
pub struct JavaChunk {
    /// Uncompressed bytes, kept only when they may be sent uncompressed.
    pub raw: Vec<u8>,
    pub spliced: SplicedTail,
    /// What is left out of it.
    pub hiding: super::buried::Hiding,
    /// From this height on several biomes are sent as one (`high_air`).
    pub plain_from: i32,
}

impl JavaChunk {
    /// `well`: worth making small (`SplicedTail::last`). `keep_raw_below`: keep the raw bytes
    /// if shorter (the compression threshold).
    pub fn build(c: &Chunk, level: u32, well: bool, keep_raw_below: usize) -> Self {
        let raw = java_tail(c);
        let spliced = SplicedTail::last(&raw, level, well);
        let kept = if raw.len() < keep_raw_below { raw.as_slice().to_vec() } else { Vec::new() };
        keep_buffer(raw);
        Self { raw: kept, spliced, hiding: Default::default(), plain_from: super::high_air::NOWHERE }
    }
}

/// Bedrock: the content-dependent part of `level_chunk`, precompressed.
pub struct BedrockChunk {
    pub sub_chunk_count: u32,
    /// Length of the payload ByteArray contents + trailing `client_biome_update` byte.
    pub raw_len: usize,
    pub spliced: SplicedTail,
    /// For clients that keep land.
    pub parts: crate::bedrock::parts::Parts,
    /// What is left out of it.
    pub hiding: super::buried::Hiding,
}

impl BedrockChunk {
    pub fn build(c: &Chunk, level: u32, well: bool, pos: super::ChunkPos) -> Self {
        // (One for every player: its signs are in English.)
        let _reader = crate::text::read_by(None);
        let (sub_chunk_count, raw) = bedrock_tail(c, pos);
        let made = Self { sub_chunk_count, raw_len: raw.len(), spliced: SplicedTail::new(&raw, level, well), parts: Default::default(), hiding: Default::default() };
        keep_buffer(raw);
        made
    }
}

fn bits_for(n: usize) -> u32 {
    if n <= 1 { 0 } else { usize::BITS - (n - 1).leading_zeros() }
}

/// The width a chunk's palette indices are sent with, for a palette that needs `bits`. The
/// games read any width that is large enough. One that fills whole bytes repeats where the
/// blocks do, so chunks compress to a tenth less (Bedrock's to an eighth) than with 5 or 6
/// bits, where the same blocks look different at every offset. (Bytes instead of 4 bits are
/// no gain: two blocks already share a byte the same way everywhere.)
fn wire_bits(bits: u32) -> u32 {
    match bits {
        3 => 4,
        5..=7 => 8,
        b => b,
    }
}

/// Pack values into big-endian longs, `64 / bits` entries per long (no spanning).
fn pack_longs(out: &mut Vec<u8>, values: impl Iterator<Item = u64>, bits: u32, count: usize) {
    let per = (64 / bits) as usize;
    let longs = count.div_ceil(per);
    let mut cur = 0u64;
    let mut n = 0usize;
    let mut written = 0usize;
    for v in values {
        cur |= v << (n as u32 * bits);
        n += 1;
        if n == per {
            out.i64_be(cur as i64);
            written += 1;
            cur = 0;
            n = 0;
        }
    }
    if n > 0 {
        out.i64_be(cur as i64);
        written += 1;
    }
    debug_assert_eq!(written, longs);
}

/// Biome registry size, for the direct (global) palette width.
fn biome_bits() -> u32 {
    bits_for(data::biome_looks::java_count())
}

/// A section's biomes, one per block: single value, palette (1-8 bits) or direct registry ids.
pub(super) fn write_java_biomes(out: &mut Vec<u8>, biomes: &super::chunk::Blocks) {
    java_storage(out, biomes, data::biome_looks::java_number, biome_bits());
}

/// The blocks or biomes of a section for Java (`PalettedContainer.write`): what vanilla
/// sends is what it has in memory, and so does Flint, but for the width of the indices
/// (`wire_bits`). `all` bits hold any value there is.
fn java_storage(out: &mut Vec<u8>, b: &super::chunk::Blocks, show: impl Fn(u16) -> u32, all: u32) {
    match b.look() {
        Inside::One(s) => {
            out.u8(0);
            out.var(show(s) as i32);
        }
        Inside::Many(palette, idx) if palette.len() <= 256 => {
            let bits = wire_bits(idx.bits as u32);
            out.u8(bits as u8);
            out.var(palette.len() as i32);
            palette.iter().for_each(|&s| out.var(show(s) as i32));
            if bits == idx.bits as u32 {
                idx.longs().iter().for_each(|&l| out.i64_be(l as i64));
            } else if let Some(all) = idx.bytes() {
                // (Eight in a long, the first lowest, and the highest byte is sent first.)
                all.as_chunks::<8>().0.iter().for_each(|&eight| out.i64_be(i64::from_le_bytes(eight)));
            } else {
                let mut v = [0; 4096];
                idx.unpack(&mut v);
                pack_longs(out, v.iter().map(|&i| i as u64), bits, 4096);
            }
        }
        Inside::Many(palette, idx) => {
            let mut v = [0; 4096];
            idx.unpack(&mut v);
            out.u8(all as u8);
            pack_longs(out, v.iter().map(|&i| show(palette[i as usize]) as u64), all, 4096);
        }
    }
}

/// Every section's biomes, as Java's chunks_biomes packet carries a chunk.
pub fn java_biomes(c: &Chunk) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    for s in c.sections.range(c.dim.section_range()) {
        write_java_biomes(&mut out, &s.biomes);
    }
    out
}

pub fn java_tail(c: &Chunk) -> Vec<u8> {
    let mut out = take_buffer();
    // Heightmaps, in vanilla's order: motion_blocking_no_leaves, world_surface, motion_blocking.
    out.var(3);
    for (ty, k) in [(5, HM_MOTION_BLOCKING_NO_LEAVES), (1, HM_WORLD_SURFACE), (4, HM_MOTION_BLOCKING)] {
        out.var(ty);
        let bits = c.dim.heightmap_bits();
        out.var(256usize.div_ceil(64 / bits as usize) as i32);
        let off = c.dim.heightmap_offset();
        pack_longs(&mut out, c.heightmaps.of(k).into_iter().map(|h| h.saturating_sub(off) as u64), bits as u32, 256);
    }
    // Sections (the dimension's range). A Java client is sent the states it knows: a
    // plugin's block goes as the vanilla state that carries its look (`java_blocks`).
    let shown = data::java_blocks::shown_table();
    let show = |state: u16| shown.map_or(state, |t| t[state as usize]);
    let mut sections = Vec::with_capacity(2048);
    for s in c.sections.range(c.dim.section_range()) {
        sections.i16_be(s.non_air as i16);
        sections.i16_be(s.fluids as i16);
        java_storage(&mut sections, &s.blocks, |s| show(s) as u32, bits_for(ids::JAVA_STATE_COUNT));
        write_java_biomes(&mut sections, &s.biomes);
    }
    out.var(sections.len() as i32);
    out.bytes(&sections);

    // Block entities: packed xz, y, type, then the network NBT the client renders from.
    // (Those of plugin blocks stay here: no client has a type for them.)
    let known = |be: &&nbt::Compound| !be.str("id").is_some_and(|id| !id.starts_with("minecraft:") && crate::data::block_entities::of_plugin(id));
    out.var(c.block_entities.values().filter(known).count() as i32);
    for (&key, be) in c.block_entities.iter().filter(|(_, be)| known(be)) {
        let id = be.str("id").unwrap_or("");
        let ty = ids::BLOCK_ENTITY_TYPES.iter().position(|t| *t == id.strip_prefix("minecraft:").unwrap_or(id)).unwrap_or(0);
        out.u8((((key & 15) << 4) | ((key >> 4) & 15)) as u8);
        out.i16_be(((key >> 8) as i32 + super::min_y()) as i16);
        out.var(ty as i32);
        let tag = java_update_tag(ids::BLOCK_ENTITY_TYPES.get(ty).copied().unwrap_or(""), be);
        nbt::write_network(&Tag::Compound(tag), &mut out);
    }

    java_light(c, &mut out);
    out
}

/// A chunk's light as Java sends it (`ClientboundLightUpdatePacketData`): the end of a
/// chunk packet, and the body of a light update after the chunk's position.
pub fn java_light(c: &Chunk, out: &mut Vec<u8>) {
    // Light, over the dimension's light sections (bit 0 = one section below its floor). As
    // vanilla sends it: sections with blocks and those just below and above have light of
    // their own, as data or marked as all dark. In the open space further off block light is
    // dark, and sky light is that of the lowest layer above, 15 at the top: the client works
    // that out itself. Only what differs from it is sent as well.
    let lr = c.dim.light_range();
    let sky = c.dim.has_skylight();
    let blocks = |li: usize| li > 0 && c.sections.get(li - 1).is_some_and(|s| !s.is_empty());
    let (mut sky_mask, mut dark_sky, mut block_mask, mut dark) = (Bits::default(), Bits::default(), Bits::default(), Bits::default());
    let mut worked_out = Some(15);
    for li in lr.clone().rev() {
        let bit = li - lr.start;
        let near = blocks(li) || blocks(li + 1) || li > 0 && blocks(li - 1);
        let level = c.sky[li].uniform();
        if sky && (near || level.is_none() || level != worked_out) {
            if level == Some(0) {
                dark_sky.set(bit);
            } else {
                sky_mask.set(bit);
            }
            worked_out = c.sky[li].lowest_layer();
        }
        if c.block_light[li].uniform() != Some(0) {
            block_mask.set(bit);
        } else if near {
            dark.set(bit);
        }
    }
    sky_mask.write(out);
    block_mask.write(out);
    dark_sky.write(out);
    dark.write(out);
    for (mask, light) in [(&sky_mask, &c.sky), (&block_mask, &c.block_light)] {
        out.var(mask.count() as i32);
        for li in lr.clone().filter(|li| mask.has(li - lr.start)) {
            out.var(2048);
            light[li].write(out);
        }
    }
}

/// Which light of its own a chunk has in sections with no blocks in or beside them: it comes
/// from the chunks around it. A client only keeps it while it has those (`java_light` sends it
/// besides what the client works out).
pub fn light_from_beside(c: &Chunk) -> relight::Sections {
    let blocks = |li: usize| li > 0 && c.sections.get(li - 1).is_some_and(|s| !s.is_empty());
    let (mut worked_out, mut of) = (Some(15), relight::NONE);
    for li in c.dim.light_range().rev() {
        let level = c.sky[li].uniform();
        let other = c.dim.has_skylight() && (level.is_none() || level != worked_out);
        worked_out = c.sky[li].lowest_layer();
        if blocks(li) || blocks(li + 1) || li > 0 && blocks(li - 1) {
            continue;
        }
        if other {
            relight::add(&mut of, true, li);
        }
        if c.block_light[li].uniform() != Some(0) {
            relight::add(&mut of, false, li);
        }
    }
    of
}

/// The light of these sections of a chunk, as the body of a Java light update after the chunk's
/// position: the client keeps the light it has for one that is left out (and has no use for one
/// it does not keep light for). With them goes what it would only guess (`light_from_beside`).
pub fn java_some_light(c: &Chunk, of: relight::Sections, out: &mut Vec<u8>) {
    let lr = c.dim.light_range();
    let beside = light_from_beside(c);
    let lights = [(true, &c.sky), (false, &c.block_light)];
    let (mut masks, mut dark) = ([Bits::default(), Bits::default()], [Bits::default(), Bits::default()]);
    for (i, &(sky, light)) in lights.iter().enumerate().filter(|(_, l)| !l.0 || c.dim.has_skylight()) {
        for li in lr.clone().filter(|&li| relight::has(of, sky, li) || relight::has(beside, sky, li)) {
            let to = if light[li].uniform() == Some(0) { &mut dark[i] } else { &mut masks[i] };
            to.set(li - lr.start);
        }
    }
    masks.iter().chain(&dark).for_each(|m| m.write(out));
    for (mask, (_, light)) in masks.iter().zip(lights) {
        out.var(mask.count() as i32);
        for li in lr.clone().filter(|li| mask.has(li - lr.start)) {
            out.var(2048);
            light[li].write(out);
        }
    }
}

/// A chunk's block light alone, for the light sections `lo..=hi` (indices into
/// `Chunk::block_light`), as the body of a Java light update after the chunk's position.
/// The client keeps the light it has for every section that is left out.
pub fn java_block_light(c: &Chunk, lo: usize, hi: usize, out: &mut Vec<u8>) {
    let lr = c.dim.light_range();
    let (mut block_mask, mut empty_block) = (Bits::default(), Bits::default());
    for li in lo.max(lr.start)..(hi + 1).min(lr.end) {
        if c.block_light[li].uniform() == Some(0) {
            empty_block.set(li - lr.start);
        } else {
            block_mask.set(li - lr.start);
        }
    }
    Bits::default().write(out); // sky light mask
    block_mask.write(out);
    Bits::default().write(out); // empty sky light mask
    empty_block.write(out);
    out.var(0); // sky light arrays
    out.var(block_mask.count() as i32);
    for li in lr.clone() {
        if block_mask.has(li - lr.start) {
            out.var(2048);
            c.block_light[li].write(out);
        }
    }
}

/// Which of a chunk's light sections something goes for: at most 256 of them (a dimension
/// is 4064 blocks tall at the most).
#[derive(Default)]
struct Bits([u8; 32]);

impl Bits {
    fn set(&mut self, i: usize) {
        self.0[i / 8] |= 1 << (i % 8);
    }
    fn has(&self, i: usize) -> bool {
        self.0[i / 8] >> (i % 8) & 1 != 0
    }
    fn count(&self) -> u32 {
        self.0.iter().map(|b| b.count_ones()).sum()
    }
    /// 26.3+ BitSet encoding: VarInt byte count, little-endian bytes, trailing zeros trimmed.
    fn write(&self, out: &mut Vec<u8>) {
        let n = self.0.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        out.var(n as i32);
        out.bytes(&self.0[..n]);
    }
}

/// One Bedrock palette storage of 4096 entries (index x<<8 | z<<4 | y).
fn bedrock_storage(out: &mut Vec<u8>, pal: &[i32], idx: impl Fn(usize, usize, usize) -> u32) {
    if pal.len() == 1 {
        out.u8(1); // 0 bits, network flag
        out.zz32(pal[0]);
        return;
    }
    let bits = match wire_bits(bits_for(pal.len())) {
        b @ 1..=8 => b,
        _ => 16,
    };
    out.u8(((bits << 1) | 1) as u8);
    let per = (32 / bits) as usize;
    let (mut word, mut n) = (0u32, 0);
    for x in 0..16usize {
        for z in 0..16usize {
            for y in 0..16usize {
                word |= idx(x, y, z) << (n as u32 * bits);
                n += 1;
                if n == per {
                    out.u32_le(word);
                    (word, n) = (0, 0);
                }
            }
        }
    }
    if n > 0 {
        out.u32_le(word);
    }
    out.zz32(pal.len() as i32);
    for &h in pal {
        out.zz32(h);
    }
}

/// The other half of a double chest (Java `ChestBlock.getConnectedDirection`), if paired.
pub fn chest_partner(x: i32, z: i32, state: u16) -> Option<(i32, i32)> {
    let r = registry();
    let facing = r.prop(state, "facing")?;
    let (dx, dz) = match (r.prop(state, "type")?, facing) {
        ("single", _) => return None,
        // LEFT: the partner is clockwise of the facing; RIGHT: counter-clockwise.
        ("left", "north") | ("right", "south") => (1, 0),
        ("left", "south") | ("right", "north") => (-1, 0),
        ("left", "east") | ("right", "west") => (0, 1),
        ("left", "west") | ("right", "east") => (0, -1),
        _ => return None,
    };
    Some((x + dx, z + dz))
}

/// Whether Java clients are told when the data of a block entity changes (`getUpdatePacket`).
pub fn java_told(ty: &str) -> bool {
    matches!(
        ty,
        "banner" | "beacon" | "brushable_block" | "campfire" | "conduit" | "copper_golem_statue" | "creaking_heart" | "decorated_pot" | "end_gateway" | "hanging_sign" | "jigsaw" | "mob_spawner"
            | "shelf" | "sign" | "skull" | "structure_block" | "test_block" | "test_instance_block" | "trial_spawner" | "vault"
    )
}

/// What a Java client is told about a block entity (vanilla `getUpdateTag`): most send
/// nothing; campfires and shelves their items; signs, banners, skulls, beacons and the like
/// everything they save.
pub fn java_update_tag(ty: &str, be: &crate::nbt::Compound) -> crate::nbt::Compound {
    let mut out = crate::nbt::Compound::new();
    match ty {
        "campfire" | "shelf" => {
            out.insert("Items", be.get("Items").cloned().unwrap_or(Tag::List(0, Vec::new())));
            if ty == "shelf" {
                out.insert("align_items_to_bottom", be.get("align_items_to_bottom").cloned().unwrap_or(Tag::Byte(0)));
            }
        }
        "brushable_block" => {
            // The find and the face it is brushed from (the game adds that one while the
            // block is being brushed: it is never saved).
            for k in ["item", "hit_direction"] {
                if let Some(v) = be.get(k) {
                    out.insert(k, v.clone());
                }
            }
        }
        "conduit" => {
            // The mob it hunts; the game adds what Bedrock is told beside it.
            if let Some(v) = be.get("Target") {
                out.insert("Target", v.clone());
            }
        }
        "trial_spawner" => out = crate::game::trial::trial_update_tag(be),
        "vault" => out = crate::game::trial::vault_update_tag(be),
        "banner" | "beacon" | "creaking_heart" | "decorated_pot" | "sign" | "hanging_sign" | "skull" | "end_gateway" | "mob_spawner" | "structure_block" | "jigsaw"
        | "test_block" | "test_instance_block" => {
            out = be.clone();
            // (Vanilla sends no `components` either: custom data, where plugins keep theirs.)
            for k in ["id", "x", "y", "z", "keepPacked", "SpawnPotentials", "components"] {
                out.remove(k);
            }
        }
        _ => {}
    }
    out
}

/// What a Bedrock client needs to know about a block's block actor, if anything. Bedrock
/// chest states carry no left/right: double chests pair through their block actors; a
/// campfire's food is drawn from its block actor (given its saved data).
/// Bedrock's `PistonArm` block actor (the arm is drawn from it, not from blocks).
pub fn bedrock_piston_arm(x: i32, y: i32, z: i32, sticky: bool, state: u8, progress: f32, attached: &[[i32; 3]]) -> crate::nbt::Compound {
    use crate::nbt::Tag;
    let mut c = crate::nbt::Compound::new();
    c.insert("id", Tag::String("PistonArm".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("Progress", Tag::Float(progress));
    c.insert("LastProgress", Tag::Float(progress));
    c.insert("State", Tag::Byte(state as i8));
    c.insert("NewState", Tag::Byte(state as i8));
    c.insert("Sticky", Tag::Byte(sticky as i8));
    c.insert("isMovable", Tag::Byte((state == 0) as i8));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("AttachedBlocks", Tag::List(3, attached.iter().flatten().map(|&v| Tag::Int(v)).collect()));
    c.insert("BreakBlocks", Tag::List(3, Vec::new()));
    c
}

/// Bedrock's `MovingBlock` block actor: a block a piston moves to `pos`.
pub fn bedrock_moving_block(pos: [i32; 3], moved: u16, piston: [i32; 3], expanding: bool) -> crate::nbt::Compound {
    use crate::nbt::Tag;
    let block = |s: u16| Tag::Compound(crate::data::bedrock_states::named(s).unwrap_or_default());
    let mut c = crate::nbt::Compound::new();
    c.insert("id", Tag::String("MovingBlock".into()));
    c.insert("x", Tag::Int(pos[0]));
    c.insert("y", Tag::Int(pos[1]));
    c.insert("z", Tag::Int(pos[2]));
    c.insert("BlockEntityVersion", Tag::Int(0));
    c.insert("movingBlock", block(moved));
    c.insert("movingBlockExtra", block(crate::data::generated::AIR));
    c.insert("pistonPosX", Tag::Int(piston[0]));
    c.insert("pistonPosY", Tag::Int(piston[1]));
    c.insert("pistonPosZ", Tag::Int(piston[2]));
    c.insert("expanding", Tag::Byte(expanding as i8));
    c
}

pub fn bedrock_block_actor(x: i32, y: i32, z: i32, state: u16, be: Option<&crate::nbt::Compound>) -> Option<crate::nbt::Compound> {
    use crate::nbt::Tag;
    // (With a look of a resource pack it is a block that has none: a pot with its flower is one model.)
    if crate::plugin::block_looks::has(state) {
        return None;
    }
    let name = registry().block_of(state).name;
    if name == "campfire" || name == "soul_campfire" {
        return be.map(|be| bedrock_campfire(x, y, z, be));
    }
    if name == "spawner" {
        return Some(crate::game::spawner::bedrock_mob_spawner(x, y, z, be));
    }
    if name == "trial_spawner" {
        return Some(crate::game::trial::bedrock_trial_spawner(x, y, z, be));
    }
    if name == "vault" {
        return Some(crate::game::trial::bedrock_vault(be, &|s| crate::bedrock::item_disk_nbt(s).unwrap_or_default()));
    }
    if name == "structure_block" || name == "jigsaw" {
        return crate::game::bedrock_structure_actor(x, y, z, state, be);
    }
    // Signs, flower pots and the other blocks of the interaction features (game/blockfx.rs).
    if let Some(a) = crate::game::blockfx::bedrock_block_actor(state, x, y, z, be) {
        return Some(a);
    }
    if let Some(color) = crate::game::banner::banner_color(name) {
        // Bedrock banner blocks have no colour: the block actor carries it and the layers.
        let mut c = crate::nbt::Compound::new();
        c.insert("id", Tag::String("Banner".into()));
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        c.insert("Base", Tag::Int(15 - color as i32));
        c.insert("Type", Tag::Int(0));
        let layers = crate::game::banner::layers(be.and_then(|be| be.get("patterns")));
        crate::game::banner::bedrock_patterns(&layers, &mut c);
        return Some(c);
    }
    if name == "crafter" {
        let mut data = [0; 10];
        if let Some(be) = be {
            if let Some(Tag::IntArray(v)) = be.get("disabled_slots") {
                for &i in v {
                    if (0..9).contains(&i) {
                        data[i as usize] = 1;
                    }
                }
            }
            data[9] = be.int("triggered").unwrap_or(0) as i32;
        }
        let mut c = crate::nbt::Compound::new();
        bedrock_crafter(x, y, z, &data, &mut c);
        return Some(c);
    }
    if name == "beacon" {
        // The chosen effects by Bedrock id (the client works out the levels and the beam).
        let mut c = crate::nbt::Compound::new();
        c.insert("id", Tag::String("Beacon".into()));
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        c.insert("BlockEntityVersion", Tag::Int(0));
        for (key, k) in [("primary_effect", "primary"), ("secondary_effect", "secondary")] {
            let id = be.and_then(|be| be.str(key)).and_then(crate::game::effect::by_name).map_or(0, crate::game::effect::bedrock_id);
            c.insert(k, Tag::Int(id));
        }
        if let Some(n) = be.and_then(|be| be.get("CustomName")) {
            c.insert("CustomName", n.clone());
        }
        return Some(c);
    }
    // What the client is told of these is what they are when nobody has touched them.
    let plain: &[(&str, Tag)] = match name {
        "bell" => &[("id", Tag::String("Bell".into())), ("Direction", Tag::Int(255)), ("Ringing", Tag::Byte(0)), ("Ticks", Tag::Int(0))],
        // (Without the two numbers the water would be a potion.)
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => &[("id", Tag::String("Cauldron".into())), ("PotionId", Tag::Short(-1)), ("PotionType", Tag::Short(-1))],
        "chiseled_bookshelf" => &[("id", Tag::String("ChiseledBookshelf".into()))],
        "lodestone" => &[("id", Tag::String("Lodestone".into()))],
        _ => &[],
    };
    if !plain.is_empty() {
        let mut c = crate::nbt::Compound::new();
        for (k, v) in plain {
            c.insert(*k, v.clone());
        }
        c.insert("x", Tag::Int(x));
        c.insert("y", Tag::Int(y));
        c.insert("z", Tag::Int(z));
        return Some(c);
    }
    let id = match name {
        n if n.contains(':') => return None, // a plugin's block
        "chest" | "trapped_chest" => "Chest",
        "ender_chest" => "EnderChest",
        "barrel" => "Barrel",
        "enchanting_table" => "EnchantTable",
        n if n.ends_with("copper_chest") => "Chest",
        n if n.ends_with("shulker_box") => "ShulkerBox",
        _ => return None,
    };
    let mut c = crate::nbt::Compound::new();
    c.insert("id", Tag::String(id.into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    c.insert("BlockEntityVersion", Tag::Int(0));
    match id {
        // The way the box faces: Bedrock's block has no state for it.
        "ShulkerBox" => {
            let facing = ["down", "up", "north", "south", "west", "east"].iter().position(|f| registry().prop(state, "facing") == Some(f));
            c.insert("facing", Tag::Byte(facing.unwrap_or(1) as i8));
            c.insert("Findable", Tag::Byte(0));
            c.insert("Items", Tag::List(10, Vec::new()));
            return Some(c);
        }
        "EnchantTable" => c.insert("rott", Tag::Float(0.0)),
        _ => {}
    }
    if let Some((px, pz)) = chest_partner(x, z, state) {
        c.insert("pairx", Tag::Int(px));
        c.insert("pairz", Tag::Int(pz));
    }
    Some(c)
}

/// A crafter's Bedrock block actor from its screen data (1 per switched-off slot, then
/// powered): the slots as a bit mask, and a long crafting time while powered (Geyser's way
/// of showing it).
pub fn bedrock_crafter(x: i32, y: i32, z: i32, data: &[i32; 10], c: &mut crate::nbt::Compound) {
    use crate::nbt::Tag;
    c.insert("id", Tag::String("Crafter".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    let mask = (0..9).filter(|&i| data[i] != 0).fold(0i16, |m, i| m | 1 << i);
    c.insert("disabled_slots", Tag::Short(mask));
    c.insert("crafting_ticks_remaining", Tag::Int(if data[9] != 0 { 10_000 } else { 0 }));
}

/// A campfire's Bedrock block actor: its food as `Item1`..`Item4` with cooking times.
pub fn bedrock_campfire(x: i32, y: i32, z: i32, be: &crate::nbt::Compound) -> crate::nbt::Compound {
    use crate::nbt::Tag;
    let mut c = crate::nbt::Compound::new();
    c.insert("id", Tag::String("Campfire".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    let items = crate::game::container::read_items(be.list("Items"), 4);
    let times = match be.get("CookingTimes") {
        Some(Tag::IntArray(v)) => v.clone(),
        _ => Vec::new(),
    };
    for (i, s) in items.iter().enumerate() {
        if let Some(item) = crate::bedrock::item_disk_nbt(s) {
            c.insert(format!("Item{}", i + 1), Tag::Compound(item));
            c.insert(format!("ItemTime{}", i + 1), Tag::Int(times.get(i).copied().unwrap_or(0)));
        }
    }
    c
}

/// Does Bedrock need water in its second block layer where this state is? On Java a block
/// can hold water itself: a waterlogged block (`waterlogged=true`), and the blocks that are
/// always under water and have no such property (kelp, seagrass, tall seagrass, bubble
/// columns). On Bedrock none of them is wet by itself: the water is a second block in the
/// same spot, and without it the game treats the spot as air (players fall through kelp).
/// Water itself is one block on both. A plugin's liquid is water to be in where it is deep.
pub fn bedrock_water_layer(state: u16) -> bool {
    let r = registry();
    crate::game::mob::fluid::of(state).is_water() && r.block_index(state) != r.block_index(ids::WATER)
}

/// What follows the head of a chunk with nothing in it, in Bedrock's dimension `dim`: a biome
/// for every sub-chunk between its floor and its top, no border blocks.
pub fn bedrock_nothing(dim: i32) -> Vec<u8> {
    let count = match dim {
        0 => 24,
        1 => 8,
        _ => 16,
    };
    let mut out = Vec::with_capacity(16);
    bedrock_storage(&mut out, &[BEDROCK_PLAINS], |_, _, _| 0);
    out.resize(out.len() + count - 1, 0xff); // the same as the one before
    out.u8(0);
    out
}

pub fn bedrock_tail(c: &Chunk, pos: super::ChunkPos) -> (u32, Vec<u8>) {
    let j2b = data::java_to_bedrock();
    let r = registry();
    let water = j2b[ids::WATER as usize] as i32;
    // Sub-chunks from the floor of the dimension it is shown as (Bedrock's Nether stops at 128).
    let range = c.dim.bedrock_range();
    let first = range.start;
    let count = c.highest_non_empty_section().map(|s| (s as i32 + 1 - first as i32).clamp(0, range.len() as i32) as u32).unwrap_or(0);
    let mut out = take_buffer();
    for si in first..first + count as usize {
        let s = &c.sections[si];
        let (pal, idx) = s.blocks.compact();
        let logged: Vec<bool> = pal.iter().map(|&j| bedrock_water_layer(j)).collect();
        let layers = if logged.iter().any(|&w| w) { 2 } else { 1 };
        out.u8(9); // sub-chunk version
        out.u8(layers);
        out.u8((si as i32 + super::chunk::min_section()) as i8 as u8); // absolute sub-chunk Y index
        let pal_b: Vec<i32> = pal.iter().map(|&j| j2b[j as usize] as i32).collect();
        let at = |x: usize, y: usize, z: usize| idx.as_ref().map_or(0, |v| v[(y << 8) | (z << 4) | x]) as usize;
        bedrock_storage(&mut out, &pal_b, |x, y, z| at(x, y, z) as u32);
        if layers == 2 {
            bedrock_storage(&mut out, &[ids::BEDROCK_STATE_AIR as i32, water], |x, y, z| logged[at(x, y, z)] as u32);
        }
    }
    // A biome storage per sub-chunk, per block; repeated storages are sent as "same as previous".
    // Above the highest sub-chunk with blocks in it Mojang's server says so of all. Here too, where the
    // borders between biomes only fray another way up there (a quarter of what these chunks weigh).
    let mut prev: Option<(Vec<u16>, Option<Vec<u16>>)> = None;
    for (i, s) in c.sections.range(range.clone()).enumerate() {
        let cur = s.biomes.compact();
        if prev.as_ref().is_some_and(|p| *p == cur || i >= count as usize && super::frays::alike(p, &cur)) {
            out.u8(0xff);
            continue;
        }
        let ids_b: Vec<i32> = cur.0.iter().map(|&b| data::biome_looks::bedrock_number(b)).map(|i| if i < 0 { BEDROCK_PLAINS } else { i as i32 }).collect();
        bedrock_storage(&mut out, &ids_b, |x, y, z| cur.1.as_ref().map_or(0, |v| v[(y << 8) | (z << 4) | x]) as u32);
        prev = Some(cur);
    }
    out.u8(0); // border blocks
    // Every block with a block actor brings it along, as on Mojang's server. (Bells, conduits,
    // the arms of pistons, end portals and more are drawn from it, not from the block.)
    let has = bedrock_has_actor();
    let has = |st: u16| has[r.block_index(st) as usize];
    for (si, sec) in c.sections.iter().enumerate().take(range.end).skip(first) {
        if !sec.blocks.may_have(&has) {
            continue;
        }
        for i in 0..4096usize {
            let st = sec.blocks.get(i);
            if has(st) {
                let (lx, ly, lz) = ((i & 15) as i32, super::min_y() + (si * 16 + (i >> 8)) as i32, ((i >> 4) & 15) as i32);
                let be = c.block_entities.get(&super::chunk::be_key(lx, ly, lz));
                if let Some(a) = bedrock_actor_here(pos.x * 16 + lx, ly, pos.z * 16 + lz, st, be) {
                    crate::nbt::write_bedrock_network(&a, &mut out);
                }
            }
        }
    }
    out.u8(0); // client_biome_update (trailing packet field)
    (count, out)
}

/// The block actor of a block somebody comes to, or None if it has none on Bedrock (`be`: its
/// Java block entity). What `bedrock_block_actor` leaves to the game when a block changes is
/// in here too.
pub fn bedrock_actor_here(x: i32, y: i32, z: i32, state: u16, be: Option<&crate::nbt::Compound>) -> Option<crate::nbt::Compound> {
    use crate::nbt::Tag;
    let r = registry();
    let name = r.block_of(state).name;
    if name == "piston" || name == "sticky_piston" {
        let (state, progress) = if r.prop(state, "extended") == Some("true") { (2, 1.0) } else { (0, 0.0) };
        return Some(bedrock_piston_arm(x, y, z, name == "sticky_piston", state, progress, &[]));
    }
    let nothing = crate::nbt::Compound::new();
    if let Some(mut a) = bedrock_block_actor(x, y, z, state, Some(be.unwrap_or(&nothing))) {
        if a.get("id").is_none() {
            // (A vault's news come without them.)
            a.insert("id", Tag::String("Vault".into()));
            a.insert("x", Tag::Int(x));
            a.insert("y", Tag::Int(y));
            a.insert("z", Tag::Int(z));
        }
        return Some(a);
    }
    let id = match name {
        n if n.contains(':') => return None, // a plugin's block
        "note_block" => "Music",
        _ => match crate::data::block_entities::of_block(name)? {
            "beehive" => "Beehive",
            "blast_furnace" => "BlastFurnace",
            "brewing_stand" => "BrewingStand",
            "calibrated_sculk_sensor" => "CalibratedSculkSensor",
            "command_block" => "CommandBlock",
            "comparator" => "Comparator",
            "creaking_heart" => "CreakingHeart",
            "daylight_detector" => "DaylightDetector",
            "dispenser" => "Dispenser",
            "dropper" => "Dropper",
            "end_portal" => "EndPortal",
            "furnace" => "Furnace",
            "hopper" => "Hopper",
            "potent_sulfur" => "PotentSulfurBlock",
            "sculk_catalyst" => "SculkCatalyst",
            "sculk_sensor" => "SculkSensor",
            "sculk_shrieker" => "SculkShrieker",
            "smoker" => "Smoker",
            _ => return None,
        },
    };
    let mut c = crate::nbt::Compound::new();
    c.insert("id", Tag::String(id.into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    if id == "Music" {
        c.insert("note", Tag::Byte(r.prop(state, "note").and_then(|n| n.parse().ok()).unwrap_or(0)));
    }
    Some(c)
}

/// Whether a block comes with a block actor on Bedrock.
pub fn has_bedrock_actor(state: u16) -> bool {
    bedrock_has_actor()[registry().block_index(state) as usize]
}

/// Which blocks have a block actor on Bedrock, by block index.
fn bedrock_has_actor() -> &'static [bool] {
    static T: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    T.get_or_init(|| registry().blocks.iter().map(|b| bedrock_actor_here(0, 0, 0, b.default, None).is_some()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::Light;
    use crate::world::chunk::flat_template;

    /// The light a chunk packet ends with (from `at`): for sky and block light the levels
    /// each section is sent with, all dark ones too.
    fn read_light(b: &[u8], at: &mut usize) -> [std::collections::BTreeMap<usize, Vec<u8>>; 2] {
        let masks: Vec<Vec<usize>> = (0..4)
            .map(|_| {
                let n = varint(b, at) as usize;
                *at += n;
                (0..n * 8).filter(|i| b[*at - n + i / 8] >> (i % 8) & 1 != 0).collect()
            })
            .collect();
        [0, 1].map(|k| {
            assert_eq!(varint(b, at) as usize, masks[k].len());
            let mut out: std::collections::BTreeMap<usize, Vec<u8>> = masks[k + 2].iter().map(|&i| (i, vec![0; 2048])).collect();
            for &i in &masks[k] {
                assert_eq!(varint(b, at), 2048);
                assert!(out.insert(i, b[*at..*at + 2048].to_vec()).is_none());
                *at += 2048;
            }
            out
        })
    }

    /// Flint's flat chunk tail must be what vanilla 26.4.1 sends (captured from a real vanilla
    /// server: x, z as two i32 then the tail): the same bytes up to the light, and the same
    /// light for the same sections (vanilla sends some that are dark as 2048 zeros).
    #[test]
    fn java_flat_chunk_matches_vanilla() {
        let vanilla = &include_bytes!("../test_data/vanilla_flat_chunk.bin")[8..];
        let ours = java_tail(&flat_template());
        let mut light = Vec::new();
        java_light(&flat_template(), &mut light);
        let mut at = [ours.len() - light.len(); 2];
        assert_eq!(&vanilla[..at[0]], &ours[..at[0]]);
        assert_eq!(read_light(vanilla, &mut at[0]), read_light(&ours, &mut at[1]));
        assert_eq!(at, [vanilla.len(), ours.len()]);
        assert_eq!(ours.len(), vanilla.len() - 2049, "the dark section below the world costs a bit");
    }

    /// The open space between blocks far apart: what the packet leaves out there, the client
    /// works out as the light it is (the lowest layer above for sky light, dark for blocks).
    #[test]
    fn light_left_out_is_the_light_a_client_works_out() {
        let half = |lit_above: usize| {
            // Darkness that starts somewhere in the section, uneven in its lowest layer.
            let mut a = vec![0u8; 2048];
            a[..128].iter_mut().enumerate().for_each(|(i, b)| *b = (i % 7) as u8);
            a[lit_above * 128..].fill(0xff);
            Light::array(a.try_into().unwrap())
        };
        let mut c = flat_template();
        let n = c.dim.light_range().len();
        c.set(3, 13 * 16 + 5, 3, ids::STONE);
        let blocks: Vec<usize> = (0..n).filter(|li| *li > 0 && c.sections.get(li - 1).is_some_and(|s| !s.is_empty())).collect();
        assert_eq!(blocks.len(), 2, "the ground, and a block far above it");
        // Every kind of light in the gap: as above, darker, uneven and even below it.
        for (li, l) in [(13, half(9)), (12, half(4)), (11, Light::one(3)), (10, Light::one(3)), (9, half(2)), (8, Light::one(0)), (7, Light::one(0)), (6, Light::one(15))] {
            c.sky[li] = l;
        }
        c.block_light[9] = Light::one(4);
        c.block_light[8] = half(5);
        let mut b = Vec::new();
        java_light(&c, &mut b);
        let mut at = 0;
        let [sky, block] = read_light(&b, &mut at);
        assert_eq!(at, b.len());
        let mut above = vec![0xff; 128];
        for li in (0..n).rev() {
            let near = blocks.iter().any(|b| b.abs_diff(li) <= 1);
            assert!(!near || sky.contains_key(&li) && block.contains_key(&li), "light section {li} has blocks close by");
            let got = sky.get(&li).cloned().unwrap_or_else(|| above.repeat(16));
            assert!(got == c.sky[li].to_bytes(), "sky light in light section {li}");
            assert!(block.get(&li).cloned().unwrap_or_else(|| vec![0; 2048]) == c.block_light[li].to_bytes(), "block light in light section {li}");
            above = got[..128].to_vec();
        }
        assert!([7, 10, n - 1].iter().all(|li| !sky.contains_key(li)), "nothing is sent for what the client knows");

        // A light update for a chunk the client has names what is asked for, and what it would only guess.
        let told = |of: relight::Sections| {
            let mut b = Vec::new();
            java_some_light(&c, of, &mut b);
            let mut at = 0;
            let told = read_light(&b, &mut at);
            assert_eq!(at, b.len());
            for (told, is) in told.iter().zip([&c.sky, &c.block_light]) {
                assert!(told.iter().all(|(&li, l)| *l == is[li].to_bytes()));
            }
            told.map(|t| t.into_keys().collect::<Vec<_>>())
        };
        assert!(told(relight::ALL).iter().all(|t| t.len() == n));
        let guessed = told(relight::NONE);
        assert_eq!(guessed[1], [8, 9]);
        assert!(!guessed[0].is_empty() && guessed[0].iter().all(|li| !blocks.iter().any(|b| b.abs_diff(*li) <= 1)));
        let mut of = relight::NONE;
        relight::add(&mut of, false, 1);
        relight::add(&mut of, true, n - 1);
        let mut more = guessed.clone();
        more[0].push(n - 1);
        more[1].insert(0, 1);
        assert_eq!(told(of), more);
    }

    /// Light in the open that comes from the chunks around is what a client loses with them.
    #[test]
    fn light_from_beside_is_told_from_the_chunks_own() {
        let mut c = flat_template();
        let some = |c: &Chunk| light_from_beside(c) != relight::NONE;
        assert!(!some(&c), "open land");
        c.block_light[1] = Light::one(7);
        c.sky[2] = Light::one(9);
        assert!(!some(&c), "the ground is close by");
        c.block_light[9] = Light::one(3);
        assert!(some(&c), "a lamp on a cliff");
        c.block_light[9] = Light::one(0);
        c.sky[9] = Light::one(14);
        assert!(some(&c), "the shade of a roof");
    }

    fn varint(b: &[u8], at: &mut usize) -> u32 {
        let (mut v, mut shift) = (0u32, 0);
        loop {
            let x = b[*at];
            *at += 1;
            v |= ((x & 0x7f) as u32) << shift;
            shift += 7;
            if x & 0x80 == 0 {
                return v;
            }
        }
    }

    /// Read one palette storage back: the block hash at every index (x<<8 | z<<4 | y).
    fn read_storage(b: &[u8], at: &mut usize) -> Vec<i32> {
        let zz = |v: u32| ((v >> 1) as i32) ^ -((v & 1) as i32);
        let bits = (b[*at] >> 1) as usize;
        *at += 1;
        if bits == 0 {
            return vec![zz(varint(b, at)); 4096];
        }
        let per = 32 / bits;
        let words: Vec<u32> = (0..4096usize.div_ceil(per)).map(|i| u32::from_le_bytes(b[*at + 4 * i..*at + 4 * i + 4].try_into().unwrap())).collect();
        *at += 4 * words.len();
        let pal: Vec<i32> = (0..zz(varint(b, at))).map(|_| zz(varint(b, at))).collect();
        (0..4096).map(|i| pal[((words[i / per] >> ((i % per) * bits)) & ((1 << bits) - 1)) as usize]).collect()
    }

    /// Whatever width the indices travel in, both games read back exactly the blocks and biomes
    /// of the chunk. Java's side is read by the rules of its client (26.4.1
    /// `Strategy.getConfigurationForBitCount`): up to 8 bits a palette follows, more are
    /// registry ids, and of blocks nothing narrower than 4 bits exists.
    #[test]
    fn clients_read_back_every_palette_size() {
        let mut rng = fastrand::Rng::with_seed(5);
        let r = registry();
        let mut c = flat_template();
        let sizes = [1, 2, 3, 4, 5, 8, 9, 16, 17, 32, 33, 64, 65, 128, 129, 200, 255, 256, 257, 700];
        for (si, &n) in sizes.iter().enumerate() {
            let states: Vec<u16> = (0..n).map(|_| rng.u16(1..ids::JAVA_STATE_COUNT as u16)).collect();
            let biomes: Vec<u16> = (0..n.min(r.biomes.len())).map(|b| b as u16).collect();
            for i in 0..4096usize {
                // (Each at least once, then more of the first ones, as in a real section.)
                let pick = |len: usize, rng: &mut fastrand::Rng| if i < len { i } else { rng.usize(..=rng.clone().usize(..len)) };
                let (x, y, z) = ((i & 15) as i32, (si * 16 + (i >> 8)) as i32, (i >> 4 & 15) as i32);
                let state = states[pick(states.len(), &mut rng)];
                c.set(x, y, z, state);
                c.sections[si].biomes.set(i, biomes[pick(biomes.len(), &mut rng)], super::super::chunk::BIOME_MIN_BITS);
            }
        }

        let tail = java_tail(&c);
        let mut at = 0;
        for _ in 0..varint(&tail, &mut at) {
            varint(&tail, &mut at);
            at += 8 * varint(&tail, &mut at) as usize;
        }
        let end = varint(&tail, &mut at) as usize + at;
        let read = |at: &mut usize, narrowest: usize| -> Vec<u16> {
            let bits = tail[*at] as usize;
            *at += 1;
            if bits == 0 {
                return vec![varint(&tail, at) as u16; 4096];
            }
            assert!(bits >= narrowest);
            let pal: Option<Vec<u16>> = (bits <= 8).then(|| (0..varint(&tail, at)).map(|_| varint(&tail, at) as u16).collect());
            let per = 64 / bits;
            let longs = 4096usize.div_ceil(per);
            let out = (0..4096).map(|i| {
                let long = u64::from_be_bytes(tail[*at + i / per * 8..][..8].try_into().unwrap());
                let v = (long >> (i % per * bits) & ((1 << bits) - 1)) as usize;
                pal.as_ref().map_or(v as u16, |p| p[v])
            });
            let out = out.collect();
            *at += 8 * longs;
            out
        };
        for (si, s) in c.sections.range(c.dim.section_range()).enumerate() {
            at += 4;
            let (blocks, biomes) = (read(&mut at, 4), read(&mut at, 1));
            for i in 0..4096 {
                // (Test builds have plugin blocks, which take some vanilla states for their looks.)
                let state = s.blocks.get(i);
                let shown = data::java_blocks::shown_table().map_or(state, |t| t[state as usize]);
                assert_eq!(blocks[i], shown, "Java's block {i} of section {si}, {state}");
            }
            assert!((0..4096).all(|i| biomes[i] == s.biomes.get(i)), "Java's biomes of section {si}");
        }
        assert_eq!(at, end);

        let (count, tail) = bedrock_tail(&c, crate::world::ChunkPos { x: 0, z: 0 });
        assert_eq!(count as usize, sizes.len());
        let j2b = data::java_to_bedrock();
        let mut at = 0;
        let bedrock = |i: usize| (i & 15) << 8 | (i >> 4 & 15) << 4 | i >> 8;
        for si in 0..count as usize {
            let layers = tail[at + 1];
            at += 3;
            let blocks = read_storage(&tail, &mut at);
            let water = (layers == 2).then(|| read_storage(&tail, &mut at));
            for i in 0..4096 {
                let state = c.sections[si].blocks.get(i);
                assert_eq!(blocks[bedrock(i)], j2b[state as usize] as i32, "Bedrock's block {i} of sub-chunk {si}");
                assert_eq!(water.as_ref().is_some_and(|w| w[bedrock(i)] == j2b[ids::WATER as usize] as i32), bedrock_water_layer(state));
            }
        }
        for si in 0..count as usize {
            assert_ne!(tail[at], 0xff, "sub-chunk {si} has biomes of its own");
            let biomes = read_storage(&tail, &mut at);
            for i in 0..4096 {
                let b = r.biomes[c.sections[si].biomes.get(i) as usize].1;
                assert_eq!(biomes[bedrock(i)], if b < 0 { BEDROCK_PLAINS } else { b as i32 }, "Bedrock's biome {i} of sub-chunk {si}");
            }
        }
    }

    /// Above the blocks Bedrock is told that the biomes are the same as below, as by Mojang's server
    /// (tools/bedrock_diff, the `borders` script), but for what is really another there.
    #[test]
    fn bedrock_hears_of_no_borders_above_the_land() {
        let mut c = flat_template();
        c.set(3, 40, 3, 1);
        let mut rng = fastrand::Rng::with_seed(9);
        for s in 0..24 {
            for i in 0..4096usize {
                let (y, side) = (s * 16 + (i >> 8), if (i & 15) + rng.usize(..3) < 8 { 1 } else { 2 });
                // (In section 20 there is a layer of something else, four blocks thick.)
                let biome = if (320..324).contains(&y) { 3 } else { side };
                c.sections[s].biomes.set(i, biome, super::super::chunk::BIOME_MIN_BITS);
            }
        }
        let (count, tail) = bedrock_tail(&c, crate::world::ChunkPos { x: 0, z: 0 });
        assert_eq!(count, 3);
        let mut at = 0;
        for _ in 0..count {
            let layers = tail[at + 1];
            at += 3;
            (0..layers).for_each(|_| drop(read_storage(&tail, &mut at)));
        }
        let own: Vec<usize> = (0..24).filter(|_| {
            let same = tail[at] == 0xff;
            if same { at += 1 } else { read_storage(&tail, &mut at); }
            !same
        }).collect();
        assert_eq!(own, [0, 1, 2, 20, 21]);
        assert_eq!(tail[at], 0, "no border blocks");
    }

    /// On Bedrock a wet block is two blocks in one spot: the block, and water in the second
    /// layer. That goes for the blocks Java keeps under water without a `waterlogged`
    /// property too (kelp, seagrass, bubble columns), which once reached Bedrock players as
    /// pockets of air they fell through. Mojang's server sends every one of these with water
    /// in the second layer (tools/bedrock_diff, the `water` script).
    #[test]
    fn bedrock_wet_blocks_carry_water_in_the_second_layer() {
        let r = registry();
        let st = |name: &str, props: &[(&str, &str)]| r.state(name, |k| props.iter().find(|(a, _)| *a == k).map(|(_, v)| *v)).unwrap_or_else(|| panic!("no state {name}"));
        let wet = [
            st("kelp", &[]),
            st("kelp", &[("age", "25")]),
            st("kelp_plant", &[]),
            st("seagrass", &[]),
            st("tall_seagrass", &[("half", "lower")]),
            st("tall_seagrass", &[("half", "upper")]),
            st("bubble_column", &[("drag", "true")]),
            st("bubble_column", &[("drag", "false")]),
            st("oak_slab", &[("waterlogged", "true")]),
            st("sea_pickle", &[("waterlogged", "true")]),
            st("brain_coral", &[("waterlogged", "true")]),
            st("oak_fence", &[("waterlogged", "true")]),
        ];
        let dry = [
            ids::AIR,
            ids::STONE,
            ids::WATER,
            st("water", &[("level", "3")]),
            st("water", &[("level", "8")]),
            st("lava", &[]),
            st("oak_slab", &[("waterlogged", "false")]),
            st("sea_pickle", &[("waterlogged", "false")]),
        ];
        for &s in &wet {
            assert!(bedrock_water_layer(s), "{} holds water", r.block_of(s).name);
        }
        for &s in &dry {
            assert!(!bedrock_water_layer(s), "{} needs no second layer", r.block_of(s).name);
        }
        // Every state with water in it is either water or gets the layer: nothing is left out. (A
        // plugin's liquid has it where it is deep, so that one swims in it.)
        for s in 0..r.state_count() as u16 {
            let has_water = data::behavior::fluid(s).0 == data::behavior::WATER || crate::game::fluid::felt(s).kind == data::behavior::WATER;
            assert_eq!(bedrock_water_layer(s), has_water && r.block_of(s).name != "water", "{}", r.block_of(s).name);
        }

        // In a chunk: a row of them on the flat ground, one block apart.
        let mut c = flat_template();
        let all: Vec<u16> = wet.iter().chain(&dry).copied().collect();
        for (i, &s) in all.iter().enumerate() {
            c.set(i as i32 % 16, 4 + (i as i32 / 16) * 2, 5, s);
        }
        let (count, tail) = bedrock_tail(&c, crate::world::ChunkPos { x: 0, z: 0 });
        assert_eq!(count, 1);
        let mut at = 0;
        assert_eq!((tail[0], tail[1], tail[2] as i8), (9, 2, -4), "version 9, two layers, the lowest sub-chunk");
        at += 3;
        let (blocks, liquids) = (read_storage(&tail, &mut at), read_storage(&tail, &mut at));
        let j2b = data::java_to_bedrock();
        let (air, water) = (ids::BEDROCK_STATE_AIR as i32, j2b[ids::WATER as usize] as i32);
        for (i, &s) in all.iter().enumerate() {
            let k = ((i % 16) << 8) | (5 << 4) | (4 + (i / 16) * 2);
            assert_eq!(blocks[k], j2b[s as usize] as i32, "{} is in the first layer", r.block_of(s).name);
            assert_eq!(liquids[k], if i < wet.len() { water } else { air }, "second layer at {}", r.block_of(s).name);
        }
        assert_eq!(liquids.iter().filter(|&&l| l == water).count(), wet.len(), "and nowhere else");

        // A chunk without any wet block still has one layer.
        let (_, tail) = bedrock_tail(&flat_template(), crate::world::ChunkPos { x: 0, z: 0 });
        assert_eq!(tail[1], 1);
    }

    /// A shelf always says where its items sit.
    #[test]
    fn a_shelf_tells_where_its_items_sit() {
        let tag = java_update_tag("shelf", &crate::nbt::Compound::new());
        assert_eq!(tag.get("align_items_to_bottom"), Some(&crate::nbt::Tag::Byte(0)));
    }
}
