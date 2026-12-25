//! What a player sees brought nearer by a plugin (`server.set-zoom`, `server.set-spyglass`), for Java.
//!
//! Java's game has no word for an angle of view, but it widens the view of whoever is faster than
//! usual: by `(speed / usual + 1) / 2`, where `speed` is the attribute and `usual` a number the server
//! sends with the abilities (`AbstractClientPlayer.getFieldOfViewModifier`). Nothing else in the client
//! uses that number, so with the right one, below 0 for more than twice as near, the view is as narrow
//! as wanted, and nobody walks any slower. The client glides there by itself, and stops at a tenth.
//!
//! Whoever looks through a spyglass always gets that tenth, whatever the server says
//! (`Player.isScoping`, which asks for the item). So for a player whose spyglass is to do less, it
//! is another item in their game (`disguised`) that looks, sounds and is held the same, with the
//! rim of a spyglass as its `camera_overlay` while they look through it. The server knows it for
//! what it is, and so does everybody else.
//!
//! Checked against the code of the 26.4.1 client.

use super::ItemStack;
use super::player::Player;
use crate::data::items;
use crate::nbt::{Compound, Tag};
use std::borrow::Cow;
use std::sync::LazyLock;

pub static SPYGLASS: LazyLock<u16> = LazyLock::new(|| items::item_id("spyglass").expect("there are spyglasses"));
/// What it is in the player's game: an item that does nothing.
static OTHER: LazyLock<u16> = LazyLock::new(|| items::item_id("recovery_compass").expect("there are recovery compasses"));
/// The mark on it, by which it is known when a player in creative mode hands it back.
const MARK: &str = "flint:spyglass";
/// What `disguised` adds, beside the mark.
const ADDED: [&str; 5] = ["item_model", "item_name", "max_stack_size", "consumable", "equippable"];

/// The look of one that is looked through, and its rim, in the server's pack.
pub const RAISED: &str = "flint:spyglass_raised";
pub const RIM: &str = "flint:misc/spyglass_rim";

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Zoom {
    /// How many times as near everything is.
    pub times: f32,
    /// How near a spyglass brings it, if not as the game's.
    pub spyglass: Option<f32>,
    /// There is something the player's game may have to be told.
    pub watched: bool,
    /// The number their game has, and what it knows of their spyglass.
    pub walk: Option<f32>,
    pub told: (bool, Option<u8>),
}

impl Default for Zoom {
    fn default() -> Zoom {
        Zoom { times: 1.0, spyglass: None, watched: false, walk: None, told: (false, None) }
    }
}

/// The usual speed by which a client that sees a player at `speed` narrows their view to 1/`times`.
fn walk_for(times: f32, speed: f32, flying: bool) -> f32 {
    let wide = 1.0 / times / if flying { 1.1 } else { 1.0 };
    let share = 2.0 * wide - 1.0;
    // (Half as wide is what somebody sees whose speed is nothing beside the usual one.)
    if share.abs() < 1e-3 { speed * 1e3 } else { speed / share }
}

impl Player {
    /// The slot of the spyglass they look through, if it does less than others.
    pub fn raised_spyglass(&self) -> Option<u8> {
        self.zoom.spyglass?;
        let u = self.using.as_ref().filter(|u| u.item == *SPYGLASS)?;
        Some(if u.hand == 0 { self.inv.selected } else { super::inventory::OFFHAND } as u8)
    }

    /// `Abilities.walkingSpeed` as their game is told it.
    pub fn walk_for_view(&self) -> f32 {
        let times = self.raised_spyglass().and(self.zoom.spyglass).unwrap_or(self.zoom.times);
        let usual = self.saved_speeds().1;
        if times <= 1.0 {
            return usual;
        }
        walk_for(times, self.attr(super::attribute::MOVEMENT_SPEED) as f32, self.is_flying())
    }
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

/// A spyglass as the game of a player sees it for whom it does less. `raised`: they look through it,
/// with the off hand or not; and whether they have the server's pack.
pub fn disguised(s: &ItemStack, raised: Option<bool>, pack: bool) -> ItemStack {
    let mut out = s.clone();
    out.id = *OTHER;
    let mut data = match out.component("custom_data") {
        Some(Tag::Compound(c)) => c.clone(),
        _ => Compound::new(),
    };
    data.insert(MARK, Tag::Byte(1));
    out.set_component("custom_data", Tag::Compound(data));
    let model = match raised {
        // (Without the pack its picture is not in the hotbar either meanwhile.)
        Some(_) => if pack { RAISED } else { "minecraft:air" },
        None => "minecraft:spyglass",
    };
    out.set_component("item_model", text(model));
    let mut name = Compound::new();
    name.insert("translate", text("item.minecraft.spyglass"));
    out.set_component("item_name", Tag::Compound(name));
    out.set_component("max_stack_size", Tag::Int(1));
    // It is "eaten", for an hour, the way one looks through a spyglass.
    let mut c = Compound::new();
    c.insert("consume_seconds", Tag::Float(3600.0));
    c.insert("animation", text("spyglass"));
    c.insert("sound", text("minecraft:intentionally_empty"));
    c.insert("has_consume_particles", Tag::Byte(0));
    out.set_component("consumable", Tag::Compound(c));
    if let Some(off_hand) = raised {
        let mut c = Compound::new();
        c.insert("slot", text(if off_hand { "offhand" } else { "mainhand" }));
        c.insert("camera_overlay", text(if pack { RIM } else { "minecraft:misc/spyglass_scope" }));
        for no in ["dispensable", "swappable", "damage_on_hurt"] {
            c.insert(no, Tag::Byte(0));
        }
        out.set_component("equippable", Tag::Compound(c));
    }
    out
}

/// What a player in creative mode has in hand, as it is.
pub fn undisguised(mut s: ItemStack) -> ItemStack {
    let marked = |s: &ItemStack| matches!(s.component("custom_data"), Some(Tag::Compound(c)) if c.get(MARK).is_some());
    if s.id != *OTHER || !marked(&s) {
        return s;
    }
    let Some(Tag::Compound(mut data)) = s.component("custom_data").cloned() else { return s };
    data.remove(MARK);
    s.id = *SPYGLASS;
    ADDED.iter().for_each(|c| s.remove_component(c));
    if data.0.is_empty() {
        s.remove_component("custom_data");
    } else {
        s.set_component("custom_data", Tag::Compound(data));
    }
    s
}

/// A stack in slot `slot` as a client is shown it that was told this (`Event::Spyglass`).
pub fn shown(s: &ItemStack, slot: Option<usize>, (other, raised): (bool, Option<u8>), pack: bool) -> Cow<'_, ItemStack> {
    if !other || s.id != *SPYGLASS || s.is_empty() {
        return Cow::Borrowed(s);
    }
    let raised = raised.filter(|r| slot == Some(*r as usize)).map(|r| r as usize == super::inventory::OFFHAND);
    Cow::Owned(disguised(s, raised, pack))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `getFieldOfViewModifier`, and what the camera makes of it.
    fn seen(speed: f32, walk: f32, flying: bool) -> f32 {
        ((speed / walk + 1.0) / 2.0 * if flying { 1.1 } else { 1.0 }).clamp(0.1, 1.5)
    }

    #[test]
    fn the_view_is_as_narrow_as_wanted() {
        for speed in [0.1, 0.13, 0.02, 0.7] {
            for times in [1.2, 1.5, 2.0, 3.0, 4.0, 7.0, 10.0] {
                for flying in [false, true] {
                    let got = seen(speed, walk_for(times, speed, flying), flying);
                    assert!((got * times - 1.0).abs() < 0.01, "{times} at {speed}: {got}");
                }
            }
        }
    }

    #[test]
    fn a_spyglass_comes_back_as_it_was() {
        let plain = ItemStack::new(*SPYGLASS, 1);
        let mut named = plain.clone();
        named.set_component("custom_name", text("Eye"));
        let mut data = Compound::new();
        data.insert("mine", Tag::Int(3));
        named.set_component("custom_data", Tag::Compound(data));
        for s in [&plain, &named] {
            for raised in [None, Some(false), Some(true)] {
                for pack in [false, true] {
                    let d = disguised(s, raised, pack);
                    assert_ne!(d.id, *SPYGLASS);
                    // All of it can be said to a client, and it says it back.
                    let mut b = Vec::new();
                    d.write_java_untrusted(&mut b);
                    let back = ItemStack::read_java_untrusted(&mut crate::net::buf::Reader::new(&b)).unwrap();
                    assert_eq!(back.component("equippable").is_some(), raised.is_some());
                    assert_eq!(undisguised(back), *s);
                }
            }
        }
        let compass = ItemStack::new(*OTHER, 2);
        assert_eq!(undisguised(compass.clone()), compass);
    }

    #[test]
    fn only_the_one_in_use_is_raised() {
        let s = ItemStack::new(*SPYGLASS, 1);
        assert!(matches!(shown(&s, Some(2), (false, None), true), Cow::Borrowed(_)));
        let model = |slot| shown(&s, slot, (true, Some(2)), true).component("item_model").and_then(Tag::as_str).unwrap().to_string();
        assert_eq!([model(Some(2)), model(Some(3)), model(None)], [RAISED, "minecraft:spyglass", "minecraft:spyglass"]);
        let stone = ItemStack::new(1, 1);
        assert_eq!(*shown(&stone, Some(2), (true, Some(2)), true), stone);
    }
}
