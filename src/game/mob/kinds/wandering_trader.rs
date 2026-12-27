//! Wandering traders (vanilla `WanderingTrader`): goals, not a brain. They trade like a
//! villager (the same state and screen, sim/trading.rs) from three trade sets of their own
//! (`wandering_trader/buying`, `uncommon`, `common`), with no levels, no experience bar and
//! no restocking. At dusk they drink a potion of invisibility and at dawn a bucket of milk
//! (mob/consume.rs does the drinking), they run from zombies and illagers, head for the
//! village they came for (`wander_target`) and stay near it (their home, 16 blocks), and
//! leave when their `DespawnDelay` runs out unless someone is trading with them. The
//! spawner that brings them with two trader llamas is sim/mobs/traders.rs.

use crate::game::mob::scene::Kinds;
use super::super::goal::{Goal, adjusted, flag};
use super::super::goals::basic::{Float, LookAtPlayer, LookTarget, Panic, RandomStroll};
use super::super::goals::combat::AvoidEntity;
use super::super::goals::{nav, nav_of, pos};
use super::super::nav::look_at;
use super::super::scene::Ent;
use super::super::spawn::{self, Group};
use super::super::types_gen::{base, id as ty};
use super::super::{Action, Cx, Damage, Mob, combat, slot, types};
use super::villager;
use super::{Behavior, Interact};
use crate::data::items::item_id;
use crate::game::item::ItemStack;
use crate::goal_any;
use crate::nbt::{Compound, Tag};

/// "DespawnDelay" (0: it stays for good, as a summoned one does).
pub fn despawn_delay(m: &Mob) -> i32 {
    villager::state(m).map_or(0, |s| s.despawn_delay)
}

pub fn set_despawn_delay(m: &mut Mob, delay: i32) {
    villager::st(m).despawn_delay = delay;
}

pub fn set_wander_target(m: &mut Mob, target: Option<[i32; 3]>) {
    villager::st(m).wander_target = target;
}

fn wander_target(m: &Mob) -> Option<[i32; 3]> {
    villager::state(m).and_then(|s| s.wander_target)
}

/// `maybeDespawn`: a trader with a despawn delay leaves when it runs out, but not in the
/// middle of a trade.
fn maybe_despawn(m: &mut Mob) {
    let trading = villager::trading(m).is_some();
    let s = villager::st(m);
    if s.despawn_delay > 0 && !trading {
        s.despawn_delay -= 1;
        if s.despawn_delay == 0 {
            m.removed = true;
        }
    }
}

/// `notifyTrade` and its `rewardTradeXp`: the offer sold once more; an experience orb of
/// 3 to 6 if the offer gives one (traders earn no experience themselves). Returns the
/// orb's value.
pub fn notify_trade(m: &mut Mob, cx: &mut Cx, index: usize) -> Option<i32> {
    let interval = m.b.ambient_sound_interval(m);
    let o = villager::st(m).offers.as_mut().and_then(|o| o.get_mut(index))?;
    o.uses += 1;
    let reward = o.reward_exp;
    m.ambient_sound_time = -interval;
    let pop = 3 + m.rng.int(4);
    // As for villagers, Bedrock players hear it agree (Java clients play the "yes" of the
    // trading screen themselves).
    combat::mob_sound(m, cx, "", "haggle.yes", 1.0, 1.0);
    reward.then_some(pop)
}

/// The potion of invisibility it drinks at dusk.
fn invisibility_potion() -> ItemStack {
    let mut s = ItemStack::new(item_id("potion").unwrap_or(0), 1);
    s.set_component("potion_contents", Tag::String("minecraft:invisibility".into()));
    s
}

fn milk() -> ItemStack {
    ItemStack::new(item_id("milk_bucket").unwrap_or(0), 1)
}

/// `UseItemGoal`: when a test holds, take an item in the main hand and use it up; when
/// done, the hand is empty and a sound plays.
#[derive(Clone)]
struct UseItem {
    item: fn() -> ItemStack,
    sound: (&'static str, &'static str),
    when: fn(&Mob, &Cx) -> bool,
}

impl Goal for UseItem {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        (self.when)(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.is_using_item()
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_item(slot::MAINHAND, (self.item)());
        m.start_using_item(slot::MAINHAND);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.set_item(slot::MAINHAND, ItemStack::EMPTY);
        let pitch = m.rng.float() * 0.2 + 0.9;
        combat::mob_sound(m, cx, self.sound.0, self.sound.1, 1.0, pitch);
    }
    goal_any!();
}

/// `TradeWithPlayerGoal`: stand still while a player trades with it, standing on the
/// ground out of the water, not just hurt, with the player within 4 blocks; when that
/// ends, so does the trade.
#[derive(Clone)]
struct TradeWithPlayer;

impl Goal for TradeWithPlayer {
    fn flags(&self) -> u8 {
        flag::JUMP | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !m.alive() || m.in_water() || !m.on_ground || m.hurt_time > 0 {
            return false;
        }
        let Some(p) = villager::trading(m).and_then(|p| cx.scene.get(p)) else { return false };
        m.dist_sqr(p.pos) <= 16.0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        nav_of(m).stop();
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        villager::st(m).trading = None;
        villager::sync_trade(m);
    }
    goal_any!();
}

/// `LookAtTradingPlayerGoal`: watch the player it trades with (a `LookAtPlayerGoal` of 8
/// blocks that always picks that player).
#[derive(Clone, Default)]
struct LookAtTradingPlayer {
    look_at: Option<i32>,
    look_time: i32,
}

impl Goal for LookAtTradingPlayer {
    fn flags(&self) -> u8 {
        flag::LOOK
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        self.look_at = villager::trading(m);
        self.look_at.is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some(t) = self.look_at.and_then(|id| cx.scene.get(id)) else { return false };
        t.alive() && m.dist_sqr(t.pos) <= 64.0 && self.look_time > 0
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.look_time = adjusted(self, 40 + m.rng.int(40));
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.look_at = None;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = self.look_at.and_then(|id| cx.scene.get(id)) else { return };
        if t.alive() {
            look_at(m, [t.pos[0], t.eye()[1], t.pos[2]]);
            self.look_time -= 1;
        }
    }
    goal_any!();
}

/// `InteractGoal`: a `LookAtPlayerGoal` that also holds the mob still while it looks.
#[derive(Clone)]
struct InteractGoal(LookAtPlayer);

impl Goal for InteractGoal {
    fn flags(&self) -> u8 {
        flag::LOOK | flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_use(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.0.can_continue(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.start(m, cx)
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.stop(m, cx)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.0.tick(m, cx)
    }
    goal_any!();
}

/// `BlockPos.closerToCenterThan`, negated: `p` is `d` or more from the block's centre.
fn too_far(m: &Mob, p: [i32; 3], d: f64) -> bool {
    let c = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
    m.dist_sqr(c) >= d * d
}

/// `WanderingTrader.WanderToPositionGoal`: walk to the wander target, ten blocks at a time
/// in a straight line while it is farther than that. Stopping for anything forgets the
/// target (vanilla does too).
#[derive(Clone)]
struct WanderToPosition {
    stop_distance: f64,
    speed: f64,
}

impl Goal for WanderToPosition {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        wander_target(m).is_some_and(|p| too_far(m, p, self.stop_distance))
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        set_wander_target(m, None);
        nav_of(m).stop();
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = wander_target(m) else { return };
        if !nav_of(m).done() {
            return;
        }
        let to = if too_far(m, p, 10.0) {
            let d = [p[0] as f64 - m.pos[0], p[1] as f64 - m.pos[1], p[2] as f64 - m.pos[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let n = if len < 1.0e-5 { [0.0; 3] } else { [d[0] / len, d[1] / len, d[2] / len] };
            [m.pos[0] + n[0] * 10.0, m.pos[1] + n[1] * 10.0, m.pos[2] + n[2] * 10.0]
        } else {
            [p[0] as f64, p[1] as f64, p[2] as f64]
        };
        let speed = self.speed;
        nav(m, |n, m| n.move_to(m, cx, to, speed));
    }
    goal_any!();
}

/// `MoveTowardsRestrictionGoal`: back towards its home when it strays outside it.
#[derive(Clone)]
struct MoveTowardsRestriction {
    speed: f64,
    wanted: [f64; 3],
}

impl Goal for MoveTowardsRestriction {
    fn flags(&self) -> u8 {
        flag::MOVE
    }
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let Some((home, _)) = m.home else { return false };
        if m.within_home(m.block_pos()) {
            return false;
        }
        let to = [home[0] as f64 + 0.5, home[1] as f64, home[2] as f64 + 0.5];
        match pos::default_towards(m, cx, 16, 7, to, std::f64::consts::FRAC_PI_2) {
            Some(p) => {
                self.wanted = p;
                true
            }
            None => false,
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        !nav_of(m).done()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let (to, speed) = (self.wanted, self.speed);
        nav(m, |n, m| n.move_to(m, cx, to, speed));
    }
    goal_any!();
}

/// What it runs from (`AvoidEntityGoal` by class: `Zombie` takes in every zombie kind).
fn zombie(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    types::get(e.ty).is_a(base::ZOMBIE)
}
fn evoker(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::EVOKER
}
fn vindicator(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::VINDICATOR
}
fn vex(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::VEX
}
fn pillager(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::PILLAGER
}
fn illusioner(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::ILLUSIONER
}
fn zoglin(_m: &Mob, _cx: &Cx, e: &Ent) -> bool {
    e.ty == ty::ZOGLIN
}

pub struct WanderingTrader;
pub static WANDERING_TRADER: WanderingTrader = WanderingTrader;

impl Behavior for WanderingTrader {
    fn create(&self, m: &mut Mob) {
        villager::st(m);
    }
    /// (One of a plugin's own may get new goods, which the game's never does.)
    fn tick(&self, m: &mut Mob, cx: &mut Cx) {
        villager::resupply_own(m, cx);
    }
    /// `registerGoals`.
    fn goals(&self, m: &mut Mob) {
        use super::super::blocks::PathType;
        m.ai.set_malus(PathType::FireInNeighbor, 16.0);
        m.ai.set_malus(PathType::Fire, -1.0);
        let float = Float::new(m);
        m.ai.goals.add(0, float);
        m.ai.goals.add(
            0,
            UseItem {
                item: invisibility_potion,
                sound: ("entity.wandering_trader.disappeared", "disappeared"),
                when: |m, cx| cx.is_dark_outside() && !m.invisible(),
            },
        );
        m.ai.goals
            .add(0, UseItem { item: milk, sound: ("entity.wandering_trader.reappeared", "reappeared"), when: |m, cx| cx.is_bright_outside() && m.invisible() });
        m.ai.goals.add(1, TradeWithPlayer);
        m.ai.goals.add(1, AvoidEntity::new(zombie, 8.0, 0.5, 0.5).only(Kinds::Is(base::ZOMBIE)));
        m.ai.goals.add(1, AvoidEntity::new(evoker, 12.0, 0.5, 0.5).only(Kinds::One(ty::EVOKER)));
        m.ai.goals.add(1, AvoidEntity::new(vindicator, 8.0, 0.5, 0.5).only(Kinds::One(ty::VINDICATOR)));
        m.ai.goals.add(1, AvoidEntity::new(vex, 8.0, 0.5, 0.5).only(Kinds::One(ty::VEX)));
        m.ai.goals.add(1, AvoidEntity::new(pillager, 15.0, 0.5, 0.5).only(Kinds::One(ty::PILLAGER)));
        m.ai.goals.add(1, AvoidEntity::new(illusioner, 12.0, 0.5, 0.5).only(Kinds::One(ty::ILLUSIONER)));
        m.ai.goals.add(1, AvoidEntity::new(zoglin, 10.0, 0.5, 0.5).only(Kinds::One(ty::ZOGLIN)));
        m.ai.goals.add(1, Panic::new(0.5));
        m.ai.goals.add(1, LookAtTradingPlayer::default());
        m.ai.goals.add(2, WanderToPosition { stop_distance: 2.0, speed: 0.35 });
        m.ai.goals.add(4, MoveTowardsRestriction { speed: 0.35, wanted: [0.0; 3] });
        m.ai.goals.add(8, RandomStroll::avoiding_water(0.35));
        m.ai.goals.add(9, InteractGoal(LookAtPlayer::players(3.0).probability(1.0)));
        m.ai.goals.add(10, LookAtPlayer::new(LookTarget::Base(base::MOB), 8.0));
    }
    /// `AbstractVillager.finalizeSpawn`: never a baby.
    fn finalize_spawn(&self, m: &mut Mob, cx: &mut Cx, group: &mut Group) {
        if !group.started {
            *group = Group::ageable(false, 0.05);
        }
        spawn::finalize_base(m, cx, group);
    }
    /// `mobInteract`: its trading screen (a stat for talking to it with the main hand;
    /// no head shaking when it has nothing to sell, and nothing for babies, which only
    /// commands make).
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, hand: u8, _item: &ItemStack) -> Interact {
        if !m.alive() || villager::trading(m).is_some() || m.is_baby() {
            return Interact::Pass;
        }
        cx.push(Action::StartTrading { villager: m.id, player: player.id, main_hand: hand == 0 });
        Interact::Success
    }
    /// `getBreedOffspring`: none, not even out of an egg (a click with one begins to trade).
    fn offspring(&self, _a: &mut Mob, _b: Option<&Mob>, _cx: &mut Cx) -> Option<Mob> {
        None
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if villager::trading(m).is_some() { ("entity.wandering_trader.trade", "haggle") } else { ("entity.wandering_trader.ambient", "ambient") }
    }
    /// `getConsumeSoundOverride`: milk and potions in its own voice.
    fn consume_sound(&self, _m: &Mob, item: &ItemStack) -> Option<(&'static str, &'static str)> {
        if item_id("milk_bucket") == Some(item.id) {
            Some(("entity.wandering_trader.drink_milk", "drink.milk"))
        } else {
            Some(("entity.wandering_trader.drink_potion", "drink"))
        }
    }
    /// `aiStep`, after the rest: the despawn countdown.
    fn ai_step(&self, m: &mut Mob, _cx: &mut Cx) {
        maybe_despawn(m);
    }
    /// `AbstractVillager.die`: no more trading.
    fn on_death(&self, m: &mut Mob, _cx: &mut Cx, _d: &Damage) {
        villager::st(m).trading = None;
        villager::sync_trade(m);
    }
    /// Traders stay however far players go (they leave by their despawn delay instead).
    fn remove_when_far_away(&self, _m: &Mob, _dist_sqr: f64) -> bool {
        false
    }
    fn save(&self, m: &Mob, c: &mut Compound) {
        let Some(s) = villager::state(m) else { return };
        if let Some(o) = &s.offers {
            c.insert("Offers", Tag::Compound(crate::game::trade::offers_to_nbt(o)));
        }
        c.insert("Inventory", Tag::List(10, s.inventory.iter().filter(|i| !i.is_empty()).map(|i| Tag::Compound(i.to_nbt())).collect()));
        c.insert("DespawnDelay", Tag::Int(s.despawn_delay));
        if let Some(p) = s.wander_target {
            c.insert("wander_target", Tag::IntArray(p.to_vec()));
        }
    }
    /// `readAdditionalSaveData`: no babies (`setAge(max(0, age))`).
    fn load(&self, m: &mut Mob, c: &Compound) {
        let s = villager::st(m);
        if let Some(o) = c.get("Offers") {
            villager::set_offers_tag(s, o);
        }
        if let Some(list) = c.list("Inventory") {
            villager::fill(&mut s.inventory, list);
        }
        s.despawn_delay = c.int("DespawnDelay").unwrap_or(0) as i32;
        s.wander_target = c.ints("wander_target");
        if m.baby_age < 0 {
            m.set_baby_age(0);
        }
    }
}
