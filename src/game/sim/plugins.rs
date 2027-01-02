//! The game as plugins see it: the [`Host`] the plugin runtime calls into, and the places
//! the game tells plugins what is happening. Nothing here knows about editions: a plugin's
//! message, teleport or block change goes through the same events as the game's own, so
//! Java and Bedrock players see it alike.

use super::plugin_mob_words::in_the_games_words;
use super::*;
use crate::command::args::{Arg, ParseCtx};
use crate::command::reader::Reader;
use crate::command::snbt::{parse_compound, to_snbt};
use crate::command::tree::Parser;
use crate::game::blockfx::Fx;
use crate::game::blockfx::components::filterable_tag;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::effect;
use crate::game::form;
use crate::plugin::changes::Change;
use crate::plugin::pictured::Picture;
use crate::game::mob::data::Value as DataValue;
use crate::game::mob::decor::display as shown;
use crate::game::mob::decor::moving::{self, Motion};
use crate::game::mob::types_gen::{id as mob_id, meta as dmeta};
use crate::game::mob::{self, SpawnReason};
use crate::game::turn;
use crate::nbt::{Compound, Tag};
use crate::plugin::models::{self, Look};
use crate::game::map;
use crate::plugin::{mods, own_names, pictures, sparks};
use crate::plugin::{self as pl, Blast, BlockCause, CommandSender, Ev, Queued, content};
use crate::text::Text;
use commands::Origin;
use commands::data::DataTarget;
use explosion::Interaction;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::BuildHasher;

/// What a plugin model's display shows and how it stands, if `e` is one (and still here).
fn model_look(e: &mob::Mob) -> Option<Look> {
    (e.ty == mob_id::ITEM_DISPLAY && !e.removed).then(|| Look::of(shown::item(e))).flatten()
}

/// Turn a model display `angle` degrees round its spin axis, standing as `look` says: Java
/// clients glide there over `glide` ticks (0: at once).
fn turn_model(e: &mut mob::Mob, look: &Look, angle: f32, glide: u32) {
    e.data.set(dmeta::DISPLAY_LEFT_ROTATION, DataValue::Quat(models::left_rotation(look.pose, look.axis, angle)));
    e.data.set_int(dmeta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, glide as i32);
    e.data.force(dmeta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, DataValue::Int(0));
}

/// Plugin blocks of one chunk section that plain Java clients need light for
/// (`Sim::plugin_glow_keep`): a single block, or the box around all of a section's when
/// there are many.
struct Glow {
    lo: [i32; 3],
    hi: [i32; 3],
    /// The faintest and the brightest light among them.
    faintest: i32,
    brightest: i32,
}

/// The entries for the chunk section at section position `(sx, sy, sz)`: nothing for
/// nearly every section, which the section's palette tells without a look at its blocks.
fn section_glows(world: &World, sx: i32, sy: i32, sz: i32) -> Vec<Glow> {
    use crate::data::java_blocks::hidden_glow;
    use crate::world::chunk::{Inside, min_section, sections};
    let si = sy - min_section();
    if !(0..sections() as i32).contains(&si) {
        return Vec::new();
    }
    // (Its light may wait: who sets many blocks one by one has it made once.)
    let Some((chunk, _)) = world.blocks_if_loaded(ChunkPos { x: sx, z: sz }) else { return Vec::new() };
    // (Its places are looked at in one go: a plugin may set thousands of blocks beside it, one by one.)
    let mut places = [0u16; 4096];
    let kinds: Vec<_> = match chunk.sections[si as usize].blocks.look() {
        Inside::One(state) => vec![hidden_glow(state)],
        Inside::Many(palette, idx) => {
            let kinds: Vec<_> = palette.iter().map(|&s| hidden_glow(s)).collect();
            if kinds.iter().any(Option::is_some) {
                idx.unpack(&mut places);
            }
            kinds
        }
    };
    if kinds.iter().all(Option::is_none) {
        return Vec::new();
    }
    let mut out: Vec<Glow> = Vec::new();
    for (i, kind) in places.iter().enumerate() {
        if let Some((faintest, brightest)) = kinds[*kind as usize] {
            let at = [sx * 16 + (i & 15) as i32, sy * 16 + (i >> 8) as i32, sz * 16 + ((i >> 4) & 15) as i32];
            out.push(Glow { lo: at, hi: at, faintest: faintest as i32, brightest: brightest as i32 });
        }
    }
    // Many in one section (a wall of them): one box around them all keeps the work per
    // changed block small. It only makes the answer wider, never narrower.
    if out.len() > 16 {
        let mut all = Glow { lo: [i32::MAX; 3], hi: [i32::MIN; 3], faintest: 15, brightest: 0 };
        for g in &out {
            for a in 0..3 {
                all.lo[a] = all.lo[a].min(g.lo[a]);
                all.hi[a] = all.hi[a].max(g.hi[a]);
            }
            all.faintest = all.faintest.min(g.faintest);
            all.brightest = all.brightest.max(g.brightest);
        }
        out = vec![all];
    }
    out
}

/// Text without `§` formatting codes (the console's copy).
pub(super) fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            crate::text::skip_code(&mut it);
        } else {
            out.push(c);
        }
    }
    out
}

/// A block state as text: `minecraft:oak_stairs[facing=east,half=bottom,...]`.
pub(crate) fn state_string(state: u16) -> String {
    let reg = registry();
    let mut s = reg.block_of(state).id().into_owned();
    let props: Vec<String> = reg.props(state).map(|(k, v)| format!("{k}={v}")).collect();
    if !props.is_empty() {
        s.push('[');
        s.push_str(&props.join(","));
        s.push(']');
    }
    s
}

/// Whoever says 50 for a half is told, once: a bar goes from 0 to 1. (A little more comes of dividing.)
fn part_of_whole(what: &str, part: f32) {
    if part >= 2.0 {
        crate::plugin::odd::say(format!("how far {what} goes is a number from 0 to 1, and more than 1 was given, which is as good as 1. Of 100 percent, it is `percent / 100`"));
    }
}

/// A dimension as plugins are told of it: vanilla's three by name, a data pack's by its place
/// in the world's list.
pub(super) fn api_dim(d: Dim) -> pl::Dimension {
    match d {
        Dim::Overworld => pl::Dimension::Overworld,
        Dim::Nether => pl::Dimension::Nether,
        Dim::End => pl::Dimension::TheEnd,
        _ => pl::Dimension::Other(d.number()),
    }
}

/// A block state as plugins write it, with what is in it if they say so.
pub(crate) fn block_input(block: &str) -> Result<crate::command::args::BlockInput, String> {
    let block = &*own_names::block(block);
    match crate::command::args::parse(&Parser::BlockState, &mut Reader::new(block), &ParseCtx::new(4)) {
        Ok(Arg::Block(b)) => Ok(b),
        _ => Err(crate::plugin::near::block(block)),
    }
}

/// Its state alone, for blocks that come over and over: a sea with foam names the same few thousands of
/// times a second. (Which state a name stands for is settled when the server starts.)
pub(super) fn block_state(block: &str) -> Result<u16, String> {
    /// So many are kept. A plugin that goes through more starts anew.
    const MOST: usize = 512;
    thread_local!(static KNOWN: RefCell<rustc_hash::FxHashMap<Box<str>, u16>> = RefCell::default());
    KNOWN.with_borrow_mut(|known| {
        if let Some(state) = known.get(block) {
            return Ok(*state);
        }
        // (`ruby_ore` is another one in each plugin.)
        let whole = own_names::block(block);
        if let Some(state) = known.get(&*whole) {
            return Ok(*state);
        }
        let state = block_input(&whole)?.state;
        if known.len() >= MOST {
            known.clear();
        }
        known.insert(whole.into(), state);
        Ok(state)
    })
}

/// The dimension a plugin means. (A number that stands for none is the overworld.)
pub(crate) fn game_dim(d: pl::Dimension) -> Dim {
    match d {
        pl::Dimension::Overworld => Dim::Overworld,
        pl::Dimension::Nether => Dim::Nether,
        pl::Dimension::TheEnd => Dim::End,
        pl::Dimension::Other(n) => Dim::from_number(n),
    }
}

/// An id with its namespace (`diamond` is `minecraft:diamond`).
pub(super) fn namespaced(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

pub(super) fn snbt(c: Compound) -> String {
    to_snbt(&Tag::Compound(c))
}

/// Texts of data that came more than once, with what they say. A plugin that puts up a hundred
/// displays a second writes the same few texts for all of them, and to read one takes as long as
/// to put the display up. Copies share what is in them (`nbt::Entries`).
struct Known(Vec<(u64, Option<(Box<str>, Compound)>)>);

impl Known {
    /// So many places, each for whatever came there last.
    const PLACES: usize = 256;
    /// Longer ones are not kept.
    const LONGEST: usize = 4096;

    fn read(&mut self, s: &str, parse: impl FnOnce(&str) -> Result<Compound, String>) -> Result<Compound, String> {
        if s.len() > Self::LONGEST {
            return parse(s);
        }
        let hash = rustc_hash::FxBuildHasher.hash_one(s);
        if self.0.is_empty() {
            self.0.resize(Self::PLACES, (0, None));
        }
        let place = &mut self.0[hash as usize % Self::PLACES];
        if let (_, Some((text, said))) = place
            && **text == *s
        {
            return Ok(said.clone());
        }
        let said = parse(s)?;
        // One that comes only once (with a place in it, say) is not worth a copy.
        *place = (hash, (place.0 == hash).then(|| (s.into(), said.clone())));
        Ok(said)
    }
}

pub(super) fn parse_snbt(s: &str) -> Result<Compound, String> {
    thread_local!(static KNOWN: RefCell<Known> = const { RefCell::new(Known(Vec::new())) });
    KNOWN.with_borrow_mut(|k| k.read(s, read_snbt))
}

fn read_snbt(s: &str) -> Result<Compound, String> {
    parse_compound(&mut Reader::new(s.trim())).map_err(|e| format!("bad data: {}", e.msg().to_plain()))
}

/// What an item has besides, as the game keeps it. The game cannot read some of it? The plugin hears of that, and it
/// stays as it was given.
fn read_components(s: &str) -> Result<Compound, String> {
    use crate::game::component_format as format;
    let read = |(k, v): (String, Tag)| {
        if k.starts_with('!') {
            return (k, v);
        }
        let k = namespaced(&k);
        let known = k.strip_prefix("minecraft:").filter(|n| items::COMPONENT_TYPES.contains(n) && format::is_stored(n));
        let Some(name) = known else {
            crate::plugin::odd::say(crate::plugin::near::component(&k));
            return (k, v);
        };
        let read = format::component(name, &v);
        if let Some(why) = read.err {
            crate::plugin::odd::say(format!("the item component {name} is not as the game knows it: {why}"));
        }
        (k, read.val.unwrap_or(v))
    };
    Ok(Compound::of(read_snbt(s)?.0.into_iter().map(read).collect()))
}

/// An item stack as plugins see it: the name, lore, enchantments and damage as fields,
/// every other component as SNBT. A plugin item shows as its own id (`gems:ruby`), without
/// the components that make it one.
pub(crate) fn api_stack(s: &ItemStack) -> Option<pl::ItemStack> {
    if s.is_empty() {
        return None;
    }
    let custom = content::get().and_then(|c| Some((c, c.of(s)?)));
    let mut out = pl::ItemStack {
        id: custom.map_or_else(|| format!("minecraft:{}", s.info().name), |(_, it)| it.id.clone()),
        count: s.count,
        name: None,
        lore: Vec::new(),
        enchantments: Vec::new(),
        damage: 0,
        components: None,
    };
    if let Some(c) = &s.components {
        let mut rest = Compound::new();
        for (k, v) in &c.0 {
            match k.as_str() {
                "minecraft:custom_name" => out.name = Some(Text(v.clone()).to_legacy()),
                "minecraft:lore" => {
                    if let Tag::List(_, lines) = v {
                        out.lore = lines.iter().map(|l| Text(l.clone()).to_legacy()).collect();
                    }
                }
                "minecraft:enchantments" => {
                    if let Tag::Compound(e) = v {
                        // 1.21.5+ stores the map directly; older saves wrap it in "levels".
                        for (id, level) in &e.compound("levels").unwrap_or(e).0 {
                            out.enchantments.push(pl::Enchantment { id: id.clone(), level: level.as_i64().unwrap_or(0).clamp(0, 255) as u8 });
                        }
                    }
                }
                "minecraft:damage" => out.damage = v.as_i64().unwrap_or(0).max(0) as u32,
                // What makes the stack a plugin item is in its id already.
                _ if custom.is_some_and(|(c, it)| c.is_own_component(it, k, v)) => {}
                "minecraft:custom_data" if custom.is_some() => {
                    if let Tag::Compound(data) = v {
                        let mut data = data.clone();
                        data.remove(content::MARK);
                        if !data.0.is_empty() {
                            rest.insert(k.clone(), Tag::Compound(data));
                        }
                    }
                }
                _ => {
                    rest.insert(k.clone(), v.clone());
                }
            }
        }
        if !rest.0.is_empty() {
            out.components = Some(snbt(rest));
        }
    }
    Some(out)
}

// (Whoever builds something as their plugin starts hears of it: nobody is anywhere then.)
pub(super) use crate::plugin::fails::NOT_LOADED;

/// Limits on what a plugin may put on a screen: a toast's lines, and a book as Java's
/// written book holds it (`WrittenBookContent`: 100 pages, a title of 32 characters).
const TOAST_LINE: usize = 256;
const BOOK_PAGES: usize = 100;
const BOOK_PAGE: usize = 1024;
const BOOK_TITLE: usize = 32;

/// One of the item an id names: a plugin's own (`gems:ruby`), or a vanilla one.
fn item_of(id: &str) -> Result<ItemStack, String> {
    let id = &*own_names::item(id);
    if let Some((c, it)) = content::get().and_then(|c| Some((c, c.item(id)?))) {
        return Ok(c.stack(it, 1));
    }
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    items::item_id(name).filter(|&i| i != 0).map(|i| ItemStack::new(i, 1)).ok_or_else(|| crate::plugin::near::item(id))
}

pub(crate) fn game_stack(s: &pl::ItemStack) -> Result<ItemStack, String> {
    // A plugin's own item (`gems:ruby`), or a vanilla one.
    let called = &*own_names::item(&s.id);
    let custom = content::get().and_then(|c| Some((c, c.item(called)?)));
    let mut stack = match custom {
        Some((c, it)) => c.stack(it, s.count),
        None => {
            let name = called.strip_prefix("minecraft:").unwrap_or(called);
            let id = items::item_id(name).filter(|&i| i != 0).ok_or_else(|| crate::plugin::near::item(called))?;
            ItemStack::new(id, s.count)
        }
    };
    if let Some(c) = &s.components {
        thread_local!(static KNOWN: RefCell<Known> = const { RefCell::new(Known(Vec::new())) });
        stack.add_components(KNOWN.with_borrow_mut(|k| k.read(c, read_components))?);
    }
    if let Some(n) = &s.name {
        stack.set_component("custom_name", Text::plain(n.as_str()).0);
    }
    if !s.lore.is_empty() {
        stack.set_component("lore", crate::text::parts(s.lore.iter().map(|l| Text::plain(l.as_str()).0).collect()));
    }
    if !s.enchantments.is_empty() {
        let mut e = Compound::new();
        for en in &s.enchantments {
            e.insert(namespaced(&own_names::enchantment(&en.id)), Tag::Int(en.level as i32));
        }
        stack.set_component("enchantments", Tag::Compound(e));
    }
    if s.damage > 0 {
        stack.set_damage(s.damage.min(u16::MAX as u32) as u16);
    }
    Ok(stack)
}

/// A slot's new content from a plugin (none or a count of 0 empties it).
pub(super) fn slot_stack(item: Option<&pl::ItemStack>) -> Result<ItemStack, String> {
    match item {
        Some(s) if s.count > 0 => game_stack(s),
        _ => Ok(ItemStack::EMPTY),
    }
}

/// Plugins get coordinates to 1/4096 of a block (the step Java's own movement packets
/// use). Bedrock sends positions as 32-bit floats at eye height, so a player standing on
/// the ground at y = -60 arrives as -60.000001: left alone, the block that holds a
/// player would be one off on Bedrock only.
fn snap(v: f64) -> f64 {
    (v * 4096.0).round() / 4096.0
}

pub(super) fn api_loc(p: Pos, d: Dim) -> pl::Location {
    pl::Location { dimension: api_dim(d), x: snap(p.x), y: snap(p.y), z: snap(p.z), yaw: p.yaw, pitch: p.pitch }
}

pub(super) fn api_pos([x, y, z]: [i32; 3], d: Dim) -> pl::BlockPos {
    pl::BlockPos { dimension: api_dim(d), x, y, z }
}

/// The state a plugin names: a block id, or a state with some of its properties.
pub(crate) fn named_state(block: &str) -> Option<u16> {
    match crate::command::args::parse(&Parser::BlockState, &mut Reader::new(&own_names::block(block)), &ParseCtx::new(4)) {
        Ok(Arg::Block(b)) => Some(b.state),
        _ => None,
    }
}

/// The id of a stack's item, a plugin's own (`gems:ruby`) or a vanilla one.
pub(super) fn item_name(s: &ItemStack) -> String {
    let custom = content::get().and_then(|c| c.of(s));
    custom.map_or_else(|| format!("minecraft:{}", s.info().name), |it| it.id.clone())
}

/// The side a hopper would reach a container through.
pub(super) fn hopper_side(d: pl::Direction) -> hopper::Face {
    match d {
        pl::Direction::Up => hopper::Face::Up,
        pl::Direction::Down => hopper::Face::Down,
        _ => hopper::Face::Side,
    }
}

pub(super) fn api_mode(g: u8) -> pl::GameMode {
    match g {
        1 => pl::GameMode::Creative,
        2 => pl::GameMode::Adventure,
        3 => pl::GameMode::Spectator,
        _ => pl::GameMode::Survival,
    }
}

pub(super) fn api_hand(hand: u8) -> pl::Hand {
    if hand == 0 { pl::Hand::MainHand } else { pl::Hand::OffHand }
}

pub(super) fn api_effect(e: &effect::Effect) -> pl::Effect {
    pl::Effect { id: format!("minecraft:{}", effect::name(e.id)), amplifier: e.amplifier, duration: e.duration, particles: e.particles }
}

/// Experience points it takes to reach a level from nothing (vanilla's three formulas).
fn xp_for_level(level: i32) -> i32 {
    let l = level.max(0) as f64;
    (if level <= 16 {
        l * l + 6.0 * l
    } else if level <= 31 {
        2.5 * l * l - 40.5 * l + 360.0
    } else {
        4.5 * l * l - 162.5 * l + 2220.0
    }) as i32
}

/// A plugin's form as the game keeps it.
fn game_form(f: pl::Form) -> form::Form {
    use form::Field;
    match f {
        pl::Form::Buttons(b) => {
            let pictures = b.pictures.into_iter().map(|p| p.map(Picture::from)).collect();
            form::Form::Buttons { title: b.title, body: b.body, buttons: b.buttons, pictures, drawn: b.drawn.map(|d| Box::new(form::Drawn(d))) }
        }
        pl::Form::Confirm(c) => form::Form::Confirm { title: c.title, body: c.body, yes: c.yes, no: c.no },
        pl::Form::Input(i) => form::Form::Input {
            title: i.title,
            submit: i.submit,
            fields: i
                .fields
                .into_iter()
                .map(|f| match f {
                    pl::FormField::Label(l) => Field::Label(l),
                    pl::FormField::Text(t) => Field::Text { label: t.label, placeholder: t.placeholder, initial: t.initial, max_len: t.max_length },
                    pl::FormField::Toggle(t) => Field::Toggle { label: t.label, initial: t.initial },
                    pl::FormField::Dropdown(d) => Field::Dropdown { label: d.label, options: d.options, initial: d.initial },
                    pl::FormField::Slider(s) => Field::Slider { label: s.label, min: s.min, max: s.max, step: s.step, initial: s.initial },
                })
                .collect(),
        },
    }
}

/// A player's answer as plugins hear it.
fn api_answer(a: form::Answer) -> pl::FormResponse {
    match a {
        form::Answer::Closed => pl::FormResponse::Closed,
        form::Answer::Button(b) => pl::FormResponse::Button(b),
        form::Answer::Confirmed(c) => pl::FormResponse::Confirmed(c),
        form::Answer::Values(v) => pl::FormResponse::Values(
            v.into_iter()
                .map(|v| match v {
                    form::Value::Empty => pl::FormValue::Empty,
                    form::Value::Text(t) => pl::FormValue::Text(t),
                    form::Value::Toggle(t) => pl::FormValue::Toggle(t),
                    form::Value::Choice(c) => pl::FormValue::Choice(c),
                    form::Value::Number(n) => pl::FormValue::Number(n),
                })
                .collect(),
        ),
    }
}

/// Where plugins' own data lies in a block's or an entity's custom data: a compound for each
/// plugin.
const KEPT: &str = "flint:plugins";
/// The most one plugin may keep on one block or entity, keys and values.
const KEPT_MAX: usize = 64 * 1024;

fn kept_by<'a>(data: &'a Compound, plugin: &str) -> Option<&'a Compound> {
    data.compound(KEPT)?.compound(plugin)
}

fn take_compound(from: &mut Compound, k: &str) -> Compound {
    match from.remove(k) {
        Some(Tag::Compound(c)) => c,
        _ => Compound::new(),
    }
}

/// Put a compound back, unless nothing is left in it.
fn put_compound(into: &mut Compound, k: &str, c: Compound) {
    if !c.0.is_empty() {
        into.insert(k, Tag::Compound(c));
    }
}

/// Keep `value` under a plugin's `key` in some custom data, or take away what is there.
fn keep(data: &mut Compound, plugin: &str, key: &str, value: Option<&str>) -> Result<(), String> {
    let mut all = take_compound(data, KEPT);
    let mut own = take_compound(&mut all, plugin);
    let size = |c: &Compound| c.0.iter().map(|(k, v)| k.len() + if let Tag::String(s) = v { s.len() } else { 0 }).sum::<usize>();
    let before = own.remove(key);
    let done = match value {
        Some(v) if size(&own) + key.len() + v.len() > KEPT_MAX => {
            before.into_iter().for_each(|b| own.insert(key, b));
            Err(format!("a plugin keeps {} KiB there at most", KEPT_MAX >> 10))
        }
        Some(v) => {
            own.insert(key, Tag::String(v.to_string()));
            Ok(())
        }
        None => Ok(()),
    };
    put_compound(&mut all, plugin, own);
    put_compound(data, KEPT, all);
    done
}

/// `keep` for a block, in its block entity.
pub(super) fn keep_in(be: &mut Compound, plugin: &str, key: &str, value: Option<&str>) -> Result<(), String> {
    let mut components = take_compound(be, "components");
    let mut data = take_compound(&mut components, "minecraft:custom_data");
    let done = keep(&mut data, plugin, key, value);
    put_compound(&mut components, "minecraft:custom_data", data);
    put_compound(be, "components", components);
    done
}

/// The scoreboard objective a plugin's sidebar is shown as, and the holder of line `i`.
const SIDEBAR: &str = "flint.sidebar";
fn sidebar_line(i: usize) -> String {
    format!("flint.line.{i:02}")
}

/// Whether plugins may keep a block from changing for this reason (the rest they only
/// hear about: a piston's blocks are mid-move, and a player's action has its own event).
fn cancellable(cause: BlockCause) -> bool {
    !matches!(cause, BlockCause::Piston | BlockCause::Other)
}

impl Sim {
    /// Load the plugins and start them (once, before the game loop).
    pub(super) fn start_plugins(&mut self, s: &pl::Settings) {
        self.plugin_settings = s.clone();
        self.plugins = pl::Plugins::load(s).into();
        // permissions.json lives with ops.json; the nodes plugins declared so far stay.
        let declared = std::mem::take(&mut self.plugins.perms.declared);
        self.plugins.perms = pl::perms::Permissions::load(self.cmd.admin.dir());
        self.plugins.perms.set_declared(declared);
        let left_out: Vec<String> = self.cmd.fns.plugins_left_out();
        self.with_plugins(|rt, h| {
            rt.packs_left_out(left_out);
            rt.enable_all(h)
        });
        self.dialogs_offered();
        self.cmd.fns.plugin_commands(self.plugins.quiet_tree());
    }

    /// Plugins have other commands: players and data packs' functions are told.
    pub(super) fn plugin_commands_changed(&mut self) {
        self.cmd.control.plugins.store(self.plugins.running(), Ordering::Relaxed);
        for id in self.players.all_ids().copied().collect::<Vec<_>>() {
            self.send_commands(id);
        }
        self.cmd.fns.plugin_commands(self.plugins.quiet_tree());
    }

    /// Stop the plugins (shutdown). Worlds they want gone go, but for those in `in_use`.
    pub(super) fn stop_plugins(&mut self, in_use: &[Dim]) {
        self.with_plugins(|rt, h| rt.disable_all(h));
        self.plugin_screens_clear();
        self.end_own_borders();
        self.end_moves(|_| true);
        // (Half a copy of a world would be thrown away at the next start.)
        while self.plugins.copies.iter().any(|&d| self.worlds.copying(d)) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.plugin_copies_tick();
        self.plugin_worlds_go(in_use);
    }

    /// Lend the simulation to the plugins for one call (None: no plugins, or they are
    /// busy). Afterwards: command lists go out again if plugin commands changed, and the
    /// events that happened during the call are delivered.
    pub(super) fn with_plugins<R>(&mut self, f: impl FnOnce(&mut pl::Runtime, &mut (dyn pl::Host + 'static)) -> R) -> Option<R> {
        if !self.plugins.running() {
            return None;
        }
        // (A plugin may ask for anything. The other levels and areas come when it does, not before:
        // most of what plugins hear they only take note of.)
        self.plugins_may_look(|s| s.lend_to_plugins(f))
    }

    fn lend_to_plugins<R>(&mut self, f: impl FnOnce(&mut pl::Runtime, &mut (dyn pl::Host + 'static)) -> R) -> Option<R> {
        let mut rt = self.plugins.begin()?;
        // A plugin may reach into another dimension: the game goes on in this one.
        let place = self.place();
        let r = f(&mut rt, self);
        if rt.has_mail() {
            rt.deliver(self);
        }
        self.plugins.end(rt);
        if self.place() != place {
            self.go_back(place);
        }
        let menu = self.plugins.server_menu.changed();
        let more = &self.plugins;
        if !(more.queue.is_empty() && more.fallen.is_empty()) || more.commands_changed || more.perms_told.rights || menu {
            self.reach(None);
            self.whole_for_plugins();
        }
        if std::mem::take(&mut self.plugins.commands_changed) {
            self.plugin_commands_changed();
        }
        if menu {
            self.server_menu_changed();
        }
        if !self.plugins.fallen.is_empty() {
            self.plugins_fell();
        }
        self.perms_settle();
        // What came of something in the queue goes to its end: it would fill the stack otherwise,
        // if it went on and on.
        if !std::mem::replace(&mut self.plugins.queue.under_way, true) {
            self.plugin_queue(place);
        }
        Some(r)
    }

    /// Tell the log that plugins do something without an end (every ten seconds, if they go on).
    pub(super) fn plugins_go_on(&mut self, what: &str) {
        if self.tick >= self.plugins.endless_told {
            self.plugins.endless_told = self.tick + 200;
            log::warn!("{what}");
        }
    }

    /// Do what waited for the plugins to return, and all that comes of it.
    fn plugin_queue(&mut self, place: (Dim, u16)) {
        while let Some(q) = self.plugins.queue.next() {
            match q {
                Queued::Join(id) => self.plugin_join(id),
                Queued::Death(id, msg) => self.plugin_death(id, &msg),
                Queued::AnnounceDeath(id, line) => self.plugin_announce_death(id, line),
                Queued::Respawn(id) => self.plugin_respawn(id),
                Queued::EntityDeath(e, killer) => self.plugin_entity_dead(&e, killer),
                Queued::ChangeDimension(id, from) => self.plugin_changed_dimension(id, from),
                Queued::Command(Some(id), line) => self.logged_command(id, &line),
                Queued::FormAnswer(id, plugin, number, answer) => self.plugin_form_answered(id, &plugin, number, answer),
                Queued::MenuClosed(id, plugin, number, items, theirs) => self.plugin_menu_closed(id, &plugin, number, items, theirs),
                Queued::Command(None, line) => {
                    let saved = std::mem::take(&mut self.cmd.out);
                    for l in self.console_command(&line, false) {
                        log::info!("{l}");
                    }
                    self.cmd.out = saved;
                }
                Queued::ReadCommand => self.plugin_command_waiting(),
                Queued::PluginStopped(id, why) => self.plugin_stopped(&id, why),
            }
            if self.place() != place {
                self.go_back(place);
            }
        }
        let (waiting, lost) = self.plugins.queue.done();
        if waiting > 0 {
            self.plugins_go_on(&format!("{waiting} events (deaths, journeys, closed menus and the like) came of what plugins did when they heard of others: they wait for the next tick"));
        }
        if lost > 0 {
            log::warn!("{lost} more were too many: plugins do not hear of them");
        }
    }

    pub(super) fn api_player(&self, id: i32) -> Option<pl::Player> {
        self.players.get(&id).map(|p| self.to_api(p))
    }

    fn to_api(&self, p: &Player) -> pl::Player {
        pl::Player {
            id: p.snap.id,
            uuid: p.snap.uuid.to_string(),
            name: p.snap.name.to_string(),
            edition: match p.snap.edition {
                Edition::Java => pl::Edition::Java,
                Edition::Bedrock => pl::Edition::Bedrock,
            },
            location: api_loc(p.snap.pos, p.snap.dim),
            game_mode: api_mode(p.gamemode),
            health: p.health,
            max_health: p.attr(super::attribute::MAX_HEALTH) as f32,
            food: p.food,
            level: p.xp_level,
            op_level: self.cmd.admin.level(p.snap.uuid, &p.snap.name),
            held_item: api_stack(p.inv.held()),
            sneaking: p.env.sneaking,
        }
    }

    /// An entity of the active level (or a player anywhere) as plugins see it.
    pub(super) fn api_entity(&self, id: i32) -> Option<pl::Entity> {
        let e = self.ent(id)?;
        let (dim, health, max_health, name) = if let Some(p) = self.players.get(&id) {
            (p.snap.dim, p.health, p.max_health(), Some(p.snap.name.to_string()))
        } else if let Some(m) = self.mobs.list.get(&id) {
            (self.dim(), m.health, m.max_health(), m.custom_name.as_ref().map(|t| Text((**t).clone()).to_legacy()))
        } else {
            (self.dim(), 0.0, 0.0, None)
        };
        let location = pl::Location { dimension: api_dim(dim), x: snap(e.pos[0]), y: snap(e.pos[1]), z: snap(e.pos[2]), yaw: e.rot[0], pitch: e.rot[1] };
        let item = match self.entities.get(&id).map(|e| &e.body) {
            Some(Body::Item { stack, .. }) => api_stack(stack),
            _ => None,
        };
        Some(pl::Entity { id, uuid: e.uuid.to_string(), kind: e.kind.to_string(), location, health, max_health, name, item })
    }

    /// The plugin model entity `id` shows, with its level made the active one.
    fn plug_model(&mut self, id: i32) -> Result<(&'static content::Registry, Look), String> {
        let reg = content::get().ok_or_else(|| format!("entity {id} is not a model"))?;
        if !self.plug_find(id) {
            return Err(format!("entity {id} is not a model"));
        }
        let look = self.mobs.list.get(&id).and_then(|e| model_look(e)).ok_or_else(|| format!("entity {id} is not a model"))?;
        Ok((reg, look))
    }

    /// Make the level holding entity `id` the active one. False when nothing has that id.
    pub(super) fn plug_find(&mut self, id: i32) -> bool {
        if self.players.contains_key(&id) {
            self.enter_player(id);
            return true;
        }
        let here = |s: &Sim| s.entities.contains_key(&id) || s.mobs.list.get(&id).is_some_and(|m| !m.removed);
        if here(self) {
            return true;
        }
        if self.apart.is_none() {
            // (Without putting areas together for it.)
            return self.goes_to(id);
        }
        let back = self.dim();
        for d in self.open_levels() {
            if d != back {
                self.enter(d);
                if here(self) {
                    return true;
                }
            }
        }
        self.enter(back);
        false
    }

    /// Find a mob for a plugin to tell something: not a player, an item or an armour stand.
    pub(super) fn plug_mob(&mut self, id: i32) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        match self.mobs.list.get(&id) {
            Some(m) if m.t.is_a(mob::types_gen::base::MOB) => Ok(()),
            _ => Err(format!("entity {id} is not a mob")),
        }
    }

    /// Make a dimension the active level if it is open (plugins that only look do not
    /// open a dimension nobody has been to).
    pub(super) fn plug_peek(&mut self, d: pl::Dimension) -> bool {
        let d = game_dim(d);
        let open = self.open_levels().contains(&d);
        if open {
            self.enter(d);
        }
        open
    }

    /// The same for looking at nothing but blocks: which areas the level is in does not matter then.
    pub(super) fn plug_peek_at_blocks(&mut self, d: pl::Dimension) -> bool {
        let d = game_dim(d);
        let open = self.open_levels().contains(&d);
        if open {
            self.enter_lightly(d);
        }
        open
    }

    /// Make a dimension the active level, opening it if nobody was there yet. One of vanilla's
    /// that the world was made without stays closed.
    pub(super) fn plug_enter(&mut self, d: pl::Dimension) -> Result<Dim, String> {
        let d = game_dim(d);
        if !d.there() {
            return Err(format!("this world has no {}", d.key()));
        }
        self.enter(d);
        Ok(d)
    }

    /// A block position plugins may change: inside the world and loaded.
    pub(super) fn plug_block(&mut self, pos: pl::BlockPos) -> Result<[i32; 3], String> {
        let d = game_dim(pos.dimension);
        if !(d.min_y()..d.max_y()).contains(&pos.y) || pos.x.unsigned_abs() >= 30_000_000 || pos.z.unsigned_abs() >= 30_000_000 {
            return Err("outside the world".into());
        }
        self.plug_enter(pos.dimension)?;
        if !self.world.is_loaded(ChunkPos::of_block(pos.x, pos.z)) {
            return Err(NOT_LOADED.into());
        }
        Ok([pos.x, pos.y, pos.z])
    }

    /// `plug_block` where all that belongs to the block there is (its first place).
    fn plug_block_itself(&mut self, pos: pl::BlockPos) -> Result<[i32; 3], String> {
        self.plug_block(pos).map(|p| self.first_place(p))
    }

    /// Read the custom data of a block entity or an entity, where plugins keep theirs.
    fn kept_data<R>(&mut self, on: pl::DataHolder, read: impl Fn(&Compound) -> Option<R>) -> Option<R> {
        match on {
            pl::DataHolder::Block(pos) => {
                let p = self.plug_block_itself(pos).ok()?;
                let of = |be: &Compound| read(be.compound("components")?.compound("minecraft:custom_data")?);
                match self.containers.get(&p) {
                    Some(c) => of(&c.rest),
                    None => self.world.with_loaded_chunk(ChunkPos::of_block(p[0], p[2]), |c| of(c.block_entities.get(&crate::world::chunk::be_key(p[0], p[1], p[2]))?)).flatten(),
                }
            }
            pl::DataHolder::Entity(id) => {
                if let Some((_, data)) = self.plugins.hitting.as_ref().filter(|(i, _)| *i == id) {
                    return read(data);
                }
                if !self.plug_find(id) {
                    return None;
                }
                read(self.mobs.list.get(&id)?.custom_data.as_ref()?)
            }
            pl::DataHolder::Structure(pos) => self.part_kept(pos, read),
        }
    }

    /// A map this plugin made.
    fn plug_map(&mut self, plugin: &str, id: i32) -> Result<&mut map::MapData, String> {
        self.maps.get(id).filter(|m| m.plugin.as_deref() == Some(plugin)).ok_or_else(|| format!("map {id} is not one this plugin made"))
    }

    /// The live inventory of a container block (its loot unpacked), if it is one.
    pub(super) fn plug_container(&mut self, pos: pl::BlockPos) -> Result<[i32; 3], String> {
        let at = self.plug_block_itself(pos)?;
        let ty = crate::data::block_entities::of(registry().block_index(self.world.get_block(at[0], at[1], at[2])));
        if !ty.is_some_and(|t| commands::itemcmd::is_container(t) || matches!(t, "campfire" | "lectern")) {
            return Err("that block holds no items".into());
        }
        self.load_container(at);
        self.unpack_loot(at, None);
        Ok(at)
    }

    /// Run a console command for a plugin, keeping the output of the console command
    /// this may be running inside.
    fn plug_command(&mut self, line: &str) -> Vec<String> {
        let (saved, failed, asked) = (std::mem::take(&mut self.cmd.out), self.cmd.failed, self.cmd.asked.take());
        let out = self.console_command(line, false);
        (self.cmd.out, self.cmd.failed, self.cmd.asked) = (saved, failed, asked);
        out
    }

    /// The same, but nobody else hears of it, and the plugin is told whether it worked.
    pub(super) fn plug_quiet_command(&mut self, line: &str) -> Result<Vec<String>, String> {
        let (saved, failed, asked) = (std::mem::take(&mut self.cmd.out), self.cmd.failed, self.cmd.asked.replace(false));
        let out = self.console_command(line, false);
        let worked = self.cmd.asked == Some(true);
        (self.cmd.out, self.cmd.failed, self.cmd.asked) = (saved, failed, asked);
        match worked {
            true => Ok(out),
            false if out.is_empty() => Err("nothing came of it".into()),
            false => Err(out.join("\n")),
        }
    }

    /// Send a player the blocks at these positions again (a plugin cancelled what their
    /// client already showed).
    fn restore_blocks(&mut self, id: i32, positions: &[[i32; 3]]) {
        let Some(p) = self.players.get(&id) else { return };
        for &[x, y, z] in positions {
            let state = self.world.get_block(x, y, z);
            p.send(Event::BlockChanged { x, y, z, state, layer: true });
            if let (Some(ty), Some(data)) = (crate::data::block_entities::of(registry().block_index(state)), self.world.block_entity(x, y, z)) {
                p.send(Event::BlockEntityData { x, y, z, state, ty, data: Arc::new(data) });
            }
        }
    }

    /// The six blocks around a position and itself.
    fn around([x, y, z]: [i32; 3]) -> [[i32; 3]; 7] {
        [[x, y, z], [x + 1, y, z], [x - 1, y, z], [x, y + 1, z], [x, y - 1, z], [x, y, z + 1], [x, y, z - 1]]
    }

    // ---------- light for plain Java clients ----------

    /// Blocks changed and the changes went out to the clients. A Java client lights its
    /// world itself, and to a client without the Flint mod a glowing plugin block is a
    /// note block, which gives no light. So that client never lights the block, and it
    /// takes the block's light away again when it works out the light around a change
    /// close by: its light engine removes every level that is fainter than the light
    /// passing through and that no source it knows of explains. Whenever such a block
    /// appears or a block changes close enough to it for that, the server's own light
    /// for the block's surroundings goes out again (`Event::BlockLight`, which Java
    /// connections pass on; Bedrock clients know the block and its light).
    ///
    /// (The same goes for a block that is shown as a lantern and gives less light than one: the
    /// client lights it anew whenever the light around it goes out.)
    ///
    /// A change at Manhattan distance `d` can wipe a light of level `l` only when
    /// `l <= 15 - d`, so this reads up to 14 blocks around a change. It changes nothing
    /// in the world, and costs nothing when there is no such block.
    pub(super) fn plugin_glow_keep(&mut self, changed: &[[i32; 3]]) {
        self.plugin_glow_keep_near(changed.iter().map(|&p| (p, p)));
    }

    /// The same for boxes of blocks that changed, given by their lowest and highest corners.
    pub(super) fn plugin_glow_keep_near(&mut self, changed: impl Iterator<Item = ([i32; 3], [i32; 3])>) {
        let Some(faintest) = crate::data::java_blocks::faintest_glow() else { return };
        let reach = 15 - faintest as i32;
        // What each chunk section in reach holds, looked up once.
        let mut sections: BTreeMap<[i32; 3], Vec<Glow>> = BTreeMap::new();
        // The chunks to send light for, with the lowest and the highest block height.
        let mut send: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::new();
        for (lo, hi) in changed {
            for sx in (lo[0] - reach) >> 4..=(hi[0] + reach) >> 4 {
                for sy in (lo[1] - reach) >> 4..=(hi[1] + reach) >> 4 {
                    for sz in (lo[2] - reach) >> 4..=(hi[2] + reach) >> 4 {
                        let glows = sections.entry([sx, sy, sz]).or_insert_with(|| section_glows(&self.world, sx, sy, sz));
                        for g in glows.iter() {
                            let d: i32 = (0..3).map(|a| (g.lo[a] - hi[a]).max(lo[a] - g.hi[a]).max(0)).sum();
                            if d > 15 - g.faintest {
                                continue;
                            }
                            // Light of level l reaches l - 1 blocks from its source.
                            let far = g.brightest - 1;
                            let (lo, hi) = (g.lo[1] - far, g.hi[1] + far);
                            for cx in (g.lo[0] - far) >> 4..=(g.hi[0] + far) >> 4 {
                                for cz in (g.lo[2] - far) >> 4..=(g.hi[2] + far) >> 4 {
                                    let e = send.entry((cx, cz)).or_insert((lo, hi));
                                    *e = (e.0.min(lo), e.1.max(hi));
                                }
                            }
                        }
                    }
                }
            }
        }
        if !send.is_empty() {
            self.broadcast(Event::BlockLight(send.into_iter().map(|((x, z), (lo, hi))| (ChunkPos { x, z }, lo, hi)).collect()));
        }
    }

    // ---------- forms, boss bars, sidebars ----------

    /// A player's game answered form `number`. The answer is read against the form they
    /// have open; anything else (an old form, a button the form does not have) is dropped.
    pub(super) fn plugin_form_answer(&mut self, id: i32, number: u32, raw: form::Raw) {
        if self.server_menu_paged(id, number, &raw) {
            return;
        }
        let Some(open) = self.plugins.screens.forms.get(&id) else {
            // (It may be one from before a live update, which nobody knows any more. One that is drawn goes only when it is told
            // to, and no other can be open.)
            if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java) {
                self.plugins.screens.drawn.insert(id);
            }
            return self.drawn_form_over(id);
        };
        if open.number != number {
            return;
        }
        let Some(answer) = open.form.answer(number, &raw) else { return };
        let open = self.plugins.screens.forms.remove(&id).unwrap();
        if open.plugin == dialogs::DIALOG {
            return self.dialog_answered(id, Some(answer).filter(|_| !raw.is_closed()));
        }
        self.plugin_form_answered(id, &open.plugin, number, api_answer(answer));
    }

    /// Tell the plugin that showed a form what the player answered.
    fn plugin_form_answered(&mut self, id: i32, plugin: &str, number: u32, answer: pl::FormResponse) {
        if plugin == replays::MENU {
            return self.button_pressed(id, &answer);
        }
        if plugin == plugin_config::MENU {
            return self.config_answered(id, answer);
        }
        if plugin == plugin_menu::MENU {
            return self.menu_answered(id, answer);
        }
        if plugin == plugin_server_menu::MENU {
            return self.server_menu_answered(id, &answer);
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::FormAnswer(id, plugin.to_string(), number, answer));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_form_response(h, plugin, &p, number, &answer));
        // What a plugin draws stays on the screen until something else comes in its place.
        self.drawn_form_over(id);
    }

    /// Take the drawn screen away that a player answered, if nothing else was shown since.
    fn drawn_form_over(&mut self, id: i32) {
        if !self.plugins.screens.forms.contains_key(&id)
            && self.plugins.screens.drawn.remove(&id)
            && let Some(p) = self.players.get(&id)
        {
            p.send(Event::CloseForm);
        }
    }

    /// Put a form on a player's screen. Its number.
    pub(super) fn open_form(&mut self, plugin: &str, id: i32, form: Arc<form::Form>) -> u32 {
        // A Bedrock game shows no form while a chest or menu is open: it says it is busy
        // until that closes. Java shows the form over it.
        if self.players.get(&id).is_some_and(|p| p.snap.edition == crate::game::Edition::Bedrock) {
            self.close_screen(id, true);
        }
        // One form at a time: the one before is closed, and answered so.
        self.plugin_form_close(id, None);
        self.plugins.dialogs.open.remove(&id);
        self.plugins.screens.next += 1;
        let number = self.plugins.screens.next;
        self.plugins.screens.drawn.remove(&id);
        if let Some(p) = self.players.get(&id) {
            if form.is_drawn() && p.snap.edition == Edition::Java {
                self.plugins.screens.drawn.insert(id);
            }
            p.send(Event::Form { id: number, form: form.clone() });
        }
        self.plugins.screens.forms.insert(id, pl::OpenForm { number, plugin: plugin.to_string(), form });
        number
    }

    /// Close the form a player has open, if `plugin` showed it (None: whoever did). Its
    /// plugin hears `closed`.
    pub(super) fn plugin_form_close(&mut self, id: i32, plugin: Option<&str>) {
        if plugin == Some(dialogs::DIALOG) {
            self.plugins.dialogs.open.remove(&id);
        }
        if !self.plugins.screens.forms.get(&id).is_some_and(|f| plugin.is_none_or(|p| p == f.plugin)) {
            return;
        }
        let open = self.plugins.screens.forms.remove(&id).unwrap();
        self.plugins.screens.drawn.remove(&id);
        if let Some(p) = self.players.get(&id) {
            p.send(Event::CloseForm);
        }
        if [plugin_config::MENU, plugin_menu::MENU, plugin_server_menu::MENU, dialogs::DIALOG].contains(&&*open.plugin) {
            // (Nobody closed it: they are not to be led back to the page before.)
            return self.plugins.screens.no_pages(id);
        }
        self.plugin_form_answered(id, &open.plugin, open.number, api_answer(open.form.closed()));
    }

    /// The item menu on a player's screen right now: its number and the plugin that
    /// showed it. A menu is on screen while the player's screen is the one it opened.
    pub(super) fn plugin_menu(&self, id: i32) -> Option<(u32, &str)> {
        let open = self.plugins.screens.menus.get(&id)?;
        let p = self.players.get(&id)?;
        (p.menu.window == open.window && p.menu.kind != MenuKind::Inventory).then_some((open.number, open.plugin.as_str()))
    }

    /// A Java click on the open screen. True when it is one on the buttons of a plugin's item
    /// menu: nothing moves there, the click is told to the plugin, and the client's guess at
    /// what the click did is put right.
    pub(super) fn plugin_menu_click(&mut self, id: i32, slot: i16, button: u8, mode: u8) -> bool {
        let Some((number, plugin)) = self.plugin_menu(id).filter(|_| !self.plugin_shop(id)) else { return false };
        let plugin = plugin.to_string();
        let own = self.players.get(&id).map_or(0, |p| p.menu.kind.own_count());
        let button_hit = slot >= 0 && (slot as usize) < own && !self.open_slot(id, slot as usize);
        if self.plugin_menu_open(id) && (!button_hit || matches!(mode, inventory::mode::PICKUP_ALL | inventory::mode::QUICK_CRAFT)) {
            return false;
        }
        self.resync(id);
        let click = match (mode, button) {
            (inventory::mode::PICKUP, 0) => pl::MenuClick::Primary,
            (inventory::mode::PICKUP, _) => pl::MenuClick::Secondary,
            (inventory::mode::QUICK_MOVE, _) => pl::MenuClick::Shift,
            // The second half of a double click and the steps of a drag are no clicks
            // of their own.
            (inventory::mode::PICKUP_ALL | inventory::mode::QUICK_CRAFT, _) => return true,
            _ => pl::MenuClick::Other,
        };
        if slot >= 0 && (slot as usize) < own {
            self.plugin_menu_clicked(id, &plugin, number, slot as u32, click);
        }
        true
    }

    /// A Bedrock item stack request on the open screen. True when it is for the buttons of a
    /// plugin's item menu: the request is to be refused, and the slot it reached for is
    /// told to the plugin as a click.
    pub(super) fn plugin_menu_request(&mut self, id: i32, actions: &[inventory::StackAction]) -> bool {
        use inventory::{ReqSlot, StackAction};
        let Some((number, plugin)) = self.plugin_menu(id).filter(|_| !self.plugin_shop(id)) else { return false };
        let plugin = plugin.to_string();
        let Some(p) = self.players.get(&id) else { return true };
        let own = p.menu.kind.own_count();
        let of = |s: &ReqSlot| match s {
            ReqSlot::Menu(i) if (*i as usize) < own => Some(*i as usize),
            _ => None,
        };
        let hit = actions.iter().find_map(|a| match a {
            // Taking a stack onto the cursor is a click; half of it is a right click;
            // straight into the inventory is the quick move.
            StackAction::Move { count, from, to } => match (of(from), of(to)) {
                (Some(i), _) if matches!(to, ReqSlot::Cursor) => {
                    Some((i, if *count < p.menu.own[i].count { pl::MenuClick::Secondary } else { pl::MenuClick::Primary }))
                }
                (Some(i), _) => Some((i, pl::MenuClick::Shift)),
                (None, Some(i)) => Some((i, pl::MenuClick::Primary)),
                (None, None) => None,
            },
            StackAction::Swap { a, b } => of(a).or(of(b)).map(|i| (i, pl::MenuClick::Other)),
            StackAction::Drop { from, .. } | StackAction::Destroy { from, .. } | StackAction::Consume { from, .. } => {
                of(from).map(|i| (i, pl::MenuClick::Other))
            }
            _ => None,
        });
        if self.plugin_menu_open(id) {
            // What does not go where the game sent it goes where a shift-click on Java puts it.
            if let Some(from) = self.on_view(id, |v| v.quick_move_astray(actions)).flatten() {
                self.plugin_menu_use(id, |v| v.click(from as i16, 0, inventory::mode::QUICK_MOVE));
                return true;
            }
            // (A Bedrock chest can have more rows than the menu: nothing goes there.)
            let outside = |s: &ReqSlot| matches!(s, ReqSlot::Menu(i) if *i as usize >= own || !self.open_slot(id, *i as usize));
            let shut = actions.iter().any(|a| match a {
                StackAction::Move { from, to, .. } => outside(from) || outside(to),
                StackAction::Swap { a, b } => outside(a) || outside(b),
                StackAction::Drop { from, .. } | StackAction::Destroy { from, .. } | StackAction::Consume { from, .. } => outside(from),
                StackAction::BundleIn { from, bundle, .. } => outside(from) || outside(bundle),
                StackAction::BundleOut { bundle, to, .. } => outside(bundle) || outside(to),
                StackAction::Craft { .. } | StackAction::Work(_) => true,
                StackAction::Creative { .. } => false,
            });
            if !shut {
                return false;
            }
        }
        if let Some((slot, click)) = hit.filter(|(i, _)| !self.open_slot(id, *i)) {
            self.plugin_menu_clicked(id, &plugin, number, slot as u32, click);
        }
        true
    }

    fn plugin_menu_clicked(&mut self, id: i32, plugin: &str, number: u32, slot: u32, click: pl::MenuClick) {
        if self.plugins.busy() {
            return;
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_menu_click(h, plugin, &p, number, slot, click));
    }

    /// A player's screen is closing: if it is a plugin's item menu, its plugin hears.
    pub(super) fn plugin_menu_closing(&mut self, id: i32) {
        if self.plugins.screens.menus.is_empty() {
            return;
        }
        let on_screen = self.plugin_menu(id).is_some();
        let Some(open) = self.plugins.screens.menus.remove(&id) else { return };
        if on_screen {
            let items = self.menu_leaves(id, open.number, open.hand_over);
            self.plugin_menu_closed(id, &open.plugin, open.number, items, open.hand_over);
        }
    }

    /// `theirs`: the items are the plugin's now.
    fn plugin_menu_closed(&mut self, id: i32, plugin: &str, number: u32, items: Vec<pl::MenuItem>, theirs: bool) {
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::MenuClosed(id, plugin.to_string(), number, items, theirs));
        }
        self.offers_told(number);
        let Some(p) = self.api_player(id) else { return };
        let heard = self.with_plugins(|rt, h| rt.on_menu_close(h, plugin, &p, number, &items));
        if theirs && heard != Some(true) {
            self.menu_items_back(id, &items);
        }
    }

    /// Take everything plugins show off every screen (they are stopping or reloading).
    pub(super) fn plugin_screens_clear(&mut self) {
        pl::item_lines::gone(None);
        // Item menus first: closing a screen looks at who shows it.
        let menus: Vec<i32> = self.plugins.screens.menus.keys().copied().collect();
        for id in menus {
            if self.plugin_menu(id).is_some() {
                self.plugins.screens.menus.remove(&id);
                self.close_screen(id, true);
            }
        }
        let mut sc = std::mem::take(&mut self.plugins.screens);
        // (What operators have before them of `/plugins` itself is no plugin's.)
        let own = |f: &pl::OpenForm| [plugin_config::MENU, plugin_menu::MENU, dialogs::DIALOG].contains(&&*f.plugin);
        let (kept, forms) = std::mem::take(&mut sc.forms).into_iter().partition(|(_, f)| own(f));
        sc.forms = forms;
        self.plugins.screens.forms = kept;
        self.plugins.screens.settings = std::mem::take(&mut sc.settings);
        self.plugins.screens.settings_back = std::mem::take(&mut sc.settings_back);
        self.plugins.screens.menu = std::mem::take(&mut sc.menu);
        self.plugin_scenes_gone(&mut sc);
        for id in sc.forms.keys() {
            if let Some(p) = self.players.get(id) {
                p.send(Event::CloseForm);
            }
        }
        for (id, bars) in &sc.bars {
            if let Some(p) = self.players.get(id) {
                for (uuid, _) in bars.values() {
                    p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid: *uuid, op: BossOp::Remove })));
                }
            }
        }
        for id in sc.full_pictures.keys() {
            if let Some(p) = self.players.get(id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::FullPicture(None))));
            }
        }
        for id in sc.pictures.keys() {
            if let Some(p) = self.players.get(id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::Pictures(Vec::new()))));
            }
        }
        for id in sc.sidebars.keys() {
            self.sidebar_gone(*id);
        }
        for id in sc.fogs.keys() {
            if let Some(p) = self.players.get(id) {
                p.send(Event::Fogs([].into()));
            }
        }
        self.plugin_marks_gone(&sc.marks);
        self.plugins.screens.next = sc.next;
        self.plugin_players_clear();
    }

    /// A plugin's sidebar is no longer shown to this player: its objective goes, and the
    /// scoreboard's own sidebar is back if there is one.
    fn sidebar_gone(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        p.send(Event::Cmd(Arc::new(CmdEvent::Objective { name: SIDEBAR.into(), method: 1, display: Text::plain(""), hearts: false, format: None })));
        if !self.sees_stats(id) {
            self.own_sidebar_back(id);
        }
    }

    /// What was in the place of a player's sidebar is gone: a plugin's is there again, or else the
    /// scoreboard's own.
    pub(super) fn own_sidebar_back(&self, id: i32) {
        let plugins = self.plugins.screens.sidebars.contains_key(&id).then(|| SIDEBAR.to_string());
        if let Some(p) = self.players.get(&id)
            && let Some(name) = plugins.or_else(|| self.cmd.scores.slots()[1].clone())
        {
            p.send(Event::Cmd(Arc::new(CmdEvent::DisplayObjective { slot: 1, name })));
        }
    }

    // ---------- events ----------

    pub(super) fn plugin_join(&mut self, id: i32) {
        self.tell_of_plugin_troubles(id);
        if self.plugins.subscribed(Ev::Ready) && !self.plugins.unready.contains(&id) {
            self.plugins.unready.push(id);
        }
        if !self.plugins.subscribed(Ev::Join) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Join(id));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_join(h, &p));
    }

    /// Their game shows the world, as it says itself.
    pub(super) fn plugin_ready(&mut self, id: i32) {
        // (It says so after every journey and every death: the first time counts.)
        if let Some(i) = self.plugins.unready.iter().position(|p| *p == id) {
            self.plugins.unready.remove(i);
            if let Some(p) = self.api_player(id) {
                self.with_plugins(|rt, h| rt.on_ready(h, &p));
            }
        }
    }

    /// Java games that never say it are taken to be ready after a while, as the game itself does it. Who
    /// stayed connected while the server started anew has the world on their screen all along.
    fn plugin_ready_late(&mut self) {
        for id in self.plugins.unready.clone() {
            match self.players.get(&id) {
                Some(p) if p.carried_over && !p.told_anew || p.snap.edition == Edition::Java && p.spawn_protection == 0 => self.plugin_ready(id),
                Some(_) => {}
                None => self.plugins.unready.retain(|p| *p != id),
            }
        }
    }

    /// Before the player is removed, so plugins still find them online.
    pub(super) fn plugin_quit(&mut self, id: i32) {
        self.plugins_hear_of_quit(id);
        self.plugins.deeds.forget(id);
    }

    fn plugins_hear_of_quit(&mut self, id: i32) {
        self.plugins.skins.forget(id);
        self.plugins.dialogs.open.remove(&id);
        self.plugins.dialogs.chats.remove(&id);
        // What plugins had on this player's screen went with the connection.
        let sc = &mut self.plugins.screens;
        sc.scenes.remove(&id);
        sc.fades.remove(&id);
        sc.full_pictures.remove(&id);
        sc.held.remove(&id);
        sc.fogs.remove(&id);
        if !(sc.forms.is_empty() && sc.bars.is_empty() && sc.sidebars.is_empty() && sc.menus.is_empty() && sc.pictures.is_empty() && sc.items.is_empty() && sc.marks.is_empty()) {
            sc.menus.remove(&id);
            sc.forms.remove(&id);
            sc.drawn.remove(&id);
            sc.no_pages(id);
            sc.bars.remove(&id);
            sc.sidebars.remove(&id);
            sc.sidebars_below.remove(&id);
            sc.pictures.remove(&id);
            sc.items.remove(&id);
            sc.marks.remove(&id);
        }
        if !self.plugins.wants(Ev::Quit) || self.plugins.busy() {
            return;
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_quit(h, &p));
    }

    /// The chat message to send, and the line it is to stand in if a plugin has one (None: a plugin
    /// cancelled it).
    pub(super) fn plugin_chat(&mut self, id: i32, msg: String) -> Option<(String, Option<String>)> {
        if !self.plugins.wants(Ev::Chat) || self.plugins.busy() {
            return Some((msg, None));
        }
        let Some(p) = self.api_player(id) else { return Some((msg, None)) };
        let fallback = msg.clone();
        self.with_plugins(|rt, h| rt.on_chat(h, &p, msg)).unwrap_or(Some((fallback, None)))
    }

    /// A player is breaking a block: false when a plugin cancelled (they get it back).
    pub(super) fn plugin_block_break(&mut self, id: i32, pos: [i32; 3], state: u16) -> bool {
        if !self.plugins.wants(Ev::BlockBreak) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let block = state_string(state);
        let dim = self.dim();
        let asked_by = self.plugins.breaking_for.clone();
        let ok = self
            .with_plugins(|rt, h| {
                rt.on_block(Some(state));
                rt.on_block_break(h, &p, api_pos(pos, dim), &block, asked_by.as_deref())
            })
            .unwrap_or(true);
        // (Nobody was digging what a plugin wanted broken.)
        if !ok && asked_by.is_none() {
            if let Some(pl) = self.players.get_mut(&id) {
                (pl.dig, pl.late_dig) = (None, None);
            }
            broadcast_to(&self.players, Event::BreakProgress { by: id, x: pos[0], y: pos[1], z: pos[2], stage: -1, ticks: 0 });
            self.restore_blocks(id, &[pos]);
        }
        ok
    }

    /// A player is placing `state` at `pos`, against side `face` of the clicked block, from
    /// inventory slot `slot`: false when a plugin cancelled (their client gets the blocks
    /// and the item back).
    pub(super) fn plugin_block_place(&mut self, id: i32, pos: [i32; 3], state: u16, face: u8, slot: usize) -> bool {
        if !self.plugins.wants(Ev::BlockPlace) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let block = state_string(state);
        let dim = self.dim();
        let ok = self.with_plugins(|rt, h| rt.on_block_place(h, &p, api_pos(pos, dim), &block, api_direction(face))).unwrap_or(true);
        if !ok {
            self.restore_blocks(id, &Self::around(pos));
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << slot;
            }
        }
        ok
    }

    /// A player hits a block: false when a plugin cancelled (nothing comes of it).
    pub(super) fn plugin_block_hit(&mut self, id: i32, pos: [i32; 3], state: u16, face: u8) -> bool {
        if !self.plugins.wants(Ev::BlockHit) || self.plugins.busy() {
            return true;
        }
        let Some(player) = self.api_player(id) else { return true };
        let (at, block) = (api_pos(pos, self.dim()), state_string(state));
        let ok = self
            .with_plugins(|rt, h| {
                rt.on_block(Some(state));
                rt.on_block_hit(h, &player, at, &block, api_direction(face))
            })
            .unwrap_or(true);
        if !ok {
            // (In creative mode the game has broken it already.)
            self.restore_blocks(id, &[pos]);
        }
        ok
    }

    /// Which block, side and point on it the click being handled is on (None: it is done).
    pub(super) fn plugin_clicked(&mut self, on: Option<([i32; 3], u8, [f32; 3])>) {
        let dim = self.dim();
        self.plugins.aimed = false;
        self.plugins.clicked = on.filter(|c| c.1 <= 5).map(|(pos, face, [x, y, z])| pl::BlockClick {
            pos: api_pos(pos, dim),
            face: api_direction(face),
            at: pl::Vec3 { x: x as f64, y: y as f64, z: z as f64 },
        });
    }

    /// A right-click with `hand`, on `block` or in the air: false when a plugin cancelled.
    pub(super) fn plugin_interact(&mut self, id: i32, hand: u8, block: Option<[i32; 3]>) -> bool {
        if !self.plugins.wants(Ev::Interact) || self.plugins.busy() {
            return true;
        }
        let Some(p) = self.players.get(&id) else { return true };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let item = api_stack(&p.inv.slots[slot]);
        let player = self.to_api(p);
        let dim = self.dim();
        let state = block.map(|[x, y, z]| self.world.get_block(x, y, z));
        let ok = self
            .with_plugins(|rt, host| {
                rt.on_block(state);
                rt.on_interact(host, &player, api_hand(hand), item.as_ref(), block.map(|b| api_pos(b, dim)))
            })
            .unwrap_or(true);
        if !ok {
            self.click.refused = true;
            if let Some(b) = block {
                self.restore_blocks(id, &Self::around(b));
            }
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << slot;
            }
        }
        ok
    }

    /// An item is used in the air: false when a plugin cancelled. While that is handled plugins may
    /// ask where a bucket, a boat and whatever else looks for its own place will act.
    pub(super) fn plugin_item_used(&mut self, id: i32, hand: u8) -> bool {
        if !(self.plugins.wants(Ev::Interact) || self.plugins.wants(Ev::BlockPlace)) || self.plugins.busy() {
            return true;
        }
        let aim = self.item_aims_at(id, hand);
        self.plugin_clicked(aim.map(|s| (s.pos, s.face, std::array::from_fn(|a| (s.at[a] - s.pos[a] as f64) as f32))));
        self.plugins.aimed = aim.is_some();
        let goes = self.plugin_interact(id, hand, None);
        if let Some(s) = aim.filter(|_| !goes) {
            // (Their game has poured it out already.)
            self.restore_blocks(id, &Self::around(s.pos));
        }
        goes
    }

    /// A player moved from `from` to `to`: false when a plugin cancelled (they go back).
    pub(super) fn plugin_move(&mut self, id: i32, from: Pos, to: Pos) -> bool {
        if self.plugins.busy() {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let dim = self.dim();
        let ok = self.with_plugins(|rt, h| rt.on_move(h, &p, api_loc(from, dim), api_loc(to, dim))).unwrap_or(true);
        if !ok {
            if let Some(p) = self.players.get_mut(&id) {
                p.melee.server_vel = [0.0; 3];
                p.send(Event::Teleport(from));
            }
        }
        ok
    }

    /// A player is about to be hurt: how much, after plugins had their say (None: a plugin
    /// cancelled).
    pub(super) fn plugin_damage(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>) -> Option<f32> {
        if !self.plugins.wants(Ev::Damage) || self.plugins.busy() {
            return Some(amount);
        }
        let Some(p) = self.api_player(id) else { return Some(amount) };
        let cause = kind.id();
        self.with_plugins(|rt, h| rt.on_damage(h, &p, amount, &cause, attacker)).unwrap_or(Some(amount))
    }

    /// A player's raised shield is about to stop `amount` of damage: false when a plugin has it
    /// go past.
    pub(super) fn plugin_shield_block(&mut self, id: i32, shield: &ItemStack, amount: f32, kind: DamageKind, attacker: Option<i32>) -> bool {
        if !self.plugins.wants(Ev::ShieldBlock) || self.plugins.busy() {
            return true;
        }
        let (Some(p), Some(item)) = (self.api_player(id), api_stack(shield)) else { return true };
        let cause = kind.id();
        self.with_plugins(|rt, h| rt.on_shield_block(h, &p, &item, amount, &cause, attacker)).unwrap_or(true)
    }

    /// A player reels in `stack`: what is on the hook after plugins had their say (None:
    /// nothing).
    pub(super) fn plugin_fish(&mut self, id: i32, at: [f64; 3], stack: ItemStack) -> Option<ItemStack> {
        if !self.plugins.wants(Ev::Fish) || self.plugins.busy() {
            return Some(stack);
        }
        let (Some(p), Some(item)) = (self.api_player(id), api_stack(&stack)) else { return Some(stack) };
        let at = self.bobber_loc(at);
        let Some(now) = self.with_plugins(|rt, h| rt.on_fish(h, &p, at, &item)) else { return Some(stack) };
        match now {
            pl::Catch::Keep => Some(stack),
            pl::Catch::Nothing => None,
            pl::Catch::Other(n) => match game_stack(&n) {
                Ok(s) => Some(s),
                Err(e) => {
                    log::warn!("a plugin put something impossible on a fishing hook: {e}");
                    Some(stack)
                }
            },
        }
    }

    /// How many ticks a player's bobber waits for a fish, after plugins had their say.
    pub(super) fn plugin_fish_wait(&mut self, id: i32, at: [f64; 3], ticks: i32) -> i32 {
        if ticks <= 0 || !self.plugins.wants(Ev::FishWait) || self.plugins.busy() {
            return ticks;
        }
        let Some(p) = self.api_player(id) else { return ticks };
        let at = self.bobber_loc(at);
        self.with_plugins(|rt, h| rt.on_fish_wait(h, &p, at, ticks as u32)).map_or(ticks, |t| t.min(i32::MAX as u32) as i32)
    }

    fn bobber_loc(&self, at: [f64; 3]) -> pl::Location {
        pl::Location { dimension: api_dim(self.dim()), x: snap(at[0]), y: snap(at[1]), z: snap(at[2]), yaw: 0.0, pitch: 0.0 }
    }

    pub(super) fn plugin_death(&mut self, id: i32, message: &str) {
        if !self.plugins.subscribed(Ev::Death) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Death(id, message.to_string()));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_death(h, &p, message));
    }

    pub(super) fn plugin_respawn(&mut self, id: i32) {
        if !self.plugins.subscribed(Ev::Respawn) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::Respawn(id));
        }
        let Some(p) = self.api_player(id) else { return };
        self.with_plugins(|rt, h| rt.on_respawn(h, &p));
    }

    /// Someone is logging in: the reason a plugin refuses them, if one does, and whether one has room
    /// for them on a full server.
    pub(super) fn plugin_login(&mut self, name: &str, uuid: Uuid, edition: Edition, ip: Option<std::net::IpAddr>) -> (Option<String>, bool) {
        if !self.plugins.wants(Ev::Login) {
            return (None, false);
        }
        let edition = match edition {
            Edition::Java => pl::Edition::Java,
            Edition::Bedrock => pl::Edition::Bedrock,
        };
        let (uuid, ip) = (uuid.to_string(), ip.map(|a| a.to_string()));
        self.with_plugins(|rt, h| rt.on_login(h, name, &uuid, edition, ip.as_deref())).unwrap_or_default()
    }

    /// The console or RCON is running a command: false when a plugin cancelled it.
    pub(super) fn plugin_console_command(&mut self, line: &str, remote: bool) -> bool {
        if !self.plugins.wants(Ev::ConsoleCommand) {
            return true;
        }
        let line = line.strip_prefix('/').unwrap_or(line);
        self.with_plugins(|rt, h| rt.on_console_command(h, line, remote)).unwrap_or(true)
    }

    /// A game rule is about to be another: false when a plugin will not have it.
    pub(super) fn plugin_game_rule(&mut self, name: &str, v: i32) -> bool {
        let was = self.rules.server(name);
        if !self.plugins.wants(Ev::GameRule) || was == v {
            return true;
        }
        let is_bool = crate::game::rules::find(name).is_some_and(|i| crate::game::rules::RULES[i].1);
        let show = |v: i32| if is_bool { (v != 0).to_string() } else { v.to_string() };
        let (now, was) = (show(v), show(was));
        self.with_plugins(|rt, h| rt.on_game_rule(h, name, &now, &was)).unwrap_or(true)
    }

    /// Which of these recipes a player may learn: all but the ones they know, unless plugins say otherwise.
    pub(super) fn may_learn(&mut self, id: i32, list: &[u16]) -> Vec<u16> {
        if !self.plugins.wants(Ev::RecipeUnlock) {
            return list.to_vec();
        }
        let r = recipe::recipes();
        let mut may = Vec::new();
        for &i in list {
            let Some(p) = self.players.get(&id) else { break };
            if r.get(i).kind.is_special() || p.book.known.contains(&i) || may.contains(&i) {
                continue;
            }
            let Some(p) = self.api_player(id) else { break };
            let key = crate::data::start_files::full(&r.get(i).key);
            if self.with_plugins(|rt, h| rt.on_recipe_unlock(h, &p, &key)).unwrap_or(true) {
                may.push(i);
            }
        }
        may
    }

    /// A player comes to know recipes, by what they have or make.
    pub(super) fn learn_recipes(&mut self, id: i32, list: &[u16]) {
        let list = self.may_learn(id, list);
        let Some(p) = self.players.get_mut(&id) else { return };
        let new = p.book.add(&list);
        self.recipe_book_changed(id, new, true);
    }

    /// A player is running a command: false when a plugin cancelled it.
    pub(super) fn plugin_player_command(&mut self, id: i32, line: &str) -> bool {
        if !self.plugins.wants(Ev::PlayerCommand) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let line = line.strip_prefix('/').unwrap_or(line);
        self.with_plugins(|rt, h| rt.on_player_command(h, &p, line)).unwrap_or(true)
    }

    /// A player right-clicked an entity: false when a plugin cancelled.
    pub(super) fn plugin_interact_entity(&mut self, id: i32, target: i32, hand: u8) -> bool {
        if !self.plugins.wants(Ev::InteractEntity) {
            return true;
        }
        let (Some(p), Some(e)) = (self.api_player(id), self.api_entity(target)) else { return true };
        let ok = self.with_plugins(|rt, h| rt.on_interact_entity(h, &p, &e, api_hand(hand))).unwrap_or(true);
        if !ok {
            self.click.refused = true;
            // Their client may have used up the item it clicked with.
            if let Some(p) = self.players.get_mut(&id) {
                let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
                p.inv.dirty |= 1u64 << slot;
            }
        }
        ok
    }

    /// A player starts or stops sneaking (called before the game notes it).
    pub(super) fn plugin_sneak(&mut self, id: i32, sneaking: bool) {
        if !self.plugins.wants(Ev::ToggleSneak) {
            return;
        }
        let Some(p) = self.players.get(&id).filter(|p| p.env.sneaking != sneaking) else { return };
        let p = pl::Player { sneaking, ..self.to_api(p) };
        self.with_plugins(|rt, h| rt.on_toggle_sneak(h, &p, sneaking));
    }

    /// A player pressed the swap-hands key: false when a plugin cancelled.
    pub(super) fn plugin_swap_hands(&mut self, id: i32) -> bool {
        if !self.plugins.wants(Ev::SwapHands) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        let ok = self.with_plugins(|rt, h| rt.on_swap_hands(h, &p)).unwrap_or(true);
        if !ok {
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << p.inv.selected | 1u64 << inventory::OFFHAND;
            }
        }
        ok
    }

    /// A Bedrock player does an emote: false when a plugin cancelled.
    pub(super) fn plugin_emote(&mut self, id: i32, emote: &str) -> bool {
        if !self.plugins.wants(Ev::Emote) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_emote(h, &p, emote)).unwrap_or(true)
    }

    /// A player is throwing `stack` out of their inventory. The stack to throw: all of it,
    /// or, when a plugin cancelled, only what no longer fits back in (None: nothing).
    pub(super) fn plugin_drop_item(&mut self, id: i32, stack: ItemStack, scatter: bool) -> Option<ItemStack> {
        if scatter || !self.plugins.wants(Ev::DropItem) {
            return Some(stack);
        }
        let (Some(p), Some(item)) = (self.api_player(id), api_stack(&stack)) else { return Some(stack) };
        if self.with_plugins(|rt, h| rt.on_drop_item(h, &p, &item)).unwrap_or(true) {
            return Some(stack);
        }
        // Back into the hand that it came from, if nothing is left in it.
        let inv = &mut self.players.get_mut(&id)?.inv;
        if inv.held().is_empty() {
            inv.set(inv.selected, stack);
            return None;
        }
        let rest = inv.add(stack);
        (!rest.is_empty()).then_some(rest)
    }

    /// The (player, item entity) pairs plugins will not let be picked up this tick (of all players, or of one).
    pub(super) fn plugin_pickups(&mut self, only: Option<i32>) -> Vec<(i32, i32)> {
        if !self.plugins.wants(Ev::PickupItem) {
            return Vec::new();
        }
        let mut asked: Vec<(i32, i32, pl::ItemStack)> = Vec::new();
        for id in self.takers(only) {
            let Some(p) = self.players.get(&id) else { continue };
            let reach = p.bb().inflate(1.0, 0.5, 1.0);
            for e in self.entities.near(&reach) {
                let Body::Item { stack, pickup_delay: 0 } = &e.body else { continue };
                if e.owner().is_none_or(|o| o == p.snap.uuid) && p.inv.can_take(stack) {
                    if let Some(item) = api_stack(stack) {
                        asked.push((p.snap.id, e.listed.id, item));
                    }
                }
            }
        }
        let mut denied = Vec::new();
        for (pid, eid, item) in asked {
            let Some(p) = self.api_player(pid) else { continue };
            if !self.with_plugins(|rt, h| rt.on_pickup_item(h, &p, &item, eid)).unwrap_or(true) {
                denied.push((pid, eid));
            }
        }
        denied
    }

    /// A player finished eating or drinking: false when a plugin cancelled (they keep it).
    pub(super) fn plugin_consume(&mut self, id: i32) -> bool {
        if !self.plugins.wants(Ev::Consume) {
            return true;
        }
        let Some(pl) = self.players.get(&id) else { return true };
        let Some(u) = &pl.using else { return true };
        let slot = if u.hand == 0 { pl.inv.selected } else { inventory::OFFHAND };
        let Some(item) = api_stack(&pl.inv.slots[slot]) else { return true };
        let p = self.to_api(pl);
        if self.with_plugins(|rt, h| rt.on_consume(h, &p, &item)).unwrap_or(true) {
            return true;
        }
        if let Some(pl) = self.players.get_mut(&id) {
            pl.using = None;
            // Their client ate it already: the item and the hunger bar go out again.
            pl.inv.dirty |= 1u64 << slot;
            pl.health_dirty = true;
        }
        self.broadcast(Event::Using { id, hand: None });
        false
    }

    /// A player's game mode is changing: false when a plugin cancelled.
    pub(in crate::game::sim) fn plugin_game_mode(&mut self, id: i32, g: u8) -> bool {
        if !self.plugins.wants(Ev::GameModeChange) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_game_mode_change(h, &p, api_mode(g))).unwrap_or(true)
    }

    /// A player arrived in another dimension.
    pub(super) fn plugin_change_dimension(&mut self, id: i32, from: Dim) {
        if !self.plugins.subscribed(Ev::ChangeDimension) {
            return;
        }
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::ChangeDimension(id, api_dim(from)));
        }
        self.plugin_changed_dimension(id, api_dim(from));
    }

    fn plugin_changed_dimension(&mut self, id: i32, from: pl::Dimension) {
        if let Some(p) = self.api_player(id) {
            self.with_plugins(|rt, h| rt.on_change_dimension(h, &p, from));
        }
    }

    // ---------- entities ----------

    /// A mob (or projectile, or anything else in the mob store) just entered the world:
    /// a plugin may take it out again. Mobs loaded from disk are not news.
    pub(super) fn plugin_mob_spawn(&mut self, id: i32) {
        if !self.plugins.wants(Ev::EntitySpawn) {
            return;
        }
        if self.asks_of_new_later()
            && let Some(m) = self.mobs.list.get_mut(&id).filter(|m| comes_by_itself(m))
        {
            m.unheard = true;
            self.mobs.unheard.push(id);
            return;
        }
        if self.mobs.list.get(&id).is_some_and(|m| !matches!(m.spawn_reason, SpawnReason::Load | SpawnReason::Dimension)) {
            self.plugin_mob_there(id);
        }
    }

    fn plugin_mob_there(&mut self, id: i32) {
        let Some(e) = self.api_entity(id) else { return };
        if !self.with_plugins(|rt, h| rt.on_entity_spawn(h, &e)).unwrap_or(true)
            && let Some(m) = self.mobs.list.get_mut(&id)
        {
            m.removed = true;
        }
    }

    /// Whether plugins hear of what is new in the world at the end of the tick, all at once, and not in the
    /// middle of it: the parts of the world that tick side by side would have to wait for each other for
    /// every zombie.
    pub(super) fn asks_of_new_later(&self) -> bool {
        (self.apart.is_some() || self.looks.in_level) && !self.plugins.busy()
    }

    /// The levels have had their ticks: plugins hear of the mobs, items and orbs that came in them. What
    /// they let in is shown from now on, the rest was never there for anybody.
    pub(super) fn ask_of_new(&mut self) {
        let nothing = |m: &super::mobs::Mobs| m.unheard.is_empty() && m.changed.is_empty() && m.came_and_went.is_empty();
        if nothing(&self.mobs) && self.others_stored().all(|(_, l)| nothing(&l.mobs)) {
            return;
        }
        let (mut new, mut changed, mut chunks) = (Vec::new(), Vec::new(), Vec::new());
        for d in self.open_levels() {
            self.in_each_area(d, |s| {
                new.append(&mut s.mobs.unheard);
                changed.append(&mut s.mobs.changed);
                chunks.append(&mut s.mobs.came_and_went);
            });
        }
        self.tell_of_chunks(&chunks);
        if !changed.is_empty() {
            self.with_plugins(|rt, h| {
                for c in &changed {
                    rt.block_changed(h, c, api_pos(c.at, c.dim), &state_string(c.old), &state_string(c.new));
                }
            });
        }
        for id in new {
            // (Some are gone again, or are part of another stack.)
            if !self.goes_to(id) {
                continue;
            }
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.unheard = false;
                self.plugin_mob_there(id);
                continue;
            }
            let Some(e) = self.entities.get_mut(&id) else { continue };
            e.unheard = false;
            let stays = self.plugin_entity_spawn(id);
            if !self.goes_to(id) {
                continue;
            }
            if stays {
                self.show_entity(id);
            } else {
                self.entities.remove(&id);
            }
        }
    }

    /// An item, experience orb or lit TNT is in the world's list but not yet shown to
    /// anyone: false when a plugin cancelled (the caller takes it out again). Falling
    /// blocks are not asked about (their block is already gone; `on-block-change` covers
    /// them).
    pub(super) fn plugin_entity_spawn(&mut self, id: i32) -> bool {
        if matches!(self.entities.get(&id).map(|e| &e.body), None | Some(Body::Falling(_))) {
            return true;
        }
        let Some(e) = self.api_entity(id) else { return true };
        self.with_plugins(|rt, h| rt.on_entity_spawn(h, &e)).unwrap_or(true)
    }

    /// A mob is about to be hurt: how much, after plugins had their say (None: a plugin
    /// cancelled).
    pub(super) fn plugin_entity_damage(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>) -> Option<f32> {
        if !self.plugins.wants(Ev::EntityDamage) {
            return Some(amount);
        }
        let Some(e) = self.api_entity(id) else { return Some(amount) };
        let cause = kind.id();
        self.with_plugins(|rt, h| rt.on_entity_damage(h, &e, amount, &cause, attacker)).unwrap_or(Some(amount))
    }

    /// A mob's death animation starts (entity event 3, which other entities use for
    /// other things: only a mob that was hurt to death counts).
    pub(super) fn plugin_entity_death(&mut self, id: i32) {
        if !self.plugins.subscribed(Ev::EntityDeath) {
            return;
        }
        let Some(m) = self.mobs.list.get(&id).filter(|m| m.health <= 0.0 && m.last_damage.is_some()) else { return };
        let killer = m.last_damage.as_ref().and_then(|d| d.attacker).or(m.last_hurt_by_mob);
        let Some(e) = self.api_entity(id) else { return };
        if self.plugins.busy() {
            return self.plugins.queue.push(Queued::EntityDeath(Box::new(e), killer));
        }
        self.plugin_entity_dead(&e, killer);
    }

    fn plugin_entity_dead(&mut self, e: &pl::Entity, killer: Option<i32>) {
        self.with_plugins(|rt, h| rt.on_entity_death(h, e, killer));
    }

    // ---------- the world ----------

    /// Something is about to explode. None: a plugin cancelled it; otherwise how it
    /// treats blocks and whether it starts fires (a plugin may have it keep the blocks).
    pub(super) fn plugin_explode(
        &mut self,
        center: [f64; 3],
        power: f32,
        source: Option<i32>,
        interaction: Interaction,
        fire: bool,
    ) -> Option<(Interaction, bool)> {
        if !self.plugins.wants(Ev::Explode) {
            return Some((interaction, fire));
        }
        let at = pl::Location { dimension: api_dim(self.dim()), x: center[0], y: center[1], z: center[2], yaw: 0.0, pitch: 0.0 };
        // Primed TNT is gone by the time it explodes: `plugin_fuse_out` kept what it was.
        let gone = self.plugins.exploding.take();
        let source = source.and_then(|id| self.api_entity(id).or_else(|| gone.filter(|e| e.id == id).map(|e| *e)));
        match self.with_plugins(|rt, h| rt.on_explode(h, at, power, source.as_ref())).unwrap_or(Blast::Allow) {
            Blast::Allow => Some((interaction, fire)),
            Blast::KeepBlocks => Some((Interaction::None, false)),
            Blast::Cancel => None,
        }
    }

    /// An entity that removes itself just before it explodes (primed TNT): remember what
    /// it was, for `on-explode`.
    pub(super) fn plugin_fuse_out(&mut self, id: i32) {
        if self.plugins.wants(Ev::Explode) {
            self.plugins.exploding = self.api_entity(id).map(Box::new);
        }
    }

    /// The blocks an explosion is about to break: plugins are asked about each one, and
    /// those they keep are left out. While the explosion then breaks the rest, the cause
    /// is `Explosion`, which `plugin_block_change` takes as already asked; the caller
    /// puts back the cause returned here when it is done.
    pub(super) fn plugin_blast_blocks<'a>(&mut self, blocks: &'a [[i32; 3]]) -> (Cow<'a, [[i32; 3]]>, Option<BlockCause>) {
        let was = self.plugins.cause;
        if !self.plugins.wants(Ev::BlockChange) {
            return (Cow::Borrowed(blocks), was);
        }
        let dim = self.dim();
        let heard: Vec<(Change, bool, bool)> =
            blocks.iter().map(|&p| (p, self.bs(p))).filter(|(_, s)| !registry().info(*s).has(flag::AIR)).filter_map(|(p, s)| self.heard_change(p, s, 0, BlockCause::Explosion)).collect();
        let asked: Vec<(Change, String)> = heard.iter().filter(|h| h.1).map(|h| (h.0, state_string(h.0.old))).collect();
        let kept: HashSet<[i32; 3]> = (!asked.is_empty())
            .then(|| self.with_plugins(|rt, h| {
                asked.iter().filter(|(c, old)| !rt.on_block_change(h, Some(c), api_pos(c.at, dim), old, "minecraft:air", BlockCause::Explosion)).map(|(c, _)| c.at).collect()
            }))
            .flatten()
            .unwrap_or_default();
        if !self.plugins.busy() {
            self.mobs.changed.extend(heard.iter().filter(|(c, _, told)| *told && !kept.contains(&c.at)).map(|h| h.0));
        }
        self.plugins.cause = Some(BlockCause::Explosion);
        if kept.is_empty() {
            return (Cow::Borrowed(blocks), was);
        }
        (Cow::Owned(blocks.iter().copied().filter(|p| !kept.contains(p)).collect()), was)
    }

    /// A block that is about to change, if some plugin hears of it.
    /// (Also whether it is asked, and whether one is told of it afterwards.)
    #[inline]
    fn heard_change(&self, at: [i32; 3], old: u16, new: u16, cause: BlockCause) -> Option<(Change, bool, bool)> {
        let c = Change { dim: self.dim(), at, old, new, cause };
        let (asks, told) = self.plugins.hear_changes()?.hears(&c);
        (asks || told).then_some((c, asks, told))
    }

    /// The block at `p` is about to become `new` (the one place every block change goes
    /// through): false when a plugin keeps it as it is.
    pub(super) fn plugin_block_change(&mut self, p: [i32; 3], new: u16) -> bool {
        if self.plugins.approved.take() == Some(p) {
            return true;
        }
        let cause = self.plugins.cause.unwrap_or(BlockCause::Other);
        if cause == BlockCause::Explosion {
            return true;
        }
        let old = self.world.get_block(p[0], p[1], p[2]);
        if old == new {
            return true;
        }
        let Some(heard) = self.heard_change(p, old, new, cause) else { return true };
        // (Plugins hear of it when it is its turn.)
        if self.beyond_thought() {
            return false;
        }
        self.ask_of_change(heard)
    }

    /// Whether a change may happen that plugins hear of. If so, those who only want to know it are told at
    /// the end of the tick.
    fn ask_of_change(&mut self, (c, asks, told): (Change, bool, bool)) -> bool {
        // (What a plugin does itself no plugin hears of.)
        if self.plugins.busy() {
            return true;
        }
        if asks {
            let (pos, old, new) = (api_pos(c.at, c.dim), state_string(c.old), state_string(c.new));
            let ok = self.with_plugins(|rt, h| rt.on_block_change(h, Some(&c), pos, &old, &new, c.cause)).unwrap_or(true);
            if !ok && cancellable(c.cause) {
                return false;
            }
        }
        if told {
            self.mobs.changed.push(c);
        }
        true
    }

    /// The block at `p` is about to be destroyed by the world (its drops come first):
    /// false when a plugin keeps it. The change itself is then not asked about again.
    pub(super) fn plugin_block_destroy(&mut self, p: [i32; 3], state: u16) -> bool {
        let cause = self.plugins.cause.unwrap_or(BlockCause::Other);
        if cause == BlockCause::Explosion {
            return true;
        }
        let new = crate::game::fluid::legacy_block(state);
        let Some(heard) = self.heard_change(p, state, new, cause) else { return true };
        let ok = self.ask_of_change(heard);
        if ok {
            self.plugins.approved = Some(p);
        }
        ok
    }

    // ---------- redstone at plugin blocks ----------

    /// The strongest power a block gets, at any of its places.
    fn power_at_block(&self, p: [i32; 3]) -> u8 {
        if crate::data::places::of(self.bs(p)).is_none() {
            return self.best_neighbor_signal(p).clamp(0, 15) as u8;
        }
        self.all_places(p).into_iter().map(|at| self.best_neighbor_signal(at).clamp(0, 15) as u8).max().unwrap_or(0)
    }

    /// Something next to a plugin block changed (vanilla `neighborChanged`): when the
    /// redstone it receives is not what it last heard, the plugins hear of it.
    pub(super) fn plugin_block_neighbor_changed(&mut self, state: u16, p: [i32; 3]) {
        if !self.plugins.subscribed(Ev::Redstone) {
            return;
        }
        let (power, p) = (self.power_at_block(p), self.first_place(p));
        let state = if crate::data::places::is_other(state) { self.bs(p) } else { state };
        let key = (self.dim(), p);
        let was = self.plugins.redstone.heard.get(&key).copied().unwrap_or(0);
        if power == was {
            return;
        }
        if power == 0 {
            self.plugins.redstone.heard.remove(&key);
        } else {
            self.plugins.redstone.heard.insert(key, power);
        }
        if self.plugins.busy() {
            // A plugin's own call: it hears of it once it is done. (What it does then may
            // reach the next block, so each waits for the next turn, or a ring of them would
            // never end.)
            let dim = self.dim();
            if !self.plugins.news.iter().any(|n| matches!(n, pl::News::Redstone { dim: d, pos, .. } if (*d, *pos) == key)) {
                self.plugins.news.push(pl::News::Redstone { dim, pos: p, was });
            }
            return;
        }
        let (pos, block) = (api_pos(p, self.dim()), state_string(state));
        self.with_plugins(|rt, h| rt.on_redstone(h, pos, &block, power, was));
    }

    /// The signal at a plugin's block changed by a call of a plugin: if it is still another than
    /// `was`, they hear of it now.
    pub(super) fn plugin_redstone_told(&mut self, dim: Dim, p: [i32; 3], was: u8) {
        let power = self.plugins.redstone.heard.get(&(dim, p)).copied().unwrap_or(0);
        let state = self.in_dim(dim, |s| s.bs(p));
        if power == was || content::get().is_none_or(|c| c.block_at(state).is_none()) {
            return;
        }
        let (pos, block) = (api_pos(p, dim), state_string(state));
        self.with_plugins(|rt, h| rt.on_redstone(h, pos, &block, power, was));
    }

    /// The block at `p` became another block: what a plugin block there heard and gave
    /// goes with it.
    pub(super) fn plugin_redstone_replaced(&mut self, p: [i32; 3]) {
        let key = (self.dim(), p);
        self.plugins.redstone.heard.remove(&key);
        self.plugins.redstone.given.remove(&key);
        // As when a repeater goes: what it powered through the block in front hears of it.
        for (d, _) in self.plugins.redstone.sides.remove(&key).iter().flatten().enumerate().filter(|(_, power)| **power > 0) {
            let next = super::update::rel(p, d as u8);
            self.update_neighbors_at(next, crate::game::kind::block(self.bs(next)));
        }
    }

    /// `isSignalSource` for a plugin block: one its plugin said gives off redstone.
    pub(super) fn plugin_emits(state: u16) -> bool {
        crate::plugin::content::get().and_then(|c| c.block_at(state)).is_some_and(|b| b.emits_redstone)
    }

    /// `getSignal` of a plugin block that gives off redstone: what its plugin set for every
    /// side (as a block of redstone gives), or for the side facing the block that asks
    /// (`dir` points from that block to this one), whichever is stronger.
    pub(super) fn plugin_signal(&self, p: [i32; 3], dir: u8) -> i32 {
        let key = (self.dim(), p);
        let all = self.plugins.redstone.given.get(&key).copied().unwrap_or(0);
        let side = self.plugins.redstone.sides.get(&key).map_or(0, |s| s[super::update::opposite(dir) as usize]);
        all.max(side) as i32
    }

    /// `getDirectSignal` of a plugin block: what its plugin set for the one side facing the
    /// block that asks, strong as a repeater's output.
    pub(super) fn plugin_side_signal(&self, p: [i32; 3], dir: u8) -> i32 {
        self.plugins.redstone.sides.get(&(self.dim(), p)).map_or(0, |s| s[super::update::opposite(dir) as usize]) as i32
    }

    /// Run plugin timers that are due (every tick, also while nobody is online).
    pub(super) fn plugin_tick(&mut self) {
        self.plugins.count_tick();
        if self.plugins.dialogs.waiting() {
            self.dialogs_tick();
        }
        let pl = &self.plugins;
        if pl.running() && !(pl.copies.is_empty() && pl.doomed.is_empty() && pl.breaks.is_empty() && pl.arrived.is_empty()) {
            self.whole_for_plugins();
        }
        if self.plugins.queue.go_on() {
            self.with_plugins(|_, _| ());
        }
        if !self.plugins.copies.is_empty() {
            self.plugin_copies_tick();
        }
        // (First: a task that waits for a world to go finds its name free, however short.)
        if !self.plugins.doomed.is_empty() {
            self.plugin_worlds_go(&[]);
        }
        if !self.plugins.news.is_empty() {
            self.plugin_news();
        }
        self.plugin_counts_told();
        if self.plugins.folder_changed() {
            self.plugins_folder_changed();
        }
        self.config_changes();
        // (What a plugin had there goes with it.)
        if self.plugins.server_menu.changed() {
            self.server_menu_changed();
        }
        if self.tick % 20 == 0 {
            self.perms_end();
        }
        if self.plugins.perms_told.changed && self.tick % 100 == 0 {
            self.perms_kept();
        }
        self.plugin_follow_tick();
        if self.plugins.effects.any() {
            self.block_effects_tick();
        }
        if !self.plugins.unready.is_empty() {
            self.plugin_ready_late();
        }
        if self.plugins.returns.waits() {
            self.plugins_return();
        }
        if self.plugins.has_work() {
            self.with_plugins(|rt, h| rt.tick(h));
            if let Some((ready, asked)) = self.plugins.reload_ready() {
                self.plugins_made_ready(ready, asked);
            }
            if let Some((answer, by)) = self.plugins.fetched() {
                self.plugins_fetched(answer, by);
            }
            self.flush();
        }
        if !self.plugins.looks.is_empty() {
            self.plugins_looked_at();
        }
        if !self.plugins.breaks.is_empty() {
            self.plugin_breaks_tick();
        }
        if !self.plugins.playing.is_empty() {
            self.plugin_moves_tick();
        }
        if !self.plugins.spinning.is_empty() {
            self.spin_models();
        }
        if !self.plugins.cracks.is_empty() {
            self.machine_cracks_tick();
        }
        if !self.plugins.contents.is_empty() {
            self.plugin_contents_tick();
        }
        if !self.plugins.arrived.is_empty() {
            self.plugin_structures_tick();
        }
        if !self.plugins.awaited.is_empty() {
            self.plugin_chunks_tick();
        }
        if !self.plugins.nearer.is_empty() {
            self.plugin_zoom_tick();
        }
        if !self.plugins.shaking.is_empty() {
            self.plugin_shaking_tick();
        }
        if !self.plugins.renewals.is_empty() {
            self.plugin_renew_tick();
        }
        self.plugin_liquids_tick();
    }

    /// Players break the blocks plugins asked for (`break-block-as`), each like one they dug.
    /// What plugins ask for because of these waits for the next tick.
    fn plugin_breaks_tick(&mut self) {
        let back = self.dim();
        for b in std::mem::take(&mut self.plugins.breaks) {
            let there = self.players.get(&b.player).is_some_and(|p| p.snap.dim == b.dim && p.health > 0.0);
            if !there || !self.open_levels().contains(&b.dim) {
                continue;
            }
            if self.dim() != b.dim {
                self.enter(b.dim);
            }
            let [x, y, z] = b.pos;
            if registry().block_index(self.bs(b.pos)) != b.block {
                continue;
            }
            self.plugins.breaking_for = Some(b.plugin);
            self.destroy_block(b.player, x, y, z);
            self.plugins.breaking_for = None;
        }
        self.send_block_changes();
        self.flush();
        if self.dim() != back {
            self.enter(back);
        }
    }

    /// Turn the spinning plugin models a tick on. Java viewers are sent where a model will
    /// be a few ticks on and glide there (`models::glide_ticks`); Bedrock clients spin it
    /// themselves from its properties.
    fn spin_models(&mut self) {
        let back = self.place();
        let open = self.open_levels();
        let mut dims: Vec<Dim> = self.plugins.spinning.values().map(|s| s.dim).collect();
        dims.sort_unstable();
        dims.dedup();
        // Every model's angle comes from one clock, the world's age, so models spinning
        // alike stand alike however long each has spun (Create works out its parts'
        // angles the same way).
        let now = self.worlds.overworld.game_time();
        let mut left = std::mem::take(&mut self.plugins.spinning);
        for d in dims.into_iter().filter(|d| open.contains(d)) {
            // (A model has nothing to do with what else is there: areas stay as they are.)
            self.in_each_area(d, |sim| {
                let here: Vec<i32> = left.iter().filter(|(id, s)| s.dim == d && sim.mobs.list.contains_key(id)).map(|(id, _)| *id).collect();
                for id in here {
                    let Some(mut s) = left.remove(&id) else { continue };
                    let Some(look) = sim.mobs.list.get(&id).and_then(|e| model_look(e)).filter(|l| l.spin != 0.0) else { continue };
                    s.angle = models::clock_angle(look.spin, now);
                    if s.due == 0 {
                        let n = models::glide_ticks(look.spin);
                        if let Some(e) = sim.mobs.list.get_mut(&id) {
                            turn_model(e, &look, s.angle + look.spin * n as f32, n);
                        }
                        s.due = n;
                    }
                    s.due -= 1;
                    sim.plugins.spinning.insert(id, s);
                }
            });
        }
        if self.place() != back {
            self.go_back(back);
        }
    }

    /// Tell plugins which moving structures got to where they were sent.
    fn plugin_structures_tick(&mut self) {
        let back = self.dim();
        for (dim, id) in std::mem::take(&mut self.plugins.arrived) {
            if self.open_levels().contains(&dim) {
                self.enter(dim);
                // (Something else may have taken it away, or sent it on, by now.)
                let there = self.structure_mut(id).is_ok_and(|m| moving::of(m).is_some_and(|s| s.motion == Motion::Still));
                if there {
                    self.with_plugins(|rt, h| rt.on_structure_arrive(h, id));
                }
            }
        }
        self.flush();
        if self.dim() != back {
            self.enter(back);
        }
    }

    // ---------- items in plugin blocks ----------

    /// What a plugin block holds changed: the plugins hear of it at the end of the tick,
    /// once however often it changed. (Not of what they do to it themselves: they know.)
    pub(super) fn plugin_contents_changed(&mut self, p: [i32; 3]) {
        if self.plugins.wants(Ev::ContentsChange) {
            let d = self.dim();
            self.plugins.contents.insert((d, p));
        }
    }

    /// Plugin blocks with items in them in chunks of this level that came into play: the
    /// plugins hear of those too, so that what was at work goes on.
    pub(super) fn plugin_contents_found(&mut self, chunks: impl Iterator<Item = (i32, i32)>) {
        if !self.plugins.subscribed(Ev::ContentsChange) || !content::get().is_some_and(|c| c.any_holds()) {
            return;
        }
        let dim = self.dim();
        for (x, z) in chunks {
            let found = self.world.with_loaded_chunk(ChunkPos { x, z }, |c| {
                let be_pos = |be: &crate::nbt::Compound| Some([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32]);
                let ours = |be: &&crate::nbt::Compound| be.str("id").is_some_and(|id| crate::data::blocks::holds(id).is_some());
                c.block_entities.values().filter(ours).filter_map(|be| Some((be_pos(be)?, be.list("Items").is_some_and(|l| !l.is_empty())))).collect::<Vec<_>>()
            });
            for (p, items) in found.unwrap_or_default() {
                // (One in use may hold what is not in the chunk yet.)
                if items || self.containers.contains_key(&p) {
                    self.plugins.contents.insert((dim, p));
                }
            }
        }
    }

    fn plugin_contents_tick(&mut self) {
        let back = self.place();
        let open = self.open_levels();
        for (dim, p) in std::mem::take(&mut self.plugins.contents) {
            if !open.contains(&dim) {
                continue;
            }
            self.enter_around(dim, p, 1.0);
            if !self.world.is_loaded(ChunkPos::of_block(p[0], p[2])) {
                continue;
            }
            // (The block may be gone by now, with what it held.)
            let state = self.bs(p);
            if crate::data::blocks::holds(registry().block_of(state).name).is_none() {
                continue;
            }
            let (pos, block) = (api_pos(p, dim), state_string(state));
            self.with_plugins(|rt, h| rt.on_contents_change(h, pos, &block));
        }
        self.flush();
        if self.place() != back {
            self.go_back(back);
        }
    }

    // ---------- commands ----------

    /// Run `/plugins` or a plugin command. False when `line` is neither (or the player may
    /// not use it, which vanilla reports as an unknown command).
    pub(super) fn try_plugin_command(&mut self, who: Option<i32>, line: &str) -> bool {
        let line = line.strip_prefix('/').unwrap_or(line);
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else { return false };
        let args: Vec<String> = words.map(String::from).collect();
        let origin = who.map_or(Origin::Console, Origin::Player);
        if name == "plugins" && self.plugins.enabled {
            if self.plugins.busy() {
                // From inside a plugin call: the plugins can be looked at and switched after it.
                // (What is got from the network, and what plugins may do, is people's to say.)
                if matches!(args.first().map(String::as_str), Some("get" | "find" | "updates" | "update" | "back" | "remove" | "forbid" | "allow")) {
                    log::warn!("a plugin wanted to run \"/{line}\": plugins may not install or update plugins, or say what they may do");
                    return true;
                }
                if self.plugins.queue.takes_command() {
                    self.plugins.queue.push(Queued::Command(who, line.to_string()));
                }
                return true;
            }
            self.cmd_plugins(who, origin, &args);
            return true;
        }
        if name == "perm" && self.plugins.enabled {
            if who.is_some_and(|id| self.level_of(id) < 4) {
                return false;
            }
            self.cmd_perm(origin, &args);
            return true;
        }
        if name == "menu" && self.plugins.menu_any() && self.plugins.command(name).is_none() {
            if !self.plugins.busy() {
                self.cmd_server_menu(who, origin);
            } else if self.plugins.queue.takes_command() {
                self.plugins.queue.push(Queued::Command(who, line.to_string()));
            }
            return true;
        }
        let Some(cmd) = self.plugins.command(name) else { return false };
        // (One that says how it is written is read with the command tree, like the game's own.)
        if !cmd.forms.is_empty() || who.is_some_and(|id| !self.may_use_plugin_command(id, &cmd)) {
            return false;
        }
        if self.plugins.busy() {
            // Run from inside a plugin call: it runs once that call returns.
            match self.one_more_command(&cmd) {
                Ok(()) => self.plugins.queue.push(Queued::Command(who, line.to_string())),
                Err(why) => {
                    let src = who.map_or_else(|| Some(self.server_source(origin)), |id| self.player_source(id));
                    src.into_iter().for_each(|src| self.fail(&src, Text::plain(&why)));
                }
            }
            return true;
        }
        let src = who.map_or_else(|| Some(self.server_source(origin)), |id| self.player_source(id));
        let Some(src) = src else { return true };
        if let Err(e) = self.use_plugin_command(&cmd, &src, &args, Vec::new()) {
            self.fail(&src, e.into_msg());
        }
        true
    }

    /// Whether a player may use a plugin command (its permission, else its level).
    fn may_use_plugin_command(&self, id: i32, cmd: &pl::CommandInfo) -> bool {
        self.players.get(&id).is_some_and(|p| self.plugins.may_use(cmd, p.snap.uuid, self.cmd.admin.level(p.snap.uuid, &p.snap.name)))
    }

    /// The command tree a player gets (None: vanilla's): plugin commands they may use.
    pub(super) fn command_tree_for(&mut self, id: i32) -> Option<std::sync::Arc<crate::command::tree::Tree>> {
        let (uuid, level, edition) = self.players.get(&id).map(|p| (p.snap.uuid, self.cmd.admin.level(p.snap.uuid, &p.snap.name), p.snap.edition))?;
        let tree = self.plugins.tree_for(uuid, level);
        self.with_cross_save(tree, edition)
    }

    /// Java tab completion inside `/plugins`: where the last word starts (chars) and the
    /// candidates. None when `line` (no `/`) is not one.
    pub(super) fn plugin_suggestions(&mut self, id: i32, line: &str) -> Option<(u32, Vec<(String, Option<Text>)>)> {
        let (name, rest) = line.split_once(' ')?;
        let mut args: Vec<String> = rest.split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        if rest.is_empty() || rest.ends_with(' ') {
            args.push(String::new());
        }
        let last = args.last().cloned().unwrap_or_default();
        let start = (line.chars().count() - last.chars().count()) as u32;
        if name != "plugins" || !self.plugins.enabled {
            return None;
        }
        let mut list: Vec<String> = self.plugins_words(id, &args).into_iter().filter(|s| s.starts_with(&last)).collect();
        list.sort();
        list.dedup();
        Some((start, list.into_iter().map(|s| (s, None)).collect()))
    }
}

impl Sim {
    /// A plugin is about to look at everybody in a level, which can be done one area after the other
    /// (`in_turn`), or not. (In a tick others have theirs right now.)
    fn about_to_ask_of_all(&mut self, in_turn: bool) {
        if in_turn && self.apart.is_none() {
            self.look_over();
        } else {
            pl::Host::about_to_look(self);
        }
    }
}

/// What plugins may do, done the way the game's own commands do it.
impl pl::Host for Sim {
    fn did(&mut self, plugin: &str, what: pl::deeds::Deed, done: bool) {
        self.plugin_did(plugin, what, done);
    }

    fn about_to_look(&mut self) {
        self.stay_in(None);
        self.reach(None);
        self.whole_for_plugins();
    }
    fn about_to_ask(&mut self) {
        self.stay_in(None);
        self.reach(None);
    }
    fn about_to_meet(&mut self, player: i32) {
        self.stay_in(None);
        if self.apart.is_some() && self.players.get_near(&player).is_none() {
            self.reach(None);
        }
    }
    fn about_to_touch(&mut self, entity: i32) {
        self.stay_in(None);
        // (What is hitting something is in no list, wherever one looks. What it keeps is at hand.)
        if self.plugins.hitting.as_ref().is_some_and(|(id, _)| *id == entity) {
            return;
        }
        match (self.goes_to(entity), self.apart.is_some()) {
            // (Between two ticks it is nowhere if it was not found.)
            (true, false) => self.stay_in(Some(self.dim())),
            (false, true) => self.about_to_look(),
            _ => {}
        }
    }
    fn about_to_touch_both(&mut self, entity: i32, other: i32) {
        self.stay_in(None);
        if !(self.goes_to(entity) && self.stands_here(other)) {
            // (Also when one of them is gone: whoever is asked says so.)
            self.about_to_look();
        } else if self.apart.is_none() {
            self.stay_in(Some(self.dim()));
        }
    }
    fn about_to_move(&mut self, entity: i32, to: pl::Location) {
        self.stay_in(None);
        // (Players are told all kinds of things on a journey, and riders come along.)
        let alone = |s: &Sim| !s.players.contains_key(&entity) && s.riders(entity).is_empty();
        let (d, there) = (game_dim(to.dimension), [to.x, to.z]);
        let found = self.goes_to(entity);
        if self.apart.is_some() {
            if found && alone(self) && self.goes_between(d, there, there) {
                self.stay_in(Some(d));
                return;
            }
        } else if !found {
            // (It is nowhere any more, and nobody goes anywhere.)
            return;
        } else if !self.players.contains_key(&entity) && self.dim() == d {
            // (Between two ticks riders are no trouble, if they are where it is: `teleport` sees to those who are players.)
            let from = self.place();
            if self.goes_between(d, there, there) && self.place() == from {
                self.stay_in(Some(d));
                return;
            }
        }
        self.about_to_look();
    }
    fn about_to_look_around(&mut self, d: pl::Dimension, from: [f64; 2], to: [f64; 2]) {
        self.stay_in(None);
        let d = game_dim(d);
        if self.goes_between(d, from, to) {
            self.stay_in(Some(d));
        } else {
            self.about_to_look();
        }
    }
    fn about_to_select(&mut self, selector: &str, at: pl::Location) {
        match commands::select::only_between(selector, [Some(at.x), Some(at.y), Some(at.z)]) {
            Some((from, to)) => self.about_to_look_around(at.dimension, from, to),
            None => self.about_to_ask_of_all(commands::select::anywhere(selector)),
        }
    }
    fn about_to_run(&mut self, line: &str) {
        use commands::select::{Asks, asks};
        // (The server's own commands begin in the overworld: it is entered whatever comes next.)
        match asks(line) {
            Asks::Between(from, to) => self.about_to_look_around(pl::Dimension::Overworld, from, to),
            Asks::Near(from, to) => {
                self.stay_in(None);
                if self.goes_between(Dim::Overworld, from, to) {
                    self.stay_in(Some(Dim::Overworld));
                } else {
                    self.about_to_ask_of_all(true);
                }
            }
            Asks::OfAll => self.about_to_ask_of_all(true),
            Asks::Grant(name, advancement) if self.apart.is_none() && self.gives_to_one_only(advancement) => {
                self.stay_in(None);
                if let Some(id) = self.player_by_name(name) {
                    self.enter_player(id);
                    self.stay_in(Some(self.dim()));
                }
            }
            Asks::Grant(..) => self.about_to_look(),
            Asks::Whatever => self.about_to_look(),
        }
    }
    fn about_to_list(&mut self) {
        self.about_to_ask_of_all(true);
    }
    fn about_to_tell(&mut self, d: pl::Dimension, from: [f64; 2], to: [f64; 2]) {
        self.stay_in(None);
        // (Between two ticks all players are at hand.)
        if self.apart.is_some() && !self.goes_between(game_dim(d), from, to) {
            self.reach(None);
        }
    }
    fn has_looked(&mut self) {
        self.stay_in(None);
    }
    fn about_to_see(&mut self, d: pl::Dimension, x: i32, z: i32) {
        self.stay_in(None);
        if self.apart.is_some() && !(game_dim(d) == self.dim() && self.world.is_ours(ChunkPos::of_block(x, z))) {
            self.reach(None);
        }
    }
    fn server_info(&self) -> pl::ServerInfo {
        pl::ServerInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            java_version: crate::java::VERSION_NAME.into(),
            bedrock_version: crate::bedrock::VERSION_NAME.into(),
            max_players: self.s.max_players as u32,
            seed: self.cmd.seed,
            view_distance: self.s.view_distance.max(0) as u32,
            online_mode: self.s.cmd.online_mode,
        }
    }

    fn known_commands(&mut self, player: Option<i32>) -> Vec<pl::KnownCommand> {
        let theirs = match player {
            Some(id) => {
                let Some(level) = self.players.get(&id).map(|p| self.cmd.admin.level(p.snap.uuid, &p.snap.name)) else { return Vec::new() };
                Some((self.command_tree_for(id), level))
            }
            None => None,
        };
        self.plugins.known_commands(theirs)
    }

    fn dimensions(&self) -> Vec<pl::DimensionInfo> {
        let info = |d: Dim| pl::DimensionInfo {
            dimension: api_dim(d),
            id: d.key().into(),
            lowest: d.min_y(),
            highest: d.max_y() - 1,
            skylight: d.has_skylight(),
            ceiling: d.has_ceiling(),
            scale: d.coordinate_scale(),
        };
        Dim::all().map(info).collect()
    }

    fn create_world(&mut self, plugin: &str, world: &pl::NewWorld) -> Result<pl::Dimension, String> {
        self.plug_create_world(plugin, world).map(api_dim)
    }

    fn remove_world(&mut self, plugin: &str, world: pl::Dimension) -> Result<(), String> {
        self.plug_remove_world(plugin, game_dim(world))
    }

    fn hold_chunks(&mut self, plugin: &str, chunks: &[pl::ChunkPos]) -> Result<(), String> {
        self.plug_hold_chunks(plugin, chunks)
    }

    fn release_chunks(&mut self, plugin: &str, chunks: &[pl::ChunkPos]) {
        self.plug_release_chunks(plugin, chunks)
    }

    fn follow_blocks(&mut self, plugin: &str, kinds: &[String], turns: bool) -> Result<(), String> {
        self.plug_follow_blocks(plugin, kinds, turns)
    }

    fn set_block_effects(&mut self, plugin: &str, blocks: &str, effects: Vec<pl::BlockEffect>) -> Result<(), String> {
        self.plug_set_block_effects(plugin, blocks, effects)
    }

    // ---------- players ----------

    fn players(&self) -> Vec<pl::Player> {
        let mut v: Vec<pl::Player> = self.players.all().map(|p| self.to_api(p)).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    fn player(&self, id: i32) -> Option<pl::Player> {
        self.api_player(id)
    }

    fn find_player(&self, name: &str) -> Option<pl::Player> {
        self.players.named(name).map(|p| self.to_api(p))
    }

    fn known_player(&self, who: &str) -> Option<pl::KnownPlayer> {
        self.plug_known_player(who)
    }

    fn known_players(&self) -> Vec<pl::KnownPlayer> {
        self.plug_known_players()
    }

    fn bans(&mut self) -> Vec<pl::Ban> {
        self.plug_bans()
    }

    fn get_ban(&mut self, who: &str) -> Option<pl::Ban> {
        self.plug_ban(who)
    }

    fn add_ban(&mut self, who: &str, reason: Option<String>, seconds: Option<u64>, source: String) -> Result<pl::Ban, String> {
        self.plug_add_ban(who, reason, seconds, source)
    }

    fn lift_ban(&mut self, who: &str) -> bool {
        self.plug_lift_ban(who)
    }

    fn allow_list(&mut self) -> Vec<pl::KnownPlayer> {
        self.plug_allow_list()
    }

    fn set_allowed(&mut self, who: &str, allowed: bool) -> Result<bool, String> {
        self.plug_set_allowed(who, allowed)
    }

    fn operators(&mut self) -> Vec<pl::Operator> {
        self.plug_operators()
    }

    fn set_operator(&mut self, who: &str, level: u8) -> Result<(), String> {
        self.plug_set_operator(who, level)
    }

    fn player_address(&mut self, id: i32) -> Option<String> {
        self.plug_address(id)
    }

    fn server_setting(&mut self, name: &str) -> Option<String> {
        self.plug_setting(name)
    }

    fn set_server_setting(&mut self, plugin: &str, name: &str, value: &str) -> Result<(), String> {
        self.plug_set_setting(plugin, name, value)
    }

    fn away_player(&mut self, uuid: &str) -> Option<pl::AwayPlayer> {
        self.plug_away_player(uuid)
    }

    fn away_items(&mut self, uuid: &str, items: pl::PlayerItems) -> Result<Vec<Option<pl::ItemStack>>, String> {
        self.plug_away_items(uuid, items)
    }

    fn set_away_slot(&mut self, uuid: &str, items: pl::PlayerItems, slot: u8, item: Option<&pl::ItemStack>) -> Result<(), String> {
        self.plug_set_away_slot(uuid, items, slot, item)
    }

    fn open_away_items(&mut self, viewer: i32, uuid: &str, items: pl::PlayerItems, can_change: bool) -> Result<(), String> {
        self.plug_open_away_items(viewer, uuid, items, can_change)
    }

    fn move_away_player(&mut self, uuid: &str, to: pl::Location) -> Result<(), String> {
        self.plug_move_away_player(uuid, to)
    }

    fn player_by_uuid(&self, uuid: &str) -> Option<pl::Player> {
        let uuid = Uuid::parse_str(uuid).ok()?;
        self.players.all().find(|p| p.snap.uuid == uuid).map(|p| self.to_api(p))
    }

    fn broadcast(&mut self, msg: &str) {
        log::info!("{}", strip_codes(msg));
        self.broadcast_all(Event::Chat(msg.into()));
    }

    fn send_message(&mut self, id: i32, msg: &str) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Message { text: Arc::new(Text::plain(msg)), overlay: false });
        }
    }

    fn send_action_bar(&mut self, id: i32, msg: &str) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Message { text: Arc::new(Text::plain(msg)), overlay: true });
        }
    }

    fn send_title(&mut self, id: i32, title: &str, subtitle: &str, [fade_in, stay, fade_out]: [u32; 3]) {
        use crate::game::command_out::TitleKind;
        let Some(p) = self.players.get(&id) else { return };
        let ticks = |t: u32| t.min(i32::MAX as u32) as i32;
        p.send(Event::Cmd(Arc::new(CmdEvent::TitleTimes { fade_in: ticks(fade_in), stay: ticks(stay), fade_out: ticks(fade_out) })));
        if !subtitle.is_empty() {
            p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind: TitleKind::Subtitle, text: Text::plain(subtitle) })));
        }
        p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind: TitleKind::Title, text: Text::plain(title) })));
    }

    fn reply(&mut self, _to: &CommandSender, msg: &str) {
        self.plugin_reply(msg);
    }

    fn refuse(&mut self, why: &str) {
        self.plugin_refuse(why);
    }

    fn set_command_names(&mut self, list: String, names: Vec<String>) {
        let names = names.iter().map(|n| commands::quoted(n)).collect();
        Arc::make_mut(&mut self.plugins.names).insert(list, Arc::new(names));
    }

    fn transfer(&mut self, id: i32, host: &str, port: u16) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        p.send(Event::Cmd(Arc::new(CmdEvent::Transfer { host: host.to_string(), port: port as i32 })));
        true
    }

    fn kick(&mut self, id: i32, reason: &str) {
        Sim::kick(self, id, Text::plain(reason));
    }

    fn is_here(&self, id: i32) -> bool {
        self.players.get(&id).is_some()
    }

    fn is_there(&mut self, id: i32) -> bool {
        self.plug_find(id)
    }

    fn teleport(&mut self, id: i32, to: pl::Location) -> Result<i32, String> {
        let (d, pos, rot) = (own_rules::there(to.dimension)?, [to.x, to.y, to.z], Some([to.yaw, to.pitch]));
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let id = self.teleport_to(id, &super::travel::Trip::to(d, pos, rot)).ok_or("it cannot go there")?;
        // (Vanilla's own teleports leave them as far from their seat as they were.)
        self.reseat_riders_of(id);
        // (A player who came along may see other land now.)
        if self.apart.is_none() && self.scattered(self.dim()) {
            let mut stack = self.riders(id).to_vec();
            while let Some(r) = stack.pop() {
                stack.extend(self.riders(r));
                self.may_have_left_home(r);
            }
        }
        Ok(id)
    }

    fn set_game_mode(&mut self, id: i32, mode: pl::GameMode) {
        let g = match mode {
            pl::GameMode::Survival => 0,
            pl::GameMode::Creative => 1,
            pl::GameMode::Adventure => 2,
            pl::GameMode::Spectator => 3,
        };
        self.enter_player(id);
        self.set_gamemode(id, g);
    }

    fn set_flight(&mut self, id: i32, flight: pl::Flight) {
        self.plug_set_flight(id, flight)
    }

    fn flight(&self, id: i32) -> Option<pl::Flight> {
        self.plug_flight(id)
    }

    fn hold_still(&mut self, plugin: &str, id: i32, still: bool) {
        let held = &mut self.plugins.screens.held;
        if still && self.players.get(&id).is_some() {
            held.insert(id, plugin.to_string());
        } else {
            held.remove(&id);
        }
        self.plug_hold_still(id, still)
    }

    fn hide_player(&mut self, id: i32, seen_by: Option<pl::Viewers>) {
        let seen_by = match seen_by {
            None => SeenBy::Nobody,
            Some(pl::Viewers::WithPermission(node)) => SeenBy::Holders(node),
            // (What is no UUID is nobody.)
            Some(pl::Viewers::Only(who)) => SeenBy::Only(who.iter().filter_map(|u| Uuid::parse_str(u).ok()).collect()),
        };
        self.plug_hide(id, Some(seen_by))
    }

    fn keep_out_of_view(&mut self, id: i32, of: Vec<String>) -> Result<(), String> {
        self.plug_keep_out_of_view(id, of)
    }

    fn out_of_view_of(&self, id: i32) -> Vec<String> {
        self.players.get(&id).iter().flat_map(|p| &p.out_of_view_of).map(|u| u.to_string()).collect()
    }

    fn show_own_body(&mut self, id: i32, shown: bool) {
        if let Some(p) = self.players.get(&id).filter(|_| pl::content::get().is_some_and(|c| c.own_body)) {
            p.send(Event::OwnBody { shown });
        }
    }

    fn set_fogs(&mut self, plugin: &str, id: i32, fogs: Vec<String>) {
        let Some(p) = self.players.get(&id) else { return };
        let of = &mut self.plugins.screens.fogs;
        let had = of.get(&id).and_then(|all| all.get(plugin));
        // (An empty list is told to who has none at all: a plugin may not know what is there.)
        if had.map_or(fogs.is_empty() && of.contains_key(&id), |had| *had == fogs) {
            return;
        }
        let all = of.entry(id).or_default();
        match fogs.is_empty() {
            true => _ = all.remove(plugin),
            false => _ = all.insert(plugin.to_string(), fogs),
        }
        let laid: Vec<String> = all.values().flatten().cloned().collect();
        if laid.is_empty() {
            of.remove(&id);
        }
        p.send(Event::Fogs(laid.into()));
    }

    fn wear_model(&mut self, plugin: &str, id: i32, name: &str, worn: Option<&pl::WornModel>) -> Result<(), String> {
        self.plug_wear_model(plugin, id, name, worn)
    }

    fn worn_models(&self, plugin: &str, id: i32) -> Vec<(String, pl::WornModel)> {
        self.plug_worn_models(plugin, id)
    }

    fn set_compass(&mut self, id: i32, target: Option<pl::BlockPos>) {
        self.plug_compass(id, target)
    }

    fn set_view_distance(&mut self, id: i32, chunks: Option<u32>) {
        self.plug_view_distance(id, chunks)
    }

    fn set_zoom(&mut self, id: i32, times: f32, ticks: u32) {
        self.plug_zoom(id, times, ticks)
    }

    fn set_spyglass(&mut self, id: i32, times: Option<f32>) {
        self.plug_spyglass(id, times)
    }

    fn shake_camera(&mut self, id: i32, strength: f32, ticks: u32) {
        self.plug_shake(id, strength, ticks)
    }

    fn show_screen_effect(&mut self, id: i32, what: pl::ScreenEffect) {
        self.plug_screen_effect(id, what)
    }

    fn points_of_interest(&mut self, near: pl::BlockPos, radius: u32, what: &str) -> Result<Vec<pl::PointOfInterest>, String> {
        self.plug_points_of_interest(near, radius, what)
    }

    fn structures_at(&mut self, pos: pl::BlockPos) -> Vec<pl::StructureHere> {
        self.plug_structures_at(pos)
    }

    fn make_vibration(&mut self, at: pl::Location, event: &str, by: Option<i32>) -> Result<(), String> {
        self.plug_vibration(at, event, by)
    }

    fn renew_land(&mut self, plugin: &str, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<u32, String> {
        self.plug_renew_land(plugin, from, to, entities)
    }

    fn set_unnoticed_by(&mut self, id: i32, by: pl::Onlookers) {
        self.plug_unnoticed(id, by)
    }

    fn player_language(&self, id: i32) -> String {
        self.players.get(&id).map_or("en_us", |p| &p.language).to_string()
    }

    fn client(&self, id: i32) -> Option<pl::PlayerClient> {
        let p = self.players.get(&id)?;
        let on = &p.played_on;
        Some(pl::PlayerClient {
            version: on.version.clone(),
            brand: on.brand.clone(),
            device: on.device.clone(),
            controls: on.controls,
            view_distance: p.view.max(0) as u32,
            left_handed: p.left_handed,
            pack: p.has_pack || p.snap.edition == Edition::Bedrock,
        })
    }

    fn idle_time(&self, id: i32) -> u32 {
        (self.idle_ticks(id) / 20) as u32
    }

    fn name_of(&self, what: pl::Named, id: &str, language: &str) -> String {
        pl::jobs::Reads::name_of(&*self.worlds, what, id, language)
    }

    fn stack_name(&self, item: &pl::ItemStack, language: &str) -> String {
        pl::jobs::Reads::stack_name(&*self.worlds, item, language)
    }

    fn unnoticed_by(&self, id: i32) -> pl::Onlookers {
        self.players.get(&id).map_or(pl::Onlookers::empty(), |p| p.unnoticed_by)
    }

    fn show_player(&mut self, id: i32) {
        self.plug_hide(id, None)
    }

    fn show_blocks(&mut self, id: i32, blocks: &[pl::ShownBlock]) -> Result<(), String> {
        self.plug_show_blocks(id, blocks, false)
    }
    fn show_blocks_now(&mut self, id: i32, blocks: &[pl::ShownBlock]) -> Result<(), String> {
        self.plug_show_blocks(id, blocks, true)
    }

    fn show_sea(&mut self, id: i32, chunks: &[pl::ShownSea]) -> Result<(), String> {
        self.plug_show_sea(id, chunks)
    }

    fn show_covered_sea(&mut self, id: i32, covers: &[String], chunks: &[pl::CoveredSea]) -> Result<(), String> {
        self.plug_show_covered_sea(id, covers, chunks)
    }

    fn show_storm_leaves(&mut self, id: i32, chunks: &[pl::ChunkPos]) -> Result<(), String> {
        self.plug_show_storm_leaves(id, chunks)
    }

    fn show_lights(&mut self, plugin: &str, id: i32, lights: Vec<pl::ShownLight>) -> Result<(), String> {
        self.plug_show_lights(plugin, id, lights)
    }

    fn draw(&mut self, plugin: &str, id: i32, drawings: &[pl::Drawing]) -> Result<(), String> {
        self.plug_draw(plugin, id, drawings)
    }

    fn erase(&mut self, plugin: &str, id: i32, names: Option<&[String]>) {
        self.plug_erase(plugin, id, names);
    }

    fn show_real_blocks(&mut self, id: i32) {
        self.plug_show_real(id);
        self.plugins.deeds.forget_blocks(id);
    }

    fn set_seen_by(&mut self, id: i32, players: Option<Vec<String>>) -> Result<(), String> {
        self.plug_set_seen_by(id, players)
    }

    fn set_saved(&mut self, id: i32, saved: bool) -> Result<(), String> {
        self.plug_set_saved(id, saved)
    }

    fn is_saved(&self, id: i32) -> bool {
        match (self.mobs.list.get(&id), self.entities.get(&id)) {
            (Some(m), _) => !m.unsaved,
            (None, Some(e)) => !e.unsaved(),
            _ => true,
        }
    }

    fn seen_by(&mut self, id: i32) -> Option<Vec<String>> {
        self.plug_seen_by(id)
    }

    fn can_see(&self, viewer: i32, id: i32) -> bool {
        let Some(v) = self.players.get(&viewer) else { return true };
        !v.cannot_see.contains(&id) && self.players.get(&id).is_none_or(|p| p.out_of_view_of.binary_search(&v.snap.uuid).is_err())
    }

    fn carried_over(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.carried_over || self.parking)
    }

    fn ping(&self, id: i32) -> Option<u32> {
        self.players.get(&id)?.ping
    }

    fn set_player_time(&mut self, id: i32, time: Option<pl::PlayerTime>) {
        self.plug_player_time(id, time)
    }

    fn set_player_weather(&mut self, id: i32, weather: Option<pl::Weather>) {
        self.plug_player_weather(id, weather)
    }

    fn set_player_clock(&mut self, id: i32, clock: usize, time: Option<pl::PlayerTime>) {
        self.plug_player_clock(id, clock, time)
    }

    fn set_weather_areas(&mut self, plugin: &str, dim: pl::Dimension, areas: Option<Vec<pl::WeatherArea>>) {
        let area = |a: pl::WeatherArea| crate::game::skies::Area { x: a.x, z: a.z, radius: a.radius, edge: a.edge, rain: a.rain, thunder: a.thunder };
        let areas = areas.map(|a| a.into_iter().map(area).collect());
        let dim = crate::game::game_dim(dim);
        if areas.is_some() {
            self.sky_changes_in(dim);
        }
        self.time.skies.set(plugin, dim, areas);
    }

    fn weather_at(&self, at: pl::Location) -> pl::SkyStrength {
        let (rain, thunder) = self.sky_over(crate::game::game_dim(at.dimension), at.x, at.z);
        pl::SkyStrength { rain, thunder }
    }

    fn set_frozen_ticks(&mut self, id: i32, ticks: u32) {
        if self.plug_find(id) {
            self.plug_freeze(id, ticks)
        }
    }

    fn set_list_name(&mut self, id: i32, name: Option<&str>) {
        self.plug_list_name(id, name)
    }

    fn set_list_order(&mut self, id: i32, order: i32) {
        self.plug_list_order(id, order)
    }

    fn set_name_tag(&mut self, id: i32, tag: Option<pl::NameTag>) -> Result<(), String> {
        self.plug_name_tag(id, tag)
    }

    fn name_tag(&self, id: i32) -> Option<pl::NameTag> {
        self.players.get(&id)?.name_tag.clone()
    }

    fn set_server_list(&mut self, listing: Option<crate::game::Listing>) {
        self.plug_server_list(listing)
    }

    fn objectives(&self) -> Vec<pl::Objective> {
        self.plug_objectives()
    }

    fn set_objective(&mut self, objective: &pl::Objective) -> Result<(), String> {
        self.plug_set_objective(objective)
    }

    fn remove_objective(&mut self, name: &str) -> bool {
        self.drop_objective(name).is_some()
    }

    fn show_objective(&mut self, place: pl::ScorePlace, objective: Option<&str>) -> Result<(), String> {
        self.plug_show_objective(place, objective)
    }

    fn score(&self, holder: &str, objective: &str) -> Option<i32> {
        self.score_of(&commands::Holder::of(holder), objective)
    }

    fn set_score(&mut self, holder: &str, objective: &str, value: i32, add: bool) -> Result<i32, String> {
        self.plug_set_score(holder, objective, value, add)
    }

    fn reset_score(&mut self, holder: &str, objective: &str) -> bool {
        self.plug_reset_score(holder, objective)
    }

    fn scores(&self, objective: &str) -> Vec<(String, i32)> {
        self.plug_scores(objective)
    }

    fn teams(&self) -> Vec<pl::Team> {
        self.plug_teams()
    }

    fn set_team(&mut self, team: &pl::Team) -> Result<(), String> {
        self.plug_set_team(team);
        Ok(())
    }

    fn remove_team(&mut self, name: &str) -> bool {
        self.drop_team(name).is_some()
    }

    fn team_members(&self, name: &str) -> Vec<String> {
        self.cmd.scores.team(name).map_or_else(Vec::new, |t| t.members.clone())
    }

    fn join_team(&mut self, holder: &str, team: &str) -> Result<(), String> {
        self.plug_join_team(holder, team)
    }

    fn leave_team(&mut self, holder: &str) -> bool {
        Sim::leave_team(self, holder)
    }

    fn team_of(&self, holder: &str) -> Option<String> {
        self.cmd.scores.team_of(holder).map(|t| t.name.clone())
    }

    fn send_parts(&mut self, id: i32, parts: &[pl::MessagePart]) -> Result<(), String> {
        self.plug_send_parts(id, parts)
    }

    fn broadcast_parts(&mut self, parts: &[pl::MessagePart]) {
        self.plug_broadcast_parts(parts)
    }

    fn open_workstation(&mut self, id: i32, station: pl::Workstation) -> Result<(), String> {
        self.plug_workstation(id, station)
    }

    fn open_inventory(&mut self, viewer: i32, owner: i32, items: pl::PlayerItems, can_change: bool) -> Result<(), String> {
        self.plug_open_inventory(viewer, owner, items, can_change)
    }

    fn open_disposal(&mut self, id: i32, title: &str, rows: u8) -> Result<(), String> {
        self.plug_disposal(id, title, rows)
    }

    fn load_chunk(&mut self, chunk: pl::ChunkPos) -> bool {
        // Past the world's edge there is nothing to load.
        if chunk.x.unsigned_abs() > 1_875_000 || chunk.z.unsigned_abs() > 1_875_000 {
            return false;
        }
        self.plug_enter(chunk.dimension).is_ok() && self.world.load_if_ready(ChunkPos { x: chunk.x, z: chunk.z })
    }

    fn set_health(&mut self, id: i32, health: f32) {
        if !self.plug_find(id) {
            return;
        }
        if let Some(p) = self.players.get_mut(&id) {
            if p.dead {
                return;
            }
            if health <= 0.0 {
                self.die(id, &crate::game::mob::Damage::of(DamageKind::Generic), false);
            } else {
                p.health = health.min(p.max_health());
                p.health_dirty = true;
            }
        } else if health <= 0.0 {
            self.hurt_mob(id, f32::MAX, DamageKind::Kill, None);
        } else if let Some(m) = self.mob_mut(id) {
            m.set_health(health.min(m.max_health()));
        }
    }

    fn set_food(&mut self, id: i32, food: u8) {
        if let Some(p) = self.players.get_mut(&id) {
            p.food = food.min(20);
            p.health_dirty = true;
        }
    }

    fn hunger(&self, id: i32) -> Option<pl::Hunger> {
        self.players.get(&id).map(|p| pl::Hunger { food: p.food, saturation: p.saturation, exhaustion: p.exhaustion })
    }

    fn add_exhaustion(&mut self, id: i32, amount: f32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.add_exhaustion(amount);
        }
    }

    fn set_experience(&mut self, id: i32, level: i32, progress: f32) {
        if let Some(p) = self.players.get_mut(&id) {
            p.xp_level = level;
            part_of_whole("experience", progress);
            p.xp_progress = progress.min(0.9999).max(0.0);
            p.xp_total = xp_for_level(level) + (p.xp_progress * Player::xp_needed(level) as f32) as i32;
            p.xp_dirty = true;
        }
    }

    fn give_experience(&mut self, id: i32, points: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if points >= 0 {
            p.give_xp(points);
        } else {
            // Take points away, down through the levels.
            let mut have = (xp_for_level(p.xp_level) + (p.xp_progress * Player::xp_needed(p.xp_level) as f32) as i32 + points).max(0);
            p.xp_total = have;
            p.xp_level = 0;
            while have >= Player::xp_needed(p.xp_level) {
                have -= Player::xp_needed(p.xp_level);
                p.xp_level += 1;
            }
            p.xp_progress = have as f32 / Player::xp_needed(p.xp_level) as f32;
        }
        p.xp_dirty = true;
    }

    // ---------- effects ----------

    fn add_effect(&mut self, id: i32, e: &pl::Effect) -> bool {
        let Some(which) = effect::by_name(&e.id) else { return false };
        if !self.plug_find(id) {
            return false;
        }
        let instant = effect::is_instant(which);
        let mut eff = effect::Effect::new(
            which,
            if e.duration < 0 {
                -1
            } else if instant {
                1
            } else {
                e.duration.max(1)
            },
            e.amplifier,
        );
        eff.particles = e.particles;
        if !self.players.contains_key(&id) {
            self.mob_add_effect(id, eff, None)
        } else if instant {
            self.apply_now_or_add(id, eff);
            true
        } else {
            Sim::add_effect(self, id, eff)
        }
    }

    fn remove_effect(&mut self, id: i32, e: &str) -> bool {
        let Some(which) = effect::by_name(e) else { return false };
        if !self.plug_find(id) {
            return false;
        }
        if self.players.contains_key(&id) { Sim::remove_effect(self, id, which) } else { self.mob_remove_effect(id, which) }
    }

    fn clear_effects(&mut self, id: i32) {
        if self.plug_find(id) {
            if self.players.contains_key(&id) {
                Sim::clear_effects(self, id);
            } else {
                self.mob_clear_effects(id);
            }
        }
    }

    fn effects(&mut self, id: i32) -> Vec<pl::Effect> {
        if !self.plug_find(id) {
            return Vec::new();
        }
        match self.players.get(&id) {
            Some(p) => p.effects.iter().map(api_effect).collect(),
            None => self.mob(id).map(|m| m.effects.iter().map(api_effect).collect()).unwrap_or_default(),
        }
    }

    // ---------- items ----------

    fn give_item(&mut self, id: i32, item: &pl::ItemStack) -> Result<(), String> {
        let proto = game_stack(&pl::ItemStack { count: 1, ..item.clone() })?;
        if !self.players.contains_key(&id) {
            return Err(pl::fails::NO_PLAYER.into());
        }
        self.enter_player(id);
        self.handled(id);
        let max = proto.max_stack().max(1) as u32;
        let mut remaining = item.count as u32;
        while remaining > 0 {
            let mut stack = proto.clone();
            stack.count = remaining.min(max) as u8;
            remaining -= stack.count as u32;
            let Some(p) = self.players.get_mut(&id) else { break };
            let left = p.inv.add(stack);
            if left.is_empty() {
                self.gift_sound(id);
            } else {
                self.drop_gift(id, left);
            }
        }
        Ok(())
    }

    fn clicked(&self) -> Option<pl::BlockClick> {
        self.plugins.clicked.clone()
    }

    fn aimed(&self) -> bool {
        self.plugins.aimed
    }

    fn origin(&mut self) -> pl::Origin {
        self.plug_origin()
    }

    fn other_half(&self, pos: pl::BlockPos, block: &str) -> Option<pl::BlockPos> {
        Self::plug_other_half(pos, block)
    }

    fn set_recipe(&mut self, id: i32, recipe: &str, known: bool) -> Result<bool, String> {
        let list = recipe::recipes();
        let recipe = &*own_names::own(recipe, |n| list.by_name(n).is_some());
        let i = list.by_name(recipe).ok_or_else(|| format!("there is no recipe \"{recipe}\""))?;
        if list.get(i).kind.is_special() {
            return Err(format!("no recipe book lists \"{recipe}\""));
        }
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        let changed = if known { p.book.add(&[i]) } else { p.book.remove(&[i]) };
        if changed.is_empty() {
            return Ok(false);
        }
        self.recipe_book_changed(id, changed, known);
        Ok(true)
    }

    fn knows_recipe(&self, id: i32, recipe: &str) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let list = recipe::recipes();
        list.by_name(&own_names::own(recipe, |n| list.by_name(n).is_some())).is_some_and(|i| p.book.known.contains(&i))
    }

    fn take_item(&mut self, id: i32, item: &str, count: u32) -> u32 {
        self.plug_take_item(id, item, count)
    }

    fn count_items(&self, id: i32, item: &str) -> u32 {
        self.plug_count_items(id, item)
    }

    fn room_for(&self, id: i32, item: &pl::ItemStack) -> u32 {
        self.plug_room_for(id, item)
    }

    fn set_inventory(&mut self, id: i32, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        self.plug_set_inventory(id, items)
    }

    fn inventory(&self, id: i32) -> Vec<Option<pl::ItemStack>> {
        self.players.get(&id).map(|p| p.inv.slots[..=inventory::OFFHAND].iter().map(api_stack).collect()).unwrap_or_default()
    }

    fn set_slot(&mut self, id: i32, slot: u8, item: Option<&pl::ItemStack>) -> Result<(), String> {
        if slot as usize > inventory::OFFHAND {
            return Err(format!("slot {slot} is not 0..=40"));
        }
        let stack = slot_stack(item)?;
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        p.inv.set(slot as usize, stack);
        self.handled(id);
        Ok(())
    }

    fn cursor_item(&self, id: i32) -> Option<pl::ItemStack> {
        api_stack(&self.players.get(&id)?.inv.cursor)
    }

    fn set_cursor_item(&mut self, id: i32, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?.inv.set_cursor(stack);
        self.handled(id);
        Ok(())
    }

    fn boost_glide(&mut self, id: i32, rocket: Option<&pl::ItemStack>) -> Result<i32, String> {
        self.plug_boost_glide(id, rocket)
    }

    fn attack_strength(&self, id: i32) -> f32 {
        self.charge_of(id)
    }

    fn held_slot(&self, id: i32) -> Option<u32> {
        self.players.get(&id).map(|p| p.inv.selected as u32)
    }

    fn set_held_slot(&mut self, id: i32, slot: u32) -> Result<(), String> {
        self.plug_hold_slot(id, slot)
    }

    fn ender_chest(&self, id: i32) -> Vec<Option<pl::ItemStack>> {
        self.players.get(&id).map(|p| p.ender.iter().map(api_stack).collect()).unwrap_or_default()
    }

    fn set_ender_slot(&mut self, id: i32, slot: u8, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        let p = self.players.get_mut(&id).ok_or(pl::fails::NO_PLAYER)?;
        let n = p.ender.len();
        *p.ender.get_mut(slot as usize).ok_or_else(|| format!("slot {slot} is not 0..{n}"))? = stack;
        p.ender_version = p.ender_version.wrapping_add(1);
        self.handled(id);
        Ok(())
    }

    fn set_ender_chest(&mut self, id: i32, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        self.plug_set_ender_chest(id, items)?;
        self.handled(id);
        Ok(())
    }

    fn container(&mut self, pos: pl::BlockPos) -> Option<Vec<Option<pl::ItemStack>>> {
        let at = self.plug_container(pos).ok()?;
        self.containers.get(&at).map(|c| c.items.iter().map(api_stack).collect())
    }

    fn set_container_slot(&mut self, pos: pl::BlockPos, slot: u32, item: Option<&pl::ItemStack>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        let at = self.plug_container(pos)?;
        self.fill_slot(at, slot as usize, stack)?;
        self.send_block_changes();
        Ok(())
    }

    fn set_container(&mut self, pos: pl::BlockPos, items: &[Option<pl::ItemStack>]) -> Result<(), String> {
        self.plug_set_container(pos, items)
    }

    fn insert_item(&mut self, pos: pl::BlockPos, item: &pl::ItemStack, side: Option<pl::Direction>) -> Result<Option<pl::ItemStack>, String> {
        let stack = game_stack(item)?;
        let at = self.plug_block_itself(pos)?;
        let left = self.put_into(at, stack, side.map(hopper_side)).ok_or("nothing there holds items")?;
        self.send_block_changes();
        Ok(api_stack(&left))
    }

    fn extract_item(&mut self, pos: pl::BlockPos, id: Option<&str>, count: u8, side: Option<pl::Direction>) -> Result<Option<pl::ItemStack>, String> {
        let at = self.plug_block_itself(pos)?;
        let wanted = id.map(|i| if i.contains(':') { i.to_string() } else { format!("minecraft:{i}") });
        let yes = |s: &ItemStack| wanted.as_ref().is_none_or(|w| item_name(s) == *w);
        let out = self.take_out_of(at, count, side.map(hopper_side), yes).ok_or("nothing there holds items")?;
        self.send_block_changes();
        Ok(api_stack(&out))
    }

    // ---------- entities ----------

    fn set_on_fire(&mut self, id: i32, ticks: u32) -> bool {
        if !self.plug_find(id) {
            return false;
        }
        let ticks = ticks.min(i32::MAX as u32 / 2) as i32;
        if let Some(p) = self.players.get_mut(&id) {
            if ticks == 0 { environment::set_fire(p, 0) } else { environment::ignite_for(p, ticks, None) }
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            if ticks == 0 { m.fire_ticks = 0 } else { mob::motion::ignite_for_ticks(m, ticks, None) }
        } else if ticks > 0 {
            self.entity_ignite(id, ticks);
        } else if let Some(e) = self.entities.get_mut(&id) {
            e.fire = 0;
        }
        true
    }

    fn fire_ticks(&mut self, id: i32) -> u32 {
        if !self.plug_find(id) {
            return 0;
        }
        let ticks = match (self.players.get(&id), self.mobs.list.get(&id)) {
            (Some(p), _) => p.env.fire,
            (_, Some(m)) => m.fire_ticks,
            _ => self.entities.get(&id).map_or(0, |e| e.fire),
        };
        ticks.max(0) as u32
    }

    fn eye_location(&mut self, id: i32) -> Option<pl::Location> {
        if !self.plug_find(id) {
            return None;
        }
        if let Some(p) = self.players.get(&id) {
            let mut at = api_loc(p.snap.pos, p.snap.dim);
            at.y += crate::game::stance::eye_height(p.stance_shown.pose);
            return Some(at);
        }
        let m = self.mobs.list.get(&id).filter(|m| m.t.has(mob::MobType::LIVING))?;
        let mut at = self.api_mob(m).location;
        at.y += m.eye_height();
        Some(at)
    }

    fn raycast(&mut self, start: pl::Location, direction: pl::Vec3, distance: f64, stops: pl::RayStops, ignore: Option<i32>) -> Option<pl::RayHit> {
        use super::plugin_machines::Met;
        let d = [direction.x, direction.y, direction.z];
        let long = d.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !(long.is_finite() && long > 1.0e-9) || !self.plug_peek(start.dimension) {
            return None;
        }
        let from = [start.x, start.y, start.z];
        let to = std::array::from_fn(|a| from[a] + d[a] / long * distance);
        let has = |f: pl::RayStops| stops.contains(f);
        let (met, p) = self.first_on_line(from, to, has(pl::RayStops::BLOCKS), has(pl::RayStops::FLUIDS), has(pl::RayStops::ENTITIES), ignore)?;
        let target = match met {
            Met::Block { pos, face } => pl::RayTarget::Block(pl::RayBlock { pos: api_pos(pos, self.dim()), block: state_string(self.bs(pos)), face: api_direction(face) }),
            Met::Entity(id) => pl::RayTarget::Entity(self.api_entity(id)?),
        };
        Some(pl::RayHit { target, x: p[0], y: p[1], z: p[2], distance: (0..3).map(|a| (p[a] - from[a]).powi(2)).sum::<f64>().sqrt() })
    }

    fn entity(&mut self, id: i32) -> Option<pl::Entity> {
        if self.plug_find(id) { self.api_entity(id) } else { None }
    }

    fn entity_by_uuid(&mut self, uuid: &str) -> Option<pl::Entity> {
        let uuid = Uuid::parse_str(uuid).ok()?;
        if !self.looks_over() {
            let id = self.ent_by_uuid_anywhere(uuid)?;
            return self.entity(id);
        }
        // Between two ticks: whoever has it, each area by itself.
        let mut found = self.online_by_uuid(uuid);
        for d in self.open_levels() {
            found = found.or_else(|| self.lists_of(d).into_iter().find_map(|(mobs, light)| light.by_uuid(uuid).or_else(|| mobs.by_uuid(uuid))));
        }
        self.stay_in(None);
        let id = found?;
        self.goes_to(id);
        self.api_entity(id)
    }

    fn entities(&mut self, dimension: pl::Dimension) -> Vec<pl::Entity> {
        if !self.plug_peek(dimension) {
            return Vec::new();
        }
        let d = self.dim();
        let mut all = Vec::new();
        self.in_each_area(d, |s| all.extend(s.placed_ids(false).into_iter().filter_map(|(place, id)| Some((place, s.api_entity(id)?)))));
        self.stay_in(None);
        all.sort_by_key(|e| e.0);
        all.into_iter().map(|e| e.1).collect()
    }

    fn entities_near(&mut self, center: pl::Location, radius: f64) -> Vec<pl::Entity> {
        if !self.plug_peek(center.dimension) {
            return Vec::new();
        }
        self.ids_near([center.x, center.y, center.z], radius).into_iter().filter_map(|id| self.api_entity(id)).collect()
    }

    fn select(&mut self, selector: &str, at: pl::Location, by: Option<i32>) -> Result<Vec<pl::Entity>, String> {
        if !self.plug_peek(at.dimension) {
            return Ok(Vec::new());
        }
        let ids = self.selected(selector, [at.x, at.y, at.z], [at.yaw, at.pitch], by).map_err(|e| e.msg().to_plain());
        if self.looks_over() {
            // (Also where it is no right selector.)
            let found = ids.map(|ids| ids.into_iter().filter_map(|id| if self.goes_to(id) { self.api_entity(id) } else { None }).collect());
            self.stay_in(None);
            return found;
        }
        let ids = ids?;
        Ok(ids.into_iter().filter_map(|id| self.in_ent_level(id, |s| s.api_entity(id))).collect())
    }

    fn count_entities(&mut self, selector: &str, at: pl::Location, by: Option<i32>) -> Result<u32, String> {
        if !self.plug_peek(at.dimension) {
            return Ok(0);
        }
        let found = self.selected(selector, [at.x, at.y, at.z], [at.yaw, at.pitch], by);
        if self.looks_over() {
            self.stay_in(None);
        }
        Ok(found.map_err(|e| e.msg().to_plain())?.len() as u32)
    }

    fn spawn_entity(&mut self, kind: &str, at: pl::Location, data: Option<&str>) -> Result<i32, String> {
        let kind = &*own_names::mob(kind);
        let short = kind.strip_prefix("minecraft:").unwrap_or(kind);
        let ty = mob::own::type_named(short).ok_or_else(|| crate::plugin::near::entity(kind))?;
        if !mob::types::get(ty).has(mob::MobType::SUMMON) {
            return Err(format!("{kind} cannot be spawned"));
        }
        let mut nbt = match data {
            Some(d) => parse_snbt(d)?,
            None => Compound::new(),
        };
        let besides = in_the_games_words(short, &mut nbt)?;
        let dim = self.plug_enter(at.dimension)?;
        if matches!(short, "item" | "experience_orb" | "tnt" | "falling_block") {
            // These live in the world's own entity list, which `/summon` knows how to fill.
            let before = self.entities.keys().copied().max().unwrap_or(0);
            let data = if nbt.0.is_empty() { String::new() } else { format!(" {}", snbt(nbt)) };
            // (Quietly: a plugin that lets many blocks fly would fill the operators' chat.)
            let out = self.plug_quiet_command(&format!("execute in {} run summon minecraft:{short} {} {} {}{data}", dim.key(), at.x, at.y, at.z));
            self.enter(dim);
            return match self.entities.keys().copied().max() {
                Some(id) if id > before => {
                    self.has_besides(id, &besides);
                    Ok(id)
                }
                _ => Err(out.map_or_else(|e| e, |o| o.join(" "))),
            };
        }
        let plain = nbt.0.is_empty();
        if !plain && nbt.get("Rotation").is_none() {
            nbt.insert("Rotation", Tag::List(5, vec![Tag::Float(at.yaw), Tag::Float(at.pitch)]));
        }
        let id = self.summon_nbt(short, [at.x, at.y, at.z], &nbt).ok_or_else(|| format!("{kind} could not be spawned there"))?;
        if plain {
            if let Some(m) = self.mob_mut(id) {
                m.yaw = mob::wrap_degrees(at.yaw);
                (m.head_yaw, m.body_yaw) = (m.yaw, m.yaw);
            }
        }
        self.has_besides(id, &besides);
        Ok(id)
    }

    fn drop_item(&mut self, item: &pl::ItemStack, at: pl::Location) -> Result<i32, String> {
        let stack = game_stack(item)?;
        if stack.is_empty() {
            return Err("an empty stack cannot be dropped".into());
        }
        self.plug_enter(at.dimension)?;
        Ok(self.spawn_entity([at.x, at.y, at.z], [0.0; 3], Body::Item { stack, pickup_delay: 10 }))
    }

    fn remove_entity(&mut self, id: i32) -> bool {
        if self.players.contains_key(&id) || !self.plug_find(id) {
            return false;
        }
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.removed = true;
        } else if self.remove_light(id).is_some() {
            Sim::broadcast(self, Event::EntitiesRemoved(vec![id]));
        }
        true
    }

    fn damage(&mut self, id: i32, amount: f32, attacker: Option<i32>, kind: Option<&str>) -> Result<bool, String> {
        let kind = kind.map(|k| DamageKind::by_name(k).ok_or_else(|| pl::near::of("kind of damage", k, "damage_type"))).transpose()?;
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let kind = kind.unwrap_or(match attacker {
            Some(a) if self.players.contains_key(&a) => DamageKind::PlayerAttack,
            Some(_) => DamageKind::MobAttack,
            None => DamageKind::Generic,
        });
        Ok(if self.players.contains_key(&id) { self.hurt(id, amount, kind, attacker, 0.0) } else { self.hurt_mob(id, amount, kind, attacker) })
    }

    fn entity_data(&mut self, id: i32) -> Option<String> {
        if !self.plug_find(id) {
            return None;
        }
        self.ent_nbt(id).map(snbt)
    }

    fn merge_entity_data(&mut self, id: i32, data: &str) -> Result<(), String> {
        let mut patch = parse_snbt(data)?;
        if self.players.contains_key(&id) {
            return Err("a player's data cannot be changed this way".into());
        }
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let kind = self.mobs.list.get(&id).map_or("", |m| mob::types::get(m.ty).name);
        let besides = in_the_games_words(kind, &mut patch)?;
        // Displays are moved often, many at a time: that needs none of the rest of them.
        if let Some(e) = self.mobs.list.get_mut(&id) && shown::glide(e, &patch) {
            self.has_besides(id, &besides);
            return Ok(());
        }
        let mut root = self.ent_nbt(id).ok_or(pl::fails::NO_ENTITY)?;
        commands::data::merge(&mut root, &patch);
        self.data_put_root(&DataTarget::Entity(id), root).map_err(|e| e.msg().to_plain())?;
        self.has_besides(id, &besides);
        Ok(())
    }

    fn set_entity_name(&mut self, id: i32, name: Option<&str>) {
        if self.plug_find(id) {
            if let Some(m) = self.mob_mut(id) {
                m.set_custom_name(name.map(|n| Arc::new(Text::plain(n).0)));
            }
        }
    }

    fn entity_tags(&mut self, id: i32) -> Vec<String> {
        if self.plug_find(id) { self.ent_tags(id).iter().map(|tag| tag.to_string()).collect() } else { Vec::new() }
    }

    fn has_entity_tag(&mut self, id: i32, tag: &str) -> bool {
        self.plug_find(id) && self.ent_tags(id).iter().any(|one| **one == *tag)
    }

    fn add_entity_tag(&mut self, id: i32, tag: &str) -> Result<bool, String> {
        if !self.plug_find(id) {
            return Ok(false);
        }
        let new = self.set_ent_tag(id, tag, true);
        // (Those who have it, and those who have too many.)
        if !new && !self.has_entity_tag(id, tag) { Err("nobody can have more than 1024 tags".into()) } else { Ok(new) }
    }

    fn remove_entity_tag(&mut self, id: i32, tag: &str) -> bool {
        self.plug_find(id) && self.set_ent_tag(id, tag, false)
    }

    fn get_mob(&mut self, id: i32) -> Option<pl::MobState> {
        self.plug_get_mob(id)
    }

    fn set_owner(&mut self, id: i32, player: Option<&str>) -> Result<(), String> {
        self.plug_set_owner(id, player)
    }

    fn set_sitting(&mut self, id: i32, sitting: bool) -> Result<(), String> {
        self.plug_set_sitting(id, sitting)
    }

    fn set_baby(&mut self, id: i32, grows_in: Option<u32>) -> Result<(), String> {
        self.plug_set_baby(id, grows_in)
    }

    fn set_in_love(&mut self, id: i32, ticks: u32, by: Option<i32>) -> Result<(), String> {
        self.plug_set_in_love(id, ticks, by)
    }

    fn set_lead(&mut self, id: i32, to: Option<pl::LeadEnd>) -> Result<(), String> {
        self.plug_set_lead(id, to)
    }

    fn set_thinks(&mut self, id: i32, thinks: bool) -> Result<(), String> {
        self.plug_set_thinks(id, thinks)
    }

    fn set_stays(&mut self, id: i32, stays: bool) -> Result<(), String> {
        self.plug_set_stays(id, stays)
    }

    fn set_gear(&mut self, id: i32, saddle: bool, item: Option<&pl::ItemStack>) -> Result<(), String> {
        self.plug_set_gear(id, if saddle { mob::slot::SADDLE } else { mob::slot::BODY }, item)
    }

    fn equipment(&mut self, id: i32) -> Vec<Option<pl::ItemStack>> {
        if !self.plug_find(id) {
            return Vec::new();
        }
        let Some(m) = self.mobs.list.get(&id).filter(|m| m.t.has(mob::MobType::LIVING)) else { return Vec::new() };
        m.equipment[..=mob::slot::HEAD].iter().map(api_stack).collect()
    }

    fn set_equipment(&mut self, id: i32, slot: pl::EquipmentSlot, item: Option<&pl::ItemStack>, drop_chance: Option<f32>) -> Result<(), String> {
        let stack = slot_stack(item)?;
        if drop_chance.is_some_and(|c| !(0.0..=2.0).contains(&c)) {
            return Err("a drop chance is 0.0 to 2.0".into());
        }
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        let m = self.mobs.list.get_mut(&id).filter(|m| m.t.has(mob::MobType::LIVING)).ok_or_else(|| format!("entity {id} is not a mob"))?;
        let slot = match slot {
            pl::EquipmentSlot::MainHand => mob::slot::MAINHAND,
            pl::EquipmentSlot::OffHand => mob::slot::OFFHAND,
            pl::EquipmentSlot::Feet => mob::slot::FEET,
            pl::EquipmentSlot::Legs => mob::slot::LEGS,
            pl::EquipmentSlot::Chest => mob::slot::CHEST,
            pl::EquipmentSlot::Head => mob::slot::HEAD,
        };
        m.set_item(slot, stack);
        if let Some(c) = drop_chance {
            m.drop_chances[slot] = c;
        }
        Ok(())
    }

    fn set_touch_button(&mut self, id: i32, text: Option<String>) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        self.set_own_touch_text(id, text)
    }

    fn touch_button(&mut self, id: i32) -> Option<String> {
        self.plug_find(id).then(|| self.own_touch_text(id).map(str::to_string)).flatten()
    }

    fn suspicions(&mut self, player: i32) -> Vec<(pl::Suspicion, u32)> {
        self.plug_suspicions(player)
    }

    fn kicked(&self, player: i32) -> Option<String> {
        self.players.get(&player)?.kicked.as_ref().map(|why| why.to_plain())
    }

    fn raids(&mut self, dimension: pl::Dimension) -> Vec<pl::Raid> {
        self.plug_raids(dimension)
    }

    fn start_raid(&mut self, at: pl::BlockPos, omen: u32) -> Result<pl::Raid, String> {
        self.plug_start_raid(at, omen)
    }

    fn stop_raid(&mut self, dimension: pl::Dimension, id: i32) -> bool {
        self.plug_stop_raid(dimension, id)
    }

    fn dragon_fight(&mut self, dimension: pl::Dimension) -> Option<pl::DragonState> {
        self.plug_dragon_fight(dimension)
    }

    fn respawn_dragon(&mut self, dimension: pl::Dimension) -> Result<(), String> {
        self.plug_respawn_dragon(dimension)
    }

    fn spawning(&mut self, dimension: pl::Dimension, group: pl::SpawnGroup) -> pl::Spawning {
        self.plug_spawning(dimension, group)
    }

    fn set_spawning(&mut self, dimension: pl::Dimension, group: pl::SpawnGroup, to: Option<pl::Spawning>) -> Result<pl::deeds::Deed, String> {
        self.plug_set_spawning(dimension, group, to)
    }

    fn find_way(&mut self, id: i32, to: pl::Vec3) -> Result<pl::FoundWay, String> {
        self.plug_find_way(id, [to.x, to.y, to.z])
    }

    fn killer(&mut self, id: i32) -> Option<i32> {
        if !self.plug_find(id) {
            return None;
        }
        match self.mobs.list.get(&id) {
            Some(m) => self.mob_kill_credit(m),
            None => self.kill_credit(id),
        }
    }

    fn spawn_reason(&mut self, id: i32) -> Option<&'static str> {
        if !self.plug_find(id) {
            return None;
        }
        self.mobs.list.get(&id).filter(|m| m.t.has(mob::MobType::LIVING)).map(|m| m.first_reason().name())
    }

    fn walk_to(&mut self, id: i32, to: pl::Vec3, speed: f64) -> Result<bool, String> {
        self.plug_walker(id)?;
        self.with_mob(id, |m, cx| mob::errand::send(m, cx, [to.x, to.y, to.z], speed)).unwrap_or_else(|| Err(pl::fails::NO_ENTITY.into()))
    }

    fn is_walking(&mut self, id: i32) -> bool {
        self.plug_find(id) && self.mobs.list.get(&id).is_some_and(|m| m.errand.is_some())
    }

    fn stop_walking(&mut self, id: i32) {
        if self.plug_find(id) {
            if let Some(m) = self.mobs.list.get_mut(&id) {
                mob::errand::call_off(m);
            }
        }
    }

    fn look_at(&mut self, id: i32, at: pl::Vec3) -> Result<(), String> {
        self.plug_walker(id)?;
        let m = self.mobs.list.get_mut(&id).unwrap();
        if m.no_ai {
            return Err("it does not think (NoAI)".into());
        }
        mob::nav::look_at(m, [at.x, at.y, at.z]);
        Ok(())
    }

    fn swing_arm(&mut self, entity: i32, hand: pl::Hand) -> Result<(), String> {
        self.plug_swing_arm(entity, hand)
    }

    fn spawn_npc(&mut self, plugin: &str, at: pl::Location, npc: &pl::Npc) -> Result<i32, String> {
        self.plug_spawn_npc(plugin, at, npc)
    }

    fn npc(&mut self, entity: i32) -> Option<pl::Npc> {
        self.plug_npc(entity)
    }

    fn set_npc(&mut self, plugin: &str, entity: i32, npc: &pl::Npc) -> Result<(), String> {
        self.plug_set_npc(plugin, entity, npc)
    }

    fn attack_target(&mut self, id: i32) -> Option<i32> {
        self.plug_find(id).then(|| mob::errand::goes_after(self.mobs.list.get(&id)?)).flatten()
    }

    fn set_attack_target(&mut self, id: i32, target: Option<i32>) -> Result<(), String> {
        self.plug_mob(id)?;
        self.with_mob(id, |m, cx| mob::errand::set_target(m, cx, target)).unwrap_or_else(|| Err(pl::fails::NO_ENTITY.into()))
    }

    fn set_task(&mut self, id: i32, task: Option<&pl::MobTask>) -> Result<(), String> {
        self.plug_set_task(id, task)
    }

    fn get_task(&mut self, id: i32) -> Option<pl::MobTask> {
        self.plug_task(id)
    }

    fn set_fighter(&mut self, id: i32, fighter: Option<&pl::Fighter>) -> Result<(), String> {
        self.plug_set_fighter(id, fighter)
    }

    fn get_fighter(&mut self, id: i32) -> Option<pl::Fighter> {
        self.plug_fighter(id)
    }

    fn attribute(&mut self, id: i32, name: &str) -> Option<f64> {
        if !self.plug_find(id) {
            return None;
        }
        self.attr_value(id, name)
    }

    fn enchantment_level(&mut self, id: i32, enchantment: &str) -> u8 {
        if !self.plug_find(id) {
            return 0;
        }
        let Some(e) = crate::game::enchant::by_key(&own_names::enchantment(enchantment)) else { return 0 };
        let slots = crate::game::enchant_fx::slots(e.key);
        let highest = |worn: &[ItemStack]| {
            let there = worn.iter().enumerate().filter(|(slot, _)| slots & 1 << slot != 0);
            there.map(|(_, s)| crate::game::enchant::level(s, e.key)).max().unwrap_or(0).clamp(0, 255) as u8
        };
        match (self.players.get(&id), self.mobs.list.get(&id)) {
            (Some(p), _) => highest(&p.equipment()),
            (_, Some(m)) => highest(&m.equipment[..=mob::slot::HEAD]),
            _ => 0,
        }
    }

    fn get_breath(&mut self, id: i32) -> Option<pl::Breath> {
        self.plug_breath(id)
    }

    fn set_breath(&mut self, id: i32, ticks: u32) -> Result<(), String> {
        self.plug_set_breath(id, ticks)
    }

    fn get_absorption(&mut self, id: i32) -> f32 {
        self.plug_absorption(id)
    }

    fn set_absorption(&mut self, id: i32, half_hearts: f32) -> Result<(), String> {
        self.plug_set_absorption(id, half_hearts)
    }

    fn rest_after_hurt(&mut self, id: i32) -> Option<u32> {
        self.plug_rest(id)
    }

    fn set_rest_after_hurt(&mut self, id: i32, ticks: Option<u32>) -> Result<(), String> {
        self.plug_set_rest(id, ticks)
    }

    fn set_attribute(&mut self, id: i32, name: &str, base: f64) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        self.set_attr_base(id, name, base)
    }

    fn add_bonus(&mut self, id: i32, attribute: &str, bonus: &pl::AttributeBonus) -> Result<(), String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        self.plug_add_bonus(id, attribute, bonus)
    }

    fn remove_bonus(&mut self, id: i32, attribute: &str, bonus: &str) -> Result<bool, String> {
        if !self.plug_find(id) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        self.plug_remove_bonus(id, attribute, bonus)
    }

    fn bonuses(&mut self, id: i32, attribute: &str) -> Vec<pl::AttributeBonus> {
        if self.plug_find(id) { self.plug_bonuses(id, attribute) } else { Vec::new() }
    }

    fn velocity(&mut self, id: i32) -> Option<pl::Vec3> {
        if !self.plug_find(id) {
            return None;
        }
        self.entity_velocity(id).map(|[x, y, z]| pl::Vec3 { x, y, z })
    }

    fn add_velocity(&mut self, id: i32, by: pl::Vec3) {
        if !self.plug_find(id) {
            return;
        }
        let by = [by.x, by.y, by.z];
        if self.players.get(&id).is_some() {
            // Who is pushed does not float of their own accord.
            self.cmd.conns.entry(id).or_default().above_ground = 0;
        }
        match self.players.get_mut(&id) {
            Some(p) => {
                // The server's own idea of how they move, which the next hit starts from.
                p.pushed(by);
                if p.snap.edition == crate::game::Edition::Bedrock {
                    // Bedrock's client can only be told a whole speed: how it last moved, and this.
                    let known = if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] };
                    p.send(Event::Velocity(std::array::from_fn(|i| known[i] + by[i])));
                } else {
                    p.send(Event::Impulse(by));
                }
            }
            None => self.add_entity_velocity(id, by),
        }
    }

    fn on_ground(&mut self, id: i32) -> bool {
        if !self.plug_find(id) {
            return false;
        }
        match self.players.get(&id) {
            Some(p) => p.on_ground(),
            None => self.mobs.list.get(&id).map(|m| m.on_ground).or_else(|| self.entities.get(&id).map(|e| e.on_ground)).unwrap_or(false),
        }
    }

    fn set_velocity(&mut self, id: i32, v: pl::Vec3) {
        if !self.plug_find(id) {
            return;
        }
        match self.players.get_mut(&id) {
            // A player's own client moves them: it is told to take this speed.
            Some(p) => p.thrown([v.x, v.y, v.z]),
            None => self.throw_entity(id, [v.x, v.y, v.z]),
        }
    }

    fn set_item_entity(&mut self, id: i32, item: &pl::ItemStack) -> Result<(), String> {
        if !self.plug_find(id) || !matches!(self.entities.get(&id).map(|e| &e.body), Some(Body::Item { .. })) {
            return Err(format!("entity {id} is not an item"));
        }
        if item.count == 0 {
            self.remove_light(id);
            Sim::broadcast(self, Event::EntitiesRemoved(vec![id]));
            return Ok(());
        }
        let new = game_stack(item)?;
        if new.is_empty() {
            return Err(crate::plugin::near::item(&item.id));
        }
        let Some(e) = self.entities.get_mut(&id) else { return Err(format!("entity {id} is not an item")) };
        if let Body::Item { stack, .. } = &mut e.body {
            *stack = new;
        }
        let snap = e.changed(id);
        Sim::broadcast(self, Event::EntityChanged { now: snap, was: None });
        Ok(())
    }

    // ---------- riding ----------

    fn mount(&mut self, id: i32, vehicle: i32) -> Result<(), String> {
        if !self.plug_find(vehicle) {
            return Err("no such vehicle".into());
        }
        let dim = self.dim();
        // A player far off in another dimension, or a mob of another one, is not here.
        let here = match self.players.get(&id) {
            Some(p) => p.snap.dim == dim,
            None => self.mobs.list.contains_key(&id) || self.entities.contains_key(&id),
        };
        if !here {
            return Err("no such entity in the vehicle's dimension".into());
        }
        if self.vehicle_of(id) == Some(vehicle) {
            return Ok(());
        }
        if self.start_riding(id, vehicle, true) { Ok(()) } else { Err("that cannot be ridden by it".into()) }
    }

    fn dismount(&mut self, id: i32) -> bool {
        if !self.plug_find(id) || self.vehicle_of(id).is_none() {
            return false;
        }
        self.stop_riding(id);
        true
    }

    fn vehicle(&mut self, id: i32) -> Option<i32> {
        if !self.plug_find(id) {
            return None;
        }
        self.vehicle_of(id)
    }

    fn passengers(&mut self, id: i32) -> Vec<i32> {
        if !self.plug_find(id) {
            return Vec::new();
        }
        self.passengers_of(id)
    }

    fn held_keys(&mut self, player: i32) -> Option<pl::HeldKeys> {
        use mob::vehicle::boat::key;
        let k = self.players.get(&player)?.ride_keys;
        let on = |b: u8| k & b != 0;
        Some(pl::HeldKeys { forward: on(key::UP), backward: on(key::DOWN), left: on(key::LEFT), right: on(key::RIGHT), jump: on(key::JUMP), sprint: on(key::SPRINT) })
    }

    // ---------- moving structures ----------

    fn spawn_structure(&mut self, blocks: &[pl::StructureBlock], at: pl::Location) -> Result<i32, String> {
        if blocks.is_empty() || blocks.len() > moving::MAX_PARTS {
            return Err(format!("a structure has 1 to {} blocks, not {}", moving::MAX_PARTS, blocks.len()));
        }
        let mut places = std::collections::BTreeSet::new();
        let mut parts = Vec::with_capacity(blocks.len());
        for b in blocks {
            let state = named_state(&b.block).filter(|&s| !crate::data::behavior::air(s)).ok_or_else(|| crate::plugin::near::block(&b.block))?;
            if !places.insert([b.x, b.y, b.z]) {
                return Err(format!("two blocks at {} {} {}", b.x, b.y, b.z));
            }
            if [b.x, b.y, b.z].iter().any(|v| v.unsigned_abs() > super::structure_contents::FAR) {
                return Err(format!("{} {} {} is too far from the middle", b.x, b.y, b.z));
            }
            parts.push(moving::Part::new([b.x, b.y, b.z], state));
        }
        let pos = pl::BlockPos { dimension: at.dimension, x: at.x.floor() as i32, y: at.y.floor() as i32, z: at.z.floor() as i32 };
        self.plug_block(pos)?;
        Ok(self.add_structure(parts, [at.x, at.y, at.z]))
    }

    fn lift_structure(&mut self, blocks: &[pl::BlockPos], middle: pl::BlockPos) -> Result<i32, String> {
        let mut places = std::collections::BTreeSet::new();
        for &b in blocks {
            if b.dimension != middle.dimension {
                return Err("the blocks are not all in one dimension".into());
            }
            if [b.x.abs_diff(middle.x), b.y.abs_diff(middle.y), b.z.abs_diff(middle.z)].iter().any(|&v| v > 512) {
                return Err(format!("{} {} {} is too far from the middle", b.x, b.y, b.z));
            }
            places.insert(self.plug_block(b)?);
        }
        let middle = self.plug_block(middle)?;
        self.lift_blocks(&places, middle)
    }

    fn drive_structure(&mut self, id: i32, motion: pl::StructureMotion) -> Result<(), String> {
        let (v, a) = (motion.velocity, motion.axis);
        let (velocity, axis) = ([v.x, v.y, v.z], [a.x, a.y, a.z]);
        if motion.degrees != 0.0 && turn::about(axis, 1.0).is_none() {
            return Err("the line it turns round has no direction".into());
        }
        self.plug_find(id);
        let still = velocity == [0.0; 3] && motion.degrees == 0.0;
        let m = self.structure_mut(id)?;
        moving::set_motion(m, if still { Motion::Still } else { Motion::Drive { velocity, axis, degrees: motion.degrees } });
        Ok(())
    }

    fn move_structure(&mut self, id: i32, to: pl::Vec3, turn: pl::Turn, ticks: u32) -> Result<(), String> {
        self.plug_find(id);
        let dim = self.dim();
        if !(dim.min_y() as f64..dim.max_y() as f64).contains(&to.y) || to.x.abs() >= 3e7 || to.z.abs() >= 3e7 {
            return Err("outside the world".into());
        }
        // (It may get to the land of others at once, before the areas are looked at again.)
        let part = |from: f64, to: f64| from + (to - from) / ticks.max(1) as f64;
        if self.mobs.list.get(&id).is_some_and(|m| moving::rushes(m.pos, [part(m.pos[0], to.x), part(m.pos[1], to.y), part(m.pos[2], to.z)])) {
            self.about_to_look();
            self.plug_find(id);
        }
        self.send_structure(id, [to.x, to.y, to.z], turn::normal([turn.x, turn.y, turn.z, turn.w]), ticks)
    }

    fn land_structure(&mut self, id: i32) -> Result<(), String> {
        self.plug_find(id);
        self.structure_mut(id)?;
        Sim::land_structure(self, id)
    }

    fn structure(&mut self, id: i32) -> Option<pl::Structure> {
        self.plug_find(id);
        let dim = self.dim();
        let m = self.structure_mut(id).ok()?;
        let ([x, y, z], s) = (m.pos, moving::of(m)?);
        let [tx, ty, tz, tw] = s.turn;
        Some(pl::Structure {
            at: pl::Location { dimension: api_dim(dim), x, y, z, yaw: 0.0, pitch: 0.0 },
            turn: pl::Turn { x: tx, y: ty, z: tz, w: tw },
            moving: s.motion != Motion::Still,
            blocks: s.parts.len() as u32,
            solid: s.solid().is_some(),
            hoppers: s.hoppers,
        })
    }

    fn structure_blocks(&mut self, id: i32) -> Vec<pl::StructureBlock> {
        self.plug_find(id);
        let Some(s) = self.structure_mut(id).ok().and_then(|m| moving::of(m)) else { return Vec::new() };
        s.parts.iter().map(|p| pl::StructureBlock { x: p.at[0], y: p.at[1], z: p.at[2], block: state_string(p.state) }).collect()
    }

    fn structures(&mut self) -> Vec<i32> {
        if self.apart.is_some() {
            self.whole_for_plugins();
        }
        self.all_structures()
    }

    fn set_structure_clicks(&mut self, id: i32, blocks: &pl::StructureClicks) -> Result<(), String> {
        let these: std::collections::BTreeSet<[i32; 3]> = match blocks {
            pl::StructureClicks::These(l) => l.iter().map(|p| [p.x, p.y, p.z]).collect(),
            _ => Default::default(),
        };
        let s = self.find_structure(id)?;
        if let Some([x, y, z]) = these.iter().find(|&&p| s.part(p).is_none()) {
            return Err(format!("the structure has no block at {x} {y} {z}"));
        }
        s.set_clicks(matches!(blocks, pl::StructureClicks::All), &these);
        Ok(())
    }

    fn set_structure_solid(&mut self, id: i32, solid: bool) -> Result<(), String> {
        let s = self.find_structure(id)?;
        if s.solid().is_some() != solid {
            s.set_solid(solid);
            if solid {
                self.solid_at_once();
            }
        }
        Ok(())
    }

    fn set_structure_hoppers(&mut self, id: i32, reach: bool) -> Result<(), String> {
        self.find_structure(id)?.hoppers = reach;
        Ok(())
    }

    fn structure_standing(&mut self, id: i32) -> Vec<i32> {
        self.plug_find(id);
        self.standing_on(id)
    }

    fn raycast_structures(&mut self, start: pl::Location, direction: pl::Vec3, distance: f64) -> Option<pl::StructureHit> {
        let d = [direction.x, direction.y, direction.z];
        let long = d.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !(long.is_finite() && long > 1.0e-9) || !self.plug_peek(start.dimension) {
            return None;
        }
        let from = [start.x, start.y, start.z];
        let to = std::array::from_fn(|a| from[a] + d[a] / long * distance);
        let (id, met) = self.structure_on_line(from, to, |_| true)?;
        self.api_structure_hit(id, met, from, to)
    }

    fn structure_point(&mut self, id: i32, p: pl::Vec3) -> Option<pl::Vec3> {
        self.plug_find(id);
        let m = self.structure_mut(id).ok()?;
        let [x, y, z] = moving::of(m)?.out(m.pos, [p.x, p.y, p.z]);
        Some(pl::Vec3 { x, y, z })
    }

    fn structure_block_at(&mut self, pos: pl::StructurePos) -> Option<String> {
        self.part_block(pos)
    }

    fn set_structure_block(&mut self, pos: pl::StructurePos, block: Option<&str>) -> Result<(), String> {
        self.set_part_block(pos, block)
    }

    fn structure_container(&mut self, pos: pl::StructurePos) -> Option<Vec<Option<pl::ItemStack>>> {
        self.part_container(pos)
    }

    fn set_structure_slot(&mut self, pos: pl::StructurePos, slot: u32, item: Option<&pl::ItemStack>) -> Result<(), String> {
        self.part_slot(pos, slot, item)
    }

    fn structure_insert(&mut self, pos: pl::StructurePos, item: &pl::ItemStack, side: Option<pl::Direction>) -> Result<Option<pl::ItemStack>, String> {
        self.part_insert(pos, item, side)
    }

    fn structure_extract(&mut self, pos: pl::StructurePos, id: Option<&str>, count: u8, side: Option<pl::Direction>) -> Result<Option<pl::ItemStack>, String> {
        self.part_extract(pos, id, count, side)
    }

    fn structure_data(&mut self, pos: pl::StructurePos) -> Option<String> {
        self.part_data(pos)
    }

    fn merge_structure_data(&mut self, pos: pl::StructurePos, data: &str) -> Result<(), String> {
        self.merge_part_data(pos, data)
    }

    // ---------- models ----------

    fn spawn_model(&mut self, model: &str, at: pl::Location, pose: pl::ModelPose) -> Result<i32, String> {
        let reg = content::get().ok_or_else(|| format!("unknown model {model}"))?;
        let m = reg.model(model).ok_or_else(|| format!("unknown model {model}"))?;
        self.plug_enter(at.dimension)?;
        let id = self.summon_nbt("item_display", [at.x, at.y, at.z], &Compound::new()).ok_or("the model could not be put there")?;
        let look = Look { model: m.id.clone(), pose: [models::wrap(pose.x), models::wrap(pose.y)], axis: 1, spin: 0.0 };
        if let Some(e) = self.mobs.list.get_mut(&id) {
            (e.yaw, e.pitch) = (0.0, 0.0);
            shown::set_item(e, m.stack(reg.carrier, &look));
            e.data.set(dmeta::DISPLAY_RIGHT_ROTATION, DataValue::Quat(models::RIGHT_ROTATION));
            turn_model(e, &look, 0.0, 0);
        }
        Ok(id)
    }

    fn model_of(&mut self, id: i32) -> Option<String> {
        if !self.plug_find(id) {
            return None;
        }
        self.mobs.list.get(&id).and_then(|e| model_look(e)).map(|l| l.model)
    }

    fn pose_model(&mut self, id: i32, pose: pl::ModelPose) -> Result<(), String> {
        let (reg, mut look) = self.plug_model(id)?;
        look.pose = [models::wrap(pose.x), models::wrap(pose.y)];
        let m = reg.model(&look.model).ok_or_else(|| format!("unknown model {}", look.model))?;
        let spin = self.plugins.spinning.get_mut(&id);
        let angle = spin.as_ref().map_or(0.0, |s| s.angle);
        if let Some(s) = spin {
            // Sent again, from the new pose, on the next tick.
            s.due = 0;
        }
        let e = self.mobs.list.get_mut(&id).ok_or(pl::fails::NO_ENTITY)?;
        shown::set_item(e, m.stack(reg.carrier, &look));
        turn_model(e, &look, angle, 0);
        Ok(())
    }

    fn spin_model(&mut self, id: i32, axis: pl::ModelAxis, degrees: f32) -> Result<(), String> {
        let (reg, mut look) = self.plug_model(id)?;
        let axis = match axis {
            pl::ModelAxis::X => 0,
            pl::ModelAxis::Y => 1,
            pl::ModelAxis::Z => 2,
        };
        let same_axis = look.axis == axis;
        (look.axis, look.spin) = (axis, degrees);
        let m = reg.model(&look.model).ok_or_else(|| format!("unknown model {}", look.model))?;
        let dim = self.dim();
        let e = self.mobs.list.get_mut(&id).ok_or(pl::fails::NO_ENTITY)?;
        shown::set_item(e, m.stack(reg.carrier, &look));
        if degrees == 0.0 {
            // A model that stops stands as it was put (Bedrock clients cannot keep an angle).
            self.plugins.spinning.remove(&id);
            turn_model(e, &look, 0.0, 0);
        } else {
            let s = self.plugins.spinning.entry(id).or_insert(pl::Spin { dim, angle: 0.0, due: 0 });
            if !same_axis {
                s.angle = 0.0;
            }
            (s.dim, s.due) = (dim, 0);
        }
        Ok(())
    }

    fn play_animation(&mut self, id: i32, name: Option<&str>) -> Result<(), String> {
        let there = self.plug_find(id);
        if self.players.contains_key(&id) {
            return self.play_move(id, name);
        }
        // (Whose animation it is is told by the mob.)
        let name = name.map(|n| n.rsplit(':').next().unwrap_or(n));
        let m = self.mobs.list.get_mut(&id).filter(|_| there).ok_or_else(|| format!("entity {id} is not a mob"))?;
        match name {
            Some(name) => m.play(name),
            None => m.stop_playing(),
        }
    }

    // ---------- blocks ----------

    fn get_block(&mut self, pos: pl::BlockPos) -> String {
        if !self.plug_peek_at_blocks(pos.dimension) {
            return "minecraft:air".into();
        }
        // (Nobody waits for land that is still to be made because a plugin looks at it. It is on its way then.)
        let state = crate::world::ready::without_waiting(|| self.world.get_block(pos.x, pos.y, pos.z));
        state_string(state.unwrap_or(ids::AIR))
    }

    fn set_block(&mut self, pos: pl::BlockPos, block: &str) -> Result<(), String> {
        let at = self.plug_block(pos)?;
        let b = block_input(block)?;
        if let Some(done) = self.plug_set_whole(at, b.state) {
            self.send_block_changes();
            return done;
        }
        let old = self.world.get_block(pos.x, pos.y, pos.z);
        self.place_input(&b, at, false);
        self.update_neighbours_on_block_set(at, old);
        self.send_block_changes();
        Ok(())
    }

    fn fill_blocks(&mut self, from: pl::BlockPos, to: pl::BlockPos, block: &str) -> Result<u32, String> {
        self.plug_fill_blocks(from, to, block)
    }

    fn read_blocks(&mut self, from: pl::BlockPos, to: pl::BlockPos) -> Result<pl::BlockArea, String> {
        self.plug_read_blocks(from, to)
    }

    fn set_blocks(&mut self, at: pl::BlockPos, area: &pl::BlockArea, how: pl::AreaPlacing) -> Result<u32, String> {
        self.plug_set_blocks(at, area, how)
    }

    fn turned_block(&self, block: &str, turn: pl::TemplateTurn, mirror: pl::TemplateMirror) -> Result<String, String> {
        plugin_areas::turned_block(block, turn, mirror)
    }

    fn set_block_property(&mut self, pos: pl::BlockPos, name: &str, value: &str) -> Result<(), String> {
        let at = self.plug_block(pos)?;
        let old = self.bs(at);
        let block = registry().block_of(old);
        let Some(property) = block.props.iter().find(|p| p.name == name) else {
            return Err(format!("{} has no property {name}", block.id()));
        };
        if !property.values.contains(&value) {
            return Err(format!("the property {name} of {} cannot be {value}: it is one of {}", block.id(), property.values.join(", ")));
        }
        let state = crate::game::kind::set_str(old, name, value);
        if state != old {
            // (The same block as before: what it holds stays.)
            self.set_block_flags(at, state, update::fl::ALL);
            self.send_block_changes();
        }
        Ok(())
    }

    fn whole_block(&mut self, pos: pl::BlockPos) -> Vec<pl::BlockPos> {
        self.plug_whole_block(pos)
    }

    fn sit_down(&mut self, id: i32, pos: pl::BlockPos, seat: u32) -> Result<(), String> {
        self.plug_sit_down(id, pos, seat)
    }

    fn sitters(&mut self, pos: pl::BlockPos) -> Vec<Option<i32>> {
        self.plug_sitters(pos)
    }

    fn sit_at(&mut self, id: i32, at: pl::Location) -> Result<(), String> {
        self.plug_sit_at(id, at)
    }

    fn set_pose(&mut self, id: i32, pose: Option<pl::BodyPose>) -> Result<(), String> {
        self.plug_set_pose(id, pose)
    }

    fn pose(&self, id: i32) -> Option<pl::BodyPose> {
        self.plug_pose(id)
    }

    fn fluid(&mut self, pos: pl::BlockPos) -> Option<pl::Fluid> {
        let at = self.plug_block(pos).ok()?;
        self.fluid_facts(at)
    }

    fn take_fluid(&mut self, pos: pl::BlockPos) -> Option<String> {
        let at = self.plug_block(pos).ok()?;
        let taken = self.scoop(at)?;
        self.send_block_changes();
        Some(taken.into())
    }

    fn place_fluid(&mut self, pos: pl::BlockPos, fluid: &str) -> Result<bool, String> {
        let kind = match fluid.strip_prefix("minecraft:").unwrap_or(fluid) {
            "water" => crate::data::behavior::WATER,
            "lava" => crate::data::behavior::LAVA,
            own => crate::game::fluid::kind_of(own).ok_or_else(|| format!("{fluid} is not a fluid: it is minecraft:water, minecraft:lava or one of a plugin's"))?,
        };
        let at = self.plug_block(pos)?;
        // (A bucket can be emptied into a source of the same: that would be lost.)
        let there = crate::game::fluid::of(self.bs(at));
        let full = there.source && there.kind == kind;
        let poured = !full && self.empty_contents(None, kind, None, at, None);
        self.send_block_changes();
        Ok(poured)
    }

    fn break_block(&mut self, pos: pl::BlockPos, drops: bool) -> bool {
        let Ok(at) = self.plug_block(pos) else { return false };
        let broke = self.destroy_block_world(at, drops, 512);
        self.send_block_changes();
        broke
    }

    fn break_block_as(&mut self, plugin: &str, player: i32, pos: pl::BlockPos) -> Result<(), String> {
        let at = self.plug_block(pos)?;
        let dim = self.dim();
        let p = self.players.get(&player).ok_or(pl::fails::NO_PLAYER)?;
        if p.snap.dim != dim {
            return Err("the player is in another dimension".into());
        }
        let state = self.bs(at);
        let info = registry().info(state);
        if info.has(flag::AIR) {
            return Err("there is no block there".into());
        }
        if info.hardness < 0.0 && p.gamemode != 1 || !self.may_break(player, at) {
            return Err("the player cannot break that block".into());
        }
        let block = registry().block_index(state);
        self.plugins.breaks.push(pl::BreakAs { plugin: plugin.into(), player, dim, pos: at, block });
        Ok(())
    }

    fn block_data(&mut self, pos: pl::BlockPos) -> Option<String> {
        let at = self.plug_block_itself(pos).ok()?;
        self.data_get_root(&DataTarget::Block(at)).ok().map(snbt)
    }

    fn merge_block_data(&mut self, pos: pl::BlockPos, data: &str) -> Result<(), String> {
        let patch = parse_snbt(data)?;
        let target = DataTarget::Block(self.plug_block_itself(pos)?);
        let mut root = self.data_get_root(&target).map_err(|_| "that block has no data".to_string())?;
        commands::data::merge(&mut root, &patch);
        self.data_put_root(&target, root).map_err(|e| e.msg().to_plain())
    }

    fn sign_lines(&mut self, pos: pl::BlockPos, back: bool) -> Option<Vec<String>> {
        let at = self.plug_block_itself(pos).ok()?;
        self.sign_says(at, !back)
    }

    fn set_sign_lines(&mut self, pos: pl::BlockPos, lines: &[String], back: bool) -> Result<(), String> {
        let at = self.plug_block_itself(pos)?;
        self.write_sign(at, !back, lines)
    }

    fn get_data(&mut self, plugin: &str, on: pl::DataHolder, key: &str) -> Option<String> {
        self.kept_data(on, |data| kept_by(data, plugin)?.str(key).map(String::from))
    }

    fn set_data(&mut self, plugin: &str, on: pl::DataHolder, key: &str, value: Option<&str>) -> Result<(), String> {
        if key.is_empty() || key.len() > 256 {
            return Err("a key has 1 to 256 bytes".into());
        }
        match on {
            pl::DataHolder::Block(pos) => {
                let p @ [x, y, z] = self.plug_block_itself(pos)?;
                let block = registry().block_of(self.bs(p)).name;
                let ty = crate::data::block_entities::of_block(block).ok_or_else(|| format!("{block} keeps no data"))?;
                // (One in use is saved from its live copy.)
                if let Some(c) = self.containers.get_mut(&p) {
                    keep_in(&mut c.rest, plugin, key, value)?;
                    c.version = c.version.wrapping_add(1);
                } else {
                    let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
                    keep_in(&mut be, plugin, key, value)?;
                    self.world.set_block_entity_quiet(x, y, z, ty, be);
                }
                Ok(())
            }
            pl::DataHolder::Entity(id) => {
                if self.players.contains_key(&id) {
                    return Err("no data is kept on players: use storage-set with the player's uuid".into());
                }
                if !self.plug_find(id) {
                    return Err(pl::fails::NO_ENTITY.into());
                }
                let m = self.mob_mut(id).ok_or(pl::fails::NO_ENTITY)?;
                let mut data = m.custom_data.take().map(|d| *d).unwrap_or_default();
                let done = keep(&mut data, plugin, key, value);
                m.custom_data = (!data.0.is_empty()).then(|| Box::new(data));
                done
            }
            pl::DataHolder::Structure(pos) => self.part_keep(pos, plugin, key, value),
        }
    }

    fn item_in_use(&mut self, player: i32) -> Option<pl::ItemUse> {
        self.plug_item_in_use(player)
    }

    fn wear_item(&mut self, player: i32, hand: pl::Hand, amount: u16) -> Result<bool, String> {
        self.plug_wear_item(player, hand, amount)
    }

    fn set_item_cooldown(&mut self, player: i32, item: &str, ticks: u32) -> Result<(), String> {
        self.plug_set_cooldown(player, item, ticks)
    }

    fn item_cooldown(&mut self, player: i32, item: &str) -> u32 {
        self.plug_cooldown(player, item)
    }

    fn shoot(&mut self, shooter: i32, shot: &pl::Shot) -> Result<i32, String> {
        self.plug_shoot(shooter, shot)
    }

    fn data_keys(&mut self, plugin: &str, on: pl::DataHolder) -> Vec<String> {
        let mut keys = self.kept_data(on, |data| Some(kept_by(data, plugin)?.0.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>())).unwrap_or_default();
        keys.sort_unstable();
        keys
    }

    fn redstone_power(&mut self, pos: pl::BlockPos) -> u8 {
        let Ok(at) = self.plug_block(pos) else { return 0 };
        self.power_at_block(at)
    }

    fn set_redstone_output(&mut self, pos: pl::BlockPos, power: u8) -> Result<(), String> {
        let at = self.plug_block_itself(pos)?;
        let state = self.bs(at);
        if !registry().is_custom(state) || !Sim::plugin_emits(state) {
            return Err(format!("{} does not give off redstone", state_string(state)));
        }
        let key = (self.dim(), at);
        if self.plugins.redstone.given.get(&key).copied().unwrap_or(0) == power {
            return Ok(());
        }
        if power == 0 {
            self.plugins.redstone.given.remove(&key);
        } else {
            self.plugins.redstone.given.insert(key, power.min(15));
        }
        // As when a lever is pulled: the blocks around hear of it, and what they do is seen.
        self.update_neighbors_at(at, crate::game::kind::block(state));
        self.send_block_changes();
        Ok(())
    }

    fn set_side_redstone_output(&mut self, pos: pl::BlockPos, side: pl::Direction, power: u8) -> Result<(), String> {
        let at = self.plug_block_itself(pos)?;
        let state = self.bs(at);
        if !registry().is_custom(state) || !Sim::plugin_emits(state) {
            return Err(format!("{} does not give off redstone", state_string(state)));
        }
        let key = (self.dim(), at);
        let d = game_direction(side);
        let mut sides = self.plugins.redstone.sides.get(&key).copied().unwrap_or([0; 6]);
        if sides[d as usize] == power.min(15) {
            return Ok(());
        }
        sides[d as usize] = power.min(15);
        if sides == [0; 6] {
            self.plugins.redstone.sides.remove(&key);
        } else {
            self.plugins.redstone.sides.insert(key, sides);
        }
        // The block on that side hears of it, and what it powers through itself.
        let next = super::update::rel(at, d);
        self.update_neighbors_at(at, crate::game::kind::block(state));
        self.update_neighbors_at(next, crate::game::kind::block(self.bs(next)));
        self.send_block_changes();
        Ok(())
    }

    fn side_redstone_power(&mut self, pos: pl::BlockPos, side: pl::Direction) -> u8 {
        let Ok(at) = self.plug_block(pos) else { return 0 };
        let d = game_direction(side);
        self.get_signal(super::update::rel(at, d), d).clamp(0, 15) as u8
    }

    fn highest_block(&mut self, dimension: pl::Dimension, x: i32, z: i32) -> Option<i32> {
        if !self.plug_peek_at_blocks(dimension) {
            return None;
        }
        let top = self.world.with_loaded_chunk(ChunkPos::of_block(x, z), |c| c.top(crate::world::chunk::HM_WORLD_SURFACE, x, z))?;
        (top > self.dim().min_y()).then(|| top - 1)
    }

    fn biome(&mut self, pos: pl::BlockPos) -> String {
        let id = if self.plug_peek_at_blocks(pos.dimension) {
            self.world.with_loaded_chunk(ChunkPos::of_block(pos.x, pos.z), |c| c.biome(pos.x, pos.y, pos.z))
        } else {
            None
        };
        crate::data::start_files::full(id.and_then(|i| registry().biomes.get(i as usize)).map_or("plains", |b| b.0))
    }

    fn portal_exit(&mut self, pos: pl::BlockPos) -> Result<Option<pl::BlockPos>, String> {
        self.plug_portal_exit(pos)
    }

    fn is_loaded(&mut self, pos: pl::BlockPos) -> bool {
        self.plug_peek_at_blocks(pos.dimension) && self.world.is_loaded(ChunkPos::of_block(pos.x, pos.z))
    }

    fn is_in_play(&mut self, pos: pl::BlockPos) -> bool {
        self.plug_peek(pos.dimension) && self.entities_loaded((pos.x >> 4, pos.z >> 4))
    }

    fn block_hardness(&mut self, block: &str) -> Option<f32> {
        Some(registry().info(named_state(block)?).hardness)
    }

    fn block_info(&mut self, block: &str) -> Option<pl::BlockInfo> {
        let state = named_state(block)?;
        let (r, tags) = (registry(), crate::data::items::tags());
        let (info, index) = (r.info(state), r.block_index(state));
        let tagged = |t: &str| tags.block(t).is_some_and(|b| b.contains(index));
        let tools = [("pickaxe", pl::ToolKind::Pickaxe), ("axe", pl::ToolKind::Axe), ("shovel", pl::ToolKind::Shovel), ("hoe", pl::ToolKind::Hoe)];
        let boxes = &r.shapes[info.shape as usize];
        Some(pl::BlockInfo {
            hardness: info.hardness,
            blast_resistance: crate::data::items::block_extra(index).blast_resistance,
            light: info.emission,
            tool: tools.into_iter().find(|(t, _)| tagged(&format!("mineable/{t}"))).map(|(_, k)| k),
            needs: if !info.has(flag::REQUIRES_TOOL) {
                pl::ToolLevel::Hand
            } else if tagged("needs_diamond_tool") {
                pl::ToolLevel::Diamond
            } else if tagged("needs_iron_tool") {
                pl::ToolLevel::Iron
            } else if tagged("needs_stone_tool") {
                pl::ToolLevel::Stone
            } else {
                pl::ToolLevel::Wood
            },
            solid: !boxes.is_empty(),
            full_cube: boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            replaceable: info.has(flag::REPLACEABLE),
        })
    }

    fn block_boxes(&mut self, block: &str, kind: pl::BlockBoxesKind) -> Option<Vec<pl::BlockBox>> {
        let state = named_state(block)?;
        let at = |x: f64, y: f64, z: f64| pl::Vec3 { x, y, z };
        let of = |b: [f64; 6]| pl::BlockBox { from: at(b[0], b[1], b[2]), to: at(b[3], b[4], b[5]) };
        Some(match kind {
            pl::BlockBoxesKind::Solid => crate::game::collide::shape_at(state, [0; 3]).iter().map(|b| of(b.map(f64::from))).collect(),
            pl::BlockBoxesKind::Outline => crate::data::outlines::boxes(state, [0; 3]).map(of).collect(),
        })
    }

    fn show_cracks(&mut self, pos: pl::BlockPos, progress: Option<f32>) -> Result<(), String> {
        let at = self.plug_block_itself(pos)?;
        match progress {
            None => self.machine_cracks_gone(at),
            Some(_) if registry().info(self.bs(at)).has(flag::AIR) => return Err("there is no block there".into()),
            Some(p) => {
                part_of_whole("the cracks of a block", p);
                self.machine_cracks(at, p)
            }
        }
        Ok(())
    }

    // ---------- whole chunks ----------

    fn reads(&mut self) -> Option<Arc<dyn pl::jobs::Reads>> {
        Some(self.worlds.clone())
    }

    fn read_chunk(&mut self, at: pl::ChunkPos) -> Option<pl::ChunkBlocks> {
        pl::jobs::Reads::read_chunk(&*self.worlds, at)
    }

    fn saved_regions(&mut self, dimension: pl::Dimension) -> Vec<(i32, i32)> {
        pl::jobs::Reads::saved_regions(&*self.worlds, dimension)
    }

    fn saved_chunks(&mut self, dimension: pl::Dimension, rx: i32, rz: i32) -> Vec<pl::ChunkPos> {
        pl::jobs::Reads::saved_chunks(&*self.worlds, dimension, rx, rz)
    }

    fn changed_chunks(&mut self, dimension: pl::Dimension, since: u64) -> pl::ChunkChanges {
        pl::jobs::Reads::changed_chunks(&*self.worlds, dimension, since)
    }

    // ---------- pictures and maps ----------

    fn channel_opened(&mut self, channel: &str) {
        // (Those who join later are told as they do.)
        Sim::broadcast(self, Event::ToMod { channel: mods::REGISTER.into(), data: channel.as_bytes().into() });
    }

    fn mod_channels(&self, id: i32) -> Vec<String> {
        self.players.get(&id).map_or_else(Vec::new, |p| p.mod_channels.clone())
    }

    fn send_to_mod(&mut self, id: i32, channel: &str, data: Vec<u8>) -> Result<(), String> {
        let p = self.players.get(&id).ok_or(pl::fails::NO_PLAYER)?;
        if p.snap.edition != Edition::Java {
            return Err("only Java's game can have mods".into());
        }
        p.send(Event::ToMod { channel: channel.into(), data: data.into() });
        Ok(())
    }

    fn show_picture(&mut self, plugin: &str, id: i32, name: &str, picture: &pl::ScreenPicture) -> Result<(), String> {
        if !self.can_show_pictures(id) {
            return Err("this player cannot see pictures (those who took the server's resource pack can)".into());
        }
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let sc = &mut self.plugins.screens;
        let shown = sc.pictures.entry(id).or_default();
        let key = (plugin.to_string(), name.to_string());
        // (What was an item under this name is a picture like any other from now on.)
        if sc.items.get_mut(&id).is_some_and(|i| i.remove(&key).is_some()) {
            shown.remove(&key);
        }
        let items = sc.items.get(&id);
        // (Those over the bars are counted by themselves: a map does not take their place.)
        let full = match picture.corner {
            on @ (pl::ScreenCorner::Hearts | pl::ScreenCorner::HungerBar | pl::ScreenCorner::BesideHotbar) => {
                shown.iter().filter(|(k, p)| p.corner == on && !items.is_some_and(|i| i.contains_key(*k))).count() >= 2
            }
            _ => shown.iter().filter(|(k, p)| !pictures::on_a_bar(p) && !items.is_some_and(|i| i.contains_key(*k))).count() >= 4,
        };
        match shown.get(&key) {
            Some(old) if pl::pictures::same(old, picture) => return Ok(()),
            None if full => return Err("a player has at most 4 pictures on the screen, 2 on each bar and 2 beside the hotbar".into()),
            _ => {}
        }
        shown.insert(key, picture.clone());
        p.send(Event::Cmd(Arc::new(CmdEvent::Pictures(shown.values().cloned().collect()))));
        Ok(())
    }

    fn show_item(&mut self, plugin: &str, id: i32, name: &str, item: pl::item_pictures::OnScreen) -> Result<(), String> {
        self.plug_show_item(plugin, id, name, item)
    }

    fn hide_picture(&mut self, plugin: &str, id: i32, name: &str) {
        self.item_gone(plugin, id, name);
        let Some(shown) = self.plugins.screens.pictures.get_mut(&id) else { return };
        if shown.remove(&(plugin.to_string(), name.to_string())).is_none() {
            return;
        }
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(CmdEvent::Pictures(shown.values().cloned().collect()))));
        }
        if shown.is_empty() {
            self.plugins.screens.pictures.remove(&id);
        }
    }

    fn show_full_picture(&mut self, plugin: &str, id: i32, picture: pl::FullPicture) -> Result<(), String> {
        if !self.can_show_pictures(id) {
            return Err("this player cannot see pictures (those who took the server's resource pack can)".into());
        }
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let full = &mut self.plugins.screens.full_pictures;
        if full.get(&id).is_some_and(|by| by != plugin) {
            return Err("another plugin's picture fills this player's screen".into());
        }
        pictures::check_full(&picture, p.snap.edition == Edition::Bedrock)?;
        full.insert(id, plugin.to_string());
        // (The connection makes of it what the client is sent, when the line has room for it.)
        p.send(Event::Cmd(Arc::new(CmdEvent::FullPicture(Some(Arc::new(picture))))));
        Ok(())
    }

    fn hide_full_picture(&mut self, plugin: &str, id: i32) {
        let full = &mut self.plugins.screens.full_pictures;
        if full.get(&id).is_some_and(|by| by == plugin) {
            full.remove(&id);
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Cmd(Arc::new(CmdEvent::FullPicture(None))));
            }
        }
    }

    fn can_show_pictures(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.has_pack) && content::get().is_some_and(|c| c.pictures)
    }

    fn new_map(&mut self, plugin: &str) -> Result<i32, String> {
        Ok(self.maps.add(map::MapData::of_plugin(plugin)))
    }

    fn draw_map(&mut self, plugin: &str, id: i32, x: u8, y: u8, width: u8, pixels: &[u32]) -> Result<(), String> {
        let m = self.plug_map(plugin, id)?;
        for (i, &c) in pixels.iter().enumerate() {
            let c = if c >> 31 == 1 { map::nearest(c) } else { 0 };
            m.update_color(x as usize + i % width as usize, y as usize + i / width as usize, c);
        }
        Ok(())
    }

    fn set_map_markers(&mut self, plugin: &str, id: i32, markers: &[pl::MapMarker]) -> Result<(), String> {
        let mut list = Vec::with_capacity(markers.len());
        for k in markers {
            let ty = map::decoration_id(&k.icon).ok_or_else(|| format!("\"{}\" is not a map marker", k.icon))?;
            // Half pixels from the middle.
            let at = |v: f32| ((v - 64.0) * 2.0).round().clamp(-128.0, 127.0) as i8;
            let rot = ((k.rotation.rem_euclid(360.0) / 22.5).round() as i32 & 15) as u8;
            let name = k.label.as_ref().filter(|l| !l.is_empty()).map(|l| Text::plain(l.as_str()).0);
            list.push(map::Deco { ty, x: at(k.x), y: at(k.y), rot, name });
        }
        self.plug_map(plugin, id)?.set_markers(list);
        Ok(())
    }

    // ---------- the world ----------

    fn spawn_location(&self) -> pl::Location {
        let ((x, y, z), at) = (self.world.spawn(), self.world.spawn_point());
        pl::Location { dimension: api_dim(at.dim), x, y, z, yaw: at.yaw, pitch: at.pitch }
    }

    fn set_spawn_location(&mut self, to: pl::Location) -> Result<(), String> {
        self.plug_set_spawn(to)
    }

    fn border(&self, dimension: pl::Dimension) -> Option<pl::Border> {
        self.plug_border(dimension)
    }

    fn set_border(&mut self, dimension: pl::Dimension, border: &pl::Border) -> Result<(), String> {
        self.plug_set_border(dimension, border)
    }

    fn player_border(&self, id: i32) -> Option<pl::Border> {
        self.plug_player_border(id)
    }

    fn set_player_border(&mut self, id: i32, border: Option<&pl::Border>) -> Result<(), String> {
        self.plug_set_player_border(id, border)
    }

    fn roll_loot(&mut self, table: &str, at: pl::Location, who: Option<i32>, luck: f32) -> Result<Vec<pl::ItemStack>, String> {
        self.plug_roll_loot(table, at, who, luck)
    }

    fn find_place(&mut self, near: pl::BlockPos, kind: pl::PlaceKind, what: &str) -> Result<pl::Finder, String> {
        self.plug_find_place(near, kind, what)
    }

    fn set_biome(&mut self, from: pl::BlockPos, to: pl::BlockPos, biome: &str) -> Result<u32, String> {
        self.plug_set_biome(from, to, biome)
    }

    fn light(&mut self, pos: pl::BlockPos) -> Option<pl::LightLevel> {
        self.plug_light(pos)
    }

    fn respawn_point(&self, id: i32) -> Option<pl::Location> {
        self.plug_respawn_point(id)
    }

    fn set_respawn_point(&mut self, id: i32, to: Option<pl::Location>) -> Result<(), String> {
        self.plug_set_respawn_point(id, to)
    }

    fn statistic(&self, id: i32, kind: &str, what: &str) -> Result<i32, String> {
        self.plug_statistic(id, kind, what)
    }

    fn statistics(&self, id: i32) -> Vec<(String, String, i32)> {
        self.plug_statistics(id)
    }

    fn statistic_of(&mut self, uuid: &str, kind: &str, what: &str) -> Result<i32, String> {
        self.plug_statistic_of(uuid, kind, what)
    }

    fn top_statistic(&mut self, most: u32, kind: &str, what: &str) -> Result<Vec<pl::Ranked>, String> {
        self.plug_top_statistic(most, kind, what)
    }

    fn has_played_before(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| !p.newcomer)
    }

    fn set_statistic(&mut self, id: i32, kind: &str, what: &str, value: i32) -> Result<(), String> {
        self.plug_set_statistic(id, kind, what, value)
    }

    fn advancements(&mut self) -> Vec<pl::Advancement> {
        self.plug_advancements()
    }

    fn advancement(&mut self, id: i32, advancement: &str) -> Result<pl::AdvancementProgress, String> {
        self.plug_advancement(id, advancement)
    }

    fn set_advancement(&mut self, id: i32, advancement: &str, step: Option<&str>, has: bool) -> Result<bool, String> {
        self.plug_set_advancement(id, advancement, step, has)
    }

    fn time_of_day(&self, dimension: Option<pl::Dimension>) -> u32 {
        self.plug_time_of_day(dimension)
    }

    fn day(&self, dimension: Option<pl::Dimension>) -> u64 {
        self.plug_day(dimension)
    }

    fn set_time_of_day(&mut self, ticks: Option<u32>, dimension: Option<pl::Dimension>) -> Result<(), String> {
        self.plug_set_time_of_day(ticks, dimension)
    }

    fn game_time(&self) -> u64 {
        self.worlds.overworld.game_time()
    }

    fn weather(&self, dimension: Option<pl::Dimension>) -> pl::Weather {
        self.plug_weather(dimension)
    }

    fn biome_looks(&mut self) -> Vec<pl::BiomeLook> {
        self.plug_biome_looks()
    }

    fn wear_looks(&mut self, what: &[(u8, u16)]) {
        self.plug_wear_looks(what);
    }

    fn set_weather(&mut self, weather: Option<pl::Weather>, duration: Option<u32>, dimension: Option<pl::Dimension>) -> Result<(), String> {
        self.plug_set_weather(weather, duration, dimension)
    }

    fn game_rule(&self, name: &str, dimension: Option<pl::Dimension>) -> Option<String> {
        self.plug_game_rule(name, dimension)
    }

    fn set_game_rule(&mut self, name: &str, value: Option<&str>, dimension: Option<pl::Dimension>) -> Result<(), String> {
        self.plug_set_game_rule(name, value, dimension)
    }

    fn difficulty(&self, dimension: Option<pl::Dimension>) -> pl::Difficulty {
        self.plug_difficulty(dimension)
    }

    fn set_difficulty(&mut self, difficulty: Option<pl::Difficulty>, dimension: Option<pl::Dimension>) -> Result<(), String> {
        self.plug_set_difficulty(difficulty, dimension)
    }

    fn explode(&mut self, at: pl::Location, power: f32, fire: bool, break_blocks: bool, by: Option<i32>) -> Result<(), String> {
        if by.is_some_and(|by| !self.plug_find(by)) {
            return Err(pl::fails::NO_ENTITY.into());
        }
        self.enter(own_rules::there(at.dimension)?);
        Sim::explode(self, [at.x, at.y, at.z], power, fire, if break_blocks { Interaction::Tnt } else { Interaction::None }, None, by);
        Ok(())
    }

    fn strike_lightning(&mut self, at: pl::Location, effect_only: bool) -> Result<(), String> {
        self.enter(own_rules::there(at.dimension)?);
        Sim::strike_lightning(self, [at.x, at.y, at.z], None, effect_only);
        Ok(())
    }

    fn stop_sound(&mut self, player: i32, sound: Option<&str>) {
        if let Some(p) = self.players.get(&player) {
            p.send(Event::Cmd(Arc::new(CmdEvent::StopSound { category: None, id: sound.map(namespaced) })));
        }
    }
    fn play_sound(&mut self, category: Option<pl::SoundCategory>, sound: &str, at: pl::Location, volume: f32, pitch: f32, only: Option<&[i32]>) {
        let (dim, pos) = (game_dim(at.dimension), [at.x, at.y, at.z]);
        let id = namespaced(sound);
        let own = pl::content::get().and_then(|c| c.sound(&id));
        let category = category.or(own.map(|s| s.category)).map_or(0, pl::sounds::category);
        // Louder sounds carry further, as vanilla's do.
        let range = own.map_or(16.0, |s| s.range as f64) * (volume as f64).max(1.0);
        let ev = Arc::new(CmdEvent::Sound { id, range: None, category, pos, volume, pitch, seed: fastrand::i64(..) });
        for p in self.players.all() {
            let d: f64 = [p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]].iter().map(|v| v * v).sum();
            if p.snap.dim == dim && only.is_none_or(|o| o.contains(&p.snap.id)) && (only.is_some() || d <= range * range) {
                match only {
                    None => p.send(Event::Cmd(ev.clone())),
                    Some(_) => p.send_unshaped(Event::Cmd(ev.clone())),
                }
            }
        }
    }

    fn shape_sounds(&mut self, player: i32) -> Result<(), String> {
        self.plug_shape_sounds(player)
    }

    fn spawn_particle(&mut self, shown: pl::Particles, only: Option<&[i32]>) -> Result<(), String> {
        let pl::Particles { particle, at, count, spread, speed, far: force } = shown;
        use crate::game::particle;
        // Options follow the name as SNBT: `minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}`.
        let (name, options) = match particle.find('{') {
            Some(i) => (&particle[..i], Some(parse_snbt(&particle[i..])?)),
            None => (particle, None),
        };
        let name = &*own_names::particle(name.trim());
        let wrong = |e: String| format!("bad options for {name}: {e}");
        let (dim, pos) = (game_dim(at.dimension), [at.x, at.y, at.z]);
        let (id, delta, count) = (namespaced(name), [spread.x as f32, spread.y as f32, spread.z as f32], count as i32);
        let own = sparks::burst(&id, options.as_ref(), force, pos, delta, speed, count).transpose().map_err(wrong)?;
        let ev = Arc::new(match own {
            Some(burst) => CmdEvent::Burst(burst),
            None => {
                let ty = particle::by_name(&id).ok_or_else(|| crate::plugin::near::particle(name))?;
                let shown = particle::parse(ty, options.as_ref()).map_err(wrong)?.asked_for();
                CmdEvent::Particle { particle: shown, force, pos, delta, speed, count }
            }
        });
        // As far as `/particle` shows them.
        let range: f64 = if force { 512.0 } else { 32.0 };
        for p in self.players.all() {
            let d: f64 = [p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]].iter().map(|v| v * v).sum();
            if p.snap.dim == dim && only.is_none_or(|o| o.contains(&p.snap.id)) && d <= range * range {
                p.send(Event::Cmd(ev.clone()));
            }
        }
        Ok(())
    }

    // ---------- forms and the screen ----------

    fn show_form(&mut self, plugin: &str, id: i32, form: pl::Form) -> Result<u32, String> {
        let form = Arc::new(game_form(form));
        form.check()?;
        if !self.players.contains_key(&id) {
            return Err(pl::fails::NO_PLAYER.into());
        }
        Ok(self.open_form(plugin, id, form))
    }

    fn close_form(&mut self, plugin: &str, id: i32) {
        self.plugin_form_close(id, Some(plugin));
    }

    fn set_menu_entry(&mut self, plugin: &str, entry: pl::MenuEntry, texts: Arc<pl::languages::Texts>) -> Result<(), String> {
        self.plugins.server_menu.set(plugin, entry, texts)
    }

    fn remove_menu_entry(&mut self, plugin: &str, id: &str) -> bool {
        self.plugins.server_menu.remove(plugin, id)
    }

    fn show_server_menu(&mut self, id: i32) -> bool {
        self.open_server_menu(id)
    }

    fn show_menu(&mut self, plugin: &str, id: i32, menu: pl::ItemMenu) -> Result<u32, String> {
        let mut screen = self.plan_menu(plugin, &menu)?;
        let pictures = pl::menu_pictures::find(&menu.pictures)?;
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        if p.dead {
            return Err("that player is dead".into());
        }
        // One screen at a time: what was open closes (another menu's plugin hears). Java's game puts
        // the new one in its place by itself, and leaves the mouse where it is if it is not told.
        let java = p.snap.edition == Edition::Java;
        self.close_screen(id, !java);
        self.plugins.screens.next += 1;
        let number = self.plugins.screens.next;
        let along = self.goes_along(id, screen.kind);
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let window = p.next_window();
        screen.window = window;
        p.menu = screen;
        p.using = None;
        let kind = p.menu.kind;
        let title = Text::plain(menu.title).0;
        if !pictures.is_empty() {
            p.send(Event::MenuPictures(pictures));
        }
        p.send(Event::OpenScreen { window, kind, block: None, title: Some(title.clone()), entity: along });
        let hand_over = matches!(menu.keeping, pl::MenuKeeping::HandOver);
        self.plugins.screens.menus.insert(id, pl::OpenMenu { number, plugin: plugin.to_string(), window, hand_over, title });
        self.resync(id);
        Ok(number)
    }

    fn open_trades(&mut self, plugin: &str, id: i32, title: &str, offers: &[pl::TradeOffer]) -> Result<u32, String> {
        self.plug_open_trades(plugin, id, title, offers)
    }

    fn set_trades(&mut self, plugin: &str, id: i32, offers: &[pl::TradeOffer]) -> Result<(), String> {
        self.plug_set_trades(plugin, id, offers)
    }

    fn villager_trades(&mut self, id: i32) -> Result<Vec<pl::TradeOffer>, String> {
        self.plug_villager_trades(id)
    }

    fn set_villager_trades(&mut self, id: i32, offers: &[pl::TradeOffer]) -> Result<(), String> {
        self.plug_set_villager_trades(id, offers)
    }

    fn templates(&self) -> Vec<String> {
        crate::world::worldgen::structure::template::ids()
    }

    fn template_size(&self, id: &str) -> Result<pl::Vec3, String> {
        super::plugin_templates::size(id)
    }

    fn template_blocks(&self, id: &str, turn: pl::TemplateTurn, mirror: pl::TemplateMirror) -> Result<Vec<(pl::BlockPos, String)>, String> {
        super::plugin_templates::blocks(id, turn, mirror)
    }

    fn place_template(&mut self, id: &str, at: pl::BlockPos, how: pl::TemplatePlacing) -> Result<(), String> {
        self.plug_place_template(id, at, how)
    }

    fn save_template(&mut self, plugin: &str, name: &str, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<(), String> {
        self.plug_save_template(plugin, name, from, to, entities)
    }

    fn copy_building(&mut self, from: pl::BlockPos, to: pl::BlockPos, entities: bool) -> Result<pl::Building, String> {
        self.plug_copy_building(from, to, entities)
    }

    fn place_building(&mut self, at: pl::BlockPos, what: &pl::Building, how: pl::AreaPlacing) -> Result<u32, String> {
        self.plug_place_building(at, what, how)
    }

    fn save_building(&mut self, plugin: &str, name: &str, what: &pl::Building) -> Result<(), String> {
        super::plugin_buildings::save(plugin, name, what)
    }

    fn remove_template(&mut self, plugin: &str, name: &str) -> Result<bool, String> {
        super::plugin_templates::remove(plugin, name)
    }

    fn place_feature(&mut self, id: &str, at: pl::BlockPos) -> Result<(), String> {
        self.plug_place_feature(id, at)
    }

    fn place_structure(&mut self, id: &str, at: pl::BlockPos) -> Result<(), String> {
        self.plug_place_structure(id, at)
    }

    fn bone_meal(&mut self, at: pl::BlockPos) -> bool {
        self.plug_bone_meal(at)
    }

    fn random_tick(&mut self, at: pl::BlockPos) -> bool {
        self.plug_random_tick(at)
    }

    fn set_menu_item(&mut self, plugin: &str, id: i32, slot: u32, item: Option<pl::ItemStack>) {
        if !self.plugin_menu(id).is_some_and(|(_, shown_by)| shown_by == plugin) || self.plugin_shop(id) {
            return;
        }
        let stack = match item.as_ref().map(game_stack) {
            Some(Ok(s)) => s,
            Some(Err(e)) => return log::warn!("[{plugin}] set_menu_item: {e}"),
            None => ItemStack::EMPTY,
        };
        // The change goes out with the screen's other slot changes at the end of the tick.
        if self.open_slot(id, slot as usize)
            && let Some(&Store::Stash(s)) = self.players.get(&id).and_then(|p| p.menu.sources.first())
        {
            return self.plugins.stashes.set(s, slot as usize, stack);
        }
        if let Some(own) = self.players.get_mut(&id).and_then(|p| p.menu.own.get_mut(slot as usize)) {
            *own = stack;
        }
    }

    fn set_menu_title(&mut self, plugin: &str, id: i32, title: String, pictures: &[String]) -> Result<(), String> {
        self.plug_set_menu_title(plugin, id, title, pictures)
    }

    fn close_menu(&mut self, plugin: &str, id: i32) {
        if self.plugin_menu(id).is_some_and(|(_, shown_by)| shown_by == plugin) {
            self.close_screen(id, true);
        }
    }

    fn menu_items(&self, plugin: &str, id: i32) -> Vec<pl::MenuItem> {
        if !self.plugin_menu(id).is_some_and(|(_, shown_by)| shown_by == plugin) {
            return Vec::new();
        }
        self.open_items(id).iter().filter_map(|(i, s)| Some(pl::MenuItem { slot: *i as u32, item: api_stack(s)? })).collect()
    }

    fn stash_items(&mut self, plugin: &str, name: &str) -> Result<Vec<pl::MenuItem>, String> {
        self.plug_stash_items(plugin, name)
    }

    fn set_stash_item(&mut self, plugin: &str, name: &str, slot: u32, item: Option<pl::ItemStack>) -> Result<(), String> {
        self.plug_set_stash_item(plugin, name, slot, item.as_ref())
    }

    fn add_to_stash(&mut self, plugin: &str, name: &str, slots: u32, item: pl::ItemStack) -> Result<Option<pl::ItemStack>, String> {
        self.plug_add_to_stash(plugin, name, slots, &item)
    }

    fn remove_stash(&mut self, plugin: &str, name: &str) -> Result<bool, String> {
        self.plug_remove_stash(plugin, name)
    }

    fn stashes(&self, plugin: &str) -> Vec<String> {
        self.plugins.stashes.names(&self.worlds.overworld.dir, plugin)
    }

    fn set_boss_bar(&mut self, plugin: &str, id: i32, bar: &str, look: &pl::BossBar) {
        let Some(p) = self.players.get(&id) else { return };
        let mut look = look.clone();
        part_of_whole("a boss bar", look.progress);
        look.progress = if look.progress.is_finite() { look.progress.clamp(0.0, 1.0) } else { 0.0 };
        let send = |uuid: Uuid, op: BossOp| p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid, op })));
        let (color, style) = (look.color as u8, look.style as u8);
        let sc = &mut self.plugins.screens;
        let bars = sc.bars.entry(id).or_default();
        match bars.get_mut(&(plugin.to_string(), bar.to_string())) {
            Some((uuid, old)) => {
                if old.title != look.title {
                    send(*uuid, BossOp::Name(Text::plain(look.title.as_str())));
                }
                if old.progress != look.progress {
                    send(*uuid, BossOp::Progress(look.progress));
                }
                if (old.color as u8, old.style as u8) != (color, style) {
                    send(*uuid, BossOp::Style { color, style });
                }
                *old = look;
            }
            None => {
                // An id no entity and no `/bossbar` has: a block of its own, counted up.
                sc.next += 1;
                let uuid = Uuid::from_u128(0xF117_B055_BA25_0000_0000_0000_0000_0000 | sc.next as u128);
                send(uuid, BossOp::Add { name: Text::plain(look.title.as_str()), progress: look.progress, color, style, flags: 0 });
                bars.insert((plugin.to_string(), bar.to_string()), (uuid, look));
            }
        }
    }

    fn remove_boss_bar(&mut self, plugin: &str, id: i32, bar: &str) {
        let Some(bars) = self.plugins.screens.bars.get_mut(&id) else { return };
        let Some((uuid, _)) = bars.remove(&(plugin.to_string(), bar.to_string())) else { return };
        if bars.is_empty() {
            self.plugins.screens.bars.remove(&id);
        }
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(CmdEvent::BossBar { uuid, op: BossOp::Remove })));
        }
    }

    fn set_mark(&mut self, plugin: &str, id: i32, name: &str, mark: &pl::Mark) -> Result<(), String> {
        self.plug_set_mark(plugin, id, name, mark)
    }

    fn remove_mark(&mut self, plugin: &str, id: i32, name: &str) {
        self.plug_remove_mark(plugin, id, name)
    }

    fn set_disguise(&mut self, plugin: &str, id: i32, disguise: Option<&pl::Disguise>) -> Result<(), String> {
        self.plug_set_disguise(plugin, id, disguise)
    }

    fn disguise(&self, id: i32) -> Option<pl::Disguise> {
        self.plug_disguise(id)
    }

    fn set_skin(&mut self, plugin: &str, id: i32, skin: Option<&pl::NpcSkin>) -> Result<(), String> {
        self.plug_set_skin(plugin, id, skin)
    }

    fn skin(&self, id: i32) -> Option<pl::NpcSkin> {
        self.plug_skin(id)
    }

    fn skin_textures(&self, id: i32) -> Option<(String, Option<String>)> {
        self.plug_skin_textures(id)
    }

    fn move_camera(&mut self, plugin: &str, id: i32, shots: &[pl::CameraShot]) -> Result<(), String> {
        self.plug_move_camera(plugin, id, shots)
    }

    fn release_camera(&mut self, plugin: &str, id: i32) {
        self.plug_release_camera(plugin, id)
    }

    fn camera(&self, id: i32) -> Option<pl::Location> {
        self.plug_camera(id)
    }

    fn fade_screen(&mut self, id: i32, color: u32, ticks: [u32; 3]) -> bool {
        self.plug_fade(id, color, ticks)
    }

    fn set_sidebar(&mut self, plugin: &str, id: i32, title: &str, lines: &[String]) {
        let Some(p) = self.players.get(&id) else { return };
        let lines = &lines[..lines.len().min(15)];
        // One has room at a time. Another plugin's that came later stays, and is over this one until it goes.
        let below = self.plugins.screens.sidebars_below.get_mut(&id);
        if let Some(mine) = below.and_then(|b| b.iter_mut().find(|s| s.plugin == plugin)) {
            (mine.title, mine.lines) = (title.to_string(), lines.to_vec());
            return;
        }
        let send = |ev: CmdEvent| p.send(Event::Cmd(Arc::new(ev)));
        let objective = |method: u8| CmdEvent::Objective {
            name: SIDEBAR.into(),
            method,
            display: Text::plain(title),
            hearts: false,
            // Java shows the lines without the numbers that order them.
            format: Some(Tag::Compound(Compound::of(vec![("type".into(), Tag::String("minecraft:blank".into()))]))),
        };
        let old = self.plugins.screens.sidebars.get(&id);
        match old {
            None => send(objective(0)),
            Some(o) if o.title != title => send(objective(2)),
            Some(_) => {}
        }
        // The first line has the highest score, so the lines read from the top down.
        for (i, line) in lines.iter().enumerate() {
            if old.and_then(|o| o.lines.get(i)) != Some(line) || old.is_some_and(|o| o.lines.len() != lines.len()) {
                send(CmdEvent::Score {
                    holder: sidebar_line(i),
                    objective: SIDEBAR.into(),
                    value: (lines.len() - i) as i32,
                    display: Some(Text::plain(line.as_str())),
                    format: None,
                });
            }
        }
        for i in lines.len()..old.map_or(0, |o| o.lines.len()) {
            send(CmdEvent::ResetScore { holder: sidebar_line(i), objective: Some(SIDEBAR.into()) });
        }
        // Said every time: a `/scoreboard` change in between took the slot back. (Whoever asked for
        // the server's figures sees those.)
        if !self.sees_stats(id) {
            send(CmdEvent::DisplayObjective { slot: 1, name: SIDEBAR.into() });
        }
        let was = self.plugins.screens.sidebars.insert(id, pl::Sidebar { plugin: plugin.to_string(), title: title.to_string(), lines: lines.to_vec() });
        if let Some(was) = was.filter(|w| w.plugin != plugin) {
            self.plugins.screens.sidebars_below.entry(id).or_default().push(was);
        }
    }

    fn clear_sidebar(&mut self, plugin: &str, id: i32) {
        if self.plugins.screens.sidebars.get(&id).is_some_and(|s| s.plugin == plugin) {
            match self.plugins.screens.sidebars_below.get_mut(&id).and_then(Vec::pop) {
                // (As a change of the one that is there, so that nothing flickers.)
                Some(next) => {
                    self.set_sidebar(&next.plugin, id, &next.title, &next.lines);
                    self.plugins.screens.sidebars_below.entry(id).or_default().retain(|s| s.plugin != plugin);
                }
                None => {
                    self.plugins.screens.sidebars.remove(&id);
                    self.sidebar_gone(id);
                }
            }
        } else if let Some(below) = self.plugins.screens.sidebars_below.get_mut(&id) {
            below.retain(|s| s.plugin != plugin);
        }
    }

    fn set_tab_list(&mut self, id: i32, header: &str, footer: &str) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::TabList { header: Text::plain(header), footer: Text::plain(footer) });
        }
    }

    fn show_toast(&mut self, id: i32, toast: &pl::Toast) -> Result<(), String> {
        if toast.title.trim().is_empty() {
            return Err("a toast needs a title".into());
        }
        for (what, text) in [("title", &toast.title), ("message", &toast.message)] {
            if text.chars().count() > TOAST_LINE || text.chars().any(char::is_control) {
                return Err(format!("a toast's {what} is one line of at most {TOAST_LINE} characters"));
            }
        }
        let icon = match &toast.icon {
            Some(item) => item_of(item)?,
            None => ItemStack::new(items::item_id("bell").unwrap_or(1), 1),
        };
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        p.send(Event::Toast { title: toast.title.clone(), message: toast.message.clone(), icon });
        Ok(())
    }

    fn show_book(&mut self, id: i32, book: &pl::Book) -> Result<(), String> {
        if book.pages.is_empty() || book.pages.len() > BOOK_PAGES {
            return Err(format!("a book has 1 to {BOOK_PAGES} pages, not {}", book.pages.len()));
        }
        if let Some(i) = book.pages.iter().position(|p| p.chars().count() > BOOK_PAGE) {
            return Err(format!("page {} is longer than {BOOK_PAGE} characters", i + 1));
        }
        if book.title.chars().count() > BOOK_TITLE || book.title.chars().any(char::is_control) {
            return Err(format!("a book's title is one line of at most {BOOK_TITLE} characters"));
        }
        if book.author.chars().count() > BOOK_TITLE || book.author.chars().any(char::is_control) {
            return Err(format!("a book's author is one line of at most {BOOK_TITLE} characters"));
        }
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        if p.dead {
            return Err("that player is dead".into());
        }
        // One screen at a time: a chest or menu closes, a form is answered `closed`.
        self.close_screen(id, true);
        self.plugin_form_close(id, None);
        let mut written = ItemStack::new(items::item_id("written_book").unwrap_or(1), 1);
        let mut c = Compound::new();
        c.insert("title", filterable_tag(Tag::String(book.title.clone()), None));
        c.insert("author", Tag::String(book.author.clone()));
        c.insert("pages", Tag::List(10, book.pages.iter().map(|p| filterable_tag(Text::plain(p.as_str()).0, None)).collect()));
        c.insert("resolved", Tag::Byte(1));
        written.set_component("written_book_content", Tag::Compound(c));
        let Some(p) = self.players.get_mut(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        if p.snap.edition == crate::game::Edition::Bedrock {
            self.book_shown(id, written);
            return Ok(());
        }
        // Java opens the written book a hand holds. The hand is shown this book for as
        // long as the packet needs it, and then again what it really holds: the player
        // is given nothing.
        let (slot, state_id) = (p.inv.selected, p.inv.next_state(p.menu.window));
        let held = p.inv.slots[slot].clone();
        p.send(Event::Inventory { window: p.menu.window, slots: vec![(slot as u8, written)], cursor: None, state_id });
        p.send(Event::Fx(Fx::OpenBook { offhand: false }));
        p.send(Event::Inventory { window: p.menu.window, slots: vec![(slot as u8, held)], cursor: None, state_id });
        Ok(())
    }

    // ---------- commands ----------

    fn run_command(&mut self, line: &str) -> Vec<String> {
        let out = self.plug_command(line);
        self.stay_in(None);
        out
    }

    fn run_quietly(&mut self, line: &str) -> Result<Vec<String>, String> {
        let out = self.plug_quiet_command(line);
        self.stay_in(None);
        out
    }

    fn run_command_as(&mut self, id: i32, line: &str) {
        if self.players.contains_key(&id) {
            self.enter_player(id);
            self.player_command(id, line);
        }
    }

    fn has_permission(&self, id: i32, node: &str) -> bool {
        self.players.get(&id).is_some_and(|p| self.plugins.perms.has(p.snap.uuid, self.cmd.admin.level(p.snap.uuid, &p.snap.name), node))
    }

    fn member_has_permission(&self, uuid: &str, node: &str) -> bool {
        Uuid::parse_str(uuid).is_ok_and(|u| self.plugins.perms.has(u, self.cmd.admin.level(u, ""), node))
    }

    fn groups(&self) -> Vec<pl::PlayerGroup> {
        self.plug_groups()
    }

    fn set_group(&mut self, group: pl::PlayerGroup) -> Result<(), String> {
        self.plug_set_group(group)
    }

    fn remove_group(&mut self, name: &str) -> bool {
        self.plug_remove_group(name)
    }

    fn member(&self, uuid: &str) -> Option<pl::GroupMember> {
        self.plug_member(uuid)
    }

    fn set_member(&mut self, member: pl::GroupMember) -> Result<(), String> {
        self.plug_set_member(member)
    }

    fn endings(&self, uuid: &str) -> Vec<(pl::Grant, u64)> {
        self.plug_endings(uuid)
    }

    fn set_ending(&mut self, uuid: &str, what: pl::Grant, at: Option<u64>) -> Result<(), String> {
        self.plug_set_ending(uuid, what, at)
    }

    fn value_of(&self, uuid: &str, name: &str) -> Option<String> {
        self.plug_value_of(uuid, name)
    }

    fn set_value(&mut self, uuid: &str, name: &str, value: Option<&str>) -> Result<(), String> {
        self.plug_set_value(uuid, name, value)
    }

    fn word(&mut self, name: &str, detail: &str, about: Option<i32>) -> pl::fill::Said {
        self.plug_word(name, detail, about)
    }

    fn known_words(&self) -> Vec<pl::WordSpec> {
        self.plug_known_words()
    }
}

/// The game direction (down, up, north, south, west, east: 0 to 5) for a plugin's.
fn game_direction(d: pl::Direction) -> u8 {
    match d {
        pl::Direction::Down => 0,
        pl::Direction::Up => 1,
        pl::Direction::North => 2,
        pl::Direction::South => 3,
        pl::Direction::West => 4,
        pl::Direction::East => 5,
    }
}

/// The direction plugins see for a game direction (down, up, north, south, west, east).
pub(super) fn api_direction(d: u8) -> pl::Direction {
    match d {
        0 => pl::Direction::Down,
        1 => pl::Direction::Up,
        2 => pl::Direction::North,
        3 => pl::Direction::South,
        4 => pl::Direction::West,
        _ => pl::Direction::East,
    }
}

impl Sim {
    /// A mob as plugins see it, from the mob itself (a projectile is out of the list
    /// during its own tick).
    pub(super) fn api_mob(&self, m: &mob::Mob) -> pl::Entity {
        let kind = m.kind_id().to_string();
        let location = pl::Location { dimension: api_dim(self.dim()), x: snap(m.pos[0]), y: snap(m.pos[1]), z: snap(m.pos[2]), yaw: m.yaw, pitch: m.pitch };
        let name = m.custom_name.as_ref().map(|t| Text((**t).clone()).to_legacy());
        pl::Entity { id: m.id, uuid: m.uuid.to_string(), kind, location, health: m.health, max_health: m.max_health(), name, item: None }
    }

    /// A player finished writing on a sign: the lines to put on it (None: a plugin
    /// cancelled and the sign keeps its text).
    pub(super) fn plugin_sign_change(&mut self, id: i32, pos: [i32; 3], front: bool, lines: [String; 4]) -> Option<[String; 4]> {
        if !self.plugins.wants(Ev::SignChange) {
            return Some(lines);
        }
        let Some(p) = self.api_player(id) else { return Some(lines) };
        let at = api_pos(pos, self.dim());
        let asked = lines.to_vec();
        match self.with_plugins(|rt, h| rt.on_sign_change(h, &p, at, front, asked)) {
            None => Some(lines),
            Some(None) => None,
            Some(Some(list)) => {
                let mut out: [String; 4] = Default::default();
                for (slot, line) in out.iter_mut().zip(list) {
                    *slot = super::signs::one_line(&line);
                }
                Some(out)
            }
        }
    }

    /// A player is signing a book and quill: false when a plugin cancelled.
    pub(super) fn plugin_book_sign(&mut self, id: i32, title: &str, pages: &[String]) -> bool {
        if !self.plugins.wants(Ev::BookSign) {
            return true;
        }
        let Some(p) = self.api_player(id) else { return true };
        self.with_plugins(|rt, h| rt.on_book_sign(h, &p, title, pages)).unwrap_or(true)
    }

    /// A projectile is at a block or an entity. Plugins may let it fly on through an entity, and
    /// keep it and the block from doing anything.
    pub(super) fn plugin_projectile_hit(&mut self, m: &mob::Mob, shooter: Option<i32>, block: Option<[i32; 3]>, entity: Option<i32>) -> pl::ShotOutcome {
        if !self.plugins.wants(Ev::ProjectileHit) {
            return pl::ShotOutcome::Hits;
        }
        let hit = match (block, entity) {
            (Some(b), _) => pl::ProjectileHit::Block(api_pos(b, self.dim())),
            (None, Some(e)) => match self.api_entity(e) {
                Some(e) => pl::ProjectileHit::Entity(e),
                None => return pl::ShotOutcome::Hits,
            },
            (None, None) => return pl::ShotOutcome::Hits,
        };
        let projectile = self.api_mob(m);
        self.plugins.hitting = Some((m.id, m.custom_data.as_deref().cloned().unwrap_or_default()));
        let goes = self.with_plugins(|rt, h| rt.on_projectile_hit(h, &projectile, shooter, &hit)).unwrap_or(pl::ShotOutcome::Hits);
        self.plugins.hitting = None;
        goes
    }

    /// A player or another entity is about to go through a portal: false when a plugin
    /// cancelled.
    pub(super) fn plugin_portal(&mut self, id: i32, kind: crate::game::player::PortalKind) -> bool {
        use crate::game::player::PortalKind;
        if !self.plugins.wants(Ev::Portal) {
            return true;
        }
        let here = self.dim();
        let to = match kind {
            PortalKind::Nether if here == Dim::Nether => Dim::Overworld,
            PortalKind::Nether => Dim::Nether,
            PortalKind::End if here == Dim::End => Dim::Overworld,
            PortalKind::End => Dim::End,
            PortalKind::Gateway => here,
        };
        let Some(e) = self.api_entity(id) else { return true };
        self.with_plugins(|rt, h| rt.on_portal(h, &e, api_dim(to))).unwrap_or(true)
    }

    /// A piston is about to move `blocks`: false when a plugin cancelled.
    pub(super) fn plugin_piston(&mut self, pos: [i32; 3], dir: u8, extending: bool, blocks: &[[i32; 3]]) -> bool {
        if !self.plugins.wants(Ev::Piston) {
            return true;
        }
        let d = self.dim();
        let list: Vec<pl::BlockPos> = blocks.iter().map(|&b| api_pos(b, d)).collect();
        self.with_plugins(|rt, h| rt.on_piston(h, api_pos(pos, d), api_direction(dir), extending, &list)).unwrap_or(true)
    }

    /// A dispenser or dropper is about to fire `stack`: false when a plugin cancelled.
    pub(super) fn plugin_dispense(&mut self, pos: [i32; 3], stack: &ItemStack) -> bool {
        if !self.plugins.wants(Ev::Dispense) {
            return true;
        }
        let Some(item) = api_stack(stack) else { return true };
        let at = api_pos(pos, self.dim());
        self.with_plugins(|rt, h| rt.on_dispense(h, at, &item)).unwrap_or(true)
    }

    /// Chunks came into play (`true`: just generated) and left it, in this level; each
    /// list in chunk order.
    pub(super) fn plugin_chunks(&mut self, mut loaded: Vec<(i32, i32, bool)>, mut unloaded: Vec<(i32, i32)>) {
        let d = self.dim();
        if self.world.follow.any() {
            loaded.iter().map(|&(x, z, _)| (x, z)).chain(unloaded.iter().copied()).for_each(|(x, z)| self.world.follow.chunk(x, z));
        }
        if !loaded.is_empty() && content::get().is_some_and(|r| !r.models.is_empty()) {
            // Spinning models that come back with their chunks spin on.
            let dim = self.dim();
            let chunks: HashSet<(i32, i32)> = loaded.iter().map(|&(x, z, _)| (x, z)).collect();
            for (&id, e) in &self.mobs.list {
                let chunk = ((e.pos[0].floor() as i32) >> 4, (e.pos[2].floor() as i32) >> 4);
                if e.ty == mob_id::ITEM_DISPLAY && chunks.contains(&chunk) && model_look(e).is_some_and(|l| l.spin != 0.0) {
                    self.plugins.spinning.entry(id).or_insert(pl::Spin { dim, angle: 0.0, due: 0 });
                }
            }
        }
        self.plugin_contents_found(loaded.iter().map(|&(x, z, _)| (x, z)));
        let mut news = Vec::new();
        if self.plugins.wants(Ev::ChunkLoad) {
            loaded.sort_unstable();
            news.extend(loaded.iter().map(|&(x, z, new)| (d, (x, z), ChunkNews::Here { new })));
        }
        if self.plugins.wants(Ev::ChunkUnload) {
            unloaded.sort_unstable();
            news.extend(unloaded.iter().map(|&c| (d, c, ChunkNews::Gone)));
        }
        if self.asks_of_new_later() {
            self.mobs.came_and_went.append(&mut news);
        } else {
            self.tell_of_chunks(&news);
        }
    }

    fn tell_of_chunks(&mut self, news: &[(Dim, (i32, i32), ChunkNews)]) {
        if news.is_empty() {
            return;
        }
        self.with_plugins(|rt, h| {
            for &(d, (x, z), what) in news {
                let chunk = pl::ChunkPos { dimension: api_dim(d), x, z };
                match what {
                    ChunkNews::Here { new } => rt.on_chunk_load(h, chunk, new),
                    ChunkNews::Gone => rt.on_chunk_unload(h, chunk),
                }
            }
        });
    }
}

/// A chunk came into play (`new`: just generated) or left it.
#[derive(Clone, Copy)]
pub(super) enum ChunkNews {
    Here { new: bool },
    Gone,
}

/// Whether nothing waits for what plugins say of this new mob: the world had it come. (Not what is shot,
/// which may have hit somebody by the end of the tick, not what somebody asked for, and not the young, of
/// which `on-breed` tells right after.)
fn comes_by_itself(m: &mob::Mob) -> bool {
    use SpawnReason::*;
    let world = matches!(m.spawn_reason, Natural | ChunkGeneration | Spawner | TrialSpawner | Structure | MobSummoned | Jockey | Event | Reinforcement | Patrol);
    world && mob::projectile::class(m.ty).is_none()
}

#[cfg(test)]
mod known_tests {
    use super::*;

    /// A text that comes again is read twice at most, and whoever changes what it says changes
    /// only their own copy.
    #[test]
    fn data_that_come_again_are_not_read_again() {
        let (mut k, mut times) = (Known(Vec::new()), 0);
        let text = "{Tags:[\"a\"],item:{count:1,id:\"stone\"}}";
        for _ in 0..5 {
            let mut c = k.read(text, |s| (times += 1, read_snbt(s)).1).unwrap();
            assert_eq!(snbt(c.clone()), snbt(read_snbt(text).unwrap()));
            c.insert("Tags", Tag::Int(3));
        }
        assert_eq!(times, 2);
        assert!((0..3).all(|_| k.read("{a:", read_snbt).is_err()));
        // Of texts that are all different none stays.
        for n in 0..1000 {
            assert_eq!(k.read(&format!("{{n:{n}}}"), read_snbt).unwrap().int("n"), Some(n));
        }
        assert!(k.0.len() == Known::PLACES && k.0.iter().filter(|p| p.1.is_some()).count() <= 1);
    }
}
