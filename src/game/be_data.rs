//! What a block entity keeps of data somebody typed (`/setblock`, `/data`): each type's
//! `loadAdditional` and `saveAdditional` in vanilla, as a list of fields. What cannot be read of
//! a field counts as missing, and what vanilla always writes is always there afterwards.

use super::codec::{self, C, D, F, Read};
use super::component_format::{BEES, TEXT, UUID};
use crate::nbt::{Compound, Tag};
use F::{Always, Lenient, May, Must, Or};

enum Field {
    /// `getIntOr` and its like: numbers of any kind, written always.
    Int(i32),
    Long(i64),
    Float(f32),
    Bool(bool),
    Str(&'static str),
    /// Written only if it was there.
    MayInt,
    MayLong,
    /// Written only if it is on.
    On,
    /// Read by a codec; what is written if it cannot be.
    As(&'static C, Option<D>),
}
use Field::*;

const POS: C = C::Own(|t| codec::ints(t, 3));
const VEC3: C = C::Own(|t| codec::doubles(t, 3).map(|v| Tag::List(6, v.into_iter().map(Tag::Double).collect())));
/// `VibrationInfo.CODEC`.
const VIBRATION: C = C::Rec(&[
    Must("game_event", C::Reg("game_event")),
    Must("distance", C::FloatOf(0.0, f32::MAX)),
    Must("pos", VEC3),
    Lenient("source", UUID),
    Lenient("projectile_owner", UUID),
]);
/// `VibrationSystem.Data.CODEC`.
pub(super) const LISTENER: C = C::Rec(&[
    Lenient("event", VIBRATION),
    Must("selector", C::Then(&C::Rec(&[Lenient("event", VIBRATION), Must("tick", C::Long)]), |t| {
        // (Nothing was heard, so no tick is kept.)
        let mut t = t;
        if let Tag::Compound(c) = &mut t
            && c.get("event").is_none()
        {
            c.insert("tick", Tag::Long(-1));
        }
        Read::ok(t)
    })),
    Always("event_delay", C::NotNegative, D::Int(0)),
]);
fn quiet() -> Tag {
    let (mut listener, mut selector) = (Compound::new(), Compound::new());
    selector.insert("tick", Tag::Long(-1));
    listener.insert("event_delay", Tag::Int(0));
    listener.insert("selector", Tag::Compound(selector));
    Tag::Compound(listener)
}
const DIRECTIONS: C = C::Enum(&["down", "up", "north", "south", "west", "east"]);
/// `SculkSpreader.ChargeCursor.CODEC`.
const CURSOR: C = C::Rec(&[
    Must("pos", POS),
    Or("charge", C::IntOf(0, 1000), D::Int(0)),
    Or("decay_delay", C::IntOf(0, 1), D::Int(1)),
    Or("update_delay", C::IntOf(0, i32::MAX), D::Int(0)),
    Lenient("facings", C::List(&DIRECTIONS)),
]);
/// `TestInstanceBlockEntity.Data.CODEC`.
const TEST: C = C::Rec(&[
    May("test", C::Id),
    Must("size", POS),
    Must("rotation", C::Enum(&["none", "clockwise_90", "180", "counterclockwise_90"])),
    Must("ignore_entities", C::Bool),
    Must("status", C::Enum(&["cleared", "running", "finished"])),
    May("error_message", TEXT),
]);
/// The slots of a crafter that are shut (`getIntArray`: a list does not count).
const SLOTS: C = C::Own(|t| match t {
    Tag::IntArray(v) => {
        let mut v: Vec<i32> = v.iter().copied().filter(|i| (0..9).contains(i)).collect();
        v.sort_unstable();
        v.dedup();
        Read::ok(Tag::IntArray(v))
    }
    _ => Read::fail("Not an int array"),
});
const RECIPES: C = C::Map(&C::Id, &C::Int);

/// The fields of a type, but for its items, names and loot, and what has a file of its own
/// (spawners, vaults, signs, structure blocks); none if it is not known here.
fn fields(ty: &str) -> Option<&'static [(&'static str, Field)]> {
    Some(match ty {
        "beehive" => &[("bees", As(&BEES, Some(D::Nothing))), ("flower_pos", As(&POS, None))],
        "command_block" => &[
            ("Command", Str("")),
            ("SuccessCount", Int(0)),
            ("TrackOutput", Bool(true)),
            ("LastOutput", As(&TEXT, None)),
            ("UpdateLastExecution", Bool(true)),
            ("LastExecution", MayLong),
            ("powered", Bool(false)),
            ("conditionMet", Bool(false)),
            ("auto", Bool(false)),
        ],
        "chiseled_bookshelf" => &[("last_interacted_slot", Int(-1))],
        "comparator" => &[("OutputSignal", Int(0))],
        "conduit" => &[("Target", As(&UUID, None))],
        "crafter" => &[("triggered", Int(0)), ("crafting_ticks_remaining", Int(0)), ("disabled_slots", As(&SLOTS, Some(D::Tag(|| Tag::IntArray(Vec::new())))))],
        "creaking_heart" => &[("creaking", As(&UUID, None))],
        "end_gateway" => &[("Age", Long(0)), ("exit_portal", As(&POS, None)), ("ExactTeleport", On)],
        "furnace" | "blast_furnace" | "smoker" => &[
            ("cooking_time_spent", Int(0)),
            ("cooking_total_time", Int(0)),
            ("lit_time_remaining", Int(0)),
            ("lit_total_time", Int(0)),
            ("speed_multiplier", Float(1.0)),
            ("RecipesUsed", As(&RECIPES, Some(D::Empty))),
        ],
        "hopper" => &[("TransferCooldown", Int(-1))],
        "jukebox" => &[("ticks_since_song_started", MayLong), ("playlist_position", MayInt)],
        "potent_sulfur" => &[("countdown", Int(-1))],
        "sculk_catalyst" => &[("cursors", As(&C::Own(cursors), Some(D::Nothing)))],
        "sculk_sensor" | "calibrated_sculk_sensor" => &[("last_vibration_frequency", Int(0)), ("listener", As(&LISTENER, Some(D::Tag(quiet))))],
        "sculk_shrieker" => &[("warning_level", Int(0)), ("listener", As(&LISTENER, Some(D::Tag(quiet))))],
        "shelf" => &[("align_items_to_bottom", Bool(false))],
        "test_block" => &[("mode", As(&C::Enum(&["start", "log", "fail", "accept"]), Some(D::Str("fail")))), ("message", Str("")), ("powered", Bool(false))],
        "test_instance_block" => &[("data", As(&TEST, None)), ("errors", As(&C::List(&C::Rec(&[Must("pos", POS), Must("text", TEXT)])), None))],
        _ => return None,
    })
}

/// `sizeLimitedListOf(32)`: a list that is too long is none at all.
fn cursors(t: &Tag) -> Read {
    let n = codec::elements(t).map_or(0, |l| l.len());
    if n > 32 {
        return Read::fail(format!("List is too long: {n}, expected range [0-32]"));
    }
    codec::read(&C::List(&CURSOR), t)
}

/// What a block entity that is there keeps where data says nothing it can read of it
/// (`ifPresent`).
pub fn keep_unread(ty: &str, had: impl FnOnce() -> Option<Compound>, c: &mut Compound) {
    let unread: &[&str] = match ty {
        "potent_sulfur" if c.int("countdown").is_none() => &["countdown"],
        "test_instance_block" if c.get("data").is_none_or(|t| codec::read(&TEST, t).val.is_none()) => &["data"],
        "mob_spawner" if c.compound("SpawnData").and_then(super::spawner::SpawnData::read).is_none() => &["SpawnData"],
        "vault" => match (c.compound("server_data"), c.compound("shared_data")) {
            (None, None) => &["server_data", "shared_data"],
            (None, _) => &["server_data"],
            (_, None) => &["shared_data"],
            _ => return,
        },
        _ => return,
    };
    let Some(had) = had() else { return };
    for &key in unread {
        if let Some(t) = had.get(key) {
            c.insert(key, t.clone());
        }
    }
}

/// Whether `keep_unread` may look at what a block entity had, so that one at work must be stored first.
pub fn keeps_unread(ty: &str) -> bool {
    matches!(ty, "mob_spawner" | "vault")
}

/// Makes of a block entity's fields what vanilla has of them after reading.
pub fn settle(ty: &str, c: &mut Compound) {
    for (key, field) in fields(ty).unwrap_or(&[]) {
        let read = match field {
            Int(d) => Some(Tag::Int(c.int(key).map_or(*d, |v| v as i32))),
            MayInt => c.int(key).map(|v| Tag::Int(v as i32)),
            Long(d) => Some(Tag::Long(c.long(key).unwrap_or(*d))),
            MayLong => c.long(key).map(Tag::Long),
            Float(d) => Some(Tag::Float(c.float(key).map_or(*d, |v| v as f32))),
            Bool(d) => Some(Tag::Byte(c.bool(key).unwrap_or(*d) as i8)),
            On => c.flag(key).then_some(Tag::Byte(1)),
            Str(d) => Some(Tag::String(c.str(key).unwrap_or(d).into())),
            As(of, d) => c.get(key).and_then(|t| codec::read(of, t).val).or_else(|| d.as_ref().map(D::tag)),
        };
        match read {
            Some(t) => c.insert(*key, t),
            None => _ = c.remove(key),
        }
    }
    match ty {
        "command_block" => {
            if !c.flag("TrackOutput") {
                c.remove("LastOutput");
            }
            if !c.flag("UpdateLastExecution") || c.long("LastExecution") == Some(-1) {
                c.remove("LastExecution");
            }
        }
        "end_gateway" => {
            // `Level.isInSpawnableBounds`.
            if c.ints("exit_portal").is_some_and(|p| !super::sim::gateway::spawnable(p)) {
                c.remove("exit_portal");
            }
        }
        "test_instance_block" => {
            if codec::elements(c.get("errors").unwrap_or(&Tag::Byte(0))).is_none_or(|l| l.is_empty()) {
                c.remove("errors");
            }
        }
        _ => {}
    }
    // `DataComponentMap.CODEC`.
    if let Some(given) = c.get("components") {
        match super::component_format::exact(given).val {
            Some(Tag::Compound(m)) if !m.0.is_empty() => c.insert("components", Tag::Compound(m)),
            _ => _ = c.remove("components"),
        }
    }
}
