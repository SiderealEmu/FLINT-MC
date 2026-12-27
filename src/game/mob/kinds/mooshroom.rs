//! `MushroomCow`: a cow that gives mushroom stew into a bowl, loses its mushrooms to shears
//! and turns into a cow, and changes colour when lightning strikes it. A brown one fed a small
//! flower gives suspicious stew once.

use crate::game::mob::drops::{self, About};
use super::super::scene::Ent;
use super::super::types_gen::{id as ty, meta};
use super::super::{Action, Cx, Damage, Mob, SpawnReason, combat, convert};
use super::animal::{ItemRef, animal_interact, baby_dims, cow_food, farm_goals, is_shears, milk_with_bucket, shorn, use_item};
use super::{Behavior, Interact, Kind};
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::loot::This;
use crate::nbt::{Compound, Tag};

static BOWL: ItemRef = ItemRef::new("bowl");
static MUSHROOM_STEW: ItemRef = ItemRef::new("mushroom_stew");
static SUSPICIOUS_STEW: ItemRef = ItemRef::new("suspicious_stew");

const VARIANTS: [&str; 2] = ["red", "brown"];

pub struct Mooshroom;
pub static MOOSHROOM: Mooshroom = Mooshroom;

#[derive(Clone, Debug, Default)]
pub struct State {
    /// `stewEffects`: what the flower it ate last does (a `suspicious_stew_effects` list).
    pub stew: Option<Tag>,
    /// `lastLightningBoltUUID`: one bolt strikes for several ticks but counts once.
    bolt: Option<i32>,
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Mooshroom(_)) {
        m.kind = Kind::Mooshroom(State::default());
    }
    match &mut m.kind {
        Kind::Mooshroom(s) => s,
        _ => unreachable!(),
    }
}

/// `MushroomCow.Variant`: 0 red, 1 brown.
fn variant(m: &Mob) -> i32 {
    m.data.int(meta::MUSHROOM_COW_TYPE).clamp(0, 1)
}
fn set_variant(m: &mut Mob, v: i32) {
    m.data.set_int(meta::MUSHROOM_COW_TYPE, v);
}

/// `SuspiciousEffectHolder.tryGet`: what a small flower does in a stew, and for how many
/// ticks (`Blocks`, `EyeblossomBlock.Type`).
pub fn flower_effect(item: &str) -> Option<(&'static str, i32)> {
    Some(match item {
        "dandelion" | "golden_dandelion" | "blue_orchid" => ("saturation", 7),
        "torchflower" | "poppy" => ("night_vision", 100),
        "allium" => ("fire_resistance", 60),
        "azure_bluet" | "open_eyeblossom" => ("blindness", 220),
        "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => ("weakness", 140),
        "oxeye_daisy" => ("regeneration", 140),
        "cornflower" => ("jump_boost", 100),
        "wither_rose" => ("wither", 140),
        "lily_of_the_valley" => ("poison", 220),
        "closed_eyeblossom" => ("nausea", 140),
        _ => return None,
    })
}

/// What a flower does goes into its next stew.
pub fn ate(m: &mut Mob, flower: &str) {
    let Some((effect, ticks)) = flower_effect(flower) else { return };
    let mut c = Compound::new();
    c.insert("id", Tag::String(format!("minecraft:{effect}")));
    c.insert("duration", Tag::Int(ticks));
    st(m).stew = Some(Tag::List(10, vec![Tag::Compound(c)]));
}

fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32) {
    combat::mob_sound(m, cx, java, bedrock, volume, 1.0);
}

/// `readyForShearing`.
pub fn shearable(m: &Mob) -> bool {
    !m.is_baby()
}

impl Behavior for Mooshroom {
    fn create(&self, m: &mut Mob) {
        st(m);
    }
    fn goals(&self, m: &mut Mob) {
        farm_goals(m, 2.0, 1.25, cow_food, 1.25);
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        baby_dims(m, (0.45, 0.7, 0.69))
    }
    fn walk_target_value(&self, _m: &Mob, cx: &Cx, p: [i32; 3]) -> f32 {
        if registry().block_of(cx.view.block(p[0], p[1] - 1, p[2])).name == "mycelium" { 10.0 } else { cx.light_cost(p) }
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }
    // `AbstractCow` sounds: the classic cow's.
    fn ambient_sound(&self, _m: &mut Mob) -> (&'static str, &'static str) {
        ("entity.cow.ambient", "ambient")
    }
    fn hurt_sound(&self, _m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        ("entity.cow.hurt", "hurt")
    }
    fn death_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("entity.cow.death", "death")
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        cow_food(item.id)
    }
    /// `thunderHit`: red turns brown and brown red, unharmed.
    fn thunder_hit(&self, m: &mut Mob, cx: &mut Cx, bolt: i32) -> bool {
        if st(m).bolt != Some(bolt) {
            st(m).bolt = Some(bolt);
            let v = variant(m);
            set_variant(m, 1 - v);
            sound(m, cx, "entity.mooshroom.convert", "convert_mooshroom", 2.0);
        }
        true
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if BOWL.is(item.id) && !m.is_baby() {
            let (stew, java, bedrock) = match st(m).stew.take() {
                Some(effects) => {
                    let mut s = ItemStack::new(SUSPICIOUS_STEW.id(), 1);
                    s.set_component("suspicious_stew_effects", effects);
                    (s, "entity.mooshroom.suspicious_milk", "milk_suspiciously")
                }
                None => (ItemStack::new(MUSHROOM_STEW.id(), 1), "entity.mooshroom.milk", "milk_suspiciously"),
            };
            sound(m, cx, java, bedrock, 1.0);
            // Creative players get a stew every time (`createFilledResult` without its limit).
            return Interact::Refill(stew);
        }
        if is_shears(item.id) && shearable(m) {
            self.shear(m, cx, 7, item);
            shorn(m, cx, player);
            return Interact::Damage(1);
        }
        if variant(m) == 1 && !m.is_baby() {
            let flower = item.info().name;
            if flower_effect(flower).is_some() {
                let mid = [m.pos[0], m.pos[1] + m.height() * 0.5, m.pos[2]];
                if st(m).stew.is_some() {
                    // It has had one: a puff of smoke says no.
                    cx.push(Action::MooshroomPuff { name: "smoke", pos: mid, count: 2 });
                    return Interact::Success;
                }
                cx.push(Action::MooshroomPuff { name: "effect", pos: mid, count: 4 });
                ate(m, flower);
                sound(m, cx, "entity.mooshroom.eat", "eat", 2.0);
                cx.push(Action::BedrockEvent { pos: mid, id: super::animal::GENERIC_PARTICLE, data: 5 });
                return Interact::Consume(use_item(item, player));
            }
        }
        milk_with_bucket(m, cx, player, item).unwrap_or_else(|| animal_interact(m, cx, player, item))
    }
    /// `MushroomCow.shear`: a plain cow is left, and the mushrooms on the ground.
    fn shear(&self, m: &mut Mob, cx: &mut Cx, source: u8, tool: &ItemStack) -> bool {
        if !shearable(m) {
            return false;
        }
        cx.push(Action::SoundFrom {
            id: m.id,
            java: "entity.mooshroom.shear",
            bedrock: "shear",
            pos: m.pos,
            volume: 1.0,
            pitch: 1.0,
            source,
            mob: Some((m.ty, false)),
            except: None,
        });
        let mid = [m.pos[0], m.pos[1] + m.height() * 0.5, m.pos[2]];
        cx.push(Action::Particle { name: "explosion", pos: mid });
        cx.push(Action::BedrockEvent { pos: mid, id: super::animal::GENERIC_PARTICLE, data: 16 });
        drops::roll(m, cx, "shearing/mooshroom", About::Shearing(tool.clone()), |m, cx, got| {
            let y = m.pos[1] + m.height();
            for mushrooms in got {
                for _ in 0..mushrooms.count {
                    cx.push(Action::DropItem { pos: [m.pos[0], y, m.pos[2]], stack: mushrooms.with_count(1), vel: None });
                }
            }
            let cow = convert::single(m, ty::COW, convert::Params { keep_equipment: false, preserve_loot: false });
            convert::finish(m, cx, cow);
        });
        true
    }
    fn offspring(&self, a: &mut Mob, b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut c = Mob::new(a.ty, 0, a.pos, SpawnReason::Breeding);
        let mine = variant(a);
        let theirs = b.map_or(mine, variant);
        let v = if mine == theirs && a.rng.int(1024) == 0 {
            1 - mine
        } else if a.rng.bool() {
            mine
        } else {
            theirs
        };
        set_variant(&mut c, v);
        Some(c)
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("Type", Tag::String(VARIANTS[variant(m) as usize].into()));
        if let Kind::Mooshroom(State { stew: Some(s), .. }) = &m.kind {
            c.insert("stew_effects", s.clone());
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        set_variant(m, (c.str("Type") == Some("brown")) as i32);
        st(m).stew = c.get("stew_effects").filter(|t| matches!(t, Tag::List(..))).cloned();
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        if name == "mooshroom/variant" {
            if let Some(i) = value.as_str().and_then(|n| VARIANTS.iter().position(|v| *v == n)) {
                set_variant(m, i as i32);
            }
        }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.components.push(("mooshroom/variant".to_string(), VARIANTS[variant(m) as usize].to_string()));
    }
}
