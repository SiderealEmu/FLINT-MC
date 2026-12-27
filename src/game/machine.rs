//! Block entities that work on their own every tick: furnaces (and smokers and blast
//! furnaces), brewing stands and hoppers (whose moving of items lives in `sim::hopper`, as
//! it reaches into neighbouring blocks). Ported from vanilla 26.4.1 `AbstractFurnaceBlockEntity` and
//! `BrewingStandBlockEntity`: same fields, same saved names, same order of steps.
//!
//! The state lives next to the block's items in its `BlockInv`. `tick` advances it by one
//! game tick and reports what the world has to do (a lit furnace block, an item to drop, a
//! brewing sound); the simulation applies that.

use super::effect;
use super::item::ItemStack;
use super::recipe::{recipes, Kind, Station};
use crate::data::items::{self, tags};
use crate::nbt::{Compound, Tag};
use crate::plugin::{Say, content};

/// Vanilla `Container.MAX_STACK`: what a block container slot holds at most.
const MAX_STACK: u8 = 99;

#[derive(Clone, Debug)]
pub enum Machine {
    Furnace(Furnace),
    Brewing(Brewing),
    Hopper(Hopper),
    Campfire(Campfire),
    Beacon(Beacon),
    Crafter(Crafter),
    Jukebox(Jukebox),
}

/// Vanilla `JukeboxBlockEntity`'s state beside its disc: the song playing
/// (`JukeboxSongPlayer`) and where it is in the playlist of a chest on top. The rules are
/// in sim/jukebox.rs.
#[derive(Clone, Debug, Default)]
pub struct Jukebox {
    /// The song playing, as its `jukebox_song` registry id.
    pub song: Option<u16>,
    /// `ticksSinceSongStarted` (saved while a song plays).
    pub ticks: i64,
    /// `playlist_position`: the slot of the chest on top the disc came from.
    pub playlist: Option<i32>,
    /// The saved song time not yet matched to the disc (`loaded` does that).
    saved_ticks: Option<i64>,
}

/// Vanilla `CrafterBlockEntity`'s state beside its nine items: which grid slots are switched
/// off, whether it is powered, and the ticks left of its crafting animation. (Crafting itself
/// is set off by redstone.)
#[derive(Clone, Debug, Default)]
pub struct Crafter {
    pub disabled: [bool; 9],
    /// 1 while it has a signal (typed data can say any number).
    pub triggered: i32,
    pub ticks: i32,
}

impl Crafter {
    /// Vanilla `canPlaceItem`, for hoppers: not into a switched-off slot or a full stack,
    /// and into a non-empty slot only if no later slot holds less of the same item (or
    /// nothing), so hoppers spread items over the grid.
    pub fn accepts(&self, items: &[ItemStack], slot: usize) -> bool {
        let Some(cur) = items.get(slot) else { return false };
        if self.disabled[slot] || cur.count >= cur.max_stack() {
            return false;
        }
        cur.is_empty() || !(slot + 1..9).any(|i| !self.disabled[i] && (items[i].is_empty() || items[i].count < cur.count && items[i].stacks_with(cur)))
    }
}

/// Vanilla `BeaconBlockEntity`: the pyramid's levels and the chosen effects. Levels are
/// saved but, as in vanilla, not read back: the next check (within four seconds) finds them.
/// The checks and effects live in `sim::beacon`, as they look at the world around it.
#[derive(Clone, Debug, Default)]
pub struct Beacon {
    pub levels: i32,
    pub primary: Option<u8>,
    pub secondary: Option<u8>,
    /// The beam reached the sky when it was last followed all the way up (vanilla:
    /// `beamSections` is not empty).
    pub beam: bool,
    /// How far up the beam was followed so far (`lastCheckY`), ten blocks a tick, and whether
    /// it is free up to there; None: it starts again at the beacon.
    pub check: Option<(i32, bool)>,
    /// Whether the world's copy of the block entity was looked for since loading.
    pub checked: bool,
}

impl Beacon {
    /// Pyramid levels an effect needs (`BEACON_EFFECTS`); None for effects no beacon gives.
    pub fn required_level(id: u8) -> Option<i32> {
        Some(match id {
            effect::SPEED | effect::HASTE => 1,
            effect::RESISTANCE | effect::JUMP_BOOST => 2,
            effect::STRENGTH => 3,
            effect::REGENERATION => 4,
            _ => return None,
        })
    }

    /// Whether a beacon of `levels` may give these effects (`validateEffects`).
    pub fn valid(primary: Option<u8>, secondary: Option<u8>, levels: i32) -> bool {
        if secondary.is_some() && levels < 4 {
            return false;
        }
        let need = |e: Option<u8>| e.map_or(Some(0), Self::required_level);
        let (Some(p), Some(s)) = (need(primary), need(secondary)) else { return false };
        if p > levels || s > levels || p >= 4 {
            return false;
        }
        s == 0 || s >= 4 || primary == secondary
    }

    /// A saved effect, kept only if a beacon can give it (`filterEffect`).
    fn load_effect(be: &mut Compound, key: &str) -> Option<u8> {
        let id = be.remove(key).and_then(|t| t.as_str().and_then(effect::by_name))?;
        Self::required_level(id).map(|_| id)
    }
}

/// Vanilla `CampfireBlockEntity`'s timers for its four slots: ticks cooked so far
/// (`CookingTimes`) and ticks needed (`CookingTotalTimes`). The cooking itself lives in
/// `sim::campfire`, as it depends on the block being lit.
#[derive(Clone, Debug, Default)]
pub struct Campfire {
    pub progress: [i32; 4],
    pub total: [i32; 4],
    /// The round of turns in which it is heard next, if it is lit then.
    pub crackles: u64,
    /// It sleeps (`sim::tickers`), and its timers are as of a turn long past.
    pub asleep: Option<Asleep>,
}

impl Campfire {
    /// It has had a turn, lit or not: how many more follow in which it does nothing but count, as long as
    /// nobody touches it, and whether there is anything to count at all.
    pub fn only_counts(&self, items: &[ItemStack], lit: bool) -> (i32, bool) {
        if !lit {
            // (Its first turn out brings all to what there is to cook at most.)
            if (0..4).any(|i| self.progress[i] > self.total[i].max(0)) {
                return (0, true);
            }
            return (i32::MAX, self.progress.iter().any(|&p| p > 0));
        }
        let left = (0..4).filter(|&i| !items[i].is_empty()).map(|i| self.total[i].saturating_sub(self.progress[i]).saturating_sub(1)).min();
        (left.unwrap_or(i32::MAX), left.is_some())
    }

    /// Count the turns it has slept through, up to that of this round. Says whether there were any.
    pub fn count_up_to(&mut self, items: &[ItemStack], round: u64) -> bool {
        let Some(a) = &mut self.asleep else { return false };
        let turns = round.saturating_sub(a.round);
        a.round += turns;
        let turns = turns.min(i32::MAX as u64) as i32;
        let lit = a.cooks;
        for (i, p) in self.progress.iter_mut().enumerate() {
            if lit && !items[i].is_empty() {
                *p += turns;
            } else if !lit && *p > 0 {
                // (Two a turn. The first one has brought it to where it can be at most.)
                *p = p.saturating_sub(turns.saturating_mul(2)).max(0);
            }
        }
        if !lit && self.progress.iter().all(|&p| p <= 0) {
            self.asleep = None;
        }
        turns > 0
    }
}

/// Vanilla `HopperBlockEntity`'s timing: `cooldownTime` (saved as `TransferCooldown`) and
/// the round of turns it last ticked in (vanilla: the game tick).
#[derive(Clone, Debug)]
pub struct Hopper {
    pub cooldown: i32,
    pub ticked: u64,
    /// It sleeps (`sim::tickers`): both are as of its last turn, not of the last round.
    pub asleep: bool,
}

#[derive(Clone, Debug)]
pub struct Furnace {
    pub station: Station,
    pub lit_remaining: i32,
    pub lit_total: i32,
    pub cook_timer: i32,
    pub cook_total: i32,
    pub speed: f32,
    /// Ticks until its fire is heard again (Bedrock players hear it from the server).
    pub crackle: u8,
    /// Recipes cooked since a player last took the output (experience to hand out), in
    /// vanilla's `RecipesUsed` form: recipe key and count.
    pub recipes_used: Vec<(String, i32)>,
    /// It sleeps (`sim::tickers`), and its numbers are as of a turn long past.
    pub asleep: Option<Asleep>,
}

/// A furnace that burns, or a campfire, and has nothing to do for a while but to count.
#[derive(Clone, Copy, Debug)]
pub struct Asleep {
    /// The round of turns up to which it has counted.
    pub round: u64,
    /// Its place in the order of turns.
    pub at: u32,
    /// Whether it cooks meanwhile, or only burns.
    pub cooks: bool,
}

#[derive(Clone, Debug)]
pub struct Brewing {
    pub brew_time: i32,
    pub total_brew_time: i32,
    pub fuel: i32,
    pub total_fuel: i32,
    pub speed: f32,
    /// The reagent being brewed (vanilla `ingredient`), while brewing.
    pub ingredient: u16,
    /// Which bottle slots were filled last tick (the block shows them).
    pub bottles: Option<[bool; 3]>,
}

/// What a tick asks of the world.
#[derive(Default)]
pub struct TickOut {
    /// Items or saved state changed (vanilla `setChanged`).
    pub changed: bool,
    /// The furnace went out or lit up.
    pub lit: Option<bool>,
    /// Items to drop at the block (crafting remainders that did not fit).
    pub drops: Vec<ItemStack>,
    /// A brew finished (level event 1035).
    pub brewed: bool,
    /// What was used up for something that is ready now, and what came of it (for plugins).
    pub made: Option<(Vec<ItemStack>, Vec<ItemStack>)>,
    /// The same of a furnace. (An empty one: nothing.)
    pub cooked: Option<(ItemStack, ItemStack)>,
    /// The bottle slots shown on the block changed.
    pub bottles: Option<[bool; 3]>,
}

impl TickOut {
    /// What was used up and what came of it, whatever made it.
    pub fn what_was_made(self) -> Option<(Vec<ItemStack>, Vec<ItemStack>)> {
        let cooked = self.cooked.map(|(raw, done)| (vec![raw], if done.is_empty() { Vec::new() } else { vec![done] }));
        cooked.or(self.made)
    }
}

impl Machine {
    /// Where one that can sleep while it counts keeps since when it does.
    pub fn asleep(&mut self) -> Option<&mut Option<Asleep>> {
        match self {
            Machine::Furnace(f) => Some(&mut f.asleep),
            Machine::Campfire(f) => Some(&mut f.asleep),
            _ => None,
        }
    }

    /// Count the turns it has slept through, up to that of a round (`last`: which one that is, by its place).
    /// Says whether there were any.
    pub fn count_up_to(&mut self, items: &[ItemStack], last: impl Fn(u32) -> u64) -> bool {
        match self {
            Machine::Furnace(f) => f.asleep.is_some_and(|a| f.count_up_to(last(a.at))),
            Machine::Campfire(f) => f.asleep.is_some_and(|a| f.count_up_to(items, last(a.at))),
            _ => false,
        }
    }

    /// The machine kept by a block entity of this type, read from its saved data.
    pub fn load(ty: &str, be: &mut Compound) -> Option<Machine> {
        let int = |be: &mut Compound, k: &str, d: i32| {
            let v = be.int(k).map_or(d, |v| v as i32);
            be.remove(k);
            v
        };
        let float = |be: &mut Compound, k: &str, d: f32| be.remove(k).and_then(|t| t.as_f64()).map_or(d, |v| v as f32);
        let station = match ty {
            "furnace" => Some(Station::Furnace),
            "blast_furnace" => Some(Station::Blast),
            "smoker" => Some(Station::Smoker),
            _ => None,
        };
        if let Some(station) = station {
            let recipes_used = match be.remove("RecipesUsed") {
                Some(Tag::Compound(c)) => c.0.iter().filter_map(|(k, v)| Some((k.clone(), v.cut()?))).collect(),
                _ => Vec::new(),
            };
            return Some(Machine::Furnace(Furnace {
                station,
                cook_timer: int(be, "cooking_time_spent", 0),
                cook_total: int(be, "cooking_total_time", 0),
                lit_remaining: int(be, "lit_time_remaining", 0),
                lit_total: int(be, "lit_total_time", 0),
                speed: float(be, "speed_multiplier", 1.0),
                crackle: 0,
                recipes_used,
                asleep: None,
            }));
        }
        if ty == "campfire" {
            let arr = |be: &mut Compound, k: &str| {
                let mut out = [0; 4];
                if let Some(Tag::IntArray(v)) = be.remove(k) {
                    for (o, x) in out.iter_mut().zip(v) {
                        *o = x;
                    }
                }
                out
            };
            return Some(Machine::Campfire(Campfire { progress: arr(be, "CookingTimes"), total: arr(be, "CookingTotalTimes"), crackles: 0, asleep: None }));
        }
        if ty == "beacon" {
            be.remove("Levels");
            let primary = Beacon::load_effect(be, "primary_effect");
            let secondary = Beacon::load_effect(be, "secondary_effect");
            return Some(Machine::Beacon(Beacon { levels: 0, primary, secondary, beam: false, check: None, checked: false }));
        }
        if ty == "crafter" {
            let mut disabled = [false; 9];
            if let Some(Tag::IntArray(v)) = be.remove("disabled_slots") {
                for i in v {
                    if (0..9).contains(&i) {
                        disabled[i as usize] = true;
                    }
                }
            }
            let triggered = int(be, "triggered", 0);
            return Some(Machine::Crafter(Crafter { disabled, triggered, ticks: int(be, "crafting_ticks_remaining", 0) }));
        }
        if ty == "hopper" {
            return Some(Machine::Hopper(Hopper { cooldown: int(be, "TransferCooldown", -1), ticked: 0, asleep: false }));
        }
        if ty == "jukebox" {
            let (saved_ticks, playlist) = (be.long("ticks_since_song_started"), be.int("playlist_position").map(|v| v as i32));
            be.remove("ticks_since_song_started");
            be.remove("playlist_position");
            return Some(Machine::Jukebox(Jukebox { song: None, ticks: 0, playlist, saved_ticks }));
        }
        if ty == "brewing_stand" {
            // One just placed has done nothing yet; what was saved, or given with `/setblock`,
            // and lacks the totals has vanilla's usual ones.
            let given = be.0.iter().any(|(k, _)| !matches!(k.as_str(), "id" | "x" | "y" | "z"));
            let (whole, full) = if given { (400, 20) } else { (0, 0) };
            return Some(Machine::Brewing(Brewing {
                brew_time: int(be, "BrewTime", 0),
                total_brew_time: int(be, "total_brew_time", whole),
                fuel: int(be, "Fuel", 0),
                total_fuel: int(be, "total_fuel", full),
                speed: float(be, "speed_multiplier", 1.0),
                ingredient: 0,
                bottles: None,
            }));
        }
        None
    }

    /// Called after loading, with the items: a brewing stand that was brewing remembers its
    /// reagent (vanilla sets it from the ingredient slot).
    pub fn loaded(&mut self, items: &[ItemStack]) {
        match self {
            Machine::Brewing(b) if b.brew_time > 0 => b.ingredient = items.get(3).map_or(0, |s| s.id),
            // Only empty slots can be switched off (vanilla `slotCanBeDisabled`).
            Machine::Crafter(c) => {
                for (d, s) in c.disabled.iter_mut().zip(items) {
                    *d &= s.is_empty();
                }
            }
            // A saved song time means the disc was playing (`setSongWithoutPlaying`), unless
            // the song is over by then.
            Machine::Jukebox(j) => {
                let song = items.first().and_then(super::blockfx::tables::song_of);
                if let (Some(song), Some(ticks)) = (song, j.saved_ticks.take()) {
                    if super::blockfx::tables::song(song).is_some_and(|s| !s.finished(ticks)) {
                        (j.song, j.ticks) = (Some(song), ticks);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn save(&self, c: &mut Compound) {
        match self {
            Machine::Furnace(f) => {
                c.insert("cooking_time_spent", Tag::Int(f.cook_timer));
                c.insert("cooking_total_time", Tag::Int(f.cook_total));
                c.insert("lit_time_remaining", Tag::Int(f.lit_remaining));
                c.insert("lit_total_time", Tag::Int(f.lit_total));
                c.insert("speed_multiplier", Tag::Float(f.speed));
                let mut used = Compound::new();
                for (k, n) in &f.recipes_used {
                    used.insert(k.clone(), Tag::Int(*n));
                }
                c.insert("RecipesUsed", Tag::Compound(used));
            }
            Machine::Brewing(b) => {
                c.insert("BrewTime", Tag::Int(b.brew_time));
                c.insert("total_brew_time", Tag::Int(b.total_brew_time));
                c.insert("Fuel", Tag::Int(b.fuel));
                c.insert("total_fuel", Tag::Int(b.total_fuel));
                c.insert("speed_multiplier", Tag::Float(b.speed));
            }
            Machine::Hopper(h) => {
                c.insert("TransferCooldown", Tag::Int(h.cooldown));
            }
            Machine::Campfire(f) => {
                // Vanilla saves the item list even when it is empty.
                if c.get("Items").is_none() {
                    c.insert("Items", Tag::List(0, Vec::new()));
                }
                c.insert("CookingTimes", Tag::IntArray(f.progress.to_vec()));
                c.insert("CookingTotalTimes", Tag::IntArray(f.total.to_vec()));
            }
            Machine::Beacon(b) => {
                for (k, e) in [("primary_effect", b.primary), ("secondary_effect", b.secondary)] {
                    match e {
                        Some(id) => c.insert(k, Tag::String(format!("minecraft:{}", effect::name(id)))),
                        None => {
                            c.remove(k);
                        }
                    }
                }
                c.insert("Levels", Tag::Int(b.levels));
            }
            Machine::Crafter(f) => {
                c.insert("crafting_ticks_remaining", Tag::Int(f.ticks));
                c.insert("disabled_slots", Tag::IntArray((0..9).filter(|&i| f.disabled[i as usize]).collect()));
                c.insert("triggered", Tag::Int(f.triggered));
            }
            Machine::Jukebox(j) => {
                if j.song.is_some() {
                    c.insert("ticks_since_song_started", Tag::Long(j.ticks));
                }
                if let Some(p) = j.playlist {
                    c.insert("playlist_position", Tag::Int(p));
                }
            }
        }
    }

    /// The screen's data slots in Java order (`ContainerData`).
    pub fn data(&self) -> [i32; 10] {
        let mut d = [0; 10];
        match self {
            Machine::Furnace(f) => d[..4].copy_from_slice(&[f.lit_remaining, f.lit_total, f.cook_timer, f.cook_total]),
            Machine::Brewing(b) => d[..4].copy_from_slice(&[b.brew_time, b.fuel, b.total_brew_time, b.total_fuel]),
            Machine::Hopper(h) => d[0] = h.cooldown,
            Machine::Campfire(f) => d[..4].copy_from_slice(&f.progress),
            // BeaconMenu's data: levels, then each effect's registry id + 1 (0: none).
            Machine::Beacon(b) => d[..3].copy_from_slice(&[b.levels, b.primary.map_or(0, |e| e as i32 + 1), b.secondary.map_or(0, |e| e as i32 + 1)]),
            // CrafterMenu's data: 1 for each switched-off slot, then whether it is powered.
            Machine::Crafter(c) => {
                for i in 0..9 {
                    d[i] = c.disabled[i] as i32;
                }
                d[9] = c.triggered;
            }
            // JukeboxMenu's data (the screen of a chest on a jukebox): the playlist slot.
            Machine::Jukebox(j) => d[0] = j.playlist.unwrap_or(-1),
        }
        d
    }

    /// A slot's item was replaced (vanilla `setItem`): a furnace given a different input
    /// (or none) starts cooking it from zero.
    pub fn slot_set(&mut self, slot: usize, old: &ItemStack, new: &ItemStack) {
        match self {
            Machine::Furnace(f) if slot == 0 && (new.is_empty() || !old.stacks_with(new)) => {
                f.cook_total = f.total_cook_time(new);
                f.cook_timer = 0;
            }
            // An item put in a switched-off crafter slot switches it back on (`setItem`).
            Machine::Crafter(c) if slot < 9 && !new.is_empty() => c.disabled[slot] = false,
            _ => {}
        }
    }

    /// `says` is what plugins make of what comes out in this tick (see `makes_next`), and `fuel` how long
    /// they let what it lights last (see `lights_next`).
    pub fn tick(&mut self, items: &mut [ItemStack], says: Say<Vec<ItemStack>>, fuel: Option<i32>) -> TickOut {
        match self {
            Machine::Furnace(f) => f.tick(items, says, fuel),
            Machine::Brewing(b) => b.tick(items, says, fuel),
            Machine::Hopper(_) | Machine::Campfire(_) | Machine::Beacon(_) | Machine::Crafter(_) | Machine::Jukebox(_) => TickOut::default(),
        }
    }

    /// What a furnace or a brewing stand will use up in its next tick, and make of it, if it is
    /// done then.
    pub fn makes_next(&self, items: &[ItemStack], fuel: Option<i32>) -> Option<(Vec<ItemStack>, Vec<ItemStack>)> {
        let done = match self {
            Machine::Furnace(f) => f.cook_timer + 1 >= f.cook_total,
            Machine::Brewing(b) => b.brew_time == 1,
            _ => false,
        };
        if done { self.clone().tick(&mut items.to_vec(), Say::Usual, fuel).what_was_made() } else { None }
    }

    /// What a furnace or a brewing stand will use as fuel in its next tick, and how long it burns, or
    /// how often one brews with it.
    pub fn lights_next(&self, items: &[ItemStack]) -> Option<(ItemStack, i32)> {
        let (slot, lasts) = match self {
            Machine::Furnace(f) if f.lit_remaining <= 1 && !items[0].is_empty() => {
                let (_, result, _) = f.recipe(&items[0])?;
                let burns = !result.is_empty() && can_burn(&items[2], &result);
                (1, items[1].cooking_fuel(f.fast() == 1).filter(|_| burns)?.0)
            }
            Machine::Brewing(b) if b.fuel <= 0 => (4, items[4].brewing_fuel()?.0),
            _ => return None,
        };
        Some((items[slot].with_count(1), lasts)).filter(|_| lasts > 0)
    }
}

/// What a campfire turns an item into, and how many ticks it takes (vanilla
/// `CampfireCookingRecipe`).
pub fn campfire_recipe(input: &ItemStack) -> Option<(ItemStack, i32)> {
    let r = recipes().cooking(Station::Campfire, input)?;
    match &recipes().get(r).kind {
        Kind::Cooking { result, time, .. } => Some((result.clone(), *time)),
        _ => None,
    }
}


impl Furnace {
    /// It had a turn in which it only counted, from these numbers (`Machine::data`) on: how many more
    /// of that kind follow as long as nobody touches it, and whether it cooks in them.
    pub fn only_counts(&self, before: &[i32; 10]) -> Option<(i32, bool)> {
        let cooks = self.cook_timer != before[2];
        if self.lit_remaining != before[0] - 1 || self.lit_total != before[1] || self.cook_total != before[3] || cooks && self.cook_timer != before[2] + 1 {
            return None;
        }
        // (Its fire goes out, something is done, or it is heard.)
        let mut turns = (self.lit_remaining - 1).min(self.crackle as i32);
        if cooks {
            turns = turns.min(self.cook_total.saturating_sub(self.cook_timer).saturating_sub(1));
        }
        (turns > 0).then_some((turns, cooks))
    }

    fn counts(&mut self, turns: i32, cooks: bool) {
        self.lit_remaining -= turns;
        self.crackle = self.crackle.saturating_sub(turns as u8);
        if cooks {
            self.cook_timer += turns;
        }
    }

    /// Count the turns it has slept through, up to that of this round. Says whether there were any.
    pub fn count_up_to(&mut self, round: u64) -> bool {
        let Some(a) = &mut self.asleep else { return false };
        let turns = round.saturating_sub(a.round) as i32;
        a.round += turns as u64;
        let cooks = a.cooks;
        self.counts(turns, cooks);
        turns > 0
    }

    fn fast(&self) -> usize {
        // The `block/fast_cooking` predicate: smokers and blast furnaces.
        (self.station != Station::Furnace) as usize
    }

    /// The cooking recipe for an input: (recipe index, result, cooking time).
    fn recipe(&self, input: &ItemStack) -> Option<(u16, ItemStack, i32)> {
        let r = recipes().cooking(self.station, input)?;
        match &recipes().get(r).kind {
            Kind::Cooking { result, time, .. } => Some((r, result.clone(), *time)),
            _ => None,
        }
    }

    fn scaled(&self, time: i32) -> i32 {
        if self.speed > 0.0 { (time as f32 / self.speed).ceil() as i32 } else { time }
    }

    /// `getTotalCookTime` for whatever is in the input slot (200 when nothing cooks it).
    fn total_cook_time(&self, input: &ItemStack) -> i32 {
        self.recipe(input).map_or(200, |(_, _, t)| self.scaled(t))
    }

    /// Vanilla `AbstractFurnaceBlockEntity.serverTick`.
    fn tick(&mut self, items: &mut [ItemStack], says: Say<Vec<ItemStack>>, lasts: Option<i32>) -> TickOut {
        let mut out = TickOut::default();
        let was_lit = self.lit_remaining > 0;
        let mut is_lit = false;
        if was_lit {
            self.lit_remaining -= 1;
            is_lit = self.lit_remaining > 0;
        }
        let has_fuel = !items[1].is_empty();
        let has_ingredient = !items[0].is_empty();
        if is_lit || (has_fuel && has_ingredient) {
            if has_ingredient {
                if let Some((r, result, time)) = self.recipe(&items[0]) {
                    if !result.is_empty() && can_burn(&items[2], &result) {
                        if !is_lit {
                            let fuel = &items[1];
                            let (lit, speed) = fuel.cooking_fuel(self.fast() == 1).unwrap_or((0, 1.0));
                            let lit = lasts.unwrap_or(lit);
                            self.lit_remaining = lit;
                            self.lit_total = lit;
                            self.speed = speed;
                            if self.cook_total > 0 && self.cook_timer < self.cook_total {
                                let ratio = self.cook_timer as f32 / self.cook_total as f32;
                                self.cook_total = self.scaled(time);
                                self.cook_timer = (ratio * self.cook_total as f32).ceil() as i32;
                            }
                            if lit > 0 {
                                consume_fuel(items, 1, &mut out.drops);
                                is_lit = true;
                                out.changed = true;
                            }
                        }
                        if is_lit {
                            self.cook_timer += 1;
                            if self.cook_timer >= self.cook_total {
                                self.cook_timer = 0;
                                self.cook_total = self.scaled(time);
                                let result = match says {
                                    Say::Usual => Some(result),
                                    Say::Nothing => None,
                                    // (Nothing in the list: it burns up.)
                                    Say::Other(list) => Some(list.into_iter().next().unwrap_or_default()).filter(|s| s.is_empty() || can_burn(&items[2], s)),
                                };
                                if let Some(result) = result {
                                    let raw = items[0].with_count(1);
                                    burn(items, &result);
                                    out.cooked = Some((raw, result));
                                    self.recipe_used(r);
                                    out.changed = true;
                                }
                            }
                        } else {
                            self.cook_timer = 0;
                        }
                    } else {
                        self.cook_timer = 0;
                    }
                }
            } else {
                self.cook_timer = 0;
            }
        } else if self.cook_timer > 0 {
            self.cook_timer = (self.cook_timer - 2).clamp(0, self.cook_total.max(0));
        }
        if was_lit != is_lit {
            out.changed = true;
            out.lit = Some(is_lit);
        }
        out
    }

    fn recipe_used(&mut self, r: u16) {
        let key = &recipes().get(r).key;
        match self.recipes_used.iter_mut().find(|(k, _)| k == key) {
            Some((_, n)) => *n += 1,
            None => self.recipes_used.push((key.clone(), 1)),
        }
    }

    /// Experience for everything cooked since the output was last taken, and the recipes
    /// to teach (vanilla `getRecipesToAwardAndPopExperience`); clears the record.
    pub fn take_experience(&mut self) -> (i32, Vec<u16>) {
        let mut xp = 0;
        let mut learned = Vec::new();
        for (key, n) in std::mem::take(&mut self.recipes_used) {
            let Some(&r) = recipes().by_key.get(&key) else { continue };
            learned.push(r);
            if let Kind::Cooking { xp: per, .. } = recipes().get(r).kind {
                let total = n as f32 * per;
                let mut whole = total.floor() as i32;
                let frac = total - total.floor();
                if frac != 0.0 && fastrand::f32() < frac {
                    whole += 1;
                }
                xp += whole;
            }
        }
        (xp, learned)
    }
}

/// `canBurn`: the result fits in the output slot.
fn can_burn(output: &ItemStack, result: &ItemStack) -> bool {
    if output.is_empty() {
        return true;
    }
    if !output.stacks_with(result) {
        return false;
    }
    output.count as u16 + result.count as u16 <= MAX_STACK.min(result.max_stack()) as u16
}

/// `burn`: one input becomes the result; a wet sponge also fills a bucket in the fuel slot.
fn burn(items: &mut [ItemStack], result: &ItemStack) {
    if items[2].is_empty() {
        items[2] = result.clone();
    } else if !result.is_empty() {
        items[2].count += result.count;
    }
    let sponge = items[0].info().name == "wet_sponge";
    if sponge && !items[1].is_empty() && items[1].info().name == "bucket" {
        items[1] = ItemStack::new(items::item_id("water_bucket").unwrap_or(0), 1);
    }
    items[0].shrink(1);
}

/// `consumeFuel` (and the brewing stand's fuel step): one fuel item is used; its crafting
/// remainder replaces it, or drops when more fuel is left.
fn consume_fuel(items: &mut [ItemStack], slot: usize, drops: &mut Vec<ItemStack>) {
    let rem = recipes().left_of(&items[slot]);
    items[slot].shrink(1);
    if let Some(rem) = rem {
        if items[slot].is_empty() {
            items[slot] = rem;
        } else {
            drops.push(rem);
        }
    }
}

// ---------- brewing ----------

/// The brewing recipe for a bottle and a reagent (vanilla `RecipeType.BREWING` lookup).
pub fn brewing_recipe(bottle: &ItemStack, reagent: &ItemStack) -> Option<u16> {
    if bottle.is_empty() || reagent.is_empty() {
        return None;
    }
    recipes().brewing.iter().copied().find(|&i| match &recipes().get(i).kind {
        Kind::Brewing { input, reagent: re, .. } => input.test(bottle) && re.test(reagent),
        _ => false,
    })
}

/// Whether a plugin's item goes into any brewing recipe (as its bottle, or else as its reagent).
fn brews(s: &ItemStack, bottle: bool) -> bool {
    recipes().brewing.iter().any(|&i| match &recipes().get(i).kind {
        Kind::Brewing { input, reagent, .. } => if bottle { &input.item } else { &reagent.item }.test(s),
        _ => false,
    })
}

/// `RecipePropertySet.BREWING_REAGENTS`.
pub fn is_reagent(s: &ItemStack) -> bool {
    if content::item_id_of(s).is_some() {
        return brews(s, false);
    }
    !s.is_empty() && recipes().brewing_reagents.binary_search(&s.id).is_ok()
}

/// `PotionIngredient.isPotionInput`: what a bottle slot takes.
pub fn is_potion_input(s: &ItemStack) -> bool {
    if content::item_id_of(s).is_some() {
        return brews(s, true);
    }
    !s.is_empty()
        && (recipes().brewing_inputs.binary_search(&s.id).is_ok() || tags().item("brewing_potion_inputs").is_some_and(|t| t.contains(s.id)))
}

impl Brewing {
    fn brewable(&self, items: &[ItemStack]) -> bool {
        let ing = &items[3];
        is_reagent(ing) && items[..3].iter().any(|b| brewing_recipe(b, ing).is_some())
    }

    /// Vanilla `BrewingStandBlockEntity.serverTick`.
    fn tick(&mut self, items: &mut [ItemStack], says: Say<Vec<ItemStack>>, lasts: Option<i32>) -> TickOut {
        let mut out = TickOut::default();
        if self.fuel <= 0
            && lasts != Some(0)
            && let Some((uses, speed)) = items[4].brewing_fuel()
        {
            self.fuel = lasts.unwrap_or(uses);
            self.total_fuel = self.fuel;
            self.speed = speed;
            consume_fuel(items, 4, &mut out.drops);
            out.changed = true;
        }
        let brewable = self.brewable(items);
        if self.brew_time > 0 {
            self.brew_time -= 1;
            if self.brew_time == 0 && brewable {
                if says != Say::Nothing {
                    out.made = Some(self.brew(items, &mut out.drops, says));
                    out.brewed = true;
                }
            } else if !brewable || items[3].id != self.ingredient {
                self.brew_time = 0;
            }
            out.changed = true;
        } else if brewable && self.fuel > 0 {
            let speed = if self.speed > 0.0 { self.speed } else { 1.0 };
            self.fuel -= 1;
            self.brew_time = (400.0 / speed).ceil() as i32;
            self.total_brew_time = self.brew_time;
            self.ingredient = items[3].id;
            out.changed = true;
        }
        let bits = [!items[0].is_empty(), !items[1].is_empty(), !items[2].is_empty()];
        if self.bottles != Some(bits) {
            self.bottles = Some(bits);
            out.bottles = Some(bits);
        }
        out
    }

    /// `doBrew`: what went into it, and the bottles that came of it.
    fn brew(&mut self, items: &mut [ItemStack], drops: &mut Vec<ItemStack>, says: Say<Vec<ItemStack>>) -> (Vec<ItemStack>, Vec<ItemStack>) {
        let ing = items[3].clone();
        let mut others = if let Say::Other(list) = says { Some(list.into_iter()) } else { None };
        let (mut used, mut made) = (vec![ing.with_count(1)], Vec::new());
        for i in 0..3 {
            if let Some(r) = brewing_recipe(&items[i], &ing) {
                if let Kind::Brewing { output, .. } = &recipes().get(r).kind {
                    let output = others.as_mut().map_or_else(|| output.clone(), |o| o.next().unwrap_or_default());
                    used.push(std::mem::replace(&mut items[i], output.clone()));
                    if !output.is_empty() {
                        made.push(output);
                    }
                }
            }
        }
        consume_fuel(items, 3, drops);
        (used, made)
    }
}

/// Whether an item burns in a furnace (`cooking_fuel`).
pub fn is_fuel(s: &ItemStack) -> bool {
    !s.is_empty() && s.has("cooking_fuel", |i| i.fuel[0] > 0)
}

/// Whether an item fuels a brewing stand (`brewing_fuel`).
pub fn is_brewing_fuel(s: &ItemStack) -> bool {
    !s.is_empty() && s.has("brewing_fuel", |i| i.brew_uses > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(items::item_id(name).unwrap(), n)
    }

    #[test]
    fn furnace_cooks_with_coal() {
        let mut m = Machine::Furnace(Furnace { station: Station::Furnace, lit_remaining: 0, lit_total: 0, cook_timer: 0, cook_total: 0, speed: 1.0, crackle: 0, recipes_used: Vec::new(), asleep: None });
        let mut items = vec![stack("raw_iron", 2), stack("coal", 1), ItemStack::EMPTY];
        m.slot_set(0, &ItemStack::EMPTY, &items[0].clone());
        assert_eq!(m.data()[3], 200);
        let first = m.tick(&mut items, Say::Usual, None);
        assert_eq!(first.lit, Some(true));
        assert!(items[1].is_empty());
        assert_eq!(m.data()[..2], [1600, 1600]);
        for _ in 0..199 {
            m.tick(&mut items, Say::Usual, None);
        }
        assert_eq!(items[2].info().name, "iron_ingot");
        assert_eq!(items[0].count, 1);
        let Machine::Furnace(f) = &mut m else { unreachable!() };
        assert_eq!(f.recipes_used, vec![("minecraft:iron_ingot_from_smelting_raw_iron".to_string(), 1)]);
        // Blast furnaces burn fuel twice as fast and cook twice as fast.
        let mut b = Machine::Furnace(Furnace { station: Station::Blast, lit_remaining: 0, lit_total: 0, cook_timer: 0, cook_total: 0, speed: 1.0, crackle: 0, recipes_used: Vec::new(), asleep: None });
        let mut items = vec![stack("raw_iron", 1), stack("coal", 1), ItemStack::EMPTY];
        b.slot_set(0, &ItemStack::EMPTY, &items[0].clone());
        b.tick(&mut items, Say::Usual, None);
        assert_eq!(b.data()[1], 800);
        for _ in 0..99 {
            b.tick(&mut items, Say::Usual, None);
        }
        assert_eq!(items[2].info().name, "iron_ingot");
        // A lava bucket leaves its bucket behind.
        let mut items = vec![stack("raw_iron", 1), stack("lava_bucket", 1), ItemStack::EMPTY];
        let mut f = Machine::Furnace(Furnace { station: Station::Furnace, lit_remaining: 0, lit_total: 0, cook_timer: 0, cook_total: 200, speed: 1.0, crackle: 0, recipes_used: Vec::new(), asleep: None });
        f.tick(&mut items, Say::Usual, None);
        assert_eq!(items[1].info().name, "bucket");
    }

    #[test]
    fn brewing_awkward_potion() {
        let mut water = stack("potion", 1);
        water.set_component("potion_contents", Tag::Compound({
            let mut c = Compound::new();
            c.insert("potion", Tag::String("minecraft:water".into()));
            c
        }));
        let mut items = vec![water.clone(), ItemStack::EMPTY, water, stack("nether_wart", 2), stack("blaze_powder", 1)];
        assert!(is_reagent(&items[3]) && is_potion_input(&items[0]) && is_brewing_fuel(&items[4]));
        let mut m = Machine::Brewing(Brewing { brew_time: 0, total_brew_time: 0, fuel: 0, total_fuel: 0, speed: 1.0, ingredient: 0, bottles: None });
        let first = m.tick(&mut items, Say::Usual, None);
        assert_eq!(first.bottles, Some([true, false, true]));
        assert_eq!(m.data()[..4], [400, 19, 400, 20]);
        let mut brewed = false;
        for _ in 0..400 {
            brewed |= m.tick(&mut items, Say::Usual, None).brewed;
        }
        assert!(brewed);
        assert_eq!(items[0].component("potion_contents").and_then(|t| t.as_compound()?.str("potion")), Some("minecraft:awkward"));
        assert!(items[1].is_empty());
        assert_eq!(items[3].count, 1);
    }

    #[test]
    fn beacon_choices_like_vanilla() {
        use effect::*;
        let v = Beacon::valid;
        assert!(v(Some(SPEED), None, 1) && v(Some(HASTE), None, 4));
        assert!(!v(Some(STRENGTH), None, 2) && v(Some(STRENGTH), None, 3));
        // A secondary effect needs level 4; regeneration only as the secondary.
        assert!(!v(Some(SPEED), Some(SPEED), 3) && v(Some(SPEED), Some(SPEED), 4));
        assert!(v(Some(RESISTANCE), Some(REGENERATION), 4) && !v(Some(REGENERATION), None, 4));
        // The secondary may only repeat the primary or be regeneration.
        assert!(!v(Some(SPEED), Some(HASTE), 4));
        assert!(!v(Some(INVISIBILITY), None, 4) && v(None, None, 0));
        let mut be = Compound::new();
        be.insert("primary_effect", Tag::String("minecraft:jump_boost".into()));
        be.insert("secondary_effect", Tag::String("minecraft:poison".into()));
        be.insert("Levels", Tag::Int(3));
        let Some(Machine::Beacon(b)) = Machine::load("beacon", &mut be) else { panic!() };
        assert_eq!((b.levels, b.primary, b.secondary), (0, Some(JUMP_BOOST), None));
        let mut out = Compound::new();
        Machine::Beacon(b).save(&mut out);
        assert_eq!(out.str("primary_effect"), Some("minecraft:jump_boost"));
        assert!(out.get("secondary_effect").is_none());
    }
}
