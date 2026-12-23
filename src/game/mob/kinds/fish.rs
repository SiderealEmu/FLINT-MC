//! Fish (vanilla `AbstractFish` and its types): cod, salmon, pufferfish and tropical fish.
//!
//! A fish swims to a random spot now and then, flees players within eight blocks, and flops
//! about on land until it chokes. Cod, salmon and tropical fish gather in schools: one fish
//! leads and the others follow it. Followers know their leader; the leader only counts them,
//! so a fish that joins or leaves tells its leader (`Action::Tell`, after the tick).
//!
//! A pufferfish near anything that scares it blows itself up in two steps, and a puffed one
//! stings and poisons whatever touches it.

use crate::game::mob::scene::Kinds;
use super::super::combat;
use super::super::goal::Goal;
use super::super::goals::Targeting;
use super::super::goals::basic::{Panic, RandomStroll};
use super::super::goals::combat::AvoidEntity;
use super::super::goals::water::{FollowFlockLeader, random_swimming};
use super::super::nav::{MoveKind, NavKind, Op};
use super::super::scene::Ent;
use super::super::spawn::{Group, finalize_base};
use super::super::types_gen::{attr, base, id as ty, meta};
use super::super::{Action, Cx, Damage, HitSound, Mob, OnHit, rotlerp, types};
use super::{Behavior, Interact, Kind, animal, bucket, water};
use crate::game::banner::{DYES, dye_id};
use crate::game::effect::{self, Effect};
use crate::game::physics::Aabb;
use crate::game::{DamageKind, ItemStack};
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// What a fish keeps between ticks.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// The fish it follows.
    pub leader: Option<i32>,
    /// `schoolSize`: itself and the fish that follow it.
    pub school: i32,
    /// `TropicalFish.isSchool`: false for the odd one with a pattern of its own.
    is_school: bool,
    /// `Pufferfish.inflateCounter` and `deflateTimer`.
    inflate: i32,
    deflate: i32,
}

impl Default for State {
    fn default() -> State {
        State { leader: None, school: 1, is_school: true, inflate: 0, deflate: 0 }
    }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Fish(_)) {
        m.kind = Kind::Fish(State::default());
    }
    match &mut m.kind {
        Kind::Fish(s) => s,
        _ => unreachable!(),
    }
}

/// How this fish swims with others.
pub fn state(m: &Mob) -> State {
    match &m.kind {
        Kind::Fish(s) => *s,
        _ => State::default(),
    }
}

// ----- schools (`AbstractSchoolingFish`) -----

/// `getMaxSchoolSize`.
pub fn max_school(t: u16) -> i32 {
    if t == ty::SALMON { 5 } else { 8 }
}

/// `canBeFollowed`: leads a school with room for more.
pub fn can_be_followed(t: u16, s: &State) -> bool {
    s.school > 1 && s.school < max_school(t)
}

/// `hasFollowers`.
pub fn has_followers(m: &Mob) -> bool {
    state(m).school > 1
}

/// The living leader this fish follows (`isFollower`).
pub fn leader<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
    state(m).leader.and_then(|l| cx.scene.get(l)).filter(|l| l.alive())
}

/// `stopFollowing`.
pub fn stop_following(m: &mut Mob, cx: &mut Cx) {
    if let Some(id) = st(m).leader.take() {
        cx.push(Action::Tell { id, about: m.id, f: |m, _, _| st(m).school -= 1 });
    }
}

/// `addFollowers`, at the leader: take `fish` in while there is room, and tell it so.
pub fn recruit(m: &mut Mob, cx: &mut Cx, fish: i32) {
    let max = max_school(m.ty);
    let s = st(m);
    if s.school >= max {
        return;
    }
    s.school += 1;
    cx.push(Action::Tell { id: fish, about: m.id, f: join });
}

/// `startFollowing`, at the follower; the leader has counted it already. Fish that recruited
/// each other in one tick must not follow in a circle: of two that both have followers, only
/// the younger one joins.
fn join(m: &mut Mob, cx: &mut Cx, leader: i32) {
    let s = state(m);
    if s.leader.is_some() || (s.school > 1 && m.id < leader) {
        cx.push(Action::Tell { id: leader, about: m.id, f: |m, _, _| st(m).school -= 1 });
    } else {
        st(m).leader = Some(leader);
    }
}

/// The end of `AbstractSchoolingFish.finalizeSpawn`: the first of a group leads the rest.
fn join_group(m: &mut Mob, cx: &mut Cx, group: &mut Group) {
    if !group.started {
        group.started = true;
        group.leader = Some(m.id);
    } else if let Some(id) = group.leader.filter(|&l| l != m.id && l != 0) {
        st(m).leader = Some(id);
        cx.push(Action::Tell { id, about: m.id, f: |m, _, _| st(m).school += 1 });
    }
}

/// The end of `AbstractSchoolingFish.tick`: a leader left alone notices sooner or later.
fn count_school(m: &mut Mob, cx: &Cx) {
    if m.age > 1 && state(m).leader.is_some() && leader(m, cx).is_none() {
        st(m).leader = None;
    }
    if has_followers(m) && m.rng.int(200) == 1 {
        let area = m.bb().inflate(8.0, 8.0, 8.0);
        if cx.scene.near_of(&area, Kinds::One(m.ty)).filter(|e| e.ty == m.ty && !e.player && e.bb.intersects(&area)).take(2).count() <= 1 {
            st(m).school = 1;
        }
    }
}

// ----- shared by every fish -----

/// `FishMoveControl.tick`.
fn swim_towards(m: &mut Mob) {
    if m.water.eyes {
        m.vel[1] += 0.005;
    }
    if m.ai.mover.op != Op::MoveTo || m.ai.nav.done() {
        m.set_speed(0.0);
        return;
    }
    let target = (m.ai.mover.speed * m.attr(attr::MOVEMENT_SPEED)) as f32;
    let speed = m.speed + 0.125 * (target - m.speed);
    m.set_speed(speed);
    let w = m.ai.mover.wanted;
    let d = [w[0] - m.pos[0], w[1] - m.pos[1], w[2] - m.pos[2]];
    if d[1] != 0.0 {
        let dd = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        m.vel[1] += speed as f64 * (d[1] / dd) * 0.1;
    }
    if d[0] != 0.0 || d[2] != 0.0 {
        let yaw = super::super::angle_of(d[2], d[0]) - 90.0;
        m.yaw = rotlerp(m.yaw, yaw, 90.0);
        m.body_yaw = m.yaw;
    }
}

/// The names of `Salmon.Variant`, by id.
const SALMON_SIZES: [&str; 3] = ["small", "medium", "large"];

/// `TropicalFish.Pattern`: small fish (base 0) and large ones (base 1), six patterns each.
/// The packed id is the base and, eight bits up, the pattern.
pub const PATTERNS: [(&str, i32); 12] = [
    ("kob", 0),
    ("sunstreak", 1 << 8),
    ("snooper", 2 << 8),
    ("dasher", 3 << 8),
    ("brinely", 4 << 8),
    ("spotty", 5 << 8),
    ("flopper", 1),
    ("stripey", 1 | 1 << 8),
    ("glitter", 1 | 2 << 8),
    ("blockfish", 1 | 3 << 8),
    ("betty", 1 | 4 << 8),
    ("clayfish", 1 | 5 << 8),
];

/// `TropicalFish.packVariant`, from the names of a pattern and two dyes.
const fn pack(pattern: i32, body: i32, marks: i32) -> i32 {
    pattern | body << 16 | marks << 24
}

/// `TropicalFish.COMMON_VARIANTS` (pattern, body colour, pattern colour): nine fish in ten.
const COMMON: [(&str, &str, &str); 22] = [
    ("stripey", "orange", "gray"),
    ("flopper", "gray", "gray"),
    ("flopper", "gray", "blue"),
    ("clayfish", "white", "gray"),
    ("sunstreak", "blue", "gray"),
    ("kob", "orange", "white"),
    ("spotty", "pink", "light_blue"),
    ("blockfish", "purple", "yellow"),
    ("clayfish", "white", "red"),
    ("spotty", "white", "yellow"),
    ("glitter", "white", "gray"),
    ("clayfish", "white", "orange"),
    ("dasher", "cyan", "pink"),
    ("brinely", "lime", "light_blue"),
    ("betty", "red", "white"),
    ("snooper", "gray", "red"),
    ("blockfish", "red", "white"),
    ("flopper", "white", "yellow"),
    ("kob", "red", "white"),
    ("sunstreak", "gray", "white"),
    ("dasher", "cyan", "yellow"),
    ("flopper", "yellow", "yellow"),
];

/// The packed id of a pattern by name.
pub fn pattern_id(name: &str) -> Option<i32> {
    PATTERNS.iter().find(|p| p.0 == name).map(|p| p.1)
}

/// `Pattern.byId`: the name of a packed pattern id (kob for ids nothing has).
pub fn pattern_name(id: i32) -> &'static str {
    PATTERNS.iter().find(|p| p.1 == id).map_or("kob", |p| p.0)
}

/// A tropical fish's pattern, body colour and pattern colour (dye ids).
pub fn tropical_look(packed: i32) -> (&'static str, usize, usize) {
    (pattern_name(packed & 0xffff), (packed >> 16 & 15) as usize, (packed >> 24 & 15) as usize)
}

/// `TropicalFish.Variant` there and back: white for colours there are not, the first pattern.
fn settled_look(packed: i32) -> i32 {
    let dye = |v: i32| if v & 255 < 16 { v & 255 } else { 0 };
    pack(pattern_id(pattern_name(packed & 0xffff)).unwrap_or(0), dye(packed >> 16), dye(packed >> 24))
}

fn common_variant(i: i32) -> i32 {
    let (p, body, marks) = COMMON[i as usize];
    pack(pattern_id(p).unwrap_or(0), dye_id(body).unwrap_or(0) as i32, dye_id(marks).unwrap_or(0) as i32)
}

/// A pufferfish's size: 0 small, 1 half puffed, 2 full.
pub fn puff_state(m: &Mob) -> i32 {
    m.data.int(meta::PUFFERFISH_PUFF_STATE)
}

fn set_puff_state(m: &mut Mob, s: i32) {
    m.data.set_int(meta::PUFFERFISH_PUFF_STATE, s);
}

/// `Pufferfish.TARGETING_CONDITIONS`: anything alive but creative players and the sea's own.
fn scares(m: &mut Mob, cx: &Cx, e: &Ent) -> bool {
    e.living()
        && !(e.player && e.has(Ent::CREATIVE))
        && !animal::entity_in(e.ty, "not_scary_for_pufferfish")
        && Targeting::non_combat().ignore_invisibility().ignore_line_of_sight().test(m, cx, e)
}

fn scary_near(m: &mut Mob, cx: &Cx, area: &Aabb) -> Vec<Ent> {
    let near: Vec<Ent> = cx.scene.near(area).filter(|e| e.id != m.id && e.bb.intersects(area)).cloned().collect();
    near.into_iter().filter(|e| scares(m, cx, e)).collect()
}

/// `PufferfishPuffGoal`.
#[derive(Clone)]
struct Puff;

impl Goal for Puff {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let area = m.bb().inflate(2.0, 2.0, 2.0);
        !scary_near(m, cx, &area).is_empty()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        let s = st(m);
        (s.inflate, s.deflate) = (1, 0);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        st(m).inflate = 0;
    }
    goal_any!();
}

/// The part of `Pufferfish.tick` before the rest: swelling at once and fully after two
/// seconds, and going down after three and five.
fn puff(m: &mut Mob, cx: &mut Cx) {
    if !m.alive() || m.no_ai {
        return;
    }
    let (s, now) = (state(m), puff_state(m));
    let step = if s.inflate > 0 {
        st(m).inflate += 1;
        if now == 0 { Some((1, "entity.puffer_fish.blow_up")) } else { (s.inflate > 40 && now == 1).then_some((2, "entity.puffer_fish.blow_up")) }
    } else if now != 0 {
        st(m).deflate += 1;
        if s.deflate > 60 && now == 2 {
            Some((1, "entity.puffer_fish.blow_out"))
        } else {
            (s.deflate > 100 && now == 1).then_some((0, "entity.puffer_fish.blow_out"))
        }
    } else {
        None
    };
    if let Some((to, sound)) = step {
        // Bedrock has no sound for it.
        combat::make_sound(m, cx, sound, "");
        set_puff_state(m, to);
    }
}

/// `Pufferfish.touch` and `playerTouch`: a puffed fish stings what touches it.
fn sting(m: &mut Mob, cx: &mut Cx, e: &Ent) {
    let puffed = puff_state(m);
    if puffed == 0 || !cx.scene.teams().may_harm(&e.team, &m.team) {
        return;
    }
    // A player alone hears its own sting, through a game event.
    let sound = (!m.silent && !e.player).then(|| HitSound {
        java: "entity.puffer_fish.sting",
        bedrock: "",
        pos: m.pos,
        volume: 1.0,
        pitch: 1.0,
        source: m.b.sound_source(m),
        mob: Some((m.ty, false)),
    });
    cx.push(Action::Hurt {
        target: e.id,
        amount: (1 + puffed) as f32,
        damage: Damage { kind: DamageKind::MobAttack, attacker: Some(m.id), direct: Some(m.id), pos: Some(m.pos), breach: 0 },
        knockback: None,
        event_only: false,
        on_hit: OnHit {
            sound,
            effect: Some(Effect::new(effect::POISON, 60 * puffed, 0)),
            tell: (e.player && !m.silent).then_some((PUFFER_FISH_STING, 0.0)),
            ..OnHit::default()
        },
    });
}

/// `ClientboundGameEventPacket.PUFFER_FISH_STING`.
pub const PUFFER_FISH_STING: u8 = 9;

/// One type of fish.
pub struct Fish {
    flop: &'static str,
}

pub static COD: Fish = Fish { flop: "entity.cod.flop" };
pub static SALMON: Fish = Fish { flop: "entity.salmon.flop" };
pub static PUFFERFISH: Fish = Fish { flop: "entity.puffer_fish.flop" };
pub static TROPICAL_FISH: Fish = Fish { flop: "entity.tropical_fish.flop" };

fn schools(m: &Mob) -> bool {
    m.t.is_a(base::ABSTRACTSCHOOLINGFISH)
}

/// `fromBucket`.
pub fn from_bucket(m: &Mob) -> bool {
    m.data.bool(meta::ABSTRACT_FISH_FROM_BUCKET)
}

impl Behavior for Fish {
    fn create(&self, m: &mut Mob) {
        water::at_home_in_water(m);
        m.ai.mover.kind = MoveKind::Custom;
        st(m);
        if m.ty == ty::SALMON {
            m.data.set_int(meta::SALMON_TYPE, 1);
        }
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.goals.add(0, Panic::new(1.25));
        if m.ty == ty::PUFFERFISH {
            m.ai.goals.add(1, Puff);
        }
        m.ai.goals.add(2, AvoidEntity::new(|_, _, e| e.player, 8.0, 1.6, 1.4).only(Kinds::One(ty::PLAYER)));
        let swim: RandomStroll = random_swimming(1.0, 40).only_if(|m, cx| leader(m, cx).is_none());
        m.ai.goals.add(4, swim);
        if schools(m) {
            let follow = FollowFlockLeader::new(m);
            m.ai.goals.add(5, follow);
        }
    }
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if m.ty == ty::SALMON {
            let size = match m.rng.int(95) {
                0..30 => 0,
                30..80 => 1,
                _ => 2,
            };
            m.data.set_int(meta::SALMON_TYPE, size);
        }
        finalize_base(m, cx, group);
        if schools(m) {
            join_group(m, cx, group);
        }
        if m.ty == ty::TROPICAL_FISH {
            let packed = if group.flag {
                group.variant
            } else if (m.rng.float() as f64) < 0.9 {
                (group.flag, group.variant) = (true, common_variant(m.rng.int(COMMON.len() as i32)));
                group.variant
            } else {
                st(m).is_school = false;
                let pattern = PATTERNS[m.rng.int(12) as usize].1;
                let body = m.rng.int(16);
                pack(pattern, body, m.rng.int(16))
            };
            m.data.set_int(meta::TROPICAL_FISH_ID_TYPE_VARIANT, packed);
        }
    }
    /// `isMaxGroupSizeReached`: an odd tropical fish is on its own.
    fn spawn_group_full(&self, m: &Mob, _size: i32) -> bool {
        !state(m).is_school
    }
    fn dimensions(&self, m: &Mob) -> (f32, f32, f32) {
        let s = match m.ty {
            ty::SALMON => [0.5, 1.0, 1.5][m.data.int(meta::SALMON_TYPE).clamp(0, 2) as usize],
            ty::PUFFERFISH => [0.5, 0.7, 1.0][puff_state(m).clamp(0, 2) as usize],
            _ => 1.0,
        };
        (m.t.width * s, m.t.height * s, m.t.eye * s)
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Water
    }
    fn move_tick(&self, m: &mut Mob, _cx: &mut Cx) {
        swim_towards(m);
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let sink = m.target.is_none();
        water::swim(m, cx, input, 0.01, sink)
    }
    fn pre_tick(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ty == ty::PUFFERFISH {
            puff(m, cx);
        }
    }
    /// `AbstractFish.aiStep`: on land it flops.
    fn pre_ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if !m.in_water() && m.on_ground && m.v_collision {
            water::flop(m, 0.05, 0.4_f32 as f64);
            combat::make_sound(m, cx, self.flop, "flop");
        }
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if m.ty == ty::PUFFERFISH && m.alive() && puff_state(m) > 0 {
            let area = m.bb().inflate(0.3_f32 as f64, 0.3_f32 as f64, 0.3_f32 as f64);
            for e in scary_near(m, cx, &area) {
                if !e.player && types::get(e.ty).is_a(base::MOB) {
                    sting(m, cx, &e);
                }
            }
        }
    }
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        if schools(m) {
            count_school(m, cx);
        }
    }
    fn touched_by_players(&self) -> bool {
        // A pufferfish's sting; the others have nothing to do.
        std::ptr::eq(self, &PUFFERFISH)
    }
    fn player_touch(&self, m: &mut Mob, cx: &mut Cx, player: &Ent) {
        sting(m, cx, player);
    }
    /// `playStepSound`: silent.
    fn step_sound(&self, _m: &mut Mob, _cx: &mut Cx, _pos: [i32; 3], _state: u16) {}
    fn requires_persistence(&self, m: &Mob) -> bool {
        m.leash.is_some() || from_bucket(m)
    }
    fn remove_when_far_away(&self, m: &Mob, _dist_sqr: f64) -> bool {
        !from_bucket(m) && m.custom_name.is_none()
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, _hand: u8, item: &ItemStack) -> Interact {
        bucket::pickup(m, cx, player, item).unwrap_or(Interact::Pass)
    }
    fn set_from_bucket(&self, m: &mut Mob, on: bool) {
        m.data.set_bool(meta::ABSTRACT_FISH_FROM_BUCKET, on);
    }
    fn save_to_bucket(&self, m: &Mob, bucket: &mut ItemStack, _tag: &mut Compound) {
        let name = |s: &str| Tag::String(s.into());
        match m.ty {
            ty::SALMON => bucket.set_component("salmon/size", name(SALMON_SIZES[m.data.int(meta::SALMON_TYPE).clamp(0, 2) as usize])),
            ty::TROPICAL_FISH => {
                let (pattern, body, marks) = tropical_look(m.data.int(meta::TROPICAL_FISH_ID_TYPE_VARIANT));
                bucket.set_component("tropical_fish/pattern", name(pattern));
                bucket.set_component("tropical_fish/base_color", name(DYES[body]));
                bucket.set_component("tropical_fish/pattern_color", name(DYES[marks]));
            }
            _ => {}
        }
    }
    fn apply_component(&self, m: &mut Mob, name: &str, value: &Tag) {
        let Some(v) = value.as_str() else { return };
        let v = v.strip_prefix("minecraft:").unwrap_or(v);
        let look = |m: &Mob| m.data.int(meta::TROPICAL_FISH_ID_TYPE_VARIANT);
        match (m.ty, name) {
            (ty::SALMON, "salmon/size") => {
                if let Some(i) = SALMON_SIZES.iter().position(|s| *s == v) {
                    m.data.set_int(meta::SALMON_TYPE, i as i32);
                }
            }
            (ty::TROPICAL_FISH, "tropical_fish/pattern") => {
                if let Some(p) = pattern_id(v) {
                    let old = look(m);
                    m.data.set_int(meta::TROPICAL_FISH_ID_TYPE_VARIANT, old & !0xffff | p);
                }
            }
            (ty::TROPICAL_FISH, "tropical_fish/base_color" | "tropical_fish/pattern_color") => {
                if let Some(d) = dye_id(v) {
                    let shift = if name.ends_with("base_color") { 16 } else { 24 };
                    let old = look(m);
                    m.data.set_int(meta::TROPICAL_FISH_ID_TYPE_VARIANT, old & !(0xff << shift) | (d as i32) << shift);
                }
            }
            _ => {}
        }
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        c.insert("FromBucket", Tag::Byte(from_bucket(m) as i8));
        match m.ty {
            ty::SALMON => {
                c.insert("type", Tag::String(SALMON_SIZES[m.data.int(meta::SALMON_TYPE).clamp(0, 2) as usize].into()));
            }
            ty::PUFFERFISH => {
                c.insert("PuffState", Tag::Int(puff_state(m)));
            }
            ty::TROPICAL_FISH => {
                c.insert("Variant", Tag::Int(m.data.int(meta::TROPICAL_FISH_ID_TYPE_VARIANT)));
            }
            _ => {}
        }
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        self.set_from_bucket(m, c.flag("FromBucket"));
        match m.ty {
            ty::SALMON => {
                let size = c.str("type").and_then(|t| SALMON_SIZES.iter().position(|s| *s == t)).unwrap_or(1);
                m.data.set_int(meta::SALMON_TYPE, size as i32);
            }
            ty::PUFFERFISH => set_puff_state(m, c.int("PuffState").unwrap_or(0).min(2) as i32),
            ty::TROPICAL_FISH => {
                m.data.set_int(meta::TROPICAL_FISH_ID_TYPE_VARIANT, settled_look(c.whole("Variant").unwrap_or(0) as i32));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tropical_variants_pack_like_vanilla() {
        // `/summon tropical_fish ~ ~ ~ {Variant:117506305}` is the clownfish-like stripey
        // orange and gray one.
        assert_eq!(common_variant(0), 117506305);
        assert_eq!(tropical_look(117506305), ("stripey", 1, 7));
        assert_eq!(pattern_name(0x777), "kob");
        assert!(COMMON.iter().all(|(p, a, b)| pattern_id(p).is_some() && dye_id(a).is_some() && dye_id(b).is_some()));
    }
}
