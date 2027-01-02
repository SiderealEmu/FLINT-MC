//! What a mob with a shape of its own (`plugin::shapes`) is doing, and how players see it.
//!
//! The server settles which movements play: `walk` or `idle` all the time, and on top of it
//! what the mob does (`attack`, `hurt`, `death`) or what its plugin had it play. Bedrock
//! clients are told the two by entity properties (`Synced::shape`) and move the bones
//! themselves.
//!
//! Java clients have an item display for every bone with boxes, riding the mob, which they
//! see as invisible. They are numbered after the mob (`ids`) and exist nowhere but in what is
//! sent. Each glides from one pose to the next by itself: the server works out how the bone
//! will stand a few ticks on and sends that, as far ahead as a straight glide stays close to
//! the real movement (`GLIDES`), so a slow movement costs few packets and a fast one looks
//! right. Nothing is worked out for a mob no Java player sees, and nothing is sent of a bone
//! that stands still.
//!
//! What it holds is in its bones `rightItem` and `leftItem`, where Bedrock clients draw it by
//! themselves. Java clients have one more display for each of the two (`in_hand`). The armour it wears
//! is part of what the bones' own displays show (`plugin::worn`).
//!
//! One that sleeps lies on its back in its bed (`Lies`), whatever its movements do.
//!
//! Two more entities make its shadow on Java, as clients draw none under what is invisible, and none under
//! its bones either: they are where riders sit, too far from the ground. A display can have a
//! shadow, and to be at the mob's feet and go with it, it rides one that rides the mob and has less
//! than no height (`Shade`).

use super::attrs::Modifier;
use super::data::{Data, Synced, Value, flag, pose};
use super::track::{MobSpawn, MobUpdate, pack_degrees};
use super::types_gen::{attr, base, id, meta};
use super::{Mob, MobType, ride, slot, types};
use crate::game::command_out::CmdEvent;
use crate::game::{ItemStack, turn};
use crate::nbt::{Compound, Tag};
use crate::plugin::content;
use crate::plugin::cues::Cue;
use crate::plugin::formula::{Facts, STEP};
use crate::plugin::mobs::OwnMob;
use crate::plugin::models::RIGHT_ROTATION;
use crate::plugin::poses::Poses;
use crate::plugin::shapes::{self, Animation, Doing, End, Placed, Shape};
use crate::plugin::worn;
use std::ops::Range;
use std::sync::Arc;
use uuid::Uuid;

/// How many ticks a bone may glide in a straight line, the longest that will do first.
const GLIDES: [u32; 6] = [20, 10, 6, 4, 3, 2];
/// How far a glide may be off the real movement (blocks, at the far end of the bone).
const TOLERANCE: f32 = 0.03;
/// Closer than this is the same place.
const SAME: f32 = 0.004;
/// How many ticks bones take from one movement to another, and turns take: as many as
/// clients take for any mob's.
const CHANGE: u32 = 3;
/// How far the head turns before anybody is told (degrees).
const LOOK: f32 = 1.5;
/// How far players see the bones (Java's view range: 1 is 64 blocks).
const VIEW_RANGE: f32 = 2.0;
/// A mob stands once it has gone nowhere for this many ticks.
const STANDS: u8 = 3;
/// The slots of what Java clients are shown by its displays: what it holds and wears.
pub const SHOWN: [usize; 6] = [slot::MAINHAND, slot::OFFHAND, slot::HEAD, slot::CHEST, slot::LEGS, slot::FEET];
/// How many entities make its shadow.
const SHADE: usize = 2;
/// How long the things in its hands are, about (sixteenths of a block).
const LONG: f32 = 16.0;
/// What Java clients dye a hurt mob with.
const HURT: i32 = 0xff7070;

/// What Bedrock's entity properties say of a mob with a shape, and that it has one.
#[derive(Clone, Copy)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Shown {
    #[serde(with = "crate::replay::codec::own_mob")]
    pub own: &'static OwnMob,
    /// What the server has it play (`shapes::playing`), 0 for nothing.
    pub plays: i32,
    pub walks: bool,
    /// How much larger than its file it is.
    pub size: f32,
    /// How far above its feet its eyes are when it stands, in blocks.
    pub eyes: f32,
}

impl PartialEq for Shown {
    fn eq(&self, o: &Shown) -> bool {
        std::ptr::eq(self.own, o.own) && (self.plays, self.walks, self.size, self.eyes) == (o.plays, o.walks, o.size, o.eyes)
    }
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} plays {} walks {} size {}", self.own.id, self.plays, self.walks, self.size)
    }
}

/// The most important last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Hurt,
    Attack,
    Plugin,
    Death,
}

/// A movement it plays on top of standing or walking.
#[derive(Clone, Copy, Debug)]
struct Act {
    animation: u16,
    rank: Rank,
    began: u32,
    /// The tick it is over at, if it ever is.
    ends: Option<u32>,
}

/// What Java viewers were told of one bone: it glides from one place to another.
#[derive(Clone, Copy, Debug)]
struct Told {
    from: Placed,
    to: Placed,
    start: u32,
    until: u32,
    /// What the clients' display says: where it was sent last, and in how many ticks.
    sent: (Placed, u32),
}

/// What all bones have in common for Java viewers.
#[derive(Clone, Debug, PartialEq)]
struct Dress {
    hurt: bool,
    glows: bool,
    unseen: bool,
    name: Option<Arc<Tag>>,
    /// The light it is shown in, -1 for the client's own.
    light: i32,
    /// What is in each hand its shape has.
    held: Vec<ItemStack>,
    /// What it wears, in the order of `worn::SLOTS`, if that is drawn on its shape.
    wears: Vec<ItemStack>,
}

/// How a sleeper lies.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    /// It looks away from the pillow, before it lies back from there.
    yaw: f32,
    /// How far its feet are from the middle of the pillow (blocks).
    feet: f32,
}

impl Lies {
    fn of(m: &Mob) -> Option<Lies> {
        if m.pose() != pose::SLEEPING || !m.t.has(MobType::LIVING) {
            return None;
        }
        // `LivingEntityRenderer.render`: its eyes come a little below the middle of the pillow, if it has one.
        Some(match m.data.bed_facing().and_then(shapes::away_from_pillow) {
            Some((.., yaw)) => Lies { yaw, feet: eyes(m) - shapes::EYES_BELOW },
            None => Lies { yaw: m.body_yaw, feet: 0.0 },
        })
    }
}

/// Which way its bones are turned.
fn facing(m: &Mob) -> f32 {
    Lies::of(m).map_or(m.body_yaw, |l| l.yaw)
}

/// The shadow of a mob on Java.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shade {
    /// How far the seat is above where the shadow stands.
    up: f32,
    radius: f32,
}

impl Shade {
    /// How far above the mob's feet it stands. Clients look for ground from the block down that it is in, and that
    /// one is the ground itself for one that is a hair lower than its top.
    const ABOVE: f32 = 0.05;

    fn of(m: &Mob, seat: usize, unseen: bool) -> Shade {
        // (Vanilla has a number for every kind: 0.5 for a zombie, which is 0.6 wide, 0.7 for a cow of 0.9 and
        // 1.1 for a ravager of 1.95.)
        Shade { up: self::seat(m, seat)[1] - Self::ABOVE, radius: if unseen { 0.0 } else { (0.25 + 0.45 * m.width() as f32).min(4.0) } }
    }
}

#[derive(Clone, Debug)]
pub struct Body {
    shape: &'static Shape,
    /// The id of its first bone, if those do not follow the mob's own (`number`).
    first: Option<i32>,
    /// Ticks it has been told of.
    age: u32,
    /// Where it was a tick ago, and how long it has not gone anywhere.
    at: [f64; 3],
    /// How far what it stands on took it along since then.
    carried: [f64; 3],
    still: u8,
    walks: bool,
    /// When it began to walk or stand.
    since: u32,
    act: Option<Act>,
    /// What the formulas of its movements can ask for, and what it was when the bones last went by it.
    facts: Facts,
    went_by: Facts,
    /// The time in the movement it goes by (walking or standing) and in that on top of it, where that is not
    /// simply how long it has played (`shapes::Animation::clock`).
    clocks: [f32; 2],
    /// Which of an animation's two numbers was the last one (`shapes::playing`).
    odd: bool,
    swung: bool,
    hurt: i32,
    dying: bool,
    /// Something else than time made the bones go another way.
    changed: bool,
    /// Some Java player sees it.
    watched: bool,
    bones: Vec<Told>,
    yaw: u8,
    look: [f32; 2],
    lies: Option<Lies>,
    dress: Dress,
    shade: Shade,
    /// Where its light was last looked at and when, and what was found.
    lit: ([i32; 3], u32),
    light: i32,
    size: f32,
    /// What its movements give off in this tick.
    cues: Vec<&'static Cue>,
    /// For how many ticks the movement it goes by, and that on top of it, were asked what they give off.
    told: [u32; 2],
}

impl Body {
    pub fn new(shape: &'static Shape, at: [f64; 3]) -> Body {
        Body {
            shape,
            first: None,
            age: 0,
            at,
            carried: [0.0; 3],
            still: STANDS,
            walks: false,
            since: 0,
            act: None,
            facts: Facts::default(),
            went_by: Facts::default(),
            clocks: [0.0; 2],
            odd: false,
            swung: false,
            hurt: 0,
            dying: false,
            changed: false,
            watched: false,
            bones: Vec::new(),
            yaw: 0,
            look: [0.0; 2],
            lies: None,
            dress: Dress { hurt: false, glows: false, unseen: false, name: None, light: -1, held: Vec::new(), wears: Vec::new() },
            shade: Shade::default(),
            lit: ([i32::MIN; 3], 0),
            light: -1,
            size: 1.0,
            cues: Vec::new(),
            told: [0; 2],
        }
    }

    /// Play one of its movements unless something more important does.
    fn start(&mut self, name: &str, rank: Rank) {
        if self.act.is_some_and(|a| a.rank > rank) {
            return;
        }
        let Some(animation) = self.shape.animation(name) else { return };
        let a = &self.shape.animations[animation as usize];
        let once = match rank {
            Rank::Hurt | Rank::Attack => true,
            Rank::Plugin => a.end == End::Over,
            Rank::Death => false,
        };
        let ends = once.then(|| self.age + ((a.length * 20.0).ceil() as u32).max(1));
        self.act = Some(Act { animation, rank, began: self.age, ends });
        (self.clocks[1], self.told[1]) = (0.0, 0);
        self.odd = !self.odd;
        self.changed = true;
    }

    /// The movements that play now: walking or standing, and what is on top of that.
    fn playing(&self) -> [Option<&'static Animation>; 2] {
        let go = self.shape.animation(if self.walks { shapes::WALK } else { shapes::IDLE });
        [go, self.act.map(|a| a.animation)].map(|a| a.map(|a| &self.shape.animations[a as usize]))
    }

    /// What the movements that go by time give off in this tick.
    fn give_off(&mut self) {
        for (i, a) in self.playing().into_iter().enumerate() {
            let at = self.told[i] as f64;
            self.told[i] += 1;
            // (Nobody walks on while it dies.)
            if let Some(a) = a.filter(|a| a.clock.is_none() && !a.cues.is_empty() && !(self.dying && i == 0)) {
                self.cues.extend(a.due(at / 20.0, (at + 1.0) / 20.0));
            }
        }
    }

    /// Whether anything about it changes with time alone.
    fn moves(&self) -> bool {
        self.falls() || self.playing().into_iter().flatten().any(|a| a.moves())
    }

    /// How it stands at each tick of all it does `on` ticks from now, if that is written down.
    fn poses(&self, on: u32) -> Option<&'static Poses> {
        // (What comes on top may be over by then.)
        let alone = !self.dying && self.act.is_none_or(|a| a.ends.is_some_and(|e| self.age + on >= e));
        if alone { self.shape.poses(self.walks) } else { None }
    }

    /// What formulas are told `on` ticks from now, if it goes on as it does.
    fn facts(&self, on: u32) -> Facts {
        let f = &self.facts;
        Facts { life_time: (self.age + on) as f32 * STEP, distance: f.distance + f.stride * on as f32, look: self.look, ..*f }
    }

    /// Whether the bones have to go another way because of something formulas ask for.
    fn asks_anew(&mut self) -> bool {
        if !self.playing().into_iter().flatten().any(|a| a.asks) {
            return false;
        }
        // (The time and the way it walks go on by themselves. The look is told of anyway.)
        let (now, was) = (self.facts, &self.went_by);
        let same = Facts { life_time: 0.0, distance: 0.0, stride: 0.0, speed: 0.0, rises: 0.0, health: 0.0, ..now }
            == Facts { life_time: 0.0, distance: 0.0, stride: 0.0, speed: 0.0, rises: 0.0, health: 0.0, ..*was };
        let near = |a: f32, b: f32, by: f32| (a - b).abs() < by;
        if same && near(now.stride, was.stride, 0.02) && near(now.speed, was.speed, 0.1) && near(now.rises, was.rises, 0.2) && near(now.health, was.health, 0.5)
        {
            return false;
        }
        self.went_by = now;
        true
    }

    /// Dies with no movement of its own for it: it falls over, as the game's mobs do.
    fn falls(&self) -> bool {
        self.dying && self.act.is_none_or(|a| a.rank != Rank::Death)
    }
}

/// How much larger than its file a mob is.
fn size(m: &Mob) -> f32 {
    // (Many young have a size of their own instead of a scale, and cubes grow that way.)
    let sized = m.is_baby() || m.t.is_a(base::ABSTRACTCUBEMOB);
    let of_its_own = if sized { m.b.dimensions(m).1 / m.t.height } else { 1.0 };
    m.scale() as f32 * of_its_own
}

/// How far above its feet its eyes are when it stands.
fn eyes(m: &Mob) -> f32 {
    (m.b.dimensions(m).2 as f64 * m.scale()) as f32
}

/// The mob a Java client is told of in the place of some, and how much larger that one is to
/// be: parts of these are drawn even when they are invisible (glowing eyes, wind), or their
/// clients make smoke, sparks or sounds of their own.
pub fn stand_in(ty: u16) -> Option<(u16, f64)> {
    let own_ways = [
        id::SPIDER,
        id::CAVE_SPIDER,
        id::PHANTOM,
        id::ENDERMAN,
        id::BREEZE,
        id::BLAZE,
        id::ENDERMITE,
        id::GLOW_SQUID,
        id::GUARDIAN,
        id::ELDER_GUARDIAN,
        id::WARDEN,
        id::WITHER,
    ];
    if !own_ways.contains(&ty) {
        return None;
    }
    // The one shaped most like it.
    let t = types::get(ty);
    let off = |by: u16| (types::get(by).width / types::get(by).height * t.height / t.width).ln().abs();
    let by = [id::SILVERFISH, id::PIG, id::COW, id::SKELETON].into_iter().min_by(|a, b| off(*a).total_cmp(&off(*b)))?;
    let b = types::get(by);
    Some((by, ((t.width / b.width) as f64 * (t.height / b.height) as f64).sqrt()))
}

/// Where the client puts what rides the mob in this place, from its feet and turned with its
/// body.
pub fn seat(m: &Mob, index: usize) -> [f32; 3] {
    if Lies::of(m).is_some() {
        // (`LivingEntity.SLEEPING_DIMENSIONS`: on top of them, whoever sleeps.)
        return [0.0, m.height() as f32, 0.0];
    }
    match stand_in(m.ty) {
        Some((by, larger)) => {
            let t = types::get(by);
            t.passenger.first().map_or([0.0, t.height, 0.0], |p| *p).map(|v| (v as f64 * larger * m.attrs.get(attr::SCALE)) as f32)
        }
        None => ride::rotate(m.b.seat_for(m, index, id::ITEM_DISPLAY), -m.body_yaw).map(|v| v as f32),
    }
}

/// The attributes a Java client is sent of a mob: those its stand-in has, as large as it has
/// to be to take up as much room.
pub fn attributes(m: &Mob, mut list: Vec<(u8, f64, Vec<Modifier>)>) -> Vec<(u8, f64, Vec<Modifier>)> {
    let Some((by, larger)) = m.body.as_ref().and_then(|_| stand_in(m.ty)) else { return list };
    list.retain(|(a, ..)| types::get(by).attr(*a).is_some() && *a != attr::SCALE);
    list.push((attr::SCALE, m.attrs.get(attr::SCALE) * larger, Vec::new()));
    list
}

/// What clients are told a mob wears and holds. Of one with a shape they are told what it holds in
/// the hands it has and wears on its limbs (Bedrock's alone, see `MobUpdate::OnShape`), nothing else they
/// would draw, and that it has a saddle or a harness: Java clients steer nothing without.
pub fn gear(m: &Mob) -> [ItemStack; slot::COUNT] {
    let Some(b) = &m.body else { return m.equipment.clone() };
    let mut out = [const { ItemStack::EMPTY }; slot::COUNT];
    for &(_, left) in &b.shape.hands {
        out[slot_of(left)] = m.equipment[slot_of(left)].clone();
    }
    if !b.shape.limbs.is_empty() {
        worn::SLOTS.iter().for_each(|&s| out[s] = m.equipment[s].clone());
    }
    for (s, name) in [(slot::SADDLE, "saddle"), (slot::BODY, "body")] {
        if m.equipment[s].is_empty() {
            continue;
        }
        let mut c = Compound::new();
        c.insert("slot", Tag::String(name.into()));
        out[s] = ItemStack::new(m.equipment[s].id, 1);
        out[s].set_component("equippable", Tag::Compound(c));
    }
    out
}

fn look(m: &Mob) -> [f32; 2] {
    [m.pitch, super::wrap_degrees(m.head_yaw - m.body_yaw)]
}

/// How the displays of a mob are to stand in the ticks to come, as far as somebody asks.
struct Ahead {
    size: f32,
    /// It lies in its bed, which is not written down.
    lies: bool,
    /// Where each is put by its client before it goes anywhere (`seat`).
    seats: Vec<Option<[f32; 3]>>,
    /// All bones so many ticks on, or only those that go with the head (`Poses::display`).
    bones: [Vec<Placed>; GLIDES[0] as usize + 1],
}

impl Ahead {
    fn of(m: &Mob, b: &Body) -> Ahead {
        Ahead { size: size(m), lies: Lies::of(m).is_some(), seats: vec![None; b.shape.parts()], bones: Default::default() }
    }

    /// The `k`th display `on` ticks from now.
    fn at(&mut self, m: &Mob, b: &Body, on: u32, k: usize) -> Placed {
        let all = &mut self.bones[on as usize];
        let p = match b.poses(on).filter(|_| !self.lies) {
            Some(p) => p.display(b.shape, k, (b.age + on).saturating_sub(b.since), b.look, all),
            None => {
                if all.is_empty() {
                    bones_of(m, b, on, all);
                }
                b.shape.display(k, &all[b.shape.bone_of(k) as usize])
            }
        };
        let seat = self.seats[k].get_or_insert_with(|| seat(m, m.passengers.len() + k));
        Placed { at: [0, 1, 2].map(|i| p.at[i] / 16.0 * self.size - seat[i]), turn: p.turn, size: p.size.map(|v| v * self.size) }
    }
}

/// How every display stands now.
fn stand(m: &Mob, b: &Body) -> Vec<Placed> {
    let mut ahead = Ahead::of(m, b);
    (0..b.shape.parts()).map(|k| ahead.at(m, b, 0, k)).collect()
}

/// How all bones of its shape stand `on` ticks from now.
fn bones_of(m: &Mob, b: &Body, on: u32, all: &mut Vec<Placed>) {
    let at = b.age + on;
    // How long it has played by then, or what its own clock says.
    let time = |a: u16, since: u32, clock: f32| {
        let a = &b.shape.animations[a as usize];
        if a.clock.is_none() { at.saturating_sub(since) as f32 * STEP } else { (1..=on).fold(clock, |t, n| a.next(t, &b.facts(n))) }
    };
    let mut plays = [(0, 0.0); 2];
    let mut n = 0;
    if let Some(go) = b.shape.animation(if b.walks { shapes::WALK } else { shapes::IDLE }) {
        plays[0] = (go, time(go, b.since, b.clocks[0]));
        n = 1;
    }
    if let Some(a) = b.act.filter(|a| a.ends.is_none_or(|e| at < e)) {
        plays[n] = (a.animation, time(a.animation, a.began, b.clocks[1]));
        n += 1;
    }
    // `LivingEntityRenderer.setupRotations`.
    let fallen = if b.falls() { 90.0 * ((m.death_time as f32 + on as f32 - 1.0).max(0.0) / 20.0 * 1.6).sqrt().min(1.0) } else { 0.0 };
    let lies = Lies::of(m);
    let mut facts = b.facts(on);
    if lies.is_some() {
        facts.look = [0.0; 2];
    }
    b.shape.stand(&Doing { plays: &plays[..n], facts, fallen }, all);
    if let Some(l) = lies {
        shapes::lay_down(all, l.feet * 16.0 / size(m));
    }
}

/// Which slot is drawn in a hand. (Bedrock knows no left-handed mobs, so none of these is.)
fn slot_of(left: bool) -> usize {
    if left { slot::OFFHAND } else { slot::MAINHAND }
}

/// What is in each hand its shape has.
fn held(m: &Mob, shape: &Shape) -> Vec<ItemStack> {
    shape.hands.iter().map(|&(_, left)| m.equipment[slot_of(left)].clone()).collect()
}

/// How they stand now, whatever players were told.
#[cfg(test)]
pub fn stands(m: &Mob) -> Vec<Placed> {
    stand(m, m.body.as_ref().unwrap())
}

pub fn between(a: &Placed, b: &Placed, t: f32) -> Placed {
    let mid = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
    let turned = turn::between(a.turn.map(f64::from), b.turn.map(f64::from), t as f64);
    Placed { at: mid(a.at, b.at), turn: turned.map(|v| v as f32), size: mid(a.size, b.size) }
}

/// How far apart two places of a bone are, at its far end (`reach` blocks from its middle).
pub fn apart(a: &Placed, b: &Placed, reach: f32) -> f32 {
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
    let chord = |sign: f32| (0..4).map(|i| (a.turn[i] - sign * b.turn[i]).powi(2)).sum::<f32>().sqrt();
    let turned = 4.0 * (chord(1.0).min(chord(-1.0)) / 2.0).min(1.0).asin();
    far(a.at, b.at) + (turned + far(a.size, b.size)) * reach
}

impl Told {
    /// Where the client has it `now`.
    fn now(&self, now: u32) -> Placed {
        if now >= self.until {
            return self.to;
        }
        between(&self.from, &self.to, (now - self.start) as f32 / (self.until - self.start) as f32)
    }
}

// ---------- what it does ----------

/// Give a mob the body its plugin gave it a shape for.
pub fn give(m: &mut Mob, own: &'static OwnMob) {
    m.body = own.shape.as_deref().map(|s| Box::new(Body::new(s, m.pos)));
    show_bedrock(m);
}

/// Tell Bedrock players what it does and how large it is. (Who was just read has its age and scale only now, and is
/// shown before its first tick where mobs stand still.)
pub fn show_bedrock(m: &mut Mob) {
    let shown = match (&m.body, m.own) {
        (Some(b), Some(own)) => {
            let plays = b.act.map_or(0, |a| shapes::playing(a.animation, b.odd));
            Some(Shown { own, plays, walks: b.walks, size: size(m), eyes: eyes(m) })
        }
        _ => None,
    };
    m.data.set_shape(shown);
}

/// It strikes.
pub fn swung(m: &mut Mob) {
    if let Some(b) = m.rare_mut().and_then(|r| r.body.as_mut()) {
        b.swung = true;
    }
}

impl Mob {
    fn own_body(&mut self) -> Result<&mut Body, String> {
        let kind = self.kind_id();
        self.body.as_deref_mut().ok_or_else(|| format!("{kind} has no shape of its own"))
    }

    /// Play one of the movements its shape came with.
    pub fn play(&mut self, name: &str) -> Result<(), String> {
        let kind = self.kind_id();
        let b = self.own_body()?;
        if b.shape.animation(name).is_none() {
            return Err(format!("{kind} has no animation \"{name}\""));
        }
        b.start(name, Rank::Plugin);
        Ok(())
    }

    /// Stop what its plugin had it play.
    pub fn stop_playing(&mut self) -> Result<(), String> {
        let b = self.own_body()?;
        if b.act.is_some_and(|a| a.rank == Rank::Plugin) {
            (b.act, b.changed) = (None, true);
        }
        Ok(())
    }
}

/// The floor took a mob along: it does not walk because of that.
pub fn carried(m: &mut Mob, by: [f64; 3]) {
    if let Some(b) = m.rare_mut().and_then(|r| r.body.as_mut()) {
        b.carried = [0, 1, 2].map(|i| b.carried[i] + by[i]);
    }
}

/// One tick of a mob's movements, before its viewers are told anything.
pub fn tick(m: &mut Mob) {
    let Some(shape) = m.body.as_deref().map(|b| b.shape) else { return };
    let (at, rides, dead, hurt) = (m.pos, m.vehicle.is_some(), m.dead, m.hurt_time as i32);
    let asked = shape.animations.iter().any(|a| a.asks).then(|| Facts {
        health: m.health,
        max_health: m.attrs.get(attr::MAX_HEALTH) as f32,
        on_ground: m.on_ground,
        in_water: m.water.height > 0.0,
        burns: m.on_fire(),
        baby: m.baby_age < 0,
        ridden: !m.passengers.is_empty(),
        rides,
        alive: !dead,
        ..Facts::default()
    });
    let Some(b) = m.rare_mut().and_then(|r| r.body.as_deref_mut()) else { return };
    b.age += 1;
    b.cues.clear();
    let took = std::mem::take(&mut b.carried);
    let own = [0, 1, 2].map(|i| at[i] - b.at[i] - took[i]);
    let (went, rose) = (own[0].powi(2) + own[2].powi(2), own[1]);
    b.at = at;
    // (Not when it was carried off or put somewhere else, as a new one is.)
    let by_itself = went < 4.0 && b.age > 1 && !rides;
    b.still = if went > 1e-4 && by_itself { 0 } else { b.still.saturating_add(1) };
    let walks = b.still < STANDS && !dead;
    if walks != b.walks {
        (b.walks, b.since, b.changed) = (walks, b.age, true);
        (b.clocks[0], b.told[0]) = (0.0, 0);
    }
    if let Some(now) = asked {
        let went = if by_itself { went.sqrt() as f32 } else { 0.0 };
        // `WalkAnimationState.update`.
        let stride = b.facts.stride + ((went * 4.0).min(1.0) - b.facts.stride) * 0.4;
        b.facts = Facts {
            distance: b.facts.distance + stride,
            stride,
            speed: went * 20.0,
            rises: if by_itself { rose as f32 * 20.0 } else { 0.0 },
            moves: walks,
            ..now
        };
    }
    for (i, a) in b.playing().into_iter().enumerate() {
        if let Some(a) = a.filter(|a| a.clock.is_some()) {
            let was = b.clocks[i];
            b.clocks[i] = a.next(was, &b.facts(0));
            // (A time that goes by how far it has ever walked jumps there as it begins.)
            if !(b.dying && i == 0) && b.clocks[i] - was < 1.0 {
                b.cues.extend(a.due(was as f64, b.clocks[i] as f64));
            }
        }
    }
    if b.act.is_some_and(|a| a.ends.is_some_and(|e| b.age >= e)) {
        (b.act, b.changed) = (None, true);
    }
    if hurt > std::mem::replace(&mut b.hurt, hurt) {
        b.start(shapes::HURT, Rank::Hurt);
    }
    if std::mem::take(&mut b.swung) {
        b.start(shapes::ATTACK, Rank::Attack);
    }
    if dead && !b.dying {
        (b.dying, b.changed) = (true, true);
        b.start(shapes::DEATH, Rank::Death);
    }
    b.give_off();
    show_bedrock(m);
}

/// Whether its movements gave something off in the last tick.
pub fn gives_off(m: &Mob) -> bool {
    m.body.as_deref().is_some_and(|b| !b.cues.is_empty())
}

/// What its movements gave off in the last tick, once: what players are told of it, where, and how far away it is seen or
/// heard.
pub fn given_off(m: &mut Mob, mut seed: impl FnMut() -> i64) -> Vec<(CmdEvent, [f64; 3], f64)> {
    let cues = match m.rare_mut().and_then(|r| r.body.as_deref_mut()) {
        Some(b) if !b.cues.is_empty() => std::mem::take(&mut b.cues),
        _ => return Vec::new(),
    };
    let (m, category) = (&*m, m.b.sound_source(m));
    let b = m.body.as_deref().unwrap();
    let mut bones = Vec::new();
    if cues.iter().any(|c| c.spot.is_some()) {
        bones_of(m, b, 0, &mut bones);
    }
    let size = size(m) as f64 / 16.0;
    let plugin = b.shape.id.split(':').next().unwrap_or("");
    let one = |c: &'static Cue| {
        let away = c.spot.map_or([0.0; 3], |spot| ride::rotate(b.shape.point(&bones, spot).map(|v| v as f64 * size), facing(m)));
        let at = [0, 1, 2].map(|i| m.pos[i] + away[i]);
        let (event, range) = c.event(plugin, b.facts(0), at, category, seed())?;
        Some((event, at, range))
    };
    cues.into_iter().filter_map(one).collect()
}

// ---------- Java ----------

/// It is back from the dead, and begins again as a new one.
pub fn revive(m: &mut Mob) {
    let at = m.pos;
    if let Some(b) = m.rare_mut().and_then(|r| r.body.as_deref_mut()) {
        *b = Body { first: b.first, light: b.light, size: b.size, ..Body::new(b.shape, at) };
    }
}

/// How many entities Java clients have for it beside its own.
pub fn parts(m: &Mob) -> i32 {
    m.body.as_ref().map_or(0, |b| (b.shape.parts() + SHADE) as i32)
}

/// Their ids.
pub fn ids(m: &Mob) -> Range<i32> {
    let first = first(m, m.body.as_deref());
    first..first + parts(m)
}

fn first(m: &Mob, b: Option<&Body>) -> i32 {
    b.and_then(|b| b.first).unwrap_or(m.id + 1)
}

/// Number its bones from `first` on, and not after the mob's own id (a disguised player's).
pub fn number(m: &mut Mob, first: i32) {
    if let Some(b) = m.rare_mut().and_then(|r| r.body.as_mut()) {
        b.first = Some(first);
    }
}

/// The passengers of a mob as Java clients have them: its riders, then its bones and what its shadow
/// rides.
pub fn passengers(m: &Mob) -> Vec<i32> {
    let all = ids(m);
    m.passengers.iter().copied().chain(all.start..(all.end - 1).max(all.start)).collect()
}

/// Whether some Java player sees it; what they see is worked out from then on.
pub fn watch(m: &mut Mob, watched: bool) {
    let Some(mut b) = m.rare_mut().and_then(|r| r.body.take()) else { return };
    if watched && !b.watched {
        b.yaw = pack_degrees(facing(m));
        b.look = look(m);
        b.lies = Lies::of(m);
        b.dress = Dress::of(m, &b);
        b.shade = Shade::of(m, m.passengers.len() + b.shape.parts(), b.dress.unseen);
        b.size = size(m);
        b.changed = false;
        let now = b.age;
        b.bones = stand(m, &b).into_iter().map(|p| Told { from: p, to: p, start: now, until: now, sent: (p, 0) }).collect();
    }
    b.watched = watched;
    m.body = Some(b);
}

/// The blocks of the place clients take its light from and of its eyes, when it is time to
/// look at them again.
pub fn wants_light(m: &mut Mob) -> Option<[[i32; 3]; 2]> {
    m.body.as_ref().filter(|b| b.watched)?;
    let up = seat(m, m.passengers.len())[1] as f64;
    let (pos, eye) = (m.pos, m.eye_height());
    let b = m.rare_mut()?.body.as_deref_mut()?;
    let block = |y: f64| [pos[0].floor() as i32, (pos[1] + y).floor() as i32, pos[2].floor() as i32];
    let there = block(up);
    if there == b.lit.0 && b.age.wrapping_sub(b.lit.1) < 20 {
        return None;
    }
    b.lit = (there, b.age);
    Some([there, block(eye)])
}

/// The light to show it in (as Java packs it), -1 for what its client finds.
pub fn set_light(m: &mut Mob, light: i32) {
    if let Some(b) = m.rare_mut().and_then(|r| r.body.as_mut()) {
        b.light = light;
    }
}

impl Dress {
    fn of(m: &Mob, b: &Body) -> Dress {
        let flags = m.data.byte(meta::ENTITY_SHARED_FLAGS);
        let name = match m.data.get(meta::ENTITY_CUSTOM_NAME) {
            Value::Text(t) if m.data.bool(meta::ENTITY_CUSTOM_NAME_VISIBLE) => t.clone(),
            _ => None,
        };
        Dress {
            hurt: m.hurt_time > 0 || m.dead,
            glows: flags & flag::GLOWING != 0,
            unseen: flags & flag::INVISIBLE != 0,
            name,
            light: b.light,
            held: held(m, b.shape),
            wears: if b.shape.limbs.is_empty() { Vec::new() } else { worn::SLOTS.map(|s| m.equipment[s].clone()).into() },
        }
    }
}

/// A glide begins with this, wherever it goes.
const START: u64 = 1 << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS;

/// What else has a client make up anew how a bone stands.
const AFRESH: u64 = 1 << meta::DISPLAY_BRIGHTNESS_OVERRIDE | 1 << meta::ITEM_DISPLAY_ITEM_STACK;

impl Dress {
    /// Which values of a bone are others than they were for `old`. `k`: the first one has the name;
    /// `hand`: what it holds in that hand is all there is of it.
    fn unlike(&self, old: &Dress, k: usize, hand: Option<usize>) -> u64 {
        // (A hit colours the bones, and what it wears is drawn on them.)
        let item = match hand {
            Some(h) => self.held.get(h) != old.held.get(h),
            None => self.hurt != old.hurt || self.wears != old.wears,
        };
        let name = k == 0 && self.name != old.name;
        u64::from(self.glows != old.glows) << meta::ENTITY_SHARED_FLAGS
            | u64::from(name) << meta::ENTITY_CUSTOM_NAME
            | u64::from(name) << meta::ENTITY_CUSTOM_NAME_VISIBLE
            | u64::from(self.light != old.light) << meta::DISPLAY_BRIGHTNESS_OVERRIDE
            | u64::from(self.unseen != old.unseen) << meta::DISPLAY_VIEW_RANGE
            | u64::from(item) << meta::ITEM_DISPLAY_ITEM_STACK
    }
}

impl Body {
    /// The entity data of the `k`th display, as it was sent last. Without `all` only how it
    /// stands is right.
    fn data(&self, k: usize, all: bool) -> Arc<Synced> {
        let mut d = Data::new(id::ITEM_DISPLAY);
        super::decor::display::define(&mut d, id::ITEM_DISPLAY);
        let (to, ticks) = self.bones[k].sent;
        d.set(meta::DISPLAY_TRANSLATION, Value::Vec3(to.at));
        d.set(meta::DISPLAY_LEFT_ROTATION, Value::Quat(to.turn));
        d.set(meta::DISPLAY_SCALE, Value::Vec3(to.size));
        d.set_int(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION, ticks as i32);
        d.force(meta::DISPLAY_TRANSFORMATION_INTERPOLATION_START_DELTA_TICKS, Value::Int(0));
        if all {
            let look = &self.dress;
            d.set_int(meta::DISPLAY_POS_ROT_INTERPOLATION_DURATION, CHANGE as i32);
            d.set_float(meta::DISPLAY_VIEW_RANGE, if look.unseen { 0.0 } else { VIEW_RANGE });
            d.set_int(meta::DISPLAY_BRIGHTNESS_OVERRIDE, look.light);
            d.set_flag(meta::ENTITY_SHARED_FLAGS, flag::GLOWING, look.glows);
            if let Some(name) = look.name.as_ref().filter(|_| k == 0) {
                d.set(meta::ENTITY_CUSTOM_NAME, Value::Text(Some(name.clone())));
                d.set_bool(meta::ENTITY_CUSTOM_NAME_VISIBLE, true);
            }
            let Some(&bone) = self.shape.drawn.get(k) else {
                let hand = k - self.shape.drawn.len();
                // (`ItemDisplayContext`: as people hold it, 1 in the left hand and 2 in the right one.)
                d.set_byte(meta::ITEM_DISPLAY_ITEM_DISPLAY, if self.shape.hands[hand].1 { 1 } else { 2 });
                d.set(meta::ITEM_DISPLAY_ITEM_STACK, Value::Item(look.held.get(hand).cloned().unwrap_or(ItemStack::EMPTY)));
                return d.snapshot();
            };
            d.set(meta::DISPLAY_RIGHT_ROTATION, Value::Quat(RIGHT_ROTATION));
            let mut item = ItemStack::new(content::get().map_or(0, |c| c.carrier), 1);
            item.set_component("item_model", Tag::String(self.shape.java_item_model(bone)));
            let body = if look.hurt { HURT } else { 0xff_ffff };
            if let Some(limb) = self.shape.limb(bone) {
                let on = worn::on(limb, &look.wears);
                let mut c = Compound::new();
                c.insert("colors", Tag::IntArray(vec![body, on[0].1, on[1].1]));
                c.insert("strings", Tag::List(8, on.map(|(asset, _)| Tag::String(asset)).into()));
                item.set_component("custom_model_data", Tag::Compound(c));
            } else if look.hurt {
                let mut c = Compound::new();
                c.insert("colors", Tag::IntArray(vec![body]));
                item.set_component("custom_model_data", Tag::Compound(c));
            }
            d.set(meta::ITEM_DISPLAY_ITEM_STACK, Value::Item(item));
        }
        d.snapshot()
    }

    /// The entity data of what the shadow rides, and of the shadow.
    fn shade(&self) -> [(u16, Arc<Synced>, u64); SHADE] {
        let mut seat = Data::new(id::INTERACTION);
        // (Clients have one of a block each way until they are told.)
        seat.define(meta::INTERACTION_WIDTH, Value::Float(1.0));
        seat.define(meta::INTERACTION_HEIGHT, Value::Float(1.0));
        seat.set_float(meta::INTERACTION_WIDTH, 0.0);
        seat.set_float(meta::INTERACTION_HEIGHT, -self.shade.up);
        let mut shadow = Data::new(id::ITEM_DISPLAY);
        super::decor::display::define(&mut shadow, id::ITEM_DISPLAY);
        shadow.set_float(meta::DISPLAY_SHADOW_RADIUS, self.shade.radius);
        [
            (id::INTERACTION, seat.snapshot(), 1 << meta::INTERACTION_WIDTH | 1 << meta::INTERACTION_HEIGHT),
            (id::ITEM_DISPLAY, shadow.snapshot(), 1 << meta::DISPLAY_SHADOW_RADIUS),
        ]
    }
}

/// The spawns of a mob's bones for a new Java viewer, after its own. `at` is where it is now. The
/// mob itself is told where the others were told of it last and moved from there; the bones only ride
/// along, which they never begin to do if they come into the world where the viewer has no land.
pub fn show(m: &Mob, at: [f64; 3], out: &mut Vec<MobSpawn>) {
    let Some(b) = m.body.as_deref().filter(|b| b.watched) else { return };
    let first = first(m, Some(b));
    let bones = (0..b.bones.len()).map(|k| (id::ITEM_DISPLAY, b.data(k, true)));
    let shade = b.shade().map(|(ty, data, _)| (ty, data));
    let last = b.bones.len() + SHADE - 1;
    for (k, (ty, data)) in bones.chain(shade).enumerate() {
        let id = first + k as i32;
        out.push(MobSpawn {
            id,
            // Made from the mob's own, so that no two entities share one.
            uuid: Uuid::from_u128(m.uuid.as_u128() ^ (k as u128 + 1) << 64),
            ty,
            pos: at,
            vel: [0.0; 3],
            told_vel: [0.0; 3],
            yaw: b.yaw as f32 * 360.0 / 256.0,
            pitch: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            on_ground: false,
            data,
            attrs: Vec::new(),
            equipment: Box::new([const { ItemStack::EMPTY }; slot::COUNT]),
            vehicle: Some(if k == last { id - 1 } else { m.id }),
            passengers: Vec::new(),
            seats: Vec::new(),
            // (Told once, with the last of them. The shadow rides the one before it.)
            vehicle_passengers: match last - k {
                0 => [id].into(),
                1 => passengers(m).into(),
                _ => Default::default(),
            },
            vehicle_seats: Default::default(),
            health: 0.0,
            max_health: 0.0,
            baby: false,
            spawn_data: 0,
            leash: None,
            instead: None,
        });
    }
}

/// What Java viewers of a mob's bones need to hear this tick.
pub fn changes(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let Some(mut b) = m.rare_mut().and_then(|r| r.body.take()) else { return };
    if b.watched {
        b.tell(m, out);
    }
    b.changed = false;
    m.body = Some(b);
}

impl Body {
    fn tell(&mut self, m: &Mob, out: &mut Vec<MobUpdate>) {
        let (now, first) = (self.age, first(m, Some(self)));
        let lies = Lies::of(m);
        self.changed |= lies != std::mem::replace(&mut self.lies, lies);
        if now % CHANGE == 0 {
            let yaw = pack_degrees(facing(m));
            if yaw != self.yaw {
                self.yaw = yaw;
                out.extend((0..self.bones.len()).map(|k| MobUpdate::Move {
                    id: first + k as i32,
                    ty: super::types_gen::id::ITEM_DISPLAY,
                    from: m.pos,
                    to: m.pos,
                    pos: false,
                    rot: true,
                    sync: false,
                    near: false,
                    yaw: facing(m),
                    pitch: 0.0,
                    head_yaw: 0.0,
                    on_ground: false,
                    path: Default::default(),
                }));
            }
            let look = look(m);
            if (0..2).any(|i| (look[i] - self.look[i]).abs() > LOOK) {
                (self.look, self.changed) = (look, true);
            }
            self.changed |= self.asks_anew();
        }
        if m.passengers != m.tracker.passengers || size(m) != self.size {
            self.size = size(m);
            self.changed = true;
        }
        let dress = Dress::of(m, self);
        let dressed = dress != self.dress;
        let was = std::mem::replace(&mut self.dress, dress);
        if dressed || self.changed {
            let shade = Shade::of(m, m.passengers.len() + self.bones.len(), self.dress.unseen);
            if shade != std::mem::replace(&mut self.shade, shade) {
                let ids = first + self.bones.len() as i32..;
                out.extend(ids.zip(self.shade()).map(|(id, (_, data, dirty))| MobUpdate::Data { id, data, dirty, health: 0.0, max_health: 0.0 }));
            }
        }

        let moves = self.moves();
        // How they stand that many ticks on, as far as somebody wants to know.
        let mut ahead = Ahead::of(m, self);
        for k in 0..self.bones.len() {
            let mut on = |n: u32| ahead.at(m, self, n, k);
            let told = self.bones[k];
            let shape = self.shape;
            let reach = || shape.drawn.get(k).map_or(LONG, |&bone| shape.reach(bone)) / 16.0;
            let from = told.now(now);
            let glide = if told.until > now {
                // On its way: is it still where it is to go?
                if !self.changed || apart(&on(told.until - now), &told.to, reach()) < SAME { None } else { Some(CHANGE) }
            } else if !moves || self.changed {
                Some(CHANGE)
            } else {
                let reach = reach();
                let fits = |n: u32, on: &mut dyn FnMut(u32) -> Placed| {
                    let to = on(n);
                    (1..n).all(|i| apart(&between(&from, &to, i as f32 / n as f32), &on(i), reach) < TOLERANCE)
                };
                Some(GLIDES.into_iter().find(|&n| fits(n, &mut on)).unwrap_or(GLIDES[GLIDES.len() - 1]))
            };
            let mut there = false;
            if let Some(n) = glide {
                let to = on(n);
                // (Not if the client has it on its way to somewhere else.)
                there = told.until <= now && apart(&from, &to, reach()) < SAME;
                // One that stands still is looked at again later.
                let until = now + if there && !moves { GLIDES[0] } else { n };
                self.bones[k] = Told { from, to: if there { from } else { to }, start: now, until, ..told };
            }
            let mut dirty = if dressed { self.dress.unlike(&was, k, k.checked_sub(self.shape.drawn.len())) } else { 0 };
            // `Display.tick`: with another item or brightness a client has the bone glide from where it
            // is, but by the clock of the glide before. So they come with the start of a new one.
            if glide.is_some() && !there || dirty & AFRESH != 0 {
                // What is new of how it is to stand, and that a glide begins: now, from where the
                // client has the bone.
                let b = &mut self.bones[k];
                (b.from, b.start) = (from, now);
                let (old, new) = (b.sent, (b.to, b.until.saturating_sub(now)));
                b.sent = new;
                dirty |= START
                    | u64::from(old.0.at != new.0.at) << meta::DISPLAY_TRANSLATION
                    | u64::from(old.0.turn != new.0.turn) << meta::DISPLAY_LEFT_ROTATION
                    | u64::from(old.0.size != new.0.size) << meta::DISPLAY_SCALE
                    | u64::from(old.1 != new.1) << meta::DISPLAY_TRANSFORMATION_INTERPOLATION_DURATION;
            }
            if dirty != 0 {
                out.push(MobUpdate::Data { id: first + k as i32, data: self.data(k, dressed), dirty, health: 0.0, max_health: 0.0 });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stand_ins_take_up_as_much_room() {
        assert_eq!(stand_in(id::ZOMBIE), None);
        for (ty, by) in [(id::SPIDER, id::SILVERFISH), (id::ENDERMAN, id::SKELETON), (id::ENDERMITE, id::SILVERFISH)] {
            let (t, (b, larger)) = (types::get(ty), stand_in(ty).unwrap());
            assert_eq!(b, by, "{}", t.name);
            let b = types::get(b);
            let (wide, high) = ((b.width as f64 * larger) / t.width as f64, (b.height as f64 * larger) / t.height as f64);
            assert!((wide * high - 1.0).abs() < 1e-3 && (0.6..1.7).contains(&wide), "{} is {wide} as wide", t.name);
        }
    }

    /// Wherever it is in what it does, its displays are to stand as its bones are worked out to.
    #[test]
    fn what_is_looked_up_is_what_is_worked_out() {
        use crate::plugin::shapes::tests::{beetle, knight};
        for (file, acts) in [(beetle(), true), (knight(), false)] {
            let shape: &'static Shape = Box::leak(Box::new(shapes::read("gems:some", &file, 5000).unwrap()));
            let mut m = Mob::new(id::COW, 1, [0.5, 64.0, 0.5], super::super::SpawnReason::Triggered);
            m.body = Some(Box::new(Body::new(shape, m.pos)));
            watch(&mut m, true);
            let (mut looked_up, mut played) = (0, 0);
            for t in 0..400 {
                // It walks for a while and stands for a while, looks about, strikes, and dies in the end.
                if t % 90 < 50 {
                    m.pos[0] += 0.1;
                }
                (m.head_yaw, m.pitch) = ((t % 70) as f32 - 30.0, (t % 50) as f32 - 20.0);
                if t % 61 == 30 {
                    swung(&mut m);
                }
                m.dead = t >= 380;
                tick(&mut m);
                changes(&mut m, &mut Vec::new());
                let b = m.body.as_deref().unwrap();
                played += b.act.is_some() as u32;
                let mut ahead = Ahead::of(&m, b);
                for on in 0..=GLIDES[0] {
                    looked_up += b.poses(on).is_some() as u32;
                    let mut bones = Vec::new();
                    bones_of(&m, b, on, &mut bones);
                    for k in 0..shape.parts() {
                        let (at, p) = (ahead.at(&m, b, on, k), shape.display(k, &bones[shape.bone_of(k) as usize]));
                        let seat = seat(&m, k);
                        let want = Placed { at: [0, 1, 2].map(|i| p.at[i] / 16.0 - seat[i]), ..p };
                        assert!(apart(&at, &want, 1.0) < 1e-3, "{t} {on} {k}: {at:?} {want:?}");
                    }
                }
            }
            assert!(looked_up > 5000 && (played > 50) == acts, "{looked_up} {played}");
        }
    }
}
