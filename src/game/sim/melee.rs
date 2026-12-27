//! Player melee by the server's combat rules (`game/combat.rs`): one `Player.attack` for
//! Java and Bedrock players alike. The rules decide the numbers; this file reads the
//! players and mobs, applies the hit and tells the clients.
//!
//! Where the editions' clients differ, the difference is evened out here:
//! - Bedrock's client swings before it sends the attack (Java's attacks first), so a Bedrock
//!   swing does not restart the attack cooldown (`ToGame::Swing::reset`).
//! - Bedrock has no cooldown meter: `melee_tick` draws one.
//! - Without the cooldown rule, Java's meter is kept away by an attack speed modifier
//!   (`MeleeState::no_cooldown`).
//! - Sprinting is left to the client on both: vanilla's server stops the attacker's sprint
//!   after a knockback hit and tells its own client, which starts again on the next tick
//!   while the sprint key is held. Neither Flint front end sends a player its own sprint
//!   flag, so stopping it here would leave the player walking with the sprint key down.

use super::plugin_fights::Lit;
use super::*;
use crate::game::attribute as attr;
use crate::game::combat::{self, Flavor, Indicator, Rules};
use crate::game::command_out::{CmdEvent, TitleKind};
use crate::game::enchant_fx::What;
use crate::game::mob::types::MobType;
use crate::plugin::{FireCause, KnockbackCause};

/// A swing that is about to land.
pub(super) struct Hit {
    pub sw: combat::Swing,
    pub weapon: ItemStack,
    /// The attacker's feet and where it looks (`sin(yaw), -cos(yaw)`).
    pub apos: [f64; 3],
    pub look: [f64; 2],
    /// Levels of the Knockback and Fire Aspect enchantments.
    pub knock_level: u8,
    pub fire: u8,
    /// `getKnockback`, in half blocks a tick: the attacker's attribute and the enchantments.
    pub knock: f32,
    /// How the hit counts: a player's attack, or a mace's smash.
    pub kind: DamageKind,
    /// How far the attacker fell, when this is a mace's smash.
    pub smash: Option<f64>,
    survival: bool,
    /// Whether the target is alive (a part of the dragon: the dragon).
    lives: bool,
    /// Sharpness and friends against something no enchantment is special against.
    sharp: f32,
}

impl Hit {
    /// Java's extra knockback in half blocks a tick: the enchantment's levels plus one for
    /// a sprint hit.
    pub fn knock_extra(&self) -> f32 {
        self.knock + self.sw.sprint_knock as u8 as f32
    }
}

/// Sharpness, Smite, Bane of Arthropods and Impaling against a target (`None`: a player).
pub(super) fn enchant_bonus(flavor: Flavor, weapon: &ItemStack, ty: Option<u16>) -> f32 {
    let mut bonus = combat::sharpness_bonus(flavor, weapon.enchantment("sharpness"));
    if let Some(ty) = ty {
        let smite = weapon.enchantment("smite");
        if smite > 0 && mob::types::is(ty, "sensitive_to_smite") {
            bonus += 2.5 * smite as f32;
        }
        let bane = weapon.enchantment("bane_of_arthropods");
        if bane > 0 && mob::types::is(ty, "sensitive_to_bane_of_arthropods") {
            bonus += 2.5 * bane as f32;
        }
        let impaling = weapon.enchantment("impaling");
        if impaling > 0 && mob::types::is(ty, "sensitive_to_impaling") {
            bonus += 2.5 * impaling as f32;
        }
    }
    bonus
}

/// Distance from a point to a box (0 inside).
pub(super) fn distance_to_box(p: [f64; 3], b: &Aabb) -> f64 {
    let d = [0, 1, 2].map(|i| (b.min[i] - p[i]).max(0.0).max(p[i] - b.max[i]));
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// `Player.isWithinEntityInteractionRange(box, buffer)`: from the eyes to the target's box,
/// within the player's entity reach (3 blocks, creative 5) plus the rules' buffer.
pub(super) fn in_entity_reach(p: &Player, bb: &Aabb, rules: &Rules) -> bool {
    // `isWithinAttackRange`: a weapon may have a reach of its own.
    match p.inv.held().attack_range() {
        Some(r) => {
            let ((near, far), extra) = (r.of_player(p.gamemode == 1), r.margin + rules.reach_buffer);
            (near - extra..=far + extra).contains(&distance_to_box(p.eye(), bb))
        }
        None => p.reaches_entity(bb, rules.reach_buffer),
    }
}

/// A player moved: what vanilla's server remembers of it for knockback and sweeping.
/// `power`: how hard it would jump there (`getJumpPower`).
pub(super) fn note_move(p: &mut Player, old: Pos, pos: Pos, tick: u64, power: f32) {
    let m = &mut p.melee;
    m.known = [pos.x - old.x, pos.y - old.y, pos.z - old.z];
    m.known_tick = tick;
    // `handleMovePlayer`: leaving the ground upwards is a jump (`jumpFromGround`).
    if p.melee.grounded && !pos.on_ground && pos.y > old.y && power > 1.0e-5 {
        let m = &mut p.melee;
        m.server_vel[1] = m.server_vel[1].max(power as f64);
        p.tracker.force = true;
        if p.sprinting {
            // (It turns after the jump.)
            let r = (old.yaw as f64).to_radians();
            m.server_vel[0] -= r.sin() * 0.2;
            m.server_vel[2] += r.cos() * 0.2;
        }
    }
}

/// How often a Bedrock player's Java indicator is sent again though it stays the same: the
/// client may have come from a screen, or changed from touch to a controller.
const INDICATOR_AGAIN: u32 = 10;

/// Java's indicator on the screen of a Bedrock player with its look.
pub(super) fn draw_indicator(p: &mut Player, meter: combat::Meter) {
    let again = meter != combat::Meter::Off && p.age.wrapping_sub(p.melee.drawn_at) >= INDICATOR_AGAIN;
    if p.has_look && (meter != p.melee.drawn || again) {
        (p.melee.drawn, p.melee.drawn_at) = (meter, p.age);
        p.send(Event::AttackMeter(meter));
    }
}

/// Once a tick for each living player: a Bedrock player's cooldown meter is redrawn. `aims`:
/// what `Sim::indicator_aims` says.
pub(super) fn melee_tick(p: &mut Player, rules: &Rules, aims: bool) {
    if p.snap.edition != Edition::Bedrock {
        return;
    }
    if p.has_look {
        let on = rules.cooldown && rules.indicator != Indicator::Off && p.gamemode != 3;
        let meter = if on { combat::Meter::at(p.attack_ticker, p.attr(attr::ATTACK_SPEED), aims) } else { combat::Meter::Off };
        draw_indicator(p, meter);
        return;
    }
    let on = rules.cooldown && rules.indicator != Indicator::Off && p.age > 40 && p.gamemode != 3;
    let speed = p.attr(attr::ATTACK_SPEED);
    let scale = combat::charge(rules, p.attack_ticker, speed);
    let kind = if rules.indicator == Indicator::Title { TitleKind::Subtitle } else { TitleKind::ActionBar };
    if scale >= 1.0 {
        p.melee.meter_armed = false;
    }
    if on && p.melee.meter_armed {
        let step = combat::meter_step(scale);
        if !p.melee.meter_shown || step != p.melee.meter_step {
            if kind == TitleKind::Subtitle {
                // A subtitle shows only under a title: an empty one, on screen just while
                // the meter is.
                if !p.melee.meter_shown {
                    p.send(Event::Cmd(Arc::new(CmdEvent::TitleTimes {
                        fade_in: 0,
                        stay: (combat::recharge_ticks(speed).ceil() as i32 + 2).max(4),
                        fade_out: 2,
                    })));
                }
                p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind, text: crate::text::Text::plain(combat::meter_text(step)) })));
                p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind: TitleKind::Title, text: crate::text::Text::plain(" ") })));
            } else {
                p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind, text: crate::text::Text::plain(combat::meter_text(step)) })));
            }
            (p.melee.meter_shown, p.melee.meter_step) = (true, step);
        }
    } else if p.melee.meter_shown {
        p.melee.meter_shown = false;
        if kind == TitleKind::Subtitle {
            p.send(Event::Cmd(Arc::new(CmdEvent::ClearTitle { reset: true })));
        } else {
            p.send(Event::Cmd(Arc::new(CmdEvent::Title { kind, text: crate::text::Text::plain(" ") })));
        }
    }
}

impl Sim {
    /// Whether a Bedrock player with Java's look has something alive in the crosshair that is
    /// near enough to hit: Java's indicator then says that the weapon is ready.
    pub(super) fn indicator_aims(&self, id: i32) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| p.has_look && p.touch.target != 0) else { return false };
        let bb = if let Some(o) = self.players.get(&p.touch.target) {
            (o.alive() && o.gamemode != 3).then(|| o.bb())
        } else {
            self.mobs.list.get(&p.touch.target).filter(|m| !m.removed && !m.dead && m.t.has(mob::types::MobType::LIVING)).map(|m| m.bb())
        };
        bb.is_some_and(|bb| in_entity_reach(p, &bb, &Rules { reach_buffer: 0.0, ..self.s.combat }))
    }

    /// A hit's sound. Java: everyone around, the attacker too (`playSound(null, ..)`).
    /// Bedrock: everyone but the attacker `by`, whose own client makes it (Mojang's server
    /// sends it to the others only, as a sound of the player entity).
    fn melee_sound(&self, by: i32, pos: [f64; 3], java: &'static str, bedrock: &'static str) {
        // (Where they are by now: a hit may have broken what they sat in.)
        let pos = self.players.get(&by).map_or(pos, |p| [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        if !bedrock.is_empty() {
            // Mojang's Bedrock server places it at the middle of the attacker.
            let mid = [pos[0], pos[1] + 0.9, pos[2]];
            self.broadcast_near_except(Some(by), pos, 16.0, Event::PlayerSound { id: by, pos: mid, name: bedrock, extra: -1 });
        }
    }

    /// Mojang's Bedrock server lets the others hear the blow that takes a painting or a cushion
    /// down (Java has only the thing's own sound).
    pub(super) fn attached_hit_sound(&self, by: i32) {
        let Some(p) = self.players.get(&by) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        self.broadcast_near_except(Some(by), pos, 16.0, Event::PlayerSound { id: by, pos: [pos[0], pos[1] + 0.9, pos[2]], name: "attack.strong", extra: -1 });
    }

    /// The attacker's side of `Player.attack`: is the target in reach, how hard is the
    /// swing, is it critical, a sprint hit, a sweep. Restarts the attack cooldown. `ty` is
    /// the target's mob type (`None`: a player), `living` whether it is a living entity.
    pub(super) fn melee_begin(&mut self, id: i32, target: i32, bb: &Aabb, ty: Option<u16>, living: bool) -> Option<Hit> {
        let rules = self.s.combat;
        // A riptide spin attack hits with its own damage and the trident (`Player.attack`).
        let spin = self.eng.spin_attack.take();
        // What data packs' enchantments on the weapon make of it.
        let fx = if crate::game::enchant_fx::any() { self.fx_melee(id, target, spin.as_ref()) } else { None };
        let world = self.world.clone();
        let tick = self.tick;
        let a = self.players.get_mut(&id)?;
        if a.dead || a.gamemode == 3 {
            return None;
        }
        // `handleAttack`: out of reach, nothing happens (the cooldown keeps running too).
        if !in_entity_reach(a, bb, &rules) || rules.cooldown && super::spear::too_early(a, a.inv.held()) {
            return None;
        }
        let weapon = spin.as_ref().map_or_else(|| a.inv.held().clone(), |s| s.1.clone());
        let info = weapon.info();
        let attr_damage = spin.as_ref().map_or_else(|| a.attr(attr::ATTACK_DAMAGE) as f32, |s| s.0);
        // Bedrock's weapons differ from Java's by a fixed amount each; an item whose damage a
        // component sets keeps what it says.
        let bedrock_item_delta = match (&spin, weapon.component("attribute_modifiers")) {
            (None, None) => combat::bedrock_attack_damage(info.name).map_or(0.0, |b| b - (1.0 + info.attack_damage)),
            _ => 0.0,
        };
        let scale = combat::charge(&rules, a.attack_ticker, a.attr(attr::ATTACK_SPEED));
        a.attack_ticker = 0; // `onAttack`
        a.melee.meter_armed = true;
        let pos = a.snap.pos;
        let feet = world.get_block(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        let known = if tick.saturating_sub(a.melee.known_tick) <= 1 { a.melee.known } else { [0.0; 3] };
        let smash = (spin.is_none() && info.name == "mace" && super::mace::can_smash(a)).then_some(a.fall_distance);
        let input = combat::SwingIn {
            attr_damage,
            bedrock_item_delta,
            enchant_bonus: fx.as_ref().map_or_else(|| enchant_bonus(rules.damage, &weapon, ty), |f| f.bonus),
            smash_bonus: smash.map_or(0.0, |f| combat::smash_bonus(rules.damage, f, weapon.enchantment("density")) + fx.as_ref().map_or(0.0, |x| x.per_block * f as f32)),
            scale,
            // A Bedrock client can hold its sprint flag while standing still, which a Java
            // client cannot; Mojang's Bedrock server gives no sprint hit then either.
            sprinting: a.sprinting && (a.snap.edition == Edition::Java || known[0] * known[0] + known[2] * known[2] > 1e-6),
            falling: a.fall_distance > 0.0,
            on_ground: a.on_ground(),
            climbing: tags().block("climbable").is_some_and(|t| t.contains(registry().block_index(feet))),
            in_water: a.env.in_water || is_water(feet),
            blind: a.effect(effect::BLINDNESS).is_some(),
            riding: a.vehicle.is_some(),
            target_living: living,
            sword: weapon.in_tag("swords"),
            known_speed_sq: known[0] * known[0] + known[2] * known[2],
            move_speed: a.attr(attr::MOVEMENT_SPEED),
        };
        let sw = combat::swing(&rules, &input);
        let r = (pos.yaw as f64).to_radians();
        let hit = Hit {
            sw,
            apos: [pos.x, pos.y, pos.z],
            look: [r.sin(), -r.cos()],
            knock_level: fx.as_ref().map_or_else(|| weapon.enchantment("knockback"), |f| f.knock as u8),
            knock: fx.as_ref().map_or_else(|| a.attr(attr::ATTACK_KNOCKBACK) as f32 + weapon.enchantment("knockback") as f32, |f| f.knock),
            fire: weapon.enchantment("fire_aspect"),
            kind: weapon.blow_kind(smash.as_ref().map(|_| DamageKind::MaceSmash), DamageKind::PlayerAttack),
            smash,
            survival: a.survival_like(),
            lives: living || ty.is_some_and(|t| mob::types::get(t).has(MobType::LIVING)),
            sharp: enchant_bonus(rules.damage, &weapon, None),
            weapon,
        };
        if !sw.strikes {
            return None;
        }
        if sw.sprint_knock {
            // Bedrock has one hit sound, which the hit itself plays.
            self.melee_sound(id, hit.apos, "entity.player.attack.knockback", "");
        }
        Some(hit)
    }

    /// After the hit: the sweep, the sounds and sparkles, and what it cost the attacker.
    /// `bb` is the target's box, `before` the health it had, if it is a living being. (All in the
    /// order of `Player.attack`: functions of data packs are run on the way.)
    pub(super) fn melee_end(&mut self, id: i32, h: &Hit, hurt: bool, target: i32, bb: &Aabb, before: Option<f32>) {
        if !hurt {
            // Mojang's Bedrock server plays its hit sound for a hit that did nothing too.
            // (And for one a shield stopped.)
            let stopped = self.eng.last_block == Some((target, self.tick));
            let bedrock = if stopped || self.s.combat.damage == Flavor::Bedrock { "attack.strong" } else { "attack.nodamage" };
            self.melee_sound(id, h.apos, "entity.player.attack.nodamage", bedrock);
            return;
        }
        if h.knock_extra() > 0.0
            && let Some(a) = self.players.get_mut(&id)
        {
            (a.melee.server_vel[0], a.melee.server_vel[2]) = (a.melee.server_vel[0] * 0.6, a.melee.server_vel[2] * 0.6);
            // (A Java client stops too, and says so; a Bedrock player runs on.)
            if a.sprinting && a.snap.edition == Edition::Java {
                a.sprinting = false;
                a.refresh_attrs();
                self.plugin_sprint(id, false);
            }
        }
        if h.sw.sweep {
            self.melee_sweep(id, target, bb, h);
        }
        if h.sw.crit {
            self.melee_sound(id, h.apos, "entity.player.attack.crit", "attack.critical");
            self.broadcast(Event::Crit { id: target, magic: false });
        } else if !h.sw.sweep {
            // Bedrock has one hit sound; a weak hit (not recharged) gets the miss sound so
            // that Bedrock players hear the difference too.
            match h.sw.full {
                true => self.melee_sound(id, h.apos, "entity.player.attack.strong", "attack.strong"),
                false => self.melee_sound(id, h.apos, "entity.player.attack.weak", "attack.nodamage"),
            }
        }
        if h.sw.magic > 0.0 {
            self.broadcast(Event::Crit { id: target, magic: true });
        }
        self.sets_last_hurt(id, target, before.is_some());
        if let Some(fall) = h.smash {
            self.mace_smash(id, h, fall, target, bb);
        }
        let used = h.lives && self.weapon_is_used(id, &h.weapon);
        self.post_attack(target, &mob::Damage::by(h.kind, id), None);
        let Some(a) = self.players.get_mut(&id) else { return };
        if h.smash.is_some() {
            // (Only now: Wind Burst asks how far it was.)
            a.end_fall();
        }
        let slot = a.inv.selected;
        if used && h.survival {
            self.weapon_wears(id, slot, &h.weapon);
        }
        self.blow_counts(id, target, before);
    }

    /// `LivingEntity.setLastHurtMob`: whom the wolves of this player go for.
    pub(super) fn sets_last_hurt(&mut self, id: i32, target: i32, lives: bool) {
        let now = self.world.game_time();
        if let Some(a) = self.players.get_mut(&id) {
            a.hurt_mob = lives.then_some((target, now));
        }
    }

    /// `ItemStack.hurtEnemy`: a weapon that hit something alive (a boat, a crystal or an item
    /// frame does not count) was used. Whether it is a weapon.
    pub(super) fn weapon_is_used(&mut self, id: i32, weapon: &ItemStack) -> bool {
        let is = weapon.whole("weapon").is_some();
        if is {
            self.award_item_stat(id, crate::game::stats::USED, weapon.id, 1);
        }
        is
    }

    /// `ItemStack.postHurtEnemy`: and it wears.
    pub(super) fn weapon_wears(&mut self, id: i32, slot: usize, weapon: &ItemStack) {
        let wear = weapon.wear_per_hit();
        if let Some(a) = self.players.get_mut(&id)
            && wear > 0
            && a.inv.slots[slot].id == weapon.id
        {
            damage_item(a, slot, wear);
            self.adv_worn(id);
        }
    }

    /// `Player.damageStatsAndHearts`, and what a blow costs: the statistic counts the health
    /// someone living lost, who had `before`.
    pub(super) fn blow_counts(&mut self, id: i32, target: i32, before: Option<f32>) {
        if let Some(before) = before {
            let now = self.players.get(&target).map(|p| p.health).or_else(|| Some(self.mobs.list.get(&target)?.health));
            self.dealt_stats(id, target, before - now.unwrap_or(0.0).max(0.0));
        }
        if let Some(a) = self.players.get_mut(&id) {
            a.add_exhaustion(0.1);
        }
    }

    /// A player as Bedrock's knockback rule sees it. The real motion counts: how the client
    /// last moved, after a tick of friction and gravity as Mojang's Bedrock server holds it (a
    /// walker's 0.2 blocks a tick are a velocity of 0.11; a standing player is pulled down at
    /// 0.0784).
    pub(super) fn knock_target_bedrock(&self, id: i32) -> Option<combat::Target> {
        let p = self.players.get(&id)?;
        let on_ground = p.snap.pos.on_ground;
        let k = if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] };
        let friction = if on_ground { 0.6 * 0.91 } else { 0.91 };
        let vel = [k[0] * friction, if on_ground { -0.0784 } else { (k[1] - 0.08) * 0.98 }, k[2] * friction];
        Some(combat::Target { vel, on_ground, resistance: p.attr(attr::KNOCKBACK_RESISTANCE).clamp(0.0, 1.0) })
    }

    /// Bedrock's knockback rule for a player that was hit from `apos` by someone looking along
    /// `look`, in place of Java's push that came with the hurt (`old`: the speed before it).
    pub(super) fn knock_player_bedrock(&mut self, target: i32, apos: [f64; 3], look: [f64; 2], sprint: bool, level: u8, old: [f64; 3]) {
        let Some(t) = self.knock_target_bedrock(target) else { return };
        let Some(p) = self.players.get_mut(&target) else { return };
        let away = combat::unit(p.snap.pos.x - apos[0], p.snap.pos.z - apos[2], [-look[0], -look[1]]);
        let v = combat::knockback_bedrock(&t, away, sprint, level);
        p.melee.server_vel = old;
        p.melee.owed = combat::Owed::Nothing;
        if v != t.vel {
            let v = self.blow_says(t.vel, v);
            if let Some(p) = self.players.get(&target).filter(|_| v != t.vel) {
                p.send(Event::Velocity(v));
            }
        }
        self.blow_is_over();
    }

    /// `Player.causeExtraKnockback` against a player: thrown on by `power`, the way the
    /// attacker looks. When the hit counted in full the client is told at once, and the
    /// server forgets the whole push (`old`: the speed before the hit).
    pub(super) fn knock_player_on(&mut self, target: i32, power: f64, look: [f64; 2], old: [f64; 3]) {
        self.knock_player(target, power, look[0], look[1]);
        self.blow_is_told();
        if let Some(p) = self.players.get_mut(&target)
            && p.tell_speed()
        {
            p.melee.server_vel = old;
        }
    }

    /// A player hits another (vanilla `Player.attack` against a player).
    pub(super) fn attack_player(&mut self, id: i32, target: i32) {
        if id == target {
            return;
        }
        let Some(dim) = self.players.get(&id).map(|a| a.snap.dim) else { return };
        let Some(t) = self.players.get(&target) else { return };
        if t.body_gone() || t.gamemode == 3 || t.snap.dim != dim {
            return;
        }
        let bb = t.bb();
        let (old, before) = (t.melee.server_vel, t.health);
        let Some(h) = self.melee_begin(id, target, &bb, None, true) else { return self.post_piercing(id) };
        let outer = self.blow_begins(target, Some(id), KnockbackCause::Blow);
        let hurt = self.hurt(target, h.sw.total, h.kind, Some(id), 0.0);
        if hurt {
            match self.s.combat.knockback {
                Flavor::Java => self.knock_player_on(target, h.knock_extra() as f64 * 0.5, h.look, old),
                Flavor::Bedrock => self.knock_player_bedrock(target, h.apos, h.look, h.sw.sprint_knock, h.knock_level, old),
            }
            if h.fire > 0 {
                self.ignite_player(target, h.fire as i32 * 80, Lit::by(FireCause::Blow, Some(id)));
            }
        } else if self.s.combat.knockback == Flavor::Bedrock && self.eng.last_block == Some((target, self.tick)) {
            // Bedrock: a shield throws the attacker back.
            if let (Some(me), Some(t)) = (self.knock_target_bedrock(id), self.players.get(&target)) {
                let away = combat::unit(h.apos[0] - t.snap.pos.x, h.apos[2] - t.snap.pos.z, h.look);
                let v = combat::shield_recoil_bedrock(&me, away);
                let blow = self.blow_begins(id, Some(target), KnockbackCause::Shield);
                let v = self.blow_says(me.vel, v);
                self.blow_ends(blow);
                if let Some(a) = self.players.get(&id).filter(|_| v != me.vel) {
                    a.send(Event::Velocity(v));
                }
            }
        }
        self.blow_ends(outer);
        self.melee_end(id, &h, hurt, target, &bb, Some(before));
        self.post_piercing(id);
    }

    /// Set a player on fire for at least `ticks` (Fire Aspect), also where the fire will not
    /// hurt or last.
    pub(super) fn ignite_player(&mut self, id: i32, ticks: i32, lit: Lit) {
        if let Some(p) = self.players.get_mut(&id).filter(|_| ticks > 0) {
            super::environment::ignite_for(p, ticks, Some(lit));
        }
    }

    /// The extra push of a hit on a mob, after the mob's own hurt knockback: Java's goes
    /// where the attacker looks, Bedrock's away from where it stands.
    pub(super) fn melee_knock_mob(m: &mut mob::Mob, h: &Hit, rules: &Rules, blow: Option<mob::combat::Blow>) {
        match rules.knockback {
            Flavor::Java => {
                let extra = h.knock_extra();
                if extra > 0.0 && !m.t.has(mob::MobType::LIVING) {
                    // (Boats, carts and the like are pushed: `Entity.push`.)
                    let by = extra as f64 * 0.5;
                    m.mark_moved();
                    m.vel = [m.vel[0] - h.look[0] * by, m.vel[1] + 0.1, m.vel[2] - h.look[1] * by];
                } else if extra > 0.0 {
                    mob::combat::knockback(m, extra as f64 * 0.5, h.look[0], h.look[1], blow);
                }
            }
            Flavor::Bedrock => {
                let f = if h.sw.sprint_knock { 0.4 } else { 0.0 } + 0.46 * h.knock_level as f64;
                if f > 0.0 {
                    mob::combat::knockback(m, f, h.apos[0] - m.pos[0], h.apos[2] - m.pos[2], blow);
                }
            }
        }
    }

    /// `Player.doSweepAttack`: everyone living within a block of the target (and three of
    /// the attacker) takes 1 damage plus the Sweeping Edge share, and a push along the swing.
    fn melee_sweep(&mut self, id: i32, target: i32, bb: &Aabb, h: &Hit) {
        self.melee_sound(id, h.apos, "entity.player.attack.sweep", "attack.strong");
        let rules = self.s.combat;
        let d = mob::Damage::by(h.kind, id);
        let Some(a) = self.players.get(&id) else { return };
        let ratio = a.attr(attr::SWEEPING_DAMAGE_RATIO) as f32;
        let (my_team, dim) = (self.teams().team_of(&a.snap.name).map(|t| t.name.clone()), a.snap.dim);
        let area = bb.inflate(1.0, 0.25, 1.0);
        let near = |pos: [f64; 3]| (pos[0] - h.apos[0]).powi(2) + (pos[1] - h.apos[1]).powi(2) + (pos[2] - h.apos[2]).powi(2) < 9.0;
        // Players, in id order.
        let mut players: Vec<i32> = self
            .players
            .values()
            .filter(|p| {
                let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
                p.snap.id != id
                    && p.snap.id != target
                    && !p.dead
                    && p.gamemode != 3
                    && p.snap.dim == dim
                    && near(pos)
                    && p.bb().intersects(&area)
            })
            .filter(|p| my_team.is_none() || self.teams().team_of(&p.snap.name).map(|t| &t.name) != my_team.as_ref())
            .map(|p| p.snap.id)
            .collect();
        players.sort_unstable();
        if self.s.pvp {
            for pid in players {
                let old = self.players.get(&pid).map_or([0.0; 3], |p| p.melee.server_vel);
                let own = self.fx_blow(What::Damage, &h.weapon, pid, &d, 1.0 + ratio * h.sw.base);
                let dmg = own.map_or_else(|| combat::sweep_damage(ratio, h.sw.base, h.sharp, h.sw.scale), |v| v * h.sw.scale);
                let outer = self.blow_begins(pid, Some(id), KnockbackCause::Sweep);
                if self.hurt(pid, dmg, h.kind, Some(id), 0.0) {
                    // The hurt's own push, then 0.4 along the swing.
                    match rules.knockback {
                        Flavor::Java => self.knock_player(pid, mob::combat::KNOCKBACK, h.look[0], h.look[1]),
                        Flavor::Bedrock => self.knock_player_bedrock(pid, h.apos, h.look, false, 0, old),
                    }
                    self.post_attack(pid, &d, None);
                }
                self.blow_ends(outer);
            }
        }
        // Mobs: the map is in id order. (The dying count too: a guardian's spines still prick.)
        let mobs: Vec<(i32, u16)> = self
            .mobs
            .list
            .iter()
            .filter(|(mid, m)| **mid != target && !m.removed && m.t.has(MobType::LIVING) && near(m.pos) && m.bb().intersects(&area))
            .filter(|(_, m)| my_team.is_none() || m.team.as_deref() != my_team.as_deref())
            .map(|(mid, m)| (*mid, m.ty))
            .collect();
        let me = self.players.get(&id).map(|p| super::mobs::player_ent(p, self.world.game_time()));
        for (mid, ty) in mobs {
            let own = self.fx_blow(What::Damage, &h.weapon, mid, &d, 1.0 + ratio * h.sw.base);
            let dmg = own.map_or_else(|| combat::sweep_damage(ratio, h.sw.base, enchant_bonus(rules.damage, &h.weapon, Some(ty)), h.sw.scale), |v| v * h.sw.scale);
            let outer = self.blow_begins(mid, Some(id), KnockbackCause::Sweep);
            if self.hurt_mob(mid, dmg, h.kind, Some(id)) {
                if let Some(m) = self.mobs.list.get_mut(&mid) {
                    let blow = me.as_ref().map(|e| mob::combat::Blow::by(e, dmg, false));
                    mob::combat::knockback(m, mob::combat::KNOCKBACK, h.look[0], h.look[1], blow);
                }
                self.post_attack(mid, &d, None);
            }
            self.blow_ends(outer);
        }
        // The arc, a block in front of the attacker at half its height.
        if let Some(ty) = particle::by_name("minecraft:sweep_attack")
            && let Ok(p) = particle::parse(ty, None)
        {
            // (`Mth.sin` and `Mth.cos` of where it looks.)
            let yaw = self.players.get(&id).map_or(0.0, |p| p.snap.pos.yaw) * mob::DEG;
            let (dx, dz) = (-mob::sin(yaw) as f64, mob::cos(yaw) as f64);
            let tall = self.players.get(&id).map_or(1.8, |p| p.height());
            let pos = [h.apos[0] + dx, h.apos[1] + tall * 0.5, h.apos[2] + dz];
            self.broadcast_near(
                pos,
                32.0,
                Event::Cmd(Arc::new(CmdEvent::Particle { particle: p, force: false, pos, delta: [dx as f32, 0.0, dz as f32], speed: 0.0, count: 0 })),
            );
        }
    }
}
