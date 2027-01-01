//! Structure blocks and the jigsaw block's editor: vanilla `StructureBlock`,
//! `StructureBlockEntity`, `JigsawBlockEntity` and their packets
//! (`handleSetStructureBlock`, `handleSetJigsawBlock`, `handleJigsawGenerate`).
//!
//! Both blocks keep everything in their block entity under vanilla's names, and clients
//! get all of it (chunk data and updates): the Java editors are drawn from the client's
//! own copy, so opening one sends nothing. Nothing is cached here.
//!
//! Far-reaching steps, each in one function: `template_from_world` reads a box of up to 48
//! blocks a side around the block (saving), `sb_detect_size` reads the block entities of
//! the chunks within 80 blocks, and loading or generating writes through the generation
//! region like `/place` (`place_template_at`, `jigsaw_generate_at` in place.rs).

use super::super::update::{P, fl};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::kind;
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::feature::level::P as GP;
use crate::world::worldgen::structure::piece::{Mirror, Rotation};
use crate::world::worldgen::structure::template::{self, BlockInfo, EntityInfo, Template};
use std::sync::OnceLock;

/// `StructureMode`, in the order the editor packet numbers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game::sim) enum Mode {
    Save,
    Load,
    Corner,
    Data,
}

impl Mode {
    const ALL: [Mode; 4] = [Mode::Save, Mode::Load, Mode::Corner, Mode::Data];

    /// `StructureMode.LEGACY_CODEC`: the name in the block entity.
    fn legacy(self) -> &'static str {
        match self {
            Mode::Save => "SAVE",
            Mode::Load => "LOAD",
            Mode::Corner => "CORNER",
            Mode::Data => "DATA",
        }
    }

    /// The block state's `mode`.
    fn prop(self) -> &'static str {
        match self {
            Mode::Save => "save",
            Mode::Load => "load",
            Mode::Corner => "corner",
            Mode::Data => "data",
        }
    }
}

const ROTATIONS: [(Rotation, &str); 4] = [(Rotation::None, "NONE"), (Rotation::Cw90, "CLOCKWISE_90"), (Rotation::Cw180, "CLOCKWISE_180"), (Rotation::Ccw90, "COUNTERCLOCKWISE_90")];
const MIRRORS: [(Mirror, &str); 3] = [(Mirror::None, "NONE"), (Mirror::LeftRight, "LEFT_RIGHT"), (Mirror::FrontBack, "FRONT_BACK")];

/// `Identifier.tryParse` with the default namespace filled in: the full id, or None for
/// text that is no identifier.
pub(in crate::game::sim) fn identifier(s: &str) -> Option<String> {
    let (ns, path) = match s.split_once(':') {
        Some(("", path)) => ("minecraft", path),
        Some((ns, path)) => (ns, path),
        None => ("minecraft", s),
    };
    let ns_ok = ns.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'));
    let path_ok = path.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/'));
    (ns_ok && path_ok).then(|| format!("{ns}:{path}"))
}

/// `StructureBlockEntity.setStructureName`: the full identifier, or empty for no name and
/// for text that is no identifier.
fn structure_name(s: &str) -> String {
    Some(s).filter(|s| !s.is_empty()).and_then(identifier).unwrap_or_default()
}

/// `getIntOr`: any number (floats floored), else the default.
fn int_or(c: &Compound, k: &str, default: i64) -> i64 {
    c.int(k).unwrap_or(default)
}

fn bool_or(c: &Compound, k: &str, default: bool) -> bool {
    c.int(k).map_or(default, |v| v as i8 != 0)
}

/// `StructureBlockEntity`'s fields.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) struct Sb {
    /// A full identifier ("minecraft:house"), or empty for none.
    pub name: String,
    pub author: String,
    pub metadata: String,
    pub pos: P,
    pub size: P,
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub mode: Mode,
    pub ignore_entities: bool,
    pub strict: bool,
    pub powered: bool,
    pub show_air: bool,
    pub show_bb: bool,
    pub integrity: f32,
    pub seed: i64,
}

impl Sb {
    /// `loadAdditional`: every field is read, a missing one takes its default (the mode
    /// DATA), offsets and sizes are clamped to 48.
    pub(in crate::game::sim) fn read(c: &Compound) -> Sb {
        let clamp = |k: &str, default: i64, lo: i64, hi: i64| int_or(c, k, default).clamp(lo, hi) as i32;
        Sb {
            name: structure_name(c.str("name").unwrap_or("")),
            author: c.str("author").unwrap_or("").to_string(),
            metadata: c.str("metadata").unwrap_or("").to_string(),
            pos: [clamp("posX", 0, -48, 48), clamp("posY", 1, -48, 48), clamp("posZ", 0, -48, 48)],
            size: [clamp("sizeX", 0, 0, 48), clamp("sizeY", 0, 0, 48), clamp("sizeZ", 0, 0, 48)],
            rotation: ROTATIONS.iter().find(|r| Some(r.1) == c.str("rotation")).map_or(Rotation::None, |r| r.0),
            mirror: MIRRORS.iter().find(|m| Some(m.1) == c.str("mirror")).map_or(Mirror::None, |m| m.0),
            mode: Mode::ALL.into_iter().find(|m| Some(m.legacy()) == c.str("mode")).unwrap_or(Mode::Data),
            ignore_entities: bool_or(c, "ignoreEntities", true),
            strict: bool_or(c, "strict", false),
            powered: bool_or(c, "powered", false),
            show_air: bool_or(c, "showair", false),
            show_bb: bool_or(c, "showboundingbox", true),
            integrity: c.float("integrity").map_or(1.0, |v| v as f32),
            seed: c.long("seed").unwrap_or(0),
        }
    }

    /// `saveAdditional`, the fields in vanilla's order (`/data get` shows keys that share a
    /// hash bucket in the order they were written).
    pub(in crate::game::sim) fn write(&self, c: &mut Compound) {
        for k in ["name", "author", "metadata", "posX", "posY", "posZ", "sizeX", "sizeY", "sizeZ", "rotation", "mirror", "mode", "ignoreEntities", "strict", "powered", "showair", "showboundingbox", "integrity", "seed"] {
            c.remove(k);
        }
        c.insert("name", Tag::String(self.name.clone()));
        c.insert("author", Tag::String(self.author.clone()));
        c.insert("metadata", Tag::String(self.metadata.clone()));
        for (k, v) in [("posX", self.pos[0]), ("posY", self.pos[1]), ("posZ", self.pos[2]), ("sizeX", self.size[0]), ("sizeY", self.size[1]), ("sizeZ", self.size[2])] {
            c.insert(k, Tag::Int(v));
        }
        c.insert("rotation", Tag::String(ROTATIONS.iter().find(|r| r.0 == self.rotation).map_or("NONE", |r| r.1).into()));
        c.insert("mirror", Tag::String(MIRRORS.iter().find(|m| m.0 == self.mirror).map_or("NONE", |m| m.1).into()));
        c.insert("mode", Tag::String(self.mode.legacy().into()));
        for (k, v) in [("ignoreEntities", self.ignore_entities), ("strict", self.strict), ("powered", self.powered), ("showair", self.show_air), ("showboundingbox", self.show_bb)] {
            c.insert(k, Tag::Byte(v as i8));
        }
        c.insert("integrity", Tag::Float(self.integrity));
        c.insert("seed", Tag::Long(self.seed));
    }

    /// `loadStructureInfo`: the block takes the template's author and size.
    fn load_info(&mut self, t: &Template) {
        self.author = t.author.clone();
        self.size = [t.size.x, t.size.y, t.size.z];
    }
}

/// The editor's Done, Save, Load and Detect buttons (`ServerboundSetStructureBlockPacket`).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct SbRequest {
    /// `UpdateType`: 0 update data, 1 save area, 2 load area, 3 scan area. 4 is Bedrock's
    /// Load button, which places the structure whatever size the block had.
    pub update: u8,
    /// `StructureMode`: 0 save, 1 load, 2 corner, 3 data.
    pub mode: u8,
    pub name: String,
    pub offset: [i32; 3],
    pub size: [i32; 3],
    /// 0 none, 1 left-right, 2 front-back.
    pub mirror: u8,
    /// Quarter turns clockwise.
    pub rotation: u8,
    pub data: String,
    pub ignore_entities: bool,
    pub strict: bool,
    pub show_air: bool,
    pub show_bb: bool,
    pub integrity: f32,
    pub seed: i64,
}

/// The jigsaw editor's Done button (`ServerboundSetJigsawBlockPacket`).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct JigsawRequest {
    pub name: String,
    pub target: String,
    pub pool: String,
    pub final_state: String,
    /// "rollable" or "aligned".
    pub joint: String,
    pub selection_priority: i32,
    pub placement_priority: i32,
}

/// The block indices of the structure block, the jigsaw and the structure void.
fn indices() -> &'static [u16; 3] {
    static I: OnceLock<[u16; 3]> = OnceLock::new();
    I.get_or_init(|| {
        let r = registry();
        ["structure_block", "jigsaw", "structure_void"].map(|n| r.blocks.iter().position(|b| b.name == n).unwrap_or(0) as u16)
    })
}

/// The block that stands for places where nothing is to change.
pub(super) fn void() -> u16 {
    indices()[2]
}

pub(in crate::game::sim) fn is_structure_block(state: u16) -> bool {
    kind::block(state) == indices()[0]
}

fn is_jigsaw(state: u16) -> bool {
    kind::block(state) == indices()[1]
}

fn mode_of_state(state: u16) -> Mode {
    let shown = registry().prop(state, "mode");
    Mode::ALL.into_iter().find(|m| Some(m.prop()) == shown).unwrap_or(Mode::Load)
}

/// A structure block's data as `StructureBlockEntity` holds it: stored data without a mode
/// (a block set without data) has the block's own.
fn sb_of(c: &Compound, state: u16) -> Sb {
    let mut sb = Sb::read(c);
    if c.get("mode").is_none() {
        sb.mode = mode_of_state(state);
    }
    sb
}

/// `JigsawBlockEntity`'s fields with their defaults; `loaded` is false for a block that was
/// never loaded from data (its joint is still the constructor's).
fn jigsaw_fields(c: &Compound, state: u16, loaded: bool) -> [(&'static str, Tag); 7] {
    let id = |k: &str| Tag::String(c.str(k).and_then(identifier).unwrap_or_else(|| "minecraft:empty".into()));
    // `StructureTemplate.getDefaultJointType`: a jigsaw facing sideways is aligned.
    let sideways = registry().prop(state, "orientation").is_some_and(|o| !o.starts_with("up_") && !o.starts_with("down_"));
    let default_joint = if loaded && sideways { "aligned" } else { "rollable" };
    let joint = c.str("joint").filter(|j| matches!(*j, "rollable" | "aligned")).unwrap_or(default_joint);
    [
        ("name", id("name")),
        ("target", id("target")),
        ("pool", id("pool")),
        ("final_state", Tag::String(c.str("final_state").unwrap_or("minecraft:air").into())),
        ("joint", Tag::String(joint.into())),
        ("placement_priority", Tag::Int(int_or(c, "placement_priority", 0) as i32)),
        ("selection_priority", Tag::Int(int_or(c, "selection_priority", 0) as i32)),
    ]
}

/// Writes a jigsaw's fields in vanilla's order.
fn jigsaw_write(c: &mut Compound, state: u16, loaded: bool) {
    for (k, v) in jigsaw_fields(c, state, loaded) {
        c.remove(k);
        c.insert(k, v);
    }
}

/// What `/data get block` shows for these blocks: every field vanilla always saves.
pub(super) fn data_defaults(c: &mut Compound, state: u16) {
    if is_structure_block(state) {
        sb_of(c, state).write(c);
    } else if is_jigsaw(state) {
        jigsaw_write(c, state, false);
    }
}

/// Bedrock's `StructureBlock` or `JigsawBlock` block actor from the Java data, for the
/// editors a Bedrock client fills from it. Bedrock counts integrity in percent and mirrors
/// by axis (1 the x axis, Java's front-back; 2 the z axis, left-right).
pub fn bedrock_actor(x: i32, y: i32, z: i32, state: u16, be: Option<&Compound>) -> Option<Compound> {
    let empty = Compound::new();
    let be = be.unwrap_or(&empty);
    let mut a = Compound::new();
    let structure = is_structure_block(state);
    if !structure && !is_jigsaw(state) {
        return None;
    }
    a.insert("id", Tag::String(if structure { "StructureBlock" } else { "JigsawBlock" }.into()));
    a.insert("x", Tag::Int(x));
    a.insert("y", Tag::Int(y));
    a.insert("z", Tag::Int(z));
    if !structure {
        a.insert("isMovable", Tag::Byte(1));
        for (k, v) in jigsaw_fields(be, state, true) {
            match k {
                "pool" => a.insert("target_pool", v),
                "placement_priority" | "selection_priority" => {}
                _ => a.insert(k, v),
            }
        }
        return Some(a);
    }
    let sb = sb_of(be, state);
    a.insert("structureName", Tag::String(sb.name.clone()));
    a.insert("dataField", Tag::String(sb.metadata.clone()));
    a.insert("data", Tag::Int(bedrock_mode(sb.mode)));
    for (k, v) in [("xStructureOffset", sb.pos[0]), ("yStructureOffset", sb.pos[1]), ("zStructureOffset", sb.pos[2]), ("xStructureSize", sb.size[0]), ("yStructureSize", sb.size[1]), ("zStructureSize", sb.size[2])] {
        a.insert(k, Tag::Int(v));
    }
    a.insert("ignoreEntities", Tag::Byte(sb.ignore_entities as i8));
    a.insert("includePlayers", Tag::Byte(0));
    a.insert("removeBlocks", Tag::Byte(0));
    a.insert("showBoundingBox", Tag::Byte(sb.show_bb as i8));
    a.insert("rotation", Tag::Byte(sb.rotation as i8));
    a.insert("mirror", Tag::Byte(match sb.mirror {
        Mirror::None => 0,
        Mirror::FrontBack => 1,
        Mirror::LeftRight => 2,
    }));
    a.insert("integrity", Tag::Float(sb.integrity.clamp(0.0, 1.0) * 100.0));
    a.insert("seed", Tag::Long(sb.seed));
    a.insert("isPowered", Tag::Byte(sb.powered as i8));
    a.insert("redstoneSaveMode", Tag::Int(0));
    a.insert("animationMode", Tag::Byte(0));
    a.insert("animationSeconds", Tag::Float(0.0));
    a.insert("BlockEntityVersion", Tag::Int(0));
    a.insert("keepStructureVoid", Tag::Byte(1)); // Java leaves the voids out of what it saves
    a.insert("lastTouchedPlayerId", Tag::Long(-1));
    Some(a)
}

/// Bedrock's structure block types: 0 data, 1 save, 2 load, 3 corner.
fn bedrock_mode(m: Mode) -> i32 {
    match m {
        Mode::Data => 0,
        Mode::Save => 1,
        Mode::Load => 2,
        Mode::Corner => 3,
    }
}

impl Sim {
    fn sb_at(&self, p: P) -> Option<(Compound, Sb)> {
        let state = self.bs(p);
        if !is_structure_block(state) {
            return None;
        }
        let c = self.world.block_entity(p[0], p[1], p[2])?;
        let sb = sb_of(&c, state);
        Some((c, sb))
    }

    /// `setChanged`: the block entity is stored (if the block is still there: a loaded
    /// structure may have replaced it).
    fn sb_store(&mut self, p: P, c: &mut Compound, sb: &Sb) -> bool {
        if !is_structure_block(self.bs(p)) {
            return false;
        }
        sb.write(c);
        self.world.set_block_entity(p[0], p[1], p[2], "structure_block", c.clone());
        true
    }

    /// `setChanged` and `sendBlockUpdated`: stored, and every client gets the new data.
    fn sb_put(&mut self, p: P, mut c: Compound, sb: &Sb) {
        if self.sb_store(p, &mut c, sb) {
            // (Clients hear of it at the end of the tick: its signal may have put something else here by then.)
            self.mark_data(p);
        }
    }

    /// `setMode` / `updateBlockState`: the block shows the mode (flag 2: clients only).
    fn sb_show_mode(&mut self, p: P, mode: Mode) {
        let state = self.bs(p);
        let shown = kind::set_str(state, "mode", mode.prop());
        if is_structure_block(state) && shown != state {
            self.set_block_flags(p, shown, fl::CLIENTS);
        }
    }

    /// Data was loaded into a structure block or jigsaw standing in the world (`/setblock`
    /// and `/data` with NBT, `/clone`, templates, items with block data). Vanilla's
    /// `loadAdditional` reads every field, so what the data lacks is back at its default,
    /// and a structure block's state follows its mode.
    pub(in crate::game::sim) fn game_master_block_loaded(&mut self, p: P) {
        let state = self.bs(p);
        if is_structure_block(state) {
            let Some(c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
            let sb = Sb::read(&c);
            self.sb_show_mode(p, sb.mode);
            self.sb_put(p, c, &sb);
        } else if is_jigsaw(state) {
            let Some(mut c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
            jigsaw_write(&mut c, state, true);
            self.jigsaw_put(p, c);
        }
    }

    /// `StructureBlock.setPlacedBy`: the block remembers who placed it.
    pub(in crate::game::sim) fn structure_block_placed(&mut self, id: i32, p: P) {
        let Some((c, mut sb)) = self.sb_at(p) else { return };
        let Some(name) = self.players.get(&id).map(|pl| pl.snap.name.to_string()) else { return };
        sb.author = name;
        self.sb_put(p, c, &sb);
    }

    /// `useWithoutItem` of both blocks: a game master's click is taken (the Java client
    /// opens the editor from its own copy of the data; Bedrock is told to open its screen).
    /// False: the click passes on.
    pub(in crate::game::sim) fn game_master_block_use(&self, id: i32, p: P, state: u16) -> bool {
        let structure = is_structure_block(state);
        // (Java clients open the screens of these two by themselves.)
        if matches!(registry().block_of(state).name, "test_block" | "test_instance_block") {
            return self.game_master(id);
        }
        if !(structure || is_jigsaw(state)) || !self.game_master(id) || self.world.block_entity(p[0], p[1], p[2]).is_none() {
            return false;
        }
        if let Some(pl) = self.players.get(&id) {
            pl.send(Event::Cmd(Arc::new(CmdEvent::StructureEditor { pos: p, jigsaw: !structure })));
        }
        true
    }

    /// `StructureBlock.neighborChanged`: a rising signal triggers the block.
    pub(in crate::game::sim) fn structure_block_neighbor_changed(&mut self, state: u16, p: P) {
        if !is_structure_block(state) {
            return;
        }
        let Some((mut c, mut sb)) = self.sb_at(p) else { return };
        let signal = self.has_neighbor_signal(p);
        if signal == sb.powered {
            return;
        }
        sb.powered = signal;
        self.sb_store(p, &mut c, &sb);
        if signal {
            self.sb_trigger(p, c, sb);
        }
    }

    /// `StructureBlock.trigger`: save to memory, load, or forget the template.
    fn sb_trigger(&mut self, p: P, mut c: Compound, mut sb: Sb) {
        match sb.mode {
            Mode::Save => {
                self.sb_save(p, &sb, false);
            }
            Mode::Load => {
                if let Some(tpl) = Some(&sb.name).filter(|n| !n.is_empty()).and_then(|n| template::find(n)) {
                    self.sb_place(p, &mut c, &mut sb, &tpl);
                }
            }
            Mode::Corner => {
                if !sb.name.is_empty() {
                    template::forget(&sb.name);
                }
            }
            Mode::Data => {}
        }
    }

    /// `saveStructure`: the box becomes the template of the block's name, in memory and,
    /// if asked, in the world's `generated` folder.
    fn sb_save(&mut self, p: P, sb: &Sb, to_disk: bool) -> bool {
        if sb.name.is_empty() {
            return false;
        }
        let origin = [p[0] + sb.pos[0], p[1] + sb.pos[1], p[2] + sb.pos[2]];
        let t = self.template_from_world(origin, sb.size, !sb.ignore_entities, &sb.author, indices()[2]);
        template::store(&sb.name, t);
        !to_disk || template::save(&sb.name)
    }

    /// Bedrock's Export button: the box as the screen has it (it may be larger than Java's
    /// 48 blocks a side), read from the world and kept nowhere.
    pub(in crate::game::sim) fn export_structure(&mut self, id: i32, p: P, name: String, offset: P, size: P, entities: bool) {
        const LARGEST: P = [64, 384, 64];
        let fits = (0..3).all(|a| (1..=LARGEST[a]).contains(&size[a]) && offset[a].abs() <= LARGEST[a]);
        let made = (fits && self.game_master(id) && is_structure_block(self.bs(p))).then(|| {
            let origin = [p[0] + offset[0], p[1] + offset[1], p[2] + offset[2]];
            let author = self.players.get(&id).map(|pl| pl.snap.name.to_string()).unwrap_or_default();
            (Arc::new(self.template_from_world(origin, size, entities, &author, indices()[2])), origin)
        });
        if let Some(pl) = self.players.get(&id) {
            pl.send(Event::Cmd(Arc::new(CmdEvent::StructureExport { name, made })));
        }
    }

    /// `placeStructure`: the block takes the template's author and size, then the template
    /// goes into the world like `/place template`. False when the structure wrote over the
    /// block itself: what stands there now has the structure's data, not this block's.
    fn sb_place(&mut self, p: P, c: &mut Compound, sb: &mut Sb, tpl: &Template) -> bool {
        sb.load_info(tpl);
        self.sb_store(p, c, sb);
        let before = self.world.block_entity(p[0], p[1], p[2]);
        let origin = [p[0] + sb.pos[0], p[1] + sb.pos[1], p[2] + sb.pos[2]];
        self.place_template_at(tpl, origin, sb.mirror, sb.rotation, sb.integrity.clamp(0.0, 1.0), sb.seed, sb.strict, sb.ignore_entities);
        is_structure_block(self.bs(p)) && self.world.block_entity(p[0], p[1], p[2]) == before
    }

    /// `detectSize`: the box between the corner blocks of the same name within 80 blocks
    /// (with one corner, between it and this block), shrunk by one on every side.
    fn sb_detect_size(&mut self, p: P, sb: &mut Sb) -> bool {
        if sb.mode != Mode::Save {
            return false;
        }
        let mut count = 0;
        let (mut lo, mut hi) = ([i32::MAX; 3], [i32::MIN; 3]);
        let mut grow = |q: P| {
            for a in 0..3 {
                lo[a] = lo[a].min(q[a]);
                hi[a] = hi[a].max(q[a]);
            }
        };
        for cz in (p[2] - 80) >> 4..=(p[2] + 80) >> 4 {
            for cx in (p[0] - 80) >> 4..=(p[0] + 80) >> 4 {
                let pos = crate::world::ChunkPos { x: cx, z: cz };
                if !self.world.is_loaded(pos) {
                    continue;
                }
                let found: Vec<(P, Compound)> = self.world.read_chunk(pos, |c| {
                    c.block_entities
                        .values()
                        .filter(|be| be.str("id") == Some("minecraft:structure_block"))
                        .filter_map(|be| Some(([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32], be.clone())))
                        .collect()
                });
                for (q, be) in found {
                    let state = self.bs(q);
                    if (q[0] - p[0]).abs() > 80 || (q[2] - p[2]).abs() > 80 || !is_structure_block(state) {
                        continue;
                    }
                    let other = sb_of(&be, state);
                    if other.mode == Mode::Corner && other.name == sb.name {
                        count += 1;
                        grow(q);
                    }
                }
            }
        }
        match count {
            0 => return false,
            1 => grow(p),
            _ => {}
        }
        let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        if d.iter().any(|&v| v <= 1) {
            return false;
        }
        sb.pos = [lo[0] - p[0] + 1, lo[1] - p[1] + 1, lo[2] - p[2] + 1];
        sb.size = [d[0] - 1, d[1] - 1, d[2] - 1];
        true
    }

    /// `StructureTemplate.createFromWorld`: the blocks of a box (one kind left out: structure
    /// blocks leave out structure voids, test instances air) with their block entities and,
    /// if asked, the entities in it that are not players. A size below one block gives an
    /// empty template.
    pub(in crate::game::sim) fn template_from_world(&mut self, pos: P, size: P, include_entities: bool, author: &str, void: u16) -> Template {
        if size.iter().any(|&s| s < 1) {
            return Template { author: author.to_string(), ..Default::default() };
        }
        let mut blocks = Vec::with_capacity((size[0] * size[1] * size[2]) as usize);
        for y in 0..size[1] {
            for x in 0..size[0] {
                for z in 0..size[2] {
                    let p = [pos[0] + x, pos[1] + y, pos[2] + z];
                    let state = self.bs(p);
                    if kind::block(state) == void {
                        continue;
                    }
                    // `saveWithId`: the data with its id, without the position.
                    let nbt = if registry().info(state).has(crate::data::blocks::flag::BLOCK_ENTITY) {
                        self.block_entity_data(p).map(|mut c| {
                            for k in ["x", "y", "z"] {
                                c.remove(k);
                            }
                            Arc::new(c)
                        })
                    } else {
                        None
                    };
                    blocks.push(BlockInfo { pos: GP::new(x, y, z), state, nbt });
                }
            }
        }
        let entities = if include_entities { self.things_in(pos, size, true) } else { Vec::new() };
        Template::from_world(GP::new(size[0], size[1], size[2]), blocks, entities, author.to_string())
    }

    /// What lives in a box, as a template keeps it. `saved`: vanilla's own, which have only an empty entry for
    /// who rides another or is of a type that is never saved (`Entity.save`).
    pub(in crate::game::sim) fn things_in(&self, pos: P, size: P, saved: bool) -> Vec<EntityInfo> {
        let mut entities = Vec::new();
        let lo = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
        // `getEntitiesOfClass` over the box of full blocks: whatever touches it.
        let area = Aabb { min: lo, max: std::array::from_fn(|i| lo[i] + size[i] as f64) };
        for e in self.ents_near(&area, false).into_iter().filter_map(|id| self.ent(id)).filter(|e| e.alive) {
            let nbt = if saved && (self.vehicle_of(e.id).is_some() || self.mob(e.id).is_some_and(|m| !m.t.has(mob::MobType::SAVE))) {
                Compound::new()
            } else {
                let Some(nbt) = self.ent_nbt(e.id) else { continue };
                nbt
            };
            let rel = [e.pos[0] - lo[0], e.pos[1] - lo[1], e.pos[2] - lo[2]];
            // A painting counts for the block it hangs in, not for its middle.
            let hung = self.mob(e.id).filter(|m| m.ty == mob::types_gen::id::PAINTING).and_then(mob::decor::hang).map(|h| h.pos);
            let at = hung.map_or(rel.map(|v| v.floor() as i32), |h| std::array::from_fn(|i| h[i] - pos[i]));
            let block_pos = GP::new(at[0], at[1], at[2]);
            entities.push(EntityInfo { pos: rel, block_pos, nbt });
        }
        entities
    }

    /// `handleSetStructureBlock`: the editor's buttons. Only game masters may.
    pub(in crate::game::sim) fn set_structure_block(&mut self, id: i32, p: P, r: SbRequest) {
        if !self.game_master(id) || !self.world.is_loaded(crate::world::ChunkPos::of_block(p[0], p[2])) {
            return;
        }
        let Some((mut c, mut sb)) = self.sb_at(p) else { return };
        // False once a loaded structure has written over the block.
        let mut live = true;
        let tell = |s: &Sim, t: Text| {
            if let Some(pl) = s.players.get(&id) {
                pl.send(Event::Message { text: Arc::new(t), overlay: false });
            }
        };
        sb.mode = Mode::ALL[(r.mode as usize).min(3)];
        self.sb_show_mode(p, sb.mode);
        sb.name = structure_name(&r.name);
        sb.pos = r.offset.map(|v| v.clamp(-48, 48));
        sb.size = r.size.map(|v| v.clamp(0, 48));
        sb.mirror = MIRRORS[(r.mirror as usize).min(2)].0;
        sb.rotation = ROTATIONS[(r.rotation as usize) & 3].0;
        sb.metadata = r.data;
        sb.ignore_entities = r.ignore_entities;
        sb.strict = r.strict;
        sb.show_air = r.show_air;
        sb.show_bb = r.show_bb;
        sb.integrity = if r.integrity.is_nan() { 0.0 } else { r.integrity.clamp(0.0, 1.0) };
        sb.seed = r.seed;
        // The block has its new settings before a button acts: a saved box may hold it.
        self.sb_store(p, &mut c, &sb);
        if sb.name.is_empty() {
            tell(self, Text::tr("structure_block.invalid_structure_name", vec![Text::plain(r.name)]));
        } else {
            let name = vec![Text::plain(sb.name.clone())];
            match r.update {
                1 => {
                    let saved = sb.mode == Mode::Save && self.sb_save(p, &sb, true);
                    tell(self, Text::tr(if saved { "structure_block.save_success" } else { "structure_block.save_failure" }, name));
                }
                2 => match Some(&sb.name).filter(|_| sb.mode == Mode::Load).and_then(|n| template::find(n)) {
                    None => tell(self, Text::tr("structure_block.load_not_found", name)),
                    // The first press sets the size, the next one loads.
                    Some(tpl) if [tpl.size.x, tpl.size.y, tpl.size.z] == sb.size => {
                        live = self.sb_place(p, &mut c, &mut sb, &tpl);
                        tell(self, Text::tr("structure_block.load_success", name));
                    }
                    Some(tpl) => {
                        sb.load_info(&tpl);
                        tell(self, Text::tr("structure_block.load_prepare", name));
                    }
                },
                4 => match Some(&sb.name).filter(|_| sb.mode == Mode::Load).and_then(|n| template::find(n)) {
                    None => tell(self, Text::tr("structure_block.load_not_found", name)),
                    Some(tpl) => {
                        live = self.sb_place(p, &mut c, &mut sb, &tpl);
                        tell(self, Text::tr("structure_block.load_success", name));
                    }
                },
                3 => {
                    if self.sb_detect_size(p, &mut sb) {
                        tell(self, Text::tr("structure_block.size_success", name));
                    } else {
                        tell(self, Text::key("structure_block.size_failure"));
                    }
                }
                _ => {}
            }
        }
        if live {
            self.sb_put(p, c, &sb);
        }
    }

    // ---------- jigsaw blocks ----------

    fn jigsaw_put(&mut self, p: P, c: Compound) {
        self.world.set_block_entity(p[0], p[1], p[2], "jigsaw", c);
        self.mark_data(p);
    }

    /// `handleSetJigsawBlock`: the editor's Done button.
    pub(in crate::game::sim) fn set_jigsaw_block(&mut self, id: i32, p: P, r: JigsawRequest) {
        if !self.game_master(id) || !self.world.is_loaded(crate::world::ChunkPos::of_block(p[0], p[2])) || !is_jigsaw(self.bs(p)) {
            return;
        }
        let Some(mut c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
        // `readIdentifier`: vanilla drops a packet (and its sender) over a name that is none.
        let (Some(name), Some(target), Some(pool)) = (identifier(&r.name), identifier(&r.target), identifier(&r.pool)) else { return };
        for (k, v) in [("name", name), ("target", target), ("pool", pool), ("final_state", r.final_state)] {
            c.insert(k, Tag::String(v));
        }
        // `JointType.CODEC.byName(.., ALIGNED)`.
        c.insert("joint", Tag::String(if r.joint == "rollable" { "rollable" } else { "aligned" }.into()));
        c.insert("placement_priority", Tag::Int(r.placement_priority));
        c.insert("selection_priority", Tag::Int(r.selection_priority));
        self.jigsaw_put(p, c);
    }

    /// `handleJigsawGenerate`: the editor's Generate button grows a structure from the
    /// block's pool, starting in front of the block.
    pub(in crate::game::sim) fn jigsaw_generate(&mut self, id: i32, p: P, levels: i32, keep_jigsaws: bool) {
        let state = self.bs(p);
        if !self.game_master(id) || !is_jigsaw(state) {
            return;
        }
        let Some(c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
        let [_, target, pool, ..] = jigsaw_fields(&c, state, true);
        let (Tag::String(target), Tag::String(pool)) = (target.1, pool.1) else { return };
        // `FrontAndTop.front()`: the first half of the orientation's name.
        let front = registry().prop(state, "orientation").and_then(|o| o.split('_').next()).unwrap_or("north");
        let d = match front {
            "down" => [0, -1, 0],
            "up" => [0, 1, 0],
            "south" => [0, 0, 1],
            "west" => [-1, 0, 0],
            "east" => [1, 0, 0],
            _ => [0, 0, -1],
        };
        if !self.jigsaw_generate_at(&pool, &target, levels, [p[0] + d[0], p[1] + d[1], p[2] + d[2]], keep_jigsaws) {
            log::error!("Unable to generate jigsaw from pool {pool}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::environment_tests::join;
    use super::super::super::redstone_tests::sim;
    use super::*;

    fn data(s: &mut Sim, p: P) -> Sb {
        let c = s.world.block_entity(p[0], p[1], p[2]).expect("a block entity");
        sb_of(&c, s.bs(p))
    }

    fn request(update: u8, mode: u8, name: &str, offset: [i32; 3], size: [i32; 3]) -> SbRequest {
        SbRequest { update, mode, name: name.into(), offset, size, mirror: 0, rotation: 0, data: String::new(), ignore_entities: true, strict: false, show_air: false, show_bb: true, integrity: 1.0, seed: 0 }
    }

    fn master(s: &mut Sim, id: i32) {
        s.players.get_mut(&id).unwrap().gamemode = 1;
        let name = s.players[&id].snap.name.to_string();
        s.console_command(&format!("op {name}"), false);
    }

    /// Whoever may edit blocks and whoever may not: naming a block does not load the land it
    /// is in.
    #[test]
    fn requests_about_far_blocks_load_nothing() {
        use crate::game::{ClientAsk, blockfx::Act};
        let mut s = sim("structblock-far");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        for turn in 0..2 {
            let mut x = 100_000 * (turn + 1);
            let mut far = || {
                x += 1000;
                [x, -60, 0]
            };
            let all = [
                ToGame::JigsawGenerate { id, pos: far(), levels: 1, keep_jigsaws: false },
                ToGame::SetStructureBlock { id, pos: far(), request: Box::new(request(0, 0, "a", [0; 3], [1; 3])) },
                ToGame::ExportStructure { id, pos: far(), name: "a".into(), offset: [0; 3], size: [1; 3], entities: false },
                ToGame::SetTestBlock { id, pos: far(), mode: 0, message: String::new() },
                ToGame::SetCommandBlock { id, pos: far(), command: "say a".into(), mode: 0, track_output: false, conditional: false, automatic: false },
                ToGame::Act { id, act: Act::SignText { pos: far(), front: true, lines: Default::default() } },
                ToGame::Act { id, act: Act::LecternPage { pos: far(), page: 0 } },
                ToGame::Ask { id, ask: ClientAsk::BlockData { query: 1, pos: far() } },
                ToGame::PickBlock { id, x: far()[0], y: -60, z: 0, data: true },
            ];
            for msg in all {
                s.handle(msg);
            }
            for x in (100_000 * (turn + 1)..).step_by(1000).take(12) {
                assert!(!s.world.is_loaded(crate::world::ChunkPos::of_block(x, 0)), "{x}");
            }
            master(&mut s, id);
        }
    }

    #[test]
    fn identifiers_take_the_default_namespace() {
        assert_eq!(identifier("house"), Some("minecraft:house".into()));
        assert_eq!(identifier("my:a/b.c"), Some("my:a/b.c".into()));
        assert_eq!(identifier(":x"), Some("minecraft:x".into()));
        assert_eq!(identifier("Bad Name"), None);
        assert_eq!(identifier("ns:Path"), None);
    }

    /// Vanilla's `loadAdditional`: defaults, clamps, and the block follows the mode.
    #[test]
    fn loaded_data_is_read_whole_and_the_block_shows_the_mode() {
        let mut s = sim("structblock-load");
        s.console_command("setblock 3 -60 0 structure_block", false);
        assert_eq!(data(&mut s, [3, -60, 0]).mode, Mode::Load, "a new block has its state's mode");
        s.console_command("setblock 3 -60 0 structure_block[mode=save]{name:\"flint:t\",posX:99,sizeY:-4,sizeX:3}", false);
        let sb = data(&mut s, [3, -60, 0]);
        assert_eq!((sb.mode, sb.name.as_str(), sb.pos, sb.size), (Mode::Data, "flint:t", [48, 1, 0], [3, 0, 0]));
        assert_eq!(registry().prop(s.bs([3, -60, 0]), "mode"), Some("data"));
        s.console_command("data merge block 3 -60 0 {mode:\"CORNER\",name:\"Bad Name\"}", false);
        let sb = data(&mut s, [3, -60, 0]);
        assert_eq!((sb.mode, sb.name.as_str(), sb.size), (Mode::Corner, "", [3, 0, 0]));
        assert_eq!(registry().prop(s.bs([3, -60, 0]), "mode"), Some("corner"));
    }

    /// Save with one block, load with another: the blocks come back, structure voids
    /// leave what was there.
    #[test]
    fn a_saved_box_loads_elsewhere() {
        let mut s = sim("structblock-save-load");
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        master(&mut s, id);
        for c in [
            "setblock 5 -60 5 structure_block[mode=save]",
            "setblock 5 -59 5 gold_block",
            "setblock 6 -59 5 chest{Items:[{Slot:0b,id:\"minecraft:diamond\",count:3}]}",
            "setblock 5 -59 6 structure_void",
            "setblock 20 -60 5 structure_block[mode=load]",
            "setblock 20 -59 6 emerald_block",
        ] {
            s.console_command(c, false);
        }
        while rx.try_recv().is_ok() {}
        s.set_structure_block(id, [5, -60, 5], request(1, 0, "flint:box", [0, 1, 0], [2, 1, 2]));
        let said = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Message { text, .. } = &*e {
                    out.push(text.to_plain());
                }
            }
            out
        };
        assert_eq!(said(&mut rx), vec!["Structure saved as 'flint:box'".to_string()]);
        assert_eq!(data(&mut s, [5, -60, 5]).author, "", "nobody placed it by hand");
        let tpl = template::find("flint:box").expect("the template is kept");
        assert_eq!(([tpl.size.x, tpl.size.y, tpl.size.z], tpl.palettes[0].len()), ([2, 1, 2], 3), "the void is left out");
        // The first Load takes the template's size, the second places it.
        s.set_structure_block(id, [20, -60, 5], request(2, 1, "flint:box", [0, 1, 0], [0, 0, 0]));
        assert_eq!(said(&mut rx), vec!["Structure 'flint:box' position prepared".to_string()]);
        assert_eq!(data(&mut s, [20, -60, 5]).size, [2, 1, 2]);
        s.set_structure_block(id, [20, -60, 5], request(2, 1, "flint:box", [0, 1, 0], [2, 1, 2]));
        assert_eq!(said(&mut rx), vec!["Structure loaded from 'flint:box'".to_string()]);
        let name = |s: &Sim, p: P| registry().block_of(s.bs(p)).name;
        assert_eq!((name(&s, [20, -59, 5]), name(&s, [21, -59, 5]), name(&s, [20, -59, 6]), name(&s, [21, -59, 6])), ("gold_block", "chest", "emerald_block", "air"));
        let chest = s.world.block_entity(21, -59, 5).expect("the chest's data");
        assert_eq!(chest.list("Items").map(|l| l.len()), Some(1));
        // A name that is none, and a template nobody has.
        s.set_structure_block(id, [20, -60, 5], request(2, 1, "No Such", [0, 1, 0], [2, 1, 2]));
        assert_eq!(said(&mut rx), vec!["Invalid structure name 'No Such'".to_string()]);
        s.set_structure_block(id, [20, -60, 5], request(2, 1, "flint:missing", [0, 1, 0], [2, 1, 2]));
        assert_eq!(said(&mut rx), vec!["Structure 'flint:missing' is not available".to_string()]);
        template::forget("flint:box");
        let _ = template::generated_path("flint:box").map(std::fs::remove_file);
    }

    /// A structure that holds its own structure block writes over the block that loads
    /// it; the loader's settings must not come back on top.
    #[test]
    fn a_structure_holding_its_block_replaces_the_loader() {
        let mut s = sim("structblock-self");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        master(&mut s, id);
        s.console_command("setblock 5 -60 5 structure_block[mode=save]", false);
        s.set_structure_block(id, [5, -60, 5], request(1, 0, "flint:self", [0, 0, 0], [1, 1, 1]));
        s.console_command("setblock 9 -60 5 structure_block[mode=load]", false);
        s.set_structure_block(id, [9, -60, 5], request(2, 1, "flint:self", [0, 0, 0], [1, 1, 1]));
        let sb = data(&mut s, [9, -60, 5]);
        assert_eq!((sb.mode, sb.name.as_str()), (Mode::Save, "flint:self"), "the block from the structure stands there");
        assert_eq!(registry().prop(s.bs([9, -60, 5]), "mode"), Some("save"));
        template::forget("flint:self");
        let _ = template::generated_path("flint:self").map(std::fs::remove_file);
    }

    #[test]
    fn corners_give_the_size() {
        let mut s = sim("structblock-corners");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        master(&mut s, id);
        for c in [
            "setblock 5 -60 5 structure_block[mode=save]",
            "setblock 9 -55 10 structure_block[mode=corner]{mode:\"CORNER\",name:\"flint:c\"}",
            "setblock 30 -60 30 structure_block[mode=corner]{mode:\"CORNER\",name:\"flint:other\"}",
        ] {
            s.console_command(c, false);
        }
        s.set_structure_block(id, [5, -60, 5], request(3, 0, "flint:c", [0, 1, 0], [0, 0, 0]));
        let sb = data(&mut s, [5, -60, 5]);
        assert_eq!((sb.pos, sb.size), ([1, 1, 1], [3, 4, 4]), "between this block and the one corner");
        s.console_command("setblock 3 -58 3 structure_block[mode=corner]{mode:\"CORNER\",name:\"flint:c\"}", false);
        s.set_structure_block(id, [5, -60, 5], request(3, 0, "flint:c", [0, 1, 0], [0, 0, 0]));
        let sb = data(&mut s, [5, -60, 5]);
        assert_eq!((sb.pos, sb.size), ([-1, 3, -1], [5, 2, 6]), "between the two corners");
    }

    #[test]
    fn only_game_masters_edit_and_redstone_triggers() {
        let mut s = sim("structblock-power");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.console_command("setblock 5 -60 5 structure_block[mode=save]{mode:\"SAVE\",name:\"flint:p\",posY:1,sizeX:1,sizeY:1,sizeZ:1}", false);
        s.console_command("setblock 5 -59 5 diamond_block", false);
        s.set_structure_block(id, [5, -60, 5], request(0, 1, "flint:x", [0, 1, 0], [0, 0, 0]));
        assert_eq!(data(&mut s, [5, -60, 5]).name, "flint:p", "a plain player changes nothing");
        assert!(!s.game_master_block_use(id, [5, -60, 5], s.bs([5, -60, 5])));
        template::forget("flint:p");
        s.console_command("setblock 6 -60 5 redstone_block", false);
        s.run(2);
        assert!(data(&mut s, [5, -60, 5]).powered);
        let tpl = template::find("flint:p").expect("saved to memory by the signal");
        assert_eq!(registry().block_of(tpl.palettes[0].get(0).unwrap().state).name, "diamond_block");
        assert!(template::generated_path("flint:p").is_none_or(|p| !p.exists()), "a signal saves to memory only");
        template::forget("flint:p");
    }
}
