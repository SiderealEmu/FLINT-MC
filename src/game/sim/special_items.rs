//! Goat horns, compasses on lodestones, the debug stick, the knowledge book, and what
//! adventure players may do with an item (`can_break`, `can_place_on`).

use super::gameevent::GameCtx;
use super::update::{P, fl};
use super::*;
use crate::data::items;
use crate::game::blockfx::Fx;
use crate::game::blockfx::tables::horn_of;
use crate::game::{kind, predicate, recipe, stats};
use crate::nbt::{Compound, Tag};
use crate::text::Text;

fn strip(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// `LodestoneTracker.target`: the dimension's name and the block.
pub(crate) fn lodestone_target(stack: &ItemStack) -> Option<(&str, P)> {
    let t = stack.component("lodestone_tracker")?.as_compound()?.compound("target")?;
    let Some(Tag::IntArray(p)) = t.get("pos") else { return None };
    Some((t.str("dimension")?, p.as_slice().try_into().ok()?))
}

/// The predicates of `can_break` or `can_place_on`: one, or a list of them.
pub(crate) fn block_predicates(stack: &ItemStack, component: &str) -> Vec<predicate::BlockPred> {
    preds_of(stack.component(component))
}

/// The same from the component's value.
pub(super) fn preds_of(t: Option<&Tag>) -> Vec<predicate::BlockPred> {
    let list = match t {
        Some(Tag::List(_, l)) => l.iter().collect(),
        Some(t) => vec![t],
        None => return Vec::new(),
    };
    list.into_iter().filter_map(|t| predicate::block_pred(t.as_compound()?).ok()).collect()
}

impl Sim {
    /// `InstrumentItem.use`. False when the item in that hand is no horn.
    pub(super) fn horn_use(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.info().name != "goat_horn" {
            return false;
        }
        let (item, held) = (stack.id, stack.clone());
        let Some(horn) = horn_of(stack).filter(|_| !self.on_cooldown(id, stack)) else { return true };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        self.start_using(id, hand);
        // The player's own Java client plays it itself.
        self.sound_from(Some(id), id, pos, horn.sound, horn.range / 16.0, 1.0, 2);
        let mouth = [pos[0], pos[1] + 1.52, pos[2]];
        let told = match horn.bedrock {
            Some(name) => Event::PlayerSound { id, pos: mouth, name, extra: -1 },
            None => Event::Fx(Fx::Call { sound: horn.sound, pos: mouth, range: horn.range }),
        };
        self.broadcast_near(pos, horn.range as f64, told);
        self.game_event(GameEvent::InstrumentPlay, pos, GameCtx::by(id));
        if horn.wear > 0 {
            if let Some(p) = self.players.get_mut(&id) {
                let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
                wear_item(p, slot, horn.wear);
            }
        }
        if horn.ticks > 0 {
            self.start_cooldown(id, &held, horn.ticks);
        }
        self.award_item_stat(id, stats::USED, item, 1);
        true
    }

    /// A horn held up its full time (`LivingEntity.completeUsingItem`).
    pub(super) fn horn_tick(&mut self, id: i32, used: u64) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(u) = p.using.as_ref() else { return };
        let held = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if horn_of(held).is_none_or(|horn| used >= horn.ticks as u64) {
            self.use_ran_out(id);
            self.stop_using(id);
        }
    }

    /// `ServerPlayer.completeUsingItem`: a Java client is told that what it holds up has been
    /// in use for as long as it can be.
    pub(super) fn use_ran_out(&self, id: i32) {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Java) else { return };
        let Some(u) = p.using.as_ref() else { return };
        let stack = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        p.send(Event::Fx(Fx::UseRanOut { stack: Box::new(stack.clone()) }));
    }

    /// A horn lowered, at its end or before: Bedrock clients are told the use is over.
    pub(super) fn horn_ends(&self, id: i32, u: &Using) {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock && items::item(u.item).name == "goat_horn") else { return };
        let stack = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        p.send(Event::Fx(Fx::UseRanOut { stack: Box::new(stack.clone()) }));
    }

    /// `CompassItem.useOn`: a compass on a lodestone points to it from then on. False when
    /// the click was something else.
    pub(super) fn compass_use_on(&mut self, id: i32, slot: usize, pos: P, clicked: u16) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let stack = p.inv.slots[slot].clone();
        if stack.info().name != "compass" || registry().block_of(clicked).name != "lodestone" {
            return false;
        }
        let mut target = Compound::new();
        target.insert("dimension", Tag::String(self.world.dim().key().into()));
        target.insert("pos", Tag::IntArray(pos.to_vec()));
        let mut tracker = Compound::new();
        tracker.insert("target", Tag::Compound(target));
        let mut bound = stack.clone();
        bound.count = 1;
        bound.set_component("lodestone_tracker", Tag::Compound(tracker));
        if p.gamemode != 1 && stack.count == 1 {
            p.inv.set(slot, bound);
        } else {
            if p.gamemode != 1 {
                let mut left = stack.clone();
                left.shrink(1);
                p.inv.set(slot, left);
            }
            self.give_or_drop(id, bound, false);
        }
        let at = pos.map(|c| c as f64 + 0.5);
        self.broadcast_near(at, 16.0, Event::Sound { java: "item.lodestone_compass.lock", bedrock: "lodestone_compass.link_compass_to_lodestone", pos: at, volume: 1.0, pitch: 1.0 });
        self.award_item_stat(id, stats::USED, stack.id, 1);
        self.adv_used_on_block(pos, &stack);
        self.swing(id);
        true
    }

    /// `CompassItem.inventoryTick`: a compass whose lodestone is gone forgets it.
    pub(super) fn compass_tick(&mut self, id: i32) {
        static COMPASS: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
        let compass = *COMPASS.get_or_init(|| items::item_id("compass").unwrap());
        let Some(p) = self.players.get(&id) else { return };
        let dim = self.world.dim().key();
        let lost: Vec<usize> = p
            .inv
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.id == compass && s.components.is_some())
            .filter(|(_, s)| {
                let tracked = s.component("lodestone_tracker").and_then(Tag::as_compound).is_some_and(|c| c.int("tracked") != Some(0));
                tracked && lodestone_target(s).is_some_and(|(d, pos)| d == dim && !self.lodestone_at(pos))
            })
            .map(|(i, _)| i)
            .collect();
        for i in lost {
            let p = self.players.get_mut(&id).unwrap();
            let mut s = p.inv.slots[i].clone();
            s.set_component("lodestone_tracker", Tag::Compound(Compound::new()));
            p.inv.set(i, s);
        }
    }

    /// Whether a lodestone is there; one in a chunk that is not loaded is taken to be.
    fn lodestone_at(&self, p: P) -> bool {
        !self.world.is_loaded(ChunkPos::of_block(p[0], p[2])) || registry().block_of(self.bs(p)).name == "lodestone"
    }

    /// `DebugStickItem.handleInteraction`: a hit picks the next property of the block (`cycle`
    /// false), a use its next value; the other way round while sneaking. Operators in
    /// creative mode only.
    pub(super) fn debug_stick(&mut self, id: i32, slot: usize, pos: P, cycle: bool) {
        if !self.game_master(id) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let backward = p.env.sneaking;
        let state = self.world.get_block(pos[0], pos[1], pos[2]);
        let reg = registry();
        let block = reg.block_of(state);
        let key = format!("minecraft:{}", block.name);
        let say = |p: &player::Player, what: &str, args: Vec<Text>| {
            p.send(Event::Message { text: Arc::new(Text::tr(&format!("item.minecraft.debug_stick.{what}"), args)), overlay: true });
        };
        if block.props.is_empty() {
            return say(p, "empty", vec![Text::plain(key)]);
        }
        let mut stack = p.inv.slots[slot].clone();
        let mut picked = stack.component("debug_stick_state").and_then(Tag::as_compound).cloned().unwrap_or_default();
        let current = picked.str(&key).and_then(|n| block.props.iter().position(|q| q.name == n));
        let next = |n: usize, at: usize| if backward { (at + n - 1) % n } else { (at + 1) % n };
        if cycle {
            let q = &block.props[current.unwrap_or(0)];
            let at = kind::get(state, q.name).unwrap_or(0);
            let new = kind::set(state, q.name, next(q.values.len(), at));
            say(p, "update", vec![Text::plain(q.name), Text::plain(reg.prop(new, q.name).unwrap_or(""))]);
            self.set_block_flags(pos, new, fl::CLIENTS | fl::KNOWN_SHAPE);
        } else {
            // Without one picked yet: the first, or backwards the last.
            let n = block.props.len();
            let q = &block.props[current.map_or(if backward { n - 1 } else { 0 }, |at| next(n, at))];
            picked.insert(&key, Tag::String(q.name.into()));
            stack.set_component("debug_stick_state", Tag::Compound(picked));
            say(p, "select", vec![Text::plain(q.name), Text::plain(reg.prop(state, q.name).unwrap_or(""))]);
            p.inv.set(slot, stack);
        }
    }

    /// `KnowledgeBookItem.use`: teaches its recipes and is gone.
    pub(super) fn knowledge_book_use(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        if stack.info().name != "knowledge_book" {
            return false;
        }
        if p.gamemode != 1 {
            let mut left = stack.clone();
            left.shrink(1);
            p.inv.set(slot, left);
        }
        let Some(Tag::List(_, keys)) = stack.component("recipes") else { return true };
        let book = recipe::recipes();
        let mut list = Vec::new();
        for k in keys.iter().filter_map(Tag::as_str) {
            let Some(&r) = book.by_key.get(k).or_else(|| book.by_key.get(strip(k))) else {
                return true;
            };
            list.push(r);
        }
        if list.is_empty() {
            return true;
        }
        self.learn_recipes(id, &list);
        self.award_item_stat(id, stats::USED, stack.id, 1);
        self.swing(id);
        true
    }

    /// `Player.blockActionRestricted`: adventure players break only what the item in their
    /// hand names in `can_break`.
    pub(super) fn may_break(&self, id: i32, pos: P) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        p.gamemode < 2 || p.gamemode == 2 && self.named_block(p.inv.held(), "can_break", pos)
    }

    /// `Player.mayUseItemAt`: adventure players use an item on a block only if its
    /// `can_place_on` names the block.
    pub(super) fn may_use_on(&self, id: i32, stack: &ItemStack, clicked: P) -> bool {
        self.players.get(&id).is_some_and(|p| p.gamemode != 2) || self.named_block(stack, "can_place_on", clicked)
    }

    /// Whether TNT at `pos` lights for this player and item (`TntBlock.prime`): in adventure mode
    /// the item's `can_break` must name it.
    pub(super) fn may_light_tnt(&self, id: i32, stack: &ItemStack, pos: P) -> bool {
        self.players.get(&id).is_none_or(|p| p.gamemode != 2) || self.named_block(stack, "can_break", pos)
    }

    fn named_block(&self, stack: &ItemStack, component: &str, pos: P) -> bool {
        !stack.is_empty() && block_predicates(stack, component).iter().any(|b| self.block_pred_at(b, pos))
    }
}
