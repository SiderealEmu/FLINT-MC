//! Reading a packet of today and writing it the way an older version reads it, value by value.

use super::*;
use crate::java::conn::read_lp_vec3;
use crate::data::items::{ENTITY_TYPES, ITEMS};
use crate::game::{ItemStack, particle};
use crate::nbt::Tag;
use crate::net::buf::{DResult, DecodeError, Put, Reader};

/// What a version has nothing for: the packet is not sent.
pub const NOTHING: DecodeError = DecodeError("nothing like it in this version");

pub struct Turn<'a> {
    pub r: Reader<'a>,
    pub w: Vec<u8>,
    pub t: &'static Tables,
    pub v: i32,
}

impl<'a> Turn<'a> {
    pub fn new(t: &'static Tables, data: &'a [u8], id: i32) -> Self {
        let mut w = Vec::with_capacity(data.len() + 16);
        w.var(id);
        Turn { r: Reader::new(data), w, t, v: t.protocol }
    }

    // ---------------- as it is ----------------

    pub fn bytes(&mut self, n: usize) -> DResult<&'a [u8]> {
        let b = self.r.take(n)?;
        self.w.extend_from_slice(b);
        Ok(b)
    }

    pub fn var(&mut self) -> DResult<i32> {
        let v = self.r.var()?;
        self.w.var(v);
        Ok(v)
    }

    pub fn u8(&mut self) -> DResult<u8> {
        Ok(self.bytes(1)?[0])
    }

    pub fn bool(&mut self) -> DResult<bool> {
        Ok(self.u8()? != 0)
    }

    pub fn str(&mut self) -> DResult<&'a str> {
        let s = self.r.str(262144)?;
        self.w.str(s);
        Ok(s)
    }

    /// The rest of the packet.
    pub fn rest(&mut self) {
        let b = self.r.rest();
        self.w.extend_from_slice(b);
    }

    /// A value that may be missing.
    pub fn opt(&mut self, f: impl FnOnce(&mut Self) -> DResult<()>) -> DResult<bool> {
        let there = self.bool()?;
        if there {
            f(self)?;
        }
        Ok(there)
    }

    pub fn list(&mut self, mut f: impl FnMut(&mut Self) -> DResult<()>) -> DResult<()> {
        for _ in 0..self.count()? {
            f(self)?;
        }
        Ok(())
    }

    /// How many follow, already written.
    fn count(&mut self) -> DResult<i32> {
        let n = self.var()?;
        if n < 0 { Err(DecodeError("negative count")) } else { Ok(n) }
    }

    /// A list whose entries the version may lack: those `f` has nothing for are left out.
    pub fn some(&mut self, mut f: impl FnMut(&mut Self) -> DResult<bool>) -> DResult<i32> {
        let n = self.r.var()?;
        let before = std::mem::take(&mut self.w);
        let mut out = Vec::new();
        let mut kept = 0;
        for _ in 0..n {
            self.w.clear();
            if f(self)? {
                out.extend_from_slice(&self.w);
                kept += 1;
            }
        }
        self.w = before;
        self.w.var(kept);
        self.w.extend_from_slice(&out);
        Ok(kept)
    }

    // ---------------- by their numbers and names ----------------

    /// An entry of a registry. Without one the packet has no meaning there.
    pub fn reg(&mut self, registry: &str) -> DResult<i32> {
        let n = self.r.var()?;
        self.w.var(self.t.number(registry, n).ok_or(NOTHING)?);
        Ok(n)
    }

    /// An entry, or the value itself (after a zero).
    pub fn holder(&mut self, registry: &str, own: impl FnOnce(&mut Self) -> DResult<()>) -> DResult<()> {
        let n = self.r.var()?;
        if n == 0 {
            self.w.var(0);
            return own(self);
        }
        self.w.var(self.t.number(registry, n - 1).ok_or(NOTHING)? + 1);
        Ok(())
    }

    /// Entries by a tag or one by one (`HolderSet`).
    pub fn set(&mut self, registry: &str) -> DResult<()> {
        let n = self.r.var()?;
        if n == 0 {
            self.w.var(0);
            self.str()?;
            return Ok(());
        }
        let mut l = Vec::with_capacity(n as usize - 1);
        for _ in 1..n {
            if let Some(there) = self.t.number(registry, self.r.var()?) {
                if !l.contains(&there) {
                    l.push(there);
                }
            }
        }
        self.w.var(l.len() as i32 + 1);
        l.into_iter().for_each(|n| self.w.var(n));
        Ok(())
    }

    pub fn state(&mut self) -> DResult<i32> {
        let n = self.r.var()?;
        self.w.var(self.t.state(n));
        Ok(n)
    }

    pub fn sound(&mut self) -> DResult<()> {
        let n = self.r.var()?;
        if n > 0 {
            sound(self.t, n - 1, &mut self.w);
            return Ok(());
        }
        // By its name: one that the version lacks may have a relative.
        let name = self.r.str(32767)?;
        let range = if self.r.bool()? { Some(self.r.f32_be()?) } else { None };
        self.w.var(0);
        self.w.str(&self.sound_name(name));
        self.w.bool(range.is_some());
        range.iter().for_each(|&r| self.w.f32_be(r));
        Ok(())
    }

    /// What the version calls a sound.
    pub fn sound_name(&self, name: &str) -> String {
        let known = name.strip_prefix("minecraft:").and_then(crate::game::wire::sound_id);
        match known {
            Some(n) => match self.t.number("sound_event", n).and_then(|n| self.t.their_name("sound_event", crate::game::wire::sound_names(), n)) {
                Some(theirs) => format!("minecraft:{theirs}"),
                None => "minecraft:intentionally_empty".into(),
            },
            None => name.to_string(),
        }
    }

    pub fn text(&mut self) -> DResult<()> {
        let v = crate::game::item::read_nbt(&mut self.r)?;
        text::put(self.t, &v, &mut self.w);
        Ok(())
    }

    pub fn item(&mut self) -> DResult<ItemStack> {
        let s = ItemStack::read_java(&mut self.r)?;
        items::stack(self.t, &s, &mut self.w);
        Ok(s)
    }

    pub fn template(&mut self) -> DResult<()> {
        let s = read_template(&mut self.r)?;
        items::template(self.t, &s, &mut self.w);
        Ok(())
    }

    /// The number of a window: a byte before 1.21.2.
    pub fn window(&mut self) -> DResult<()> {
        let n = self.r.var()?;
        if self.v < V1_21_2 { self.w.u8(n as u8) } else { self.w.var(n) }
        Ok(())
    }

    /// A velocity: three shorts before 1.21.9.
    pub fn velocity(&mut self) -> DResult<()> {
        if self.v >= V1_21_9 {
            let from = self.r.peek_rest();
            read_lp_vec3(&mut self.r)?;
            let n = from.len() - self.r.remaining();
            self.w.extend_from_slice(&from[..n]);
            return Ok(());
        }
        let v = read_lp_vec3(&mut self.r)?;
        put_shorts(v, &mut self.w);
        Ok(())
    }

    // ---------------- particles ----------------

    /// A particle with what it carries.
    pub fn particle(&mut self) -> DResult<()> {
        let p = Particle::read(&mut self.r)?;
        let (there, name) = self.particle_there(p.ty)?;
        self.w.var(there);
        self.particle_data(&p, name)
    }

    /// The number of a particle there, and what it is called.
    pub fn particle_there(&self, ty: u16) -> DResult<(i32, &'static str)> {
        let there = self.t.number("particle_type", ty as i32).ok_or(NOTHING)?;
        Ok((there, self.t.their_name("particle_type", &particle::NAMES, there).unwrap_or("")))
    }

    /// What a particle of the version by this name carries.
    pub fn particle_data(&mut self, p: &Particle, name: &str) -> DResult<()> {
        let (v, t) = (self.v, self.t);
        let b = &mut self.w;
        match name {
            "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => b.var(t.state(p.numbers[0])),
            "geyser" | "geyser_plume" => b.i32_be(p.numbers[0]),
            "geyser_base" | "geyser_poof" => {
                b.i32_be(p.numbers[0]);
                b.f32_be(p.floats[0]);
            }
            "dragon_breath" if v >= V1_21_9 => b.f32_be(p.floats[0]),
            "dust" | "dust_color_transition" => {
                let color = |b: &mut Vec<u8>, c: i32| {
                    if v >= V1_21_2 {
                        b.i32_be(c);
                    } else {
                        rgb(c).iter().for_each(|c| b.f32_be(*c));
                    }
                };
                color(b, p.numbers[0]);
                if name == "dust" {
                    b.f32_be(p.floats[0]);
                } else if v < V1_20_5 {
                    // (The size stood between the two colours.)
                    b.f32_be(p.floats[0]);
                    color(b, p.numbers[1]);
                } else {
                    color(b, p.numbers[1]);
                    b.f32_be(p.floats[0]);
                }
            }
            "effect" | "instant_effect" if v >= V1_21_9 => {
                b.i32_be(p.numbers[0]);
                b.f32_be(p.floats[0]);
            }
            "entity_effect" if v >= V1_20_5 => b.i32_be(p.numbers[0]),
            "tinted_leaves" => b.i32_be(p.numbers[0]),
            "flash" if v >= V1_21_9 => b.i32_be(p.numbers[0]),
            "sculk_charge" => b.f32_be(p.floats[0]),
            "current_down" | "bubble_column_up" if v >= V26_4 => b.f32_be(p.floats[0]),
            "item" => items::template(t, &p.item, b),
            "shriek" => b.var(p.numbers[0]),
            "trail" => {
                p.at.iter().for_each(|c| b.f64_be(*c));
                b.i32_be(p.numbers[0]);
                if v >= V1_21_4 {
                    b.var(p.numbers[1]);
                }
            }
            "vibration" => {
                if v < V1_20_3 {
                    b.str(if p.numbers[0] == 0 { "minecraft:block" } else { "minecraft:entity" });
                } else {
                    b.var(p.numbers[0]);
                }
                if p.numbers[0] == 0 {
                    b.i64_be(p.block);
                } else {
                    b.var(p.numbers[1]);
                    b.f32_be(p.floats[0]);
                }
                b.var(p.numbers[2]);
            }
            _ => {}
        }
        Ok(())
    }
}

fn rgb(c: i32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 0xff) as f32 / 255.0)
}

pub fn read_template(r: &mut Reader) -> DResult<ItemStack> {
    let t: Tag = crate::game::item::read_template(r)?;
    Ok(crate::game::item::template_stack(&t))
}

pub fn put_shorts(v: [f64; 3], b: &mut Vec<u8>) {
    v.iter().for_each(|c| b.i16_be((c.clamp(-3.9, 3.9) * 8000.0) as i16));
}

/// A particle of today with what it carries.
pub struct Particle {
    pub ty: u16,
    pub numbers: [i32; 3],
    pub floats: [f32; 1],
    pub at: [f64; 3],
    pub block: i64,
    pub item: ItemStack,
}

impl Particle {
    pub fn read(r: &mut Reader) -> DResult<Particle> {
        let ty = r.var()? as u16;
        // (What a particle has that carries less than its stand-in.)
        let mut p = Particle { ty, numbers: [-1, 0, 0], floats: [1.0], at: [0.0; 3], block: 0, item: ItemStack::new(1, 1) };
        match particle::name(ty) {
            "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" | "shriek" => p.numbers[0] = r.var()?,
            "geyser" | "geyser_plume" | "entity_effect" | "tinted_leaves" | "flash" => p.numbers[0] = r.i32_be()?,
            "geyser_base" | "geyser_poof" | "effect" | "instant_effect" | "dust" => {
                p.numbers[0] = r.i32_be()?;
                p.floats[0] = r.f32_be()?;
            }
            "dust_color_transition" => {
                p.numbers[0] = r.i32_be()?;
                p.numbers[1] = r.i32_be()?;
                p.floats[0] = r.f32_be()?;
            }
            "dragon_breath" | "sculk_charge" | "current_down" | "bubble_column_up" => p.floats[0] = r.f32_be()?,
            "item" => p.item = read_template(r)?,
            "trail" => {
                for c in &mut p.at {
                    *c = r.f64_be()?;
                }
                p.numbers[0] = r.i32_be()?;
                p.numbers[1] = r.var()?;
            }
            "vibration" => {
                p.numbers[0] = r.var()?;
                if p.numbers[0] == 0 {
                    p.block = r.i64_be()?;
                } else {
                    p.numbers[1] = r.var()?;
                    p.floats[0] = r.f32_be()?;
                }
                p.numbers[2] = r.var()?;
            }
            _ => {}
        }
        Ok(p)
    }
}

/// Our name of an item or a mob by number, for the names versions go by.
pub fn item_there(t: &'static Tables, name: &str) -> String {
    use std::sync::OnceLock;
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    let names = NAMES.get_or_init(|| ITEMS.iter().map(|i| i.name).collect());
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    match crate::data::items::item_id(short).and_then(|n| t.their_name("item", names, items::shown(t, n).0)) {
        Some(n) => format!("minecraft:{n}"),
        None => name.to_string(),
    }
}

pub fn entity_there(t: &'static Tables, kind: i32) -> Option<&'static str> {
    t.their_name("entity_type", ENTITY_TYPES, t.number("entity_type", kind)?)
}
