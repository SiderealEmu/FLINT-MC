//! Telling clients about mobs: what a viewer gets when a mob comes into view and what
//! changed each tick, as edition-neutral updates (a port of vanilla `ServerEntity`).
//! Connections turn these into Java or Bedrock packets.

use super::attrs::Modifier;
use super::data::Synced;
use super::{Mob, MobType, body, own, slot};
use crate::game::{DamageKind, ItemStack};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use uuid::Uuid;

/// Everything a client needs to show a mob (vanilla `sendPairingData`).
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct MobSpawn {
    pub id: i32,
    pub uuid: Uuid,
    pub ty: u16,
    /// The position base (later Java deltas are relative to it).
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    /// The motion viewers were last told, which is what Java's newcomers get too
    /// (`getLastSentMovement`).
    pub told_vel: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub body_yaw: f32,
    pub on_ground: bool,
    pub data: Arc<Synced>,
    pub attrs: Vec<(u8, f64, Vec<Modifier>)>,
    pub equipment: Box<[ItemStack; slot::COUNT]>,
    pub vehicle: Option<i32>,
    pub passengers: Vec<i32>,
    /// The passengers' seats (see `MobUpdate::Passengers`), filled in by the simulation.
    pub seats: Vec<[f32; 3]>,
    /// When riding: the vehicle's passengers (vanilla pairing of a passenger resends its
    /// vehicle's SET_PASSENGERS) and their seats.
    /// (One list for all who sit there.)
    pub vehicle_passengers: Arc<[i32]>,
    pub vehicle_seats: Arc<[[f32; 3]]>,
    pub health: f32,
    pub max_health: f32,
    pub baby: bool,
    /// The spawn packet's `data` (a projectile's owner id).
    pub spawn_data: i32,
    /// Who holds its lead (the pairing's `SET_ENTITY_LINK`).
    pub leash: Option<i32>,
    /// One that went in the same tick, looked just the same, and stood here: Java clients that have it
    /// may move it instead of getting this one (`stand_in.rs`). Its viewers are told that it went only
    /// after this.
    #[serde(default)]
    pub instead: Option<(i32, [f64; 3])>,
}

/// Who of those that are shown together says who sits on their mount: the last one on each, as
/// the client passes over the riders it does not know yet. By the mount's id.
pub fn last_riders<'a>(shown: impl IntoIterator<Item = &'a MobSpawn>) -> FxHashMap<i32, i32> {
    shown.into_iter().filter(|s| !s.vehicle_passengers.is_empty()).filter_map(|s| Some((s.vehicle?, s.id))).collect()
}

/// Only the last rider of each mount keeps the list of all who sit there.
pub fn say_once(shown: &mut [MobSpawn]) {
    let last = last_riders(&*shown);
    for s in shown.iter_mut().filter(|s| s.vehicle.is_some_and(|v| last.get(&v) != Some(&s.id))) {
        (s.vehicle_passengers, s.vehicle_seats) = Default::default();
    }
}

/// How the living got where they are since viewers were last told (`PositionPath`): clients let them
/// take as long for it. Plain when it took as long as clients assume, straight to the place.
#[derive(Clone, Debug, Default, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Path {
    /// The ticks the last stretch took; 0: a plain one.
    pub ticks: u16,
    /// Clients drop what they are still showing and start on this (`startImmediately`).
    pub now: bool,
    /// Where it bounced on the way, and the ticks up to there.
    pub turns: Option<Box<[([f64; 3], u16)]>>,
    /// A teleport put it there, and it goes on this fast (Java `TELEPORT_ENTITY`).
    pub put: Option<[f64; 3]>,
}

impl Path {
    pub fn is_plain(&self) -> bool {
        self.ticks == 0
    }

    /// The places on the way, with the ticks up to each; the last is `to`.
    pub fn steps(&self, to: [f64; 3]) -> impl Iterator<Item = ([f64; 3], u16)> {
        self.turns.iter().flatten().copied().chain((self.ticks > 0).then_some((to, self.ticks)))
    }
}

/// `SteppedInterpolationTracker`: the steps something living took since viewers were last told.
#[derive(Clone, Debug, Default)]
pub struct Steps {
    since: u16,
    started: bool,
    turns: Vec<([f64; 3], u16)>,
}

impl Steps {
    /// `updateTracking`, every tick: it is at `at`, and bounced off something since the last.
    fn tick(&mut self, at: [f64; 3], bounced: bool) {
        if std::mem::replace(&mut self.started, true) {
            self.since = self.since.saturating_add(1);
        }
        if bounced && self.since > 0 {
            self.turns.push((at, std::mem::take(&mut self.since)));
        }
    }

    /// What pistons and shulker boxes do clients do by themselves (`applyPredictedMovement`).
    pub fn shoved(&mut self, d: [f64; 3]) {
        self.turns.iter_mut().for_each(|t| t.0 = std::array::from_fn(|k| t.0[k] + d[k]));
    }

    /// `getPositionPath` and `clear`: the way to where it is now. `usual`: the ticks clients
    /// give a move that says nothing of its time.
    fn take(&mut self, now: bool, usual: u32) -> Path {
        let mut turns = std::mem::take(&mut self.turns);
        // (After a bounce in this very tick the way ends there.)
        let ticks = match std::mem::take(&mut self.since) {
            0 => turns.pop().map_or(0, |t| t.1),
            n => n,
        };
        if !now && turns.is_empty() && ticks as u32 == usual {
            return Path::default();
        }
        Path { ticks, now, turns: (!turns.is_empty()).then(|| turns.into()), put: None }
    }

    fn clear(&mut self) {
        self.turns.clear();
        self.since = 0;
    }
}

/// One change to a mob that its viewers need to hear about.
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum MobUpdate {
    /// Moved and/or turned. `from` is the base the move is relative to (Java), `to` the
    /// new position; `sync` asks for an absolute position (Java `ENTITY_POSITION_SYNC`), which
    /// may go to Java as a relative move if it is `near` (see `Owed`).
    Move {
        id: i32,
        ty: u16,
        from: [f64; 3],
        to: [f64; 3],
        pos: bool,
        rot: bool,
        sync: bool,
        near: bool,
        yaw: f32,
        pitch: f32,
        head_yaw: f32,
        on_ground: bool,
        path: Path,
    },
    /// Where and how something stands that came to rest after a `near` move, to the last bit
    /// (Java only, `Owed`).
    Exact {
        id: i32,
        head_yaw: f32,
        at: Stance,
    },
    /// Turned its head. `at`: where it is and how it stands, which Bedrock is told along with it.
    Head {
        id: i32,
        head_yaw: f32,
        at: Stance,
    },
    Motion {
        id: i32,
        vel: [f64; 3],
    },
    /// How a fireball and its like speed up, told along with their motion (Java only).
    Power {
        id: i32,
        power: f64,
    },
    /// Data values that changed (bits of `dirty`) and the whole current set.
    Data {
        id: i32,
        data: Arc<Synced>,
        dirty: u64,
        health: f32,
        max_health: f32,
    },
    Attributes {
        id: i32,
        list: Vec<(u8, f64, Vec<Modifier>)>,
    },
    Equipment {
        id: i32,
        slots: Vec<(u8, ItemStack)>,
    },
    /// What a mob with a shape of its own holds and wears, for Bedrock: Java clients have entities for
    /// it (`body`).
    OnShape {
        id: i32,
        slots: Vec<(u8, ItemStack)>,
    },
    /// A vanilla entity event (Java `ENTITY_EVENT` id).
    Event {
        id: i32,
        event: u8,
    },
    /// The same for what Bedrock shows in another way.
    JavaEvent {
        id: i32,
        event: u8,
    },
    /// Finished drinking a potion or milk (Bedrock only: Java has no event for it).
    Drank {
        id: i32,
        milk: bool,
    },
    /// An attack Bedrock shows as an actor event and Java not at all (a vex's charge).
    BedrockAttack {
        id: i32,
    },
    /// Came down hard (Bedrock only: Java is sent the particles).
    LandingDust {
        id: i32,
    },
    /// Shrugged off a hit (a sulfur cube with a block inside; Bedrock only, see
    /// `Action::Shrugged`).
    Shrugged {
        id: i32,
        kind: DamageKind,
    },
    /// Took damage (Java `DAMAGE_EVENT`, Bedrock hurt animation).
    Damage {
        id: i32,
        kind: DamageKind,
        attacker: Option<i32>,
        direct: Option<i32>,
        pos: Option<[f64; 3]>,
        /// Where the mob is now (its move is sent later).
        at: Option<[f64; 3]>,
        /// It is the end of the mob, of which Bedrock shows the death alone.
        #[serde(default)]
        deadly: bool,
    },
    /// Swung an arm.
    Swing {
        id: i32,
        offhand: bool,
        motion: crate::game::sim::arm::Motion,
    },
    /// Who rides the mob now. `seats`: each passenger's place on it in the mob's own frame
    /// (seat minus the passenger's attachment point; Bedrock seat offsets), filled in by the
    /// simulation.
    Passengers {
        id: i32,
        list: Vec<i32>,
        seats: Vec<[f32; 3]>,
    },
    /// Where a flying projectile is this tick, for clients that don't fly projectiles
    /// themselves between tracker updates (Bedrock; Java clients ignore it).
    Flight {
        id: i32,
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
    },
    /// Who holds its lead now, if anyone (Java `SET_ENTITY_LINK`).
    Leash {
        id: i32,
        holder: Option<i32>,
    },
    /// The way an experiment cart went since the last update (Java
    /// `MOVE_MINECART_ALONG_TRACK`; Bedrock shows it where the last stretch ends).
    CartSteps {
        id: i32,
        steps: Vec<super::vehicle::minecart::CartStep>,
    },
    /// Fed by a player (`Action::Fed`; Bedrock only).
    Fed {
        id: i32,
        item: ItemStack,
        grows: bool,
    },
    /// Hearts over a mob in love (Bedrock only).
    Hearts {
        id: i32,
    },
    /// An actor event with its data (Bedrock only).
    BedrockEvent {
        id: i32,
        event: u8,
        data: i32,
    },
    /// Where a fish is that comes for a bobber (x, z and the angle it swims at) and what it
    /// does, as an actor event (Bedrock only).
    Fish {
        id: i32,
        event: u8,
        at: [f32; 3],
    },
    /// As `Motion`, of a mob whose motion today's Java client does nothing with (`felt.rs`):
    /// only for older Java ones.
    Unfelt {
        id: i32,
        vel: [f64; 3],
    },
    /// What of a mob is new to Bedrock players far from it, who are told of it every sixth tick
    /// (`far.rs`). `placed`: its place counts too (it rides nothing).
    Far {
        id: i32,
        head_yaw: f32,
        at: Stance,
        news: u8,
        placed: bool,
    },
    /// The same for Bedrock players near it whose line is good, in every tick (`near_by.rs`).
    Near {
        id: i32,
        head_yaw: f32,
        at: Stance,
        news: u8,
        placed: bool,
    },
    /// Where a block of a moving structure is, by the middle of its bottom before it is turned,
    /// and how it is turned (Bedrock only: Java clients turn it by its data).
    Piece {
        id: i32,
        pos: [f64; 3],
        turn: [f32; 4],
    },
    /// `Data` of a mob of which nothing but its air changed, as that of a dolphin and of whoever
    /// drowns does in every tick. Clients show nobody's air but the player's own, so Bedrock players
    /// wait for the one that is `due`, which comes every sixth tick (`far.rs`). Java clients are told
    /// each time, as in vanilla, and not of that one.
    Air {
        id: i32,
        data: Arc<Synced>,
        due: bool,
    },
}

impl MobUpdate {
    pub fn id(&self) -> i32 {
        match self {
            MobUpdate::Move { id, .. }
            | MobUpdate::Exact { id, .. }
            | MobUpdate::Far { id, .. }
            | MobUpdate::Near { id, .. }
            | MobUpdate::Head { id, .. }
            | MobUpdate::Motion { id, .. }
            | MobUpdate::Power { id, .. }
            | MobUpdate::Data { id, .. }
            | MobUpdate::Attributes { id, .. }
            | MobUpdate::Equipment { id, .. }
            | MobUpdate::OnShape { id, .. }
            | MobUpdate::Event { id, .. }
            | MobUpdate::JavaEvent { id, .. }
            | MobUpdate::Drank { id, .. }
            | MobUpdate::BedrockAttack { id }
            | MobUpdate::LandingDust { id }
            | MobUpdate::Shrugged { id, .. }
            | MobUpdate::Damage { id, .. }
            | MobUpdate::Swing { id, .. }
            | MobUpdate::Passengers { id, .. }
            | MobUpdate::Flight { id, .. }
            | MobUpdate::Leash { id, .. }
            | MobUpdate::Fed { id, .. }
            | MobUpdate::Hearts { id }
            | MobUpdate::BedrockEvent { id, .. }
            | MobUpdate::Fish { id, .. }
            | MobUpdate::CartSteps { id, .. }
            | MobUpdate::Piece { id, .. }
            | MobUpdate::Air { id, .. }
            | MobUpdate::Unfelt { id, .. } => *id,
        }
    }

    pub fn id_mut(&mut self) -> &mut i32 {
        match self {
            MobUpdate::Move { id, .. }
            | MobUpdate::Exact { id, .. }
            | MobUpdate::Near { id, .. }
            | MobUpdate::Far { id, .. }
            | MobUpdate::Head { id, .. }
            | MobUpdate::Motion { id, .. }
            | MobUpdate::Power { id, .. }
            | MobUpdate::Data { id, .. }
            | MobUpdate::Attributes { id, .. }
            | MobUpdate::Equipment { id, .. }
            | MobUpdate::OnShape { id, .. }
            | MobUpdate::Event { id, .. }
            | MobUpdate::JavaEvent { id, .. }
            | MobUpdate::Drank { id, .. }
            | MobUpdate::BedrockAttack { id }
            | MobUpdate::LandingDust { id }
            | MobUpdate::Shrugged { id, .. }
            | MobUpdate::Damage { id, .. }
            | MobUpdate::Swing { id, .. }
            | MobUpdate::Passengers { id, .. }
            | MobUpdate::Flight { id, .. }
            | MobUpdate::Leash { id, .. }
            | MobUpdate::Fed { id, .. }
            | MobUpdate::Hearts { id }
            | MobUpdate::BedrockEvent { id, .. }
            | MobUpdate::Fish { id, .. }
            | MobUpdate::CartSteps { id, .. }
            | MobUpdate::Piece { id, .. }
            | MobUpdate::Air { id, .. }
            | MobUpdate::Unfelt { id, .. } => id,
        }
    }
}

/// `Mth.packDegrees`.
pub fn pack_degrees(a: f32) -> u8 {
    (a * 256.0 / 360.0).floor() as i32 as u8
}

/// How a mob's viewers have it once they took in an update.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Stance {
    pub ty: u16,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

impl MobUpdate {
    /// Where a move or a turn of the head leaves the mob.
    pub fn stance(&self) -> Option<Stance> {
        match *self {
            // (What is not told differs too little to be seen.)
            MobUpdate::Move { ty, from, to, pos, sync, yaw, pitch, on_ground, .. } => {
                Some(Stance { ty, pos: if pos || sync { to } else { from }, yaw, pitch, on_ground })
            }
            MobUpdate::Head { at, .. } => Some(at),
            _ => None,
        }
    }
}

/// Vanilla tells an absolute position whenever something living leaves or touches the ground:
/// 44 bytes, 29% of all that players who run and jump are sent besides chunks. All the game does with
/// it is what it does with a relative move of 14, which says the ground too: it goes there in
/// the same time. Only the last bits differ (1/8192 block, and angles in 1/256 of a turn), as they
/// do after any other move. So Java is told such a move as a relative one, and the last bits
/// once it has stood still for a while, when vanilla's players would have them as well.
#[derive(Clone, Copy, Debug, Default)]
pub struct Owed(Option<i32>);

/// Ticks of rest after which the last bits go out: the game is done moving it there by then, and
/// slimes and their like have jumped again (they wait up to 29).
const REST: i32 = 30;

impl Owed {
    /// Viewers were told a move in tick `now`: a `near` one, an absolute one or another.
    fn told(&mut self, now: i32, sync: bool, near: bool) {
        self.0 = if near || self.0.is_some() && !sync { Some(now.wrapping_add(REST)) } else { None };
    }

    /// Nothing changed up to tick `now`. Whether the last bits are to be told.
    fn rests(&mut self, now: i32) -> bool {
        let due = self.0.is_some_and(|at| now.wrapping_sub(at) >= 0);
        if due {
            self.0 = None;
        }
        due
    }
}

/// What a mob's viewers were last told (vanilla `ServerEntity` state).
#[derive(Debug, Default)]
pub struct Tracker {
    pub base: [f64; 3],
    pub yaw: u8,
    pub pitch: u8,
    pub head: u8,
    pub vel: [f64; 3],
    pub ticks: i32,
    pub teleport_delay: i32,
    pub was_on_ground: bool,
    pub was_riding: bool,
    /// `requiresPrecisePosition`: every position update is an absolute one.
    pub precise: bool,
    pub passengers: Vec<i32>,
    /// `needsSync`: send position and motion now (teleports, knockback).
    pub force: bool,
    /// `syncVelocity`/`hurtMarked`: send the velocity at the end of this tick.
    pub sync_velocity: bool,
    /// Started (the first `start` call sets the base).
    pub started: bool,
    /// What viewers are told once they have the mob (`spawnAnim` on a new mob).
    pub early: Vec<MobUpdate>,
    /// The equipment changed since the viewers were told (`detectEquipmentUpdates`).
    pub equipment: bool,
    /// What viewers were told it wears (`lastEquipmentItems`). `None`: nothing at all.
    pub worn: Option<Box<[ItemStack; slot::COUNT]>>,
    /// The lead was tied, moved to another holder or taken off.
    pub leash: bool,
    /// A Bedrock rider steered it this tick: the rider sees where the server moves it, so it
    /// is sent every tick (as Mojang's Bedrock server does).
    pub steered: bool,
    /// Boats and minecarts: where it was the last time (`vehicle::bedrock_extras`).
    pub last: [f64; 3],
    /// Bounced off something since the last tick (`syncPosition`).
    pub bounced: bool,
    /// How the living went since viewers were told.
    pub steps: Steps,
    /// The last bits of where it is.
    pub owed: Owed,
    /// Whether Java clients need its motion.
    pub felt: super::felt::Felt,
    /// What Bedrock players far away were told.
    pub far: super::far::Told,
    /// What those were told who are near and hear of it in each tick.
    pub near: super::near_by::Told,
    /// Some Java clients may have the body of another one for it (`decor::stand_in`).
    pub stands_in: bool,
}

crate::clone_fields!(Tracker {
    base, yaw, pitch, head, vel, ticks, teleport_delay, was_on_ground, was_riding, precise, passengers, force, sync_velocity, started, early,
    equipment, worn, leash, steered, last, bounced, steps, owed, felt, far, near, stands_in,
});

/// The ticks at which clients hear where mobs and players are. Every kind has its rhythm (most mobs
/// every third tick, players every second), and in vanilla each entity keeps it from the tick it came
/// into the world in. So the mobs around a player speak up in all three ticks, and each of those
/// messages has its wrapping: as much as what is in it, or more. Here the whole world keeps the same
/// time, and in the ticks between a player often is sent nothing at all. (Far mobs come every sixth
/// tick on Bedrock, `far.rs`, and things by the world's clock too, `Event::ThingsGo`.)
///
/// `ticks`, one tick after an entity was first looked at in the world's tick `now`: in step with the
/// world, and what goes by the minute (a place told again every 60 ticks) spread over the entities.
fn in_step(now: u64, id: i32) -> i32 {
    ((now + 1) % 6) as i32 + 6 * (1 + id.rem_euclid(9))
}

impl Tracker {
    /// Has a mob that was just told of for the first time keep the world's time.
    pub fn keep_time(m: &mut Mob, now: u64) {
        // (Shots go by themselves on the client, and are put right so many ticks after they flew.)
        if m.tracker.ticks == 1 && m.t.interval == 3 {
            m.tracker.ticks = in_step(now, m.id);
        }
    }

    /// It sits at `pos` now. Riders send no moves: a new viewer gets the seat. One that came into the
    /// world this tick is shown where it came, as vanilla shows it at once.
    pub fn rides_at(&mut self, pos: [f64; 3]) {
        if self.ticks > 0 {
            self.base = pos;
        }
    }

    /// Begin tracking at the mob's current state (the `ServerEntity` constructor).
    pub fn start(m: &Mob) -> Tracker {
        Tracker {
            base: tracked_pos(m),
            yaw: pack_degrees(m.yaw),
            pitch: pack_degrees(m.pitch),
            head: pack_degrees(m.head_yaw),
            vel: m.vel,
            ticks: 0,
            teleport_delay: 0,
            was_on_ground: m.on_ground,
            was_riding: false,
            precise: false,
            passengers: m.passengers.clone(),
            // (One that was loaded or summoned says how it moves in its first tick, `Entity.load`.)
            force: m.tracker.force,
            sync_velocity: false,
            started: true,
            early: Vec::new(),
            equipment: false,
            worn: None,
            leash: false,
            steered: false,
            last: m.pos,
            bounced: false,
            steps: Steps::default(),
            owed: Owed::default(),
            felt: Default::default(),
            far: Default::default(),
            near: Default::default(),
            stands_in: false,
        }
    }
}

/// The position clients follow (`Entity.trackingPosition`): the entity's own, except that
/// item frames and paintings report the block they hang in.
#[inline]
fn tracked_pos(m: &Mob) -> [f64; 3] {
    if m.t.is_a(super::types_gen::base::BLOCKATTACHEDENTITY) { super::decor::tracking_pos(m) } else { m.pos }
}

/// `Entity.sendTeleportTransitionToPlayers`: the types clients move by themselves and those that have
/// no updates of their own are put there at once; the others go with their next update.
pub fn teleported(m: &Mob) -> Option<MobUpdate> {
    use super::types_gen::id;
    let own = super::projectile::class(m.ty).is_some() || m.t.interval >= i32::MAX as u32 || (m.ty == id::ENDER_DRAGON && m.health <= 0.0);
    own.then(|| put(m))
}

/// The packet that puts an entity where it is, however far that is (`ClientboundTeleportEntityPacket`).
pub fn put(m: &Mob) -> MobUpdate {
    MobUpdate::Move {
        id: m.id,
        ty: m.shown_type(),
        from: m.pos,
        to: m.pos,
        pos: true,
        rot: true,
        sync: true,
        near: false,
        yaw: m.yaw,
        pitch: m.pitch,
        head_yaw: m.head_yaw,
        on_ground: m.on_ground,
        path: Path { put: Some(m.vel), ..Path::default() },
    }
}

/// What a new viewer gets (`sendPairingData`).
pub fn spawn(m: &Mob) -> MobSpawn {
    let t = &m.tracker;
    let person = m.looks_like_a_person();
    let attrs = if m.t.has(MobType::LIVING) { m.attrs.sync_list(m.t, true) } else { Vec::new() };
    let mut data = if person { own::person(m) } else { m.data.snapshot() };
    let grown = grown(m);
    if !person && data.grown != grown {
        Arc::make_mut(&mut data).grown = grown;
    }
    MobSpawn {
        id: m.id,
        uuid: m.uuid,
        ty: m.shown_type(),
        // (`LeashFenceKnotEntity.getAddEntityPacket`: the block it is in.)
        pos: if m.ty == super::types_gen::id::LEASH_KNOT { t.base.map(f64::floor) } else { t.base },
        vel: m.vel,
        told_vel: t.vel,
        yaw: t.yaw as f32 * 360.0 / 256.0,
        // The byte is signed: a mob looking up is shown at -14 degrees, not 346 (Bedrock
        // takes the angle as it comes).
        pitch: t.pitch as i8 as f32 * 360.0 / 256.0,
        head_yaw: t.head as f32 * 360.0 / 256.0,
        body_yaw: m.body_yaw,
        on_ground: m.on_ground,
        data,
        attrs: shown_attributes(m, attrs),
        equipment: Box::new(body::gear(m)),
        vehicle: m.vehicle,
        passengers: m.passengers.clone(),
        seats: Vec::new(),
        vehicle_passengers: Default::default(),
        vehicle_seats: Default::default(),
        health: m.health,
        max_health: m.max_health(),
        // (A young person is a small one: `own::person_attributes`.)
        baby: !person && m.is_baby(),
        spawn_data: m.b.spawn_data(m),
        leash: m.leash.as_ref().and_then(|l| l.holder()),
        instead: None,
    }
}

/// One nobody was told of before this pass is known with all it has: that came along with its spawn.
/// (Vanilla says it all a second time, which changes nothing.) Goes before its first `changes`, in
/// the same pass as its spawn.
pub fn told_at_birth(m: &mut Mob) {
    if m.tracker.ticks == 0 {
        m.data.take_dirty();
        m.attrs.changed = 0;
    }
}

/// The `scale` attribute, for Bedrock (`Synced::grown`).
fn grown(m: &Mob) -> f32 {
    if m.t.has(MobType::LIVING) { m.attrs.get(super::types_gen::attr::SCALE) as f32 } else { 1.0 }
}

/// The attributes clients are sent of a mob: those of what they are shown it as.
fn shown_attributes(m: &Mob, list: Vec<(u8, f64, Vec<Modifier>)>) -> Vec<(u8, f64, Vec<Modifier>)> {
    if m.looks_like_a_person() { own::person_attributes(m, list) } else { body::attributes(m, list) }
}

/// How many of the next `changes` have nothing to say of one that stands still and does nothing
/// (`at_rest.rs`), as long as nobody changes it. `None`: there is something.
pub fn silent_rounds(m: &Mob) -> Option<u32> {
    let t = &m.tracker;
    // (The second tick may bring it in step with the world, `keep_time`.)
    let told = t.started && t.ticks > 1 && t.early.is_empty() && t.owed.0.is_none() && t.passengers.is_empty() && !t.was_riding && !t.precise;
    let asked = t.force || t.sync_velocity || t.equipment || t.leash || t.steered || t.bounced || m.data.dirty != 0 || m.data.riding_dirty;
    let there = t.base == tracked_pos(m) && t.vel == m.vel && t.was_on_ground == m.on_ground;
    let turned = [t.yaw, t.pitch, t.head] != [m.yaw, m.pitch, m.head_yaw].map(pack_degrees);
    if !told || asked || !there || turned || m.t.has(MobType::LIVING) && m.attrs.changed != 0 || !t.steps.turns.is_empty() {
        return None;
    }
    let Some(every) = regular(m) else { return (!m.t.has(MobType::LIVING)).then_some(u32::MAX) };
    // Its place is told again with each 60th tick, and in full after 400 looks.
    let first = (-t.ticks).rem_euclid(every);
    let sixtieth = (0..60).map(|n| first + n * every).find(|k| (t.ticks + k) % 60 == 0).unwrap_or(first);
    let in_full = first + (400 - t.teleport_delay).max(0) * every;
    Some(sixtieth.min(in_full).min(super::far::silent(m)) as u32)
}

/// Every how many ticks it is looked at for news (`EntityType.updateInterval`), if ever.
fn regular(m: &Mob) -> Option<i32> {
    (m.t.interval > 0 && m.t.interval < i32::MAX as u32).then_some(m.t.interval as i32)
}

/// So many `changes` were left out because there was nothing to say (`silent_rounds`).
pub fn rounds_missed(m: &mut Mob, rounds: u32) {
    let n = rounds as i32;
    if let Some(every) = regular(m) {
        let first = (-m.tracker.ticks).rem_euclid(every);
        m.tracker.teleport_delay += (n - first + every - 1).max(0) / every;
    }
    if m.t.has(MobType::LIVING) && n > 0 {
        // The steps of the way to where it is are counted anew after each look for news.
        let since = regular(m).map_or(n, |every| (m.tracker.ticks + n - 1).rem_euclid(every));
        let steps = &mut m.tracker.steps;
        let looked = since < n;
        steps.since = if looked { since as u16 } else { steps.since.saturating_add(n as u16) };
        m.tracker.felt.stood(rounds);
    }
    m.tracker.ticks += n;
    // (`felt` would have counted for others, too, but asks for that only of what lives.)
}

/// `ServerEntity.sendChanges`: the updates for this tick (empty when nothing changed). What it
/// tells of one that may be at rest (`at_rest.rs`) has to be known in `silent_rounds`, too.
pub fn changes(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    if !m.tracker.started {
        m.tracker = Tracker::start(m);
    }
    if let Some(at) = super::decor::moving::lead(m) {
        return structure_changes(m, at, out);
    }
    body::tick(m);
    let size = grown(m);
    m.data.set_grown(size);
    // Nobody saw it before this pass: what it has now came along with its spawn.
    let first = m.tracker.ticks == 0;
    out.append(&mut m.tracker.early);
    super::felt::tick(m, out);
    // `handleEquipmentChanges`: what a mob spawned with came along with it, so only a later
    // change is sent: the slots that hold something else.
    if std::mem::take(&mut m.tracker.equipment) || first {
        let gear = body::gear(m);
        if !first {
            let worn = m.tracker.worn.as_deref();
            let other = |s: usize, item: &ItemStack| worn.map_or(!item.is_empty(), |w| w[s] != *item);
            let slots: Vec<_> = gear.iter().enumerate().filter(|(s, i)| other(*s, i)).map(|(s, i)| (s as u8, i.clone())).collect();
            let (on_shape, slots): (Vec<_>, Vec<_>) = slots.into_iter().partition(|(s, _)| m.body.is_some() && body::SHOWN.contains(&(*s as usize)));
            if !slots.is_empty() {
                out.push(MobUpdate::Equipment { id: m.id, slots });
            }
            if !on_shape.is_empty() {
                out.push(MobUpdate::OnShape { id: m.id, slots: on_shape });
            }
        }
        m.tracker.worn = gear.iter().any(|i| !i.is_empty()).then(|| Box::new(gear));
    }
    if m.passengers != m.tracker.passengers {
        m.tracker.passengers = m.passengers.clone();
        out.push(MobUpdate::Passengers { id: m.id, list: body::passengers(m), seats: Vec::new() });
    }
    let cur = tracked_pos(m);
    let interval = m.t.interval;
    let living = m.t.has(MobType::LIVING);
    let bounced = std::mem::take(&mut m.tracker.bounced);
    if living {
        m.tracker.steps.tick(cur, bounced);
    } else if bounced && interval == 3 {
        // `UpdateInterval.nextInterval`: viewers are told of it at once.
        m.tracker.steered = true;
    } else if bounced {
        let n = interval as i32;
        m.tracker.ticks = if interval < i32::MAX as u32 && n > 0 { m.tracker.ticks / n * n + n } else { 0 };
    }
    let steered = std::mem::take(&mut m.tracker.steered);
    let periodic = steered || (interval < i32::MAX as u32 && interval > 0 && m.tracker.ticks % interval as i32 == 0);
    if m.t.is_a(super::types_gen::base::VEHICLEENTITY) {
        super::vehicle::bedrock_extras(m);
    } else if m.ty == super::types_gen::id::ARMOR_STAND {
        super::decor::stand::bedrock_extras(m);
    }
    // (Attributes wait for the next update.)
    let data_dirty = m.data.dirty != 0;
    if m.tracker.force || periodic || data_dirty {
        let yaw_n = pack_degrees(m.yaw);
        let pitch_n = pack_degrees(m.pitch);
        let rot = yaw_n != m.tracker.yaw || pitch_n != m.tracker.pitch;
        if m.vehicle.is_some() {
            if rot {
                out.push(MobUpdate::Move {
                    id: m.id,
                    ty: m.shown_type(),
                    from: m.tracker.base,
                    to: cur,
                    pos: false,
                    rot: true,
                    sync: false,
                    near: false,
                    yaw: m.yaw,
                    pitch: m.pitch,
                    head_yaw: m.head_yaw,
                    on_ground: m.on_ground,
                    path: Path::default(),
                });
                m.tracker.yaw = yaw_n;
                m.tracker.pitch = pitch_n;
            }
            m.tracker.steps.clear();
            m.tracker.base = cur;
            dirty_data(m, out);
            m.tracker.was_riding = true;
        } else if super::vehicle::minecart::cart(m).is_some_and(|c| c.experimental) {
            cart_steps(m, cur, yaw_n, pitch_n, rot, out);
        } else {
            m.tracker.teleport_delay += 1;
            let d = [cur[0] - m.tracker.base[0], cur[1] - m.tracker.base[1], cur[2] - m.tracker.base[2]];
            let moved = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= 7.6293945E-6f32 as f64;
            let arrow = m.t.is_a(super::types_gen::base::ABSTRACTARROW);
            // (Vanilla says again where it is right after its spawn. For a display that is no news.)
            let again = m.tracker.ticks % 60 == 0 && !(first && m.t.is_a(super::types_gen::base::DISPLAY));
            let send_pos = moved || again || arrow;
            let path = if living { m.tracker.steps.take(m.tracker.force, super::types::get(m.shown_type()).interval) } else { Path::default() };
            let pkt = move_packet(m, cur, path, send_pos, rot || arrow);
            let gliding = m.data.flag(super::types_gen::meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING);
            if m.tracker.force || m.t.has(MobType::DELTAS) || gliding {
                let v = m.vel;
                let l = m.tracker.vel;
                let dd = (v[0] - l[0]).powi(2) + (v[1] - l[1]).powi(2) + (v[2] - l[2]).powi(2);
                if dd > 1.0e-7 || (dd > 0.0 && v[0] * v[0] + v[1] * v[1] + v[2] * v[2] == 0.0) {
                    m.tracker.vel = v;
                    out.push(m.tracker.felt.motion(m.id, v));
                    if super::projectile::class(m.ty) == Some(super::projectile::Class::Hurting)
                        && let Some(p) = super::projectile::proj(m)
                    {
                        out.push(MobUpdate::Power { id: m.id, power: p.acceleration });
                    }
                }
            }
            if let Some(p) = pkt {
                let (has_pos, has_rot, sync, near) = match &p {
                    MobUpdate::Move { pos, rot, sync, near, .. } => (*pos, *rot, *sync, *near),
                    _ => (false, false, false, false),
                };
                // (The place told again once in a while is no news.)
                if moved || has_rot || sync {
                    m.tracker.owed.told(m.tracker.ticks, sync, near);
                }
                out.push(p);
                dirty_data(m, out);
                if has_pos {
                    m.tracker.base = cur;
                }
                if has_rot {
                    m.tracker.yaw = yaw_n;
                    m.tracker.pitch = pitch_n;
                }
                if sync && !near {
                    m.tracker.head = pack_degrees(m.head_yaw);
                }
            } else {
                if m.tracker.owed.rests(m.tracker.ticks) {
                    let at = Stance { ty: m.shown_type(), pos: m.tracker.base, yaw: m.yaw, pitch: m.pitch, on_ground: m.on_ground };
                    out.push(MobUpdate::Exact { id: m.id, head_yaw: m.head_yaw, at });
                }
                dirty_data(m, out);
            }
            m.tracker.was_riding = false;
        }
        let head = pack_degrees(m.head_yaw);
        if head != m.tracker.head {
            let at = Stance { ty: m.shown_type(), pos: m.tracker.base, yaw: m.yaw, pitch: m.pitch, on_ground: m.on_ground };
            out.push(MobUpdate::Head { id: m.id, head_yaw: m.head_yaw, at });
            m.tracker.head = head;
        }
        m.tracker.force = false;
    }
    if m.data.riding_dirty {
        // What only Bedrock shows does not make the entity send its place (vanilla knows
        // nothing of it).
        dirty_look(m, out);
    }
    m.tracker.ticks += 1;
    if m.tracker.sync_velocity {
        m.tracker.sync_velocity = false;
        out.push(m.tracker.felt.motion(m.id, m.vel));
    }
    // `setLeashedTo` and `dropLeash` tell the viewers at once (after the data, where
    // Bedrock clients have the holder). A lead it was first shown with needs no second word.
    if std::mem::take(&mut m.tracker.leash) && !first {
        out.push(MobUpdate::Leash { id: m.id, holder: m.leash.as_ref().and_then(|l| l.holder()) });
    }
    body::changes(m, out);
}

/// A moving structure (`decor/moving.rs`): `at` is where Java clients are to have it, a few
/// ticks from now.
fn structure_changes(m: &mut Mob, at: [f64; 3], out: &mut Vec<MobUpdate>) {
    if m.passengers != m.tracker.passengers {
        m.tracker.passengers = m.passengers.clone();
        out.push(MobUpdate::Passengers { id: m.id, list: super::decor::moving::passengers(m), seats: Vec::new() });
    }
    dirty_data(m, out);
    let b = m.tracker.base;
    let moved = (0..3).map(|i| (at[i] - b[i]) * (at[i] - b[i])).sum::<f64>() >= 1e-9;
    m.tracker.teleport_delay = if moved { m.tracker.teleport_delay + 1 } else { 0 };
    m.tracker.was_on_ground = m.on_ground;
    if moved {
        out.extend(move_packet(m, at, Path::default(), true, false));
        m.tracker.base = at;
    }
    super::decor::moving::changes(m, out);
    m.tracker.ticks += 1;
    m.tracker.force = false;
}

/// `handleMinecartPosRot`: an experiment cart sends the stretches it went, or (when it went
/// none and something changed) where it is now as one stretch.
fn cart_steps(m: &mut Mob, cur: [f64; 3], yaw_n: u8, pitch_n: u8, rot: bool, out: &mut Vec<MobUpdate>) {
    dirty_data(m, out);
    let id = m.id;
    let (pos, vel, yaw, pitch) = (m.pos, m.vel, m.yaw, m.pitch);
    let Some(c) = super::vehicle::minecart::cart_mut(m) else { return };
    let steps = std::mem::take(&mut c.steps);
    if steps.is_empty() {
        let l = m.tracker.vel;
        let dd = (vel[0] - l[0]).powi(2) + (vel[1] - l[1]).powi(2) + (vel[2] - l[2]).powi(2);
        let b = m.tracker.base;
        let d = [cur[0] - b[0], cur[1] - b[1], cur[2] - b[2]];
        let moved = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= 7.6293945E-6f32 as f64;
        if moved || m.tracker.ticks % 60 == 0 || rot || dd > 1.0e-7 {
            out.push(MobUpdate::CartSteps { id, steps: vec![super::vehicle::minecart::CartStep { pos, vel, yaw, pitch, weight: 1.0 }] });
        }
    } else {
        out.push(MobUpdate::CartSteps { id, steps });
    }
    m.tracker.yaw = yaw_n;
    m.tracker.pitch = pitch_n;
    m.tracker.base = pos;
}

/// `createMovePacket`.
fn move_packet(m: &mut Mob, cur: [f64; 3], path: Path, send_pos: bool, rot: bool) -> Option<MobUpdate> {
    let mk = |m: &Mob, pos: bool, rot: bool, sync: bool, near: bool, path: Path| MobUpdate::Move {
        id: m.id,
        ty: m.shown_type(),
        from: m.tracker.base,
        to: cur,
        pos,
        rot,
        sync,
        near,
        yaw: m.yaw,
        pitch: m.pitch,
        head_yaw: m.head_yaw,
        on_ground: m.on_ground,
        path,
    };
    let absolute = m.tracker.precise || m.tracker.teleport_delay > 400 || m.tracker.was_riding;
    if absolute || m.tracker.was_on_ground != m.on_ground {
        m.tracker.was_on_ground = m.on_ground;
        m.tracker.teleport_delay = 0;
        // (What carries a player takes them along with an absolute position.)
        if !absolute && m.passengers.is_empty() && may_be_near(m.shown_type()) && is_near(m.tracker.base, cur, &path) {
            return Some(mk(m, true, rot, true, true, path));
        }
        return Some(mk(m, true, true, true, false, path));
    }
    if send_pos {
        if too_far(m.tracker.base, cur, &path) {
            return Some(mk(m, true, true, true, false, path));
        }
        return Some(mk(m, true, rot, false, false, path));
    }
    rot.then(|| mk(m, false, true, false, false, Path::default()))
}

/// Whether leaving or touching the ground may be told of the type by a relative move (`Owed`): the living, but
/// for those that Bedrock turns by other angles than their head's.
fn may_be_near(ty: u16) -> bool {
    use super::types_gen::{base, id};
    let t = super::types::get(ty);
    t.has(MobType::LIVING) && ty != id::ARMOR_STAND && !t.is_a(base::SQUID)
}

/// Whether a relative move takes viewers there.
fn is_near(from: [f64; 3], to: [f64; 3], path: &Path) -> bool {
    path.put.is_none() && !too_far(from, to, path)
}

/// `VecDeltaCodec.isDeltaTooBig` for any stretch of the way.
pub(super) fn too_far(from: [f64; 3], to: [f64; 3], path: &Path) -> bool {
    let enc = |v: f64| (v * 4096.0 + 0.5).floor() as i64;
    let far = |a: [f64; 3], b: [f64; 3]| (0..3).any(|k| !(-32768..=32767).contains(&(enc(b[k]) - enc(a[k]))));
    let mut at = from;
    path.turns.iter().flatten().any(|t| far(std::mem::replace(&mut at, t.0), t.0)) || far(at, to)
}

/// What a player's Java viewers were last told: vanilla `ServerEntity` for a player
/// (`EntityType.PLAYER` updates every 2 ticks, and at once when its data changed or something
/// moved it that clients cannot know of): relative moves against a base every viewer shares,
/// rotation and head turns only when they change, and an absolute position sync on landing or
/// taking off, after riding, after 400 updates and for jumps over 8 blocks. It starts anew
/// with every body (`PlayerTracker::start`): on joining, coming back to life and in another world.
/// Players' data and equipment go their own ways (not from here).
#[derive(Clone, Debug, Default)]
pub struct PlayerTracker {
    base: [f64; 3],
    yaw: u8,
    pitch: u8,
    head: u8,
    /// `lastSentMovement`.
    vel: [f64; 3],
    ticks: i32,
    teleport_delay: i32,
    was_on_ground: bool,
    was_riding: bool,
    started: bool,
    /// Where the head points (`yHeadRot`): it follows the body at the end of the player's own
    /// turn, or when the server turns the player.
    pub facing: f32,
    /// `Player::placed` when the head was last seen to: a teleport turns it along.
    pub placed: u32,
    /// Pushed, thrown, jumped (`needsSync`): viewers are told at once, with the motion.
    pub force: bool,
    /// Its synched data changed since the last tick.
    pub data_changed: bool,
    /// Bounced off something since the last tick (`syncPosition`).
    pub bounced: bool,
    steps: Steps,
    owed: Owed,
}

/// `EntityType.PLAYER` `updateInterval`.
pub const PLAYER_UPDATE_INTERVAL: i32 = 2;

/// How a player is now, for `PlayerTracker::changes`.
pub struct Body<'a> {
    pub id: i32,
    pub pos: &'a crate::game::Pos,
    /// The server's idea of its motion and of the ground below (`MeleeState`).
    pub vel: [f64; 3],
    pub on_ground: bool,
    pub riding: bool,
    pub gliding: bool,
}

impl PlayerTracker {
    /// A body that just came into a world.
    pub fn start(pos: &crate::game::Pos, vel: [f64; 3], on_ground: bool) -> PlayerTracker {
        PlayerTracker {
            base: [pos.x, pos.y, pos.z],
            yaw: pack_degrees(pos.yaw),
            pitch: pack_degrees(pos.pitch),
            head: pack_degrees(pos.yaw),
            vel,
            was_on_ground: on_ground,
            started: true,
            facing: pos.yaw,
            ..Default::default()
        }
    }

    /// Where those who see the player were told it is: what comes next counts from there.
    pub fn told(&self) -> Option<crate::game::EntityToldAt> {
        let turn = |a: u8| a as i8 as f32 * 360.0 / 256.0;
        self.started.then(|| crate::game::EntityToldAt { pos: self.base, vel: self.vel, yaw: turn(self.yaw), pitch: turn(self.pitch), head: turn(self.head) })
    }

    /// One tick of `ServerEntity.sendChanges` for a player. Updates go to `out`. Whether this
    /// was a tick in which something could be told (`sendDirtyEntityData`).
    pub fn changes(&mut self, b: &Body, now: u64, out: &mut Vec<MobUpdate>) -> bool {
        let (id, pos) = (b.id, b.pos);
        let cur = [pos.x, pos.y, pos.z];
        if !self.started {
            *self = PlayerTracker::start(pos, b.vel, b.on_ground);
        }
        self.steps.tick(cur, std::mem::take(&mut self.bounced));
        let force = std::mem::take(&mut self.force);
        let due = std::mem::take(&mut self.data_changed) | force | (self.ticks % PLAYER_UPDATE_INTERVAL == 0);
        if due {
            let (yaw_n, pitch_n) = (pack_degrees(pos.yaw), pack_degrees(pos.pitch));
            let rot = yaw_n != self.yaw || pitch_n != self.pitch;
            let mk = |base: [f64; 3], p: bool, r: bool, sync: bool, near: bool, path: Path| MobUpdate::Move {
                id,
                ty: super::types_gen::id::PLAYER,
                from: base,
                to: cur,
                pos: p,
                rot: r,
                sync,
                near,
                yaw: pos.yaw,
                pitch: pos.pitch,
                head_yaw: self.facing,
                on_ground: b.on_ground,
                path,
            };
            if b.riding {
                if rot {
                    out.push(mk(self.base, false, true, false, false, Path::default()));
                    (self.yaw, self.pitch) = (yaw_n, pitch_n);
                }
                self.steps.clear();
                self.base = cur;
                self.was_riding = true;
            } else {
                self.teleport_delay += 1;
                let path = self.steps.take(force, PLAYER_UPDATE_INTERVAL as u32);
                let d = [cur[0] - self.base[0], cur[1] - self.base[1], cur[2] - self.base[2]];
                let moved = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] >= 7.6293945E-6f32 as f64;
                let send_pos = moved || self.ticks % 60 == 0;
                let absolute = self.teleport_delay > 400 || self.was_riding;
                let told = if absolute || self.was_on_ground != b.on_ground {
                    self.was_on_ground = b.on_ground;
                    self.teleport_delay = 0;
                    let near = !absolute && is_near(self.base, cur, &path);
                    Some((true, rot || !near, true, near))
                } else if send_pos {
                    Some(if too_far(self.base, cur, &path) { (true, true, true, false) } else { (true, rot, false, false) })
                } else {
                    rot.then_some((false, true, false, false))
                };
                if force || b.gliding {
                    let far = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>();
                    let diff = far(b.vel, self.vel);
                    if diff > 1.0e-7 || diff > 0.0 && b.vel == [0.0; 3] {
                        self.vel = b.vel;
                        out.push(MobUpdate::Motion { id, vel: b.vel });
                    }
                }
                if let Some((p, r, sync, near)) = told {
                    // (The place told again once in a while is no news.)
                    if moved || r || sync {
                        self.owed.told(self.ticks, sync, near);
                    }
                    out.push(mk(self.base, p, r, sync, near, if p { path } else { Path::default() }));
                    if p {
                        self.base = cur;
                    }
                    if r {
                        (self.yaw, self.pitch) = (yaw_n, pitch_n);
                    }
                    if sync && !near {
                        self.head = pack_degrees(self.facing);
                    }
                } else if self.owed.rests(self.ticks) {
                    let at = Stance { ty: super::types_gen::id::PLAYER, pos: self.base, yaw: pos.yaw, pitch: pos.pitch, on_ground: b.on_ground };
                    out.push(MobUpdate::Exact { id, head_yaw: self.facing, at });
                }
                self.was_riding = false;
            }
            let head = pack_degrees(self.facing);
            if head != self.head {
                let at = Stance { ty: super::types_gen::id::PLAYER, pos: self.base, yaw: pos.yaw, pitch: pos.pitch, on_ground: b.on_ground };
                out.push(MobUpdate::Head { id, head_yaw: self.facing, at });
                self.head = head;
            }
        }
        self.ticks += 1;
        if self.ticks == 1 {
            self.ticks = in_step(now, id);
        }
        due
    }
}

/// `sendDirtyEntityData`: changed data values and syncable attributes.
fn dirty_data(m: &mut Mob, out: &mut Vec<MobUpdate>) {
    let other = dirty_look(m, out);
    let changed = m.attrs.changed & super::attrs::SYNCABLE;
    if (changed != 0 || other) && m.t.has(MobType::LIVING) {
        let list = m.attrs.sync_changed();
        out.push(MobUpdate::Attributes { id: m.id, list: shown_attributes(m, list) });
    }
    m.attrs.changed = 0;
}

/// What of the synched data `MobUpdate::Air` is about.
pub const AIR: u64 = 1 << super::types_gen::meta::ENTITY_AIR_SUPPLY;

/// The synched data alone. Whether something changed that somebody shown as a person has no
/// value for.
fn dirty_look(m: &mut Mob, out: &mut Vec<MobUpdate>) -> bool {
    let riding = m.data.riding_dirty;
    let mut dirty = m.data.take_dirty();
    let person = m.looks_like_a_person();
    // Growing up is among the values a mannequin does not have.
    let other = person && dirty & !own::SHARED != 0;
    if person {
        dirty &= own::SHARED;
    }
    if dirty != 0 || riding || other {
        let data = if person { own::person(m) } else { m.data.snapshot() };
        out.push(if dirty == AIR && !riding && !other && m.t.has(MobType::LIVING) {
            MobUpdate::Air { id: m.id, data, due: false }
        } else {
            MobUpdate::Data { id: m.id, data, dirty, health: m.health, max_health: m.max_health() }
        });
    }
    other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mob_looking_up_is_shown_looking_up() {
        let mut m = Mob::new(super::super::types_gen::id::WOLF, 1, [0.5, -60.0, 0.5], super::super::SpawnReason::Triggered);
        m.pitch = -14.0;
        m.tracker.pitch = pack_degrees(m.pitch);
        let s = spawn(&m);
        assert!((s.pitch - -14.0625).abs() < 1e-4, "{}", s.pitch);
        assert_eq!(pack_degrees(s.pitch), m.tracker.pitch);
        m.tracker.pitch = pack_degrees(30.0);
        assert!((spawn(&m).pitch - 29.53125).abs() < 1e-4);
    }

    use crate::game::Pos;

    /// What a Java client makes of a player's updates: `VecDeltaCodec` (positions in
    /// 1/4096 blocks), as it is left after each packet.
    struct Client {
        at: [i64; 3],
        packets: usize,
        syncs: usize,
        heads: usize,
    }

    impl Client {
        fn new(p: &Pos) -> Client {
            let enc = |v: f64| (v * 4096.0).round() as i64;
            Client { at: [enc(p.x), enc(p.y), enc(p.z)], packets: 0, syncs: 0, heads: 0 }
        }
        fn apply(&mut self, out: &[MobUpdate]) {
            let enc = |v: f64| (v * 4096.0).round() as i64;
            for u in out {
                self.packets += 1;
                match u {
                    MobUpdate::Move { from, to, pos: true, sync: false, .. } => {
                        for k in 0..3 {
                            let d = enc(to[k]) - enc(from[k]);
                            assert!((-32768..=32767).contains(&d));
                            self.at[k] += d;
                        }
                    }
                    MobUpdate::Move { to, sync: true, .. } | MobUpdate::Exact { at: Stance { pos: to, .. }, .. } => {
                        self.syncs += 1;
                        self.at = [enc(to[0]), enc(to[1]), enc(to[2])];
                    }
                    MobUpdate::Head { .. } => self.heads += 1,
                    _ => {}
                }
            }
        }
    }

    fn pos(x: f64, y: f64, z: f64, yaw: f32, on_ground: bool) -> Pos {
        Pos { x, y, z, yaw, pitch: 0.0, on_ground }
    }

    fn stands(pos: &Pos) -> Body<'_> {
        Body { id: 7, pos, vel: [0.0; 3], on_ground: pos.on_ground, riding: false, gliding: false }
    }

    /// Between two updates: nothing of a step, but a push is told at once with the motion and
    /// the way so far, a change of its data without the motion. The head follows when it may.
    #[test]
    fn pushes_and_news_of_a_player_are_told_at_once() {
        let mut out = Vec::new();
        let mut t = PlayerTracker::start(&pos(0.5, -60.0, 0.5, 0.0, true), [0.0; 3], true);
        let mut tick = |t: &mut PlayerTracker, x: f64, vel: [f64; 3]| {
            out.clear();
            let due = t.changes(&Body { vel, ..stands(&pos(x, -60.0, 0.5, 90.0, true)) }, 0, &mut out);
            (due, out.clone())
        };
        let (due, first) = tick(&mut t, 0.5, [0.0; 3]);
        assert!(due && matches!(first[..], [MobUpdate::Move { rot: true, .. }]), "the head has not turned yet: {first:?}");
        t.facing = 90.0;
        let (due, step) = tick(&mut t, 0.6, [0.1, 0.0, 0.0]);
        assert!(!due && step.is_empty(), "{step:?}");
        let (_, second) = tick(&mut t, 0.7, [0.1, 0.0, 0.0]);
        assert!(matches!(&second[..], [MobUpdate::Move { path, .. }, MobUpdate::Head { .. }] if *path == Path::default()), "{second:?}");
        t.force = true;
        let (due, pushed) = tick(&mut t, 0.8, [0.4, 0.2, 0.0]);
        assert!(due && matches!(&pushed[..], [MobUpdate::Motion { vel: [x, ..], .. }, MobUpdate::Move { path, .. }] if *x == 0.4 && path.now && path.ticks == 1), "{pushed:?}");
        assert!(!t.force);
        tick(&mut t, 0.9, [0.3, 0.1, 0.0]);
        t.data_changed = true;
        let (due, news) = tick(&mut t, 1.0, [0.2, 0.0, 0.0]);
        assert!(due && matches!(&news[..], [MobUpdate::Move { path, .. }] if !path.now), "{news:?}");
    }

    #[test]
    fn a_walking_player_is_sent_small_moves_every_other_tick_and_ends_up_exact() {
        let mut t = PlayerTracker::default();
        let start = pos(0.5, -60.0, 0.5, 0.0, true);
        let mut c = Client::new(&start);
        let mut out = Vec::new();
        t.changes(&stands(&start), 0, &mut out);
        c.apply(&out);
        let mut sent_ticks = 0;
        let mut p = start;
        for tick in 1..=200 {
            // Walking in a circle at about 4.3 blocks/s, turning as it goes.
            let a = tick as f64 * 0.05;
            p = pos(0.5 + 6.0 * a.cos(), -60.0, 0.5 + 6.0 * a.sin(), (a.to_degrees() as f32) % 360.0, true);
            out.clear();
            t.changes(&stands(&p), 0, &mut out);
            if !out.is_empty() {
                sent_ticks += 1;
                assert_eq!(tick % PLAYER_UPDATE_INTERVAL, 0, "only every other tick");
            }
            c.apply(&out);
            // The player's own turn.
            t.facing = p.yaw;
        }
        assert_eq!(sent_ticks, 100);
        assert_eq!(c.syncs, 0, "no absolute positions while walking on the ground");
        assert!(c.heads > 0);
        let enc = |v: f64| (v * 4096.0).round() as i64;
        // The last update came this tick: the client is exactly where the player is.
        assert_eq!(c.at, [enc(p.x), enc(p.y), enc(p.z)]);
    }

    #[test]
    fn landing_teleporting_and_riding_send_an_absolute_position() {
        let mut t = PlayerTracker::default();
        let mut out = Vec::new();
        let p = pos(0.5, -60.0, 0.5, 0.0, true);
        t.changes(&stands(&p), 0, &mut out);
        let step = |t: &mut PlayerTracker, p: &Pos, riding: bool| {
            let mut out = Vec::new();
            // Two ticks: one that may send, one that never does.
            t.changes(&Body { riding, ..stands(p) }, 0, &mut out);
            t.changes(&Body { riding, ..stands(p) }, 0, &mut out);
            out
        };
        let sync = |out: &[MobUpdate]| out.iter().any(|u| matches!(u, MobUpdate::Move { sync: true, .. }));
        // Takes off: on_ground changed.
        assert!(sync(&step(&mut t, &pos(0.5, -59.5, 0.5, 0.0, false), false)));
        // Moves a little in the air: a relative move.
        let o = step(&mut t, &pos(0.6, -59.4, 0.5, 0.0, false), false);
        assert!(!o.is_empty() && !sync(&o));
        // Lands.
        assert!(sync(&step(&mut t, &pos(0.7, -60.0, 0.5, 0.0, true), false)));
        // More than 8 blocks at once (a teleport).
        assert!(sync(&step(&mut t, &pos(100.7, -60.0, 0.5, 0.0, true), false)));
        // Riding: only turning is sent.
        let o = step(&mut t, &pos(110.7, -60.0, 0.5, 0.0, true), true);
        assert!(o.is_empty());
        let o = step(&mut t, &pos(111.7, -60.0, 0.5, 90.0, true), true);
        assert!(o.iter().all(|u| matches!(u, MobUpdate::Move { pos: false, rot: true, .. } | MobUpdate::Head { .. })) && !o.is_empty());
        // Gets off: absolute position.
        assert!(sync(&step(&mut t, &pos(112.7, -60.0, 0.5, 90.0, true), false)));
    }

    /// `SteppedInterpolationTracker`: a way is plain when it took as long as clients think, and
    /// says its time, or where it bounced, when not.
    #[test]
    fn steps_on_the_way() {
        let mut s = Steps::default();
        let at = |y: f64| [0.0, y, 0.0];
        s.tick(at(0.0), false);
        assert_eq!(s.take(false, 3), Path::default());
        (1..=3).for_each(|y| s.tick(at(y as f64), false));
        assert_eq!(s.take(false, 3), Path::default());
        // Told early, as when it changed its look.
        s.tick(at(4.0), false);
        assert_eq!(s.take(false, 3), Path { ticks: 1, now: false, turns: None, put: None });
        // Thrown: at once, whatever it took.
        (5..=7).for_each(|y| s.tick(at(y as f64), false));
        assert_eq!(s.take(true, 3), Path { ticks: 3, now: true, turns: None, put: None });
        // Down, off the ground and up again.
        [(1.0, false), (0.5, true), (0.8, false)].into_iter().for_each(|(y, b)| s.tick(at(y), b));
        assert_eq!(s.take(false, 3), Path { ticks: 1, now: false, turns: Some([(at(0.5), 2)].into()), put: None });
        // Off the ground in the tick it is told.
        [1.0, 0.9].into_iter().for_each(|y| s.tick(at(y), false));
        s.tick(at(0.5), true);
        assert_eq!(s.take(false, 3), Path::default());
    }

    /// What the Java client has of something after the packets it was sent: `handleEntityPositionSync`,
    /// `handleMoveEntity` and `handleRotateMob` of its packet listener, once it has moved it there.
    #[derive(Clone, Debug, PartialEq)]
    struct Game {
        at: [f64; 3],
        yaw: f32,
        pitch: f32,
        head: f32,
        ground: bool,
    }

    impl Game {
        fn take(&mut self, u: &MobUpdate) {
            use crate::java::mobs::id;
            let Some((packet, b)) = crate::java::mobs::update(u) else { return };
            let turn = |b: u8| b as i8 as f32 * 360.0 / 256.0;
            let f64s = |b: &[u8]| std::array::from_fn(|k| f64::from_be_bytes(b[k * 8..k * 8 + 8].try_into().unwrap()));
            let f32s = |b: &[u8]| f32::from_be_bytes(b[..4].try_into().unwrap());
            // (The number of who it is takes one byte here, and every way is a plain one.)
            let b = &b[1..];
            match packet {
                id::ENTITY_POSITION_SYNC => {
                    assert_eq!((b[0], b.len()), (0, 38));
                    self.at = f64s(&b[1..]);
                    (self.yaw, self.pitch, self.head) = (f32s(&b[25..]), f32s(&b[29..]), f32s(&b[33..]));
                    self.ground = b[37] != 0;
                }
                id::MOVE_ENTITY_POS | id::MOVE_ENTITY_POS_ROT => {
                    assert_eq!(b[0] >> 1, 0);
                    for k in 0..3 {
                        // `VecDeltaCodec.decode`: along an axis without a step it stays as it is.
                        let d = i16::from_be_bytes([b[1 + k * 2], b[2 + k * 2]]);
                        if d != 0 {
                            self.at[k] = ((self.at[k] * 4096.0 + 0.5).floor() + d as f64) / 4096.0;
                        }
                    }
                    if packet == id::MOVE_ENTITY_POS_ROT {
                        (self.yaw, self.pitch) = (turn(b[7]), turn(b[8]));
                    }
                    self.ground = b[0] & 1 != 0;
                }
                id::MOVE_ENTITY_ROT => (self.ground, self.yaw, self.pitch) = (b[0] != 0, turn(b[1]), turn(b[2])),
                id::ROTATE_HEAD => self.head = turn(b[0]),
                _ => {}
            }
        }
    }

    /// Both games' ideas after a tick: ours, and that of one told as vanilla does it.
    fn both(ours: &mut Game, vanilla: &mut Game, out: &[MobUpdate]) {
        for u in out {
            ours.take(u);
            match u.clone() {
                MobUpdate::Exact { .. } => {}
                MobUpdate::Move { id, ty, from, to, pos, sync, near: true, yaw, pitch, head_yaw, on_ground, path, .. } => {
                    vanilla.take(&MobUpdate::Move { id, ty, from, to, pos, rot: true, sync, near: false, yaw, pitch, head_yaw, on_ground, path });
                }
                u => vanilla.take(&u),
            }
        }
        let far = |a: f32, b: f32| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs();
        assert!((0..3).all(|k| (ours.at[k] - vanilla.at[k]).abs() <= 1.0 / 4096.0), "{ours:?} {vanilla:?}");
        for (a, b) in [(ours.yaw, vanilla.yaw), (ours.pitch, vanilla.pitch), (ours.head, vanilla.head)] {
            assert!(far(a, b) <= 360.0 / 256.0 + 1e-3, "{ours:?} {vanilla:?}");
        }
        assert_eq!(ours.ground, vanilla.ground);
    }

    /// Leaving and touching the ground is told in fewer bytes, and leaves the game with the same as
    /// vanilla's absolute positions: at each tick to the bits that any move has, at rest to the last.
    #[test]
    fn relative_moves_off_the_ground_leave_the_same_as_absolute_ones() {
        let mut rng = fastrand::Rng::with_seed(9);
        let (mut near, mut exact) = (0, 0);
        for round in 0..300 {
            let mut at = pos(rng.f64() * 100.0, 64.0, rng.f64() * 100.0, 0.0, true);
            let start = Game { at: [at.x, at.y, at.z], yaw: 0.0, pitch: 0.0, head: 0.0, ground: true };
            let mut games = (start.clone(), start);
            let mut mob = Mob::new(super::super::types_gen::id::WOLF, 1, [at.x, at.y, at.z], super::super::SpawnReason::Triggered);
            // (New ones face anywhere.)
            (mob.yaw, mob.pitch, mob.head_yaw, mob.on_ground) = (0.0, 0.0, 0.0, true);
            mob.tracker = Tracker::start(&mob);
            let (mut t, mut owed) = (PlayerTracker::start(&at, [0.0; 3], true), false);
            for tick in 0..260 {
                if tick < 200 {
                    if rng.u8(..8) > 0 {
                        (at.x, at.y, at.z) = (at.x + rng.f64() * 0.4, at.y + rng.f64() - 0.5, at.z - rng.f64() * 0.3);
                    }
                    if rng.u8(..3) == 0 {
                        (at.yaw, at.pitch) = (rng.f32() * 360.0 - 180.0, rng.f32() * 90.0);
                    }
                    at.on_ground ^= rng.u8(..4) == 0;
                }
                let mut out = Vec::new();
                if round % 2 == 0 {
                    t.facing = at.yaw + 10.0;
                    t.changes(&stands(&at), 0, &mut out);
                } else {
                    (mob.pos, mob.yaw, mob.pitch, mob.head_yaw, mob.on_ground) = ([at.x, at.y, at.z], at.yaw, at.pitch, at.yaw + 10.0, at.on_ground);
                    changes(&mut mob, &mut out);
                }
                // (Whole ways here: how long they take is said the same for both.)
                for u in &mut out {
                    if let MobUpdate::Move { path, .. } = u {
                        *path = Path::default();
                    }
                }
                both(&mut games.0, &mut games.1, &out);
                near += out.iter().filter(|u| matches!(u, MobUpdate::Move { near: true, .. })).count();
                for u in &out {
                    match u {
                        MobUpdate::Move { sync: true, near, .. } => owed = *near,
                        MobUpdate::Exact { .. } => (owed, exact) = (false, exact + 1),
                        _ => {}
                    }
                }
            }
            // All that was owed is there, and as near to the truth as vanilla's.
            assert!(!owed, "round {round}");
            let off = |g: &Game| (0..3).map(|k| (g.at[k] - [at.x, at.y, at.z][k]).abs()).fold(0.0, f64::max);
            assert!(off(&games.0) <= off(&games.1) + 1e-9, "round {round}: {:?} {:?} {at:?}", games.0, games.1);
        }
        assert!(near > 5000 && (200..=300).contains(&exact), "{near} {exact}");
    }

    #[test]
    fn a_player_standing_still_is_sent_its_position_every_three_seconds() {
        let mut t = PlayerTracker::default();
        let p = pos(0.5, -60.0, 0.5, 0.0, true);
        let mut sent = Vec::new();
        for tick in 0..600 {
            let mut out = Vec::new();
            t.changes(&stands(&p), tick, &mut out);
            if !out.is_empty() {
                assert!(matches!(out[..], [MobUpdate::Move { pos: true, rot: false, sync: false, .. }]), "{out:?}");
                sent.push(tick);
            }
        }
        // (At once, and then by the world's time: each player has a turn of its own.)
        let turn = sent[1];
        assert!(turn <= 60 && turn % 2 == 0, "{sent:?}");
        assert_eq!(sent, std::iter::once(0).chain((0..10).map(|i| turn + i * 60).filter(|t| *t < 600)).collect::<Vec<_>>());
    }
}
