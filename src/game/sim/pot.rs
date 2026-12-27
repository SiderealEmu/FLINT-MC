//! Decorated pots (vanilla `DecoratedPotBlock` and `DecoratedPotBlockEntity`): a pot keeps
//! one stack of one kind of item. A click with an item that fits drops one in and the pot
//! wobbles; any other click makes it shake its head. Hoppers and `/item` reach the stack as
//! slot 0 of an ordinary container (container.rs keeps it under `item`), a comparator reads
//! how full the stack is, and a tool breaks the pot into its sherds.

use super::interact::Use;
use super::update::P;
use super::*;
use crate::game::blockfx::Fx;
use crate::nbt::{Compound, Tag};

/// `DecoratedPotBlock.playerWillDestroy`: a tool that breaks pots (and has no silk touch)
/// cracks the pot first, so it drops its sherds and sounds like one shattering.
pub(super) fn cracked_by(state: u16, tool: &ItemStack) -> u16 {
    let breaks = !tool.is_empty() && tool.in_tag("breaks_decorated_pots");
    if breaks && !tool.enchanted_with("prevents_decorated_pot_shattering") { kind::set_bool(state, "cracked", true) } else { state }
}

impl Sim {
    /// `useItemOn`, then `useWithoutItem` for the main hand.
    pub(super) fn pot_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        let Some(p) = self.players.get(&id) else { return Use::Pass };
        let held = p.inv.slots[slot].clone();
        let Some(c) = self.stored(pos) else { return Use::Pass };
        let inside = c.items[0].clone();
        if !held.is_empty() && (inside.is_empty() || inside.stacks_with(&held) && inside.count < inside.max_stack()) {
            let new = if inside.is_empty() { held.with_count(1) } else { inside.with_count(inside.count + 1) };
            let bend = new.count as f32 / new.max_stack() as f32;
            self.award_item_stat(id, crate::game::stats::USED, held.id, 1);
            self.consume_one(id, slot);
            if let Some(c) = self.containers.get_mut(&pos) {
                c.items[0] = new;
            }
            self.stored_changed(pos);
            self.pot_wobble(pos, state, true);
            let (at, pitch) = (pos.map(|c| c as f64 + 0.5), 0.7 + 0.5 * bend);
            self.sound_at(at, "block.decorated_pot.insert", "", 1.0, pitch);
            // Bedrock is told the pitch in thousandths, and of the dust in an event of its own.
            self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "block.decorated_pot.insert", extra: (pitch * 1000.0) as i32, state: 0, entity: "" });
            self.java_specks("minecraft:dust_plume", [at[0], pos[1] as f64 + 1.2, at[2]], 7, [0.0; 3], 0.0);
            self.bedrock_event_nbt(at, 64.0, 2040, || {
                let mut tag = Compound::new();
                for (k, v) in ["x", "y", "z"].into_iter().zip([at[0], pos[1] as f64 + 1.25, at[2]]) {
                    tag.insert(k, Tag::Float(v as f32));
                }
                tag
            });
            self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(Some(id), state));
            self.swing(id);
            return Use::Done;
        }
        if hand != 0 {
            return Use::Pass;
        }
        self.play(pos, "block.decorated_pot.insert_fail", "block.decorated_pot.insert_fail", 1.0, 1.0);
        self.pot_wobble(pos, state, false);
        self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(Some(id), state));
        self.swing(id);
        Use::Bare
    }

    /// The stack a pot holds (live or as saved), if any.
    pub(super) fn pot_item(&self, pos: P) -> Option<ItemStack> {
        let item = match self.containers.get(&pos) {
            Some(c) => c.items.first().cloned(),
            None => self.world.block_entity(pos[0], pos[1], pos[2]).and_then(|be| be.compound("item").map(ItemStack::from_nbt)),
        };
        item.filter(|s| !s.is_empty())
    }

    /// `DecoratedPotBlockEntity.wobble`: Java wobbles the pot on a block event (style 0 for
    /// an item taken, 1 for a refusal); Bedrock plays the animation named in the pot's
    /// block actor.
    fn pot_wobble(&mut self, pos: P, state: u16, good: bool) {
        let [x, y, z] = pos;
        let at = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        self.broadcast_near(at, 64.0, Event::BlockAction { x, y, z, action: 1, param: !good as u8, block: kind::block(state) });
        let animation = if good { 2 } else { 1 };
        let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
        be.insert("animation", Tag::Byte(animation));
        self.broadcast_near(at, 64.0, Event::Fx(Fx::BlockActor { pos, state, data: Arc::new(be) }));
        self.bx.pot_wobble = Some((pos, animation, self.tick));
    }

    /// A pot was placed from an item (`applyImplicitComponents`): the item's sherds are the
    /// pot's, and what the item holds is in the pot.
    pub(super) fn pot_placed(&mut self, pos: P, stack: &ItemStack) {
        let [x, y, z] = pos;
        let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
        let before = be.clone();
        if let Some(Tag::Compound(sherds)) = stack.component("pot_decorations") {
            if !sherds.0.is_empty() {
                // Saved the way vanilla writes an item: `{id: ...}`, not the bare name.
                let mut sides = crate::nbt::Compound::new();
                for (side, item) in &sherds.0 {
                    let item = match item {
                        Tag::String(id) => {
                            let mut c = crate::nbt::Compound::new();
                            c.insert("id", Tag::String(if id.contains(':') { id.clone() } else { format!("minecraft:{id}") }));
                            Tag::Compound(c)
                        }
                        other => other.clone(),
                    };
                    sides.insert(side.clone(), item);
                }
                be.insert("sherds", Tag::Compound(sides));
            }
        }
        if stack.component("pot_decorations").is_none() {
            // The item's own default: bricks all around.
            let mut sides = crate::nbt::Compound::new();
            for side in ["back", "left", "right", "front"] {
                let mut c = crate::nbt::Compound::new();
                c.insert("id", Tag::String("minecraft:brick".into()));
                sides.insert(side, Tag::Compound(c));
            }
            be.insert("sherds", Tag::Compound(sides));
        }
        if let Some(c) = stack.component("container") {
            if let Some(item) = super::container::items_from_component(Some(c), 1).into_iter().next().filter(|s| !s.is_empty()) {
                be.insert("item", Tag::Compound(item.to_nbt()));
            }
        }
        if be != before {
            self.containers.remove(&pos);
            self.world.set_block_entity(x, y, z, "decorated_pot", be);
        }
    }
}
