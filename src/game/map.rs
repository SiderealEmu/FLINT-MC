//! Maps, ported from vanilla 26.4.1 `MapItem` and `MapItemSavedData`.
//!
//! A filled map names its data by the `map_id` component. The data is a 128x128 picture
//! of the area around its centre (each pixel covers 2^scale blocks a side) plus markers:
//! the players carrying it, banners marked by using the map on them, and fixed markers
//! from the item's `map_decorations`. Holding an unlocked map draws the terrain around the
//! player, a sixteenth of the columns each tick. Every player carrying a map gets the
//! changed part of the picture and the markers (Java `map_item_data`, Bedrock
//! `ClientboundMapItemData`). Data lives in `world/data/minecraft/maps/<id>.dat` and the
//! last id handed out in `maps/last_id.dat`, as vanilla keeps them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::nbt::{Compound, Tag};
use crate::world::chunk::Chunk;
use crate::world::dim::Dim;
use crate::world::{ChunkPos, World};

pub mod tints;

pub const SIZE: usize = 128;

/// Decoration types in registry order (`minecraft:map_decoration_type`), with whether they
/// count towards the 256 tracked markers (vanilla `trackCount`).
pub const DECORATIONS: [(&str, bool); 40] = [
    ("player", true),
    ("frame", true),
    ("red_marker", true),
    ("blue_marker", true),
    ("target_x", false),
    ("target_point", false),
    ("player_off_map", true),
    ("player_off_limits", true),
    ("mansion", false),
    ("monument", false),
    ("banner_white", true),
    ("banner_orange", true),
    ("banner_magenta", true),
    ("banner_light_blue", true),
    ("banner_yellow", true),
    ("banner_lime", true),
    ("banner_pink", true),
    ("banner_gray", true),
    ("banner_light_gray", true),
    ("banner_cyan", true),
    ("banner_purple", true),
    ("banner_blue", true),
    ("banner_brown", true),
    ("banner_green", true),
    ("banner_red", true),
    ("banner_black", true),
    ("red_x", false),
    ("village_desert", false),
    ("village_plains", false),
    ("village_savanna", false),
    ("village_snowy", false),
    ("village_taiga", false),
    ("jungle_temple", false),
    ("swamp_hut", false),
    ("trial_chambers", false),
    ("abandoned_camp", false),
    ("ancient_city", false),
    ("desert_pyramid", false),
    ("mineshaft", false),
    ("ocean_ruin_warm", false),
];
pub const PLAYER: u8 = 0;
pub const PLAYER_OFF_MAP: u8 = 6;
pub const PLAYER_OFF_LIMITS: u8 = 7;
/// White banner; the other colours follow in dye order.
pub const BANNER: u8 = 10;
const TRACKED_LIMIT: i32 = 256;

pub fn decoration_id(name: &str) -> Option<u8> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    DECORATIONS.iter().position(|(d, _)| *d == n).map(|i| i as u8)
}

// ------------------------------------------------------------------ colours

struct Colors {
    /// Per block state: map colour id, then the colour shown when the state holds a fluid.
    states: &'static [u8],
    base: [u32; 64],
}

fn colors() -> &'static Colors {
    static C: OnceLock<Colors> = OnceLock::new();
    C.get_or_init(|| {
        static RAW: &[u8] = include_bytes!("../../assets/map_colors.bin");
        let n = u32::from_le_bytes(RAW[..4].try_into().unwrap()) as usize;
        let states = &RAW[4..4 + n * 2];
        let rest = &RAW[4 + n * 2..];
        let base = std::array::from_fn(|i| u32::from_le_bytes(rest[i * 4..i * 4 + 4].try_into().unwrap()));
        Colors { states, base }
    })
}

/// A block state's map colour id (vanilla `getMapColor`; 0 shows nothing).
#[inline]
pub fn color_of(state: u16) -> u8 {
    colors().states.get(state as usize * 2).copied().unwrap_or_else(|| template_color(state, 0))
}

/// A block a plugin added shows on maps as its template does.
#[cold]
fn template_color(state: u16, which: usize) -> u8 {
    crate::data::blocks::registry().template_of(state).and_then(|t| colors().states.get(t as usize * 2 + which).copied()).unwrap_or(0)
}

/// The colour of a state that holds a fluid, as the map shows it (vanilla
/// `getCorrectStateForFluidBlock`: the fluid unless the block's top is sturdy).
#[inline]
fn fluid_color_of(state: u16) -> u8 {
    colors().states.get(state as usize * 2 + 1).copied().unwrap_or_else(|| template_color(state, 1))
}

/// Where a map's file keeps Bedrock's own colours (vanilla passes over it).
const TINTS_KEY: &str = "flint:bedrock_tints";

const WATER: u8 = 12;
const BRIGHTNESS: [u32; 4] = [180, 220, 255, 135];
const LOW: u8 = 0;
const NORMAL: u8 = 1;
const HIGH: u8 = 2;

/// A block state's map colour as vanilla names it, unshaded: 0xRRGGBB, 0 for nothing.
pub fn plain_rgb(state: u16) -> u32 {
    colors().base[(color_of(state) & 63) as usize] & 0xff_ffff
}

/// RGB of a packed map colour (colour id << 2 | brightness); None for "nothing here".
pub fn rgb(packed: u8) -> Option<[u8; 3]> {
    let id = (packed >> 2) as usize;
    if id == 0 {
        return None;
    }
    let col = colors().base[id];
    let m = BRIGHTNESS[(packed & 3) as usize];
    Some([((col >> 16 & 0xff) * m / 255) as u8, ((col >> 8 & 0xff) * m / 255) as u8, ((col & 0xff) * m / 255) as u8])
}

/// The packed map colour closest to an RGB colour, for pictures plugins draw.
pub fn nearest(rgb888: u32) -> u8 {
    // Worked out once for each colour of 5 bits a channel, when it is first asked for.
    static SEEN: OnceLock<Vec<std::sync::atomic::AtomicU8>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| (0..1 << 15).map(|_| Default::default()).collect());
    let key = ((rgb888 >> 9) & 0x7c00 | (rgb888 >> 6) & 0x3e0 | (rgb888 >> 3) & 0x1f) as usize;
    let was = seen[key].load(std::sync::atomic::Ordering::Relaxed);
    if was != 0 {
        return was;
    }
    let want = [10, 5, 0].map(|s| ((key >> s & 31) * 255 / 31) as i32);
    let far = |c: [u8; 3]| {
        // Weighed by how the eye does it: a difference in green shows most.
        let d: [i32; 3] = std::array::from_fn(|i| c[i] as i32 - want[i]);
        3 * d[0] * d[0] + 6 * d[1] * d[1] + 2 * d[2] * d[2]
    };
    let best = (4..=255u8).filter(|p| colors().base[(p >> 2) as usize] != 0).min_by_key(|&p| rgb(p).map_or(i32::MAX, far)).unwrap_or(4);
    seen[key].store(best, std::sync::atomic::Ordering::Relaxed);
    best
}

// ------------------------------------------------------------------ data

/// A marker on a map (vanilla `MapDecoration`): its type, map position (-128..127, two
/// steps per pixel) and rotation in sixteenths of a turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Deco {
    pub ty: u8,
    pub x: i8,
    pub y: i8,
    pub rot: u8,
    pub name: Option<Tag>,
}

/// A banner marked on a map (vanilla `MapBanner`).
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub pos: [i32; 3],
    pub color: u8,
    pub name: Option<Tag>,
}

impl Banner {
    fn key(&self) -> String {
        format!("banner-{},{},{}", self.pos[0], self.pos[1], self.pos[2])
    }
}

/// An item frame holding the map (vanilla `MapFrame`): its block, the way it faces in
/// degrees, and the entity's id.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    pos: [i32; 3],
    rotation: i32,
    entity: i32,
}

/// The marker type of an item frame holding the map.
pub const FRAME: u8 = 1;

/// What one player carrying the map has not been sent yet (vanilla `HoldingPlayer`).
pub struct Holder {
    pub player: i32,
    /// The marker key (vanilla: the player's plain name).
    name: std::sync::Arc<str>,
    dirty_data: bool,
    min: (usize, usize),
    max: (usize, usize),
    dirty_decos: bool,
    tick: u32,
    /// Which sixteenth of the columns the next draw covers.
    pub step: i32,
}

impl Holder {
    fn new(player: i32, name: std::sync::Arc<str>) -> Self {
        Holder { player, name, dirty_data: true, min: (0, 0), max: (127, 127), dirty_decos: true, tick: 0, step: 0 }
    }

    fn mark(&mut self, x: usize, y: usize) {
        if self.dirty_data {
            self.min = (self.min.0.min(x), self.min.1.min(y));
            self.max = (self.max.0.max(x), self.max.1.max(y));
        } else {
            self.dirty_data = true;
            self.min = (x, y);
            self.max = (x, y);
        }
    }
}

/// A rectangle of the picture (vanilla `MapPatch`), colours row by row.
#[derive(Clone, Debug)]
pub struct Patch {
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
    pub colors: Vec<u8>,
    /// What Bedrock draws instead, pixel by pixel (see [`tints`]); empty: nothing.
    pub tints: Vec<u8>,
}

/// One `map_item_data` packet's worth of changes.
#[derive(Clone, Debug)]
pub struct Update {
    pub id: i32,
    pub scale: u8,
    pub locked: bool,
    pub center: [i32; 2],
    pub dimension: Dim,
    pub decorations: Option<Vec<Deco>>,
    /// The player each marker stands for (their entity id), 0 for other markers.
    pub marked: Vec<i32>,
    pub patch: Option<Patch>,
}

pub struct MapData {
    pub center: [i32; 2],
    pub dimension: String,
    pub scale: u8,
    pub colors: Vec<u8>,
    /// Bedrock's own colours of the pixels (see [`tints`]); empty while it has none.
    tints: Vec<u8>,
    pub tracking: bool,
    pub unlimited: bool,
    pub locked: bool,
    /// The plugin that made the map and draws it; the game draws nothing on it.
    pub plugin: Option<String>,
    banners: Vec<Banner>,
    /// The item frames holding the map (vanilla `frameMarkers`), one to a block.
    frames: Vec<Frame>,
    /// Keyed markers in the order they were added (vanilla's LinkedHashMap).
    decorations: Vec<(String, Deco)>,
    tracked: i32,
    pub holders: Vec<Holder>,
    /// Changed since it was last written to disk.
    pub dirty: bool,
}

impl MapData {
    /// Vanilla `createFresh`: centred on the grid cell (of the map's size) holding the spot.
    pub fn fresh(x: f64, z: f64, scale: u8, tracking: bool, unlimited: bool, dimension: &str) -> MapData {
        let size = 128 * (1i32 << scale);
        let ax = ((x + 64.0) / size as f64).floor() as i32;
        let az = ((z + 64.0) / size as f64).floor() as i32;
        MapData {
            center: [ax * size + size / 2 - 64, az * size + size / 2 - 64],
            dimension: dimension.to_string(),
            scale,
            colors: vec![0; SIZE * SIZE],
            tints: Vec::new(),
            tracking,
            unlimited,
            locked: false,
            plugin: None,
            banners: Vec::new(),
            frames: Vec::new(),
            decorations: Vec::new(),
            tracked: 0,
            holders: Vec::new(),
            dirty: true,
        }
    }

    /// Vanilla `locked`: the same picture and markers, never drawn again.
    pub fn locked_copy(&self) -> MapData {
        let mut m = MapData::fresh(0.0, 0.0, self.scale, self.tracking, self.unlimited, &self.dimension);
        m.center = self.center;
        m.locked = true;
        m.banners = self.banners.clone();
        m.decorations = self.decorations.clone();
        m.tracked = self.tracked;
        m.colors.copy_from_slice(&self.colors);
        m.tints = self.tints.clone();
        m
    }

    /// Vanilla `scaled`: a blank map one step further out, centred on this one's area.
    pub fn scaled(&self) -> MapData {
        MapData::fresh(self.center[0] as f64, self.center[1] as f64, (self.scale + 1).min(4), self.tracking, self.unlimited, &self.dimension)
    }

    pub fn load(root: &Compound) -> Option<MapData> {
        let c = root.compound("data")?;
        let mut m = MapData::fresh(0.0, 0.0, c.int("scale").unwrap_or(0).clamp(0, 4) as u8, true, false, c.str("dimension").unwrap_or("minecraft:overworld"));
        m.center = [c.int("xCenter")? as i32, c.int("zCenter")? as i32];
        if let Some(colors) = c.byte_array("colors").filter(|b| b.len() == SIZE * SIZE) {
            m.colors.copy_from_slice(colors);
        }
        if let Some(tints) = c.byte_array(TINTS_KEY).filter(|b| b.len() == SIZE * SIZE) {
            m.tints = tints.to_vec();
        }
        let flag = |k: &str, d: bool| c.bool(k).unwrap_or(d);
        m.tracking = flag("trackingPosition", true);
        m.unlimited = flag("unlimitedTracking", false);
        m.locked = flag("locked", false);
        m.plugin = c.str("flint:plugin").map(String::from);
        for b in c.list("banners").unwrap_or(&[]) {
            let Some(b) = b.as_compound() else { continue };
            let Some(Tag::IntArray(p)) = b.get("pos") else { continue };
            if p.len() != 3 {
                continue;
            }
            let color = b.str("color").and_then(super::banner::dye_id).unwrap_or(0);
            let banner = Banner { pos: [p[0], p[1], p[2]], color, name: b.get("name").cloned() };
            let (x, z) = (banner.pos[0] as f64, banner.pos[2] as f64);
            m.add_decoration(BANNER + color, &banner.key(), x, z, 180.0, banner.name.clone(), None);
            m.banners.push(banner);
        }
        for f in c.list("frames").unwrap_or(&[]) {
            let Some(fc) = f.as_compound() else { continue };
            if let (Some(Tag::IntArray(p)), Some(rot), Some(eid)) = (fc.get("pos"), fc.int("rotation"), fc.int("entity_id")) {
                if p.len() == 3 {
                    m.add_decoration(FRAME, &format!("frame-{eid}"), p[0] as f64, p[2] as f64, rot as f64, None, None);
                    let frame = Frame { pos: [p[0], p[1], p[2]], rotation: rot as i32, entity: eid as i32 };
                    match m.frames.iter().position(|o| o.pos == frame.pos) {
                        Some(i) => m.frames[i] = frame,
                        None => m.frames.push(frame),
                    }
                }
            }
        }
        m.dirty = false;
        Some(m)
    }

    pub fn save(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("dimension", Tag::String(self.dimension.clone()));
        c.insert("xCenter", Tag::Int(self.center[0]));
        c.insert("zCenter", Tag::Int(self.center[1]));
        c.insert("scale", Tag::Byte(self.scale as i8));
        c.insert("colors", Tag::ByteArray(self.colors.clone()));
        c.insert("trackingPosition", Tag::Byte(self.tracking as i8));
        c.insert("unlimitedTracking", Tag::Byte(self.unlimited as i8));
        c.insert("locked", Tag::Byte(self.locked as i8));
        if !self.tints.is_empty() {
            c.insert(TINTS_KEY, Tag::ByteArray(self.tints.clone()));
        }
        if let Some(p) = &self.plugin {
            c.insert("flint:plugin", Tag::String(p.clone()));
        }
        let banners = self
            .banners
            .iter()
            .map(|b| {
                let mut bc = Compound::new();
                bc.insert("pos", Tag::IntArray(b.pos.to_vec()));
                bc.insert("color", Tag::String(super::banner::DYES[b.color as usize & 15].to_string()));
                if let Some(n) = &b.name {
                    bc.insert("name", n.clone());
                }
                Tag::Compound(bc)
            })
            .collect();
        c.insert("banners", Tag::List(10, banners));
        let frames = self
            .frames
            .iter()
            .map(|f| {
                let mut fc = Compound::new();
                fc.insert("pos", Tag::IntArray(f.pos.to_vec()));
                fc.insert("rotation", Tag::Int(f.rotation));
                fc.insert("entity_id", Tag::Int(f.entity));
                Tag::Compound(fc)
            })
            .collect();
        c.insert("frames", Tag::List(10, frames));
        let mut root = Compound::new();
        root.insert("data", Tag::Compound(c));
        root.insert("DataVersion", Tag::Int(ids::DATA_VERSION));
        root
    }

    pub fn has_decoration(&self, key: &str) -> bool {
        self.decorations.iter().any(|(k, _)| k == key)
    }

    /// The player's sync state, added when they start carrying the map.
    pub fn holder(&mut self, player: i32, name: &std::sync::Arc<str>) -> &mut Holder {
        let i = match self.holders.iter().position(|h| h.player == player) {
            Some(i) => i,
            None => {
                self.holders.push(Holder::new(player, name.clone()));
                self.holders.len() - 1
            }
        };
        &mut self.holders[i]
    }

    /// A player stopped carrying the map (or left): forget them and their marker.
    pub fn drop_holder(&mut self, player: i32) {
        if let Some(i) = self.holders.iter().position(|h| h.player == player) {
            let h = self.holders.remove(i);
            self.remove_decoration(&h.name);
        }
    }

    /// A blank map for a plugin to draw on (locked, so vanilla too would leave it alone).
    pub fn of_plugin(plugin: &str) -> MapData {
        let mut m = MapData::fresh(0.0, 0.0, 0, false, false, "minecraft:overworld");
        m.locked = true;
        m.plugin = Some(plugin.to_string());
        m
    }

    /// Set every marker, for a plugin's map: (type, position in half pixels from the
    /// middle, rotation in sixteenths, label).
    pub fn set_markers(&mut self, list: Vec<Deco>) {
        if self.decorations.len() == list.len() && self.decorations.iter().zip(&list).all(|((_, a), b)| a == b) {
            return;
        }
        self.tracked = list.iter().filter(|d| DECORATIONS[d.ty as usize].1).count() as i32;
        self.decorations = list.into_iter().enumerate().map(|(i, d)| (format!("plugin-{i}"), d)).collect();
        self.decorations_dirty();
    }

    pub fn update_color(&mut self, x: usize, y: usize, c: u8) -> bool {
        if self.colors[x + y * SIZE] == c {
            return false;
        }
        self.set_color(x, y, c);
        true
    }

    /// Bedrock's own colour of a pixel (0: the same as Java's).
    fn update_tint(&mut self, x: usize, y: usize, tint: u8) {
        let i = x + y * SIZE;
        if self.tints.get(i).copied().unwrap_or(0) == tint {
            return;
        }
        if self.tints.is_empty() {
            self.tints = vec![0; SIZE * SIZE];
        }
        self.tints[i] = tint;
        self.dirty = true;
        for h in &mut self.holders {
            h.mark(x, y);
        }
    }

    /// The part of the picture from (x, y), `w` by `h` pixels.
    fn patch(&self, x: usize, y: usize, w: usize, h: usize) -> Patch {
        let cut = |of: &[u8]| (y..y + h).flat_map(|row| &of[x + row * SIZE..x + w + row * SIZE]).copied().collect();
        let tints = if self.tints.is_empty() { Vec::new() } else { cut(&self.tints) };
        Patch { x: x as u8, y: y as u8, w: w as u8, h: h as u8, colors: cut(&self.colors), tints }
    }

    /// The markers, and which player each stands for: players are marked under their names,
    /// and everybody marked carries the map.
    fn marks(&self) -> (Vec<Deco>, Vec<i32>) {
        let player = |key: &str, d: &Deco| match d.ty {
            PLAYER | PLAYER_OFF_MAP | PLAYER_OFF_LIMITS => self.holders.iter().find(|h| &*h.name == key).map_or(0, |h| h.player),
            _ => 0,
        };
        self.decorations.iter().map(|(k, d)| (d.clone(), player(k, d))).unzip()
    }

    pub fn set_color(&mut self, x: usize, y: usize, c: u8) {
        self.colors[x + y * SIZE] = c;
        if let Some(tint) = self.tints.get_mut(x + y * SIZE) {
            *tint = 0;
        }
        self.dirty = true;
        for h in &mut self.holders {
            h.mark(x, y);
        }
    }

    fn decorations_dirty(&mut self) {
        for h in &mut self.holders {
            h.dirty_decos = true;
        }
    }

    /// `tickCarriedBy`'s step for a map in an item frame: the frame's marker on the map
    /// (the green pointer), and the frame noted in the map's data. A frame that took
    /// another's place in a block takes its marker off.
    pub fn frame_marker(&mut self, pos: [i32; 3], rotation: i32, entity: i32, game_time: u64) {
        let at = self.frames.iter().position(|f| f.pos == pos);
        if let Some(i) = at
            && self.frames[i].entity != entity
        {
            let key = format!("frame-{}", self.frames[i].entity);
            self.remove_decoration(&key);
        }
        self.add_decoration(FRAME, &format!("frame-{entity}"), pos[0] as f64, pos[2] as f64, rotation as f64, None, Some(game_time));
        let frame = Frame { pos, rotation, entity };
        match at {
            Some(i) if self.frames[i] == frame => {}
            Some(i) => {
                self.frames[i] = frame;
                self.dirty = true;
            }
            None => {
                self.frames.push(frame);
                self.dirty = true;
            }
        }
    }

    /// `removedFromFrame`: the map left the item frame in a block.
    pub fn removed_from_frame(&mut self, pos: [i32; 3], entity: i32) {
        self.remove_decoration(&format!("frame-{entity}"));
        self.frames.retain(|f| f.pos != pos);
        self.dirty = true;
    }

    /// `isTrackedCountOverLimit`: more counted markers (banners, frames) than `limit`.
    pub fn tracked_over(&self, limit: i32) -> bool {
        self.tracked > limit
    }

    pub fn remove_decoration(&mut self, key: &str) {
        if let Some(i) = self.decorations.iter().position(|(k, _)| k == key) {
            let (_, d) = self.decorations.remove(i);
            if DECORATIONS[d.ty as usize].1 {
                self.tracked -= 1;
            }
        }
        self.decorations_dirty();
    }

    /// Vanilla `addDecoration`: place a marker for something at world (x, z) facing `yaw`,
    /// or take it off if it is outside the map (players then get an off-map marker while
    /// within 320 pixels). `game_time` turns markers in the Nether into a spinning compass.
    pub fn add_decoration(&mut self, ty: u8, key: &str, x: f64, z: f64, yaw: f64, name: Option<Tag>, game_time: Option<u64>) {
        let s = (1i32 << self.scale) as f32;
        let dx = (x - self.center[0] as f64) as f32 / s;
        let dz = (z - self.center[1] as f64) as f32 / s;
        let inside = (-63.0..=63.0).contains(&dx) && (-63.0..=63.0).contains(&dz);
        let ty = if ty == PLAYER && !inside {
            if dx.abs() < 320.0 && dz.abs() < 320.0 {
                PLAYER_OFF_MAP
            } else if self.unlimited {
                PLAYER_OFF_LIMITS
            } else {
                return self.remove_decoration(key);
            }
        } else if ty != PLAYER && !inside && !self.unlimited {
            return self.remove_decoration(key);
        } else {
            ty
        };
        let rot = match game_time {
            Some(t) if self.dimension == "minecraft:the_nether" => {
                let s = (t / 10) as i32;
                (s.wrapping_mul(s).wrapping_mul(34187121).wrapping_add(s.wrapping_mul(121)) >> 15 & 15) as u8
            }
            _ => {
                let adjusted = if yaw < 0.0 { yaw - 8.0 } else { yaw + 8.0 };
                ((adjusted * 16.0 / 360.0) as i32 as i8 as u8) & 15
            }
        };
        let d = Deco { ty, x: clamp_coord(dx), y: clamp_coord(dz), rot, name };
        let tracks = DECORATIONS[ty as usize].1;
        match self.decorations.iter().position(|(k, _)| k == key) {
            Some(i) => {
                if self.decorations[i].1 == d {
                    return;
                }
                if DECORATIONS[self.decorations[i].1.ty as usize].1 {
                    self.tracked -= 1;
                }
                self.decorations[i].1 = d;
            }
            None => self.decorations.push((key.to_string(), d)),
        }
        if tracks {
            self.tracked += 1;
        }
        self.decorations_dirty();
    }

    /// Vanilla `toggleBanner`: using the map on a banner marks it, or unmarks it if it was
    /// marked. False when the banner is off the map or the map is full of markers.
    pub fn toggle_banner(&mut self, banner: Banner) -> bool {
        let (x, z) = (banner.pos[0] as f64 + 0.5, banner.pos[2] as f64 + 0.5);
        let s = (1i32 << self.scale) as f64;
        let (dx, dz) = ((x - self.center[0] as f64) / s, (z - self.center[1] as f64) / s);
        if !((-63.0..=63.0).contains(&dx) && (-63.0..=63.0).contains(&dz)) {
            return false;
        }
        if let Some(i) = self.banners.iter().position(|b| *b == banner) {
            self.banners.remove(i);
            self.remove_decoration(&banner.key());
            self.dirty = true;
            return true;
        }
        if self.tracked > TRACKED_LIMIT {
            return false;
        }
        let key = banner.key();
        // A changed banner at the same spot replaces the old one.
        self.banners.retain(|b| b.pos != banner.pos);
        self.add_decoration(BANNER + banner.color, &key, x, z, 180.0, banner.name.clone(), None);
        self.banners.push(banner);
        self.dirty = true;
        true
    }

    /// Vanilla `checkBanners`: banners in this column that changed or went away come off.
    fn check_banners(&mut self, x: i32, z: i32, world: &World) {
        let gone: Vec<Banner> = self.banners.iter().filter(|b| b.pos[0] == x && b.pos[2] == z && banner_at(world, b.pos).as_ref() != Some(*b)).cloned().collect();
        for b in gone {
            self.banners.retain(|o| *o != b);
            self.remove_decoration(&b.key());
            self.dirty = true;
        }
    }

    /// The next update for a player carrying the map (vanilla `nextUpdatePacket`): the
    /// changed rectangle of the picture, and the markers at most every fifth call.
    pub fn next_update(&mut self, id: i32, player: i32) -> Option<Update> {
        let i = self.holders.iter().position(|h| h.player == player)?;
        let h = &mut self.holders[i];
        let area = std::mem::take(&mut h.dirty_data).then_some((h.min, h.max));
        let marks = h.dirty_decos && {
            let t = h.tick;
            h.tick = h.tick.wrapping_add(1);
            t % 5 == 0
        };
        if marks {
            h.dirty_decos = false;
        }
        if area.is_none() && !marks {
            return None;
        }
        let patch = area.map(|((x0, y0), (x1, y1))| self.patch(x0, y0, x1 + 1 - x0, y1 + 1 - y0));
        Some(self.update(id, marks, patch))
    }

    fn update(&self, id: i32, marks: bool, patch: Option<Patch>) -> Update {
        let (decorations, marked) = if marks { self.marks() } else { Default::default() };
        let dimension = Dim::from_key(&self.dimension).unwrap_or(Dim::Overworld);
        Update { id, scale: self.scale, locked: self.locked, center: self.center, dimension, decorations: marks.then_some(decorations), marked, patch }
    }

    /// Everything, for a client that asks for the whole map (Bedrock `MapInfoRequest`).
    pub fn full(&self, id: i32) -> Update {
        self.update(id, true, Some(self.patch(0, 0, SIZE, SIZE)))
    }

    /// Vanilla `MapItem.update`: draw the terrain around a player holding the map, one
    /// sixteenth of the columns per call (plus any column right after one that changed).
    pub fn render(&mut self, world: &World, player: i32, name: &std::sync::Arc<str>, px: f64, pz: f64, has_ceiling: bool) {
        let scale = 1i32 << self.scale;
        let [cx, cz] = self.center;
        let pix = (px - cx as f64).floor() as i32 / scale + 64;
        let piy = (pz - cz as f64).floor() as i32 / scale + 64;
        let mut radius = 128 / scale;
        if has_ceiling {
            radius /= 2;
        }
        let step = {
            let h = self.holder(player, name);
            h.step += 1;
            h.step
        };
        let r = registry();
        let check_banners = !self.banners.is_empty();
        let mut consecutive = false;
        for ix in (pix - radius + 1)..(pix + radius) {
            if (ix & 15) != (step & 15) && !consecutive {
                continue;
            }
            consecutive = false;
            let mut prev_height = 0.0f64;
            for iy in (piy - radius - 1)..(piy + radius) {
                if !(ix >= 0 && iy >= -1 && ix < 128 && iy < 128) {
                    continue;
                }
                let dist = (ix - pix) * (ix - pix) + (iy - piy) * (iy - piy);
                let dither = dist > (radius - 2) * (radius - 2);
                let ax = (cx / scale + ix - 64) * scale;
                let az = (cz / scale + iy - 64) * scale;
                // Colours, how often, and Bedrock's own of the first such block.
                let mut counts: [(u8, u32, u8); 8] = [(0, 0, 0); 8];
                let mut kinds = 0usize;
                let mut more: Vec<(u8, u32, u8)> = Vec::new(); // (Hardly ever so many.)
                let mut add = |c: u8, n: u32, tint: u8| {
                    if let Some(e) = counts[..kinds].iter_mut().chain(&mut more).find(|e| e.0 == c) {
                        e.1 += n;
                    } else if kinds < counts.len() {
                        counts[kinds] = (c, n, tint);
                        kinds += 1;
                    } else {
                        more.push((c, n, tint));
                    }
                };
                let mut water_depth = 0i32;
                let mut height = 0.0f64;
                if has_ceiling {
                    let mut noise = ax.wrapping_add(az.wrapping_mul(231871));
                    noise = noise.wrapping_mul(noise).wrapping_mul(31287121).wrapping_add(noise.wrapping_mul(11));
                    if (noise >> 20 & 1) == 0 {
                        add(color_of(ids::DIRT), 10, 0);
                    } else {
                        add(color_of(ids::STONE), 100, 0);
                    }
                    height = 100.0;
                } else {
                    let (mut cols, mut depth) = ([0u8; 256], [0i32; 256]);
                    let mut tints = [0u8; 256];
                    let mut heights = [0i32; 256];
                    let n = (scale * scale) as usize;
                    world.read_chunk(ChunkPos::of_block(ax, az), |ch| {
                        let low = ch.dim.min_y() - crate::world::min_y();
                        for k in 0..n {
                            let (bx, bz) = (ax + (k as i32) / scale, az + (k as i32) % scale);
                            let hm = ch.heightmaps.get(crate::world::chunk::HM_WORLD_SURFACE, ((bz & 15) * 16 + (bx & 15)) as usize) as i32;
                            // Vanilla: getHeight (the top non-air block) + 1, then down past
                            // blocks that show nothing.
                            let mut y = hm; // relative to the bottom of the room for blocks
                            let mut state;
                            if y <= low {
                                state = ids::BEDROCK;
                                y = low;
                            } else {
                                loop {
                                    y -= 1;
                                    state = ch.get(bx & 15, y, bz & 15);
                                    if color_of(state) != 0 || y <= low {
                                        break;
                                    }
                                }
                                if y > low && r.info(state).has(flag::HAS_FLUID) {
                                    let mut solid = y - 1;
                                    loop {
                                        let below = ch.get(bx & 15, solid, bz & 15);
                                        solid -= 1;
                                        depth[k] += 1;
                                        if !(solid > low && r.info(below).has(flag::HAS_FLUID)) {
                                            break;
                                        }
                                    }
                                    cols[k] = fluid_color_of(state);
                                    heights[k] = y;
                                    tints[k] = tint_from(k, &cols, tints::of_fluid(cols[k]), ch, [bx, y, bz]);
                                    continue;
                                }
                            }
                            cols[k] = color_of(state);
                            heights[k] = y;
                            tints[k] = tint_from(k, &cols, tints::of(state), ch, [bx, y, bz]);
                        }
                    });
                    for k in 0..n {
                        if check_banners {
                            self.check_banners(ax + (k as i32) / scale, az + (k as i32) % scale, world);
                        }
                        water_depth += depth[k];
                        height += (heights[k] + crate::world::min_y()) as f64 / (scale * scale) as f64;
                        add(cols[k], 1, tints[k]);
                    }
                }
                water_depth /= scale * scale;
                // The most common colour; ties go to the first seen.
                let (mut color, mut tint) = (0u8, 0u8);
                let mut best = 0u32;
                for &(c, n, t) in counts[..kinds].iter().chain(&more) {
                    if n > best {
                        best = n;
                        (color, tint) = (c, t);
                    }
                }
                let checker = ((ix + iy) & 1) as f64;
                let brightness = if color == WATER {
                    let diff = water_depth as f64 * 0.1 + checker * 0.2;
                    if diff < 0.5 {
                        HIGH
                    } else if diff > 0.9 {
                        LOW
                    } else {
                        NORMAL
                    }
                } else {
                    let diff = (height - prev_height) * 4.0 / (scale + 4) as f64 + (checker - 0.5) * 0.4;
                    if diff > 0.6 {
                        HIGH
                    } else if diff < -0.6 {
                        LOW
                    } else {
                        NORMAL
                    }
                };
                prev_height = height;
                if iy >= 0 && dist < radius * radius && (!dither || (ix + iy) & 1 != 0) {
                    consecutive |= self.update_color(ix as usize, iy as usize, color << 2 | brightness);
                    self.update_tint(ix as usize, iy as usize, tint);
                }
            }
        }
    }
}

/// Bedrock's own colour of the block a column of a map shows: asked for the first of a run
/// of columns in one colour, for only the first of a pixel's columns in its colour counts.
#[inline]
fn tint_from(k: usize, cols: &[u8; 256], kind: tints::Kind, ch: &Chunk, at: [i32; 3]) -> u8 {
    if kind == tints::Kind::None || k > 0 && cols[k] == cols[k - 1] {
        return 0;
    }
    tints::tint(kind, || ch.biome(at[0], at[1] + crate::world::min_y(), at[2]))
}

fn clamp_coord(d: f32) -> i8 {
    if d <= -63.0 {
        -128
    } else if d >= 63.0 {
        127
    } else {
        (d * 2.0 + 0.5) as i32 as i8
    }
}

/// The banner at a spot as a map would mark it (vanilla `MapBanner.fromWorld`).
pub fn banner_at(world: &World, pos: [i32; 3]) -> Option<Banner> {
    let state = world.get_block(pos[0], pos[1], pos[2]);
    let color = super::banner::banner_color(registry().block_of(state).name)?;
    let name = world.block_entity(pos[0], pos[1], pos[2]).and_then(|be| be.get("CustomName").cloned());
    Some(Banner { pos, color, name })
}

// ------------------------------------------------------------------ storage

/// Map scales by id, for recipes (which have no world): zooming out needs scale < 4.
/// Map scale and locked flag by id, for recipes and the cartography table, which do not
/// see the game loop's maps. Neither ever changes: zooming out or locking makes a new map.
type InfoCache = (PathBuf, HashMap<i32, Option<(u8, bool)>>);
static INFO: OnceLock<parking_lot::Mutex<InfoCache>> = OnceLock::new();

fn info() -> &'static parking_lot::Mutex<InfoCache> {
    INFO.get_or_init(|| parking_lot::Mutex::new((PathBuf::new(), HashMap::new())))
}

/// A map's scale and whether it is locked (None if there is no such map).
pub fn info_of(id: i32) -> Option<(u8, bool)> {
    let mut s = info().lock();
    if let Some(v) = s.1.get(&id) {
        return *v;
    }
    let v = if id >= 0 && !s.0.as_os_str().is_empty() {
        super::player::read_file(&s.0.join(format!("{id}.dat")))
            .and_then(|c| c.compound("data").map(|d| (d.int("scale").unwrap_or(0).clamp(0, 4) as u8, d.flag("locked"))))
    } else {
        None
    };
    s.1.insert(id, v);
    v
}

/// A map's scale (None if there is no such map).
pub fn scale_of(id: i32) -> Option<u8> {
    info_of(id).map(|(scale, _)| scale)
}

fn save(file: &Path, c: &Compound) -> std::io::Result<()> {
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    crate::world::write_gzip_nbt(file, c)
}

/// Every map the server has loaded, and the id counter.
pub struct Maps {
    dir: PathBuf,
    loaded: HashMap<i32, Option<MapData>>,
    last_id: Option<i32>,
    last_id_dirty: bool,
}

impl Maps {
    pub fn new(world_dir: &Path) -> Maps {
        let dir = world_dir.join("data/minecraft/maps");
        *info().lock() = (dir.clone(), HashMap::new());
        Maps { dir, ..Maps::none() }
    }

    /// Of a simulation that has none (`Sim::helper`).
    pub fn none() -> Maps {
        Maps { dir: PathBuf::new(), loaded: HashMap::new(), last_id: None, last_id_dirty: false }
    }

    fn path(&self, id: i32) -> PathBuf {
        self.dir.join(format!("{id}.dat"))
    }

    /// The map with this id, loaded from disk the first time.
    pub fn get(&mut self, id: i32) -> Option<&mut MapData> {
        if !self.loaded.contains_key(&id) {
            let m = if id >= 0 { super::player::read_file(&self.path(id)).and_then(|c| MapData::load(&c)) } else { None };
            self.loaded.insert(id, m);
        }
        self.loaded.get_mut(&id).and_then(Option::as_mut)
    }

    /// Every map loaded so far.
    pub fn loaded_mut(&mut self) -> impl Iterator<Item = &mut MapData> {
        self.loaded.values_mut().filter_map(Option::as_mut)
    }

    /// Vanilla `getFreeMapId` then `setMapData`.
    pub fn add(&mut self, data: MapData) -> i32 {
        let last = *self.last_id.get_or_insert_with(|| {
            super::player::read_file(&self.dir.join("last_id.dat")).and_then(|c| c.compound("data").and_then(|d| d.int("map"))).map_or(-1, |v| v as i32)
        });
        let id = last + 1;
        self.last_id = Some(id);
        self.last_id_dirty = true;
        info().lock().1.insert(id, Some((data.scale, data.locked)));
        self.loaded.insert(id, Some(data));
        id
    }

    /// Vanilla `MapItem.onCraftedPostProcess`: a map taken from a cartography table or a
    /// crafting grid with `map_post_processing` becomes a new, locked or zoomed-out map.
    pub fn post_process(&mut self, stack: &mut crate::game::item::ItemStack) {
        let Some(kind) = stack.component("map_post_processing").and_then(Tag::as_i64) else { return };
        stack.remove_component("map_post_processing");
        let Some(mid) = stack.component("map_id").and_then(Tag::as_i64) else { return };
        let Some(data) = self.get(mid as i32) else { return };
        let new = if kind == 0 { data.locked_copy() } else { data.scaled() };
        let nid = self.add(new);
        stack.set_component("map_id", Tag::Int(nid));
    }

    /// Write maps (and the counter) that changed.
    pub fn save(&mut self) {
        if self.last_id_dirty {
            let mut d = Compound::new();
            d.insert("map", Tag::Int(self.last_id.unwrap_or(-1)));
            let mut root = Compound::new();
            root.insert("data", Tag::Compound(d));
            root.insert("DataVersion", Tag::Int(ids::DATA_VERSION));
            match save(&self.dir.join("last_id.dat"), &root) {
                Ok(()) => self.last_id_dirty = false,
                Err(e) => log::warn!("could not save the map counter: {e}"),
            }
        }
        let dir = self.dir.clone();
        for (id, m) in self.loaded.iter_mut() {
            let Some(m) = m else { continue };
            if !m.dirty {
                continue;
            }
            match save(&dir.join(format!("{id}.dat")), &m.save()) {
                Ok(()) => m.dirty = false,
                Err(e) => log::warn!("could not save map {id}: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_maps_snap_to_vanilla_grid() {
        // Vanilla: scale-0 maps are centred on multiples of 128 (a map made at (10, 10) on
        // (0, 0), at (100, -70) on (128, -128)); scale 2 at (-300, 700) on (-320, 704).
        let m = MapData::fresh(10.0, 10.0, 0, true, false, "minecraft:overworld");
        assert_eq!(m.center, [0, 0]);
        assert_eq!(MapData::fresh(100.0, -70.0, 0, true, false, "minecraft:overworld").center, [128, -128]);
        let m = MapData::fresh(-300.0, 700.0, 2, true, false, "minecraft:overworld");
        assert_eq!(m.center, [-320, 704]);
        assert_eq!(m.scaled().center, [-576, 448]);
    }

    #[test]
    fn colours_and_markers() {
        // Grass is colour 1 (127,178,56); LOW brightness scales by 180/255.
        assert_eq!(rgb(1 << 2 | LOW), Some([89, 125, 39]));
        assert_eq!(rgb(1 << 2 | HIGH), Some([127, 178, 56]));
        assert_eq!(rgb(0), None);
        let mut m = MapData::fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.holder(7, &"Steve".into());
        m.add_decoration(PLAYER, "Steve", 20.0, -10.0, 90.0, None, None);
        let d = &m.decorations[0].1;
        assert_eq!((d.ty, d.x, d.y, d.rot), (PLAYER, 40, -19, 4));
        m.add_decoration(PLAYER, "Steve", 200.0, 60.0, 90.0, None, None);
        assert_eq!(m.decorations[0].1.ty, PLAYER_OFF_MAP);
        m.add_decoration(PLAYER, "Steve", 10000.0, 60.0, 90.0, None, None);
        assert!(!m.has_decoration("Steve"));
        let u = m.next_update(3, 7).unwrap();
        assert_eq!(u.patch.as_ref().map(|p| (p.w, p.h)), Some((128, 128)));
        assert!(u.decorations.is_some());
        assert!(m.next_update(3, 7).is_none());
        m.set_color(5, 9, 7);
        m.set_color(2, 11, 7);
        let p = m.next_update(3, 7).unwrap().patch.unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (2, 9, 4, 3));
    }

    /// Pixels keep Bedrock's own colours beside Java's: in the file, on copies, in the parts
    /// sent; whatever else is drawn there takes them off.
    #[test]
    fn bedrocks_colours_lie_beside_javas() {
        let r = registry();
        let biome = |name: &str| r.biomes.iter().position(|(n, _)| *n == name).unwrap() as u8;
        let kind = |block: &str| tints::of(r.block(block).unwrap().default);
        let shown = |packed: u8, tint: u8| tints::rgb(packed, tint).map(|[r, g, b]| (r as u32) << 16 | (g as u32) << 8 | b as u32);
        let grass = |b: &str| tints::tint(kind("grass_block"), || biome(b));
        // Read off BDS 1.26.71's own maps.
        assert_eq!(shown(1 << 2 | NORMAL, grass("plains")), Some(0x7da24b));
        assert_eq!(shown(1 << 2 | NORMAL, grass("badlands")), Some(0x968d24));
        assert_eq!(shown(7 << 2 | NORMAL, tints::tint(kind("oak_leaves"), || biome("jungle"))), Some(0x165605));
        assert_eq!(shown(7 << 2 | NORMAL, tints::tint(kind("birch_leaves"), || biome("jungle"))), Some(0x3b4d27));
        assert_eq!(shown(24 << 2 | NORMAL, tints::tint(kind("mycelium"), || 0)), Some(0x844db0));
        let water = tints::tint(tints::of_fluid(WATER), || biome("plains"));
        assert_eq!([LOW, NORMAL, HIGH].map(|b| shown(WATER << 2 | b, water)), [Some(0x1e5af5); 3], "one shade at every depth");
        assert_eq!(tints::tint(kind("stone"), || biome("plains")), 0);
        assert_eq!(tints::rgb(11 << 2 | NORMAL, 0), rgb(11 << 2 | NORMAL));
        assert_eq!(tints::rgb(0, 0), None);

        let mut m = MapData::fresh(0.0, 0.0, 0, true, false, "minecraft:the_nether");
        m.holder(7, &"Steve".into());
        m.add_decoration(PLAYER, "Steve", 20.0, -10.0, 90.0, None, None);
        m.add_decoration(BANNER, "banner-1,2,3", 1.0, 3.0, 180.0, None, None);
        assert!(m.save().compound("data").unwrap().get(TINTS_KEY).is_none() && m.patch(0, 0, 4, 4).tints.is_empty());
        m.next_update(3, 7);
        m.set_color(2, 9, 1 << 2 | NORMAL);
        m.update_tint(2, 9, grass("plains"));
        m.set_color(3, 10, 11 << 2);
        let u = m.next_update(3, 7).unwrap();
        assert_eq!((u.dimension, u.center), (Dim::Nether, m.center));
        assert_eq!(u.patch.unwrap().tints, [grass("plains"), 0, 0, 0]);
        assert_eq!(m.full(3).marked, [7, 0], "a player's marker stands for the player");
        assert_eq!(MapData::load(&m.save()).unwrap().tints, m.tints);
        assert_eq!(m.locked_copy().tints, m.tints);
        m.set_color(2, 9, 11 << 2);
        assert_eq!(m.tints[2 + 9 * SIZE], 0);
    }
}
