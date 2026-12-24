//! Spears: the jab (`PiercingWeapon`), which hits everything along a line two to four and a
//! half blocks from the eyes; the charge (`KineticWeapon`), a lowered spear that hits what
//! its carrier runs into, harder the faster they meet; and the Lunge enchantment. Mobs
//! charge too (when is their AI's part: mob/goals/spear.rs, mob/brain/spear.rs), with half
//! the reach and a fifth of the speed.
//!
//! Java's client asks for a jab (`ServerboundPlayerActionPacket.Action.STAB`) and the server
//! finds what it hits. Bedrock's sends an item use "as attack" and an attack for each thing
//! hit; Mojang's server believes the attacks and answers the item use with the miss sound
//! and the lunge. Here the item use is a Java jab for both, and an attack that comes with it
//! counts for a target the jab did not find.

use super::enchant_fx::InUse;
use super::melee::enchant_bonus;
use super::plugin_fights::Lit;
use super::projectile::{clip_aabb, clip_flight};
use super::sections::shot_to_hit;
use super::*;
use crate::game::attribute as attr;
use crate::game::collide::Who;
use crate::game::combat::{self, Flavor};
use crate::game::enchant_fx::What;
use crate::game::item_ways::AttackRange;
use crate::nbt::Compound;
use crate::game::mob::Mob;
use crate::game::mob::track::MobUpdate;
use crate::plugin::{FireCause, KnockbackCause};
use crate::game::mob::types::{self, MobType};
use crate::game::mob::types_gen::{attr as mob_attr, id as ty};

/// Mobs need this much of the speeds of a charge.
const MOB_SPEED: f64 = 0.2_f32 as f64;
/// Ticks a jab may come before the weapon has recharged (`handlePlayerAction`).
const EARLY: u32 = 5;

/// When a charge does something (`KineticWeapon.Condition`): until how many ticks after the
/// weapon is ready, and from which speeds along the view, in blocks a second, of its carrier
/// and of the two towards each other.
#[derive(Clone, Copy, Debug, PartialEq)]
struct When {
    until: u64,
    own: f64,
    meeting: f64,
}

impl When {
    fn read(c: &Compound, name: &str) -> Option<When> {
        let c = c.compound(name)?;
        let f = |k| c.float(k).unwrap_or(0.0) as f32 as f64;
        Some(When { until: c.int("max_duration_ticks").unwrap_or(0).max(0) as u64, own: f("min_speed"), meeting: f("min_relative_speed") })
    }

    fn holds(this: Option<When>, ticks: u64, own: f64, meeting: f64, factor: f64) -> bool {
        this.is_some_and(|w| ticks <= w.until && own >= w.own * factor && meeting >= w.meeting * factor)
    }
}

/// What a weapon does in a charge (`KineticWeapon`; a spear's by its material).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Kinetic {
    multiplier: f64,
    delay: u64,
    /// How long after the charge touched something it can touch it again.
    contact: u64,
    /// When it throws riders off, pushes, and hurts.
    dismount: Option<When>,
    knockback: Option<When>,
    damage: Option<When>,
}

impl Kinetic {
    /// How long a mob keeps the weapon lowered: as long as it can hurt
    /// (`computeDamageUseDuration`).
    pub(crate) fn charge_ticks(&self) -> i32 {
        (self.delay + self.damage.map_or(0, |w| w.until)) as i32
    }
}

pub(crate) fn kinetic_of(item: &ItemStack) -> Option<Kinetic> {
    if !charges(item) {
        return None;
    }
    let t = item.whole("kinetic_weapon")?;
    let c = t.as_compound()?;
    Some(Kinetic {
        multiplier: c.float("damage_multiplier").unwrap_or(1.0) as f32 as f64,
        delay: c.int("delay_ticks").unwrap_or(0).max(0) as u64,
        contact: c.int("contact_cooldown_ticks").unwrap_or(10).max(0) as u64,
        dismount: When::read(c, "dismount_conditions"),
        knockback: When::read(c, "knockback_conditions"),
        damage: When::read(c, "damage_conditions"),
    })
}

/// The sound a weapon's component names under `key`.
fn sound_of(item: &ItemStack, component: &str, key: &str) -> Option<&'static str> {
    use crate::game::item_ways::{kept_sound, sound_name};
    kept_sound(sound_name(item.whole(component)?.as_compound()?.get(key)?)?)
}

/// (use, hit, miss) for Bedrock, which has its own sounds for each material.
fn bedrock_sounds(item: &str) -> [&'static str; 3] {
    match item {
        "wooden_spear" => ["item.wooden_spear.use", "item.wooden_spear.attack_hit", "item.wooden_spear.attack_miss"],
        "stone_spear" => ["item.stone_spear.use", "item.stone_spear.attack_hit", "item.stone_spear.attack_miss"],
        "copper_spear" => ["item.copper_spear.use", "item.copper_spear.attack_hit", "item.copper_spear.attack_miss"],
        "golden_spear" => ["item.golden_spear.use", "item.golden_spear.attack_hit", "item.golden_spear.attack_miss"],
        "diamond_spear" => ["item.diamond_spear.use", "item.diamond_spear.attack_hit", "item.diamond_spear.attack_miss"],
        "netherite_spear" => ["item.netherite_spear.use", "item.netherite_spear.attack_hit", "item.netherite_spear.attack_miss"],
        _ => ["item.iron_spear.use", "item.iron_spear.attack_hit", "item.iron_spear.attack_miss"],
    }
}

/// Whether it strikes by jabs that go through things (`piercing_weapon`).
pub(crate) fn jabs(item: &ItemStack) -> bool {
    !item.is_empty() && item.has("piercing_weapon", |i| i.name.ends_with("_spear"))
}

/// Whether it is lowered for a charge (`kinetic_weapon`).
pub(crate) fn charges(item: &ItemStack) -> bool {
    !item.is_empty() && item.has("kinetic_weapon", |i| i.name.ends_with("_spear"))
}

/// What a player's spear is doing.
#[derive(Default)]
pub(crate) struct SpearState {
    jab: Option<Jab>,
    /// What the running charge touched, and when (`recentKineticEnemies`).
    touched: Vec<(i32, u64)>,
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
    /// The same before the recharge took its part.
    full: f32,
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

/// `AttackRange.defaultFor`: a weapon without a range of its own reaches as far as the arm.
fn attribute_reach(far: f64) -> AttackRange {
    AttackRange { min: 0.0, max: far, min_creative: 0.0, max_creative: far, margin: 0.0, mob_factor: 1.0 }
}

/// `getAttackRangeWith`.
fn reach_with(p: &Player, weapon: &ItemStack) -> AttackRange {
    weapon.attack_range().unwrap_or_else(|| attribute_reach(p.entity_reach()))
}

/// `Player.cannotAttackWithItem`: some weapons strike only once they have recharged, give or
/// take a few ticks.
pub(super) fn too_early(p: &Player, weapon: &ItemStack) -> bool {
    let needs = weapon.minimum_attack_charge();
    needs > 0.0 && p.attack_ticker.saturating_add(EARLY) as f32 / combat::recharge_ticks(p.attr(attr::ATTACK_SPEED)) < needs
}

impl Sim {
    /// A Bedrock player's attack on `target`, or a Java player's, with a spear in hand.
    /// False when it is no spear, for the ordinary attack to go on.
    pub(super) fn spear_attack(&mut self, id: i32, target: i32) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        if !jabs(p.inv.held()) || self.eng.spin_attack.is_some() {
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
        let max = reach_with(p, p.inv.held()).of_player(p.gamemode == 1).1 + self.s.combat.reach_buffer;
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
                self.jab_sound(id, true);
            }
        }
        true
    }

    /// The jab (`PiercingWeapon.attack`).
    pub(super) fn spear_jab(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead || p.gamemode == 3 || !jabs(p.inv.held()) {
            return;
        }
        let java = p.snap.edition == Edition::Java;
        let Some((scale, _)) = self.jab_begin(id) else { return };
        let stab = self.jab_stab(id, scale);
        let mut hits = Vec::new();
        for target in self.along_spear(id, 0) {
            if !self.players.get(&id).and_then(|p| p.spear.jab.as_ref()).is_some_and(|j| j.hit.contains(&target)) && self.stab(id, target, &stab) {
                hits.push(target);
            }
        }
        let Some(j) = self.players.get_mut(&id).and_then(|p| p.spear.jab.as_mut()) else { return };
        let (heard, lunged) = (!j.hit.is_empty(), std::mem::replace(&mut j.lunged, true));
        j.hit.extend(&hits);
        if !lunged {
            self.lunge(id);
            self.post_piercing(id);
        }
        if !heard {
            self.jab_sound(id, !hits.is_empty());
        }
        if java {
            let motion = self.players.get(&id).map(|p| super::arm::Motion::attack(p.inv.held())).unwrap_or_default();
            self.arm_swing(id, false, motion, false);
        }
    }

    fn jab_sound(&self, id: i32, hit: bool) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let mid = [pos[0], pos[1] + 0.9, pos[2]];
        let held = p.inv.held();
        let bedrock = bedrock_sounds(held.info().name);
        let sound = |java| Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 };
        if hit {
            if let Some(java) = sound_of(held, "piercing_weapon", "hit_sound") {
                self.broadcast_near(pos, 16.0, sound(java));
            }
            // The client that struck makes this one itself.
            self.broadcast_near_except(Some(id), pos, 16.0, Event::PlayerSound { id, pos: mid, name: bedrock[1], extra: -1 });
        } else {
            self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos: mid, name: bedrock[2], extra: -1 });
        }
        if let Some(java) = sound_of(held, "piercing_weapon", "sound") {
            self.broadcast_near_except(Some(id), pos, 16.0, sound(java));
        }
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
        if rules.cooldown && too_early(p, p.inv.held()) {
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
        let full = damage;
        let damage = damage * (0.2 + scale * scale * 0.8);
        let own = held.whole("piercing_weapon");
        let says = |k: &str, default: bool| own.as_ref().and_then(|t| t.as_compound()?.int(k)).map_or(default, |v| v != 0);
        Stab { hand: 0, damage, full, scale, hurts: true, pushes: says("deals_knockback", true), dismounts: says("dismounts", false), charge: false }
    }

    /// `PiercingWeapon.canHitEntity`, for what can be hit at all.
    fn can_stab(&self, id: i32, target: i32) -> bool {
        id != target && self.root_vehicle(id) != self.root_vehicle(target) && self.players_may_harm(id, target)
    }

    /// `ProjectileUtil.getHitEntitiesAlong`: everything the spear reaches along the view, up
    /// to the first block.
    fn along_spear(&self, id: i32, hand: u8) -> Vec<i32> {
        let (eye, look, (min, max), margin, motion, who) = if let Some(p) = self.players.get(&id) {
            let r = reach_with(p, if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] });
            (p.eye(), mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw), r.of_player(p.gamemode == 1), r.margin, self.known_motion(id), Who::player(p))
        } else if let Some(m) = self.mobs.list.get(&id) {
            // (`getAttackRangeWith`: without a range of its own, what the attribute says.)
            let r = m.equipment[mob::slot::MAINHAND].attack_range().unwrap_or_else(|| attribute_reach(m.attr(mob_attr::ENTITY_INTERACTION_RANGE)));
            (m.eye(), mob::motion::view_vector(m.pitch, m.head_yaw), r.of_mob(), r.margin, m.vel, Who::mob(m))
        } else {
            return Vec::new();
        };
        let at = |d: f64| [0, 1, 2].map(|i| eye[i] + look[i] * d);
        let from = at(min);
        // Someone moving forward reaches as far as they will be.
        let mut to = at(max + dot(motion, look).max(0.0));
        let d2 = |p: [f64; 3]| (0..3).map(|i| (p[i] - eye[i]).powi(2)).sum::<f64>();
        if let Some(h) = clip_flight(&self.world, &who, eye, to) {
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
                let Some(near) = clip_aabb(&b.inflate(margin, margin, margin), from, to) else { return false };
                let center = [0, 1, 2].map(|i| (b.min[i] + b.max[i]) / 2.0);
                let towards = clip_flight(&self.world, &who, near, center).map_or(center, |h| h.pos);
                clip_aabb(b, near, towards).is_some()
            })
            .map(|(target, _)| target)
            .collect()
    }

    /// `getKnownMovement`: how a player's client last moved it or what it steers; for anything
    /// else its motion.
    pub(super) fn known_motion(&self, id: i32) -> [f64; 3] {
        self.moved_by_client(id).unwrap_or_else(|at| match self.mobs.list.get(&at) {
            Some(m) => mob::vehicle::minecart::known_motion(m),
            None => self.entities.get(&at).map_or([0.0; 3], |e| e.vel),
        })
    }

    /// `getKnownSpeed`: the same, but how far anything else came in its last tick.
    pub(super) fn known_speed(&self, id: i32) -> [f64; 3] {
        self.moved_by_client(id).unwrap_or_else(|at| self.mobs.list.get(&at).map_or([0.0; 3], |m| m.known_speed))
    }

    /// How a player's client last moved `id`, or else the entity whose own motion counts.
    fn moved_by_client(&self, mut id: i32) -> Result<[f64; 3], i32> {
        loop {
            let Some(p) = self.players.get(&id) else {
                let steered_by = self.mobs.list.get(&id).filter(|m| m.alive()).and_then(|m| m.controller);
                id = steered_by.filter(|c| self.players.contains_key(c)).ok_or(id)?;
                continue;
            };
            match p.vehicle.and_then(|v| self.mobs.list.get(&v)) {
                Some(m) if m.controller != Some(id) => id = m.id,
                // The server moves what a Bedrock player steers.
                Some(m) if p.server_steers => return Ok([0, 1, 2].map(|a| m.pos[a] - m.old_pos[a])),
                _ => return Ok(if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] }),
            }
        }
    }

    /// `Player.stabAttack`. Whether it did anything.
    fn stab(&mut self, id: i32, target: i32, st: &Stab) -> bool {
        let outer = self.blow_begins(target, Some(id), KnockbackCause::Blow);
        let hit = self.stab_now(id, target, st);
        self.blow_ends(outer);
        hit
    }

    fn stab_now(&mut self, id: i32, target: i32, st: &Stab) -> bool {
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
        let survival = p.survival_like();
        let mob_ty = self.mobs.list.get(&target).map(|m| m.ty);
        // `getEnchantedDamage` and `getKnockback` go by the main hand, whichever holds the spear.
        let main = p.inv.held();
        let base = p.attr(attr::ATTACK_KNOCKBACK) as f32;
        let kind = weapon.blow_kind(None, DamageKind::PlayerAttack);
        let d = mob::Damage::by(kind, id);
        let level = self.fx_blow(What::Knockback, main, target, &d, base).unwrap_or_else(|| base + main.enchantment("knockback") as f32);
        let magic = st.scale * self.fx_blow(What::Damage, main, target, &d, st.full).map_or_else(|| enchant_bonus(rules.damage, main, mob_ty), |v| v - st.full);
        if st.pushes && self.deflect_by_attack(id, target) {
            return true;
        }
        let total = if st.hurts { st.damage + magic } else { 0.0 };
        let fire = weapon.enchantment("fire_aspect");
        let hurt;
        if self.players.contains_key(&target) {
            let (old, before) = self.players.get(&target).map_or(([0.0; 3], 0.0), |t| (t.melee.server_vel, t.health));
            hurt = st.hurts && self.hurt(target, total, kind, Some(id), 0.0);
            if hurt {
                self.dealt_stats(id, target, before - self.players.get(&target).map_or(0.0, |t| t.health.max(0.0)));
                if fire > 0 {
                    self.ignite_player(target, fire as i32 * 80, Lit::by(FireCause::Blow, Some(id)));
                }
            }
            if st.pushes || hurt {
                self.stab_push_player(target, from, look, st, level, old);
            }
        } else if let Some(e) = self.entities.get_mut(&target) {
            // A falling block or lit TNT is only pushed (`Entity.push`).
            hurt = false;
            if st.pushes {
                for f in [mob::combat::KNOCKBACK, level as f64 * 0.5].into_iter().filter(|f| *f > 0.0) {
                    e.vel = [e.vel[0] - look[0] * f, e.vel[1] + 0.1, e.vel[2] - look[1] * f];
                }
                e.sent_vel = [f64::INFINITY; 3];
                e.told.due = true;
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
                    for f in [mob::combat::KNOCKBACK, level as f64 * 0.5].into_iter().filter(|f| *f > 0.0) {
                        m.vel = [m.vel[0] - look[0] * f, m.vel[1] + 0.1, m.vel[2] - look[1] * f];
                    }
                    return;
                }
                match rules.knockback {
                    Flavor::Java => {
                        mob::combat::knockback(m, mob::combat::KNOCKBACK, look[0], look[1], by(false));
                        if level > 0.0 {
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
                m.tracker.force = true;
            };
            if st.hurts {
                let blow = mob::Damage { breach: weapon.enchantment("breach"), ..mob::Damage::by(kind, id) };
                let living = self.mobs.list.get(&body).is_some_and(|m| m.t.has(MobType::LIVING)) && part.is_none();
                let Some((h, dealt, total)) = self.strike_mob(id, body, part, blow, total, if living { fire } else { 0 }, push) else { return false };
                hurt = h;
                if hurt {
                    if living {
                        self.dealt_stats(id, body, dealt);
                    }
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
        if hurt {
            self.post_attack(target, &d, (st.hand == 1).then(|| InUse::worn(id, 1)).as_mut());
        }
        let Some(a) = self.players.get_mut(&id) else { return true };
        a.add_exhaustion(0.1);
        let body = self.dragon_part(target).map_or(target, |(d, _)| d);
        let lives = self.players.contains_key(&target) || self.mobs.list.get(&body).map(|m| m.ty).or(mob_ty).is_some_and(|t| types::get(t).has(MobType::LIVING));
        self.weapon_landed(id, slot, &weapon, lives, survival);
        true
    }

    /// A player pushed by a stab: 0.4 along the view, then the Knockback enchantment's share
    /// (which a client that heard of the first never hears of: vanilla's order). Bedrock
    /// pushes for a jab like any hit and for a charge like a sprint hit. `old`: the target's
    /// speed before the hit.
    fn stab_push_player(&mut self, target: i32, from: [f64; 3], look: [f64; 2], st: &Stab, level: f32, old: [f64; 3]) {
        match self.s.combat.knockback {
            Flavor::Java if st.pushes => {
                self.knock_player_on(target, mob::combat::KNOCKBACK, look, old);
                self.knock_player_on(target, level as f64 * 0.5, look, old);
            }
            Flavor::Java => {}
            Flavor::Bedrock => self.knock_player_bedrock(target, from, look, st.charge, level as u8, old),
        }
    }

    /// The spear is lowered (`KineticWeapon`, from `Item.use`).
    pub(super) fn spear_lower(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        let (name, java) = (stack.info().name, sound_of(stack, "kinetic_weapon", "sound"));
        if p.using.is_none() || p.snap.edition == Edition::Bedrock {
            p.spear.touched.clear();
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let bedrock = bedrock_sounds(name);
        self.start_using(id, hand);
        if let Some(java) = java {
            self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        }
        self.broadcast_near_except(Some(id), pos, 16.0, Event::PlayerSound { id, pos: [pos[0], pos[1] + 0.9, pos[2]], name: bedrock[0], extra: -1 });
    }

    /// Each tick with a lowered spear (`KineticWeapon.damageEntities`).
    pub(super) fn spear_charge_tick(&mut self, id: i32, held_for: u64) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(u) = &p.using else { return };
        let hand = u.hand;
        let Some(k) = kinetic_of(if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }) else { return };
        self.spear_charge(id, hand, held_for, &k);
    }

    /// The same for a mob, at the end of its tick (`Action::SpearCharge`).
    pub(super) fn mob_spear_charge(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed) else { return };
        let Some(u) = m.using else { return };
        if let Some(k) = kinetic_of(&m.equipment[u.slot]) {
            self.spear_charge(id, 0, m.ticks_using_item() as u64, &k);
        }
    }

    /// What the spear touched in this charge.
    fn touched(&mut self, id: i32) -> Option<&mut Vec<(i32, u64)>> {
        match self.players.get_mut(&id) {
            Some(p) => Some(&mut p.spear.touched),
            None => self.mobs.list.get_mut(&id).map(|m| &mut m.stabbed),
        }
    }

    fn spear_charge(&mut self, id: i32, hand: u8, held_for: u64, k: &Kinetic) {
        let Some(ticks) = held_for.checked_sub(k.delay) else { return };
        // By the world's clock, which `/tick freeze` stops.
        let now = self.world.game_time();
        // The view, damage without the weapon's, and how much of the speeds it takes.
        let (look, base, factor) = if let Some(p) = self.players.get(&id) {
            let base = p.attrs.iter().find(|a| a.id == attr::ATTACK_DAMAGE).map_or(1.0, |a| a.base);
            (mob::motion::view_vector(p.snap.pos.pitch, p.snap.pos.yaw), base as f32, 1.0)
        } else if let Some(m) = self.mobs.list.get(&id) {
            (mob::motion::view_vector(m.pitch, m.yaw), m.attrs.base(mob_attr::ATTACK_DAMAGE) as f32, MOB_SPEED)
        } else {
            return;
        };
        // Blocks a second along the view.
        let speed = |s: &Sim, e: i32| dot(s.known_speed(e), look) * 20.0;
        let own = speed(self, id);
        let mut affected = false;
        for target in self.along_spear(id, hand) {
            // The dragon counts as one, whichever part is met.
            let whole = if self.mobs.list.contains_key(&target) { target } else { self.dragon_part(target).map_or(target, |d| d.0) };
            let meeting = (own - speed(self, whole)).max(0.0);
            let Some(touched) = self.touched(id) else { return };
            if touched.iter().any(|t| t.0 == whole && now.saturating_sub(t.1) < k.contact) {
                continue;
            }
            touched.retain(|t| t.0 != whole);
            touched.push((whole, now));
            let damage = base + (meeting * k.multiplier).floor() as f32;
            let st = Stab {
                hand,
                damage,
                full: damage,
                scale: 1.0,
                hurts: When::holds(k.damage, ticks, own, meeting, factor),
                pushes: When::holds(k.knockback, ticks, own, meeting, factor),
                dismounts: When::holds(k.dismount, ticks, own, meeting, factor),
                charge: true,
            };
            if st.hurts || st.pushes || st.dismounts {
                affected |= if self.players.contains_key(&id) { self.stab(id, target, &st) } else { self.mob_stab(id, target, &st) };
            }
        }
        if !affected {
            return;
        }
        if let Some(p) = self.players.get(&id) {
            let touched: Vec<i32> = p.spear.touched.iter().map(|t| t.0).collect();
            self.broadcast(Event::KineticHit { id });
            let count = touched.iter().filter(|t| self.players.contains_key(t) || self.mobs.list.get(t).is_some_and(|m| m.t.has(MobType::LIVING))).count();
            self.adv_spear_mobs(id, count as i32);
        } else {
            self.broadcast(Event::MobUpdates(vec![MobUpdate::Event { id, event: 2 }].into()));
        }
    }

    /// `LivingEntity.stabAttack` for a mob's charge. Whether it did anything.
    fn mob_stab(&mut self, id: i32, target: i32, st: &Stab) -> bool {
        let outer = self.blow_begins(target, Some(id), KnockbackCause::Blow);
        let hit = self.mob_stab_now(id, target, st);
        self.blow_ends(outer);
        hit
    }

    fn mob_stab_now(&mut self, id: i32, target: i32, st: &Stab) -> bool {
        let Some(m) = self.mobs.list.get(&id) else { return false };
        let weapon = m.equipment[mob::slot::MAINHAND].clone();
        let (feet, eyes, aim) = (m.pos, m.eye(), mob::motion::view_vector(m.pitch, m.yaw));
        let r = (m.yaw as f64).to_radians();
        let look = [r.sin(), -r.cos()];
        // `getKnockback`, after the 0.4 of the stab itself.
        let kind = weapon.blow_kind(None, DamageKind::MobAttack);
        let d = mob::Damage { pos: Some(feet), ..mob::Damage::by(kind, id) };
        let base = m.attr(mob_attr::ATTACK_KNOCKBACK) as f32;
        let extra = self.fx_blow(What::Knockback, &weapon, target, &d, base).unwrap_or_else(|| base + weapon.enchantment("knockback") as f32) as f64 / 2.0;
        let pushes = [0.4_f32 as f64, extra].into_iter().take(if st.pushes { 2 } else { 0 }).filter(|f| *f > 0.0);
        let mob_ty = self.mobs.list.get(&target).map(|m| m.ty);
        let total = self.fx_blow(What::Damage, &weapon, target, &d, st.damage).unwrap_or_else(|| st.damage + enchant_bonus(self.s.combat.damage, &weapon, mob_ty));
        let fire = weapon.enchantment("fire_aspect");
        let (hurt, living);
        if self.players.contains_key(&target) {
            living = true;
            self.eng.damage_from = Some(super::shield::DamageFrom::at(feet, Some(id)));
            hurt = st.hurts && self.hurt(target, total, kind, Some(id), 0.0);
            self.eng.damage_from = None;
            if hurt && fire > 0 {
                self.ignite_player(target, fire as i32 * 80, Lit::by(FireCause::Blow, Some(id)));
            }
            for f in pushes.clone() {
                self.knock_player(target, f, look[0], look[1]);
            }
        } else {
            let (body, part) = match self.dragon_part(target) {
                Some((d, i)) if !self.mobs.list.contains_key(&target) => (d, Some(i)),
                _ => (target, None),
            };
            living = part.is_none() && self.mobs.list.get(&body).is_some_and(|m| m.t.has(MobType::LIVING));
            let push = |m: &mut Mob, _hurt: bool, _by: Option<mob::combat::Blow>| {
                if living {
                    for (i, f) in pushes.clone().enumerate() {
                        mob::combat::knockback(m, f, look[0], look[1], Some(mob::combat::Blow { feet, eyes, look: aim, damage: total, effect: i > 0 }));
                    }
                }
            };
            if st.hurts {
                let blow = mob::Damage { pos: Some(feet), breach: weapon.enchantment("breach"), ..mob::Damage::by(kind, id) };
                hurt = self.strike_mob(id, body, part, blow, total, if living { fire } else { 0 }, push).is_some_and(|h| h.0);
            } else {
                hurt = false;
                if let Some(m) = self.mobs.list.get_mut(&body) {
                    push(m, false, None);
                }
            }
        }
        let dismounted = st.dismounts && self.vehicle_of(target).is_some() && !mob_ty.is_some_and(|t| types::is(t, "cannot_be_dismounted_by_item_usage"));
        if dismounted {
            self.stop_riding(target);
        }
        if hurt {
            self.post_attack(target, &d, None);
        }
        let Some(m) = self.mobs.list.get_mut(&id) else { return true };
        if living {
            // Each push slows the mob itself.
            for _ in pushes {
                m.vel = [m.vel[0] * 0.6, m.vel[1], m.vel[2] * 0.6];
            }
        }
        let affected = hurt || st.pushes || dismounted;
        if affected {
            (m.last_hurt_mob, m.last_hurt_mob_time) = (Some(target), m.age);
        }
        affected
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
        let out = self.targets_with(area, |m| m.ty == ty::INTERACTION || shot_to_hit(m.ty));
        self.and_fallers(out, area).into_iter().map(|t| (t.id, t.bb)).collect()
    }
}
