//! Health for mobs: damage (vanilla `LivingEntity.hurtServer` and `actuallyHurt`), armor
//! and protection, knockback, death and drops, healing, and effects.

use super::types_gen::{attr, base};
use super::drops::{self, About};
use super::{Action, Cx, Damage, Mob, MobType, OnHit, slot};
use crate::game::DamageKind;
use crate::game::ItemStack;
use crate::game::effect::{self, Effect};
use crate::game::gameevent::GameEvent;
use crate::game::loot;
use crate::game::sim::plugin_fights::rest_of;

/// A sound made by a mob, heard by players near it. `bedrock` is the Bedrock level sound
/// event name ("hurt", "ambient"...), played with the mob's identifier.
pub fn mob_sound(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
    if m.silent || (java.is_empty() && bedrock.is_empty()) {
        return;
    }
    cx.push(Action::Sound { java, bedrock, pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: Some((m.ty, m.is_baby())), block: 0 });
}

/// `Level.playSound(null, mob, ..)`: a sound that goes along with the mob on Java clients, and that
/// one who is told to be silent makes as well.
pub fn sound_along(m: &Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str, volume: f32, pitch: f32) {
    cx.push(Action::SoundFrom { id: m.id, java, bedrock, pos: m.pos, volume, pitch, source: 6, mob: Some((m.ty, m.is_baby())), except: None });
}

/// A sound a plugin gave its mob, by its full id; "" is silence.
pub fn own_sound(m: &mut Mob, cx: &mut Cx, id: &'static str) {
    if m.silent || id.is_empty() {
        return;
    }
    let (volume, pitch) = (m.b.sound_volume(m), voice_pitch(m));
    cx.push(Action::Sound { java: id, bedrock: "", pos: m.pos, volume, pitch, source: m.b.sound_source(m), mob: None, block: 0 });
}

/// `LivingEntity.makeSound`: a mob's sound at its own volume and voice pitch.
pub fn make_sound(m: &mut Mob, cx: &mut Cx, java: &'static str, bedrock: &'static str) {
    let (v, p) = (m.b.sound_volume(m), voice_pitch(m));
    mob_sound(m, cx, java, bedrock, v, p);
}

/// Vanilla `getVoicePitch` (types may override it).
pub fn voice_pitch(m: &mut Mob) -> f32 {
    let b = m.b;
    b.voice_pitch(m)
}

/// The `LivingEntity.getVoicePitch` most types use.
pub fn default_voice_pitch(m: &mut Mob) -> f32 {
    let base = if m.is_baby() { 1.5 } else { 1.0 };
    (m.rng.float() - m.rng.float()) * 0.2 + base
}

/// Frost Walker on the boots: immune to magma blocks.
pub fn frost_walker(m: &Mob) -> bool {
    m.equipment[slot::FEET].enchantment("frost_walker") > 0
}

/// `isInvulnerableTo`.
pub fn invulnerable_to(m: &Mob, cx: &Cx, d: &Damage) -> bool {
    let kind = d.kind;
    // (`isCreativePlayer`.)
    let creative = || cx.doer(d).is_some_and(|e| e.player && e.has(super::scene::Ent::CREATIVE));
    m.removed
        || (m.is_invulnerable() && !kind.bypasses_invulnerability() && !creative())
        || (kind.is_fire() && m.fire_immune())
        || (kind.is_fall() && m.tagged("fall_damage_immune"))
        || (kind.burns_from_stepping() && !kind.bypasses_invulnerability() && frost_walker(m))
        || cx.guard.as_ref().is_some_and(|g| g.immune)
        || m.b.immune_to(m, kind)
}

/// `isInvulnerableTo` for a whole damage source: the type's own answer when it has one.
pub fn invulnerable_to_source(m: &Mob, cx: &Cx, d: &Damage) -> bool {
    m.b.invulnerable_to(m, cx, d).unwrap_or_else(|| invulnerable_to(m, cx, d))
}

/// Where the damage came from, for knockback (`DamageSource.getSourcePosition`).
fn source_pos(cx: &Cx, d: &Damage) -> Option<[f64; 3]> {
    d.pos.or_else(|| d.direct.and_then(|id| cx.scene.get(id)).map(|e| e.pos))
}

/// Vanilla `LivingEntity.hurtServer`. Returns whether the mob was hurt.
pub fn hurt(m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
    // Damage a mob takes in its own tick (falls, fire, lava, drowning) goes to the
    // simulation when a plugin listens, which asks the plugin before it lands.
    // So does damage to a mob that wears enchantments of a data pack, whose effects ask about
    // the world.
    let ask = cx.ask_damage || cx.guard.is_none() && crate::game::enchant_fx::any() && m.equipment.iter().any(crate::game::enchant_fx::has_any);
    if ask && d.kind != DamageKind::Kill && m.t.has(MobType::LIVING) && !m.removed {
        cx.push(Action::Hurt { target: m.id, amount, damage: d, knockback: None, event_only: false, on_hit: OnHit::default() });
        return false;
    }
    if d.kind == DamageKind::Kill && !m.removed && m.b.kill(m, cx) {
        return true;
    }
    if m.ty == super::types_gen::id::ARMOR_STAND || m.t.is_a(base::BLOCKATTACHEDENTITY) {
        // Wardens blame whoever broke it.
        m.last_damage = Some(d);
        m.last_damage_tick = cx.tick;
    }
    if !m.t.has(MobType::LIVING) {
        let hurt = m.b.hurt_non_living(m, cx, d, amount);
        if d.kind == DamageKind::Kill {
            // `Entity.kill`: anything that isn't living is simply removed.
            m.removed = true;
            cx.push(Action::GameEvent { event: GameEvent::EntityDie, pos: m.pos, by: Some(m.id), state: None });
            return true;
        }
        return hurt;
    }
    super::kinds::raider::hurt(m, cx);
    if let Some(r) = m.b.hurt_server(m, cx, d, amount) {
        return r;
    }
    living_hurt(m, cx, d, amount)
}

/// `hurt` for what the mob's own base tick did to it and the simulation had to be asked about: the
/// tick has counted down by now, so this harm is a tick old already.
pub fn hurt_late(m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
    let (shown, alive) = (m.hurt_time, m.alive());
    m.invulnerable_time += 1;
    let hit = hurt(m, cx, d, amount);
    m.invulnerable_time -= 1;
    if m.hurt_time > shown {
        m.hurt_time -= 1;
    }
    if alive && m.health <= 0.0 && !m.removed && !m.b.tick_death(m, cx) {
        tick_death(m, cx);
    }
    hit
}

/// A thrown potion's splash hurting a mob (water on water-sensitive mobs, instant damage):
/// like `hurt`, but the type may look at the bottle first (`Enderman.hurtWithCleanWater`).
pub fn hurt_by_potion(m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32, water: bool) -> bool {
    if m.removed {
        return false;
    }
    m.b.potion_hurt(m, cx, d, amount, water)
}

/// `playSecondaryHurtSound`: thorns are heard beside the cry, whoever they prick.
fn thorns_sound(m: &Mob, cx: &mut Cx, kind: DamageKind) {
    if kind == DamageKind::Thorns && !m.silent {
        const HOSTILE: u8 = 5;
        cx.push(Action::Sound { java: "enchant.thorns.hit", bedrock: "", pos: m.pos, volume: 1.0, pitch: 1.0, source: HOSTILE, mob: Some((m.ty, m.is_baby())), block: 0 });
    }
}

/// `LivingEntity.hurtServer` itself, under any type override.
pub fn living_hurt(m: &mut Mob, cx: &mut Cx, d: Damage, amount: f32) -> bool {
    if invulnerable_to_source(m, cx, &d) || m.health <= 0.0 || m.dead {
        return false;
    }
    if d.kind.is_fire() && m.has_effect(effect::FIRE_RESISTANCE) {
        return false;
    }
    let Some(mut dmg) = m.b.on_hurt(m, cx, &d, amount) else {
        return false;
    };
    super::sleep::wake(m, cx);
    m.no_action_time = 0;
    if dmg < 0.0 {
        dmg = 0.0;
    }
    let dealt = dmg;
    if d.kind.is_freezing() && m.tagged("freeze_hurts_extra_types") {
        dmg *= 5.0;
    }
    if d.kind.damages_helmet() && !m.equipment[slot::HEAD].is_empty() {
        dmg *= 0.75; // (a mob's helmet stays as it is: `hurtHelmet` is for players)
    }
    if !dmg.is_finite() {
        dmg = f32::MAX;
    }
    let full;
    let rest = rest_of(m) as i32;
    if m.invulnerable_time > 10 && rest > 0 && !d.kind.bypasses_cooldown() {
        if dmg <= m.last_hurt {
            return false;
        }
        actually_hurt(m, cx, &d, dmg - m.last_hurt);
        m.b.took_damage(m, cx, &d);
        m.last_hurt = dmg;
        full = false;
    } else {
        m.last_hurt = dmg;
        m.invulnerable_time = 10 + rest;
        actually_hurt(m, cx, &d, dmg);
        m.b.took_damage(m, cx, &d);
        m.hurt_duration = 10;
        m.hurt_time = 10;
        full = true;
    }
    if let Some((a, uuid, player)) = blame(m, cx, &d) {
        m.b.hurt_by(m, cx, a, uuid, player);
    }
    if full {
        cx.push(Action::Hurt { target: m.id, amount: 0.0, damage: d, knockback: None, event_only: true, on_hit: OnHit::default() });
        if !d.kind.no_impact() {
            m.tracker.sync_velocity = true; // `markHurt`
        }
        if !d.kind.no_knockback() {
            default_knockback(m, cx, &d, dmg);
        }
    }
    if m.health <= 0.0 && cx.ask_dying && d.kind != DamageKind::Kill {
        cx.push(Action::LastBreath { id: m.id, damage: d, full });
    } else {
        dies_or_cries(m, cx, d, full, true);
    }
    m.last_damage = Some(d);
    m.last_damage_tick = cx.tick;
    m.b.after_hurt(m, cx, &d, dmg);
    if !m.effects.is_empty() {
        let (pos, height, yaw, pitch) = (m.pos, m.height() as f32, m.yaw, m.pitch);
        let rng = &mut m.rng;
        let out = crate::game::sim::effect_ends::infested(&m.effects, pos, height, yaw, pitch, &mut || rng.float());
        if !out.is_empty() {
            cx.push(Action::Infested(out.into_iter().map(|m| super::Spawned(Box::new(m))).collect()));
        }
    }
    if cx.doer(&d).is_some_and(|e| e.player) {
        cx.push(Action::Harmed { id: m.id, damage: d, dealt, taken: dmg });
    }
    if crate::game::sim::enchant_effects::pricks(m, &d) {
        cx.push(Action::Struck { id: m.id, damage: d });
    }
    true
}

/// What comes of harm: a mob without health is saved by its totem (unless not even that helps:
/// `totem`) or dies, any other cries out. `full`: the harm counted in full, so that it is heard.
pub fn dies_or_cries(m: &mut Mob, cx: &mut Cx, d: Damage, full: bool, totem: bool) {
    if m.health <= 0.0 {
        if !(totem && try_totem(m, cx, d.kind)) {
            if full {
                match m.told_death() {
                    Some(sound) => own_sound(m, cx, sound),
                    None => {
                        let (j, b) = m.b.death_sound(m);
                        let (v, p) = (m.b.sound_volume(m), voice_pitch(m));
                        mob_sound(m, cx, j, b, v, p);
                    }
                }
                thorns_sound(m, cx, d.kind);
            }
            die(m, cx, d);
        }
    } else if full {
        m.ambient_sound_time = -m.b.ambient_sound_interval(m);
        match m.told_hurt() {
            _ if d.kind.no_hurt_sound() => {}
            Some(sound) => own_sound(m, cx, sound),
            None => {
                let (j, b) = m.b.hurt_sound(m, &d);
                let (v, p) = (m.b.sound_volume(m), voice_pitch(m));
                mob_sound(m, cx, j, b, v, p);
            }
        }
        thorns_sound(m, cx, d.kind);
    }
}

/// `resolveMobResponsibleForDamage` and `resolvePlayerResponsibleForDamage`: the mob
/// remembers who hurt it (returned if it may be angry about it: id, UUID, whether a player).
pub fn blame(m: &mut Mob, cx: &Cx, d: &Damage) -> Option<(i32, uuid::Uuid, bool)> {
    let a = d.attacker?;
    let e = cx.doer(d)?;
    let mut hurt_by = None;
    if e.living() && !d.kind.no_anger() && !(d.kind == DamageKind::WindCharge && m.tagged("no_anger_from_wind_charge")) {
        m.last_hurt_by_mob = Some(a);
        m.last_hurt_by_uuid = Some(e.uuid);
        m.last_hurt_by_mob_time = m.age;
        hurt_by = Some((a, e.uuid, e.player));
    }
    if e.player {
        m.last_hurt_by_player = Some((a, e.uuid));
        m.last_hurt_by_player_time = 100;
    } else if e.ty == super::types_gen::id::WOLF && e.has(super::scene::Ent::TAME) {
        // (Its owner may be anywhere, and be nobody.)
        m.last_hurt_by_player = e.owner.map(|u| (cx.scene.player_by_uuid(u).map_or(0, |p| p.id), u));
        m.last_hurt_by_player_time = if e.owner.is_some() { 100 } else { 0 };
    }
    hurt_by
}

/// `actuallyHurt`: armor, resistance, protection, absorption, then health.
fn actually_hurt(m: &mut Mob, cx: &mut Cx, d: &Damage, mut dmg: f32) {
    let b = m.b;
    if b.absorb_hurt(m, cx, d, dmg) {
        return;
    }
    // Animal.actuallyHurt
    if m.t.is_a(base::ANIMAL) {
        m.in_love = 0;
    }
    if invulnerable_to_source(m, cx, d) {
        return;
    }
    if !d.kind.bypasses_armor() {
        hurt_armor(m, cx, d.kind, dmg);
        let armor = m.attr(attr::ARMOR).floor() as f32;
        let tough = m.attr(attr::ARMOR_TOUGHNESS) as f32;
        let t = 2.0 + tough / 4.0;
        let real = (armor - dmg / t).clamp(armor * 0.2, 20.0);
        let share = match &cx.guard {
            Some(g) => g.armor(real / 25.0, &mut || m.rng.float()),
            None => real / 25.0,
        };
        dmg *= 1.0 - (share - 0.15 * d.breach as f32).clamp(0.0, 1.0);
    }
    if !d.kind.bypasses_effects() {
        if let Some(r) = m.effect(effect::RESISTANCE) {
            if !d.kind.bypasses_resistance() {
                let v = (r.amplifier as i32 + 1) * 5;
                let before = dmg;
                dmg = (dmg * (25 - v) as f32 / 25.0).max(0.0);
                dealt_stat(cx, d, crate::game::stats::custom::DAMAGE_DEALT_RESISTED, before - dmg);
            }
        }
        if dmg > 0.0 && !d.kind.bypasses_enchantments() {
            let epf = cx.guard.as_ref().and_then(|g| g.protection).unwrap_or_else(|| protection(m, d.kind));
            if epf > 0.0 {
                dmg *= 1.0 - epf.clamp(0.0, 20.0) / 25.0;
            }
        }
    }
    dmg = b.magic_absorb(m, d, dmg);
    let before = dmg;
    dmg = (dmg - m.absorption).max(0.0);
    set_absorption(m, m.absorption - (before - dmg));
    dealt_stat(cx, d, crate::game::stats::custom::DAMAGE_DEALT_ABSORBED, before - dmg);
    if dmg != 0.0 {
        cx.push(Action::Damaged { id: m.id, damage: *d, amount: dmg, fall: m.fall_distance as f32, in_water: m.in_water() });
        m.set_health(m.health - dmg);
        set_absorption(m, m.absorption - dmg);
        cx.push(Action::GameEvent { event: crate::game::gameevent::GameEvent::EntityDamage, pos: m.pos, by: Some(m.id), state: None });
    }
}

/// The part of a player's damage a mob's Resistance or absorption took, for the player's
/// statistics (in tenths of a point, as vanilla counts damage).
fn dealt_stat(cx: &mut Cx, d: &Damage, which: u32, amount: f32) {
    if amount > 0.0 && amount < 3.4028235e37 {
        if let Some(player) = cx.doer(d).filter(|e| e.player).map(|e| e.id) {
            cx.push(Action::Stat { player, stat: crate::game::stats::Stat::custom(which), n: (amount * 10.0).round() as i32 });
        }
    }
}

/// `setAbsorptionAmount`: never more than its attribute allows.
pub fn set_absorption(m: &mut Mob, a: f32) {
    m.absorption = a.clamp(0.0, m.attr(attr::MAX_ABSORPTION) as f32);
}

/// Enchantment protection factor of worn armor against a damage type.
fn protection(m: &Mob, kind: DamageKind) -> f32 {
    [slot::FEET, slot::LEGS, slot::CHEST, slot::HEAD, slot::BODY].iter().map(|&s| protection_points(&m.equipment[s], kind)).sum::<u32>() as f32
}

/// The `damage_protection` of vanilla's enchantments on one piece of armour.
pub fn protection_points(st: &ItemStack, kind: DamageKind) -> u32 {
    if st.is_empty() || st.component("enchantments").is_none() || kind.bypasses_invulnerability() {
        return 0;
    }
    let mut epf = st.enchantment("protection") as u32;
    if kind.is_fire() {
        epf += 2 * st.enchantment("fire_protection") as u32;
    }
    if kind.is_explosion() {
        epf += 2 * st.enchantment("blast_protection") as u32;
    }
    if kind.is_projectile() {
        epf += 2 * st.enchantment("projectile_protection") as u32;
    }
    if kind.is_fall() {
        epf += 3 * st.enchantment("feather_falling") as u32;
    }
    epf
}

/// `hurtArmor`: of all mobs, only what a horse or a wolf wears on its body wears down (by a
/// quarter of the damage, at least 1). Zombies keep their armour as new.
fn hurt_armor(m: &mut Mob, cx: &mut Cx, kind: DamageKind, dmg: f32) {
    if dmg > 0.0 && matches!(m.t.name, "horse" | "wolf") && crate::game::sim::enchant_fx::wears_when_hurt(&m.equipment[slot::BODY], kind) {
        damage_item(m, cx, slot::BODY, ((dmg / 4.0) as i32).max(1));
    }
}

/// `ItemStack.hurtAndBreak` for a mob's equipment.
pub fn damage_item(m: &mut Mob, cx: &mut Cx, s: usize, amount: i32) {
    let mut st = m.equipment[s].clone();
    let n = crate::game::sim::enchant_fx::wear(&st, amount, &mut || m.rng.float());
    if n == 0 {
        return;
    }
    let d = (st.damage() as i32 + n).max(0) as u16;
    if d >= st.max_damage() {
        m.set_item(s, ItemStack::EMPTY);
        cx.push(Action::EntityEvent { id: m.id, event: break_event(s) });
        refresh_equipment(m);
    } else {
        st.set_damage(d);
        m.set_item(s, st);
    }
}

/// Entity event for an item breaking in a slot (`entityEventForEquipmentBreak`).
pub fn break_event(s: usize) -> u8 {
    match s {
        slot::MAINHAND => 47,
        slot::OFFHAND => 48,
        slot::HEAD => 49,
        slot::CHEST => 50,
        slot::LEGS => 51,
        slot::FEET => 52,
        slot::BODY => 65,
        _ => 68,
    }
}

/// Who knocks a mob back and how hard they hit, for the ones that fly off by where they
/// were hit (sulfur cubes with a block inside).
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    /// The attacker's feet and eyes, and which way it looks.
    pub feet: [f64; 3],
    pub eyes: [f64; 3],
    pub look: [f64; 3],
    pub damage: f32,
    /// `comesFromEffect`: a push on top of the hit's own (a sprint, the Knockback
    /// enchantment).
    pub effect: bool,
}

impl Blow {
    pub fn by(e: &super::scene::Ent, damage: f32, effect: bool) -> Blow {
        Blow { feet: e.pos, eyes: e.eye(), look: super::motion::view_vector(e.pitch, e.yaw), damage, effect }
    }
    /// The blow of an attacker that is still around.
    pub fn of(cx: &Cx, attacker: Option<i32>, damage: f32, effect: bool) -> Option<Blow> {
        attacker.and_then(|a| cx.scene.get(a)).map(|e| Blow::by(e, damage, effect))
    }
}

/// How hard an ordinary blow throws (a `float` in vanilla).
pub const KNOCKBACK: f64 = 0.4f32 as f64;

/// `LivingEntity.dealDefaultKnockback`: the push every hit gives, away from its source.
pub fn default_knockback(m: &mut Mob, cx: &Cx, d: &Damage, amount: f32) {
    let (mut xd, mut zd) = (0.0, 0.0);
    if let Some(p) = source_pos(cx, d) {
        xd = p[0] - m.pos[0];
        zd = p[2] - m.pos[2];
    }
    knockback(m, KNOCKBACK, xd, zd, Blow::of(cx, d.attacker, amount, false));
}

/// `LivingEntity.knockback`, dealt by `blow` when someone is to blame for it.
pub fn knockback(m: &mut Mob, power: f64, mut xd: f64, mut zd: f64, blow: Option<Blow>) {
    let b = m.b;
    if !b.takes_knockback(m) || blow.is_some_and(|by| b.knocked(m, power, xd, zd, &by)) {
        return;
    }
    let power = power * (1.0 - m.attr(attr::KNOCKBACK_RESISTANCE));
    if power <= 0.0 {
        return;
    }
    m.mark_moved();
    while xd * xd + zd * zd < 1.0e-5_f32 as f64 {
        xd = (m.rng.double() - m.rng.double()) * 0.01;
        zd = (m.rng.double() - m.rng.double()) * 0.01;
    }
    let l = (xd * xd + zd * zd).sqrt();
    let (kx, kz) = (xd / l * power, zd / l * power);
    let v = m.vel;
    m.vel = [v[0] / 2.0 - kx, if m.on_ground { (0.4f64).min(v[1] / 2.0 + power) } else { v[1] }, v[2] / 2.0 - kz];
}

/// A totem of undying in either hand saves the mob (`checkTotemDeathProtection`), but not from
/// `/kill` and the void.
fn try_totem(m: &mut Mob, cx: &mut Cx, kind: DamageKind) -> bool {
    if kind.bypasses_invulnerability() {
        return false;
    }
    let Some(s) = totem(m) else { return false };
    let Some(effects) = effect::death_protection(&m.equipment[s]) else { return false };
    let mut st = m.equipment[s].clone();
    st.shrink(1);
    m.set_item(s, st);
    m.set_health(1.0);
    super::consume::run_effects(m, cx, effects);
    cx.push(Action::EntityEvent { id: m.id, event: 35 });
    true
}

/// The hand with a totem of undying (or whatever else has `death_protection`).
pub fn totem(m: &Mob) -> Option<usize> {
    [slot::MAINHAND, slot::OFFHAND].into_iter().find(|&s| effect::death_protection(&m.equipment[s]).is_some())
}

/// `LivingEntity.die`: drops, experience, the death animation.
pub fn die(m: &mut Mob, cx: &mut Cx, d: Damage) {
    if m.removed || m.dead {
        return;
    }
    super::sleep::wake(m, cx);
    let b = m.b;
    b.handle_killing_blow(m, cx);
    m.b.on_death(m, cx, &d);
    super::kinds::raider::die(m, cx, &d);
    // Zombie.killedEntity: a villager a zombie kills may turn instead of dying.
    if super::kinds::zombie_villager::infect(m, cx, &d) {
        return;
    }
    drop_all_loot(m, cx, &d);
    // Creeper.killedEntity: what a charged creeper blows up drops its head (once per
    // creeper: the first victim whose table gives something).
    if let Some(k) = d.attacker.and_then(|k| cx.scene.get(k)).filter(|k| k.has(super::scene::Ent::CHARGED)) {
        if cx.mob_drops {
            let creeper = k.id;
            let seed = m.death_loot.as_ref().map_or(0, |l| l.1);
            drops::roll(m, cx, "charged_creeper/root", About::Death { damage: d, killer: None, seed }, move |m, cx, items| {
                if !items.is_empty() {
                    cx.push(Action::ChargedKill { creeper, pos: m.pos, items });
                }
            });
        }
    }
    // A kill that is put down to a wither, and to no player (`getKillCredit`), grows a wither
    // rose (`createWitherRose`).
    if let Some(k) = m.last_hurt_by_mob.filter(|_| m.last_hurt_by_player.is_none()).and_then(|k| cx.scene.get(k)) {
        if k.ty == super::types_gen::id::WITHER {
            cx.push(Action::WitherRose { pos: m.pos, by: k.id });
        }
    }
    falls_dead(m, cx);
}

/// What players see of a mob's death.
pub fn falls_dead(m: &mut Mob, cx: &mut Cx) {
    cx.push(Action::EntityEvent { id: m.id, event: 3 });
    m.set_pose(super::data::pose::DYING);
}

/// `dropAllDeathLoot`: loot table, equipment, experience.
fn drop_all_loot(m: &mut Mob, cx: &mut Cx, d: &Damage) {
    cx.push(Action::Dying { id: m.id });
    let by_player = m.last_hurt_by_player_time > 0;
    let looting = cx.doer(d).map_or(0, |e| e.looting);
    if m.b.drops_loot(m) && cx.mob_drops {
        if let Some(table) = m.loot_table().map(str::to_string) {
            let killer = m.last_hurt_by_player.filter(|_| by_player).map(|p| p.1);
            let seed = m.death_loot.as_ref().map_or(0, |l| l.1);
            drops::drop(m, cx, &table, About::Death { damage: *d, killer, seed });
        }
        // `Mob.dropFromLootTable`: once.
        m.death_loot = m.death_loot.take().filter(|l| l.1 != 0).map(|l| Box::new((None, l.1)));
        m.b.drop_custom_loot(m, cx, d, by_player, looting);
        // Looting works on this for players alone (and by the tables in `cx.guard`, on a
        // weapon that has enchantments of a data pack).
        let player = cx.doer(d).is_some_and(|e| e.player);
        let counts = player && !cx.guard.as_ref().is_some_and(|g| g.weapon);
        drop_equipment(m, cx, by_player, if counts { looting } else { 0 });
    }
    let b = m.b;
    b.drop_belongings(m, cx);
    // The death is heard (`GameEvent.ENTITY_DIE`): a sculk catalyst nearby takes the
    // experience, whoever did the killing; else it drops when a player had a hand in it.
    let xp = match m.told_experience() {
        Some(xp) => xp,
        None if m.b.drops_experience(m) => m.b.xp_reward(m, cx),
        None => 0,
    };
    cx.push(Action::Died { id: m.id, pos: m.pos, xp, drop: by_player && cx.mob_drops });
}

/// A dying mob as its loot table sees it: what it rides, and for a raider whether there is a
/// raid.
pub fn loot_view(m: &Mob, vehicle: Option<u16>, raided: bool) -> loot::This {
    let mut this = loot::This {
        on_fire: m.on_fire(),
        baby: m.is_baby(),
        entity_type: Some(m.ty),
        vehicle,
        raider: m.raider.is_some().then(|| (raided, super::kinds::raider::is_captain(m))),
        ..Default::default()
    };
    m.b.loot_this(m, &mut this);
    this
}

/// What the loot table can ask about who killed it (or the arrow that did).
pub fn attacker_view(e: &super::scene::Ent) -> loot::This {
    use super::scene::Ent;
    let mainhand = (e.hands[0] != 0).then(|| {
        let mut st = ItemStack::new(e.hands[0], 1);
        let enchants = [("looting", e.looting as i32), ("fire_aspect", e.has(Ent::SMELTS_LOOT) as i32)];
        let list: Vec<_> = enchants.iter().filter(|(_, l)| *l > 0).filter_map(|(k, l)| Some((crate::game::enchant::by_key(k)?.id, *l))).collect();
        crate::game::enchant::write(&mut st, "enchantments", &list);
        st
    });
    loot::This {
        on_fire: e.has(Ent::ON_FIRE),
        baby: e.has(Ent::BABY),
        entity_type: Some(e.ty),
        components: super::kinds::frog::loot_components(e),
        mainhand,
        ..Default::default()
    }
}

/// `Mob.dropCustomDeathLoot`'s equipment part.
fn drop_equipment(m: &mut Mob, cx: &mut Cx, by_player: bool, looting: u8) {
    for s in 0..slot::COUNT {
        let st = m.equipment[s].clone();
        let mut chance = m.drop_chances[s];
        if chance == 0.0 || st.is_empty() {
            continue;
        }
        let preserve = chance > 1.0;
        chance += 0.01 * looting as f32;
        if let Some(g) = &cx.guard {
            chance = g.drop_chance(chance, &mut || m.rng.float());
        }
        if crate::game::enchant_fx::prevents_drop(&st) {
            continue;
        }
        if (by_player || preserve) && m.rng.float() < chance {
            let mut st = st;
            if !preserve && st.is_damageable() {
                let max = st.max_damage() as i32;
                let inner = m.rng.int((max - 3).max(1));
                let r = m.rng.int(1 + inner);
                st.set_damage((max - r).max(0) as u16);
            }
            drop_item(m, cx, st);
            m.set_item(s, ItemStack::EMPTY);
        }
    }
}

/// `spawnAtLocation`: an item dropped at the mob's feet.
pub fn drop_item(m: &Mob, cx: &mut Cx, stack: ItemStack) {
    if stack.is_empty() {
        return;
    }
    cx.push(Action::DropItem { pos: m.pos, stack, vel: None });
}

/// `triggerOnDeathMobEffects`: what the effects of a killed mob leave behind.
pub fn effects_end(m: &mut Mob, cx: &mut Cx) {
    let effects = std::mem::take(&mut m.effects);
    if !effects.is_empty() {
        let who = crate::game::sim::effect_ends::Fallen { id: m.id, pos: m.pos, size: [m.width() as f32, m.height() as f32], player: false };
        cx.push(Action::EffectsEnd(who, effects.iter().map(|e| e.id).collect()));
    }
}

/// `LivingEntity.tickDeath`: the body lies for 20 ticks, then poofs.
pub fn tick_death(m: &mut Mob, cx: &mut Cx) {
    m.death_time += 1;
    if m.death_time >= 20 && !m.removed {
        cx.push(Action::EntityEvent { id: m.id, event: 60 });
        let b = m.b;
        // (What a cube falls apart into still has its effects.)
        b.removed_dead(m, cx);
        effects_end(m, cx);
        m.removed = true;
    }
}

/// `LivingEntity.heal`.
pub fn heal(m: &mut Mob, amount: f32) {
    if m.health > 0.0 {
        m.set_health(m.health + amount);
    }
}

/// Whether an effect can be given to the mob (`canBeAffected`).
pub fn can_be_affected(m: &Mob, e: &Effect) -> bool {
    let immune = match e.id {
        effect::INFESTED => "immune_to_infested",
        effect::FREEZING => "immune_to_freezing",
        effect::OOZING => "immune_to_oozing",
        effect::REGENERATION => "immune_to_regeneration",
        effect::POISON => "immune_to_poison",
        effect::WITHER => "immune_to_wither",
        effect::WEAKNESS => "immune_to_weakness",
        _ => return m.b.can_be_affected(m, e),
    };
    if m.tagged(immune) {
        return false;
    }
    m.b.can_be_affected(m, e)
}

/// `LivingEntity.addEffect`: a new effect, or one merged into the running one. True if that
/// changed anything. Instant effects run like the others (`/effect give` and tipped arrows
/// give them a duration, and they act on every tick of it).
pub fn add_effect(m: &mut Mob, new: Effect) -> bool {
    if !can_be_affected(m, &new) {
        return false;
    }
    let (id, amplifier) = (new.id, new.amplifier);
    let running = match m.effects.iter().position(|e| e.id == id) {
        None => {
            m.effects.push(new);
            Some(amplifier)
        }
        Some(i) => m.effects[i].update(&new).then(|| m.effects[i].amplifier),
    };
    if let Some(amplifier) = running {
        m.effects_dirty = true;
        set_effect_modifier(m, id, Some(amplifier));
    }
    // `onEffectStarted`, with the new effect's level, merged or not.
    if id == effect::ABSORPTION {
        let a = m.absorption.max(4.0 * (amplifier as f32 + 1.0));
        set_absorption(m, a);
    }
    running.is_some()
}

/// A potion's effect (`PotionContents.applyToLivingEntity`): instant ones act at once.
pub fn take_potion_effect(m: &mut Mob, cx: &mut Cx, e: Effect) {
    if effect::is_instant(e.id) {
        apply_instant(m, cx, e.id, e.amplifier);
    } else {
        add_effect(m, e);
    }
}

/// Remove an effect (milk, death); true if it was there.
pub fn remove_effect(m: &mut Mob, id: u8) -> bool {
    let Some(i) = m.effects.iter().position(|e| e.id == id) else {
        return false;
    };
    m.effects.remove(i);
    effect_gone(m, id);
    true
}

/// `removeAllEffects` (milk): every effect ends; true if it had any.
pub fn remove_all_effects(m: &mut Mob) -> bool {
    if m.effects.is_empty() {
        return false;
    }
    for e in std::mem::take(&mut m.effects) {
        effect_gone(m, e.id);
    }
    true
}

/// `onEffectsRemoved`. What others see of it follows at the end of the tick
/// (`updateDirtyEffects`).
fn effect_gone(m: &mut Mob, id: u8) {
    m.effects_dirty = true;
    set_effect_modifier(m, id, None);
}

/// The attribute modifier of an effect that began, changed its level or ended (speed,
/// slowness, strength...). It is saved with the attributes, and loading an effect alone does
/// not bring it (`MobEffect.addAttributeModifiers`).
pub fn set_effect_modifier(m: &mut Mob, id: u8, amplifier: Option<u8>) {
    let Some((name, modifier, amount, op)) = effect::modifier(id) else { return };
    let Some(a) = crate::game::attribute::by_name(name).filter(|a| m.attrs.has(*a)) else { return };
    let modifier = format!("minecraft:{modifier}");
    m.attrs.touch(a);
    match amplifier {
        Some(amp) => m.attrs.set_modifier(a, modifier, amount * (amp as f64 + 1.0), op),
        None => m.attrs.remove_modifier(a, &modifier),
    }
    // `onAttributeUpdated`: what no longer fits is lost.
    let (health, absorption) = (m.max_health(), m.attr(attr::MAX_ABSORPTION) as f32);
    if a == attr::MAX_HEALTH && m.health > health {
        m.set_health(health);
    }
    if a == attr::MAX_ABSORPTION && m.absorption > absorption {
        set_absorption(m, absorption);
    }
}

/// Attribute modifiers from equipment (armor points, attack damage...).
pub fn refresh_equipment(m: &mut Mob) {
    // What Soul Speed gives comes and goes with the block it stands on (`Sim::mob_boots`), not with
    // a scratch on the boots.
    let souls = m.equipment[slot::FEET].enchantment("soul_speed") > 0;
    let kept = |id: &str| souls && id == "minecraft:enchantment.soul_speed/feet";
    let ids: Vec<(u8, String)> = m.attrs.modifiers().iter().filter(|md| md.from_equipment && !kept(&md.id)).map(|md| (md.attr, md.id.to_string())).collect();
    for (a, id) in ids {
        m.attrs.remove_modifier(a, &id);
    }
    let names = ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"];
    let kinds = [1u8, 2, 3, 4, 5, 6, 7, 8];
    for s in 0..slot::COUNT {
        let st = m.equipment[s].clone();
        crate::game::attribute::item_modifiers(&st, names[s], kinds[s], &mut |a, id, amount, op| {
            m.attrs.set_equipment_modifier(a, id, amount, op);
        });
    }
    if let Some(fx) = m.fx.clone() {
        fx.modifiers(&mut |a, id, amount, op| m.attrs.set_equipment_modifier(a, id, amount, op));
    }
}

fn apply_instant(m: &mut Mob, cx: &mut Cx, id: u8, amp: u8) {
    let undead = m.tagged("inverted_healing_and_harm");
    let heal_amount = effect::heal_amount(amp).max(0) as f32;
    let harm_amount = effect::harm_amount(amp) as f32;
    match (id, undead) {
        (effect::INSTANT_HEALTH, false) | (effect::INSTANT_DAMAGE, true) => heal(m, heal_amount),
        (effect::INSTANT_HEALTH, true) | (effect::INSTANT_DAMAGE, false) => {
            hurt(m, cx, Damage::of(DamageKind::Magic), harm_amount);
        }
        _ => {}
    }
}

/// One tick of every running effect (`tickEffects`).
pub fn tick_effects(m: &mut Mob, cx: &mut Cx) {
    if m.effects.is_empty() {
        return;
    }
    let age = m.age as i32;
    let mut i = 0;
    let mut acts: Vec<(u8, u8)> = Vec::new();
    while i < m.effects.len() {
        let e = &m.effects[i];
        let tick_count = if e.infinite() { age } else { e.duration };
        let mut keep = e.duration != 0;
        if keep && e.acts(tick_count) {
            if e.id == effect::ABSORPTION {
                keep = m.absorption > 0.0;
            } else {
                acts.push((e.id, e.amplifier));
            }
        }
        let (running, switched) = if keep { m.effects[i].count_down() } else { (false, false) };
        if !running {
            let gone = m.effects.remove(i);
            effect_gone(m, gone.id);
            continue;
        }
        if switched {
            m.effects_dirty = true;
            let e = &m.effects[i];
            set_effect_modifier(m, e.id, Some(e.amplifier));
        }
        i += 1;
    }
    for (id, amp) in acts {
        match id {
            effect::REGENERATION => {
                if m.health < m.max_health() {
                    heal(m, 1.0);
                }
            }
            effect::POISON => {
                if m.health > 1.0 {
                    hurt(m, cx, Damage::of(DamageKind::Magic), 1.0);
                }
            }
            effect::WITHER => {
                hurt(m, cx, Damage::of(DamageKind::Wither), 1.0);
            }
            effect::FREEZING => super::motion::freeze_for(m, 1),
            effect::INSTANT_HEALTH | effect::INSTANT_DAMAGE => apply_instant(m, cx, id, amp),
            _ => {}
        }
    }
}

/// Damage a mob deals to a target it attacks (`doHurtTarget`'s base damage, before the
/// target's armor): the attack damage attribute plus weapon enchantments.
pub fn attack_damage(m: &Mob, target_ty: u16) -> f32 {
    let mut d = m.attr(attr::ATTACK_DAMAGE) as f32;
    let w = &m.equipment[slot::MAINHAND];
    if !w.is_empty() {
        let sharp = w.enchantment("sharpness");
        if sharp > 0 {
            d += 0.5 * sharp as f32 + 0.5;
        }
        let smite = w.enchantment("smite");
        if smite > 0 && super::types::is(target_ty, "sensitive_to_smite") {
            d += 2.5 * smite as f32;
        }
        let bane = w.enchantment("bane_of_arthropods");
        if bane > 0 && super::types::is(target_ty, "sensitive_to_bane_of_arthropods") {
            d += 2.5 * bane as f32;
        }
    }
    d
}

/// `Mob.doHurtTarget`: hit the target with the mob's attack damage, knockback and fire
/// aspect. The hit lands when actions are applied.
pub fn do_hurt_target(m: &mut Mob, cx: &mut Cx, target: i32) {
    do_hurt_target_then(m, cx, target, OnHit::default());
}

/// `Mob.doHurtTarget` with a type's extra effects of a landed hit (zombies set targets on
/// fire, husks give hunger).
pub fn do_hurt_target_then(m: &mut Mob, cx: &mut Cx, target: i32, on_hit: OnHit) {
    let Some(t) = cx.scene.get(target) else {
        return;
    };
    let dmg = attack_damage(m, t.ty);
    hit_for(m, cx, target, dmg, on_hit);
}

/// Hit the target for so much damage, with the knockback and fire aspect of the mob and of what
/// it holds.
pub fn hit_for(m: &mut Mob, cx: &mut Cx, target: i32, dmg: f32, mut on_hit: OnHit) {
    let mut kb = m.attr(attr::ATTACK_KNOCKBACK) as f32;
    let w = m.equipment[slot::MAINHAND].clone();
    kb += w.enchantment("knockback") as f32;
    let kind = w.blow_kind(None, if m.b.aggro_attack(m) { DamageKind::MobAttack } else { DamageKind::MobAttackNoAggro });
    let knockback = if kb > 0.0 { Some((kb as f64 * 0.5, sin(m.yaw * super::DEG) as f64, -cos(m.yaw * super::DEG) as f64)) } else { None };
    let fire = w.enchantment("fire_aspect");
    if fire > 0 {
        on_hit.ignite = on_hit.ignite.max(80 * fire as i32);
    }
    on_hit.weapon = true;
    cx.push(Action::Hurt {
        target,
        amount: dmg,
        damage: Damage { kind, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
        knockback,
        event_only: false,
        on_hit,
    });
    if kb > 0.0 {
        m.vel[0] *= 0.6;
        m.vel[2] *= 0.6;
    }
    m.last_hurt_mob = Some(target);
    m.last_hurt_mob_time = m.age;
}

use super::{cos, sin};
