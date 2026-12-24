//! Mobs and other things that move: how they appear, and their values.

use super::turn::{NOTHING, Particle, Turn, put_shorts};
use super::*;
use crate::data::items::entity_type;
use crate::game::ItemStack;
use crate::game::mob::types_gen::ser;
use crate::java::conn::read_lp_vec3;
use crate::java::packets::cb;
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Reader};

/// How a value of today becomes an older one (tools/older/gen.py, `TURNED`).
mod how {
    pub const SAME: u8 = 0;
    pub const UNTIL: u8 = 1;
    pub const PARROT: u8 = 2;
    pub const HAND: u8 = 3;
    pub const MOOSHROOM: u8 = 4;
    pub const SALMON: u8 = 5;
    pub const SHOWN: u8 = 6;
    pub const SHOWS: u8 = 7;
    pub const COLOR: u8 = 8;
    pub const CLOUD: u8 = 9;
}

/// The serializer of a whole tag, gone since 1.21.9.
const TAG: i32 = 16;

impl Older {
    pub(super) fn add_entity(&mut self, p: &mut Turn) -> DResult<bool> {
        let id = p.var()?;
        let uuid = p.bytes(16)?;
        let ours = p.r.var()?;
        let there = p.t.number("entity_type", ours).ok_or(NOTHING)?;
        self.kinds.insert(id, ours as u16);
        let place = p.r.take(24)?;
        let v = read_lp_vec3(&mut p.r)?;
        let turned = p.r.take(3)?;
        let data = p.r.var()?;
        let data = match data {
            _ if ours == entity_type("falling_block") => p.t.state(data),
            // A cushion lies flat: a frame that looks up.
            _ if ours == entity_type("cushion") && self.stands_in(ours) => 1,
            _ => data,
        };
        if p.v < V1_20_2 && ours == entity_type("player") {
            // Players had a packet of their own.
            let mut b = Vec::with_capacity(48);
            b.var(p.t.named(Phase::Play, "add_player").ok_or(NOTHING)?);
            b.var(id);
            b.bytes(uuid);
            b.bytes(place);
            b.bytes(&[turned[1], turned[0]]);
            p.w = b;
            self.more.push(self.packet("rotate_head", |b| {
                b.var(id);
                b.u8(turned[2]);
            })?);
            return Ok(true);
        }
        if p.v < V1_21_5 && ours == entity_type("experience_orb") {
            // So had orbs, with what they are worth; that comes with their values now.
            self.orbs.insert(id, place.try_into().unwrap());
            return Ok(false);
        }
        if ours == entity_type("cushion") && self.stands_in(ours) {
            // (White until it says otherwise.)
            let mut q = Turn::new(p.t, &[], p.t.outgoing(Phase::Play, cb::SET_ENTITY_DATA).ok_or(NOTHING)?);
            q.w.var(id);
            self.cushion(&mut q, &[0])?;
            q.w.u8(0xff);
            self.more.push(q.w);
        }
        p.w.var(there);
        p.w.bytes(place);
        if p.v >= V1_21_9 {
            let mut b = Vec::new();
            crate::java::packets::JavaPut::lp_vec3(&mut b, v);
            p.w.bytes(&b);
        }
        p.w.bytes(turned);
        p.w.var(data);
        if p.v < V1_21_9 {
            put_shorts(v, &mut p.w);
        }
        Ok(true)
    }

    /// Whether the version lacks a kind of mob.
    fn stands_in(&self, kind: i32) -> bool {
        self.t.number("entity_type", kind).is_none_or(|n| self.t.our_number("entity_type", n) != Some(kind))
    }

    pub(super) fn entity_data(&mut self, p: &mut Turn) -> DResult<bool> {
        let id = p.r.var()?;
        let kind = if id == self.me { entity_type("player") } else { self.kinds.get(&id).copied().ok_or(DecodeError("values of nobody"))? as i32 };
        if let Some(place) = self.orbs.remove(&id) {
            self.orb(p, id, place)?;
            return Ok(false);
        }
        p.w.var(id);
        let fields = p.t.fields.get(kind as usize).ok_or(NOTHING)?;
        let mut any = false;
        let cushion = kind == entity_type("cushion") && self.stands_in(kind);
        loop {
            let index = p.r.u8()?;
            if index == 0xff {
                break;
            }
            let s = p.r.var()?;
            let from = p.r.peek_rest();
            skip(&mut p.r, s)?;
            let value = &from[..from.len() - p.r.remaining()];
            if cushion && s == ser::DYE_COLOR {
                any |= self.cushion(p, value)?;
                continue;
            }
            for f in fields.iter().filter(|f| f.ours == index) {
                if cushion && f.ours == 0 {
                    continue;
                }
                let before = p.w.len();
                p.w.u8(f.there);
                let rest = std::mem::replace(&mut p.r, Reader::new(value));
                let done = self.value(p, s, f.how);
                p.r = rest;
                match done {
                    Ok(()) => any = true,
                    Err(_) => p.w.truncate(before),
                }
            }
        }
        p.w.u8(0xff);
        Ok(any)
    }

    /// A cushion of a colour: an unseen frame with a carpet in it.
    fn cushion(&self, p: &mut Turn, value: &[u8]) -> DResult<bool> {
        let color = Reader::new(value).var()?;
        let name = crate::game::banner::DYES.get(color as usize).ok_or(NOTHING)?;
        let carpet = crate::data::items::item_id(&format!("{name}_carpet")).ok_or(NOTHING)?;
        let frame = &p.t.fields[entity_type("item_frame") as usize];
        let item = frame.iter().find(|f| f.ours == crate::game::mob::types_gen::meta::ITEM_FRAME_ITEM).ok_or(NOTHING)?;
        p.w.u8(0);
        p.w.var(ser::BYTE);
        p.w.u8(0x20);
        p.w.u8(item.there);
        p.w.var(ser::ITEM_STACK);
        items::stack(p.t, &ItemStack::new(carpet, 1), &mut p.w);
        Ok(true)
    }

    /// An orb with what it is worth.
    fn orb(&mut self, p: &mut Turn, id: i32, place: [u8; 24]) -> DResult<()> {
        let mut worth = 1;
        while let Ok(index) = p.r.u8() {
            if index == 0xff {
                break;
            }
            let s = p.r.var()?;
            if s == ser::INT && index >= 8 {
                worth = p.r.var()?;
            } else {
                skip(&mut p.r, s)?;
            }
        }
        let b = self.packet("add_experience_orb", |b| {
            b.var(id);
            b.bytes(&place);
            b.i16_be(worth as i16);
        })?;
        self.more.push(b);
        Ok(())
    }

    /// One value, with its serializer before it.
    fn value(&self, p: &mut Turn, s: i32, by: u8) -> DResult<()> {
        match by {
            how::SAME => {
                let there = p.t.serializers.get(s as usize).copied().filter(|&n| n != 0xffff).or((s == ser::OPTIONAL_LIVING_ENTITY_REFERENCE).then_some(13)).ok_or(NOTHING)?;
                p.w.var(there as i32);
                same(p, s)
            }
            how::UNTIL => {
                // When the anger ends, as game time: it was how long it still lasts.
                let until = p.r.uvar64()? as i64;
                p.w.var(ser::INT);
                p.w.var((until - self.time).clamp(0, i32::MAX as i64) as i32);
                Ok(())
            }
            how::PARROT => {
                let n = p.r.var()?;
                let mut c = Compound::new();
                if n > 0 {
                    c.insert("id", Tag::String("minecraft:parrot".into()));
                    c.insert("Variant", Tag::Int(n - 1));
                }
                p.w.var(TAG);
                nbt(p.t, &Tag::Compound(c), &mut p.w);
                Ok(())
            }
            how::HAND => {
                let n = p.r.var()?;
                p.w.var(ser::BYTE);
                p.w.u8(n as u8);
                Ok(())
            }
            how::MOOSHROOM | how::SALMON => {
                let n = p.r.var()? as usize;
                let names: &[&str] = if by == how::MOOSHROOM { &["red", "brown"] } else { &["small", "medium", "large"] };
                p.w.var(ser::STRING);
                p.w.str(names.get(n).ok_or(NOTHING)?);
                Ok(())
            }
            how::SHOWN => {
                let n = p.r.var()?;
                p.w.var(ser::INT);
                p.w.var(p.t.state(n));
                Ok(())
            }
            how::SHOWS => {
                let n = p.r.var()?;
                p.w.var(ser::BOOLEAN);
                p.w.bool(n != 0);
                Ok(())
            }
            how::COLOR | how::CLOUD => {
                // Clouds and bubbles had a colour, not a particle.
                let n = if by == how::CLOUD { 1 } else { p.r.var()? };
                let mut sum = [0; 3];
                let mut colors = 0;
                for _ in 0..n {
                    let q = Particle::read(&mut p.r)?;
                    if matches!(crate::game::particle::name(q.ty), "entity_effect" | "effect" | "instant_effect") {
                        [16, 8, 0].iter().zip(&mut sum).for_each(|(s, c)| *c += q.numbers[0] >> s & 0xff);
                        colors += 1;
                    }
                }
                p.w.var(ser::INT);
                p.w.var(if colors == 0 { 0 } else { sum.iter().fold(0, |v, c| v << 8 | c / colors) });
                Ok(())
            }
            _ => Err(NOTHING),
        }
    }
}

/// The registry of a mob's variants, by the serializer.
fn variants(s: i32) -> Option<&'static str> {
    Some(match s {
        ser::CAT_VARIANT => "cat_variant",
        ser::CAT_SOUND_VARIANT => "cat_sound_variant",
        ser::COW_VARIANT => "cow_variant",
        ser::COW_SOUND_VARIANT => "cow_sound_variant",
        ser::WOLF_VARIANT => "wolf_variant",
        ser::WOLF_SOUND_VARIANT => "wolf_sound_variant",
        ser::FROG_VARIANT => "frog_variant",
        ser::PIG_VARIANT => "pig_variant",
        ser::PIG_SOUND_VARIANT => "pig_sound_variant",
        ser::CHICKEN_VARIANT => "chicken_variant",
        ser::CHICKEN_SOUND_VARIANT => "chicken_sound_variant",
        ser::ZOMBIE_NAUTILUS_VARIANT => "zombie_nautilus_variant",
        _ => return None,
    })
}

fn same(p: &mut Turn, s: i32) -> DResult<()> {
    match s {
        ser::COMPONENT => p.text(),
        ser::OPTIONAL_COMPONENT => p.opt(Turn::text).map(drop),
        ser::ITEM_STACK => p.item().map(drop),
        ser::BLOCK_STATE | ser::OPTIONAL_BLOCK_STATE => p.state().map(drop),
        ser::PARTICLE => p.particle(),
        ser::PARTICLES => p
            .some(|p| {
                let q = Particle::read(&mut p.r)?;
                let Ok((there, name)) = p.particle_there(q.ty) else { return Ok(false) };
                p.w.var(there);
                p.particle_data(&q, name)?;
                Ok(true)
            })
            .map(drop),
        ser::VILLAGER_DATA => {
            p.reg("villager_type")?;
            p.reg("villager_profession")?;
            p.var().map(drop)
        }
        ser::PAINTING_VARIANT => painting(p),
        _ => {
            if let Some(registry) = variants(s) {
                let n = p.reg(registry)?;
                // A wolf's kind could be given by value in 1.21 to 1.21.4.
                if registry == "wolf_variant" && (V1_21..V1_21_5).contains(&p.v) {
                    p.w.pop();
                    let there = p.t.number(registry, n).ok_or(NOTHING)?;
                    p.w.var(there + 1);
                }
                return Ok(());
            }
            p.rest();
            Ok(())
        }
    }
}

fn painting(p: &mut Turn) -> DResult<()> {
    if p.v >= V1_21 {
        return p.holder("painting_variant", |p| {
            p.var()?;
            p.var()?;
            p.str()?;
            if p.v >= V1_21_2 {
                p.opt(Turn::text)?;
                p.opt(Turn::text)?;
            }
            Ok(())
        });
    }
    let n = p.r.var()?;
    let there = if n == 0 { 0 } else { p.t.number("painting_variant", n - 1).ok_or(NOTHING)? };
    p.w.var(there);
    Ok(())
}

/// Go past a value.
pub(super) fn skip(r: &mut Reader, s: i32) -> DResult<()> {
    match s {
        ser::BYTE | ser::BOOLEAN => r.skip(1),
        ser::LONG => r.uvar64().map(drop),
        ser::FLOAT => r.skip(4),
        ser::STRING => r.str(32767).map(drop),
        ser::COMPONENT => crate::game::item::read_nbt(r).map(drop),
        ser::OPTIONAL_COMPONENT => {
            if r.bool()? {
                crate::game::item::read_nbt(r)?;
            }
            Ok(())
        }
        ser::ITEM_STACK => ItemStack::read_java(r).map(drop),
        ser::ROTATIONS | ser::VECTOR3 => r.skip(12),
        ser::BLOCK_POS => r.skip(8),
        ser::OPTIONAL_BLOCK_POS => {
            let there = r.bool()?;
            r.skip(if there { 8 } else { 0 })
        }
        ser::OPTIONAL_LIVING_ENTITY_REFERENCE => {
            let there = r.bool()?;
            r.skip(if there { 16 } else { 0 })
        }
        ser::PARTICLE => Particle::read(r).map(drop),
        ser::PARTICLES => (0..r.var()?).try_for_each(|_| Particle::read(r).map(drop)),
        ser::VILLAGER_DATA => (0..3).try_for_each(|_| r.var().map(drop)),
        ser::OPTIONAL_GLOBAL_POS => {
            if r.bool()? {
                r.str(32767)?;
                r.skip(8)?;
            }
            Ok(())
        }
        ser::PAINTING_VARIANT => {
            if r.var()? == 0 {
                r.var()?;
                r.var()?;
                r.str(32767)?;
                for _ in 0..2 {
                    if r.bool()? {
                        crate::game::item::read_nbt(r)?;
                    }
                }
            }
            Ok(())
        }
        ser::QUATERNION => r.skip(16),
        ser::RESOLVABLE_PROFILE => {
            if r.bool()? {
                r.skip(16)?;
                r.str(16)?;
            } else {
                if r.bool()? {
                    r.str(16)?;
                }
                if r.bool()? {
                    r.skip(16)?;
                }
            }
            for _ in 0..r.var()? {
                r.str(64)?;
                r.str(32767)?;
                if r.bool()? {
                    r.str(1024)?;
                }
            }
            for _ in 0..3 {
                if r.bool()? {
                    r.str(32767)?;
                }
            }
            if r.bool()? {
                r.skip(1)?;
            }
            Ok(())
        }
        0..=43 => r.var().map(drop),
        _ => Err(DecodeError("bad serializer")),
    }
}
