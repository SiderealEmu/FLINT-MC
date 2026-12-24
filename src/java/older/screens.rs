//! Recipes, trades and advancements for older versions.

use super::turn::{NOTHING, Turn, read_template};
use super::*;
use crate::game::ItemStack;
use crate::game::item::component_name;
use crate::nbt::Compound;
use crate::net::buf::{DResult, DecodeError, Put, Reader};

/// Some items: by a tag, or one by one (`HolderSet`).
#[derive(Debug, Clone)]
pub(super) enum Items {
    Tag(String),
    These(Vec<i32>),
}

impl Items {
    fn read(r: &mut Reader) -> DResult<Items> {
        let n = r.var()?;
        Ok(if n == 0 { Items::Tag(r.str(32767)?.to_string()) } else { Items::These((1..n).map(|_| r.var()).collect::<DResult<_>>()?) })
    }

    fn put(&self, t: &'static Tables, b: &mut Vec<u8>) {
        match self {
            Items::Tag(n) => {
                b.var(0);
                b.str(n);
            }
            Items::These(l) => {
                let mut there: Vec<i32> = Vec::with_capacity(l.len());
                for n in l.iter().filter_map(|&n| t.number("item", n)) {
                    if !there.contains(&n) {
                        there.push(n);
                    }
                }
                b.var(there.len() as i32 + 1);
                there.iter().for_each(|&n| b.var(n));
            }
        }
    }
}

/// What a slot of a recipe shows (`SlotDisplay`), in the order of today's registry.
#[derive(Debug, Clone)]
pub(super) enum Slot {
    Empty,
    Fuel,
    AnyPotion(Box<Slot>),
    With(Box<Slot>, i32),
    Item(i32),
    Stack(Box<ItemStack>),
    Of(Items),
    Dyed(Box<Slot>, Box<Slot>),
    /// The pattern as its bytes.
    Trim(Box<Slot>, Box<Slot>, Vec<u8>),
    Remainder(Box<Slot>, Box<Slot>),
    All(Vec<Slot>),
}

const EMPTY: i32 = 0;
const FUEL: i32 = 1;
const ANY_POTION: i32 = 2;
const WITH: i32 = 3;
const ITEM: i32 = 4;
const STACK: i32 = 5;
const OF: i32 = 6;
const DYED: i32 = 7;
const TRIM: i32 = 8;
const REMAINDER: i32 = 9;
const ALL: i32 = 10;

impl Slot {
    fn read(r: &mut Reader) -> DResult<Slot> {
        let one = |r: &mut Reader| Slot::read(r).map(Box::new);
        Ok(match r.var()? {
            EMPTY => Slot::Empty,
            FUEL => Slot::Fuel,
            ANY_POTION => Slot::AnyPotion(one(r)?),
            WITH => Slot::With(one(r)?, r.var()?),
            ITEM => Slot::Item(r.var()?),
            STACK => Slot::Stack(Box::new(read_template(r)?)),
            OF => Slot::Of(Items::read(r)?),
            DYED => Slot::Dyed(one(r)?, one(r)?),
            TRIM => {
                let (a, b) = (one(r)?, one(r)?);
                let from = r.peek_rest();
                if r.var()? == 0 {
                    r.str(32767)?;
                    crate::game::item::read_nbt(r)?;
                    r.bool()?;
                }
                Slot::Trim(a, b, from[..from.len() - r.remaining()].to_vec())
            }
            REMAINDER => Slot::Remainder(one(r)?, one(r)?),
            ALL => Slot::All((0..r.var()?).map(|_| Slot::read(r)).collect::<DResult<_>>()?),
            _ => return Err(DecodeError("bad slot display")),
        })
    }

    fn put(&self, t: &'static Tables, b: &mut Vec<u8>) {
        let number = |n: i32| t.exact("slot_display", n);
        let begin = |b: &mut Vec<u8>, n: i32| b.var(number(n).unwrap_or(0));
        match self {
            Slot::Empty => begin(b, EMPTY),
            Slot::Fuel => begin(b, FUEL),
            // What the version cannot show in turns it shows plain.
            Slot::AnyPotion(s) => {
                if let Some(n) = number(ANY_POTION) {
                    b.var(n);
                }
                s.put(t, b);
            }
            Slot::With(s, component) => match (number(WITH), t.number("data_component_type", *component)) {
                (Some(n), Some(c)) => {
                    b.var(n);
                    s.put(t, b);
                    b.var(c);
                }
                _ => s.put(t, b),
            },
            Slot::Item(n) => match t.exact("item", *n) {
                Some(there) => {
                    begin(b, ITEM);
                    b.var(there);
                }
                // By a stack that tells its name.
                None => {
                    begin(b, STACK);
                    items::template(t, &ItemStack::new(*n as u16, 1), b);
                }
            },
            Slot::Stack(s) => {
                begin(b, STACK);
                items::template(t, s, b);
            }
            Slot::Of(Items::These(l)) if t.protocol < V26_3 || l.iter().any(|&n| t.exact("item", n).is_none()) => {
                Slot::All(l.iter().map(|&n| Slot::Item(n)).collect()).put(t, b);
            }
            Slot::Of(i) => {
                begin(b, OF);
                match i {
                    Items::Tag(n) if t.protocol < V26_3 => b.str(n),
                    _ => i.put(t, b),
                }
            }
            Slot::Dyed(dye, target) => match number(DYED) {
                Some(n) => {
                    b.var(n);
                    dye.put(t, b);
                    target.put(t, b);
                }
                None => target.put(t, b),
            },
            Slot::Trim(base, material, pattern) => {
                let n = Reader::new(pattern).var().unwrap_or(0);
                let there = if n == 0 { Some(0) } else { t.exact("trim_pattern", n - 1).map(|n| n + 1) };
                let Some(there) = there else { return base.put(t, b) };
                begin(b, TRIM);
                base.put(t, b);
                material.put(t, b);
                if t.protocol >= V1_21_5 {
                    b.var(there);
                    if n == 0 {
                        b.bytes(&pattern[1..]);
                    }
                    return;
                }
                let name = crate::data::java_registry("trim_pattern").get(n as usize - (n > 0) as usize).copied().unwrap_or("");
                let item = crate::data::items::item_id(&format!("{name}_armor_trim_smithing_template"));
                item.map_or(Slot::Empty, |i| Slot::Item(i as i32)).put(t, b);
            }
            Slot::Remainder(a, c) => {
                begin(b, REMAINDER);
                a.put(t, b);
                c.put(t, b);
            }
            Slot::All(l) => {
                begin(b, ALL);
                b.var(l.len() as i32);
                l.iter().for_each(|s| s.put(t, b));
            }
        }
    }
}

/// A whole recipe as shown (`RecipeDisplay`), without the table it is made at.
pub(super) enum Shown {
    Shapeless { slots: Vec<Slot>, result: Slot },
    Shaped { w: i32, h: i32, slots: Vec<Slot>, result: Slot },
    Cooking { from: Slot, result: Slot, time: i32, xp: f32 },
    Cut { from: Slot, result: Slot },
    Smithing { template: Slot, base: Slot, addition: Slot, result: Slot },
}

impl Shown {
    pub fn read(r: &mut Reader) -> DResult<Shown> {
        let slots = |r: &mut Reader| (0..r.var()?).map(|_| Slot::read(r)).collect::<DResult<Vec<_>>>();
        let what = r.var()?;
        let shown = match what {
            0 => Shown::Shapeless { slots: slots(r)?, result: Slot::read(r)? },
            1 => Shown::Shaped { w: r.var()?, h: r.var()?, slots: slots(r)?, result: Slot::read(r)? },
            2 => {
                let (from, _fuel, result, _table) = (Slot::read(r)?, Slot::read(r)?, Slot::read(r)?, Slot::read(r)?);
                return Ok(Shown::Cooking { from, result, time: r.var()?, xp: r.f32_be()? });
            }
            3 => Shown::Cut { from: Slot::read(r)?, result: Slot::read(r)? },
            4 => Shown::Smithing { template: Slot::read(r)?, base: Slot::read(r)?, addition: Slot::read(r)?, result: Slot::read(r)? },
            _ => return Err(DecodeError("bad recipe display")),
        };
        Slot::read(r)?;
        Ok(shown)
    }
}

impl Turn<'_> {
    fn slot(&mut self) -> DResult<()> {
        Slot::read(&mut self.r)?.put(self.t, &mut self.w);
        Ok(())
    }

    /// A whole recipe as shown (`RecipeDisplay`).
    fn recipe(&mut self) -> DResult<()> {
        match self.reg("recipe_display")? {
            0 => {
                self.list(Turn::slot)?;
                self.slot()?;
                self.slot()
            }
            1 => {
                self.var()?;
                self.var()?;
                self.list(Turn::slot)?;
                self.slot()?;
                self.slot()
            }
            2 => {
                (0..4).try_for_each(|_| self.slot())?;
                self.var()?;
                self.bytes(4).map(drop)
            }
            3 => (0..3).try_for_each(|_| self.slot()),
            4 => (0..5).try_for_each(|_| self.slot()),
            _ => Err(NOTHING),
        }
    }
}

pub(super) fn recipes(p: &mut Turn) -> DResult<bool> {
    if p.v < V1_21_2 {
        return super::recipes::all(p);
    }
    // What goes into which slot.
    p.list(|p| {
        p.str()?;
        let n = p.r.var()?;
        let l = Items::These((0..n).map(|_| p.r.var()).collect::<DResult<_>>()?);
        let mut b = Vec::new();
        l.put(p.t, &mut b);
        // (A plain list: one less than a set says.)
        let mut r = Reader::new(&b);
        let n = r.var()? - 1;
        p.w.var(n);
        p.w.bytes(r.rest());
        Ok(())
    })?;
    // What a stonecutter makes. A click says which button by its place among those for an
    // item, so the recipes for an item that the version lacks must not mix with others.
    p.some(|p| {
        let mut from = Items::read(&mut p.r)?;
        let to = Slot::read(&mut p.r)?;
        if let Items::These(l) = &mut from {
            l.retain(|&n| p.t.exact("item", n).is_some());
            if l.is_empty() {
                return Ok(false);
            }
        }
        from.put(p.t, &mut p.w);
        to.put(p.t, &mut p.w);
        Ok(true)
    })?;
    Ok(true)
}

pub(super) fn book_add(p: &mut Turn) -> DResult<bool> {
    p.some(|p| {
        p.var()?;
        let shown = p.recipe();
        if shown.is_err() {
            return Err(DecodeError("bad recipe"));
        }
        p.var()?;
        p.reg("recipe_book_category")?;
        p.opt(|p| {
            p.list(|p| {
                Items::read(&mut p.r)?.put(p.t, &mut p.w);
                Ok(())
            })
        })?;
        p.u8()?;
        Ok(true)
    })?;
    p.bool()?;
    Ok(true)
}

pub(super) fn ghost(p: &mut Turn) -> DResult<bool> {
    p.window()?;
    p.recipe()?;
    Ok(true)
}

/// What a trade asks for: an item with the components it must have.
fn cost(p: &mut Turn) -> DResult<()> {
    let (id, count) = (p.r.var()?, p.r.var()?);
    let mut c = Compound::new();
    for _ in 0..p.r.var()? {
        let name = component_name(p.r.var()?).ok_or(DecodeError("bad component type"))?;
        c.insert(format!("minecraft:{name}"), crate::game::wire::decode(name, &mut p.r)?);
    }
    let s = ItemStack { id: id as u16, count: count.clamp(1, 99) as u8, components: (!c.0.is_empty()).then(|| Box::new(c)) };
    if p.v < V1_20_5 {
        items::stack(p.t, &s, &mut p.w);
    } else {
        items::cost(p.t, &s, &mut p.w);
    }
    Ok(())
}

pub(super) fn offers(p: &mut Turn) -> DResult<()> {
    p.var()?;
    p.list(|p| {
        cost(p)?;
        p.item()?;
        if p.v < V1_20_5 {
            if p.r.bool()? {
                cost(p)?;
            } else {
                items::stack(p.t, &ItemStack::EMPTY, &mut p.w);
            }
        } else {
            p.opt(cost)?;
        }
        p.bytes(1 + 4 * 6).map(drop)
    })
}

pub(super) fn advancements(p: &mut Turn) -> DResult<()> {
    p.bool()?;
    p.list(|p| {
        p.str()?;
        p.opt(|p| p.str().map(drop))?;
        // Where it stands came with its look until 26.3, and is last now.
        let mut place = None;
        p.opt(|p| {
            p.text()?;
            p.text()?;
            p.template()?;
            p.var()?;
            let flags = i32::from_be_bytes(p.bytes(4)?.try_into().unwrap());
            if flags & 1 != 0 {
                let name = p.r.str(32767)?;
                if p.v < V1_21_5 {
                    let (space, path) = name.split_once(':').unwrap_or(("minecraft", name));
                    p.w.str(&format!("{space}:textures/{path}.png"));
                } else {
                    p.w.str(name);
                }
            }
            place = Some(p.w.len());
            Ok(())
        })?;
        if p.v < V1_20_2 {
            // The names of all there is to do came before what of it is needed.
            let from = p.r.peek_rest();
            let mut names: Vec<String> = Vec::new();
            for _ in 0..p.r.var()? {
                for _ in 0..p.r.var()? {
                    let n = p.r.str(32767)?.to_string();
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
            p.w.var(names.len() as i32);
            names.iter().for_each(|n| p.w.str(n));
            p.r = Reader::new(from);
        }
        p.list(|p| p.list(|p| p.str().map(drop)))?;
        p.bool()?;
        if p.v >= V26_3 {
            return p.bytes(8).map(drop);
        }
        let xy = p.r.take(8)?;
        if let Some(at) = place {
            p.w.splice(at..at, xy.iter().copied());
        }
        Ok(())
    })?;
    p.list(|p| p.str().map(drop))?;
    p.list(|p| {
        p.str()?;
        p.list(|p| {
            p.str()?;
            p.opt(|p| p.bytes(8).map(drop)).map(drop)
        })
    })?;
    if p.v < V1_21_5 {
        p.r.rest();
    }
    Ok(())
}
