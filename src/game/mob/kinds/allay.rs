//! Allays (vanilla `Allay`, `AllayAi`): given an item, an allay likes the player who gave it,
//! collects more of the same and throws it to them, or to a note block it heard in the last
//! half minute. It dances to a jukebox, and an amethyst shard then makes two of it.

use super::super::brain::{self, Activity, Brain, Mem, Status, Tracker, Val, WalkTarget, animal, sense, tasks};
use super::super::nav::{MoveKind, NavKind};
use super::super::scene::Ent;
use super::super::types_gen::meta;
use super::super::{Action, Cx, Damage, Mob, SpawnReason, Spawned, combat, motion, slot};
use super::animal::{ItemTag, use_item};
use super::{Behavior, Interact, Kind, tame};
use crate::game::ItemStack;
use crate::game::gameevent::GameEvent;
use crate::game::sim::arm::Motion;
use crate::game::vibration::{Data, Heard, User};
use crate::nbt::{Compound, Tag};

pub struct Allay;
pub static ALLAY: Allay = Allay;

/// `TIME_TO_FORGET_NOTEBLOCK`, `ITEM_PICKUP_COOLDOWN_DURATION`, `DUPLICATION_COOLDOWN_TICKS`.
const NOTE_BLOCK_TIME: i32 = 600;
const PICKUP_COOLDOWN: i32 = 60;
const DUPLICATION_COOLDOWN: i64 = 6000;
/// `MAX_NOTEBLOCK_DISTANCE`, in chessboard steps.
const NOTE_BLOCK_RANGE: i32 = 1024;
/// How far a jukebox is heard.
const MUSIC_RANGE: f64 = 10.0;
const THROW_VELOCITY: [f64; 3] = [0.2_f32 as f64, 0.3_f32 as f64, 0.2_f32 as f64];
const THROW_PITCHES: [f32; 16] = [0.5625, 0.625, 0.75, 0.9375, 1.0, 1.0, 1.125, 1.25, 1.5, 1.875, 2.0, 2.25, 2.5, 3.0, 3.75, 4.0];

static DUPLICATES: ItemTag = ItemTag::new("duplicates_allays");

/// What an allay keeps besides its hand.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// `SimpleContainer(1)`: what it has collected.
    pub inventory: ItemStack,
    /// The jukebox it dances to.
    pub jukebox: Option<[i32; 3]>,
    pub duplication_cooldown: i64,
}

fn state(m: &Mob) -> Option<&State> {
    if let Kind::Allay(s) = &m.kind { Some(s) } else { None }
}

fn st(m: &mut Mob) -> &mut State {
    if !matches!(m.kind, Kind::Allay(_)) {
        m.kind = Kind::Allay(Default::default());
    }
    let Kind::Allay(s) = &mut m.kind else { unreachable!() };
    s
}

/// The items it has collected.
#[cfg(test)]
pub fn collected(m: &Mob) -> ItemStack {
    state(m).map_or(ItemStack::EMPTY, |s| s.inventory.clone())
}

pub fn hand(m: &Mob) -> &ItemStack {
    &m.equipment[slot::MAINHAND]
}

pub fn dancing(m: &Mob) -> bool {
    m.data.bool(meta::ALLAY_DANCING)
}

/// `setDancing`.
fn set_dancing(m: &mut Mob, on: bool) {
    if !m.no_ai && !(on && m.ai.mind.has(Mem::IsPanicking)) {
        m.data.set_bool(meta::ALLAY_DANCING, on);
    }
}

fn set_cooldown(m: &mut Mob, ticks: i64) {
    st(m).duplication_cooldown = ticks;
    m.data.set_bool(meta::ALLAY_CAN_DUPLICATE, ticks == 0);
}

/// Whether a click with this item makes two of it.
pub fn duplicates(m: &Mob, item: &ItemStack) -> bool {
    dancing(m) && !item.is_empty() && DUPLICATES.has(item.id) && m.data.bool(meta::ALLAY_CAN_DUPLICATE)
}

fn likes(m: &Mob, player: &Ent) -> bool {
    player.player && m.ai.mind.uuid(Mem::LikedPlayer) == Some(player.uuid)
}

/// `allayConsidersItemEqual`: the same item, and for potions the same potion.
fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.id == b.id && a.component("potion_contents") == b.component("potion_contents")
}

// ----- AllayAi -----

/// `getLikedPlayer`: within 64 blocks and not a spectator.
fn liked_player<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
    tasks::living_by_uuid_memory(m, cx, Mem::LikedPlayer).filter(|p| p.player && !p.has(Ent::SPECTATOR) && m.dist_sqr(p.pos) < 64.0 * 64.0)
}

/// `GlobalPos.isCloseEnough`.
fn close_enough(m: &Mob, cx: &Cx, mem: Mem) -> Option<[i32; 3]> {
    let (dim, at) = m.ai.mind.global(mem)?;
    let p = m.block_pos();
    (dim == cx.dim.name && (0..3).all(|i| (at[i] - p[i]).abs() <= NOTE_BLOCK_RANGE)).then_some(at)
}

/// `getItemDepositPosition`: above the note block it heard, else the player it likes.
fn deposit(m: &mut Mob, cx: &Cx) -> Option<Tracker> {
    if m.ai.mind.has(Mem::LikedNoteblock) {
        if let Some([x, y, z]) = close_enough(m, cx, Mem::LikedNoteblock)
            && crate::data::blocks::registry().block_of(cx.view.block(x, y, z)).name == "note_block"
            && m.ai.mind.has(Mem::LikedNoteblockCooldownTicks)
        {
            return Some(Tracker::block([x, y + 1, z]));
        }
        m.ai.mind.erase(Mem::LikedNoteblock);
    }
    liked_player(m, cx).map(|p| Tracker::entity(p, true))
}

fn has_items(m: &Mob) -> bool {
    state(m).is_some_and(|s| !s.inventory.is_empty())
}

/// `GoAndGiveItemsToTarget`: fly to whoever gets the items and throw them one by one.
#[derive(Clone)]
struct GiveItems;

impl brain::Run for GiveItems {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Status::Registered), (Mem::WalkTarget, Status::Registered), (Mem::ItemPickupCooldownTicks, Status::Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (20, 20)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        has_items(m) && deposit(m, cx).is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.can_start(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(t) = deposit(m, cx) {
            tasks::set_walk_and_look(m, t, 2.25, 3);
        }
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(at) = deposit(m, cx).map(|t| t.pos(cx)) else { return };
        let e = m.eye();
        let d = [at[0] - e[0], at[1] - e[1], at[2] - e[2]];
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 9.0 {
            throw_one(m, cx, at);
            m.ai.mind.set(Mem::ItemPickupCooldownTicks, Val::Int(PICKUP_COOLDOWN));
        }
    }
}

/// `throwItem`.
fn throw_one(m: &mut Mob, cx: &mut Cx, target: [f64; 3]) {
    let s = &mut st(m).inventory;
    if s.is_empty() {
        return;
    }
    let one = s.with_count(1);
    s.shrink(1);
    tasks::throw_item_with(m, cx, one.clone(), [target[0], target[1] + 1.0, target[2]], THROW_VELOCITY, 0.2_f32 as f64);
    if let Some(p) = liked_player(m, cx) {
        let at = [target[0].floor() as i32, target[1].floor() as i32 - 1, target[2].floor() as i32];
        cx.push(Action::AllayDrop { player: p.id, pos: at, stack: one });
    }
    if cx.tick % 7 == 0 && m.rng.double() < 0.9 {
        let pitch = THROW_PITCHES[m.rng.int(THROW_PITCHES.len() as i32) as usize];
        combat::sound_along(m, cx, "entity.allay.item_thrown", "item_thrown", 1.0, pitch);
    }
}

/// `StayCloseToTarget`: come back within four blocks once 16 away, unless an item waits.
fn stay_close() -> Box<dyn brain::Task> {
    brain::one_shot(&[(Mem::LookTarget, Status::Registered), (Mem::WalkTarget, Status::Registered)], |m, cx| {
        let Some(t) = deposit(m, cx) else { return false };
        if m.ai.mind.has(Mem::NearestVisibleWantedItem) || m.dist_sqr(t.pos(cx)) < 256.0 {
            return false;
        }
        m.ai.mind.set(Mem::LookTarget, Val::Look(t));
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(t, 2.25, 4)));
        true
    })
}

fn make_brain(m: &mut Mob) {
    let mut b = Brain::new();
    b.memories(&[Mem::LikedPlayer, Mem::LikedNoteblock, Mem::LikedNoteblockCooldownTicks]);
    b.sensor(sense::NearestLiving).sensor(sense::Players).sensor(sense::HurtBy).sensor(sense::NearestItems);
    b.activity(
        Activity::Core,
        0,
        vec![
            animal::swim(0.8),
            animal::AnimalPanic::new(2.5).task(),
            tasks::look_at_target_sink(45, 90),
            tasks::move_to_target_sink(),
            animal::count_down(Mem::LikedNoteblockCooldownTicks),
            animal::count_down(Mem::ItemPickupCooldownTicks),
        ],
    );
    b.activity(
        Activity::Idle,
        0,
        vec![
            tasks::go_to_wanted_item(|_| true, 1.75, true, 32),
            brain::timed(GiveItems),
            stay_close(),
            tasks::look_at_entity_sometimes(6.0, (30, 60)),
            brain::run_one(vec![(animal::random_flight(1.0), 2), (tasks::walk_to_look_target_if(|_| true, |_| 1.0, 3), 2), (brain::do_nothing(30, 60), 1)]),
        ],
    );
    b.install(m);
}

impl Behavior for Allay {
    fn create(&self, m: &mut Mob) {
        st(m);
        m.data.set_bool(meta::ALLAY_CAN_DUPLICATE, true);
        m.ai.mover.kind = MoveKind::Flying { max_turn: 20, hovers: true };
    }
    fn goals(&self, m: &mut Mob) {
        m.ai.nav.can_float = true;
        m.ai.nav.required_len = 48.0;
        make_brain(m);
    }
    fn nav_kind(&self, _m: &Mob) -> NavKind {
        NavKind::Fly
    }
    fn custom_ai(&self, m: &mut Mob, cx: &mut Cx) {
        brain::tick(m, cx);
        m.ai.mind.set_activity_to_first_valid(&[Activity::Idle]);
    }
    fn ai_step(&self, m: &mut Mob, cx: &mut Cx) {
        if m.alive() && m.age % 10 == 0 {
            tame::heal_naturally(m, 1.0);
        }
        // `shouldStopDancing`.
        if dancing(m) && m.age % 20 == 0 {
            let plays = state(m).and_then(|s| s.jukebox).is_some_and(|[x, y, z]| {
                tasks::closer_to_center([x, y, z], m.pos, MUSIC_RANGE) && crate::data::blocks::registry().block_of(cx.view.block(x, y, z)).name == "jukebox"
            });
            if !plays {
                set_dancing(m, false);
                st(m).jukebox = None;
            }
        }
        let left = st(m).duplication_cooldown;
        if left > 0 {
            set_cooldown(m, left - 1);
        }
    }
    fn tick(&self, m: &mut Mob, _cx: &mut Cx) {
        if m.ai.mind.has(Mem::IsPanicking) && dancing(m) {
            set_dancing(m, false);
        }
    }
    fn travel(&self, m: &mut Mob, cx: &mut Cx, input: [f64; 3]) -> bool {
        let speed = m.speed;
        motion::travel_flying(m, cx, input, 0.02, speed);
        true
    }
    fn is_flapping(&self, m: &Mob) -> bool {
        !m.on_ground
    }
    fn causes_fall_damage(&self, _m: &Mob) -> bool {
        false
    }
    fn omnidirectional_air_mover(&self, _m: &Mob) -> bool {
        true
    }
    fn remove_when_far_away(&self, _m: &Mob, _d: f64) -> bool {
        false
    }
    /// The player it likes cannot hurt it.
    fn hurt_server(&self, m: &mut Mob, cx: &mut Cx, d: Damage, _amount: f32) -> Option<bool> {
        d.attacker.and_then(|id| cx.scene.get(id)).is_some_and(|p| likes(m, p)).then_some(false)
    }
    fn ambient_sound(&self, m: &mut Mob) -> (&'static str, &'static str) {
        if hand(m).is_empty() { ("entity.allay.ambient_without_item", "ambient") } else { ("entity.allay.ambient_with_item", "ambient.tame") }
    }
    fn sound_volume(&self, _m: &Mob) -> f32 {
        0.4
    }

    // ----- items -----
    fn equipment_changed(&self, m: &mut Mob, _cx: &mut Cx) {
        let holds = !hand(m).is_empty();
        m.data.set_dressed(holds);
    }
    fn can_pick_up_loot(&self, m: &Mob) -> bool {
        !m.ai.mind.has(Mem::ItemPickupCooldownTicks) && !hand(m).is_empty()
    }
    fn pickup_reach(&self, _m: &Mob) -> [f64; 3] {
        [1.0; 3]
    }
    fn wants_to_pick_up(&self, m: &Mob, cx: &Cx, item: &ItemStack) -> bool {
        let room = |s: &ItemStack| s.is_empty() || (s.stacks_with(item) && s.count < s.max_stack());
        !hand(m).is_empty() && cx.mob_griefing && state(m).is_none_or(|s| room(&s.inventory)) && same_item(hand(m), item)
    }
    fn pick_up_item(&self, m: &mut Mob, _cx: &mut Cx, stack: &mut ItemStack) {
        let s = &mut st(m).inventory;
        if s.is_empty() {
            // (`SimpleContainer.setItem` cuts a stack that is too big.)
            *s = std::mem::take(stack);
            s.count = s.count.min(s.max_stack());
        } else if s.stacks_with(stack) {
            let moved = stack.count.min(s.max_stack().saturating_sub(s.count));
            s.count += moved;
            stack.shrink(moved);
        }
    }
    fn interact(&self, m: &mut Mob, cx: &mut Cx, player: &Ent, offhand: u8, item: &ItemStack) -> Interact {
        let sound =
            |m: &Mob, cx: &mut Cx, java, bedrock| {
                cx.push(Action::SoundFrom { id: m.id, java, bedrock, pos: m.pos, volume: 2.0, pitch: 1.0, source: 6, mob: Some((m.ty, false)), except: Some(player.id) })
            };
        if duplicates(m, item) {
            let mut twin = Mob::new(m.ty, 0, m.pos, SpawnReason::Breeding);
            twin.persistent = true;
            set_cooldown(&mut twin, DUPLICATION_COOLDOWN);
            set_cooldown(m, DUPLICATION_COOLDOWN);
            cx.push(Action::Spawn(Spawned(Box::new(twin))));
            cx.push(Action::EntityEvent { id: m.id, event: 18 });
            sound(m, cx, "block.amethyst_block.chime", "chime.amethyst_block");
            return Interact::Consume(use_item(item, player));
        }
        if hand(m).is_empty() && !item.is_empty() {
            m.set_item(slot::MAINHAND, item.with_count(1));
            sound(m, cx, "entity.allay.item_given", "item_given");
            m.ai.mind.set(Mem::LikedPlayer, Val::Uuid(player.uuid));
            return Interact::Consume(use_item(item, player));
        }
        if !hand(m).is_empty() && offhand == 0 && item.is_empty() {
            let held = hand(m).clone();
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
            sound(m, cx, "entity.allay.item_taken", "item_taken");
            cx.push(Action::Swing { id: m.id, offhand: false, motion: Motion::interact(&held) });
            let rest = std::mem::take(&mut st(m).inventory);
            tasks::throw_item(m, cx, rest, m.pos);
            m.ai.mind.erase(Mem::LikedPlayer);
            return Interact::Give(held);
        }
        Interact::Pass
    }
    /// `dropEquipment`: what it collected, and what it was given.
    fn drop_belongings(&self, m: &mut Mob, cx: &mut Cx) {
        let rest = std::mem::take(&mut st(m).inventory);
        combat::drop_item(m, cx, rest);
        let held = hand(m).clone();
        if !held.is_empty() && !crate::game::enchant_fx::prevents_drop(&held) {
            combat::drop_item(m, cx, held);
            m.set_item(slot::MAINHAND, ItemStack::EMPTY);
        }
    }

    // ----- what it hears -----
    fn vibration_user(&self) -> Option<User> {
        Some(User::Allay)
    }
    /// Only the note block it likes, while it likes one.
    fn can_receive_vibration(&self, m: &Mob, heard: &Heard) -> bool {
        !m.no_ai && m.ai.mind.global(Mem::LikedNoteblock).is_none_or(|(_, at)| at == heard.pos)
    }
    /// `hearNoteblock`.
    fn on_vibration(&self, m: &mut Mob, cx: &mut Cx, pos: [i32; 3], event: GameEvent, _source: Option<i32>, _owner: Option<i32>, _distance: f32) {
        if event != GameEvent::NoteBlockPlay {
            return;
        }
        let known = m.ai.mind.global(Mem::LikedNoteblock).map(|(dim, at)| dim == cx.dim.name && at == pos);
        if known.is_none() {
            m.ai.mind.set(Mem::LikedNoteblock, Val::Global(cx.dim.name.into(), pos));
        }
        if known != Some(false) {
            m.ai.mind.set(Mem::LikedNoteblockCooldownTicks, Val::Int(NOTE_BLOCK_TIME));
        }
    }
    /// `setJukeboxPlaying`.
    fn on_jukebox(&self, m: &mut Mob, pos: [i32; 3], playing: bool) {
        if playing {
            if !dancing(m) {
                st(m).jukebox = Some(pos);
                set_dancing(m, true);
            }
        } else if state(m).and_then(|s| s.jukebox).is_none_or(|p| p == pos) {
            st(m).jukebox = None;
            set_dancing(m, false);
        }
    }

    fn save(&self, m: &Mob, c: &mut Compound) {
        let s = state(m);
        let items = s.map(|s| &s.inventory).filter(|i| !i.is_empty()).map(|i| Tag::Compound(i.to_nbt()));
        c.insert("Inventory", Tag::List(10, items.into_iter().collect()));
        c.insert("listener", Tag::Compound(m.vibration.as_deref().cloned().unwrap_or_default().save()));
        c.insert("DuplicationCooldown", Tag::Long(s.map_or(0, |s| s.duplication_cooldown)));
    }
    fn load(&self, m: &mut Mob, c: &Compound) {
        super::villager::fill(std::slice::from_mut(&mut st(m).inventory), c.list("Inventory").unwrap_or(&[]));
        m.vibration = Some(Box::new(Data::load(c.get("listener"))));
        set_cooldown(m, c.int("DuplicationCooldown").unwrap_or(0) as i32 as i64);
    }
}
