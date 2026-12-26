//! What stands in for a disguised player on everybody else's screen (plugin API 0.90): a mob that is
//! in no world. It has the player's entity id, so whatever clients do to it they do to the player,
//! and it is told to them as any mob is (`mob::track`), on both editions.

use super::ItemStack;
use super::mob::data::{Particle, Value, flag};
use super::mob::track::{self, MobSpawn, MobUpdate, Tracker};
use super::mob::types_gen::{attr, base, id as ty, meta};
use super::mob::{self, Mob, MobType, slot};
use super::player::Player;
use crate::nbt::Tag;
use std::sync::Arc;

/// Bits of a living thing's flags (`LivingEntity.DATA_LIVING_ENTITY_FLAGS`).
const USING: u8 = 1;
const OFFHAND: u8 = 2;
const SPINS: u8 = 4;

pub struct Costume {
    /// As the plugin said it.
    pub asked: crate::plugin::Disguise,
    /// No disguise: a person for Java players alone, whose games would not show a player with this
    /// skin (`sim::plugin_skins`).
    pub face: bool,
    mob: Box<Mob>,
    /// Nobody has it: what the next one is told is where the player is then.
    fresh: bool,
    /// The name it was given last.
    named: Option<Arc<str>>,
    /// What others are told at the end of the tick.
    news: Vec<MobUpdate>,
}

/// Whether games can show a player as one of these.
pub fn can_be(t: u16) -> bool {
    let info = mob::types::get(t);
    // (A dragon's parts are entities of their own, with ids that follow its own.)
    (info.has(MobType::LIVING) || info.is_a(base::DISPLAY)) && !matches!(t, ty::PLAYER | ty::ENDER_DRAGON)
}

/// Which way a body faces a tick on, that `went` so far and whose head looks to `head`
/// (`LivingEntity.tick`, `tickHeadTurn`).
fn body_yaw(body: f32, head: f32, went: [f64; 2], swings: bool) -> f32 {
    let mut to = body;
    if went[0] * went[0] + went[1] * went[1] > 0.0025 {
        let way = (went[1].atan2(went[0]).to_degrees() - 90.0) as f32;
        let off = (mob::wrap_degrees(head) - way).abs();
        // Backwards, it still faces where it looks.
        to = if off > 95.0 && off < 265.0 { way - 180.0 } else { way };
    }
    if swings {
        to = head;
    }
    let turned = body + mob::wrap_degrees(to - body) * 0.3;
    let off = mob::wrap_degrees(head - turned);
    mob::wrap_degrees(if off.abs() > 50.0 { turned + off - off.signum() * 50.0 } else { turned })
}

impl Costume {
    pub fn new(asked: crate::plugin::Disguise, mob: Mob) -> Costume {
        Costume { asked, face: false, mob: Box::new(mob), fresh: true, named: None, news: Vec::new() }
    }

    /// Whether this player is shown it, and not the other as they are.
    pub fn is_for(&self, viewer: &Player) -> bool {
        let from_pack = matches!(self.asked.skin, Some(crate::plugin::NpcSkin::Custom(_)));
        !self.face || viewer.snap.edition == super::Edition::Java && (viewer.has_pack || !from_pack)
    }

    /// All the ids clients have of it, the player's own first.
    pub fn ids(&self) -> impl Iterator<Item = i32> + use<> {
        std::iter::once(self.mob.id).chain(mob::body::ids(&self.mob))
    }

    /// Nobody has it any more, as when the player goes to another world or comes back from the dead.
    pub fn put_off(&mut self) {
        self.fresh = true;
        self.news.clear();
    }

    /// The blocks to take the light of a mob with a shape of its own from, when it is time to look.
    pub fn wants_light(&mut self) -> Option<[[i32; 3]; 2]> {
        mob::body::wants_light(&mut self.mob)
    }

    pub fn set_light(&mut self, light: i32) {
        mob::body::set_light(&mut self.mob, light);
    }

    /// What its movements gave off in this tick (`mob::body::given_off`).
    pub fn given_off(&mut self, seed: impl FnMut() -> i64) -> Vec<(super::command_out::CmdEvent, [f64; 3], f64)> {
        mob::body::given_off(&mut self.mob, seed)
    }

    /// Some Java player sees it.
    pub fn watch(&mut self, watched: bool) {
        mob::body::watch(&mut self.mob, watched);
    }

    /// Put it where the player is, as they are now.
    fn follow(&mut self, p: &Player, spins: bool) {
        let m = &mut *self.mob;
        let (at, look) = (p.snap.pos, &p.snap.look);
        let to = [at.x, at.y, at.z];
        let went = [to[0] - m.pos[0], to[2] - m.pos[2]];
        (m.old_pos, m.pos, m.on_ground, m.vehicle) = (m.pos, to, at.on_ground, p.vehicle);
        let person = m.looks_like_a_person() || m.ty == ty::MANNEQUIN;
        if m.t.has(MobType::LIVING) {
            let swings = self.news.iter().any(|u| matches!(u, MobUpdate::Swing { .. }));
            m.body_yaw = if self.fresh { at.yaw } else { body_yaw(m.body_yaw, at.yaw, went, swings) };
            // (A person's own game turns their body by where they look, as a player's.)
            (m.yaw, m.head_yaw, m.pitch) = (if person { at.yaw } else { m.body_yaw }, at.yaw, at.pitch);
        }
        let flags = [
            (look.on_fire, flag::ON_FIRE),
            (look.stance.crouching, flag::CROUCHING),
            (look.stance.sprinting, flag::SPRINTING),
            (look.stance.swimming, flag::SWIMMING),
            (look.invisible, flag::INVISIBLE),
            (look.glowing, flag::GLOWING),
            (look.gliding, flag::FALL_FLYING),
        ];
        m.data.set_byte(meta::ENTITY_SHARED_FLAGS, flags.iter().filter(|f| f.0).fold(0, |all, f| all | f.1));
        m.data.set_int(meta::ENTITY_TICKS_FROZEN, look.frozen);
        let name = match &self.asked.name {
            Some(name) => Some(name.as_str()),
            None => Some(&**p.snap.shown_name.as_ref().unwrap_or(&p.snap.name)),
        }
        .filter(|n| !n.is_empty());
        if name != self.named.as_deref() {
            self.named = name.map(Into::into);
            m.set_custom_name(name.map(|n| Arc::new(Tag::String(n.to_string()))));
            m.data.set_bool(meta::ENTITY_CUSTOM_NAME_VISIBLE, name.is_some());
        }
        if !m.t.has(MobType::LIVING) {
            return;
        }
        let hands = p.using.as_ref().map_or(0, |u| USING | if u.hand == 0 { 0 } else { OFFHAND });
        m.data.set_byte(meta::LIVING_ENTITY_LIVING_ENTITY_FLAGS, hands | if spins { SPINS } else { 0 });
        let swirls: Vec<Particle> = look.particles.iter().map(|&(ty, c)| Particle { ty: ty as i32, color: c as i32 }).collect();
        if !matches!(m.data.get(meta::LIVING_ENTITY_EFFECT_PARTICLES), Value::Particles(had) if had[..] == swirls[..]) {
            m.data.set(meta::LIVING_ENTITY_EFFECT_PARTICLES, Value::Particles(swirls.into()));
        }
        m.data.set_bool(meta::LIVING_ENTITY_EFFECT_AMBIENCE, look.ambient);
        if person {
            m.data.set_int(meta::ENTITY_POSE, look.stance.pose as i32);
            m.data.set_int(meta::LIVING_ENTITY_ARROW_COUNT, look.arrows);
            m.data.set_int(meta::LIVING_ENTITY_STINGER_COUNT, look.stingers);
            m.data.set(meta::LIVING_ENTITY_SLEEPING_POS, Value::Pos(p.sleep.bed));
            m.attrs.set_base(attr::SCALE, p.attr(attr::SCALE));
        }
        let worn = p.snap.equipment.iter().zip([slot::MAINHAND, slot::OFFHAND, slot::FEET, slot::LEGS, slot::CHEST, slot::HEAD]);
        for (item, slot) in worn {
            if m.equipment[slot] != *item {
                m.equipment[slot] = ItemStack::clone(item);
                m.tracker.equipment = true;
            }
        }
        m.hurt_time = (m.hurt_time - 1).max(0);
        if p.dead && !m.dead {
            m.dead = true;
            m.set_health(0.0);
            self.news.push(MobUpdate::Event { id: m.id, event: 3 });
        }
    }

    /// What a new viewer gets, their own part of it last: the mob, and for a Java player the bones
    /// of one with a shape of its own.
    pub fn show(&mut self, p: &Player, spins: bool, java: bool) -> Vec<MobSpawn> {
        if self.fresh {
            if self.mob.dead && !p.dead {
                self.mob.dead = false;
                self.mob.set_health(self.mob.max_health());
                mob::body::revive(&mut self.mob);
            }
            self.follow(p, spins);
            self.mob.tracker = Tracker::start(&self.mob);
            // (All of that is told with it.)
            self.mob.data.take_dirty();
            self.news.clear();
            self.fresh = false;
        }
        if java {
            self.watch(true);
        }
        let mut list = vec![track::spawn(&self.mob)];
        if java {
            let at = p.snap.pos;
            mob::body::show(&self.mob, [at.x, at.y, at.z], &mut list);
        }
        list
    }

    /// They swung an arm.
    pub fn swing(&mut self, offhand: bool, motion: super::sim::arm::Motion) {
        if self.mob.t.has(MobType::LIVING) && !self.fresh {
            mob::body::swung(&mut self.mob);
            self.news.push(MobUpdate::Swing { id: self.mob.id, offhand, motion });
        }
    }

    /// Something hurt them.
    pub fn hurt(&mut self, kind: super::DamageKind, attacker: Option<i32>, direct: Option<i32>, pos: Option<[f64; 3]>) {
        if self.mob.t.has(MobType::LIVING) && !self.fresh {
            self.mob.hurt_time = 10;
            self.news.push(MobUpdate::Damage { id: self.mob.id, kind, attacker, direct, pos, at: None, deadly: false });
        }
    }

    /// A tick went by: what its viewers hear of it.
    pub fn tick(&mut self, p: &Player, spins: bool) -> Vec<MobUpdate> {
        if self.fresh {
            return Vec::new();
        }
        self.follow(p, spins);
        let mut out = std::mem::take(&mut self.news);
        track::changes(&mut self.mob, &mut out);
        out
    }
}
