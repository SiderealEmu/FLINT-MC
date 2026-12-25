//! What plugins have to say in a fight: how far a blow throws somebody (`on-knockback`), whether
//! they catch fire (`on-ignite`), whether they die of it (`on-dying`), and how soon the next blow
//! counts; breath and golden hearts.

use super::environment::FIRE_IMMUNE_TICKS;
use super::{Sim, attribute, plugins};
use crate::game::DamageKind;
use crate::game::combat::Owed;
use crate::game::mob::{self, Damage, MobType};
use crate::game::player::{MAX_AIR, Player};
use crate::nbt::Tag;
use crate::plugin::{self as pl, Dying, Ev, FireCause, KnockbackCause, Say};

/// In a mob's custom data: for how long after a blow another one does nothing, in ticks.
const REST: &str = "flint:rest_after_hurt";
/// The golden hearts plugins give need room under `max_absorption`.
const ROOM: &str = "flint:absorption";
/// `LivingEntity.invulnerableTime` counts down from so much above the rest.
const FLASH: u32 = 10;

/// What set somebody alight who did not burn, until plugins are asked about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lit {
    pub cause: FireCause,
    pub by: Option<i32>,
}

impl Lit {
    pub fn by(cause: FireCause, by: Option<i32>) -> Lit {
        Lit { cause, by }
    }
}

impl From<FireCause> for Lit {
    fn from(cause: FireCause) -> Lit {
        Lit { cause, by: None }
    }
}

/// A blow, from the harm it does to the last push that comes with it: one knockback for plugins.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    target: i32,
    by: Option<i32>,
    cause: KnockbackCause,
    /// The speed of whom it hits before it, and whether their client was owed it.
    before: [f64; 3],
    owed: Owed,
    /// Plugins had their say, and the client knows.
    over: bool,
}

/// The blow that was going on when another one began.
#[must_use]
pub(super) struct Outer(Option<Option<Blow>>);

fn vec3(v: [f64; 3]) -> pl::Vec3 {
    pl::Vec3 { x: v[0], y: v[1], z: v[2] }
}

/// How long a mob rests after a blow.
pub fn rest_of(m: &mob::Mob) -> u32 {
    m.custom_data.as_ref().and_then(|c| c.int(REST)).map_or(FLASH, |t| (t as u32).min(200))
}

impl Player {
    /// Whether they still rest from the last blow, so that only a stronger one counts.
    pub(super) fn rests(&self) -> bool {
        self.invulnerable > FLASH && self.rest_after_hurt != Some(0)
    }

    /// A blow counted in full: the rest begins.
    pub(super) fn rest_begins(&mut self) {
        self.invulnerable = FLASH + self.rest_after_hurt.unwrap_or(FLASH);
        self.hurt_time = 10;
    }
}

impl Sim {
    // ---------- knockback ----------

    /// A blow falls on `target`: what throws them until `blow_ends` is one push.
    pub(super) fn blow_begins(&mut self, target: i32, by: Option<i32>, cause: KnockbackCause) -> Outer {
        if !self.plugins.wants(Ev::Knockback) || self.plugins.blow.is_some_and(|b| b.target == target) {
            return Outer(None);
        }
        let Some((before, owed)) = self.speed_and_debt(target) else { return Outer(None) };
        Outer(Some(self.plugins.blow.replace(Blow { target, by, cause, before, owed, over: false })))
    }

    /// The same for harm that says itself what it is.
    pub(super) fn harm_begins(&mut self, target: i32, d: &Damage) -> Outer {
        let cause = match d {
            d if d.kind.is_projectile() => KnockbackCause::Shot,
            Damage { attacker: Some(_), .. } => KnockbackCause::Blow,
            _ => KnockbackCause::Other,
        };
        self.blow_begins(target, d.attacker, cause)
    }

    pub(super) fn blow_ends(&mut self, outer: Outer) {
        if let Some(outer) = outer.0 {
            self.blow_throws();
            self.plugins.blow = outer;
        }
    }

    /// Whoever the blow hits has the speed now that it gives them. Plugins are asked, and it
    /// becomes what they say.
    fn blow_throws(&mut self) {
        let Some(b) = self.plugins.blow.filter(|b| !b.over) else { return };
        let Some((now, _)) = self.speed_and_debt(b.target) else { return };
        let then = self.blow_says(b.before, now);
        if then == now {
            return;
        }
        if let Some(p) = self.players.get_mut(&b.target) {
            p.melee.server_vel = then;
            p.tracker.force = true;
            // (Somebody who stays where they are is told nothing: a client that hears of a speed
            // stops short.)
            p.melee.owed = if then == b.before { b.owed } else { Owed::Push };
        } else if let Some(m) = self.mobs.list.get_mut(&b.target) {
            m.mark_moved();
            m.vel = then;
        }
    }

    /// The speed after the blow, which would take whom it hits from `from` to `to`.
    pub(super) fn blow_says(&mut self, from: [f64; 3], to: [f64; 3]) -> [f64; 3] {
        let Some(b) = self.plugins.blow.filter(|b| !b.over && from != to) else { return to };
        let Some(e) = self.api_entity(b.target) else { return to };
        let push = [0, 1, 2].map(|i| to[i] - from[i]);
        match self.with_plugins(|rt, h| rt.on_knockback(h, &e, vec3(push), b.cause, b.by)) {
            None | Some(Say::Usual) => to,
            Some(Say::Nothing) => from,
            Some(Say::Other(v)) => [from[0] + v.x, from[1] + v.y, from[2] + v.z],
        }
    }

    /// The client of whom the blow hits is told at once: plugins have their say before.
    pub(super) fn blow_is_told(&mut self) {
        self.blow_throws();
        self.blow_is_over();
    }

    pub(super) fn blow_is_over(&mut self) {
        if let Some(b) = &mut self.plugins.blow {
            b.over = true;
        }
    }

    /// Bedrock's rules reckon from another speed than the one the server has.
    pub(super) fn blow_starts_from(&mut self, id: i32, speed: [f64; 3]) {
        if let Some(b) = self.plugins.blow.as_mut().filter(|b| b.target == id) {
            b.before = speed;
        }
    }

    fn speed_and_debt(&self, id: i32) -> Option<([f64; 3], Owed)> {
        if let Some(p) = self.players.get_near(&id) {
            return Some((p.melee.server_vel, p.melee.owed));
        }
        self.mobs.list.get(&id).filter(|m| !m.removed && m.t.has(MobType::LIVING)).map(|m| (m.vel, Owed::Nothing))
    }

    // ---------- fire ----------

    /// Whoever has begun to burn since the last time: plugins are asked, before it hurts and before
    /// anybody sees it.
    pub(super) fn plugins_mind_fires(&mut self) {
        if !self.plugins.wants(Ev::Ignite) {
            return;
        }
        let mut lit: Vec<i32> = self.players.values().filter(|p| p.env.lit.is_some()).map(|p| p.snap.id).collect();
        lit.sort_unstable();
        // (Going through all mobs, displays among them, twice a tick would cost more than most plugins.
        // But one that caught fire in a thought is here only after its turn, and one may come from
        // another level or area: so they are looked for until the next tick is over.)
        let so_far = mob::motion::lit_so_far();
        let (heard, looks) = &mut self.mobs.lit_heard;
        if *heard != so_far {
            (*heard, *looks) = (so_far, 4);
        }
        if *looks > 0 {
            *looks -= 1;
            lit.extend(self.mobs.list.iter().filter(|(_, m)| m.lit.is_some()).map(|(id, _)| *id));
        }
        for id in lit {
            self.plugins_mind_fire(id);
        }
    }

    /// The same for one of them, right where they catch fire.
    pub(super) fn plugins_mind_fire(&mut self, id: i32) {
        if !self.plugins.wants(Ev::Ignite) {
            return;
        }
        let (lit, ticks) = match (self.players.get_mut(&id), self.mobs.list.get_mut(&id)) {
            (Some(p), _) => (p.env.lit.take(), p.env.fire),
            (_, Some(m)) => (m.rare_mut().and_then(|r| r.lit.take()), m.fire_ticks),
            _ => return,
        };
        let Some(lit) = lit.filter(|_| ticks > 0) else { return };
        let Some(e) = self.api_entity(id) else { return };
        let then = match self.with_plugins(|rt, h| rt.on_ignite(h, &e, ticks as u32, lit.cause, lit.by)) {
            None | Some(Say::Usual) => return,
            Some(Say::Nothing) => 0,
            Some(Say::Other(n)) => n.min(i32::MAX as u32 / 2) as i32,
        };
        if let Some(p) = self.players.get_mut(&id) {
            // (Flames take a second then to set them alight, as they do at first.)
            p.env.fire = if then == 0 { -FIRE_IMMUNE_TICKS } else { then };
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.fire_ticks = then;
        }
    }

    // ---------- death ----------

    /// Somebody has no health left. `totem`: what would save them.
    fn plugin_dying(&mut self, id: i32, d: &Damage, totem: Option<&crate::game::item::ItemStack>) -> Dying {
        if d.kind == DamageKind::Kill || !self.plugins.wants(Ev::Dying) {
            return Dying::Usual;
        }
        let Some(e) = self.api_entity(id) else { return Dying::Usual };
        let totem = totem.and_then(plugins::api_stack);
        let cause = d.kind.id();
        self.with_plugins(|rt, h| rt.on_dying(h, &e, &cause, d.attacker, totem.as_ref())).unwrap_or(Dying::Usual)
    }

    /// A player is about to die: whether something saves them.
    pub(super) fn player_is_saved(&mut self, id: i32, blow: &Damage, heard: bool) -> bool {
        let totem =
            if blow.kind.bypasses_invulnerability() { None } else { self.players.get(&id).and_then(|p| Some(p.inv.slots[super::effects::totem(p)?].clone())) };
        match self.plugin_dying(id, blow, totem.as_ref()) {
            Dying::Usual => self.use_totem(id, blow.kind),
            Dying::Dies => false,
            Dying::Saved(health) => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.health = health.min(p.max_health());
                    p.health_dirty = true;
                }
                if heard {
                    self.player_hurt_sound(id, blow.kind, false);
                }
                true
            }
        }
    }

    /// The same for a mob, whose death waits for the answer (`Cx::ask_dying`).
    pub(super) fn mob_is_dying(&mut self, id: i32, d: Damage, full: bool) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed && !m.dead && m.health <= 0.0) else { return };
        let totem = if d.kind.bypasses_invulnerability() { None } else { mob::combat::totem(m).map(|s| m.equipment[s].clone()) };
        let end = self.plugin_dying(id, &d, totem.as_ref());
        self.with_mob(id, |m, cx| {
            cx.ask_dying = false;
            if let Dying::Saved(health) = end {
                m.set_health(health);
            }
            mob::combat::dies_or_cries(m, cx, d, full, end != Dying::Dies);
        });
    }

    // ---------- what plugins ask for ----------

    pub(super) fn plug_breath(&mut self, id: i32) -> Option<pl::Breath> {
        if !self.plug_find(id) {
            return None;
        }
        if let Some(p) = self.players.get(&id) {
            return Some(pl::Breath { left: p.env.air, most: MAX_AIR as u32 });
        }
        let m = self.mobs.list.get(&id).filter(|m| m.t.has(MobType::LIVING))?;
        Some(pl::Breath { left: m.air, most: m.b.max_air(m).max(0) as u32 })
    }

    pub(super) fn plug_set_breath(&mut self, id: i32, ticks: u32) -> Result<(), String> {
        let most = self.plug_breath(id).ok_or_else(|| format!("entity {id} does not breathe"))?.most;
        let air = ticks.min(most) as i32;
        if let Some(p) = self.players.get_mut(&id) {
            p.env.air = air;
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::motion::set_air(m, air);
        }
        Ok(())
    }

    pub(super) fn plug_absorption(&mut self, id: i32) -> f32 {
        if !self.plug_find(id) {
            return 0.0;
        }
        match (self.players.get(&id), self.mobs.list.get(&id)) {
            (Some(p), _) => p.absorption,
            (_, Some(m)) => m.absorption,
            _ => 0.0,
        }
    }

    pub(super) fn plug_set_absorption(&mut self, id: i32, half_hearts: f32) -> Result<(), String> {
        self.plug_alive(id)?;
        // Nobody can have any without room for them.
        self.own_modifier(id, attribute::MAX_ABSORPTION, ROOM, Some(half_hearts as f64).filter(|h| *h > 0.0));
        if let Some(p) = self.players.get_mut(&id) {
            p.absorption = half_hearts;
            p.health_dirty = true;
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            mob::combat::set_absorption(m, half_hearts);
        }
        Ok(())
    }

    pub(super) fn plug_rest(&mut self, id: i32) -> Option<u32> {
        self.plug_alive(id).ok()?;
        match self.players.get(&id) {
            Some(p) => Some(p.rest_after_hurt.unwrap_or(FLASH)),
            None => self.mobs.list.get(&id).map(|m| rest_of(m)),
        }
    }

    pub(super) fn plug_set_rest(&mut self, id: i32, ticks: Option<u32>) -> Result<(), String> {
        self.plug_alive(id)?;
        if let Some(p) = self.players.get_mut(&id) {
            p.rest_after_hurt = ticks;
        } else if let Some(m) = self.mobs.list.get_mut(&id) {
            m.keep_for_plugins(REST, ticks.map(|t| Tag::Int(t as i32)));
        }
        Ok(())
    }

    /// Whether `id` is a player or something else that lives, with its level the active one.
    fn plug_alive(&mut self, id: i32) -> Result<(), String> {
        let there = self.plug_find(id) && (self.players.contains_key(&id) || self.mobs.list.get(&id).is_some_and(|m| !m.removed && m.t.has(MobType::LIVING)));
        if there { Ok(()) } else { Err(format!("entity {id} is not alive")) }
    }
}
