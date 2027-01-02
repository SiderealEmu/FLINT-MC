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
#[derive(Clone, Debug)]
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
        // (Not `none`: a hand that is known to be empty is another thing than none at all.)
        if self.is_empty() {
            return s.serialize_bool(false);
        }
        let name = crate::data::items::item(self.id).name;
        (name, self.count, self.components.as_deref()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for ItemStack {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ItemStack;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an item")
            }
            fn visit_bool<E: Error>(self, _: bool) -> Result<ItemStack, E> {
                Ok(ItemStack::EMPTY)
            }
            // (How recordings had it at first.)
            fn visit_none<E: Error>(self) -> Result<ItemStack, E> {
                Ok(ItemStack::EMPTY)
            }
            fn visit_unit<E: Error>(self) -> Result<ItemStack, E> {
                Ok(ItemStack::EMPTY)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, a: A) -> Result<ItemStack, A::Error> {
                let (name, count, components) = <(String, u8, Option<Box<Compound>>)>::deserialize(serde::de::value::SeqAccessDeserializer::new(a))?;
                // (An item that is no more: nothing.)
                let Some(id) = crate::data::items::item_id(&name) else { return Ok(ItemStack::EMPTY) };
                Ok(ItemStack { components, ..ItemStack::new(id, count) })
            }
        }
        d.deserialize_any(V)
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
    use crate::game::enchant_fx::OwnBlast;

    const NAMES: [(Blast, &str); 4] = [(Blast::Normal, "normal"), (Blast::WindCharge, "wind_charge"), (Blast::BreezeWindCharge, "breeze"), (Blast::WindCharged, "wind_charged")];

    /// A data pack's blasts that came over a link, by how they are written: there are few, and each
    /// is kept once.
    static CAME: parking_lot::Mutex<std::collections::BTreeMap<Vec<u8>, &'static OwnBlast>> = parking_lot::Mutex::new(std::collections::BTreeMap::new());

    fn kept(b: OwnBlast) -> &'static OwnBlast {
        let mut w = crate::replay::pack::Writer::exact();
        let _ = w.put(&b);
        CAME.lock().entry(w.out).or_insert_with(|| Box::leak(Box::new(b)))
    }

    /// The whole of it: its name, the level, and what a data pack's own does.
    fn whole<S: Serializer>(b: &Blast, s: S) -> Result<S::Ok, S::Error> {
        match b {
            Blast::WindBurst(level) => ("wind_burst", *level, None::<&OwnBlast>),
            Blast::Own(own, level) => ("own", *level, Some(*own)),
            b => (NAMES.iter().find(|n| n.0 == *b).map_or("normal", |n| n.1), 0, None),
        }
        .serialize(s)
    }

    pub fn serialize<S: Serializer>(b: &Blast, s: S) -> Result<S::Ok, S::Error> {
        if crate::link::wire::linked() {
            return whole(b, s);
        }
        // (Wind Burst looks and sounds like a wind charge.)
        let b = if let Blast::WindBurst(_) = b { &Blast::WindCharge } else { b };
        s.serialize_str(NAMES.iter().find(|n| n.0 == *b).map_or("normal", |n| n.1))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Blast, D::Error> {
        if crate::link::wire::linked() {
            return Ok(match <(String, u8, Option<OwnBlast>)>::deserialize(d)? {
                (_, level, Some(own)) => Blast::Own(kept(own), level),
                (name, level, None) if name == "wind_burst" => Blast::WindBurst(level),
                (name, ..) => NAMES.iter().find(|n| n.1 == name).map_or(Blast::Normal, |n| n.0),
            });
        }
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
        if crate::link::wire::linked() {
            return e.serialize(s);
        }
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
        if crate::link::wire::linked() {
            return Arc::deserialize(d);
        }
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

/// A mob that a plugin made, by its id: both sides have the plugin.
pub mod own_mob {
    use super::*;
    use crate::game::mob::own::{OwnMob, find};

    pub fn serialize<S: Serializer>(m: &&'static OwnMob, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&m.id)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<&'static OwnMob, D::Error> {
        let id = String::deserialize(d)?;
        find(&id).ok_or_else(|| D::Error::custom(format!("no plugin has the mob {id}")))
    }
}

/// Game rules with their values.
pub fn rule_values<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(&'static str, String)>, D::Error> {
    Ok(Vec::<(String, String)>::deserialize(d)?.into_iter().map(|(n, v)| (super::pack::name(&n), v)).collect())
}

// What the plugin API's description makes has no derives of ours: its shapes once more.

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::ScreenCorner")]
enum Corner {
    TopLeft,
    Top,
    TopRight,
    Hearts,
    HungerBar,
    BesideHotbar,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::ScreenPicture")]
struct Picture {
    width: u8,
    height: u8,
    pixels: Vec<u32>,
    #[serde(with = "Corner")]
    corner: crate::plugin::ScreenCorner,
    x: i32,
    y: u8,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::FullPicture")]
struct Full {
    width: u16,
    height: u16,
    scale: u8,
    pixels: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::DrawnText")]
struct Drawn {
    width: u32,
    #[serde(with = "pieces")]
    pieces: Vec<crate::plugin::DrawnPiece>,
    #[serde(with = "pieces")]
    close: Vec<crate::plugin::DrawnPiece>,
    close_width: u32,
    #[serde(with = "over")]
    over: Option<crate::plugin::DrawnOver>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::DrawnPiece")]
struct Piece {
    text: String,
    font: Option<String>,
    color: Option<String>,
    button: Option<u32>,
    hint: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::DrawnOver")]
enum Over {
    Model(String),
    Items(#[serde(with = "Board")] crate::plugin::BoardItems),
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "crate::plugin::BoardItems")]
struct Board {
    board: String,
    items: Vec<String>,
}

/// `$name`: several (or perhaps one) of a shape from above.
macro_rules! several {
    ($name:ident, $shape:literal, $one:ty, $all:ty, $v:ident => $iter:expr, $i:ident => $back:expr) => {
        pub mod $name {
            use super::*;

            #[derive(Serialize)]
            struct Put<'a>(#[serde(with = $shape)] &'a $one);
            #[derive(Deserialize)]
            struct Got(#[serde(with = $shape)] $one);

            pub fn serialize<S: Serializer>($v: &$all, s: S) -> Result<S::Ok, S::Error> {
                s.collect_seq($iter.map(Put))
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<$all, D::Error> {
                let $i = Vec::<Got>::deserialize(d)?.into_iter().map(|g| g.0);
                Ok($back)
            }
        }
    };
}

several!(pieces, "Piece", crate::plugin::DrawnPiece, Vec<crate::plugin::DrawnPiece>, v => v.iter(), i => i.collect());
several!(pictures, "Picture", crate::plugin::ScreenPicture, Vec<crate::plugin::ScreenPicture>, v => v.iter(), i => i.collect());
several!(over, "Over", crate::plugin::DrawnOver, Option<crate::plugin::DrawnOver>, v => v.iter(), i => i.last());
several!(full_picture, "Full", crate::plugin::FullPicture, Option<Arc<crate::plugin::FullPicture>>, v => v.iter().map(|p| &**p), i => i.last().map(Arc::new));

pub mod drawn_text {
    use super::*;
    use crate::plugin::DrawnText;

    pub fn serialize<S: Serializer>(v: &DrawnText, s: S) -> Result<S::Ok, S::Error> {
        Drawn::serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<DrawnText, D::Error> {
        Drawn::deserialize(d)
    }
}
