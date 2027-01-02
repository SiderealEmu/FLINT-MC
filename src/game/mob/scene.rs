//! A read-only picture of every player and mob, so mobs can look at each other (targets,
//! sensing, whom they run into) while each one changes only itself. It is brought up to date
//! after every turn (sim/picture.rs): each mob sees the others as they are by then.

use super::boxes::Boxes;
use super::decor::solid::Ship;
use super::notes::{self, Changes, Notes, part};
use crate::game::item_ways::MobVisibility;
use crate::game::physics::Aabb;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use uuid::Uuid;

/// One entity as others see it this tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Ent {
    pub id: i32,
    pub uuid: Uuid,
    /// Entity type (`types_gen::id`), `PLAYER` for players.
    pub ty: u16,
    /// The id of a plugin's own mob (`gems:knight`).
    pub own: Option<&'static str>,
    pub player: bool,
    pub pos: [f64; 3],
    pub vel: [f64; 3],
    pub bb: Aabb,
    pub eye_height: f64,
    pub yaw: f32,
    pub head_yaw: f32,
    pub pitch: f32,
    pub flags: u64,
    pub health: f32,
    pub max_health: f32,
    /// Held items (main hand, off hand) and worn armor (feet, legs, chest, head) item ids.
    pub hands: [u16; 2],
    pub armor: [u16; 4],
    /// The owner of a tamed animal.
    pub owner: Option<Uuid>,
    /// What a mob is attacking.
    pub target: Option<i32>,
    /// Looting level of the held weapon (players and mobs), for drops of what they kill.
    pub looting: u8,
    /// The team name (scoreboard teams), for friend checks.
    pub team: Option<std::sync::Arc<str>>,
    /// `getLastHurtByMob` and its timestamp (game time for players, age for mobs).
    pub hurt_by: Option<(i32, u64)>,
    /// `getLastHurtMob` and its timestamp.
    pub hurt_mob: Option<(i32, u64)>,
    /// What it rides.
    pub vehicle: Option<i32>,
    /// Its place among those a search finds (`sections::turn`).
    pub turn: (i64, u64),
    /// The mob effects it has, one bit per effect id (`hasEffect`).
    pub effects: u64,
    /// How well some types of mobs see it for what it wears (a head hides from its own kind).
    pub hides: Option<std::sync::Arc<[MobVisibility]>>,
}

/// Types of entities a search may find, players among them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kinds {
    Any,
    One(u16),
    Few(&'static [u16]),
    /// Of any of these classes (`types_gen::base`).
    Is(u64),
}

impl Kinds {
    #[inline]
    fn all(self) -> bool {
        matches!(self, Kinds::Any)
    }
    #[inline]
    pub fn has(self, ty: u16) -> bool {
        match self {
            Kinds::Any => true,
            Kinds::One(t) => t == ty,
            Kinds::Few(list) => list.contains(&ty),
            Kinds::Is(base) => super::types::get(ty).is_a(base),
        }
    }
}

/// What llamas read of each other to walk in a caravan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LlamaEnt {
    pub id: i32,
    pub leashed: bool,
    /// The llama it walks behind.
    pub head: Option<i32>,
}

impl Ent {
    pub const ALIVE: u64 = 1;
    pub const PUSHABLE: u64 = 2;
    pub const INVISIBLE: u64 = 4;
    pub const SPECTATOR: u64 = 8;
    pub const CREATIVE: u64 = 16;
    pub const CROUCHING: u64 = 32;
    pub const BABY: u64 = 64;
    pub const ON_GROUND: u64 = 128;
    pub const IN_WATER: u64 = 256;
    pub const SLEEPING: u64 = 512;
    pub const LIVING: u64 = 1024;
    pub const ON_FIRE: u64 = 2048;
    /// Tame or otherwise not attacked by its kind (`isAlliedTo`-like checks use owner).
    pub const TAME: u64 = 4096;
    pub const PERSISTENT: u64 = 8192;
    pub const SPRINTING: u64 = 16384;
    pub const GLIDING: u64 = 32768;
    /// A mob that cannot be targeted (no AI marker, invulnerable armour stands...).
    pub const NOT_TARGETABLE: u64 = 65536;
    /// An animal in love (`Animal.isInLove`).
    pub const IN_LOVE: u64 = 1 << 17;
    /// Running from danger (`PathfinderMob.isPanicking`).
    pub const PANICKING: u64 = 1 << 18;
    /// A tamed animal in its sitting pose.
    pub const SITTING: u64 = 1 << 19;
    /// Hurt in the last 100 ticks by damage tamed animals avenge (`getLastDamageSource(100)`
    /// is set and not `no_wolf_retaliation`).
    pub const RETALIATES: u64 = 1 << 20;
    /// A cat lying down or getting ready to (`isLying() || isRelaxStateOne()`).
    pub const CAT_RELAXED: u64 = 1 << 21;
    /// `isSilent` (parrots don't imitate silent mobs).
    pub const SILENT: u64 = 1 << 22;
    /// A flying player (`getAbilities().flying`).
    pub const FLYING: u64 = 1 << 23;
    /// In powder snow (`isInPowderSnow`).
    pub const IN_POWDER_SNOW: u64 = 1 << 24;
    /// Carries passengers (`isVehicle`).
    pub const RIDDEN: u64 = 1 << 25;
    /// An armadillo curled up or about to (`Armadillo.isScared`: not idle).
    pub const SCARED: u64 = 1 << 26;
    /// A charged creeper (`Creeper.isPowered`).
    pub const CHARGED: u64 = 1 << 27;
    /// Others collide with its box (`canBeCollidedWith`: boats, shulkers).
    pub const SOLID: u64 = 1 << 28;
    /// A cold strider (`Strider.isSuffocating`): one riding it is cold too.
    pub const COLD: u64 = 1 << 29;
    /// A player who may not build (adventure mode: `!abilities.mayBuild`).
    pub const NO_BUILD: u64 = 1 << 30;
    /// A hoglin piglins may not hunt ("CannotBeHunted").
    pub const NOT_HUNTABLE: u64 = 1 << 31;
    /// A mob whose brain remembers a hit from the last two seconds (its HURT_BY memory).
    pub const HURT_RECENTLY: u64 = 1 << 32;
    /// A piglin that has hunted of late (its HUNTED_RECENTLY memory).
    pub const HUNTED_RECENTLY: u64 = 1 << 33;
    /// A mob without AI (`Mob.isNoAi`).
    pub const NO_AI: u64 = 1 << 34;
    /// A raider in a raid (`Raider.hasActiveRaid`): it no longer joins patrols.
    pub const IN_RAID: u64 = 1 << 35;
    /// A blue sheep (`EvokerWololoSpellGoal` looks for them).
    pub const BLUE_WOOL: u64 = 1 << 36;
    /// A vex whose owner is an illager on no team (allied to every teamless evoker).
    pub const ILLAGER_OWNED: u64 = 1 << 37;
    /// A raider in no raid that may join one (`!hasActiveRaid() && Raids.canJoinRaid`).
    pub const RAID_RECRUIT: u64 = 1 << 38;
    /// A fish following the leader of its school (`AbstractSchoolingFish.isFollower`).
    pub const FOLLOWS_SCHOOL: u64 = 1 << 39;
    /// The leader of a school with room for more (`AbstractSchoolingFish.canBeFollowed`).
    pub const LEADS_SCHOOL: u64 = 1 << 40;
    /// A swimming player (`isSwimming`).
    pub const SWIMMING: u64 = 1 << 41;
    /// A panda with an aggressive character: it joins in when another one is hurt.
    pub const HOT_TEMPERED: u64 = 1 << 42;
    /// A mob with an `onClimbable` of its own: ladders mean nothing to it.
    pub const NO_LADDERS: u64 = 1 << 43;
    /// It holds a weapon that cooks what its victims drop (Fire Aspect, `#smelts_loot`).
    pub const SMELTS_LOOT: u64 = 1 << 44;

    /// A horse that may become a parent (`AbstractHorse.canParent`): tame, grown, unhurt,
    /// in love, ridden by nobody and riding nothing.
    pub const CAN_PARENT: u64 = 1 << 39;
    /// A horse that has bred (`AbstractHorse.isBred`): foals keep near it.
    pub const BRED: u64 = 1 << 40;
    /// A frog from a warm or a cold place: which froglight a magma cube it eats leaves.
    pub const WARM_FROG: u64 = 1 << 39;
    pub const COLD_FROG: u64 = 1 << 40;
    /// A sniffer at work (sniffing, searching, digging or getting up): no mate for now.
    pub const BUSY_SNIFFER: u64 = 1 << 39;

    #[inline]
    pub fn has(&self, f: u64) -> bool {
        self.flags & f != 0
    }
    pub fn has_effect(&self, id: u8) -> bool {
        self.effects >> id & 1 != 0
    }
    pub fn alive(&self) -> bool {
        self.has(Self::ALIVE)
    }
    pub fn living(&self) -> bool {
        self.has(Self::LIVING)
    }
    pub fn pushable(&self) -> bool {
        self.has(Self::PUSHABLE) && (self.alive() || always_pushable(self.ty)) && !self.has(Self::SPECTATOR)
    }
    pub fn eye(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + self.eye_height, self.pos[2]]
    }
    pub fn block_pos(&self) -> [i32; 3] {
        self.pos.map(|v| v.floor() as i32)
    }
    pub fn dist_sqr(&self, p: [f64; 3]) -> f64 {
        let d = [self.pos[0] - p[0], self.pos[1] - p[1], self.pos[2] - p[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    }
    /// A player mobs may attack (`EntitySelector.NO_CREATIVE_OR_SPECTATOR`, alive).
    pub fn attackable_player(&self) -> bool {
        self.player && self.alive() && !self.has(Self::CREATIVE) && !self.has(Self::SPECTATOR)
    }
    pub fn holding(&self, item: u16) -> bool {
        self.hands[0] == item || self.hands[1] == item
    }
}

/// A dropped item as mobs see it this tick.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemEnt {
    pub id: i32,
    pub pos: [f64; 3],
    pub stack: crate::game::item::ItemStack,
    /// `ItemEntity.hasPickUpDelay`: too fresh to be picked up.
    pub delayed: bool,
}

impl ItemEnt {
    /// The item's box (a quarter block wide and high).
    pub fn bb(&self) -> Aabb {
        item_box(self.pos)
    }
}

fn item_box(pos: [f64; 3]) -> Aabb {
    Aabb::at(pos, 0.25, 0.25)
}

/// Every entity of the tick, with a grid for area queries. Whatever mobs can read of it is
/// noted for those that are thought ahead (`notes.rs`), and whatever is put into it is
/// noted as a change: that is why nothing of it is public.
#[derive(Clone, Default)]
pub struct Scene {
    /// The players, then the mobs by id; also those that went since (`Scene::take_out`), which
    /// `index` no longer has.
    ents: Vec<Ent>,
    index: FxHashMap<i32, u32>,
    gone: FxHashMap<i32, u32>,
    grid: FxHashMap<(i32, i32), Boxes>,
    players: Vec<u32>,
    /// The entities others collide with (few, so movers just walk this list).
    solids: Vec<u32>,
    /// The solid structures of plugins, which mobs run into too.
    ships: Vec<Ship>,
    /// Blocks whose container screen someone has open (`ContainerOpenersCounter` > 0).
    open: Vec<[i32; 3]>,
    /// How each player and what it steers last moved in one tick (`getKnownMovement`), by id
    /// in rising order. Players are not in it while they stand still.
    moves: Vec<(i32, [f64; 3])>,
    /// The keys held by the players who ride something.
    riders: Vec<super::steer::RideInput>,
    /// Dropped items, by id.
    items: Vec<ItemEnt>,
    item_grid: FxHashMap<(i32, i32), Vec<(i32, [f64; 3])>>,
    /// What villagers read of each other's minds, by id.
    villagers: Vec<VillagerEnt>,
    /// Wandering traders and their despawn delays, by id (their trader llamas leave with
    /// them).
    traders: Vec<(i32, i32)>,
    /// Llamas and what their caravans go by, by id.
    llamas: Vec<LlamaEnt>,
    /// The level's raids, by id.
    raids: Vec<super::raid::RaidInfo>,
    /// The scoreboard's teams with rules for shoving or harming each other.
    teams: Teams,
    /// Where entities tick (none: everywhere).
    ticking: Option<Ticking>,
    /// The game time it is of.
    pub now: i64,
    /// The world's random sequences, which loot draws from.
    pub sequences: Option<std::sync::Arc<crate::game::sequences::Sequences>>,
    /// What changed since mobs were thought ahead on it.
    changes: Changes,
    /// Since then its dropped items were all looked at anew.
    new_items: bool,
}

/// Horses and their like, and parrots, have an `isPushable` of their own, which asks neither
/// whether they live nor whether they tick.
pub fn always_pushable(ty: u16) -> bool {
    use super::types_gen::id::*;
    matches!(ty, HORSE | DONKEY | MULE | LLAMA | TRADER_LLAMA | SKELETON_HORSE | ZOMBIE_HORSE | CAMEL | CAMEL_HUSK | PARROT)
}

/// The chunks whose entities tick, land that is not there yet aside.
#[derive(Clone, Default, PartialEq)]
pub struct Ticking {
    /// So many chunks around these.
    pub dist: i32,
    pub near: Vec<(i32, i32)>,
    /// And these, which tickets hold.
    pub held: rustc_hash::FxHashSet<(i32, i32)>,
}

impl Ticking {
    fn at(&self, c: (i32, i32)) -> bool {
        self.near.iter().any(|p| (p.0 - c.0).abs().max((p.1 - c.1).abs()) <= self.dist) || self.held.contains(&c)
    }
}

/// What the scoreboard's teams say about who shoves and who harms whom.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Teams {
    /// Players may harm each other (the `pvp` game rule).
    pub pvp: bool,
    /// The teams that are not as teams come: as a rule none.
    pub rules: Vec<TeamRule>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TeamRule {
    pub name: Arc<str>,
    pub collision: Collision,
    pub friendly_fire: bool,
}

/// `Team.CollisionRule`. The names are the game's: `pushOwnTeam` spares the own team, and
/// `pushOtherTeams` shoves nobody else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

impl Collision {
    pub fn by_name(name: &str) -> Collision {
        match name {
            "never" => Collision::Never,
            "pushOtherTeams" => Collision::PushOtherTeams,
            "pushOwnTeam" => Collision::PushOwnTeam,
            _ => Collision::Always,
        }
    }
}

type Team = Option<Arc<str>>;

impl Teams {
    fn rule(&self, team: &Team) -> Option<&TeamRule> {
        let name = team.as_ref()?;
        self.rules.iter().find(|r| r.name == *name)
    }

    /// The part of `EntitySelector.pushableBy` about teams: whether somebody on team `a`
    /// shoves somebody on team `b`.
    pub fn may_push(&self, a: &Team, b: &Team) -> bool {
        if self.rules.is_empty() {
            return true;
        }
        let collision = |t| self.rule(t).map_or(Collision::Always, |r| r.collision);
        let (ours, theirs) = (collision(a), collision(b));
        let either = |c| ours == c || theirs == c;
        if either(Collision::Never) {
            return false;
        }
        if a.is_some() && a == b { !either(Collision::PushOwnTeam) } else { !either(Collision::PushOtherTeams) }
    }

    /// `doTeamsAllowDamage`: team mates harm each other only with friendly fire.
    pub fn may_harm(&self, a: &Team, b: &Team) -> bool {
        a.is_none() || a != b || self.rule(a).is_none_or(|r| r.friendly_fire)
    }
}

/// A villager as the others see it this tick: what `PoiCompetitorScan`, `YieldJobSite` and
/// `PlayTagWithOtherKids` read of another villager.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VillagerEnt {
    pub id: i32,
    pub profession: i32,
    pub xp: i32,
    /// Its JOB_SITE memory (dimension and block).
    pub job_site: Option<(std::sync::Arc<str>, [i32; 3])>,
    /// Whether it has a POTENTIAL_JOB_SITE memory.
    pub potential_job_site: bool,
    /// Its INTERACTION_TARGET memory.
    pub interaction_target: Option<i32>,
    /// `countFoodPointsInInventory` (another villager hands food to a hungry one).
    pub food_points: i32,
    /// `canBreed`.
    pub can_breed: bool,
    /// Its villager type (plains, desert and so on), which a baby may take.
    pub villager_type: i32,
    /// The players its gossip puts at a reputation of -100 or less (an iron golem
    /// defending the village goes for them).
    pub hated: Vec<uuid::Uuid>,
    /// `wantsToSpawnGolem`: it slept in the last day and has seen no iron golem lately.
    pub wants_golem: bool,
}

/// Grid cells are 16 blocks wide; queries reach 2 blocks further for big entities, as
/// vanilla's entity sections do.
const CELL: i32 = 16;
const REACH: f64 = 2.0;

fn cell(pos: [f64; 3]) -> (i32, i32) {
    ((pos[0].floor() as i32).div_euclid(CELL), (pos[2].floor() as i32).div_euclid(CELL))
}

/// The grid's cells, from the lowest to the highest, that have what a search of an area finds.
pub fn cells_of(area: &Aabb) -> ([i32; 2], [i32; 2]) {
    let low = [0, 2].map(|a| ((area.min[a] - REACH).floor() as i32).div_euclid(CELL));
    let high = [0, 2].map(|a| ((area.max[a] + REACH).floor() as i32).div_euclid(CELL));
    (low, high)
}

/// One entry of a list by id: changed, added or taken out. Whether it is another one now.
fn set<T: PartialEq>(list: &mut Vec<T>, id: i32, key: impl Fn(&T) -> i32, new: Option<T>) -> bool {
    match (list.binary_search_by_key(&id, key), new) {
        (Ok(i), Some(e)) if list[i] == e => return false,
        (Ok(i), Some(e)) => list[i] = e,
        (Ok(i), None) => _ = list.remove(i),
        (Err(i), Some(e)) => list.insert(i, e),
        (Err(_), None) => return false,
    }
    true
}

/// Into a rising list, or out of it.
fn join(list: &mut Vec<u32>, i: u32) {
    if let Err(at) = list.binary_search(&i) {
        list.insert(at, i);
    }
}
fn leave(list: &mut Vec<u32>, i: u32) {
    if let Ok(at) = list.binary_search(&i) {
        list.remove(at);
    }
}

impl Scene {
    /// Dice for a loot roll (`seed` 0: none of its own, so the world's sequences).
    pub fn loot_dice(&self, seed: i64) -> crate::game::loot::Rand {
        if notes::taking() {
            // Nobody may draw from the world's dice before it is their turn.
            notes::spoil();
            return crate::game::loot::Rand::seeded(1);
        }
        match &self.sequences {
            Some(s) => s.seeded(seed),
            None => crate::game::loot::Rand::seeded(seed),
        }
    }

    /// The dropped items of the tick, by rising ids, so every query answers in one order.
    pub fn set_items(&mut self, items: Vec<ItemEnt>) {
        self.item_grid.clear();
        for it in &items {
            self.item_grid.entry(cell(it.pos)).or_default().push((it.id, it.pos));
        }
        self.new_items = self.changes.on;
        self.items = items;
    }

    // ------------------------------------------------------------ thinking ahead

    /// Mobs are thought ahead on the scene as it is now: `holds` tells whether what they
    /// looked at is still the same.
    pub fn think_ahead(&mut self) {
        self.changes.begin();
        self.new_items = false;
    }

    /// Whether everything in the scene that a mob looked at is as it was at `think_ahead`.
    pub fn holds(&self, n: &Notes) -> bool {
        !(self.new_items && n.items) && n.any_items.is_none_or(|any| any != self.items.is_empty()) && self.changes.spare(n)
    }

    /// The small parts, for the one who keeps the scene.
    pub fn set_teams(&mut self, teams: Teams) {
        if self.teams != teams {
            self.teams = teams;
            self.changes.parts |= part::TEAMS;
        }
    }
    /// `LivingEntity.isPushable`: those who stand where nothing ticks are left alone. (They would keep every shove,
    /// and fly off with all of them when somebody comes near.) `from`: where the one who shoves is.
    pub fn takes_shoves(&self, e: &Ent, from: [f64; 3]) -> bool {
        let chunk = |p: [f64; 3]| ((p[0].floor() as i32) >> 4, (p[2].floor() as i32) >> 4);
        if !e.pushable() || !e.living() || e.player || always_pushable(e.ty) || chunk(e.pos) == chunk(from) {
            return e.pushable();
        }
        notes::part(part::TICKING);
        self.ticking.as_ref().is_none_or(|t| t.at(chunk(e.pos)))
    }

    pub fn set_ticking(&mut self, now: Ticking) {
        if self.ticking.as_ref() != Some(&now) {
            self.ticking = Some(now);
            self.changes.parts |= part::TICKING;
        }
    }

    pub fn set_open(&mut self, open: impl Iterator<Item = [i32; 3]> + Clone) {
        if !open.clone().eq(self.open.iter().copied()) {
            self.open.clear();
            self.open.extend(open);
            self.changes.parts |= part::OPEN;
        }
    }
    pub fn set_moves(&mut self, moves: Vec<(i32, [f64; 3])>) {
        if self.moves != moves {
            self.moves = moves;
            self.changes.parts |= part::MOVES;
        }
    }
    pub fn set_riders(&mut self, riders: Vec<super::steer::RideInput>) {
        if self.riders != riders {
            self.riders = riders;
            self.changes.parts |= part::RIDERS;
        }
    }
    pub fn set_raids(&mut self, raids: Vec<super::raid::RaidInfo>) {
        if self.raids != raids {
            self.raids = raids;
            self.changes.parts |= part::RAIDS;
        }
    }

    /// How players move, the raids and the dropped items, for the one who keeps the scene.
    pub fn moves_and_more(&self) -> (&[(i32, [f64; 3])], &[super::raid::RaidInfo], &[ItemEnt]) {
        (&self.moves, &self.raids, &self.items)
    }

    pub fn teams(&self) -> &Teams {
        notes::part(part::TEAMS);
        &self.teams
    }
    /// Blocks whose container screen someone has open.
    pub fn open(&self) -> &[[i32; 3]] {
        notes::part(part::OPEN);
        &self.open
    }
    /// The keys held by the players who ride something.
    pub fn riders(&self) -> &[super::steer::RideInput] {
        notes::part(part::RIDERS);
        &self.riders
    }
    /// Whether there is no dropped item.
    pub fn no_items(&self) -> bool {
        notes::any_items(!self.items.is_empty());
        self.items.is_empty()
    }

    /// A dropped item as it is now, changed or new; false if it would have to go between others.
    pub fn put_item(&mut self, it: ItemEnt) -> bool {
        let (now, place) = (cell(it.pos), (it.id, it.pos));
        match self.items.binary_search_by_key(&it.id, |i| i.id) {
            Ok(i) => {
                let before = cell(self.items[i].pos);
                if self.changes.on {
                    self.changes.item(before, self.items[i].bb());
                    self.changes.item(now, it.bb());
                    self.changes.entity(it.id);
                }
                self.out_of_grid(i);
                self.items[i] = it;
            }
            Err(i) if i == self.items.len() => {
                if self.changes.on {
                    self.changes.item(now, it.bb());
                    self.changes.entity(it.id);
                }
                self.items.push(it);
            }
            Err(_) => return false,
        }
        let here = self.item_grid.entry(now).or_default();
        here.insert(here.partition_point(|i| i.0 < place.0), place);
        true
    }

    /// The `i`th dropped item is not in its cell any more.
    fn out_of_grid(&mut self, i: usize) {
        let it = &self.items[i];
        if let Some(here) = self.item_grid.get_mut(&cell(it.pos))
            && let Ok(at) = here.binary_search_by_key(&it.id, |i| i.0)
        {
            here.remove(at);
        }
    }

    /// Those of these (lowest id first) that were dropped items are not there any more.
    pub fn take_items(&mut self, ids: &[i32]) {
        let gone: Vec<usize> = ids.iter().filter_map(|id| self.items.binary_search_by_key(id, |i| i.id).ok()).collect();
        for &i in &gone {
            if self.changes.on {
                let (at, bb, id) = (cell(self.items[i].pos), self.items[i].bb(), self.items[i].id);
                self.changes.item(at, bb);
                self.changes.entity(id);
            }
            self.out_of_grid(i);
        }
        if !gone.is_empty() {
            let (mut i, mut gone) = (0, gone.into_iter().peekable());
            self.items.retain(|_| {
                i += 1;
                gone.next_if_eq(&(i - 1)).is_none()
            });
        }
    }

    /// A dropped item by its id.
    pub fn item(&self, id: i32) -> Option<&ItemEnt> {
        notes::item(id);
        self.items.binary_search_by_key(&id, |i| i.id).ok().map(|i| &self.items[i])
    }

    /// Dropped items whose box touches an area, lowest id first.
    pub fn items_near<'a>(&'a self, area: &Aabb) -> impl Iterator<Item = &'a ItemEnt> + 'a {
        notes::item_area(area);
        let (x0, x1) = ((area.min[0] - REACH).floor() as i32, (area.max[0] + REACH).floor() as i32);
        let (z0, z1) = ((area.min[2] - REACH).floor() as i32, (area.max[2] + REACH).floor() as i32);
        let mut found: Vec<i32> = Vec::new();
        if !self.items.is_empty() {
            for cx in x0.div_euclid(CELL)..=x1.div_euclid(CELL) {
                for cz in z0.div_euclid(CELL)..=z1.div_euclid(CELL) {
                    if let Some(list) = self.item_grid.get(&(cx, cz)) {
                        found.extend(list.iter().filter(|i| item_box(i.1).intersects(area)).map(|i| i.0));
                    }
                }
            }
            found.sort_unstable();
        }
        found.into_iter().filter_map(move |id| self.items.binary_search_by_key(&id, |i| i.id).ok().map(|i| &self.items[i]))
    }

    pub fn new(ents: Vec<Ent>) -> Scene {
        let mut s = Scene { ents, ..Default::default() };
        s.index.reserve(s.ents.len());
        for (i, e) in s.ents.iter().enumerate() {
            s.index.insert(e.id, i as u32);
            let c = cell(e.pos);
            s.grid.entry(c).or_default().push(i as u32, e.ty, &e.bb, c);
            if e.player {
                s.players.push(i as u32);
            }
            if e.has(Ent::SOLID) {
                s.solids.push(i as u32);
            }
        }
        s
    }

    /// A raid by id (`Raids.get`).
    pub fn raid(&self, id: i32) -> Option<&super::raid::RaidInfo> {
        notes::part(part::RAIDS);
        self.raids.iter().find(|r| r.id == id)
    }

    /// `ServerLevel.getRaidAt`: the nearest active raid within 96 blocks.
    pub fn raid_at(&self, pos: [i32; 3]) -> Option<&super::raid::RaidInfo> {
        notes::part(part::RAIDS);
        super::raid::raid_at(&self.raids, pos)
    }

    /// The scene goes on into another tick: nobody is thinking ahead on it now.
    pub fn new_tick(&mut self, now: i64) {
        self.now = now;
        self.changes.on = false;
    }

    /// So many went since it was made that a new one is due.
    pub fn worn(&self) -> bool {
        self.gone.len() > 64 + self.index.len() / 4
    }

    /// The villagers in it. (What the others know of them goes by the time.)
    pub fn villagers_there(&self) -> Vec<i32> {
        self.villagers.iter().map(|v| v.id).collect()
    }

    /// Where in the scene an entity is, if it is there, so that the memory can be asked for
    /// (`glance`) before it is put there again.
    pub fn spot(&self, id: i32) -> u32 {
        self.index.get(&id).copied().unwrap_or(0)
    }
    #[inline]
    pub fn glance(&self, spot: u32) {
        if let Some(e) = self.ents.get(spot as usize) {
            crate::game::crew::fetch(e);
        }
    }

    /// A mob had its turn: the others see it as it is now.
    #[inline]
    pub fn had_turn(&mut self, m: &super::Mob, mut e: Ent) {
        if e.team.is_none() && e.has(Ent::TAME) {
            // The team its owner lent it (`Sim::ent_of`).
            e.team = self.get(e.id).and_then(|old| old.team.clone());
        }
        let id = e.id;
        self.put(e);
        self.put_kin(id, Some(m));
    }

    /// Whether the others see a mob after its turn just as before, so that nothing would come of
    /// `had_turn`. `spot`: where it is in the scene. `turn`: its place in a search as it stands.
    pub fn shows(&self, spot: u32, e: &Ent, turn: (i64, u64), m: &super::Mob) -> bool {
        use super::types_gen::{base, id as ty};
        let kin = matches!(m.ty, ty::VILLAGER | ty::WANDERING_TRADER) || m.t.is_a(base::LLAMA);
        let Some(old) = self.ents.get(spot as usize).filter(|o| o.id == e.id && !kin && !e.has(Ent::RIDDEN)) else { return false };
        // (All that `mob_ent` tells but the team, which its owner may have lent it, and `turn`.)
        let team = old.team == e.team || e.team.is_none() && e.has(Ent::TAME);
        let new = Ent { team: old.team.clone(), turn: old.turn, ..e.clone() };
        old.turn == turn && team && *old == new
    }

    /// Whether an entity is as it was at `think_ahead`.
    pub fn still(&self, id: i32) -> bool {
        self.changes.on && !self.changes.knows(id)
    }

    /// What some kinds of mobs read of each other besides, brought up to date for one of them
    /// (`None`: it is gone).
    pub fn put_kin(&mut self, id: i32, m: Option<&super::Mob>) {
        use super::kinds;
        use super::types_gen::{base, id as ty};
        let changed = match m {
            None => {
                let v = set(&mut self.villagers, id, |v| v.id, None);
                let t = set(&mut self.traders, id, |t| t.0, None);
                set(&mut self.llamas, id, |l| l.id, None) | v | t
            }
            Some(m) => match m.ty {
                ty::VILLAGER => set(&mut self.villagers, id, |v| v.id, Some(kinds::villager::scene_ent(m, self.now))),
                ty::WANDERING_TRADER => set(&mut self.traders, id, |t| t.0, Some((id, kinds::wandering_trader::despawn_delay(m)))),
                _ if m.t.is_a(base::LLAMA) => set(&mut self.llamas, id, |l| l.id, Some(kinds::llama::scene_ent(m))),
                _ => false,
            },
        };
        if changed && self.changes.on {
            self.changes.kin(id);
            self.changes.parts |= part::LLAMAS;
        }
    }

    /// Those whose box touches `area`, in the order vanilla finds them, without `but`: the
    /// living, and horses and parrots that are dying (they are still shoved).
    pub fn bumped(&self, area: &Aabb, but: i32) -> Vec<&Ent> {
        notes::area(area);
        let ([x0, z0], [x1, z1]) = cells_of(area);
        let mut found: Vec<&Ent> = Vec::new();
        for x in x0..=x1 {
            for z in z0..=z1 {
                if let Some(list) = self.grid.get(&(x, z)) {
                    let near = list.touching(area, (x, z)).map(|(i, _)| &self.ents[i as usize]);
                    found.extend(near.filter(|e| e.id != but && e.bb.intersects(area) && (e.alive() || always_pushable(e.ty))));
                }
            }
        }
        if found.len() > 1 {
            found.sort_unstable_by_key(|e| e.turn);
        }
        found
    }

    /// Whether `bumped` finds one that `want` lets pass.
    pub fn bumps(&self, area: &Aabb, but: i32, want: impl Fn(&Ent) -> bool) -> bool {
        notes::area(area);
        let ([x0, z0], [x1, z1]) = cells_of(area);
        let meets = |(i, _): (u32, u16)| {
            let e = &self.ents[i as usize];
            e.id != but && e.bb.intersects(area) && (e.alive() || always_pushable(e.ty)) && want(e)
        };
        (x0..=x1).any(|x| (z0..=z1).any(|z| self.grid.get(&(x, z)).is_some_and(|l| l.touching(area, (x, z)).any(meets))))
    }

    /// An entity as it is now: changed, new or back. The scene is then as if it had been made
    /// anew, down to the order in which it tells of entities.
    pub fn put(&mut self, e: Ent) {
        let (id, now) = (e.id, cell(e.pos));
        let i = match self.index.get(&id).copied().or_else(|| self.gone.get(&id).copied()) {
            Some(i) => i,
            None => {
                self.ents.push(e.clone());
                self.ents.len() as u32 - 1
            }
        };
        let old = &self.ents[i as usize];
        let (before, box_before, ty_before, was_solid) = (cell(old.pos), old.bb, old.ty, old.has(Ent::SOLID));
        let there = self.index.get(&id) == Some(&i) || self.index.insert(id, i).is_some();
        if self.changes.on && (!there || *old != e) {
            let c = &mut self.changes;
            c.entity(id);
            if there {
                c.place(before, old.bb, old.ty);
            } else {
                c.parts |= part::PRESENT;
            }
            c.place(now, e.bb, e.ty);
            c.parts |= if e.player { part::PLAYERS } else { 0 } | if was_solid || e.has(Ent::SOLID) { part::SOLIDS } else { 0 };
        }
        if !self.gone.is_empty() {
            self.gone.remove(&id);
        }
        if there && before != now {
            self.grid.entry(before).or_default().take_out(i);
        }
        if !there || before != now || box_before != e.bb || ty_before != e.ty {
            self.grid.entry(now).or_default().put(i, e.ty, &e.bb, now);
        }
        if there && was_solid && !e.has(Ent::SOLID) {
            leave(&mut self.solids, i);
        } else if e.has(Ent::SOLID) {
            join(&mut self.solids, i);
        }
        if e.player {
            join(&mut self.players, i);
        }
        self.ents[i as usize] = e;
    }

    /// An entity goes at another speed now, and nothing else about it changed.
    pub fn shoved(&mut self, id: i32, vel: [f64; 3]) {
        let Some(e) = self.index.get(&id).map(|&i| &mut self.ents[i as usize]).filter(|e| e.vel != vel) else { return };
        e.vel = vel;
        if self.changes.on {
            let c = &mut self.changes;
            c.entity(id);
            c.place(cell(e.pos), e.bb, e.ty);
            c.parts |= if e.player { part::PLAYERS } else { 0 } | if e.has(Ent::SOLID) { part::SOLIDS } else { 0 };
        }
    }

    /// Whether an entity has or had an entry, so that `put` finds its place.
    pub fn knows(&self, id: i32) -> bool {
        self.index.contains_key(&id) || self.gone.contains_key(&id)
    }

    /// The highest id of a mob in it, now or before.
    pub fn newest_mob(&self) -> Option<i32> {
        self.ents.last().filter(|e| !e.player).map(|e| e.id)
    }

    /// An entity is no longer there. Its place is kept, should it come back.
    pub fn take_out(&mut self, id: i32) {
        let Some(i) = self.index.remove(&id) else { return };
        self.gone.insert(id, i);
        if self.changes.on {
            let (e, c) = (&self.ents[i as usize], &mut self.changes);
            c.entity(id);
            c.place(cell(e.pos), e.bb, e.ty);
            c.parts |= part::PRESENT | if e.player { part::PLAYERS } else { 0 } | if e.has(Ent::SOLID) { part::SOLIDS } else { 0 };
        }
        self.grid.entry(cell(self.ents[i as usize].pos)).or_default().take_out(i);
        leave(&mut self.solids, i);
        leave(&mut self.players, i);
    }

    /// The solid structures, for who asks about any of them.
    pub fn ships(&self) -> &[Ship] {
        notes::part(part::SHIPS_LAND | if self.ships.is_empty() { 0 } else { part::SHIPS });
        &self.ships
    }

    /// The same for who only wants to know what of them is in `area`: most mobs are far from all of them.
    pub fn ships_in(&self, area: &Aabb) -> &[Ship] {
        // (Until one is on other land, none of them comes into this area.)
        notes::part(part::SHIPS_LAND | if self.ships.iter().any(|s| s.land().intersects(area)) { part::SHIPS } else { 0 });
        &self.ships
    }

    /// For the one who keeps the scene.
    pub fn has_ship(&self, id: i32) -> bool {
        self.ships.iter().any(|s| s.id == id)
    }

    pub fn set_ships(&mut self, ships: Vec<Ship>) {
        if self.ships.len() != ships.len() || !self.ships.iter().zip(&ships).all(|(a, b)| a.is_as(b)) {
            self.changes.parts |= part::SHIPS;
            if !self.ships.iter().map(Ship::land).eq(ships.iter().map(Ship::land)) {
                self.changes.parts |= part::SHIPS_LAND;
            }
        }
        self.ships = ships;
    }

    /// The entities others collide with.
    pub fn solids(&self) -> impl ExactSizeIterator<Item = &Ent> {
        notes::part(part::SOLIDS);
        self.solids.iter().map(|&i| &self.ents[i as usize])
    }

    pub fn get(&self, id: i32) -> Option<&Ent> {
        notes::id(id);
        self.index.get(&id).map(|&i| &self.ents[i as usize])
    }

    /// A villager's side of the scene (`villagers` is sorted by id).
    pub fn villager(&self, id: i32) -> Option<&VillagerEnt> {
        notes::kin(id);
        self.villagers.binary_search_by_key(&id, |v| v.id).ok().map(|i| &self.villagers[i])
    }

    /// A wandering trader's despawn delay, if `id` is one.
    pub fn trader_despawn_delay(&self, id: i32) -> Option<i32> {
        notes::kin(id);
        self.traders.binary_search_by_key(&id, |t| t.0).ok().map(|i| self.traders[i].1)
    }

    /// A llama as the others see it.
    pub fn llama(&self, id: i32) -> Option<&LlamaEnt> {
        notes::kin(id);
        self.llamas.binary_search_by_key(&id, |l| l.id).ok().map(|i| &self.llamas[i])
    }

    /// Whether any llama is on a lead or walks in a caravan: else none has one to join.
    pub fn llamas_led(&self) -> bool {
        notes::part(part::LLAMAS);
        self.llamas.iter().any(|l| l.leashed || l.head.is_some())
    }

    /// Whether another llama walks behind this one (`hasCaravanTail`).
    pub fn llama_tail(&self, id: i32) -> bool {
        notes::part(part::LLAMAS);
        self.llamas.iter().any(|l| l.head == Some(id))
    }

    /// `Entity.getKnownMovement`: a mob's motion; for a player and for what it steers, how its
    /// client last moved it in one tick.
    pub fn known_movement(&self, e: &Ent) -> [f64; 3] {
        notes::part(part::MOVES);
        let own = if e.player { [0.0; 3] } else { e.vel };
        self.moves.binary_search_by_key(&e.id, |m| m.0).map_or(own, |i| self.moves[i].1)
    }

    /// The bottom of the stack an entity rides in (`getRootVehicle`), starting from what it
    /// rides.
    pub fn root(&self, id: i32, vehicle: Option<i32>) -> i32 {
        let (mut cur, mut next) = (id, vehicle);
        for _ in 0..64 {
            let Some(v) = next else { break };
            cur = v;
            next = self.get(v).and_then(|e| e.vehicle);
        }
        cur
    }

    /// `getTeam`: the mob's own team or, for a tamed animal, its owner's.
    pub fn team_of(&self, m: &super::Mob) -> Option<Arc<str>> {
        m.team.clone().or_else(|| if m.owner.is_some() { self.get(m.id)?.team.clone() } else { None })
    }

    pub fn player_by_uuid(&self, u: Uuid) -> Option<&Ent> {
        self.players().find(|p| p.uuid == u)
    }

    pub fn by_uuid(&self, u: Uuid) -> Option<&Ent> {
        let found = self.ents.iter().find(|e| e.uuid == u && self.index.contains_key(&e.id));
        match found {
            Some(e) => notes::id(e.id),
            None => notes::part(part::PRESENT),
        }
        found
    }

    pub fn players(&self) -> impl Iterator<Item = &Ent> {
        notes::part(part::PLAYERS);
        self.players.iter().map(|&i| &self.ents[i as usize])
    }

    /// Entities whose position is within reach of a box (check `bb` yourself for overlap).
    pub fn near<'a>(&'a self, area: &Aabb) -> impl Iterator<Item = &'a Ent> + 'a {
        self.near_of(area, Kinds::Any)
    }

    /// Those of some kinds among them.
    pub fn near_of<'a>(&'a self, area: &Aabb, kinds: Kinds) -> impl Iterator<Item = &'a Ent> + 'a {
        let wide = area.inflate(REACH, REACH, REACH);
        notes::area_of(&wide, kinds);
        self.in_cells(area, &wide, kinds).filter(move |e| e.bb.intersects(&wide))
    }

    /// Entities of some kinds whose box overlaps `area`, in the order of `near`. Better than that
    /// where the type tells who cannot be meant: who is thinking ahead needs not think again
    /// because somebody else moved.
    pub fn search<'a>(&'a self, area: &Aabb, kinds: Kinds) -> impl Iterator<Item = &'a Ent> + 'a {
        notes::area_of(area, kinds);
        let area = *area;
        self.in_cells(&area, &area, kinds).filter(move |e| e.bb.intersects(&area))
    }

    /// In tests: `ok` takes nobody around that `kinds` leaves out.
    #[cfg(test)]
    pub fn check_kinds(&self, area: &Aabb, kinds: Kinds, ok: impl Fn(&Ent) -> bool) {
        if let Some(e) = self.in_cells(area, area, Kinds::Any).find(|e| !kinds.has(e.ty) && ok(e)) {
            panic!("{kinds:?} leaves out one that is looked for: {e:?}");
        }
    }

    /// Entities whose box overlaps `area`.
    pub fn touching<'a>(&'a self, area: &Aabb) -> impl Iterator<Item = &'a Ent> + 'a {
        notes::area(area);
        let area = *area;
        self.in_cells(&area, &area, Kinds::Any).filter(move |e| e.bb.intersects(&area))
    }

    /// Those of some kinds in the cells a search in `area` goes through whose box touches `near`, and
    /// perhaps a few that only come close to it.
    fn in_cells<'a>(&'a self, area: &Aabb, near: &Aabb, kinds: Kinds) -> impl Iterator<Item = &'a Ent> + use<'a> {
        let near = *near;
        let ([x0, z0], [x1, z1]) = cells_of(area);
        let cells = (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z)));
        let found = cells.filter_map(move |k| self.grid.get(&k).filter(|c| kinds.all() || c.has(|ty| kinds.has(ty))).map(|c| c.touching(&near, k)));
        found.flatten().filter(move |(_, ty)| kinds.has(*ty)).map(move |(i, _)| &self.ents[i as usize])
    }

    /// All that a query can tell, in the order it tells it (tests compare scenes by it).
    #[cfg(test)]
    pub fn told(&self) -> Vec<String> {
        let ids = |list: &[u32]| list.iter().map(|&i| self.ents[i as usize].id).collect::<Vec<_>>();
        let mut out: Vec<String> = self.ents.iter().filter(|e| self.index.contains_key(&e.id)).map(|e| format!("{e:?}")).collect();
        out.push(format!("players {:?} solids {:?}", ids(&self.players), ids(&self.solids)));
        let mut grid: Vec<_> = self.grid.iter().filter(|c| !c.1.all().is_empty()).map(|(k, v)| format!("{k:?} {:?}", ids(&v.all()))).collect();
        let items = self.item_grid.iter().filter(|c| !c.1.is_empty());
        grid.extend(items.map(|(k, v)| format!("items {k:?} {:?}", v.iter().map(|i| i.0).collect::<Vec<_>>())));
        grid.sort_unstable();
        out.extend(grid);
        out.extend(self.items.iter().map(|i| format!("{i:?}")));
        out.push(format!("open {:?} moves {:?} riders {:?}", self.open, self.moves, self.riders));
        out.push(format!("traders {:?} llamas {:?}", self.traders, self.llamas));
        out.push(format!("villagers {:?}", self.villagers));
        out.extend(self.ships.iter().map(|s| format!("ship {} {:?} {:?} {:?}", s.id, Arc::as_ptr(&s.shape), s.pos, s.turn)));
        out
    }

    /// The nearest player within `max` blocks (any distance if `max` < 0) that passes `ok`
    /// (vanilla `getNearestPlayer`).
    pub fn nearest_player(&self, pos: [f64; 3], max: f64, mut ok: impl FnMut(&Ent) -> bool) -> Option<&Ent> {
        let mut best: Option<(&Ent, f64)> = None;
        for p in self.players() {
            if !ok(p) {
                continue;
            }
            let d = p.dist_sqr(pos);
            if (max < 0.0 || d < max * max) && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((p, d));
            }
        }
        best.map(|(p, _)| p)
    }

    /// The nearest entity in an area passing `ok` (vanilla `getNearestEntity`).
    pub fn nearest<'a>(&'a self, area: &Aabb, pos: [f64; 3], mut ok: impl FnMut(&Ent) -> bool) -> Option<&'a Ent> {
        let mut best: Option<(&Ent, f64)> = None;
        for e in self.touching(area) {
            if !ok(e) {
                continue;
            }
            let d = e.dist_sqr(pos);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((e, d));
            }
        }
        best.map(|(e, _)| e)
    }

    /// Whether any player is within `r` blocks of a point (spawners, despawning).
    pub fn any_player_near(&self, pos: [f64; 3], r: f64) -> bool {
        self.players().any(|p| !p.has(Ent::SPECTATOR) && p.dist_sqr(pos) < r * r)
    }
}
