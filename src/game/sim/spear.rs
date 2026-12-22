//! Spears: the jab (`PiercingWeapon`), which hits everything along a line two to four and a
//! half blocks from the eyes; the charge (`KineticWeapon`), a lowered spear that hits what
//! its carrier runs into, harder the faster they meet; and the Lunge enchantment.
//!
//! Java's client asks for a jab (`ServerboundPlayerActionPacket.Action.STAB`) and the server
//! finds what it hits. Bedrock's sends an item use "as attack" and an attack for each thing
//! hit; Mojang's server believes the attacks and answers the item use with the miss sound
//! and the lunge. Here the item use is a Java jab for both, and an attack that comes with it
//! counts for a target the jab did not find.

use super::melee::enchant_bonus;
use super::projectile::{clip_aabb, clip_blocks};
use super::*;
use crate::game::attribute as attr;
use crate::game::combat::{self, Flavor};
use crate::game::mob::Mob;
use crate::game::mob::types::{self, MobType};
use crate::game::mob::types_gen::id as ty;

/// `AttackRange` of every spear: nearest, farthest, farthest in creative, the margin around
/// a target's box.
const MIN_RANGE: f64 = 2.0;
const MAX_RANGE: f64 = 4.5;
const MAX_RANGE_CREATIVE: f64 = 6.5;
const MARGIN: f64 = 0.125;
/// How long after a charge touched something it can touch it again.
const CONTACT_COOLDOWN: u64 = 10;
/// Ticks a jab may come before the weapon has recharged (`handlePlayerAction`).
const EARLY: u32 = 5;

/// What a spear's charge does by its material (`Item.Properties.spear`). Times in ticks from
/// when it is lowered, speeds in blocks a second along the view.
struct Kinetic {
    multiplier: f64,
    delay: u64,
    /// Until when and from which speed of the carrier it throws riders off.
    dismount: (u64, f64),
    /// The same for the push.
    knockback: (u64, f64),
    /// Until when and from which speed of the two towards each other it hurts.
    damage: (u64, f64),
}

const fn kinetic(multiplier: f64, delay: u64, dismount: (u64, f64), knockback: u64, damage: u64) -> Kinetic {
    Kinetic { multiplier, delay, dismount, knockback: (knockback, 5.1), damage: (damage, 4.6) }
}

fn kinetic_of(item: &str) -> Option<Kinetic> {
    Some(match item {
        "wooden_spear" => kinetic(0.7, 15, (100, 14.0), 200, 300),
        "stone_spear" => kinetic(0.82, 14, (90, 13.0), 180, 275),
        "copper_spear" => kinetic(0.82, 13, (80, 12.0), 165, 250),
        "iron_spear" => kinetic(0.95, 12, (50, 11.0), 135, 225),
        "golden_spear" => kinetic(0.7, 14, (70, 13.0), 170, 275),
        "diamond_spear" => kinetic(1.075, 10, (60, 10.0), 130, 200),
        "netherite_spear" => kinetic(1.2, 8, (50, 9.0), 110, 175),
        _ => return None,
    })
}

/// (use, hit, attack) for Java, (use, hit, miss) for Bedrock.
fn sounds_of(item: &str) -> ([&'static str; 3], [&'static str; 3]) {
    let java = match item {
        "wooden_spear" => ["item.spear_wood.use", "item.spear_wood.hit", "item.spear_wood.attack"],
        _ => ["item.spear.use", "item.spear.hit", "item.spear.attack"],
    };
    let bedrock = match item {
        "wooden_spear" => ["item.wooden_spear.use", "item.wooden_spear.attack_hit", "item.wooden_spear.attack_miss"],
        "stone_spear" => ["item.stone_spear.use", "item.stone_spear.attack_hit", "item.stone_spear.attack_miss"],
        "copper_spear" => ["item.copper_spear.use", "item.copper_spear.attack_hit", "item.copper_spear.attack_miss"],
        "golden_spear" => ["item.golden_spear.use", "item.golden_spear.attack_hit", "item.golden_spear.attack_miss"],
        "diamond_spear" => ["item.diamond_spear.use", "item.diamond_spear.attack_hit", "item.diamond_spear.attack_miss"],
        "netherite_spear" => ["item.netherite_spear.use", "item.netherite_spear.attack_hit", "item.netherite_spear.attack_miss"],
        _ => ["item.iron_spear.use", "item.iron_spear.attack_hit", "item.iron_spear.attack_miss"],
    };
    (java, bedrock)
}

pub(super) fn is_spear(item: &str) -> bool {
    item.ends_with("_spear")
}

/// What a player's spear is doing.
#[derive(Default)]
pub(crate) struct SpearState {
    jab: Option<Jab>,
    /// What the running charge touched, and when (`recentKineticEnemies`).
    touched: Vec<(i32, u64)>,
    /// Where the vehicle was a tick ago.
    vehicle_at: Option<(i32, [f64; 3])>,
}

/// A jab, kept for the tick after it: Bedrock's client tells of one in several packets.
struct Jab {
    tick: u64,
    scale: f32,
    hit: Vec<i32>,
    lunged: bool,
}

/// What one stab does to its target (`Player.stabAttack`).
struct Stab {
    /// The hand the spear is in.
    hand: u8,
    /// Damage before the target's own weaknesses.
    damage: f32,
    /// How far the weapon has recharged; the enchantments count that much.
    scale: f32,
    hurts: bool,
    pushes: bool,
    dismounts: bool,
    charge: bool,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Sim {
    /// A Bedrock player's attack on `target`, or a Java player's, with a spear in hand.
    /// False when it is no spear, for the ordinary attack to go on.
    pub(super) fn spear_attack(&mut self, id: i32, target: i32) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let item = p.inv.held().info().name;
        if !is_spear(item) || self.eng.spin_attack.is_some() {
            return false;
        }
        // `handleAttack`: Java's spears only hit by jabs.
        if p.snap.edition == Edition::Java {
            return true;
        }
        let Some((scale, fresh)) = self.jab_begin(id) else { return true };
        let jabbed = |s: &Sim| s.players.get(&id).and_then(|p| p.spear.jab.as_ref()).is_some_and(|j| j.hit.contains(&target));
        let Some(t) = self.target_of(target) else { return true };
        let Some(p) = self.players.get(&id) else { return true };
        let max = if p.gamemode == 1 { MAX_RANGE_CREATIVE } else { MAX_RANGE } + self.s.combat.reach_buffer;
        if jabbed(self) || super::melee::distance_to_box(p.eye(), &t.bb) >= max || !self.can_stab(id, target) {
            return true;
        }
        let stab = self.jab_stab(id, scale);
        if self.stab(id, target, &stab) {
            let j = self.players.get_mut(&id).and_then(|p| p.spear.jab.as_mut());
            let first = j.is_some_and(|j| {
                j.hit.push(target);
                j.hit.len() == 1
            });
            if fresh || first {
                self.jab_sound(id, item, true);
            }
        }
        true
    }

    /// The jab (`PiercingWeapon.attack`).
    pub(super) fn spear_jab(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let item = p.inv.held().info().name;
        if p.dead || p.gamemode == 3 || !is_spear(item) {
            return;
        }
        let java = p.snap.edition == Edition::Java;
        let Some((scale, _)) = self.jab_begin(id) else { return };
        let stab = self.jab_stab(id, scale);
        let mut hits = Vec::new();
        for target in self.along_spear(id) {
            if !self.players.get(&id).and_then(|p| p.spear.jab.as_ref()).is_some_and(|j| j.hit.contains(&target)) && self.stab(id, target, &stab) {
                hits.push(target);
            }
        }
        let Some(j) = self.players.get_mut(&id).and_then(|p| p.spear.jab.as_mut()) else { return };
        let (heard, lunged) = (!j.hit.is_empty(), std::mem::replace(&mut j.lunged, true));
        j.hit.extend(&hits);
        if !lunged {
            self.lunge(id);
        }
        if !heard {
            self.jab_sound(id, item, !hits.is_empty());
        }
        if java {
            self.broadcast(Event::Swing { id });
        }
    }

    fn jab_sound(&self, id: i32, item: &str, hit: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let mid = [pos[0], pos[1] + 0.9, pos[2]];
        let (java, bedrock) = sounds_of(item);
        let sound = |java| Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 };
        if hit {
            self.broadcast_near(pos, 16.0, sound(java[1]));
            // The client that struck makes this one itself.
            self.broadcast_near_except(Some(id), pos, 16.0, Event::PlayerSound { id, pos: mid, name: bedrock[1] });
        } else {
            self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos: mid, name: bedrock[2] });
        }
        self.broadcast_near_except(Some(id), pos, 16.0, sound(java[2]));
    }

    /// May the player jab now, and how hard: (recharge, a new jab). Starts the recharge.
    fn jab_begin(&mut self, id: i32) -> Option<(f32, bool)> {
        let (rules, tick) = (self.s.combat, self.tick);
        let p = self.players.get_mut(&id).filter(|p| !p.dead && p.gamemode != 3)?;
        if p.snap.edition == Edition::Bedrock
            && let Some(j) = &p.spear.jab
            && tick - j.tick <= 1
        {
            return Some((j.scale, false));
        }
        let speed = p.attr(attr::ATTACK_SPEED);
        if rules.cooldown && (p.attack_ticker.saturating_add(EARLY)) as f32 / combat::recharge_ticks(speed) < 1.0 {
            return None;
        }
        let scale = combat::charge(&rules, p.attack_ticker, speed);
        p.attack_ticker = 0;
        p.melee.meter_armed = true;
        p.spear.jab = Some(Jab { tick, scale, hit: Vec::new(), lunged: false });
        Some((scale, true))
    }

    fn jab_stab(&self, id: i32, scale: f32) -> Stab {
        let p = &self.players[&id];
        let held = p.inv.held();
        let mut damage = p.attr(attr::ATTACK_DAMAGE) as f32;
        if self.s.combat.damage == Flavor::Bedrock && held.component("attribute_modifiers").is_none() {
            let info = held.info();
            damage += combat::bedrock_attack_damage(info.name).map_or(0.0, |b| b - (1.0 + info.attack_damage));
        }
        let damage = damage * (0.2 + scale * scale * 0.8);
        Stab { hand: 0, damage, scale, hurts: true, pushes: true, dismounts: false, charge: false }
    }

    /// `PiercingWeapon.canHitEntity`, for what can be hit at all.
    fn can_stab(&self, id: i32, target: i32) -> bool {
        id != target && self.root_vehicle(id) != self.root_vehicle(target) && (!self.players.contains_key(&target) || self.s.pvp && self.players_may_harm(id, target))
    }

    /// `ProjectileUtil.getHitEntitiesAlong`: everything the spear reaches along the view, up
    /// to the first block.
    fn along_spear(&self, id: i32) -> Vec<i32> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let eye = p.eye();
        let look = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let at = |d: f64| [0, 1, 2].map(|i| eye[i] + look[i] * d);
        let from = at(MIN_RANGE);
        // Someone moving forward reaches as far as they will be.
        let max = if p.gamemode == 1 { MAX_RANGE_CREATIVE } else { MAX_RANGE };
        let mut to = at(max + dot(self.known_motion(id), look).max(0.0));
        let d2 = |p: [f64; 3]| (0..3).map(|i| (p[i] - eye[i]).powi(2)).sum::<f64>();
        if let Some(h) = clip_blocks(&self.world, eye, to) {
            to = h.pos;
            if d2(to) < d2(from) {
                return Vec::new();
            }
        }
        let area = Aabb { min: [0, 1, 2].map(|i| from[i].min(to[i])), max: [0, 1, 2].map(|i| from[i].max(to[i])) }.inflate(1.0, 1.0, 1.0);
        self.stabbable_in(&area)
            .into_iter()
            .filter(|(target, _)| self.can_stab(id, *target))
            .filter(|(_, b)| {
                if (0..3).all(|i| from[i] >= b.min[i] && from[i] < b.max[i]) || clip_aabb(b, from, to).is_some() {
                    return true;
                }
                // A near miss counts when no block is between it and the target.
                let Some(near) = clip_aabb(&b.inflate(MARGIN, MARGIN, MARGIN), from, to) else { return false };
                let center = [0, 1, 2].map(|i| (b.min[i] + b.max[i]) / 2.0);
                let towards = clip_blocks(&self.world, near, center).map_or(center, |h| h.pos);
                clip_aabb(b, near, towards).is_some()
            })
            .map(|(target, _)| target)
            .collect()
    }

    /// `getKnownMovement`: how far an entity last moved in a tick.
    pub(super) fn known_motion(&self, id: i32) -> [f64; 3] {
        if let Some(p) = self.players.get(&id) {
            if p.vehicle.is_none() {
                return if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] };
            }
            let root = self.root_vehicle(id);
            return match (p.spear.vehicle_at, self.mobs.list.get(&root)) {
                (Some((v, at)), Some(m)) if v == root => [0, 1, 2].map(|i| m.pos[i] - at[i]),
                _ => [0.0; 3],
            };
        }
        self.mobs.list.get(&self.root_vehicle(id)).map_or([0.0; 3], |m| [0, 1, 2].map(|i| m.pos[i] - m.old_pos[i]))
    }

    /// `Player.stabAttack`. Whether it did anything.
    fn stab(&mut self, id: i32, target: i32, st: &Stab) -> bool {
        // An interaction entity notes who hit it; the hit goes on only if it responds.
        if self.interaction_hit(id, target) {
            return false;
        }
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if st.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let weapon = p.inv.slots[slot].clone();
        let rules = self.s.combat;
        let r = (p.snap.pos.yaw as f64).to_radians();
        let look = [r.sin(), -r.cos()];
        let from = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let (eyes, aim) = (p.eye(), mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw));
        let (survival, level) = (p.survival_like(), weapon.enchantment("knockback"));
        let mob_ty = self.mobs.list.get(&target).map(|m| m.ty);
        let magic = enchant_bonus(rules.damage, &weapon, mob_ty) * st.scale;
        if st.pushes && self.deflect_by_attack(id, target) {
            return true;
        }
        let total = if st.hurts { st.damage + magic } else { 0.0 };
        let fire = weapon.enchantment("fire_aspect");
        let hurt;
        if self.players.contains_key(&target) {
            let (full_hit, before) = self.players.get(&target).map_or((false, 0.0), |t| (t.invulnerable <= 10, t.health));
            hurt = st.hurts && self.hurt(target, total, DamageKind::Spear, Some(id), 0.0);
            if hurt {
                self.dealt_stats(id, before - self.players.get(&target).map_or(0.0, |t| t.health.max(0.0)));
                if fire > 0 {
                    self.ignite_player(target, fire as i32 * 80);
                }
            }
            if st.pushes || hurt {
                self.stab_push_player(target, from, look, hurt && full_hit, st, level);
            }
        } else {
            let (body, part) = match self.dragon_part(target) {
                Some((d, i)) if !self.mobs.list.contains_key(&target) => (d, Some(i)),
                _ => (target, None),
            };
            let by = |effect| Some(mob::combat::Blow { feet: from, eyes, look: aim, damage: total, effect });
            let push = |m: &mut Mob, _hurt: bool, _by: Option<mob::combat::Blow>| {
                if !st.pushes || part.is_some() {
                    return;
                }
                if !m.t.has(MobType::LIVING) {
                    m.vel = [m.vel[0] - look[0] * 0.4, m.vel[1] + 0.1, m.vel[2] - look[1] * 0.4];
                    return;
                }
                match rules.knockback {
                    Flavor::Java => {
                        mob::combat::knockback(m, 0.4, look[0], look[1], by(false));
                        if level > 0 {
                            mob::combat::knockback(m, level as f64 * 0.5, look[0], look[1], by(true));
                        }
                    }
                    Flavor::Bedrock => {
                        let f = if st.charge { 0.4 } else { 0.0 } + 0.46 * level as f64;
                        if f > 0.0 {
                            mob::combat::knockback(m, f, from[0] - m.pos[0], from[2] - m.pos[2], by(true));
                        }
                    }
                }
                m.tracker.sync_velocity = true;
            };
            if st.hurts {
                let blow = mob::Damage { breach: weapon.enchantment("breach"), ..mob::Damage::by(DamageKind::Spear, id) };
                let living = self.mobs.list.get(&body).is_some_and(|m| m.t.has(MobType::LIVING)) && part.is_none();
                let Some((h, dealt, total)) = self.strike_mob(id, body, part, blow, total, if living { fire } else { 0 }, push) else { return false };
                hurt = h;
                if hurt {
                    self.dealt_stats(id, dealt);
                    self.adv_mob_hurt(body, &blow, total);
                }
            } else {
                hurt = false;
                if let Some(m) = self.mobs.list.get_mut(&body) {
                    push(m, false, None);
                }
            }
            let now = self.world.game_time();
            if (hurt || st.pushes)
                && let Some(a) = self.players.get_mut(&id)
            {
                a.hurt_mob = Some((body, now));
            }
        }
        let dismounted = st.dismounts && self.vehicle_of(target).is_some() && !mob_ty.is_some_and(|t| types::is(t, "cannot_be_dismounted_by_item_usage"));
        if dismounted {
            self.stop_riding(target);
        }
        if !hurt && !st.pushes && !dismounted {
            return false;
        }
        if magic > 0.0 {
            self.broadcast(Event::Crit { id: target, magic: true });
        }
        if st.charge && hurt && rules.damage == Flavor::Bedrock {
            // Mojang's Bedrock server shows a charge's hit as a critical one.
            self.broadcast(Event::Crit { id: target, magic: false });
        }
        let Some(a) = self.players.get_mut(&id) else { return true };
        a.add_exhaustion(0.1);
        let wear = weapon.info().weapon_damage;
        if survival && wear > 0 && a.inv.slots[slot].id == weapon.id {
            damage_item(a, slot, wear as u16);
        }
        true
    }

    /// A player pushed by a stab: the hurt's own push when it counted, 0.4 along the view
    /// and the Knockback enchantment's on top. Bedrock pushes for a jab like any hit and for
    /// a charge like a sprint hit.
    fn stab_push_player(&mut self, target: i32, from: [f64; 3], look: [f64; 2], full_hit: bool, st: &Stab, level: u8) {
        let Some(t) = self.knock_target(target) else { return };
        let Some(p) = self.players.get(&target) else { return };
        let away = combat::unit(p.snap.pos.x - from[0], p.snap.pos.z - from[2], [-look[0], -look[1]]);
        let v = match self.s.combat.knockback {
            Flavor::Java => {
                let v = combat::knockback_java(&t, full_hit, away, look, if st.pushes { 0.8 } else { 0.0 });
                let level = if st.pushes { level as f32 } else { 0.0 };
                combat::knockback_java(&combat::Target { vel: v, ..t }, false, away, look, level)
            }
            Flavor::Bedrock => combat::knockback_bedrock(&t, away, st.charge, level),
        };
        if v != t.vel {
            p.send(Event::Velocity(v));
        }
    }

    /// The spear is lowered (`KineticWeapon`, from `Item.use`).
    pub(super) fn spear_lower(&mut self, id: i32, hand: u8) {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        let (item, name) = (stack.id, stack.info().name);
        p.using = Some(Using { hand, start: tick, item });
        p.spear.touched.clear();
        p.spear.vehicle_at = None;
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let (java, bedrock) = sounds_of(name);
        self.broadcast(Event::Using { id, hand: Some(hand) });
        self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java: java[0], bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        self.broadcast_near_except(Some(id), pos, 16.0, Event::PlayerSound { id, pos: [pos[0], pos[1] + 0.9, pos[2]], name: bedrock[0] });
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
    }

    /// Each tick with a lowered spear (`KineticWeapon.damageEntities`).
    pub(super) fn spear_charge_tick(&mut self, id: i32) {
        let tick = self.tick;
        let Some(p) = self.players.get(&id) else { return };
        let Some(u) = &p.using else { return };
        let (hand, held_for) = (u.hand, tick - u.start);
        let Some(k) = kinetic_of(crate::data::items::item(u.item).name) else { return };
        if held_for >= k.delay {
            self.spear_charge(id, hand, held_for - k.delay, &k);
        }
        let root = self.root_vehicle(id);
        let at = self.mobs.list.get(&root).map(|m| (root, m.pos));
        if let Some(p) = self.players.get_mut(&id) {
            p.spear.vehicle_at = at;
        }
    }

    fn spear_charge(&mut self, id: i32, hand: u8, ticks: u64, k: &Kinetic) {
        let tick = self.tick;
        let Some(p) = self.players.get(&id) else { return };
        let look = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let base = p.attrs.iter().find(|a| a.id == attr::ATTACK_DAMAGE).map_or(1.0, |a| a.base);
        // Blocks a second along the view.
        let speed = |s: &Sim, e: i32| dot(s.known_motion(e), look) * 20.0;
        let own = speed(self, id);
        let mut affected = false;
        for target in self.along_spear(id) {
            // The dragon counts as one, whichever part is met.
            let whole = if self.mobs.list.contains_key(&target) { target } else { self.dragon_part(target).map_or(target, |d| d.0) };
            let meeting = (own - speed(self, whole)).max(0.0);
            let Some(p) = self.players.get_mut(&id) else { return };
            if p.spear.touched.iter().any(|t| t.0 == whole && tick - t.1 < CONTACT_COOLDOWN) {
                continue;
            }
            p.spear.touched.retain(|t| t.0 != whole);
            p.spear.touched.push((whole, tick));
            let st = Stab {
                hand,
                damage: base as f32 + (meeting * k.multiplier).floor() as f32,
                scale: 1.0,
                hurts: ticks <= k.damage.0 && meeting >= k.damage.1,
                pushes: ticks <= k.knockback.0 && own >= k.knockback.1,
                dismounts: ticks <= k.dismount.0 && own >= k.dismount.1,
                charge: true,
            };
            if st.hurts || st.pushes || st.dismounts {
                affected |= self.stab(id, target, &st);
            }
        }
        if affected {
            self.broadcast(Event::KineticHit { id });
            let touched = self.players.get(&id).map_or(Vec::new(), |p| p.spear.touched.iter().map(|t| t.0).collect());
            let count = touched.iter().filter(|t| self.players.contains_key(t) || self.mobs.list.get(t).is_some_and(|m| m.t.has(MobType::LIVING))).count();
            self.adv_spear_mobs(id, count as i32);
        }
    }

    /// The Lunge enchantment (`post_piercing_attack`): a leap where the player looks, for
    /// some hunger and wear.
    fn lunge(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let level = p.inv.held().enchantment("lunge");
        if level == 0 || p.vehicle.is_some() || p.fall_flying || p.env.in_water || p.gamemode != 1 && p.food < 7 {
            return;
        }
        let creative = p.gamemode == 1;
        if !creative {
            let slot = p.inv.selected;
            damage_item(p, slot, 1);
        }
        p.add_exhaustion(4.0 * level as f32);
        let look = mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw);
        let power = 0.458 * level as f64;
        let v = &mut p.melee.server_vel;
        *v = [v[0] + look[0] * power, v[1], v[2] + look[2] * power];
        let v = *v;
        p.impulse_grace = p.impulse_grace.max(10);
        p.send(Event::Velocity(v));
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let (java, bedrock) = match level {
            1 => ("item.spear.lunge_1", "item.enchant.lunge1"),
            2 => ("item.spear.lunge_2", "item.enchant.lunge2"),
            _ => ("item.spear.lunge_3", "item.enchant.lunge3"),
        };
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        self.broadcast_near(pos, 16.0, Event::LevelSound { pos: [pos[0], pos[1] + 0.9, pos[2]], name: bedrock, extra: -1, state: 0, entity: "" });
    }

    /// The boxes a spear can hit in an area: what projectiles hit, those that can be batted
    /// back, and interaction entities.
    fn stabbable_in(&self, area: &Aabb) -> Vec<(i32, Aabb)> {
        let mut out: Vec<(i32, Aabb)> = self.targets_in(area).into_iter().map(|t| (t.id, t.bb)).collect();
        for (&id, m) in &self.mobs.list {
            let flown = m.tagged("redirectable_projectile") || m.ty == ty::SHULKER_BULLET;
            if (m.ty == ty::INTERACTION || flown) && !m.removed && m.bb().intersects(area) {
                out.push((id, m.bb()));
            }
        }
        out
    }
}
