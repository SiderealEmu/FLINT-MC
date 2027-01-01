//! How the game's own types are written in recordings (`pack`): by names rather than by numbers
//! where the numbers are another version's to change, and as the save files have them.

use crate::game::command_out::CmdEvent;
use crate::game::{Blast, DamageKind, ItemStack};
use crate::nbt::{self, Compound, Tag};
use crate::world::dim::Dim;
use serde::de::{Deserializer, Error, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use std::sync::Arc;

/// Bytes, as they are (a chunk in the form region files have it).
#[derive(Debug)]
pub struct Bytes(pub Vec<u8>);

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Bytes;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bytes")
            }
            fn visit_bytes<E: Error>(self, b: &[u8]) -> Result<Bytes, E> {
                Ok(Bytes(b.to_vec()))
            }
        }
        d.deserialize_bytes(V)
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut b = Vec::new();
        nbt::write_network(self, &mut b);
        s.serialize_bytes(&b)
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        nbt::read_network(&Bytes::deserialize(d)?.0).map(|t| t.0).map_err(|e| D::Error::custom(e.0))
    }
}

impl Serialize for Compound {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut b = Vec::new();
        nbt::write_root(self, &mut b);
        s.serialize_bytes(&b)
    }
}

impl<'de> Deserialize<'de> for Compound {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        nbt::read_root(&Bytes::deserialize(d)?.0).map_err(|e| D::Error::custom(e.0))
    }
}

/// The item by its name, how many, and what is special about it.
impl Serialize for ItemStack {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.is_empty() {
            return s.serialize_none();
        }
        let name = crate::data::items::item(self.id).name;
        (name, self.count, self.components.as_deref()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for ItemStack {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let Some((name, count, components)) = <Option<(String, u8, Option<Box<Compound>>)>>::deserialize(d)? else { return Ok(ItemStack::EMPTY) };
        // (An item that is no more: nothing.)
        let Some(id) = crate::data::items::item_id(&name) else { return Ok(ItemStack::EMPTY) };
        Ok(ItemStack { components, ..ItemStack::new(id, count) })
    }
}

impl Serialize for DamageKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for DamageKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Ok(DamageKind::by_name(&name).unwrap_or(DamageKind::Generic))
    }
}

impl Serialize for Dim {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.key())
    }
}

/// (Which it was only says where the recording was made: it is played somewhere else.)
impl<'de> Deserialize<'de> for Dim {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Dim::from_key(&String::deserialize(d)?).unwrap_or(Dim::Overworld))
    }
}

/// `Event::Explosion::blast`: a data pack's own becomes an ordinary one.
pub mod blast {
    use super::*;

    const NAMES: [(Blast, &str); 4] = [(Blast::Normal, "normal"), (Blast::WindCharge, "wind_charge"), (Blast::BreezeWindCharge, "breeze"), (Blast::WindCharged, "wind_charged")];

    pub fn serialize<S: Serializer>(b: &Blast, s: S) -> Result<S::Ok, S::Error> {
        // (Wind Burst looks and sounds like a wind charge.)
        let b = if let Blast::WindBurst(_) = b { &Blast::WindCharge } else { b };
        s.serialize_str(NAMES.iter().find(|n| n.0 == *b).map_or("normal", |n| n.1))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Blast, D::Error> {
        let name = String::deserialize(d)?;
        Ok(NAMES.iter().find(|n| n.1 == name).map_or(Blast::Normal, |n| n.0))
    }
}

/// `Event::Cmd`: of all that commands cause, what others see and hear.
pub mod cmd {
    use super::*;
    use crate::game::particle::Particle;

    #[derive(Serialize, Deserialize)]
    enum Shown {
        Sound { id: String, range: Option<f32>, category: u8, pos: [f64; 3], volume: f32, pitch: f32, seed: i64 },
        SoundFrom { entity: i32, id: String, range: Option<f32>, category: u8, pos: [f64; 3], volume: f32, pitch: f32, seed: i64 },
        SwingArm { id: i32, hand: u8, kind: u8, duration: i32 },
        Particle { particle: Particle, force: bool, pos: [f64; 3], delta: [f32; 3], speed: f32, count: i32 },
        Drifting { particle: Particle, pos: [f64; 3], spread: [f32; 3], speed: [f32; 3], random: u8, #[serde(default = "one")] count: i32 },
        Burst(crate::plugin::sparks::Burst),
    }

    /// (Recordings of before there could be several.)
    fn one() -> i32 {
        1
    }

    macro_rules! same {
        ($from:ident, $to:ident, $v:expr, $else:expr; $($case:ident { $($f:ident),* })*) => {
            match $v {
                $($from::$case { $($f),* } => $to::$case { $($f: $f.clone()),* },)*
                #[allow(unreachable_patterns)]
                _ => $else,
            }
        };
    }


    pub fn serialize<S: Serializer>(e: &Arc<CmdEvent>, s: S) -> Result<S::Ok, S::Error> {
        if let CmdEvent::Burst(b) = &**e {
            return Shown::Burst(b.clone()).serialize(s);
        }
        let shown = same!(CmdEvent, Shown, &**e, return Err(serde::ser::Error::custom("not for a recording"));
            Sound { id, range, category, pos, volume, pitch, seed }
            SoundFrom { entity, id, range, category, pos, volume, pitch, seed }
            SwingArm { id, hand, kind, duration }
            Particle { particle, force, pos, delta, speed, count }
            Drifting { particle, pos, spread, speed, random, count });
        shown.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<CmdEvent>, D::Error> {
        let shown = Shown::deserialize(d)?;
        if let Shown::Burst(b) = shown {
            return Ok(Arc::new(CmdEvent::Burst(b)));
        }
        Ok(Arc::new(same!(Shown, CmdEvent, &shown, unreachable!();
            Sound { id, range, category, pos, volume, pitch, seed }
            SoundFrom { entity, id, range, category, pos, volume, pitch, seed }
            SwingArm { id, hand, kind, duration }
            Particle { particle, force, pos, delta, speed, count }
            Drifting { particle, pos, spread, speed, random, count })))
    }
}

/// What somebody plays with (`plugin::Controls`, which comes from the plugin API's description).
pub mod controls {
    use super::*;
    use crate::plugin::Controls;

    pub fn serialize<S: Serializer>(c: &Controls, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(match c {
            Controls::Keyboard => 0,
            Controls::Touch => 1,
            Controls::Controller => 2,
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Controls, D::Error> {
        Ok([Controls::Keyboard, Controls::Touch, Controls::Controller][u8::deserialize(d)?.min(2) as usize])
    }
}

fn signed_bytes<E: Error>(b: Bytes) -> Result<crate::java::signed::Signature, E> {
    b.0.try_into().map(Arc::new).map_err(|_| E::custom("a signature of another length"))
}

/// The signature of a chat message.
pub mod signature {
    use super::*;
    use crate::java::signed::Signature;

    pub fn serialize<S: Serializer>(v: &Option<Signature>, s: S) -> Result<S::Ok, S::Error> {
        v.as_ref().map(|v| Bytes(v.to_vec())).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Signature>, D::Error> {
        Option::<Bytes>::deserialize(d)?.map(signed_bytes).transpose()
    }
}

/// Several of them.
pub mod signatures {
    use super::*;
    use crate::java::signed::Signature;

    pub fn serialize<S: Serializer>(v: &[Signature], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|v| Bytes(v.to_vec())))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<[Signature]>, D::Error> {
        Vec::<Bytes>::deserialize(d)?.into_iter().map(signed_bytes).collect()
    }
}
