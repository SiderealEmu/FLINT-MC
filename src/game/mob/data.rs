//! Synched entity data (vanilla `SynchedEntityData`), kept in the Java layout: Java clients
//! get it as it is, Bedrock connections translate it per type (as Geyser does).

use super::types_gen::{COUNT, LAYOUT, ser};
use crate::game::ItemStack;
use crate::nbt::Tag;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

/// A particle as entity data carries it: its type id and, for the colour particles
/// (`entity_effect`, `dust`...), an ARGB colour.
#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Particle {
    pub ty: i32,
    pub color: i32,
}

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Value {
    Byte(u8),
    /// INT, and every serializer that is a VarInt on the wire: registry holders (variants),
    /// enums (pose, direction, dye colour, sniffer and armadillo states...).
    Int(i32),
    Long(i64),
    Float(f32),
    Str(Arc<str>),
    /// COMPONENT and OPTIONAL_COMPONENT (a text component as NBT).
    Text(Option<Arc<Tag>>),
    Item(ItemStack),
    Bool(bool),
    Rotations([f32; 3]),
    /// BLOCK_POS (always Some) and OPTIONAL_BLOCK_POS.
    Pos(Option<[i32; 3]>),
    /// OPTIONAL_LIVING_ENTITY_REFERENCE.
    Uuid(Option<Uuid>),
    /// BLOCK_STATE and OPTIONAL_BLOCK_STATE (0, air, is "none").
    State(u16),
    Particle(Particle),
    /// A particle that carries more than a colour, as it goes to Java clients: its type, then the rest.
    ParticleWith(Arc<[u8]>),
    Particles(Arc<[Particle]>),
    Villager {
        ty: i32,
        profession: i32,
        level: i32,
    },
    /// OPTIONAL_UNSIGNED_INT.
    OptUint(Option<u32>),
    /// OPTIONAL_GLOBAL_POS: dimension and position.
    GlobalPos(Option<Box<(Arc<str>, [i32; 3])>>),
    Vec3([f32; 3]),
    Quat([f32; 4]),
    /// RESOLVABLE_PROFILE: a player profile in its saved form (`ResolvableProfile.CODEC`;
    /// `mob::decor::mannequin::read_profile` makes it).
    Profile(Arc<Tag>),
}

impl Value {
    /// Whether clients that have one have the other (Java's `equals`: 0 is not -0, and what is no
    /// number is what it was).
    pub fn same(&self, other: &Value) -> bool {
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan());
        match (self, other) {
            (Value::Float(a), Value::Float(b)) => same(&[*a], &[*b]),
            (Value::Rotations(a), Value::Rotations(b)) | (Value::Vec3(a), Value::Vec3(b)) => same(a, b),
            (Value::Quat(a), Value::Quat(b)) => same(a, b),
            (a, b) => a == b,
        }
    }

    /// What a value of this serializer is when nothing set it (as the client assumes for
    /// values the server never sent, with the exceptions types set at creation).
    pub fn zero(serializer: u8) -> Value {
        match serializer as i32 {
            ser::BYTE => Value::Byte(0),
            ser::LONG => Value::Long(0),
            ser::FLOAT => Value::Float(0.0),
            ser::STRING => Value::Str(Arc::from("")),
            ser::COMPONENT | ser::OPTIONAL_COMPONENT => Value::Text(None),
            ser::ITEM_STACK => Value::Item(ItemStack::EMPTY),
            ser::BOOLEAN => Value::Bool(false),
            ser::ROTATIONS => Value::Rotations([0.0; 3]),
            ser::BLOCK_POS => Value::Pos(Some([0; 3])),
            ser::OPTIONAL_BLOCK_POS => Value::Pos(None),
            ser::OPTIONAL_LIVING_ENTITY_REFERENCE => Value::Uuid(None),
            ser::BLOCK_STATE | ser::OPTIONAL_BLOCK_STATE => Value::State(0),
            ser::PARTICLE => Value::Particle(Particle { ty: 0, color: 0 }),
            ser::PARTICLES => Value::Particles(Arc::from([])),
            // createDefaultVillagerData: plains (type 2), no profession, level 1.
            ser::VILLAGER_DATA => Value::Villager { ty: 2, profession: 0, level: 1 },
            ser::OPTIONAL_UNSIGNED_INT => Value::OptUint(None),
            ser::OPTIONAL_GLOBAL_POS => Value::GlobalPos(None),
            ser::VECTOR3 => Value::Vec3([0.0; 3]),
            ser::QUATERNION => Value::Quat([0.0, 0.0, 0.0, 1.0]),
            ser::RESOLVABLE_PROFILE => Value::Profile(Arc::new(Tag::Compound(crate::nbt::Compound::new()))),
            _ => Value::Int(0),
        }
    }

    pub fn as_byte(&self) -> u8 {
        match self {
            Value::Byte(b) => *b,
            _ => 0,
        }
    }
    pub fn as_int(&self) -> i32 {
        match self {
            Value::Int(i) => *i,
            Value::Byte(b) => *b as i32,
            _ => 0,
        }
    }
    pub fn as_float(&self) -> f32 {
        match self {
            Value::Float(f) => *f,
            _ => 0.0,
        }
    }
    pub fn as_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            _ => false,
        }
    }
}

/// One entity's data values by Java data id, and which of them are not what its kind starts with
/// (those are what a client gets when the entity appears).
#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Synced {
    pub ty: u16,
    pub vals: Vals,
    pub set: u64,
    /// Riding something (not Java data: Bedrock shows it as an actor flag).
    pub riding: bool,
    /// Holds the ranged weapon its kind shoots with (Bedrock shows skeletons aiming).
    pub ranged: bool,
    /// Wears or holds something (Bedrock draws a hidden, named armor stand by it, and lets a
    /// happy ghast's rider fly it once it has a harness; allays hold up what they were given).
    pub dressed: bool,
    /// Wears a saddle (Java shows it from the equipment; Bedrock from an actor flag).
    pub saddled: bool,
    /// In love (Java clients are told by an entity event; Bedrock's by an actor flag).
    pub in_love: bool,
    /// Shakes because it is turning into something where it stands (a hoglin or piglin
    /// outside the Nether: Java clients work it out themselves; Bedrock has an actor flag).
    pub shaking: bool,
    /// The entity holding its lead, 0 for none (Java has a packet for it; Bedrock draws
    /// the lead from actor data).
    pub leash: i32,
    /// Holds a loaded crossbow in its main hand (Bedrock shows piglins holding it up).
    pub charged: bool,
    /// Holds something it admires in its off hand (a piglin with gold: Bedrock's pose).
    pub admiring: bool,
    /// The facing of the bed it sleeps in (Java clients read the bed block; Bedrock turns
    /// and moves sleepers by it, as Geyser does).
    pub bed_facing: Option<u8>,
    /// A villager's trading experience, and the player trading with it (0 for none):
    /// Java sends these in the trading screen's packets, Bedrock as actor data.
    pub trade_xp: i32,
    pub trade_target: i32,
    /// How far a crossbow's string is drawn, 0 to 127 (Bedrock's ChargeAmount; Java
    /// clients work it out from the item use).
    pub charge: u8,
    /// Bedrock's delayed attack pose (a ravager's bite: Java shows it from entity event 4).
    pub delayed_attack: bool,
    /// What else Bedrock shows of a raider (`stance`; Java shows it from entity events and the
    /// banner it wears).
    #[serde(default)]
    pub stance: u8,
    /// A camel or nautilus that cannot dash again yet (Java clients count it themselves).
    pub dash_wait: bool,
    /// The entity it attacks, 0 for none (Java has no data for it; Bedrock shows it as the
    /// Target actor data).
    pub target: i32,
    /// Evoker fangs' DataLifetimeTicks (Bedrock draws them from it; Java clients time the
    /// bite from entity event 4), the ticks a lit sulfur cube has left, and how many ticks a
    /// creaking has swayed (`creaking::CRUMBLES` as it falls apart); 1 while a warden builds
    /// up its sonic boom.
    pub lifetime: i32,
    /// Boats and minecarts: went somewhere in its last tick (Bedrock has a flag for it).
    pub moving: bool,
    /// A minecart on rails (Bedrock's sit higher on them than on the ground).
    pub on_rails: bool,
    /// The ticks a lit TNT minecart has left, -1 for one that is not (Java clients count from
    /// entity event 70; Bedrock is told every tick).
    pub fuse: i32,
    /// An armor stand's `Stand::wobble` (Java clients time it from entity event 32).
    pub wobble: (u8, i8),
    /// Bedrock's ClientEvent: 1 as a cube lands, 2 as it takes off (its squash and stretch,
    /// which Java clients work out themselves).
    pub client_event: u8,
    /// The item id of the block a sulfur cube swallowed, 0 for none (Java shows it from the
    /// equipment; Bedrock draws the cube by a property and flags as well).
    pub swallowed: u16,
    /// The block a shulker sits in (Java clients know it from its position; Bedrock's are
    /// told as actor data).
    pub anchor: [i32; 3],
    /// A squid's body tilt in steps of 4 degrees (Java clients work it out from its motion;
    /// Bedrock ones get it as the pitch).
    pub tilt: i8,
    /// How far a panda has sat down and leant back, in seven steps (Java clients run this
    /// themselves; Bedrock ones get it as SittingAmount and LayingAmount).
    pub recline: [u8; 2],
    /// Part of a moving structure (Java clients draw it from the display's own data; Bedrock
    /// has no way to turn a block and is told how each stands).
    pub piece: Option<super::decor::moving::Piece>,
    /// A block display of a plugin's block that some Java clients have no state for
    /// (`java_blocks::is_held_apart`): to them it is an item display that holds the block's look. It
    /// stays one for as long as it is there.
    #[serde(default)]
    pub apart: bool,
    /// Has a shape of its own, a plugin's: what it is and what it does (Java clients are sent
    /// its bones, and see nothing of the mob itself).
    #[serde(default, with = "crate::link::wire::only")]
    pub shape: Option<super::body::Shown>,
    /// Its effects as Bedrock draws them (`effect::Look::bedrock`; Java's particles are data of
    /// their own), and whether fire does it no harm: on Bedrock it is not in flames then.
    #[serde(default)]
    pub swirls: i64,
    #[serde(default)]
    pub fireproof: bool,
    /// The `scale` attribute (Java clients have attributes; Bedrock ones get it as the
    /// actor's size).
    pub grown: f32,
}

impl Synced {
    pub fn new(ty: u16) -> Synced {
        Synced {
            ty,
            vals: Vals::of(ty),
            set: 0,
            riding: false,
            ranged: false,
            dressed: false,
            saddled: false,
            in_love: false,
            shaking: false,
            charged: false,
            admiring: false,
            leash: 0,
            bed_facing: None,
            trade_xp: 0,
            trade_target: 0,
            charge: 0,
            delayed_attack: false,
            stance: 0,
            dash_wait: false,
            target: 0,
            lifetime: 0,
            moving: false,
            on_rails: false,
            fuse: -1,
            wobble: (0, 0),
            client_event: 0,
            swallowed: 0,
            anchor: [0; 3],
            tilt: 0,
            recline: [0; 2],
            piece: None,
            apart: false,
            shape: None,
            swirls: 0,
            fireproof: false,
            grown: 1.0,
        }
    }

    #[inline]
    pub fn get(&self, id: u8) -> &Value {
        &self.vals[id as usize]
    }

    /// The serializer of a data id in this type's layout.
    #[inline]
    pub fn serializer(&self, id: u8) -> u8 {
        LAYOUT[self.ty as usize][id as usize]
    }
}

/// The values every new entity of a kind starts with, once the first one has been made: that is what
/// clients take for granted, so what is (again) as it started is not told to whoever sees it anew.
static START: [OnceLock<Box<[Value]>>; COUNT] = [const { OnceLock::new() }; COUNT];
/// Those that are not zero, noted while the first one is made.
static DEFINED: [Mutex<Vec<(u8, Value)>>; COUNT] = [const { Mutex::new(Vec::new()) }; COUNT];

/// The values of an entity, one for each id of its kind's layout. Most are what every new one of
/// the kind has, so only the others lie here: a full list takes 24 bytes for each of up to 28,
/// and a cow has four of its own.
#[derive(Clone)]
pub struct Vals {
    usual: &'static [Value],
    /// Those of its own (bit per id); `own` has them by rising ids.
    owned: u64,
    own: Vec<Value>,
}

impl Vals {
    /// What a new entity of a kind has: all of them share it.
    fn of(ty: u16) -> Vals {
        if let Some(usual) = START[ty as usize].get() {
            return Vals { usual, owned: 0, own: Vec::new() };
        }
        static USUAL: [OnceLock<Box<[Value]>>; COUNT] = [const { OnceLock::new() }; COUNT];
        let usual = USUAL[ty as usize].get_or_init(|| LAYOUT[ty as usize].iter().map(|&s| Value::zero(s)).collect());
        Vals { usual, owned: 0, own: Vec::new() }
    }
    /// The value its kind starts with, if that is known already.
    fn start(&self, ty: u16, id: u8) -> Option<&'static Value> {
        let all = START[ty as usize].get().filter(|all| std::ptr::eq(all.as_ptr(), self.usual.as_ptr()))?;
        all.get(id as usize)
    }
    /// Where `own` has a value, or would have it.
    #[inline]
    fn place(&self, id: usize) -> usize {
        (self.owned & ((1 << id) - 1)).count_ones() as usize
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.usual.len().max(64 - self.owned.leading_zeros() as usize)
    }
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Value> {
        (0..self.len()).map(|i| &self[i])
    }
    /// A value to change.
    pub fn get_mut(&mut self, id: usize) -> Option<&mut Value> {
        if id >= self.len() {
            return None;
        }
        let at = self.place(id);
        if self.owned >> id & 1 == 0 {
            self.own.reserve_exact(1);
            self.own.insert(at, self.usual[id].clone());
            self.owned |= 1 << id;
        }
        self.own.get_mut(at)
    }
}

impl std::ops::Index<usize> for Vals {
    type Output = Value;
    #[inline]
    fn index(&self, id: usize) -> &Value {
        if id < 64 && self.owned >> id & 1 != 0 { &self.own[self.place(id)] } else { &self.usual[id] }
    }
}

impl std::ops::IndexMut<usize> for Vals {
    fn index_mut(&mut self, id: usize) -> &mut Value {
        self.get_mut(id).expect("a value of its kind")
    }
}

impl PartialEq for Vals {
    fn eq(&self, other: &Vals) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl std::fmt::Debug for Vals {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// (Written as the whole list.)
impl serde::Serialize for Vals {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

impl<'de> serde::Deserialize<'de> for Vals {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Vals, D::Error> {
        let own: Vec<Value> = Vec::deserialize(d)?;
        if own.len() > 63 {
            return Err(serde::de::Error::custom("more values than any entity has"));
        }
        Ok(Vals { usual: &[], owned: (1 << own.len()) - 1, own })
    }
}

/// A mob's data with change tracking; readers get cheap shared snapshots.
#[derive(Debug)]
pub struct Data {
    cur: Arc<Synced>,
    /// Ids changed since the last `take_dirty`.
    pub dirty: u64,
    /// The value each dirty id had at the last `take_dirty`, so a value that changes and
    /// changes back within a tick (a goal that stops and restarts) is not sent again.
    /// Vanilla sends those; clients see nothing new in them.
    before: Vec<(u8, Value)>,
    /// `Synced.riding`, `ranged`, `dressed`, `saddled`, `shaking`, `charged`, `admiring`,
    /// `leash`, `bed_facing`, `trade_xp`, `trade_target`, `moving`, `on_rails`, `fuse`
    /// or `wobble` changed since the last `take_dirty` (only Bedrock needs to hear).
    pub riding_dirty: bool,
}

crate::clone_fields!(Data {
    cur, dirty, before, riding_dirty,
});

impl Data {
    pub fn new(ty: u16) -> Data {
        Data { cur: Arc::new(Synced::new(ty)), dirty: 0, before: Vec::new(), riding_dirty: false }
    }

    /// Mark the mob as holding its ranged weapon or not (`Synced.ranged`).
    pub fn set_ranged(&mut self, on: bool) {
        if self.cur.ranged != on {
            Arc::make_mut(&mut self.cur).ranged = on;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as wearing or holding something, or nothing (`Synced.dressed`).
    pub fn set_dressed(&mut self, on: bool) {
        if self.cur.dressed != on {
            Arc::make_mut(&mut self.cur).dressed = on;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as wearing a saddle or not (`Synced.saddled`).
    pub fn set_saddled(&mut self, on: bool) {
        if self.cur.saddled != on {
            Arc::make_mut(&mut self.cur).saddled = on;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as in love or not (`Synced.in_love`).
    pub fn set_in_love(&mut self, on: bool) {
        if self.cur.in_love != on {
            Arc::make_mut(&mut self.cur).in_love = on;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as waiting to dash again or not (`Synced.dash_wait`).
    pub fn set_dash_wait(&mut self, on: bool) {
        if self.cur.dash_wait != on {
            Arc::make_mut(&mut self.cur).dash_wait = on;
            self.riding_dirty = true;
        }
    }
    /// Who holds the mob's lead, if anyone (`Synced.leash`).
    pub fn set_leash(&mut self, holder: Option<i32>) {
        let h = holder.unwrap_or(0);
        if self.cur.leash != h {
            Arc::make_mut(&mut self.cur).leash = h;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as shaking or not (`Synced.shaking`).
    pub fn set_shaking(&mut self, on: bool) {
        if self.cur.shaking != on {
            Arc::make_mut(&mut self.cur).shaking = on;
            self.riding_dirty = true;
        }
    }
    pub fn charged(&self) -> bool {
        self.cur.charged
    }
    /// Mark the mob as holding a loaded crossbow or not (`Synced.charged`).
    pub fn set_charged(&mut self, on: bool) {
        if self.cur.charged != on {
            Arc::make_mut(&mut self.cur).charged = on;
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as holding something it admires or not (`Synced.admiring`).
    pub fn set_admiring(&mut self, on: bool) {
        if self.cur.admiring != on {
            Arc::make_mut(&mut self.cur).admiring = on;
            self.riding_dirty = true;
        }
    }
    pub fn bed_facing(&self) -> Option<u8> {
        self.cur.bed_facing
    }
    /// The facing of the bed it sleeps in, if any (`Synced.bed_facing`).
    pub fn set_bed_facing(&mut self, facing: Option<u8>) {
        if self.cur.bed_facing != facing {
            Arc::make_mut(&mut self.cur).bed_facing = facing;
            self.riding_dirty = true;
        }
    }
    /// A villager's trading experience and trading player (`Synced.trade_xp`,
    /// `trade_target`; 0 for nobody).
    pub fn set_trade(&mut self, xp: i32, target: i32) {
        if self.cur.trade_xp != xp || self.cur.trade_target != target {
            let c = Arc::make_mut(&mut self.cur);
            c.trade_xp = xp;
            c.trade_target = target;
            self.riding_dirty = true;
        }
    }
    /// Bedrock-only attack state: crossbow draw, delayed attack pose and target
    /// (`Synced.charge`, `delayed_attack`, `target`).
    /// Set `Synced.lifetime`.
    pub fn set_lifetime(&mut self, v: i32) {
        if self.cur.lifetime != v {
            Arc::make_mut(&mut self.cur).lifetime = v;
            self.riding_dirty = true;
        }
    }
    /// What Bedrock shows of a vehicle besides Java's data (`Synced.moving`).
    pub fn set_moving(&mut self, on: bool) {
        if self.cur.moving != on {
            Arc::make_mut(&mut self.cur).moving = on;
            self.riding_dirty = true;
        }
    }
    /// A minecart's `Synced.on_rails` and `fuse`.
    pub fn set_cart(&mut self, on_rails: bool, fuse: i32) {
        if self.cur.on_rails != on_rails || self.cur.fuse != fuse {
            let c = Arc::make_mut(&mut self.cur);
            c.on_rails = on_rails;
            c.fuse = fuse;
            self.riding_dirty = true;
        }
    }
    pub fn set_wobble(&mut self, wobble: (u8, i8)) {
        if self.cur.wobble != wobble {
            Arc::make_mut(&mut self.cur).wobble = wobble;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.swallowed`.
    pub fn set_swallowed(&mut self, item: u16) {
        if self.cur.swallowed != item {
            Arc::make_mut(&mut self.cur).swallowed = item;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.anchor`.
    pub fn set_anchor(&mut self, block: [i32; 3]) {
        if self.cur.anchor != block {
            Arc::make_mut(&mut self.cur).anchor = block;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.client_event`.
    pub fn set_client_event(&mut self, v: u8) {
        if self.cur.client_event != v {
            Arc::make_mut(&mut self.cur).client_event = v;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.piece`.
    /// Set `Synced.apart`: before anybody is shown it.
    pub fn set_apart(&mut self, apart: bool) {
        if self.cur.apart != apart {
            Arc::make_mut(&mut self.cur).apart = apart;
        }
    }
    pub fn set_piece(&mut self, piece: super::decor::moving::Piece) {
        if self.cur.piece != Some(piece) {
            Arc::make_mut(&mut self.cur).piece = Some(piece);
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.shape`.
    pub fn set_shape(&mut self, shape: Option<super::body::Shown>) {
        if self.cur.shape != shape {
            Arc::make_mut(&mut self.cur).shape = shape;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.grown`.
    pub fn set_grown(&mut self, scale: f32) {
        if self.cur.grown != scale {
            Arc::make_mut(&mut self.cur).grown = scale;
            self.riding_dirty = true;
        }
    }
    pub fn get_recline(&self) -> [u8; 2] {
        self.cur.recline
    }
    /// Set `Synced.recline`.
    pub fn set_recline(&mut self, v: [u8; 2]) {
        if self.cur.recline != v {
            Arc::make_mut(&mut self.cur).recline = v;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.tilt` (in degrees).
    pub fn set_tilt(&mut self, degrees: f32) {
        let v = (degrees / 4.0).round() as i8;
        if self.cur.tilt != v {
            Arc::make_mut(&mut self.cur).tilt = v;
            self.riding_dirty = true;
        }
    }
    pub fn set_attack_pose(&mut self, charge: u8, delayed_attack: bool) {
        let c = &self.cur;
        if c.charge != charge || c.delayed_attack != delayed_attack {
            let c = Arc::make_mut(&mut self.cur);
            c.charge = charge;
            c.delayed_attack = delayed_attack;
            self.riding_dirty = true;
        }
    }
    /// Set `Synced.stance`.
    pub fn set_stance(&mut self, stance: u8) {
        if self.cur.stance != stance {
            Arc::make_mut(&mut self.cur).stance = stance;
            self.riding_dirty = true;
        }
    }
    /// Whom it is after (`Synced.target`).
    pub fn set_target(&mut self, target: i32) {
        if self.cur.target != target {
            Arc::make_mut(&mut self.cur).target = target;
            self.riding_dirty = true;
        }
    }
    /// Its effects for Bedrock (`Synced.swirls`, `Synced.fireproof`).
    pub fn set_swirls(&mut self, swirls: i64, fireproof: bool) {
        if (self.cur.swirls, self.cur.fireproof) != (swirls, fireproof) {
            let c = Arc::make_mut(&mut self.cur);
            (c.swirls, c.fireproof) = (swirls, fireproof);
            self.riding_dirty = true;
        }
    }
    /// Mark the mob as riding or not (`Synced.riding`).
    pub fn set_riding(&mut self, on: bool) {
        if self.cur.riding != on {
            Arc::make_mut(&mut self.cur).riding = on;
            self.riding_dirty = true;
        }
    }

    #[inline]
    pub fn get(&self, id: u8) -> &Value {
        self.cur.get(id)
    }
    pub fn byte(&self, id: u8) -> u8 {
        self.get(id).as_byte()
    }
    pub fn int(&self, id: u8) -> i32 {
        self.get(id).as_int()
    }
    pub fn float(&self, id: u8) -> f32 {
        self.get(id).as_float()
    }
    pub fn bool(&self, id: u8) -> bool {
        self.get(id).as_bool()
    }

    /// The value a type starts with where that is not the serializer's zero (`defineSynchedData`:
    /// a display's scale of one). It is what clients assume too, so nobody is sent it until
    /// it changes.
    pub fn define(&mut self, id: u8, v: Value) {
        let s = Arc::make_mut(&mut self.cur);
        if id as usize >= s.vals.len() {
            return;
        }
        if !s.vals[id as usize].same(&v) {
            if START[s.ty as usize].get().is_none() {
                let mut all = DEFINED[s.ty as usize].lock().unwrap();
                if !all.iter().any(|(i, _)| *i == id) {
                    all.push((id, v.clone()));
                }
            }
            s.vals[id as usize] = v;
        }
        s.set &= !(1 << id);
        self.dirty &= !(1 << id);
        self.before.retain(|(b, _)| *b != id);
    }

    /// All that its kind starts with is defined: from here on every new one of the kind shares it.
    pub fn all_defined(&mut self) {
        let ty = self.cur.ty as usize;
        let start = START[ty].get_or_init(|| {
            let mut all: Box<[Value]> = LAYOUT[ty].iter().map(|&s| Value::zero(s)).collect();
            for (id, v) in std::mem::take(&mut *DEFINED[ty].lock().unwrap()) {
                all[id as usize] = v;
            }
            all
        });
        if !std::ptr::eq(start.as_ptr(), self.cur.vals.usual.as_ptr()) {
            Arc::make_mut(&mut self.cur).vals.usual = start;
        }
    }

    /// Set a value; a no-op when it is unchanged. Ids past the layout are ignored (a type
    /// without that field).
    pub fn set(&mut self, id: u8, v: Value) {
        if id as usize >= self.cur.vals.len() || self.cur.vals[id as usize].same(&v) {
            return;
        }
        if self.dirty & 1 << id == 0 {
            self.before.push((id, self.cur.vals[id as usize].clone()));
        }
        let s = Arc::make_mut(&mut self.cur);
        // (`getNonDefaultValues`: who sees it anew is not told what it started with.)
        match s.vals.start(s.ty, id) {
            Some(start) if start.same(&v) => s.set &= !(1 << id),
            _ => s.set |= 1 << id,
        }
        s.vals[id as usize] = v;
        self.dirty |= 1 << id;
    }
    /// Set a value and send it even when it is what it was (`entityData.set(.., true)`:
    /// a display's interpolation start is such a signal).
    pub fn force(&mut self, id: u8, v: Value) {
        if id as usize >= self.cur.vals.len() {
            return;
        }
        self.before.retain(|(b, _)| *b != id);
        let s = Arc::make_mut(&mut self.cur);
        // A new viewer still gets it only when it is not the type's default (vanilla
        // `getNonDefaultValues`).
        match s.vals.start(s.ty, id) {
            Some(start) if start.same(&v) => s.set &= !(1 << id),
            None if v.same(&Value::zero(s.serializer(id))) => {}
            _ => s.set |= 1 << id,
        }
        s.vals[id as usize] = v;
        self.dirty |= 1 << id;
    }
    pub fn set_byte(&mut self, id: u8, v: u8) {
        self.set(id, Value::Byte(v));
    }
    pub fn set_int(&mut self, id: u8, v: i32) {
        self.set(id, Value::Int(v));
    }
    pub fn set_float(&mut self, id: u8, v: f32) {
        self.set(id, Value::Float(v));
    }
    pub fn set_bool(&mut self, id: u8, v: bool) {
        self.set(id, Value::Bool(v));
    }
    /// Set or clear one bit of a byte of flags.
    pub fn set_flag(&mut self, id: u8, bit: u8, on: bool) {
        let b = self.byte(id);
        self.set_byte(id, if on { b | bit } else { b & !bit });
    }
    pub fn flag(&self, id: u8, bit: u8) -> bool {
        self.byte(id) & bit != 0
    }

    /// Take what reading `new` out of changed data set differently than reading `same` out of
    /// its own data did; the rest is not saved and goes on as it was.
    pub fn become_like(&mut self, new: &Data, same: &Data) {
        for (i, (v, was)) in new.cur.vals.iter().zip(same.cur.vals.iter()).enumerate() {
            match (v, was, self.get(i as u8)) {
                _ if v.same(was) => {}
                (Value::Byte(v), Value::Byte(was), Value::Byte(now)) => {
                    let v = now ^ was ^ v; // (Many are flags.)
                    self.set(i as u8, Value::Byte(v));
                }
                _ => self.set(i as u8, v.clone()),
            }
        }
        // What only Bedrock hears of.
        let mut own = (*same.cur).clone();
        own.vals.clone_from(&new.cur.vals);
        own.set = new.cur.set;
        if own != *new.cur {
            let mut cur = (*new.cur).clone();
            cur.vals.clone_from(&self.cur.vals);
            cur.set = self.cur.set;
            self.cur = Arc::new(cur);
            self.riding_dirty = true;
        }
    }

    /// A snapshot to hand to connections.
    pub fn snapshot(&self) -> Arc<Synced> {
        self.cur.clone()
    }
    pub fn take_dirty(&mut self) -> u64 {
        self.riding_dirty = false;
        let mut dirty = std::mem::take(&mut self.dirty);
        for (id, v) in self.before.drain(..) {
            if self.cur.vals[id as usize].same(&v) {
                dirty &= !(1 << id);
            }
        }
        dirty
    }
    pub fn ty(&self) -> u16 {
        self.cur.ty
    }
}

/// Shared entity flags (data 0).
pub mod flag {
    pub const ON_FIRE: u8 = 1;
    pub const CROUCHING: u8 = 2;
    pub const SPRINTING: u8 = 8;
    pub const SWIMMING: u8 = 16;
    pub const INVISIBLE: u8 = 32;
    pub const GLOWING: u8 = 64;
    pub const FALL_FLYING: u8 = 128;
}

/// Mob flags (Mob data 15).
pub mod mob_flag {
    pub const NO_AI: u8 = 1;
    pub const LEFT_HANDED: u8 = 2;
    pub const AGGRESSIVE: u8 = 4;
}

/// The bits of `Synced.stance`.
pub mod stance {
    pub const STUNNED: u8 = 1;
    pub const ROARING: u8 = 2;
    /// It leads, with the ominous banner on its head.
    pub const CAPTAIN: u8 = 4;
}

/// Vanilla `Pose` ids.
pub mod pose {
    pub const STANDING: i32 = 0;
    pub const FALL_FLYING: i32 = 1;
    pub const SLEEPING: i32 = 2;
    pub const SWIMMING: i32 = 3;
    pub const SPIN_ATTACK: i32 = 4;
    pub const CROUCHING: i32 = 5;
    pub const LONG_JUMPING: i32 = 6;
    pub const DYING: i32 = 7;
    pub const CROAKING: i32 = 8;
    pub const USING_TONGUE: i32 = 9;
    pub const SITTING: i32 = 10;
    pub const ROARING: i32 = 11;
    pub const SNIFFING: i32 = 12;
    pub const EMERGING: i32 = 13;
    pub const DIGGING: i32 = 14;
    pub const SLIDING: i32 = 15;
    pub const SHOOTING: i32 = 16;
    pub const INHALING: i32 = 17;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::types_gen::{id, meta};

    #[test]
    fn set_tracks_changes() {
        let mut d = Data::new(id::SHEEP);
        assert_eq!(d.byte(meta::SHEEP_WOOL), 0);
        d.set_byte(meta::SHEEP_WOOL, 0x10 | 3);
        assert_eq!(d.take_dirty(), 1 << meta::SHEEP_WOOL);
        d.set_byte(meta::SHEEP_WOOL, 0x10 | 3);
        assert_eq!(d.take_dirty(), 0);
        // Changed and changed back before the next sync: nothing to send.
        d.set_byte(meta::SHEEP_WOOL, 0);
        d.set_byte(meta::SHEEP_WOOL, 0x10 | 3);
        assert_eq!(d.take_dirty(), 0);
        let snap = d.snapshot();
        d.set_flag(meta::SHEEP_WOOL, 0x10, false);
        assert_eq!(snap.get(meta::SHEEP_WOOL).as_byte(), 0x13);
        assert_eq!(d.byte(meta::SHEEP_WOOL), 3);
        assert_eq!(d.snapshot().set, 1 << meta::SHEEP_WOOL);
        assert_eq!(Synced::new(id::SHEEP).serializer(meta::LIVING_ENTITY_HEALTH), ser::FLOAT as u8);
    }
}
