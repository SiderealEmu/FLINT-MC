//! Area effect clouds (vanilla `AreaEffectCloud`): the state a lingering potion's cloud
//! carries, its synched data (radius, waiting, particle), its size and how it is saved. The
//! sim ticks clouds (`sim/projectile.rs` `cloud_tick`), because applying effects reaches
//! players and mobs alike.

use super::data::{Particle, Value};
use super::kinds::{Behavior, Kind};
use super::types_gen::{id, meta};
use super::{Cx, Damage, Mob, SpawnReason};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// `ParticleTypes.ENTITY_EFFECT`.
const ENTITY_EFFECT: i32 = 28;
/// `PotionContents` colour with no effects.
const EMPTY_COLOR: i32 = -13083194;

#[derive(Clone, Debug)]
pub struct Cloud {
    /// The `potion_contents` component as the item carries it (None for `PotionContents.EMPTY`).
    pub potion: Option<Tag>,
    pub duration_scale: f32,
    /// `custom_particle` as saved, with what it is to clients.
    pub custom_particle: Option<(Tag, Value)>,
    /// Entities already hit, with the tick count when they may be hit again.
    pub victims: Vec<(i32, i32)>,
    /// -1 is infinite.
    pub duration: i32,
    pub wait_time: i32,
    pub reapplication_delay: i32,
    pub duration_on_use: i32,
    pub radius_on_use: f32,
    pub radius_per_tick: f32,
    pub owner: Option<Uuid>,
    /// The owner's entity id when last found (0: not found).
    pub owner_id: i32,
}

impl Default for Cloud {
    fn default() -> Self {
        Cloud {
            potion: None,
            duration_scale: 1.0,
            custom_particle: None,
            victims: Vec::new(),
            duration: -1,
            wait_time: 20,
            reapplication_delay: 20,
            duration_on_use: 0,
            radius_on_use: 0.0,
            radius_per_tick: 0.0,
            owner: None,
            owner_id: 0,
        }
    }
}

pub fn cloud(m: &Mob) -> Option<&Cloud> {
    match &m.kind {
        Kind::Cloud(c) => Some(c),
        _ => None,
    }
}

pub fn cloud_mut(m: &mut Mob) -> Option<&mut Cloud> {
    match &mut m.kind {
        Kind::Cloud(c) => Some(c),
        _ => None,
    }
}

pub fn radius(m: &Mob) -> f32 {
    m.data.float(meta::AREA_EFFECT_CLOUD_RADIUS)
}

/// `setRadius`: clamped to 0..32 (the box follows, keeping the position).
pub fn set_radius(m: &mut Mob, r: f32) {
    m.data.set_float(meta::AREA_EFFECT_CLOUD_RADIUS, r.clamp(0.0, 32.0));
}

pub fn waiting(m: &Mob) -> bool {
    m.data.bool(meta::AREA_EFFECT_CLOUD_WAITING)
}

pub fn set_waiting(m: &mut Mob, w: bool) {
    m.data.set_bool(meta::AREA_EFFECT_CLOUD_WAITING, w);
}

/// `setPotionContents` and `setPotionDurationScale`.
pub fn set_potion(m: &mut Mob, contents: Option<Tag>, scale: f32) {
    if let Some(c) = cloud_mut(m) {
        c.potion = contents;
        c.duration_scale = scale;
    }
    update_particle(m);
}

/// `updateParticle`: the custom particle, else `entity_effect` in the potion's colour.
fn update_particle(m: &mut Mob) {
    let Some(c) = cloud(m) else { return };
    let p = c.custom_particle.as_ref().map(|p| p.1.clone()).unwrap_or_else(|| {
        let color = super::projectile::potion_color(c.potion.as_ref()).unwrap_or(EMPTY_COLOR);
        Value::Particle(Particle { ty: ENTITY_EFFECT, color: color | 0xff00_0000u32 as i32 })
    });
    m.data.set(meta::AREA_EFFECT_CLOUD_PARTICLE, p);
}

/// A particle as data writes it (`{type: "...", ...options}`, `ParticleTypes.CODEC`): how it is saved, and how
/// entity data carries it. None: there is no such particle, or its options are wrong.
fn read_particle(t: &Tag) -> Option<(Tag, Value)> {
    use crate::game::{effect, env_format, particle};
    let c = t.as_compound()?;
    let id = crate::data::start_files::full(c.str("type")?);
    let ty = particle::by_name(&id)?;
    let mut options = env_format::particle_options(particle::name(ty), c).val?;
    let java = particle::parse(ty, Some(&options)).ok()?.java;
    let mut head = Vec::new();
    crate::net::buf::Put::var(&mut head, ty as i32);
    let value = match java[head.len()..] {
        [] => Value::Particle(Particle { ty: ty as i32, color: 0 }),
        [a, b, c, d] if ty as i32 == ENTITY_EFFECT || effect::particle_has_power(ty) => Value::Particle(Particle { ty: ty as i32, color: i32::from_be_bytes([a, b, c, d]) }),
        _ => Value::ParticleWith(java.into()),
    };
    // (`BlockState.CODEC`: one as the block usually is, is written as the block's name.)
    if let Some(state) = options.get("block_state").and_then(crate::world::chunk::state_of) {
        options.insert("block_state", crate::world::chunk::state_tag(state));
    }
    options.insert("type", Tag::String(id));
    Some((Tag::Compound(options), value))
}

/// The cloud a lingering potion leaves (`ThrownLingeringPotion.onHitAsPotion`): radius 3
/// shrinking to nothing over 600 ticks and by half a block per entity it affects, after
/// 10 ticks of waiting; the item's potion at its duration scale (a quarter by default).
pub fn lingering(pos: [f64; 3], owner: Option<(Uuid, i32)>, item: &ItemStack) -> Mob {
    let mut m = Mob::new(id::AREA_EFFECT_CLOUD, 0, pos, SpawnReason::Triggered);
    set_radius(&mut m, 3.0);
    let r = radius(&m);
    let c = cloud_mut(&mut m).unwrap();
    if let Some((u, i)) = owner {
        c.owner = Some(u);
        c.owner_id = i;
    }
    c.radius_on_use = -0.5;
    c.duration = 600;
    c.wait_time = 10;
    c.radius_per_tick = -r / c.duration as f32;
    let scale = match item.component("potion_duration_scale").and_then(|t| t.as_f64()) {
        Some(s) => s as f32,
        None if item.info().name == "lingering_potion" => 0.25,
        None => 1.0,
    };
    set_potion(&mut m, item.component("potion_contents").cloned(), scale);
    m
}

/// The cloud an exploding creeper leaves of its effects (`Creeper.spawnLingeringCloud`):
/// radius 2.5 shrinking to nothing over 300 ticks and by half a block per entity it
/// affects, after 10 ticks; the effects at a quarter of their remaining durations.
pub fn creeper(pos: [f64; 3], effects: &[crate::game::effect::Effect]) -> Mob {
    let mut m = Mob::new(id::AREA_EFFECT_CLOUD, 0, pos, SpawnReason::Triggered);
    set_radius(&mut m, 2.5);
    let r = radius(&m);
    let c = cloud_mut(&mut m).unwrap();
    c.radius_on_use = -0.5;
    c.wait_time = 10;
    c.duration = 300;
    c.radius_per_tick = -r / c.duration as f32;
    let mut contents = Compound::new();
    contents.insert("custom_effects", Tag::List(10, effects.iter().map(|e| Tag::Compound(e.write())).collect()));
    set_potion(&mut m, Some(Tag::Compound(contents)), 0.25);
    m
}

/// The cloud a dragon fireball leaves (`DragonFireball.onHit`): dragon's breath, radius 3
/// growing to 7 over 600 ticks, instant damage II at a quarter of its duration.
pub fn dragon_breath(pos: [f64; 3], owner: Option<(Uuid, i32)>) -> Mob {
    breath(pos, owner, 3.0, 600, (7.0 - 3.0) / 600.0, 1, 1)
}

/// A cloud of dragon's breath (`DragonSittingFlamingPhase` at the dragon's head, and
/// `DragonFireball.onHit`): the `dragon_breath` particle at power 1, instant damage at
/// `amplifier` for `effect_duration`, a quarter of the effect's duration, owned by the dragon.
pub fn breath(pos: [f64; 3], owner: Option<(Uuid, i32)>, radius: f32, duration: i32, radius_per_tick: f32, amplifier: u8, effect_duration: i32) -> Mob {
    let mut m = Mob::new(id::AREA_EFFECT_CLOUD, 0, pos, SpawnReason::Triggered);
    let c = cloud_mut(&mut m).unwrap();
    if let Some((u, i)) = owner {
        c.owner = Some(u);
        c.owner_id = i;
    }
    let mut particle = Compound::new();
    particle.insert("type", Tag::String("minecraft:dragon_breath".into()));
    particle.insert("power", Tag::Float(1.0));
    c.custom_particle = read_particle(&Tag::Compound(particle));
    c.duration = duration;
    c.radius_per_tick = radius_per_tick;
    let mut effect = Compound::new();
    effect.insert("id", Tag::String("minecraft:instant_damage".into()));
    if amplifier != 0 {
        effect.insert("amplifier", Tag::Byte(amplifier as i8));
    }
    effect.insert("duration", Tag::Int(effect_duration));
    effect.insert("show_icon", Tag::Byte(1));
    let mut contents = Compound::new();
    contents.insert("custom_effects", Tag::List(10, vec![Tag::Compound(effect)]));
    set_radius(&mut m, radius);
    set_potion(&mut m, Some(Tag::Compound(contents)), 0.25);
    m
}

pub struct CloudBehavior;
pub static CLOUD: CloudBehavior = CloudBehavior;

impl Behavior for CloudBehavior {
    fn create(&self, m: &mut Mob) {
        m.kind = Kind::Cloud(Box::default());
        m.no_physics = true;
        m.data.define(meta::AREA_EFFECT_CLOUD_RADIUS, Value::Float(3.0));
        m.data.set_bool(meta::AREA_EFFECT_CLOUD_WAITING, false);
        m.data.set(meta::AREA_EFFECT_CLOUD_PARTICLE, Value::Particle(Particle { ty: ENTITY_EFFECT, color: -1 }));
    }

    /// `EntityDimensions.scalable(radius * 2, 0.5)`.
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        (radius(m) * 2.0, 0.5, 0.5 * 0.85)
    }

    fn hurt_non_living(&self, _m: &mut Mob, _cx: &mut Cx, _d: Damage, _amount: f32) -> bool {
        false
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(k) = cloud(m) else { return };
        c.insert("Age", Tag::Int(m.age as i32));
        c.insert("Duration", Tag::Int(k.duration));
        c.insert("WaitTime", Tag::Int(k.wait_time));
        c.insert("ReapplicationDelay", Tag::Int(k.reapplication_delay));
        c.insert("DurationOnUse", Tag::Int(k.duration_on_use));
        c.insert("RadiusOnUse", Tag::Float(k.radius_on_use));
        c.insert("RadiusPerTick", Tag::Float(k.radius_per_tick));
        c.insert("Radius", Tag::Float(radius(m)));
        if let Some(p) = &k.custom_particle {
            c.insert("custom_particle", p.0.clone());
        }
        if let Some(o) = k.owner {
            c.insert("Owner", super::save::uuid_tag(o));
        }
        if let Some(p) = &k.potion {
            c.insert("potion_contents", p.clone());
        }
        if k.duration_scale != 1.0 {
            c.insert("potion_duration_scale", Tag::Float(k.duration_scale));
        }
    }

    fn load(&self, m: &mut Mob, c: &Compound) {
        m.age = c.int("Age").unwrap_or(0) as i32 as u32;
        let f = |k: &str, d: f32| c.float(k).map_or(d, |v| v as f32);
        set_radius(m, f("Radius", 3.0));
        let owner = c.get("Owner").and_then(super::save::uuid_of);
        let k = cloud_mut(m).unwrap();
        k.duration = c.int("Duration").unwrap_or(-1) as i32;
        k.wait_time = c.int("WaitTime").unwrap_or(20) as i32;
        k.reapplication_delay = c.int("ReapplicationDelay").unwrap_or(20) as i32;
        k.duration_on_use = c.int("DurationOnUse").unwrap_or(0) as i32;
        k.radius_on_use = f("RadiusOnUse", 0.0);
        k.radius_per_tick = f("RadiusPerTick", 0.0);
        k.owner = owner;
        k.owner_id = 0;
        k.custom_particle = c.get("custom_particle").and_then(read_particle);
        let potion = c.get("potion_contents").and_then(|p| crate::game::component_format::component("potion_contents", p).val);
        let potion = potion.filter(|p| p.as_compound().is_none_or(|p| !p.0.is_empty()));
        set_potion(m, potion, f("potion_duration_scale", 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lingering_cloud_is_set_up_like_vanilla() {
        let mut item = ItemStack::new(crate::data::items::item_id("lingering_potion").unwrap(), 1);
        item.set_component("potion_contents", Tag::String("minecraft:poison".into()));
        let m = lingering([0.5, 64.0, 0.5], None, &item);
        let c = cloud(&m).unwrap();
        assert_eq!(radius(&m), 3.0);
        assert_eq!((c.duration, c.wait_time, c.radius_on_use, c.duration_scale), (600, 10, -0.5, 0.25));
        assert_eq!(c.radius_per_tick, -3.0 / 600.0);
        assert_eq!(m.width(), 6.0);
        // Poison's colour, opaque.
        assert_eq!(m.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE), &Value::Particle(Particle { ty: ENTITY_EFFECT, color: 0xff87a363u32 as i32 }));
    }

    #[test]
    fn clouds_of_typed_particles() {
        let load = |typed: &str| {
            let mut m = Mob::new(id::AREA_EFFECT_CLOUD, 0, [0.0; 3], SpawnReason::Triggered);
            CLOUD.load(&mut m, &crate::command::snbt::parse_str(typed).unwrap().as_compound().unwrap());
            let mut c = Compound::new();
            CLOUD.save(&m, &mut c);
            (m.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE).clone(), c.get("custom_particle").map(crate::command::snbt::to_snbt))
        };
        let (Value::ParticleWith(p), saved) = load(r#"{custom_particle:{type:"block",block_state:"air"}}"#) else { panic!() };
        assert_eq!(*p, [1, 0]);
        assert!(crate::game::particle::shows_nothing(&p));
        assert_eq!(saved.as_deref(), Some(r#"{block_state:"minecraft:air",type:"minecraft:block"}"#));
        let (Value::ParticleWith(p), _) = load(r#"{custom_particle:{type:"block",block_state:"stone"}}"#) else { panic!() };
        assert!(!crate::game::particle::shows_nothing(&p));
        let saved = |typed: &str| load(&format!(r#"{{custom_particle:{{type:"block",block_state:{typed}}}}}"#)).1.unwrap();
        assert_eq!(load(r#"{custom_particle:{type:"dragon_breath"}}"#).1.unwrap(), r#"{power:1.0f,type:"minecraft:dragon_breath"}"#);
        assert_eq!(saved(r#"{id:"air"}"#), r#"{block_state:"minecraft:air",type:"minecraft:block"}"#);
        assert_eq!(saved(r#"{id:"oak_log",properties:{axis:"y"}}"#), r#"{block_state:"minecraft:oak_log",type:"minecraft:block"}"#);
        assert_eq!(saved(r#"{id:"oak_log",properties:{axis:"x"}}"#), r#"{block_state:{id:"minecraft:oak_log",properties:{axis:"x"}},type:"minecraft:block"}"#);
        assert!(matches!(load(r#"{custom_particle:{type:"flame"}}"#).0, Value::Particle(Particle { color: 0, .. })));
        assert!(matches!(load(r#"{custom_particle:{type:"nothing"}}"#), (Value::Particle(Particle { ty: ENTITY_EFFECT, .. }), None)));
    }

    #[test]
    fn clouds_save_and_load() {
        let mut item = ItemStack::new(crate::data::items::item_id("lingering_potion").unwrap(), 1);
        item.set_component("potion_contents", Tag::String("minecraft:healing".into()));
        let mut m = lingering([0.5, 64.0, 0.5], Some((Uuid::from_u128(7), 3)), &item);
        m.age = 42;
        set_radius(&mut m, 2.5);
        let mut c = Compound::new();
        CLOUD.save(&m, &mut c);
        let mut n = Mob::new(id::AREA_EFFECT_CLOUD, 0, [0.0; 3], SpawnReason::Triggered);
        CLOUD.load(&mut n, &c);
        let (a, b) = (cloud(&m).unwrap(), cloud(&n).unwrap());
        assert_eq!(n.age, 42);
        assert_eq!(radius(&n), 2.5);
        assert_eq!(
            (b.duration, b.wait_time, b.radius_on_use, b.radius_per_tick, b.duration_scale),
            (a.duration, a.wait_time, a.radius_on_use, a.radius_per_tick, a.duration_scale)
        );
        assert_eq!(b.owner, Some(Uuid::from_u128(7)));
        assert_eq!(b.potion, a.potion);
        assert_eq!(n.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE), m.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE));
    }

    #[test]
    fn clouds_of_any_particle() {
        let shown = |particle: &[(&str, Tag)]| {
            let (mut c, mut p) = (Compound::new(), Compound::new());
            particle.iter().for_each(|(k, v)| p.insert(*k, v.clone()));
            c.insert("custom_particle", Tag::Compound(p));
            let mut m = Mob::new(id::AREA_EFFECT_CLOUD, 0, [0.0; 3], SpawnReason::Triggered);
            CLOUD.load(&mut m, &c);
            let mut c = Compound::new();
            CLOUD.save(&m, &mut c);
            (m.data.get(meta::AREA_EFFECT_CLOUD_PARTICLE).clone(), c.compound("custom_particle").and_then(|p| p.str("type")).map(str::to_string))
        };
        let id = |n: &str| crate::game::particle::by_name(n).unwrap() as i32;
        let word = |s: &str| Tag::String(s.into());
        assert_eq!(shown(&[("type", word("flame"))]), (Value::Particle(Particle { ty: id("minecraft:flame"), color: 0 }), Some("minecraft:flame".into())));
        let (v, saved) = shown(&[("type", word("minecraft:block")), ("block_state", word("minecraft:stone"))]);
        let Value::ParticleWith(all) = v else { panic!("{v:?}") };
        assert_eq!((all[0] as i32, all.len() > 1, saved.as_deref()), (id("minecraft:block"), true, Some("minecraft:block")));
        // One that nobody knows is as good as none.
        assert!(matches!(shown(&[("type", word("minecraft:nothing"))]), (Value::Particle(Particle { ty: ENTITY_EFFECT, .. }), None)));
    }
}
