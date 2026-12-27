//! Sulfur cubes (vanilla `SulfurCube`): gentle cubes that swallow a block and turn into a
//! ball of it. An adult takes a block from a player's hand, a dispenser or the ground; from
//! then on it has no will of its own, most blows do it no harm and send it flying, players
//! push it along, and what it swallowed decides how it bounces, slides, floats, burns what
//! it touches or blows up (the `sulfur_cube_archetype` files of the data pack). Shears take
//! the block out again. Babies follow slime balls and grow into adults; a dead adult splits
//! into two of them.

use super::super::combat::{self, Blow};
use super::super::goal::{Goal, GoalSelector, flag, reduced};
use super::super::goals::Targeting;
use super::super::nav::{LookKind, MoveKind};
use super::super::pickup;
use super::super::projectile as pj;
use super::super::scene::{Ent, ItemEnt};
use super::super::spawn::{self, Group};
use super::super::types_gen::{attr, meta};
use super::super::{Action, Cx, Damage, Mob, OnHit, cos, leash, sin, slot};
use super::animal::{self, ItemTag};
use super::bucket;
use super::cube::{self, CubeFloat, KeepOnJumping, RandomDirection};
use super::{Behavior, Interact, Kind, steps};
use crate::data::items;
use crate::data::reloaded::Reloaded;
use crate::game::enchant_fx::{self, Act, OF_A_CUBE, When};
use crate::game::gameevent::GameEvent;
use crate::game::loot::This;
use crate::game::stats::{self, Stat};
use crate::game::{DamageKind, ItemStack, attribute};
use crate::nbt::{Compound, Tag};
use crate::world::worldgen::providers::FloatP;
use crate::world::worldgen::rand::Random;
use rustc_hash::FxHashMap;
use std::sync::OnceLock;

pub struct SulfurCube;

pub static SULFUR_CUBE: SulfurCube = SulfurCube;

/// `PICKUP_TIMER_DURATION`: how long a sheared cube leaves blocks on the ground alone.
const PICKUP_TIMER: i32 = 100;
/// `PUSH_DISTANCE_THRESHOLD`.
const PUSH_DISTANCE: f64 = 1.3_f32 as f64;
/// `MAX_PLAYER_PUSH_SPEED`.
const MAX_PUSH: f64 = 0.5;

static SWALLOWABLE: ItemTag = ItemTag::new("sulfur_cube_swallowable");
static FOOD: ItemTag = ItemTag::new("sulfur_cube_food");

/// Whether an adult cube can swallow this item.
pub fn swallowable(item: u16) -> bool {
    SWALLOWABLE.has(item)
}

// ----- what a block makes of the cube -----

/// `SulfurCubeArchetype.ExplosionData`.
#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    pub power: f32,
    pub fire: bool,
    pub fuse: i32,
}

/// `SulfurCubeArchetype.ContactDamage`.
#[derive(Clone, Debug)]
struct Contact {
    kind: DamageKind,
    amount: FloatP,
    attributed: bool,
}

/// `SulfurCubeArchetype`: how a cube with a certain kind of block inside behaves.
#[derive(Clone)]
pub struct Archetype {
    pub name: &'static str,
    /// The blocks it is about: a tag, a list or one, as in the file.
    items: serde_json::Value,
    modifiers: Vec<(u8, String, f64, u8)>,
    /// `buoyant`: it bobs up in water and lava.
    pub buoyant: bool,
    /// Of vanilla's `location_based_effects`: it freezes the water around it, this many blocks
    /// wide each way.
    freezes: Option<i32>,
    /// Those of data packs, by their places in `Archetypes::effects`.
    effects: Vec<usize>,
    explosion: Option<Explosion>,
    contacts: Vec<Contact>,
    look: Feel,
}

/// The registry, with all effects its entries have on the places cubes come to.
struct Archetypes {
    all: Vec<Archetype>,
    effects: Vec<When<Act>>,
}

/// How a cube flies when hit and what that sounds like (`KnockbackModifiers` and
/// `SoundSettings`).
#[derive(Clone, Copy, Debug)]
struct Feel {
    horizontal: f32,
    vertical: f32,
    hit: Option<&'static str>,
    push: Option<&'static str>,
    push_threshold: f32,
    /// In ticks.
    push_cooldown: i32,
}

/// `DEFAULT_KNOCKBACK_MODIFIERS` and `DEFAULT_SOUND_SETTINGS`: a block no archetype names.
const PLAIN: Feel = Feel {
    horizontal: 0.33,
    vertical: 0.06,
    hit: Some("entity.sulfur_cube.regular.hit"),
    push: Some("entity.sulfur_cube.regular.push"),
    push_threshold: 0.2,
    push_cooldown: 10,
};

impl Archetype {
    fn parse(name: &'static str, all_effects: &mut Vec<When<Act>>) -> Option<Archetype> {
        let j = items::datapack_json(&format!("sulfur_cube_archetype/{name}"))?;
        let plain = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
        let mut modifiers = Vec::new();
        for e in j["attribute_modifiers"].as_array().into_iter().flatten() {
            let op = match e["operation"].as_str()? {
                "add_value" => 0,
                "add_multiplied_base" => 1,
                _ => 2,
            };
            modifiers.push((attribute::by_name(&plain(e["attribute"].as_str()?))?, e["id"].as_str()?.to_string(), e["amount"].as_f64()?, op));
        }
        let explosion = j["explosion"].is_object().then(|| Explosion {
            power: j["explosion"]["power"].as_f64().unwrap_or(0.0) as f32,
            fire: j["explosion"]["causes_fire"].as_bool().unwrap_or(false),
            fuse: j["explosion"]["fuse"].as_i64().unwrap_or(0) as i32,
        });
        let c = &j["contact_damage"];
        let kind = c["damage_type"].as_str().and_then(DamageKind::by_name);
        let contacts = kind.map(|kind| Contact {
            kind,
            amount: FloatP::parse(&c["amount"]).unwrap_or(FloatP::Const(0.0)),
            attributed: c["attribute_to_source"].as_bool().unwrap_or(false),
        });
        let (k, s) = (&j["knockback_modifiers"], &j["sound_settings"]);
        // The names live as long as the archetypes, which are read once.
        let sound = |s: &serde_json::Value| (!s.is_null()).then(|| enchant_fx::sound(s).ok()).flatten().map(|s| &*Box::leak(plain(&s.id).into_boxed_str()));
        let num = |v: &serde_json::Value, or: f32| v.as_f64().map_or(or, |v| v as f32);
        let look = Feel {
            horizontal: num(&k["horizontal_power"], PLAIN.horizontal),
            vertical: num(&k["vertical_power"], PLAIN.vertical),
            hit: sound(&s["hit_sound"]),
            push: sound(&s["push_sound"]),
            push_threshold: num(&s["push_sound_impulse_threshold"], PLAIN.push_threshold),
            push_cooldown: (num(&s["push_sound_cooldown"], 0.5) * 20.0) as i32,
        };
        // What vanilla's blue ice does has code of its own (`Sim::freeze_disk`).
        let places = &j["location_based_effects"];
        let ice = crate::vanilla::datapack().get("sulfur_cube_archetype/cold").and_then(|f| serde_json::from_slice::<serde_json::Value>(&f).ok());
        let freezes = ice.filter(|ice| ice["location_based_effects"] == *places).and_then(|ice| ice["location_based_effects"][0]["effect"]["radius"].as_f64()).map(|r| r as i32);
        let first = all_effects.len();
        if freezes.is_none() && !places.is_null() {
            all_effects.extend(enchant_fx::of_places(places).unwrap_or_default());
        }
        Some(Archetype {
            name,
            items: j["items"].clone(),
            modifiers,
            buoyant: j["buoyant"].as_bool().unwrap_or(false),
            freezes,
            effects: (first..all_effects.len()).collect(),
            explosion,
            contacts: contacts.into_iter().collect(),
            look,
        })
    }

    /// Two of them for one block (`collectEquipmentChanges`): what the later one says of looks and
    /// blasts counts, all else adds up.
    fn and(mut self, more: &Archetype) -> Archetype {
        self.modifiers.extend(more.modifiers.iter().cloned());
        self.contacts.extend(more.contacts.iter().cloned());
        self.effects.extend(&more.effects);
        Archetype {
            name: more.name,
            buoyant: self.buoyant || more.buoyant,
            freezes: self.freezes.or(more.freezes),
            explosion: more.explosion.or(self.explosion),
            look: more.look,
            ..self
        }
    }
}

fn archetypes() -> &'static Archetypes {
    static ALL: OnceLock<Archetypes> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut effects = Vec::new();
        let names = crate::data::java_registry("sulfur_cube_archetype").iter();
        let all = names.filter_map(|n| Archetype::parse(n.strip_prefix("minecraft:").unwrap_or(n), &mut effects)).collect();
        Archetypes { all, effects }
    })
}

/// `matchingArchetypes`: what this item makes of the cube that swallows it. (No block of vanilla's
/// is in two archetypes' tags; in a data pack one may be.)
pub fn archetype(item: u16) -> Option<&'static Archetype> {
    static OF: Reloaded<FxHashMap<u16, Archetype>> = Reloaded::new();
    let of = OF.get_or_init(|| {
        let mut of: FxHashMap<u16, Archetype> = FxHashMap::default();
        for a in &archetypes().all {
            for i in enchant_fx::set(&a.items, "item").unwrap_or_default().iter().filter_map(|n| items::item_id(n)) {
                let both = match of.remove(&i) {
                    Some(b) => b.and(a),
                    None => a.clone(),
                };
                of.insert(i, both);
            }
        }
        of
    });
    of.get(&item)
}

/// One of the data packs' effects on the places cubes come to (`by_place`).
pub fn effect(i: usize) -> Option<&'static When<Act>> {
    archetypes().effects.get(i)
}

impl std::fmt::Debug for Archetype {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

// ----- state -----

#[derive(Clone, Debug)]
pub struct State {
    pub cube: cube::State,
    /// The item id of the block inside as last seen (0 for none), and what it makes of the
    /// cube.
    block: u16,
    archetype: Option<&'static Archetype>,
    /// Ticks until it blows up, -1 while it is not lit.
    fuse: i32,
    pickup_timer: i32,
    push_cooldown: i32,
    /// Blows it was sent flying by that were not heard yet.
    hits: u8,
}

impl Default for State {
    fn default() -> State {
        State { cube: cube::State::default(), block: 0, archetype: None, fuse: -1, pickup_timer: 0, push_cooldown: 0, hits: 0 }
    }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::SulfurCube(_)) {
        m.kind = Kind::SulfurCube(Box::default());
    }
    match &mut m.kind {
        Kind::SulfurCube(s) => s,
        _ => unreachable!(),
    }
}

fn get(m: &Mob) -> Option<&State> {
    match &m.kind {
        Kind::SulfurCube(s) => Some(s),
        _ => None,
    }
}

/// `hasBodyItem`.
pub fn has_block(m: &Mob) -> bool {
    !m.equipment[slot::BODY].is_empty()
}

/// How far around it the cube turns water to frosted ice as it goes (blue ice inside).
pub fn freezes_water(m: &Mob) -> Option<i32> {
    get(m)?.archetype?.freezes
}

/// What its block does to the places it comes to, by the rules of a data pack (`effect`).
pub fn effects(m: &Mob) -> &'static [usize] {
    get(m).and_then(|s| s.archetype).map_or(&[], |a| &a.effects)
}

/// Whether it matters where the cube is.
pub fn minds_place(m: &Mob) -> bool {
    get(m).is_some() && (freezes_water(m).is_some() || !effects(m).is_empty() || m.fx.as_ref().is_some_and(|w| w.active.iter().any(|a| a.id == OF_A_CUBE)))
}

/// `isPrimed`.
pub fn primed(m: &Mob) -> bool {
    get(m).is_some_and(|s| s.fuse >= 0)
}

/// `canExplode`: it swallowed something that blows up, and is not lit yet.
pub fn can_explode(m: &Mob) -> bool {
    m.alive() && get(m).is_some_and(|s| s.fuse < 0 && s.archetype.is_some_and(|a| a.explosion.is_some()))
}

/// `setSize`: a cube made small is a baby.
fn set_size(m: &mut Mob, size: i32) {
    cube::set_size(m, size, true);
    if size == 1 && !m.is_baby() {
        m.set_baby_age(animal::BABY_START_AGE);
    }
}

/// `playSound(sound)`: a sound with a name for each edition.
fn sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
    if m.silent {
        return;
    }
    if !java.is_empty() {
        combat::mob_sound(m, cx, java, "", volume, pitch);
    }
    if !bedrock.is_empty() {
        cx.push(Action::ActorSound { id: m.id, name: bedrock });
    }
}

/// `collectEquipmentChanges`: the block inside changed. With one the cube has no goals and
/// takes the block's traits; without, it gets its goals back.
fn block_changed(m: &mut Mob) {
    let now = if has_block(m) { m.equipment[slot::BODY].id } else { 0 };
    if st(m).block == now {
        return;
    }
    let old = st(m).archetype.take();
    m.can_pick_up_loot = now == 0;
    m.ai.goals = GoalSelector::default();
    if now != 0 {
        m.set_speed(0.0);
        m.ai.look.kind = LookKind::Custom;
    } else {
        SULFUR_CUBE.goals(m);
        m.ai.look.kind = LookKind::Standard;
    }
    for (a, id, _, _) in old.iter().flat_map(|a| &a.modifiers) {
        m.attrs.remove_modifier(*a, id);
    }
    let new = if now == 0 { None } else { archetype(now) };
    if !old.zip(new).is_some_and(|(a, b)| std::ptr::eq(a, b)) {
        // Another kind of block takes effect where the cube is, not only at its next step.
        m.boots_at = None;
    }
    for (a, id, amount, op) in new.iter().flat_map(|a| &a.modifiers) {
        m.attrs.set_transient(*a, id.as_str(), *amount, *op);
    }
    let s = st(m);
    s.block = now;
    s.archetype = new;
    m.data.set_swallowed(now);
}

/// What is inside drops from the top of the cube (`spawnAtLocation` at its seat).
fn drop_block(m: &Mob, cx: &mut Cx, block: ItemStack) {
    cx.push(Action::DropItem { pos: [m.pos[0], m.pos[1] + m.height(), m.pos[2]], stack: block, vel: None });
}

/// `equipItem`: swallow one of these blocks, spitting out another kind it had inside. False
/// for babies, lit cubes and the block it already has.
pub fn swallow(m: &mut Mob, cx: &mut Cx, item: &ItemStack) -> bool {
    if m.is_baby() || primed(m) {
        return false;
    }
    let had = m.equipment[slot::BODY].clone();
    if !had.is_empty() {
        if had.id == item.id {
            return false;
        }
        drop_block(m, cx, had.clone());
    }
    pickup::set_slot_and_drop_when_killed(m, cx, slot::BODY, item.clone().split(1));
    if !had.is_empty() {
        block_changed(m);
    }
    sound(m, cx, "entity.sulfur_cube.absorb", "absorb_block", 1.0, 1.0);
    true
}

/// `readyForShearing`.
pub fn shearable(m: &Mob) -> bool {
    has_block(m) && !primed(m)
}

/// `shear`: the block comes out, and the cube leaves others alone for a while.
pub fn shear(m: &mut Mob, cx: &mut Cx) {
    let block = m.equipment[slot::BODY].clone();
    pickup::set_slot(m, cx, slot::BODY, ItemStack::EMPTY);
    drop_block(m, cx, block);
    sound(m, cx, "entity.sulfur_cube.eject", "eject_block", 1.0, 1.0);
    st(m).pickup_timer = PICKUP_TIMER;
}

/// `primeTime`: light the fuse, a short one when another blast did it. Nothing can hurt the
/// cube from then on. False when it cannot blow up (or TNT is not allowed to).
pub fn prime(m: &mut Mob, cx: &mut Cx, imminent: bool) -> bool {
    let Some(e) = st(m).archetype.and_then(|a| a.explosion).filter(|_| cx.tnt_explodes && can_explode(m)) else { return false };
    // PrimedTnt.getRandomShortFuse
    let fuse = if imminent { m.rng.int((e.fuse / 4).max(1)) + e.fuse / 8 } else { e.fuse };
    m.invulnerable = true;
    st(m).fuse = fuse;
    m.data.set_int(meta::SULFUR_CUBE_MAX_FUSE, fuse);
    m.data.set_lifetime(fuse);
    let (volume, pitch) = (SULFUR_CUBE.sound_volume(m), combat::voice_pitch(m));
    sound(m, cx, "entity.tnt.primed", "fuse", volume, pitch);
    cx.push(Action::GameEvent { event: GameEvent::PrimeFuse, pos: m.pos, by: Some(m.id), state: None });
    true
}

/// `tickFuse` and `primeWhenOnPoweredPosition`: true when it blew up.
fn tick_fuse(m: &mut Mob, cx: &mut Cx) -> bool {
    let explosion = st(m).archetype.and_then(|a| a.explosion);
    let s = st(m);
    if s.fuse > 0 {
        s.fuse -= 1;
        let left = s.fuse;
        m.data.set_lifetime(left);
    }
    let Some(e) = explosion else { return false };
    if st(m).fuse != 0 {
        if can_explode(m) {
            cx.push(Action::PrimeIfPowered { id: m.id });
        }
        return false;
    }
    leash::drop(m, cx, true);
    m.dead = true;
    if cx.tnt_explodes {
        // getY(0.0625)
        let pos = [m.pos[0], m.pos[1] + m.height() * 0.0625, m.pos[2]];
        cx.push(Action::ExplodeTnt { pos, power: e.power, fire: e.fire, griefing: cx.mob_griefing, by: m.id });
        combat::effects_end(m, cx);
    }
    cx.push(Action::Remove(m.id));
    true
}

/// `applyContactDamage`: a hot block burns whoever touches the cube.
fn touch(m: &mut Mob, cx: &mut Cx, other: &Ent) {
    for c in get(m).and_then(|s| s.archetype).map_or(&[][..], |a| &a.contacts) {
        let by = (c.attributed || other.player).then_some(m.id);
        let amount = match &c.amount {
            FloatP::Const(v) => *v,
            by => by.sample(&mut Random::xoroshiro(m.rng.u64() as i64)),
        };
        cx.push(Action::Hurt {
            target: other.id,
            amount,
            damage: Damage { kind: c.kind, attacker: by, direct: by, pos: by.map(|_| m.pos), breach: 0 },
            knockback: None,
            event_only: false,
            on_hit: OnHit::default(),
        });
    }
}

/// The blows that sent it flying are heard. Bedrock plays its own sound for them.
fn hear_hits(m: &mut Mob, cx: &mut Cx) {
    let feel = feel(m);
    for _ in 0..std::mem::take(&mut st(m).hits) {
        if let Some(java) = feel.hit {
            sound(m, cx, java, "", 1.0, 1.0);
        }
    }
}

fn feel(m: &Mob) -> Feel {
    get(m).and_then(|s| s.archetype).map_or(PLAIN, |a| a.look)
}

// ----- vector help -----

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `Vec3.normalize`.
fn norm(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1.0e-5_f32 as f64 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// `Vec2.rotate`.
fn rotate(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (c, s) = (cos(angle), sin(angle));
    [v[0] * c - v[1] * s, v[1] * c + v[0] * s]
}

/// `applyVerticalHitAnglePowerTransfer`: a blow aimed at the lower half lifts the cube more
/// and drives it less far, one at the upper half the other way round.
fn transfer([h, v]: [f32; 2], by: &Blow, aim: [f64; 3], center: [f64; 3], height: f32) -> [f32; 2] {
    let half = (0.5 * height) as f64;
    let top = norm(sub([center[0], center[1] + half, center[2]], by.eyes))[1];
    let bottom = norm(sub([center[0], center[1] - half, center[2]], by.eyes))[1];
    // Mth.clampedMap(aim.y, top, bottom, -1, 1)
    let f = (-1.0 + 2.0 * ((aim[1] - top) / (bottom - top)).clamp(0.0, 1.0)) as f32;
    let ratio = f * 0.5;
    [h * (1.0 - ratio), v * (1.0 + ratio)]
}

/// `applyVerticalPositionAnglePowerRotation`: hit from above it is driven down, from below
/// up, never harder than the block allows.
fn tilt(power: [f32; 2], full: [f32; 2], from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let d = sub(to, from);
    let angle = (-d[1]).atan2((d[0] * d[0] + d[2] * d[2]).sqrt()) as f32;
    let r = rotate(power, -angle * 0.8);
    let ratio = |r: f32, f: f32| if f > 0.0 { r.abs() / f } else { 0.0 };
    let most = ratio(r[0], full[0]).max(ratio(r[1], full[1]));
    if most > 1.0 { [r[0] / most, r[1] / most] } else { r }
}

// ----- goals -----

/// `SulfurCubeTemptGoal`: hop after a player with a block to swallow (babies: a slime ball).
#[derive(Clone)]
struct CubeTempt {
    player: Option<i32>,
    calm_down: i32,
}

impl Goal for CubeTempt {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }
        let cond = Targeting::non_combat().ignore_line_of_sight().range(m.attr(attr::TEMPT_RANGE));
        let likes = |i: u16| if m.is_baby() { FOOD.has(i) } else { SWALLOWABLE.has(i) };
        let players: Vec<Ent> = cx.scene.players().filter(|p| likes(p.hands[0]) || likes(p.hands[1])).cloned().collect();
        let mut best: Option<(f64, i32)> = None;
        for p in &players {
            let d = p.dist_sqr(m.pos);
            if cond.test(m, cx, p) && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, p.id));
            }
        }
        self.player = best.map(|b| b.1);
        self.player.is_some()
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.player = None;
        cube::set_wanted_movement(m, 0.0);
        self.calm_down = reduced(100);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.player.and_then(|id| cx.scene.get(id)).cloned() else { return };
        let (y_speed, x_max) = ((m.b.max_head_y_rot(m) + 20) as f32, m.b.max_head_x_rot(m) as f32);
        m.ai.look.set_with(p.eye(), y_speed, x_max);
        if m.dist_sqr(p.pos) < 1.0 {
            cube::set_wanted_movement(m, 0.0);
        } else {
            m.look_at_entity(&p, 10.0, 10.0);
            cube::set_direction(m, m.yaw, true);
        }
    }
    crate::goal_any!();
}

/// `SulfurCubeSearchForItemsGoal`: hop at a block lying within 8 blocks.
#[derive(Clone)]
struct SearchForItems {
    item: Option<[f64; 3]>,
}

impl Goal for SearchForItems {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.is_baby() || st(m).pickup_timer > 0 {
            return false;
        }
        let area = m.bb().inflate(8.0, 8.0, 8.0);
        let mut best: Option<(f64, &ItemEnt)> = None;
        let scene = cx.scene;
        for it in scene.items_near(&area) {
            let d = m.dist_sqr(it.pos);
            if !it.delayed && SWALLOWABLE.has(it.stack.id) && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, it));
            }
        }
        // Mob.lookAt looks at the middle of an item.
        self.item = best.map(|(_, it)| [it.pos[0], it.pos[1] + 0.125, it.pos[2]]);
        self.item.is_some()
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if let Some(at) = self.item {
            m.look_at_point(at, 10.0, 10.0);
        }
        cube::set_direction(m, m.yaw, true);
    }
    crate::goal_any!();
}

impl Behavior for SulfurCube {
    fn create(&self, m: &mut Mob) {
        st(m);
        cube::set_size(m, 1, false);
        m.data.set_int(meta::SULFUR_CUBE_MAX_FUSE, -1);
        m.ai.mover.kind = MoveKind::Custom;
        m.can_pick_up_loot = true;
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.can_float = true;
        m.ai.goals.add(1, CubeFloat);
        m.ai.goals.add(4, RandomDirection::default());
        m.ai.goals.add(5, KeepOnJumping);
        m.ai.goals.add(2, CubeTempt { player: None, calm_down: 0 });
        m.ai.goals.add(3, SearchForItems { item: None });
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        spawn::finalize_base(m, cx, group);
        set_size(m, if m.is_baby() { 1 } else { 2 });
    }
    fn age_scale(&self, _m: &Mob) -> f64 {
        1.0
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        cube::SLIME.dimensions(m)
    }
    fn seat(&self, m: &Mob, index: usize) -> [f64; 3] {
        cube::SLIME.seat(m, index)
    }

    // ----- movement -----
    fn move_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if !has_block(m) && cube::move_control(m, |m| m.rng.int(20) + 10) {
            let (volume, pitch) = (self.sound_volume(m), cube::sound_pitch(m));
            let (java, bedrock) = if cube::tiny(m) { ("entity.small_sulfur_cube.jump", "squish.small") } else { ("entity.sulfur_cube.jump", "squish.big") };
            sound(m, cx, java, bedrock, volume, pitch);
        }
    }
    fn look_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        // SulfurCubeLookControl: a cube with a block inside sits square to the world.
        let off = m.yaw % 90.0;
        m.yaw -= if off >= 45.0 {
            off - 90.0
        } else if off < -45.0 {
            off + 90.0
        } else {
            off
        };
        m.head_yaw = m.yaw;
    }
    fn max_head_x_rot(&self, _m: &Mob) -> i32 {
        0
    }
    fn max_up_step(&self, m: &Mob) -> f32 {
        if has_block(m) { 0.0 } else { m.attr(attr::STEP_HEIGHT) as f32 }
    }
    fn omnidirectional_air_mover(&self, m: &Mob) -> bool {
        has_block(m)
    }
    fn jump_from_ground(&self, m: &mut Mob, cx: &mut Cx) -> bool {
        cube::SLIME.jump_from_ground(m, cx)
    }
    fn travelled_in_fluid(&self, m: &mut Mob) {
        if !has_block(m) || !st(m).archetype.is_some_and(|a| a.buoyant) {
            return;
        }
        let bob = 0.2 * sin(m.age as f32 * 0.4);
        let height = if m.in_water() { m.water.height } else { m.lava.height };
        let immersion = height - m.fluid_jump_threshold() + bob as f64;
        if immersion > 0.0 {
            m.vel[1] += immersion.min(1.0) * 0.04_f32 as f64;
        }
    }
    fn can_breathe_underwater(&self, m: &Mob) -> bool {
        has_block(m) || m.tagged("can_breathe_under_water")
    }
    fn freezes(&self, m: &Mob) -> bool {
        !has_block(m)
    }

    // ----- sounds -----
    fn sound_source(&self, _m: &Mob) -> u8 {
        6
    }
    fn sound_volume(&self, m: &Mob) -> f32 {
        0.4 * cube::size(m) as f32
    }
    fn hurt_sound(&self, m: &Mob, _d: &Damage) -> (&'static str, &'static str) {
        (if cube::tiny(m) { "entity.small_sulfur_cube.hurt" } else { "entity.sulfur_cube.hurt" }, "hurt")
    }
    fn death_sound(&self, m: &Mob) -> (&'static str, &'static str) {
        (if cube::tiny(m) { "entity.small_sulfur_cube.death" } else { "entity.sulfur_cube.death" }, "death")
    }
    fn step_sound(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], state: u16) {
        if !has_block(m) {
            steps::type_step_sound(m, cx, pos, state);
        }
    }

    // ----- ticking -----
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        hear_hits(m, cx);
        tick_fuse(m, cx);
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if cube::landed(m) {
            let (volume, pitch) = (self.sound_volume(m), cube::squish_pitch(m));
            let (java, bedrock) = match (cube::tiny(m), has_block(m)) {
                (true, _) => ("entity.small_sulfur_cube.squish", "slime_landing"),
                (false, true) => ("entity.sulfur_cube.bounce", "bounce"),
                (false, false) => ("entity.sulfur_cube.squish", "slime_landing"),
            };
            sound(m, cx, java, bedrock, volume, pitch);
        }
    }
    fn custom_ai(&self, m: &mut Mob, _cx: &mut Cx) {
        let s = st(m);
        s.pickup_timer = (s.pickup_timer - 1).max(0);
        s.push_cooldown = (s.push_cooldown - 1).max(0);
    }
    fn equipment_changed(&self, m: &mut Mob, _cx: &mut Cx) {
        block_changed(m);
    }
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some() || has_block(m) || m.data.bool(meta::SULFUR_CUBE_FROM_BUCKET)
    }
    fn age_boundary_reached(&self, m: &mut Mob) {
        if !m.is_baby() {
            set_size(m, 2);
        }
    }

    // ----- blocks to swallow -----
    fn can_use_slot(&self, m: &Mob, s: usize) -> bool {
        s != slot::BODY || (m.alive() && !m.is_baby())
    }
    fn can_hold_item(&self, m: &Mob, item: &ItemStack) -> bool {
        !has_block(m) && SWALLOWABLE.has(item.id) && !m.is_baby()
    }
    fn pick_up_item(&self, m: &mut Mob, cx: &mut Cx, stack: &mut ItemStack) {
        if self.can_hold_item(m, stack) && st(m).pickup_timer <= 0 {
            pickup::set_slot_and_drop_when_killed(m, cx, slot::BODY, stack.split(1));
            sound(m, cx, "entity.sulfur_cube.absorb", "absorb_block", 1.0, 1.0);
        }
    }
    fn is_food(&self, _m: &Mob, item: &ItemStack) -> bool {
        FOOD.has(item.id)
    }
    fn shear(&self, m: &mut Mob, cx: &mut Cx, _source: u8, _tool: &ItemStack) -> bool {
        let ready = m.alive() && shearable(m);
        if ready {
            shear(m, cx);
        }
        ready
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        if m.is_baby() {
            if !item.is_empty() && FOOD.has(item.id) && animal::can_age_up(m) {
                let seconds = animal::speed_up_seconds(-m.baby_age);
                let (volume, pitch) = (self.sound_volume(m), combat::voice_pitch(m));
                animal::age_up(m, seconds, true);
                // (Bedrock's clients chew by themselves: `interact::meal`.)
                sound(m, cx, "entity.small_sulfur_cube.eat", "", volume, pitch);
                return Interact::Consume(animal::use_item(item, player));
            }
            return animal::ageable_interact(m, cx, player, item);
        }
        if primed(m) || item.is_empty() {
            return Interact::Pass;
        }
        let name = item.info().name;
        if can_explode(m) && (name == "flint_and_steel" || name == "fire_charge") {
            if !cx.tnt_explodes {
                cx.push(Action::Overlay { player: player.id, text: "block.minecraft.tnt.disabled" });
                return Interact::Pass;
            }
            prime(m, cx, false);
            cx.push(Action::Stat { player: player.id, stat: Stat::item(stats::USED, item.id), n: 1 });
            let at = m.block_pos().map(|c| c as f64 + 0.5);
            let (java, bedrock, source, pitch) = if name == "flint_and_steel" {
                ("item.flintandsteel.use", "ignite", 7, m.rng.float() * 0.4 + 0.8)
            } else {
                ("item.firecharge.use", "", 4, (m.rng.float() - m.rng.float()) * 0.2 + 1.0)
            };
            cx.push(Action::Sound { java, bedrock, pos: at, volume: 1.0, pitch, source, mob: None, block: 0 });
            return if name == "flint_and_steel" { Interact::Damage(1) } else { Interact::Consume(animal::use_item(item, player)) };
        }
        if animal::is_shears(item.id) && self.shear(m, cx, 7, item) {
            cx.push(Action::GameEvent { event: GameEvent::Shear, pos: m.pos, by: Some(player.id), state: None });
            return Interact::Damage(1);
        }
        if SWALLOWABLE.has(item.id) {
            return if swallow(m, cx, item) { Interact::Consume(animal::use_item(item, player)) } else { Interact::Pass };
        }
        bucket::pickup(m, cx, player, item).unwrap_or_else(|| animal::ageable_interact(m, cx, player, item))
    }

    /// (It says so in its saved form, too.)
    fn can_pick_up_loot(&self, m: &Mob) -> bool {
        !has_block(m)
    }

    // ----- in a bucket -----
    fn bucket(&self) -> &'static str {
        "bucket"
    }
    fn bucket_sound(&self, _m: &Mob) -> (&'static str, &'static str) {
        ("item.bucket.fill_sulfur_cube", "bucket.fill.land_animal")
    }
    fn set_from_bucket(&self, m: &mut Mob, on: bool) {
        m.data.set_bool(meta::SULFUR_CUBE_FROM_BUCKET, on);
    }
    fn save_to_bucket(&self, m: &Mob, bucket: &mut ItemStack, tag: &mut Compound) {
        if has_block(m) {
            bucket.set_component("sulfur_cube_content", Tag::Compound(m.equipment[slot::BODY].to_nbt()));
        }
        tag.insert("age", Tag::Int(m.baby_age));
        tag.insert("age_locked", Tag::Byte(m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED) as i8));
    }
    fn load_from_bucket(&self, m: &mut Mob, tag: &Compound) {
        m.set_baby_age(tag.int("age").unwrap_or(0) as i32);
        m.data.set_bool(meta::AGEABLE_MOB_AGE_LOCKED, tag.flag("age_locked"));
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        // The block inside: a stack, or only the item's name.
        if name != "sulfur_cube_content" {
            return;
        }
        let block = match value {
            Tag::Compound(c) => ItemStack::from_nbt(c),
            _ => value.as_str().and_then(items::item_id).map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1)),
        };
        if !block.is_empty() {
            m.equipment[slot::BODY] = block;
            m.drop_chances[slot::BODY] = 2.0;
            m.equipment_dirty = true;
        }
    }

    // ----- blows and pushes -----
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> Option<bool> {
        if !has_block(m) {
            return None;
        }
        if can_explode(m) {
            let burning_arrow = |e: &Ent| pj::class(e.ty) == Some(pj::Class::Arrow) && e.has(Ent::ON_FIRE);
            if d.kind.is_fire() || d.direct.and_then(|id| cx.scene.get(id)).is_some_and(burning_arrow) {
                prime(m, cx, false);
            } else if d.kind.is_explosion() {
                prime(m, cx, true);
            }
        }
        if !d.kind.sulfur_cube_shrugs_off() {
            return None;
        }
        cx.push(Action::Shrugged { id: m.id, kind: d.kind });
        if !d.kind.no_knockback() {
            combat::default_knockback(m, cx, &d, amount);
            hear_hits(m, cx);
        }
        Some(true)
    }
    fn knocked(&self, m: &mut Mob, power: f64, xd: f64, zd: f64, by: &Blow) -> bool {
        if !has_block(m) {
            return false;
        }
        let f = feel(m);
        let full = [f.horizontal, f.vertical];
        let (bb, aim) = (m.bb(), norm(by.look));
        let center = [(bb.min[0] + bb.max[0]) * 0.5, (bb.min[1] + bb.max[1]) * 0.5, (bb.min[2] + bb.max[2]) * 0.5];
        // applyHorizontalHitAngleScale: hit left of the middle it goes right, and the other
        // way round.
        let to = norm(sub(center, by.eyes));
        let off = (aim[0] * to[2] - aim[2] * to[0]).atan2(aim[0] * to[0] + aim[2] * to[2]) as f32;
        let way = rotate([xd as f32, zd as f32], off * 1.6);
        let [mut h, mut v] = tilt(transfer(full, by, aim, center, m.height() as f32), full, by.feet, m.pos);
        let times = by.damage.sqrt() * if by.effect { power as f32 * 0.25 } else { 1.0 } * (1.0 - m.attr(attr::KNOCKBACK_RESISTANCE)) as f32;
        h = (h * times * 0.4).clamp(-128.0, 128.0);
        v = (v * times).clamp(-128.0, 128.0);
        let way = norm([way[0] as f64, 0.0, way[1] as f64]);
        m.vel = [m.vel[0] - way[0] * h as f64, m.vel[1] + v as f64 * 1.2, m.vel[2] - way[2] * h as f64];
        m.mark_moved();
        let s = st(m);
        s.hits = s.hits.saturating_add(1);
        true
    }
    fn do_push(&self, m: &mut Mob, cx: &mut Cx, other: &Ent) {
        touch(m, cx, other);
    }
    fn touched_by_players(&self) -> bool {
        true
    }
    fn player_touch(&self, m: &mut Mob, cx: &mut Cx, player: &Ent) {
        // playerPush: whoever walks (or rides) into the cube rolls it along.
        if !has_block(m) {
            return;
        }
        let pusher = if player.vehicle.is_some() { cx.scene.get(cx.scene.root(player.id, player.vehicle)).unwrap_or(player) } else { player };
        let away = [m.pos[0] - pusher.pos[0], 0.0, m.pos[2] - pusher.pos[2]];
        let (bottom, top) = (m.pos[1], m.pos[1] + m.height());
        let feet = pusher.pos[1];
        if away[0].hypot(away[2]) >= PUSH_DISTANCE || feet > top || feet + (pusher.bb.max[1] - pusher.bb.min[1]) <= bottom {
            return;
        }
        let give = (1.0 - m.attr(attr::KNOCKBACK_RESISTANCE)).max(0.0);
        let way = norm(away);
        let known = cx.scene.known_movement(player);
        let share = if player.vehicle.is_some() { 0.16_f32 } else { 0.3 } as f64;
        let speed = ((known[0] * known[0] + known[1] * known[1] + known[2] * known[2]).sqrt() * 2.0 * share).clamp(0.0, MAX_PUSH);
        let up = if m.on_ground { give * 0.3_f32 as f64 } else { 0.0 };
        let push = [way[0] * give * speed, up * speed, way[2] * give * speed];
        m.mark_moved();
        let f = feel(m);
        if let Some(java) = f.push
            && push.iter().map(|p| p * p).sum::<f64>() > (f.push_threshold * f.push_threshold) as f64
            && st(m).push_cooldown <= 0
        {
            st(m).push_cooldown = f.push_cooldown;
            sound(m, cx, java, "pushed_by_player", 1.0, 1.0);
        }
        for a in 0..3 {
            m.vel[a] += push[a];
        }
        touch(m, cx, player);
    }

    // ----- death -----
    fn splits(&self, m: &Mob) -> bool {
        cube::size(m) > 1 && !primed(m)
    }
    fn removed_dead(&self, m: &mut Mob, cx: &mut Cx) {
        if self.splits(m) {
            cube::split(m, cx, 2, |to| to.set_baby_age(animal::BABY_START_AGE));
        }
    }
    fn xp_reward(&self, m: &mut Mob, _cx: &mut Cx) -> i32 {
        if m.is_baby() { 0 } else { 1 + m.rng.int(2) }
    }
    fn loot_this(&self, m: &Mob, t: &mut This) {
        t.cube_size = Some(cube::size(m));
    }
    fn offspring(&self, a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        let mut baby = Mob::new(a.ty, 0, a.pos, super::super::SpawnReason::Breeding);
        set_size(&mut baby, 1);
        Some(baby)
    }

    // ----- saving -----
    fn save(&self, m: &Mob, c: &mut Compound) {
        cube::save(m, c);
        let Some(s) = get(m) else { return };
        c.insert("pickup_timer", Tag::Int(s.pickup_timer));
        c.insert("from_bucket", Tag::Byte(m.data.bool(meta::SULFUR_CUBE_FROM_BUCKET) as i8));
        c.insert("fuse", Tag::Int(s.fuse));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        cube::load(m, c);
        let fuse = c.int("fuse").map_or(-1, |v| v as i32);
        let s = st(m);
        s.pickup_timer = c.int("pickup_timer").unwrap_or(0) as i32;
        s.fuse = fuse;
        m.data.set_int(meta::SULFUR_CUBE_MAX_FUSE, fuse);
        m.data.set_lifetime(fuse.max(0));
        m.data.set_bool(meta::SULFUR_CUBE_FROM_BUCKET, c.flag("from_bucket"));
        // The block inside takes effect in the cube's first tick (its equipment is new).
        m.equipment_dirty = true;
        // `canPickUpLoot` goes by the block alone, whatever was saved.
        m.can_pick_up_loot = !has_block(m);
    }
}
