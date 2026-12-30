//! Bedrock `CraftingData`, built from the Java recipes (vanilla's, plus data pack ones after
//! a reload: each recipe set gets its own table, built the first time it is asked for).
//!
//! Bedrock clients work out crafting results themselves, and only for recipes the server
//! sent. Their crafts then name the recipe by network id, which maps back to the Java recipe
//! the server checks and crafts with (the server's result is the one that counts).
//!
//! A Java ingredient may accept several items; a Bedrock ingredient names one item or one
//! Bedrock item tag. When the items match a Bedrock tag exactly, the tag is used; otherwise
//! the recipe is sent once per combination of choices (capped), the way GeyserMC does it.

use super::item::{self, POTIONS};
use crate::data::{self, items};
use crate::game::ItemStack;
use crate::game::recipe::{Ing, Kind, Station, dye_color, recipes};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, Put, Reader};
use crate::net::deflate::Deflater;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// Most variants sent for one Java recipe.
const MAX_VARIANTS: usize = 500;
/// Up to this many, a recipe that takes plugins' items along with vanilla's is sent in every mix of
/// them, as no tag of the client's holds them all. Beyond, each kind of ingredient is all one item or
/// all vanilla's.
const MAX_MIXES: usize = 32;

pub struct Table {
    /// Network id - 1 -> Java recipe index.
    net: Vec<u16>,
    /// What the entries of the recipes a player has to learn are called, by Java recipe index.
    locked: Vec<(u16, Box<str>)>,
}

impl Table {
    /// The entries of this Java recipe that the client's recipe book hides until it is told of them.
    fn entries(&self, recipe: u16) -> impl Iterator<Item = &str> {
        let from = self.locked.partition_point(|(r, _)| *r < recipe);
        self.locked[from..].iter().take_while(move |(r, _)| *r == recipe).map(|(_, id)| &**id)
    }
}

/// How UnlockedRecipes changes a client's recipe book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlock {
    /// These are all it has.
    All = 1,
    /// These come to it, with a note on the screen.
    New = 2,
    Gone = 3,
}

/// Whether the client's book hides any of these Java recipes.
pub fn any_locked(list: &[u16]) -> bool {
    let t = table();
    list.iter().any(|&r| t.entries(r).next().is_some())
}

/// UnlockedRecipes: these Java recipes are learned or forgotten.
pub fn put_unlocked(b: &mut Vec<u8>, how: Unlock, list: &[u16]) {
    let t = table();
    b.i32_le(how as i32);
    let ids: Vec<&str> = list.iter().flat_map(|&r| t.entries(r)).collect();
    b.uvar(ids.len() as u32);
    ids.iter().for_each(|id| b.str(id));
}

/// The Java recipe a Bedrock recipe network id stands for.
pub fn recipe_of(net_id: u32) -> Option<u16> {
    table().net.get((net_id as usize).checked_sub(1)?).copied()
}

/// Network ids for the enchanting table's three offers: the ids after the recipes'.
pub fn enchant_net_base() -> u32 {
    table().net.len() as u32 + 1
}

/// The client's built-in ("multi") recipes Flint turns on, in network id order after the
/// enchanting offers. The client works these out by itself and only says which it used; what
/// it means is what lies in the grid (or the cartography table). Mojang's server turns on two
/// more, which make things Java has no recipe for: adding a pattern to a banner in the grid
/// (`d81aaeaf-...`) and giving a map a compass there (`aecd2294-...`).
const MULTI: [&str; 12] = [
    "8b36268c-1829-483c-a0f1-993b7156a8f2", // cartography table: map extending
    "442d85ed-8272-4543-a6f1-418f90ded05d", // cartography table: map cloning
    "98c84b38-1085-46bd-b1ce-dd38c159e6cc", // cartography table: map upgrading
    "602234e4-cac1-4353-8bb7-b1ebff70024b", // cartography table: map locking
    "00000000-0000-0000-0000-000000000001", // mending two worn tools into one
    "00000000-0000-0000-0000-000000000002", // firework rockets, stars and fading stars
    "00000000-0000-0000-0000-0000000000c8", // a banner on a shield
    "b5c5d105-75a2-4076-af2b-923ea2bf4bf0", // copying a banner
    "d1ca6b84-338e-4f2f-9c6b-76cc8b4bd98d", // copying a book
    "85939755-ba10-4d9d-a4cc-efb7a8e943c4", // copying a map
    "d392b075-4ba1-40ae-8789-af868d56f6ce", // extending a map
    "685a742a-c42e-4a4e-88ea-5eb83fc98e5b", // decorated pots
];

/// Whether a network id is one of the built-in recipes.
pub fn is_multi(net_id: u32) -> bool {
    net_id.checked_sub(enchant_net_base() + 3).is_some_and(|k| (k as usize) < MULTI.len())
}

/// A UUID as Bedrock writes it: each half little-endian.
fn write_uuid(b: &mut Vec<u8>, s: &str) {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    let bytes: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap_or(0)).collect();
    b.extend(bytes[..8].iter().rev());
    b.extend(bytes[8..].iter().rev());
}

/// Which recipes there are, and which lines plugins put below the names of what is made: the client goes by them when it
/// stacks items.
pub type Set = (usize, u64);

/// The CraftingData packet as a batch, compressed (a tenth of it), as all joining players get it.
type Batch = Arc<Vec<u8>>;

#[derive(Default)]
struct Made {
    /// Recipe sets only change on a data pack reload, so each one's table is built once and kept (like the sets themselves).
    tables: Vec<(usize, &'static Table)>,
    /// Lines may change all the time (prices), so of these only the newest is kept.
    batch: Option<(Set, Batch)>,
}

static MADE: Mutex<Made> = Mutex::new(Made { tables: Vec::new(), batch: None });

impl Made {
    /// Make what is not there of the recipes in use: their table, and with `batch` the packet.
    fn now(&mut self, batch: bool) -> (Set, &'static Table) {
        let set = (recipes() as *const _ as usize, crate::plugin::item_lines::state());
        let have = self.tables.iter().find(|(s, _)| *s == set.0).map(|(_, t)| *t);
        if let Some(t) = have.filter(|_| !batch || self.batch.as_ref().is_some_and(|b| b.0 == set)) {
            return (set, t);
        }
        // (One for every player.)
        let _reader = crate::text::read_by(None);
        let (table, packet) = build();
        self.batch = Some((set, Arc::new(packet)));
        let t = have.unwrap_or_else(|| {
            let t: &'static Table = Box::leak(Box::new(table));
            self.tables.push((set.0, t));
            t
        });
        (set, t)
    }
}

/// The table for the recipe set in use.
pub fn table() -> &'static Table {
    MADE.lock().unwrap_or_else(|e| e.into_inner()).now(false).1
}

/// The packet with all recipes, and what it was made of.
pub fn batch() -> (Set, Batch) {
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let (set, _) = made.now(true);
    let batch = made.batch.as_ref().map(|b| b.1.clone()).unwrap_or_default();
    (set, batch)
}

/// The meta of an ingredient that takes its item with any.
const ANY_META: u16 = 32767;

/// A Bedrock recipe ingredient.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Desc {
    Empty,
    Name(&'static str, u16),
    Tag(&'static str),
}

fn write_desc(b: &mut Vec<u8>, d: Desc) {
    match d {
        Desc::Empty => {
            b.uvar(0);
            b.zz32(ANY_META as i32);
            b.zz32(0);
        }
        Desc::Name(n, meta) => {
            b.uvar(1);
            b.str("name");
            // Mojang's server names a meta twice.
            if meta == ANY_META { b.str(n) } else { b.str(&format!("{n}:{meta}")) }
            b.zz32(meta as i32);
            b.zz32(1);
        }
        Desc::Tag(t) => {
            b.uvar(1);
            b.str("item_tag");
            b.str(t);
            b.zz32(ANY_META as i32);
            b.zz32(1);
        }
    }
}

/// Skip one network (varint) little-endian NBT payload of type `ty`.
fn skip_nbt(r: &mut Reader, ty: u8, depth: u8) -> DResult<()> {
    if depth > 64 {
        return Err(crate::net::buf::DecodeError("nbt too deep"));
    }
    match ty {
        1 => r.skip(1)?,
        2 => r.skip(2)?,
        3 => {
            r.zz32()?;
        }
        4 => {
            r.zz64()?;
        }
        5 => r.skip(4)?,
        6 => r.skip(8)?,
        7 => {
            let n = r.zz32()?.max(0) as usize;
            r.skip(n)?;
        }
        8 => {
            let n = r.uvar()? as usize;
            r.skip(n)?;
        }
        9 => {
            let t = r.u8()?;
            let n = r.zz32()?.max(0);
            for _ in 0..n {
                skip_nbt(r, t, depth + 1)?;
            }
        }
        10 => loop {
            let t = r.u8()?;
            if t == 0 {
                break;
            }
            let n = r.uvar()? as usize;
            r.skip(n)?;
            skip_nbt(r, t, depth + 1)?;
        },
        11 => {
            let n = r.zz32()?.max(0);
            for _ in 0..n {
                r.zz32()?;
            }
        }
        12 => {
            let n = r.zz32()?.max(0);
            for _ in 0..n {
                r.zz64()?;
            }
        }
        _ => return Err(crate::net::buf::DecodeError("bad nbt tag")),
    }
    Ok(())
}

/// Vanilla's Bedrock items: network id -> identifier.
fn names() -> &'static HashMap<i16, &'static str> {
    static NAMES: std::sync::OnceLock<HashMap<i16, &'static str>> = std::sync::OnceLock::new();
    NAMES.get_or_init(bedrock_names)
}

/// A Bedrock item network id's identifier ("minecraft:beef").
pub(super) fn bedrock_name(id: i16) -> Option<&'static str> {
    names().get(&id).copied()
}

/// The network id of a Bedrock item identifier.
pub(super) fn bedrock_id(name: &str) -> Option<i16> {
    names().iter().find(|(_, n)| **n == name).map(|(id, _)| *id)
}

/// The first Bedrock item network id above every vanilla item's (where plugin items go).
pub(super) fn first_free_item_id() -> i16 {
    names().keys().copied().max().unwrap_or(0) + 1
}

/// Bedrock item network id -> identifier, from the item registry the client receives.
fn bedrock_names() -> HashMap<i16, &'static str> {
    let mut out = HashMap::new();
    let mut r = Reader::new(data::BEDROCK_ITEM_REGISTRY);
    let mut parse = || -> DResult<()> {
        let n = r.uvar()?;
        for _ in 0..n {
            let name = r.str(256)?;
            let id = r.i16_le()?;
            r.bool()?;
            r.zz32()?;
            let t = r.u8()?;
            let l = r.uvar()? as usize;
            r.skip(l)?;
            skip_nbt(&mut r, t, 0)?;
            out.insert(id, name);
        }
        Ok(())
    };
    if let Err(e) = parse() {
        log::warn!("bedrock item registry: {}", e.0);
    }
    out
}

struct Builder {
    names: HashMap<i16, &'static str>,
    /// Sorted item identifiers -> Bedrock tag.
    tags: HashMap<Vec<&'static str>, &'static str>,
    /// Bedrock items that stand for several Java items, told apart by meta.
    shared: HashSet<i16>,
    net: Vec<u16>,
    locked: Vec<(u16, Box<str>)>,
    dropped: usize,
}

impl Builder {
    /// Bedrock identifier and meta of a Java item.
    fn name(&self, java: u16) -> Option<(&'static str, u16)> {
        let s = ItemStack::new(java, 1);
        let (id, meta, _) = item::ids(&s);
        Some((*self.names.get(&id)?, if self.shared.contains(&id) { meta } else { ANY_META }))
    }

    /// The Bedrock choices for one Java ingredient.
    fn choices(&self, ing: &Ing) -> Vec<Desc> {
        // A plugin item is an item of its own on Bedrock.
        let content = crate::plugin::content::get();
        let own = ing.own().iter().filter_map(|id| content?.item(id)).map(|it| Desc::Name(it.id.as_str(), ANY_META));
        let mut named: Vec<(&'static str, u16)> = ing.vanilla().iter().filter_map(|&i| self.name(i)).collect();
        named.sort_unstable();
        named.dedup();
        if named.len() > 1 && named.iter().all(|&(_, m)| m == 0 || m == ANY_META) {
            let key: Vec<&str> = named.iter().map(|&(n, _)| n).collect();
            if let Some(t) = self.tags.get(&key) {
                return std::iter::once(Desc::Tag(t)).chain(own).collect();
            }
        }
        named.into_iter().map(|(n, m)| Desc::Name(n, m)).chain(own).collect()
    }

    /// Every combination of choices for these ingredient slots. Slots holding the same
    /// Java ingredient choose together (one planks kind for a whole crafting table), but for a few
    /// that take plugins' items too (`MAX_MIXES`).
    fn combos(&mut self, slots: &[Option<&Ing>]) -> Vec<Vec<Desc>> {
        let mixes = |ing: &Ing| !ing.own().is_empty() && !ing.only_own();
        let apart = slots.iter().flatten().any(|i| mixes(i)) && slots.iter().flatten().fold(1, |n, i| self.choices(i).len().saturating_mul(n)) <= MAX_MIXES;
        let mut groups: Vec<(&Ing, Vec<Desc>)> = Vec::new();
        let mut slot_group = Vec::with_capacity(slots.len());
        for s in slots {
            match s {
                None => slot_group.push(None),
                Some(ing) => {
                    let g = match groups.iter().position(|(i, _)| *i == *ing && !(apart && mixes(ing))) {
                        Some(g) => g,
                        None => {
                            groups.push((ing, self.choices(ing)));
                            groups.len() - 1
                        }
                    };
                    slot_group.push(Some(g));
                }
            }
        }
        if groups.iter().any(|(_, c)| c.is_empty()) {
            self.dropped += 1;
            return Vec::new();
        }
        let total: usize = groups.iter().map(|(_, c)| c.len()).product();
        let mut out = Vec::with_capacity(total.min(MAX_VARIANTS));
        for n in 0..total.min(MAX_VARIANTS) {
            let mut pick = Vec::with_capacity(groups.len());
            let mut k = n;
            for (_, c) in &groups {
                pick.push(c[k % c.len()]);
                k /= c.len();
            }
            out.push(slot_group.iter().map(|g| g.map_or(Desc::Empty, |g| pick[g])).collect());
        }
        out
    }

    fn net_id(&mut self, recipe: u16) -> u32 {
        self.net.push(recipe);
        self.net.len() as u32
    }

    /// An entry of a recipe of this kind: it is in the recipe book from the start, or once it is
    /// learned. (Who cuts stone sees all there is, on Java too.)
    fn entry(&mut self, recipe: u16, kind: &Kind, id: String) -> Entry {
        let locked = !kind.is_special() && !matches!(kind, Kind::Stonecutting { .. });
        if locked {
            self.locked.push((recipe, id.as_str().into()));
        }
        Entry { net: self.net_id(recipe), id, locked }
    }
}

struct Entry {
    net: u32,
    id: String,
    locked: bool,
}

/// One shaped or shapeless recipe entry. `shape` is (width, height) for shaped ones.
fn write_recipe(b: &mut Vec<u8>, e: &Entry, shape: Option<(u8, u8)>, input: &[Desc], output: &ItemStack, block: &str) {
    b.str(&e.id);
    if let Some((w, h)) = shape {
        b.zz32(w as i32);
        b.zz32(h as i32);
    }
    b.uvar(input.len() as u32);
    for &d in input {
        write_desc(b, d);
    }
    b.uvar(1);
    item::write_item(b, output);
    b.bytes(&[0; 16]); // uuid
    b.str(block);
    b.zz32(0); // priority
    if shape.is_some() {
        b.bool(true); // mirrored patterns match too, as in Java
    }
    b.bool(true); // unlock requirement:
    b.zz32(!e.locked as i32); //   always unlocked
    b.bool(e.locked);
    if e.locked {
        b.uvar(0); // the items that would teach it: the server says so itself
    }
    b.uvar(e.net);
}

fn build() -> (Table, Vec<u8>) {
    let r = recipes();
    let mut tags = HashMap::new();
    for line in include_str!("../../assets/bedrock_item_tags.txt").lines() {
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        let mut v: Vec<&'static str> = it.collect();
        v.sort_unstable();
        tags.entry(v).or_insert(tag);
    }
    let (mut seen, mut shared) = (HashSet::new(), HashSet::new());
    for it in items::ITEMS.iter() {
        if !seen.insert(it.bedrock_id) {
            shared.insert(it.bedrock_id);
        }
    }
    let mut bld = Builder { names: bedrock_names(), tags, shared, net: Vec::new(), locked: Vec::new(), dropped: 0 };
    let (mut shaped, mut shapeless, mut kept, mut transform, mut trim, mut potions, mut containers) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::<[i32; 3]>::new());
    let (mut n_shaped, mut n_shapeless, mut n_kept, mut n_transform, mut n_trim, mut n_potion) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    for (idx, rec) in r.list.iter().enumerate().filter(|(_, r)| !r.kind.makes_nothing()) {
        let idx = idx as u16;
        let key = rec.key.strip_prefix("minecraft:").unwrap_or(&rec.key);
        match &rec.kind {
            Kind::Shaped { w, h, cells, result, .. } => {
                let slots: Vec<Option<&Ing>> = cells.iter().map(|c| c.as_ref()).collect();
                for (v, input) in bld.combos(&slots).into_iter().enumerate() {
                    let e = bld.entry(idx, &rec.kind, format!("{key}_{v}"));
                    write_recipe(&mut shaped, &e, Some((*w, *h)), &input, result, "crafting_table");
                    n_shaped += 1;
                }
            }
            Kind::Shapeless { ings, result } => {
                let slots: Vec<Option<&Ing>> = ings.iter().map(Some).collect();
                for (v, input) in bld.combos(&slots).into_iter().enumerate() {
                    let e = bld.entry(idx, &rec.kind, format!("{key}_{v}"));
                    write_recipe(&mut shapeless, &e, None, &input, result, "crafting_table");
                    n_shapeless += 1;
                }
            }
            // Copying a map: a built-in recipe, which keeps the map's picture.
            Kind::Transmute { add_count: true, .. } => {}
            Kind::Transmute { input, material, min, result, .. } => {
                // One entry per input item: the result may keep the input's item.
                for (v, &it) in input.vanilla().iter().enumerate().take(MAX_VARIANTS) {
                    let out = ItemStack::new(result.item.unwrap_or(it), result.count.max(1));
                    let one = Ing::new(vec![it], Vec::new());
                    let mut slots = vec![Some(&one)];
                    slots.extend(std::iter::repeat_n(Some(material), (*min).max(1) as usize));
                    if let Some(inputs) = bld.combos(&slots).into_iter().next() {
                        let e = bld.entry(idx, &rec.kind, format!("{key}_{v}"));
                        // What is in a shulker box or a bundle stays in it: a list of its own.
                        let name = out.info().name;
                        let holds = name.ends_with("bundle") || name.ends_with("shulker_box") || name.ends_with("_harness") || name.ends_with("_cushion");
                        let (list, n) = if holds { (&mut kept, &mut n_kept) } else { (&mut shapeless, &mut n_shapeless) };
                        write_recipe(list, &e, None, &inputs, &out, "crafting_table");
                        *n += 1;
                    }
                }
            }
            Kind::Cooking { station, ing, result, .. } => {
                let blocks: &[&str] = match station {
                    Station::Furnace => &["furnace"],
                    Station::Blast => &["blast_furnace"],
                    Station::Smoker => &["smoker"],
                    Station::Campfire => &["campfire", "soul_campfire"],
                };
                for (v, input) in bld.combos(&[Some(ing)]).into_iter().enumerate() {
                    for block in blocks {
                        let e = bld.entry(idx, &rec.kind, format!("{key}_{block}_{v}"));
                        write_recipe(&mut shapeless, &e, None, &input, result, block);
                        n_shapeless += 1;
                    }
                }
            }
            // Tipped arrows: one entry per potion.
            Kind::Imbue { source, material, result } => {
                let arrows = bld.combos(&[Some(material)]);
                for &bottle in source.vanilla() {
                    for potion in POTIONS {
                        let mut from = ItemStack::new(bottle, 1);
                        from.set_component("potion_contents", item::potion_contents(potion));
                        let mut out = result.clone();
                        out.set_component("potion_contents", item::potion_contents(potion));
                        let ((id, meta, _), Some(&[arrow])) = (item::ids(&from), arrows.first().map(Vec::as_slice)) else { continue };
                        let Some(&name) = bld.names.get(&id) else { continue };
                        let mut input = [arrow; 9];
                        input[4] = Desc::Name(name, meta);
                        let e = bld.entry(idx, &rec.kind, format!("{key}_{potion}"));
                        write_recipe(&mut shaped, &e, Some((3, 3)), &input, &out, "crafting_table");
                        n_shaped += 1;
                    }
                }
            }
            // Stars and rockets of one dye, for the recipe book; what else goes in is up to
            // the client's built-in recipe.
            Kind::FireworkStar { fuel, dye, result, .. } => {
                for &d in dye.vanilla() {
                    let Some(color) = dye_color(&ItemStack::new(d, 1)) else { continue };
                    let mut out = result.clone();
                    let Some(star) = item::one_color_star(color) else { continue };
                    out.set_component("firework_explosion", star);
                    let one = Ing::new(vec![d], Vec::new());
                    if let Some(input) = bld.combos(&[Some(fuel), Some(&one)]).into_iter().next() {
                        let e = bld.entry(idx, &rec.kind, format!("{key}_{color}"));
                        write_recipe(&mut shapeless, &e, None, &input, &out, "crafting_table");
                        n_shapeless += 1;
                    }
                }
            }
            Kind::FireworkRocket { shell, fuel, star, result } => {
                let (Some(&star), Some(simple)) = (star.vanilla().first(), bld.combos(&[Some(shell), Some(fuel)]).into_iter().next()) else { continue };
                for color in 0..16 {
                    let Some(explosion) = item::one_color_star(color) else { continue };
                    let mut star = ItemStack::new(star, 1);
                    star.set_component("firework_explosion", explosion.clone());
                    let mut fw = Compound::new();
                    fw.insert("flight_duration", Tag::Byte(1));
                    fw.insert("explosions", Tag::List(10, vec![explosion]));
                    let mut out = result.clone();
                    out.set_component("fireworks", Tag::Compound(fw));
                    let (id, meta, _) = item::ids(&star);
                    let Some(&name) = bld.names.get(&id) else { continue };
                    let mut input = simple.clone();
                    input.push(Desc::Name(name, meta));
                    let e = bld.entry(idx, &rec.kind, format!("{key}_{color}"));
                    write_recipe(&mut shapeless, &e, None, &input, &out, "crafting_table");
                    n_shapeless += 1;
                }
            }
            Kind::Stonecutting { ing, result } => {
                for (v, input) in bld.combos(&[Some(ing)]).into_iter().enumerate() {
                    let e = bld.entry(idx, &rec.kind, format!("{key}_{v}"));
                    write_recipe(&mut shapeless, &e, None, &input, result, "stonecutter");
                    n_shapeless += 1;
                }
            }
            Kind::SmithingTransform { template, base, addition, result } => {
                let slots = [template.as_ref(), Some(base), addition.as_ref()];
                for (v, input) in bld.combos(&slots).into_iter().enumerate() {
                    let net = bld.net_id(idx);
                    transform.str(&format!("{key}_{v}"));
                    for &d in &input {
                        write_desc(&mut transform, d);
                    }
                    item::write_item(&mut transform, result);
                    transform.str("smithing_table");
                    transform.uvar(net);
                    n_transform += 1;
                }
            }
            Kind::SmithingTrim { template, base, addition, .. } => {
                for (v, input) in bld.combos(&[Some(template), Some(base), Some(addition)]).into_iter().enumerate() {
                    let net = bld.net_id(idx);
                    trim.str(&format!("{key}_{v}"));
                    for &d in &input {
                        write_desc(&mut trim, d);
                    }
                    trim.str("smithing_table");
                    trim.uvar(net);
                    n_trim += 1;
                }
            }
            Kind::Brewing { input, reagent, output } => {
                // A plugin item (reagent or result) is an item of its own on Bedrock.
                let (out_id, om, _) = item::ids(output);
                let content = crate::plugin::content::get();
                let own = reagent.item.own().iter().filter_map(|id| content.and_then(|r| Some(r.stack(r.item(id)?, 1))));
                let own = own.map(|s| {
                    let (i, m, _) = item::ids(&s);
                    (i, m)
                });
                let reagents: Vec<(i16, u16)> = reagent.item.vanilla().iter().map(|&rg| (items::item(rg).bedrock_id, items::item(rg).bedrock_meta)).chain(own).collect();
                // (Mojang's server says it the same way of a pack's own bottle, and the game lets it into the stand for that.)
                for own in input.item.own() {
                    let Some(bottle) = content.and_then(|r| Some(r.stack(r.item(own)?, 1))) else { continue };
                    let (id, meta, _) = item::ids(&bottle);
                    for &(ri, rm) in &reagents {
                        for v in [id as i32, meta as i32, ri as i32, rm as i32, out_id as i32, om as i32] {
                            potions.zz32(v);
                        }
                        n_potion += 1;
                    }
                }
                for &bottle in input.item.vanilla() {
                    let id = items::item(bottle).bedrock_id;
                    // Another bottle for the same potion is said once, for every potion.
                    let change = output.id != bottle && (!input.asks() || POTIONS.get(om as usize).is_some_and(|p| input.passes(p)));
                    for &(ri, rm) in &reagents {
                        if change {
                            let entry = [id as i32, ri as i32, out_id as i32];
                            if !containers.contains(&entry) {
                                containers.push(entry);
                            }
                        }
                        for (pm, _) in POTIONS.iter().enumerate().filter(|(pm, p)| input.passes(p) && !(change && (!input.asks() || *pm == om as usize))) {
                            potions.zz32(id as i32);
                            potions.zz32(pm as i32);
                            potions.zz32(ri as i32);
                            potions.zz32(rm as i32);
                            potions.zz32(out_id as i32);
                            potions.zz32(om as i32);
                            n_potion += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut p = Vec::with_capacity(shaped.len() + shapeless.len() + 4096);
    p.uvar(super::packets::CRAFTING_DATA);
    p.uvar(n_shaped);
    p.extend_from_slice(&shaped);
    p.uvar(n_shapeless);
    p.extend_from_slice(&shapeless);
    p.uvar(MULTI.len() as u32);
    for (k, u) in MULTI.iter().enumerate() {
        write_uuid(&mut p, u);
        // After the recipes' ids and the enchanting table's three.
        p.uvar(bld.net.len() as u32 + 4 + k as u32);
    }
    p.uvar(n_kept);
    p.extend_from_slice(&kept);
    p.uvar(0); // shapeless chemistry
    p.uvar(0); // shaped chemistry
    p.uvar(n_transform);
    p.extend_from_slice(&transform);
    p.uvar(n_trim);
    p.extend_from_slice(&trim);
    p.uvar(n_potion);
    p.extend_from_slice(&potions);
    p.uvar(containers.len() as u32);
    for v in containers.iter().flatten() {
        p.zz32(*v);
    }
    p.uvar(0); // material reducers
    p.bool(true); // clear recipes
    log::debug!(
        "bedrock recipes: {n_shaped} shaped, {n_shapeless} shapeless, {n_kept} that keep what is inside, {n_transform} smithing, {n_trim} trims, {n_potion} potions, {} dropped, {} bytes",
        bld.dropped,
        p.len()
    );
    bld.net.shrink_to_fit();
    bld.locked.shrink_to_fit();
    (Table { net: bld.net, locked: bld.locked }, super::conn::compress_one(&mut Deflater::new(9), &p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crafting_data() {
        let t = table();
        let packet = batch().1;
        eprintln!("{} bedrock recipes, {} bytes", t.net.len(), packet.len());
        assert!(t.net.len() > 1500, "{} recipes", t.net.len());
        let r = recipes();
        let planks = r.by_key["minecraft:crafting_table"];
        assert!(t.net.contains(&planks));
        // The crafting table uses the planks tag rather than one entry per wood.
        assert_eq!(t.net.iter().filter(|&&x| x == planks).count(), 1);
        assert!(packet.len() > 20_000);
    }

    /// The book hides what is to be learned, and is told of it by the names the entries came with.
    #[test]
    fn recipes_are_learned() {
        let r = recipes();
        let names = |key: &str| table().entries(r.by_key[key]).map(str::to_string).collect::<Vec<_>>();
        assert_eq!(names("minecraft:crafting_table"), ["crafting_table_0"]);
        assert_eq!(names("minecraft:cooked_beef_from_campfire_cooking"), ["cooked_beef_from_campfire_cooking_campfire_0", "cooked_beef_from_campfire_cooking_soul_campfire_0"]);
        assert!(names("minecraft:firework_rocket").is_empty() && names("minecraft:stone_slab_from_stone_stonecutting").is_empty());
        let mut b = Vec::new();
        put_unlocked(&mut b, Unlock::New, &[r.by_key["minecraft:crafting_table"], r.by_key["minecraft:firework_rocket"]]);
        assert_eq!(b, [&[2, 0, 0, 0, 1, 16][..], b"crafting_table_0"].concat());
    }

    #[test]
    fn smelting_tipped_arrows_and_built_in_recipes() {
        let t = table();
        let entries = |key: &str| {
            let r = recipes().by_key[key];
            t.net.iter().filter(|&&x| x == r).count()
        };
        // Campfires and soul campfires are blocks of their own.
        assert_eq!(entries("minecraft:cooked_beef"), 1);
        assert_eq!(entries("minecraft:cooked_beef_from_campfire_cooking"), 2);
        assert_eq!(entries("minecraft:tipped_arrow"), POTIONS.len());
        assert_eq!((entries("minecraft:firework_star"), entries("minecraft:firework_rocket")), (16, 16));
        // A map is copied by the built-in recipe, which keeps its picture.
        assert_eq!(entries("minecraft:map_cloning"), 0);
        let first = enchant_net_base() + 3;
        assert!(!is_multi(first - 1) && is_multi(first) && is_multi(first + MULTI.len() as u32 - 1) && !is_multi(first + MULTI.len() as u32));
    }

    /// A recipe that takes plugins' items too is sent in every mix of them, or, with many places to
    /// fill, once for each kind.
    #[test]
    fn plugin_items_of_a_tag_are_sent_beside_it() {
        let _content = crate::plugin::content::tests::with_test_blocks();
        items::put_in_tags(&[("planks", "flint_test:planks"), ("logs_that_burn", "flint_test:shaft")]);
        crate::game::recipe::install(Some(Default::default()));
        let sent = |key: &str| table().net.iter().filter(|&&x| x == recipes().by_key[key]).count();
        assert_eq!(["minecraft:stick", "minecraft:crafting_table", "minecraft:chest", "minecraft:charcoal"].map(sent), [4, 16, 2, 2]);
        items::put_in_tags(&[]);
        crate::game::recipe::install(None);
    }

    #[test]
    fn data_pack_recipes_get_their_own_table() {
        use crate::game::recipe::install;
        use crate::nbt::Tag;
        let vanilla = table();
        let text = r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:dirt","minecraft:dirt"],"result":{"id":"minecraft:diamond","count":3}}"#;
        let Tag::Compound(c) = crate::game::predicate::json_tag(&serde_json::from_str(text).unwrap()) else { panic!() };
        install(Some([("rp:diamond_from_dirt".to_string(), c)].into_iter().collect()));
        let t = table();
        assert!(!std::ptr::eq(vanilla, t), "a new recipe set has its own table");
        let idx = recipes().by_key["rp:diamond_from_dirt"];
        let net = t.net.iter().position(|&x| x == idx).expect("the pack recipe is sent") as u32 + 1;
        assert_eq!(recipe_of(net), Some(idx));
        assert!(std::ptr::eq(table(), t), "built once");
        install(None);
        assert!(std::ptr::eq(table(), vanilla));
    }

    /// Lines below names change the packet and nothing else, and those of before are not kept.
    #[test]
    fn other_lines_make_another_packet_and_no_other_table() {
        use crate::plugin::item_lines::set;
        // (No other test has to do with this item's lines.)
        let (before, table_before) = (batch(), table());
        for price in 0..3 {
            set("prices", "minecraft:rabbit_stew", vec![format!("Costs {price}")]).unwrap();
            let now = batch();
            assert!(std::ptr::eq(table(), table_before));
            assert!(now.0 != before.0 && now.1 != before.1);
        }
        set("prices", "minecraft:rabbit_stew", Vec::new()).unwrap();
    }
}
