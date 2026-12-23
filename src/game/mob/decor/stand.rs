//! Armor stands (vanilla `ArmorStand`): a living entity that never thinks. It falls,
//! floats and burns like any other, wears what players hang on it, and breaks by rules of
//! its own (two quick hits from a player, one arrow, any blast).

use super::super::kinds::{Behavior, Interact, Kind};
use super::super::scene::Ent;
use super::super::types_gen::{id, meta};
use super::super::{Action, Cx, Damage, Mob, MobType, combat, data::Value, motion, slot};
use super::Note;
use crate::game::gameevent::GameEvent;
use crate::game::{DamageKind, ItemStack};
use crate::nbt::{Compound, Tag};

/// Bits of the client flags byte (`DATA_CLIENT_FLAGS`).
pub mod flag {
    pub const SMALL: u8 = 1;
    pub const ARMS: u8 = 4;
    pub const NO_BASE_PLATE: u8 = 8;
    pub const MARKER: u8 = 16;
}

/// What an armor stand keeps beyond its synced data (poses and flags live there).
#[derive(Clone, Debug, Default)]
pub struct Stand {
    /// The ticks a hit one still wobbles, and the side it leans to first (`-1` after the
    /// first hit, 0 before it). Java clients count themselves; Bedrock is told every tick.
    pub wobble: (u8, i8),
    /// `disabledSlots`: bit `filter` of a slot stops everything, `filter + 8` taking,
    /// `filter + 16` putting.
    pub disabled: i32,
    /// `lastHit`: the game time of the last hit that only made it wobble.
    pub last_hit: i64,
    /// `invisible`: the armor stand's own switch (effects do not hide it).
    pub invisible: bool,
}

/// The level events Bedrock hears a stand by (BDS 1.26.71), all at its feet; the last lets
/// splinters fly.
const BEDROCK_BREAK: i32 = 1060;
const BEDROCK_HIT: i32 = 1061;
const BEDROCK_LAND: i32 = 1062;
pub const BEDROCK_PLACE: i32 = 1063;
const BEDROCK_SPLINTERS: i32 = 2017;

/// The six poses in saving order: (save key, synced data id, default angles).
const POSES: [(&str, u8, [f32; 3]); 6] = [
    ("Head", meta::ARMOR_STAND_HEAD_POSE, [0.0, 0.0, 0.0]),
    ("Body", meta::ARMOR_STAND_BODY_POSE, [0.0, 0.0, 0.0]),
    ("LeftArm", meta::ARMOR_STAND_LEFT_ARM_POSE, [-10.0, 0.0, -10.0]),
    ("RightArm", meta::ARMOR_STAND_RIGHT_ARM_POSE, [-15.0, 0.0, 10.0]),
    ("LeftLeg", meta::ARMOR_STAND_LEFT_LEG_POSE, [-1.0, 0.0, -1.0]),
    ("RightLeg", meta::ARMOR_STAND_RIGHT_LEG_POSE, [1.0, 0.0, 1.0]),
];

/// `EquipmentSlot.filterFlag` by `mob::slot` index.
const FILTER: [i32; slot::COUNT] = [0, 5, 1, 2, 3, 4, 6, 7];

pub fn stand(m: &Mob) -> Option<&Stand> {
    match &m.kind {
        Kind::ArmorStand(s) => Some(s),
        _ => None,
    }
}

fn stand_mut(m: &mut Mob) -> Option<&mut Stand> {
    match &mut m.kind {
        Kind::ArmorStand(s) => Some(s),
        _ => None,
    }
}

fn flags(m: &Mob) -> u8 {
    m.data.byte(meta::ARMOR_STAND_CLIENT_FLAGS)
}

fn set_flag(m: &mut Mob, bit: u8, on: bool) {
    let f = flags(m);
    m.data.set_byte(meta::ARMOR_STAND_CLIENT_FLAGS, if on { f | bit } else { f & !bit });
}

pub fn is_small(m: &Mob) -> bool {
    flags(m) & flag::SMALL != 0
}

pub fn shows_arms(m: &Mob) -> bool {
    flags(m) & flag::ARMS != 0
}

pub fn is_marker(m: &Mob) -> bool {
    m.ty == id::ARMOR_STAND && flags(m) & flag::MARKER != 0
}

pub fn is_invisible(m: &Mob) -> bool {
    stand(m).is_some_and(|s| s.invisible)
}

/// `hasPhysics`: a marker or a stand without gravity stays where it is put.
fn has_physics(m: &Mob) -> bool {
    !is_marker(m) && !m.no_gravity
}

fn set_invisible(m: &mut Mob, on: bool) {
    if let Some(s) = stand_mut(m) {
        s.invisible = on;
    }
    m.set_shared_flag(super::super::data::flag::INVISIBLE, on);
}

fn pose(m: &Mob, id: u8) -> [f32; 3] {
    match m.data.get(id) {
        Value::Rotations(r) => *r,
        _ => [0.0; 3],
    }
}

/// The slot an item goes to on a stand (`getEquipmentSlotForItem` with the stand's
/// `canUseSlot`: no body or saddle slot, and a switched-off slot sends it to the hand).
fn slot_for(m: &Mob, stack: &ItemStack) -> usize {
    match made_for(stack) {
        Some(s) if s != slot::BODY && s != slot::SADDLE && !disabled(m, s) => s,
        _ => slot::MAINHAND,
    }
}

/// `isDisabled`: switched off by `DisabledSlots`, or a hand of a stand without arms.
fn disabled(m: &Mob, s: usize) -> bool {
    let bits = stand(m).map_or(0, |st| st.disabled);
    bits & 1 << FILTER[s] != 0 || s <= slot::OFFHAND && !shows_arms(m)
}

/// `getClickedSlot`: what part of the stand the click's height points at, among the parts
/// that wear something.
fn clicked_slot(m: &Mob, at: [f32; 3]) -> usize {
    let small = is_small(m);
    let y = at[1] as f64 / m.scale();
    let has = |s: usize| !m.equipment[s].is_empty();
    if y >= 0.1 && y < 0.1 + if small { 0.8 } else { 0.45 } && has(slot::FEET) {
        slot::FEET
    } else if y >= 0.9 + if small { 0.3 } else { 0.0 } && y < 0.9 + if small { 1.0 } else { 0.7 } && has(slot::CHEST) {
        slot::CHEST
    } else if y >= 0.4 && y < 0.4 + if small { 1.0 } else { 0.8 } && has(slot::LEGS) {
        slot::LEGS
    } else if y >= 1.6 && has(slot::HEAD) {
        slot::HEAD
    } else if !has(slot::MAINHAND) && has(slot::OFFHAND) {
        slot::OFFHAND
    } else {
        slot::MAINHAND
    }
}

/// `swapItem`, heard on Bedrock whichever way the item went.
fn swap(m: &mut Mob, cx: &mut Cx, player: &Ent, s: usize, held: &ItemStack) -> Option<Interact> {
    let done = swap_item(m, cx, player, s, held)?;
    if !m.silent {
        cx.push(Action::Decor(Note::BedrockSound { pos: m.pos.map(|v| v + 0.5), name: "mob.armor_stand.place", extra: -1 }));
    }
    Some(done)
}

/// `swapItem`: the stand and the player trade what the slot and the hand hold.
fn swap_item(m: &mut Mob, cx: &mut Cx, player: &Ent, s: usize, held: &ItemStack) -> Option<Interact> {
    let bits = stand(m).map_or(0, |st| st.disabled);
    let worn = m.equipment[s].clone();
    if !worn.is_empty() && bits & 1 << (FILTER[s] + 8) != 0 {
        return None;
    }
    if worn.is_empty() && bits & 1 << (FILTER[s] + 16) != 0 {
        return None;
    }
    if player.has(Ent::CREATIVE) && worn.is_empty() && !held.is_empty() {
        let mut one = held.clone();
        one.count = 1;
        set_slot(m, cx, s, one);
        return Some(Interact::Success);
    }
    if held.is_empty() || held.count <= 1 {
        set_slot(m, cx, s, held.clone());
        return Some(Interact::Swap(worn));
    }
    if !worn.is_empty() {
        return None;
    }
    let mut one = held.clone();
    one.count = 1;
    set_slot(m, cx, s, one);
    let mut left = held.clone();
    left.shrink(1);
    Some(Interact::Consume(left))
}

/// The slot an item is made for (its `equippable` component, or the item's own).
pub(in crate::game) fn made_for(stack: &ItemStack) -> Option<usize> {
    match stack.own_equippable() {
        Ok(c) => c.str("slot").and_then(|s| slot::NAMES.iter().position(|n| *n == s.strip_prefix("minecraft:").unwrap_or(s))),
        Err(false) => None,
        Err(true) => match stack.info().equip_slot {
            crate::data::items::slot::NONE => None,
            e => Some(e as usize - 1),
        },
    }
}

/// The sound of putting an item on (`Equippable.equipSound`): (Java sound, Bedrock sound).
/// None when it makes none.
pub(in crate::game) fn equip_sound(stack: &ItemStack) -> Option<(&'static str, &'static str)> {
    use crate::game::item_ways::{kept_sound, sound_name};
    let java = match stack.own_equippable() {
        Ok(c) => kept_sound(sound_name(c.get("equip_sound")?)?)?,
        Err(false) => return None,
        Err(true) => usual_equip_sound(crate::data::items::item(stack.acts_as()).name),
    };
    Some((java, bedrock_equip_sound(java)))
}

/// What the items of the game sound like, by their material.
pub(in crate::game) fn usual_equip_sound(name: &str) -> &'static str {
    const BY_START: [(&str, &str); 8] = [
        ("leather_", "item.armor.equip_leather"),
        ("chainmail_", "item.armor.equip_chain"),
        ("iron_", "item.armor.equip_iron"),
        ("golden_", "item.armor.equip_gold"),
        ("diamond_", "item.armor.equip_diamond"),
        ("netherite_", "item.armor.equip_netherite"),
        ("copper_", "item.armor.equip_copper"),
        ("turtle_", "item.armor.equip_turtle"),
    ];
    match name {
        "elytra" => "item.armor.equip_elytra",
        "wolf_armor" => "item.armor.equip_wolf",
        "saddle" => "entity.horse.saddle",
        _ if name.ends_with("_horse_armor") => "entity.horse.armor",
        _ if name.ends_with("_nautilus_armor") => "item.armor.equip_nautilus",
        _ if name.ends_with("_carpet") => "entity.llama.swag",
        _ if name.ends_with("_harness") => "entity.happy_ghast.equip",
        _ => BY_START.iter().find(|(s, _)| name.starts_with(s)).map_or("item.armor.equip_generic", |(_, sound)| sound),
    }
}

/// The Bedrock level sound for a Java equip sound.
fn bedrock_equip_sound(java: &str) -> &'static str {
    match java {
        "entity.horse.armor" | "entity.llama.swag" => "armor",
        "entity.horse.saddle" => "saddle",
        "item.armor.equip_leather" | "item.armor.equip_turtle" => "armor.equip_leather",
        "item.armor.equip_chain" => "armor.equip_chain",
        "item.armor.equip_iron" => "armor.equip_iron",
        "item.armor.equip_gold" => "armor.equip_gold",
        "item.armor.equip_diamond" => "armor.equip_diamond",
        "item.armor.equip_netherite" => "armor.equip_netherite",
        "item.armor.equip_copper" => "armor.equip_copper",
        "item.armor.equip_elytra" => "armor.equip_elytra",
        "item.armor.equip_wolf" => "armor.equip_wolf",
        _ => "armor.equip_generic",
    }
}

/// `setItemSlot` with `onEquipItem`: an item put where it is made for is heard, and sculk
/// hears every change.
pub fn set_slot(m: &mut Mob, cx: &mut Cx, s: usize, stack: ItemStack) {
    let old = std::mem::replace(&mut m.equipment[s], stack);
    m.equipment_dirty = true;
    let new = &m.equipment[s];
    if old.id == new.id && old.components == new.components {
        return;
    }
    let wearable = made_for(new);
    if let Some((java, bedrock)) = equip_sound(new).filter(|_| !m.silent && wearable == Some(s)) {
        cx.push(Action::Sound { java, bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 6, mob: Some((m.ty, false)), block: 0 });
        // Bedrock hears it from where the item is worn.
        let up = match s {
            slot::HEAD => m.height() * 0.85,
            slot::FEET => 0.0,
            _ => m.height() / 2.0,
        };
        cx.push(Action::Decor(Note::BedrockActorSound { id: m.id, pos: [m.pos[0], m.pos[1] + up, m.pos[2]], name: bedrock }));
    }
    let event = if wearable.is_some() { GameEvent::Equip } else { GameEvent::Unequip };
    cx.push(Action::GameEvent { event, pos: m.pos, by: None, state: None });
}

/// `canEquipWithDispenser`: the slot a dispenser may put this item in, when it is free.
pub fn dispenser_slot(m: &Mob, stack: &ItemStack) -> Option<usize> {
    if m.removed || !is_stand(m) {
        return None;
    }
    let s = made_for(stack)?;
    (s != slot::BODY && s != slot::SADDLE && !disabled(m, s) && m.equipment[s].is_empty()).then_some(s)
}

/// (`Level.playSound`: a silent one is heard to fall apart, too.)
fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock_event: i32) {
    cx.push(Action::Sound { java, bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: 6, mob: Some((m.ty, false)), block: 0 });
    bedrock_event_at(m, cx, bedrock_event, 0);
}

fn bedrock_event_at(m: &Mob, cx: &mut Cx, id: i32, data: i32) {
    cx.push(Action::Decor(Note::BedrockEvent { pos: m.pos, id, data }));
}

/// The wobble Bedrock shows, once a tick (`Synced.wobble`).
pub fn bedrock_extras(m: &mut Mob) {
    if let Some(s) = stand_mut(m).filter(|s| s.wobble.0 > 0) {
        s.wobble.0 -= 1;
        let w = s.wobble;
        m.data.set_wobble(w);
    }
}

/// `kill`: gone at once (no dying, no loot), heard by sculk.
fn kill(m: &mut Mob, cx: &mut Cx) {
    combat::effects_end(m, cx);
    m.removed = true;
    cx.push(Action::GameEvent { event: GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
}

/// `brokenByAnything`: the breaking sound, and everything it wore lands one block up.
fn broken(m: &mut Mob, cx: &mut Cx) {
    sound(m, cx, "entity.armor_stand.break", BEDROCK_BREAK);
    let p = m.block_pos();
    for s in 0..slot::COUNT {
        let stack = std::mem::replace(&mut m.equipment[s], ItemStack::EMPTY);
        if !stack.is_empty() && !crate::game::enchant_fx::prevents_drop(&stack) {
            cx.push(Action::Decor(Note::Pop { pos: [p[0], p[1] + 1, p[2]], stack }));
        }
    }
}

/// `brokenByPlayer`: the stand's own item first, keeping its name.
fn broken_by_player(m: &mut Mob, cx: &mut Cx) {
    let mut item = ItemStack::new(crate::data::items::item_id("armor_stand").unwrap_or(0), 1);
    if let Some(name) = &m.custom_name {
        item.set_component("custom_name", (**name).clone());
    }
    cx.push(Action::Decor(Note::Pop { pos: m.block_pos(), stack: item }));
    broken(m, cx);
}

/// `showBreakingParticles`: ten splinters of oak planks around the upper body.
fn splinters(m: &Mob, cx: &mut Cx) {
    bedrock_event_at(m, cx, BEDROCK_SPLINTERS, 1);
    let (w, h) = (m.width() as f32, m.height() as f32);
    cx.push(Action::Decor(Note::Splinters { pos: [m.pos[0], m.pos[1] + m.height() * 0.6666666666666666, m.pos[2]], spread: [w / 4.0, h / 4.0, w / 4.0], block: "minecraft:oak_planks", bedrock: None }));
}

/// `causeDamage`: fire eats at it until it falls apart.
fn cause_damage(m: &mut Mob, cx: &mut Cx, d: &Damage, amount: f32) {
    let health = m.health - amount;
    if health <= 0.5 {
        broken(m, cx);
        kill(m, cx);
    } else {
        m.set_health(health);
        cx.push(Action::GameEvent { event: GameEvent::EntityDamage, pos: m.pos, by: d.attacker, state: None });
    }
}

/// `ArmorStand.hurtServer`.
fn hurt(m: &mut Mob, cx: &mut Cx, d: Damage) -> bool {
    if m.removed {
        return false;
    }
    let attacker = d.attacker.and_then(|a| cx.scene.get(a));
    if !cx.mob_griefing && attacker.is_some_and(|e| !e.player && e.living() && e.ty != id::ARMOR_STAND) {
        return false;
    }
    if d.kind.bypasses_invulnerability() {
        kill(m, cx);
        return false;
    }
    if combat::invulnerable_to(m, cx, d.kind) || is_invisible(m) || is_marker(m) {
        return false;
    }
    if d.kind.is_explosion() {
        broken(m, cx);
        kill(m, cx);
        return false;
    }
    if d.kind.ignites_armor_stands() {
        if m.on_fire() {
            cause_damage(m, cx, &d, 0.15);
        } else {
            motion::ignite_for_ticks(m, 100);
        }
        return false;
    }
    if d.kind.burns_armor_stands() && m.health > 0.5 {
        cause_damage(m, cx, &d, 4.0);
        return false;
    }
    let breaks = d.kind.can_break_armor_stand();
    let kills = d.kind.always_kills_armor_stands();
    if !breaks && !kills {
        return false;
    }
    if attacker.is_some_and(|e| e.player && e.has(Ent::NO_BUILD)) {
        return false;
    }
    if attacker.is_some_and(|e| e.player && e.has(Ent::CREATIVE)) {
        bedrock_event_at(m, cx, BEDROCK_HIT, 0);
        sound(m, cx, "entity.armor_stand.break", BEDROCK_BREAK);
        splinters(m, cx);
        kill(m, cx);
        return true;
    }
    if !m.silent {
        bedrock_event_at(m, cx, BEDROCK_HIT, 0);
    }
    let now = cx.tick as i64;
    let last = stand(m).map_or(0, |s| s.last_hit);
    if now - last > 5 && !kills {
        cx.push(Action::EntityEvent { id: m.id, event: 32 });
        cx.push(Action::GameEvent { event: GameEvent::EntityDamage, pos: m.pos, by: d.attacker, state: None });
        if let Some(s) = stand_mut(m) {
            s.last_hit = now;
            s.wobble = (10, if s.wobble.1 < 0 { 1 } else { -1 });
        }
    } else {
        broken_by_player(m, cx);
        splinters(m, cx);
        kill(m, cx);
    }
    true
}

pub struct ArmorStand;
pub static ARMOR_STAND: ArmorStand = ArmorStand;

impl Behavior for ArmorStand {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::ArmorStand(Box::default());
        for (_, id, default) in POSES {
            m.data.set(id, Value::Rotations(default));
        }
    }

    fn age_scale(&self, m: &Mob) -> f64 {
        if is_small(m) { 0.5 } else { 1.0 }
    }

    /// A marker has no box at all; a small stand's eyes are at its top.
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        if is_marker(m) {
            (0.0, 0.0, 0.0)
        } else if is_small(m) {
            (m.t.width, m.t.height, m.t.height)
        } else {
            (m.t.width, m.t.height, m.t.eye)
        }
    }

    fn pushable(&self, _m: &Mob) -> bool {
        false
    }

    /// Bedrock draws a hidden, named stand by whether it wears anything (`Synced.dressed`).
    fn equipment_changed(&self, m: &mut Mob, _cx: &mut Cx) {
        let dressed = m.equipment.iter().any(|i| !i.is_empty());
        m.data.set_dressed(dressed);
    }

    /// `travel` only with physics: a marker or a weightless stand keeps its place.
    fn travel(&self, m: &mut Mob, _cx: &mut Cx, _input: [f64; 3]) -> bool {
        !has_physics(m)
    }

    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        Some(hurt(m, cx, d))
    }

    fn kill(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        kill(m, cx);
        true
    }

    /// Lightning passes through it.
    fn thunder_hit(&self, _m: &mut Mob, _cx: &mut Cx, _bolt: i32) -> bool {
        true
    }

    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.armor_stand.hit", "")
    }

    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.armor_stand.break", "")
    }

    fn fall_sound_small(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.armor_stand.fall", "fall.small")
    }

    fn fall_sound_big(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.armor_stand.fall", "fall.big")
    }

    /// A fall that would hurt others is heard as the stand's own landing on Bedrock.
    fn cause_fall_damage(&self, m: &mut Mob, cx: &mut Cx, fd: f64, modifier: f32, _kind: DamageKind) -> bool {
        if !m.silent && motion::fall_damage(m, fd, modifier) > 0 {
            bedrock_event_at(m, cx, BEDROCK_LAND, 0);
        }
        false
    }

    /// `pushEntities`: nothing shoves a stand and it shoves nothing, but a minecart to
    /// ride within about half a block of it is pushed away.
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if m.no_physics {
            return;
        }
        let bb = m.bb();
        let carts: Vec<i32> =
            cx.scene.near(&bb).filter(|e| e.ty == id::MINECART && e.alive() && e.bb.intersects(&bb) && e.dist_sqr(m.pos) <= 0.2).map(|e| e.id).collect();
        for cart in carts {
            cx.push(Action::Decor(Note::CartShove { cart, stand: m.id }));
        }
    }

    /// `ArmorStand.interact`: an empty hand takes what the clicked part wears, a full one
    /// puts its item where it belongs.
    fn interact_at(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, held: &ItemStack, at: [f32; 3]) -> Interact {
        if is_marker(m) {
            return Interact::Pass;
        }
        let wanted = slot_for(m, held);
        if held.is_empty() {
            let clicked = clicked_slot(m, at);
            let target = if disabled(m, clicked) { wanted } else { clicked };
            if !m.equipment[target].is_empty() {
                if let Some(r) = swap(m, cx, player, target, held) {
                    return r;
                }
            }
        } else {
            if disabled(m, wanted) {
                return Interact::Pass;
            }
            if let Some(r) = swap(m, cx, player, wanted, held) {
                return r;
            }
        }
        Interact::Pass
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(s) = stand(m) else { return };
        let f = flags(m);
        let byte = |on: bool| Tag::Byte(on as i8);
        c.insert("Invisible", byte(s.invisible));
        c.insert("Small", byte(f & flag::SMALL != 0));
        c.insert("ShowArms", byte(f & flag::ARMS != 0));
        c.insert("DisabledSlots", Tag::Int(s.disabled));
        c.insert("NoBasePlate", byte(f & flag::NO_BASE_PLATE != 0));
        if f & flag::MARKER != 0 {
            c.insert("Marker", byte(true));
        }
        let mut poses = Compound::new();
        for (key, id, default) in POSES {
            let r = pose(m, id);
            if r != default {
                poses.insert(key, Tag::List(5, r.iter().map(|v| Tag::Float(*v)).collect()));
            }
        }
        c.insert("Pose", Tag::Compound(poses));
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        let on = |k: &str| c.get(k).and_then(|t| t.as_i64()).is_some_and(|v| v != 0);
        set_invisible(m, on("Invisible"));
        set_flag(m, flag::SMALL, on("Small"));
        set_flag(m, flag::ARMS, on("ShowArms"));
        set_flag(m, flag::NO_BASE_PLATE, on("NoBasePlate"));
        set_flag(m, flag::MARKER, on("Marker"));
        if let Some(s) = stand_mut(m) {
            s.disabled = c.get("DisabledSlots").and_then(|t| t.as_i64()).unwrap_or(0) as i32;
        }
        m.no_physics = !has_physics(m);
        if let Some(poses) = c.compound("Pose") {
            for (key, id, default) in POSES {
                let r = match poses.get(key) {
                    Some(Tag::List(_, l)) if l.len() == 3 => {
                        let f = |i: usize| l[i].as_f64().unwrap_or(0.0) as f32;
                        [f(0), f(1), f(2)]
                    }
                    _ => default,
                };
                m.data.set(id, Value::Rotations(r));
            }
        }
    }
}

/// Whether mobs and potions leave it alone (`attackable` is false, `isAffectedByPotions`
/// too).
pub fn is_stand(m: &Mob) -> bool {
    m.ty == id::ARMOR_STAND && m.t.has(MobType::LIVING)
}
