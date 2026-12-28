//! Items used on blocks (vanilla 26.4.1): cauldrons (`CauldronInteractions`), glass bottles
//! and water bottles, tools and honeycomb that turn one block into another
//! (`BlockTransformer`, for players and dispensers alike), shears on pumpkins and growing
//! vines, sponges, light blocks, and what is left of ice a player breaks.
//!
//! Java sounds skip the player whose client plays them already. Mojang's Bedrock server
//! mostly sends level events here (the client makes the sound from them); the ids and spots
//! below are what `tools/bedrock_diff` (script `itemuse`) recorded from it.

use super::interact::{Ib, Use, ib};
use super::update::*;
use super::*;
use crate::data::behavior;
use crate::game::kind::{self, Kind};
use crate::game::stats::custom;
use crate::game::transform;

/// The level events of Mojang's server for cauldrons.
mod cauldron_event {
    pub const CLEAN_ARMOR: i32 = 3503;
    /// A shulker box losing its colour (seen on Mojang's server; it has no public name).
    pub const CLEAN_BOX: i32 = 9819;
    pub const FILL_WATER: i32 = 3506;
    pub const TAKE_WATER: i32 = 3507;
    pub const CLEAN_BANNER: i32 = 3509;
    pub const FILL_LAVA: i32 = 3512;
    pub const TAKE_LAVA: i32 = 3513;
    pub const FILL_SNOW: i32 = 3514;
    pub const TAKE_SNOW: i32 = 3515;
}

/// Undyed water's colour (ARGB), which the cauldron events carry.
const WATER_COLOR: i32 = -1_087_090_343;

fn center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

fn stack_of(name: &str) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap_or(0), 1)
}

fn is_water_bottle(s: &ItemStack) -> bool {
    matches!(super::dispenser::potion_of(s), Some("minecraft:water" | "water"))
}

/// Whose turn a click on a block is, by the item's class (its `useOn`): only what is left to
/// `Item.useOn` goes by a data pack's `block_transformer`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Whose {
    /// Any item without a use of its own.
    Data,
    /// A block's item is placed; what cannot be placed here goes by the data.
    Place,
    /// An item with a use of its own, which never looks at the data.
    Own,
}

impl Whose {
    pub(super) fn of(s: &ItemStack) -> Whose {
        let info = s.info();
        match info.class {
            "ArmorStandItem" | "BoneMealItem" | "BrushItem" | "CushionItem" | "DebugStickItem" | "EndCrystalItem" | "EnderEyeItem" | "FireChargeItem" | "FireworkRocketItem"
            | "FlintAndSteelItem" | "HangingEntityItem" | "ItemFrameItem" | "HoneycombItem" | "LeadItem" | "MinecartItem" | "PlaceOnFluidBlockItem" | "PotionItem"
            | "SplashPotionItem" | "LingeringPotionItem" | "SpawnEggItem" => Whose::Own,
            _ if info.block != items::NONE => Whose::Place,
            _ => Whose::Data,
        }
    }
}

/// The transformer a tool or honeycomb carries (the `block_transformer` component, or the
/// item's own).
fn transformer_of(s: &ItemStack) -> Option<&str> {
    if Whose::of(s) == Whose::Own {
        return (s.info().name == "honeycomb").then_some("honeycomb");
    }
    match s.component("block_transformer") {
        Some(crate::nbt::Tag::String(id)) => return Some(id),
        _ if s.is_without("block_transformer") => return None,
        _ => {}
    }
    let info = items::item(s.acts_as());
    match place::tool_class(info.name, info.class) {
        "AxeItem" => Some("axe"),
        "ShovelItem" => Some("shovel"),
        "HoeItem" => Some("hoe"),
        _ => None,
    }
}

/// What vanilla's own transformers sound like. Bedrock has sounds of its own for these.
const TOOL_SOUNDS: [&str; 6] = ["item.axe.strip", "item.axe.scrape", "item.axe.wax_off", "item.honeycomb.wax_on", "item.hoe.till", "item.shovel.flatten"];

/// Bedrock's level event of a block that steams as it dries (`LevelEvent` 3501).
const BEDROCK_STEAM: i32 = 3501;

/// What a transform costs the item (`BlockTransformData`).
pub(super) struct Cost {
    pub consume: bool,
    pub damage: i32,
}

impl Sim {
    /// The environment attribute `gameplay/water_evaporates`: the Nether.
    pub(super) fn water_evaporates(&self, p: P) -> bool {
        self.env(Attr::WATER_EVAPORATES, p).as_bool()
    }

    /// A block sound Java's acting player does not get (its client played it).
    fn java_sound_except(&self, by: Option<i32>, p: P, java: &'static str) {
        let pos = center(p);
        self.broadcast_near_except(by, pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
    }

    /// A bucket at a cauldron is one of the sounds of blocks; elsewhere the same ones are the player's.
    fn cauldron_sound(&self, p: P, java: &'static str) {
        let pos = center(p);
        self.broadcast_near_except(None, pos, 16.0, Event::MobSound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0, source: 4, entity: "", baby: false, block: 0 });
    }

    /// The item in a player's hand after an exchange that also counts for creative players
    /// (`ItemUtils.createFilledResult` without the creative limit).
    pub(super) fn swap_one(&mut self, id: i32, slot: usize, new: ItemStack) {
        self.consume_one(id, slot);
        self.hand_or_give(id, slot, new);
    }

    /// Something new for the hand, or for the bag if the hand still holds something.
    pub(super) fn hand_or_give(&mut self, id: i32, slot: usize, new: ItemStack) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.inv.slots[slot].is_empty() {
            p.inv.set(slot, new);
        } else {
            self.give_or_drop(id, new, false);
        }
    }

    /// `createFilledResult`: the stack left in the hand is put back into its slot.
    fn fill_one(&mut self, id: i32, slot: usize, new: ItemStack) {
        let Some(item) = self.players.get(&id).map(|p| p.inv.slots[slot].id) else { return };
        self.fill_one_as(id, slot, new, item);
    }

    fn fill_one_as(&mut self, id: i32, slot: usize, new: ItemStack, counts_for: u16) {
        let Some(stack) = self.players.get(&id).map(|p| p.inv.slots[slot].clone()) else { return };
        let left = self.filled_as(id, slot, stack, new, counts_for);
        if let Some(p) = self.players.get_mut(&id) {
            p.inv.set(slot, left);
        }
    }

    // ---------- cauldrons ----------

    /// The splash Bedrock shows at the height of the fuller of the two fill levels.
    fn cauldron_event(&self, p: P, id: i32, level: u8) {
        let y = p[1] as f32 + if id == cauldron_event::CLEAN_BOX { 1.0 } else { 0.375 + 0.25 * level as f32 };
        self.broadcast_near(center(p), 64.0, Event::BedrockLevelEvent { pos: [p[0] as f32 + 0.5, y, p[2] as f32 + 0.5], id, data: WATER_COLOR });
    }

    /// The same when a drop from a dripstone fills it.
    pub(super) fn dripped_into_cauldron(&self, p: P, water: bool, level: u8) {
        self.cauldron_event(p, if water { cauldron_event::FILL_WATER } else { cauldron_event::FILL_LAVA }, level);
    }

    /// `LayeredCauldronBlock.lowerFillLevel`.
    pub(super) fn lower_cauldron(&mut self, p: P, state: u16) {
        let level = kind::get_int(state, "level") - 1;
        let new = if level <= 0 { kind::default_state("cauldron") } else { kind::set_int(state, "level", level) };
        self.set_block_flags(p, new, fl::ALL);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: None, state: Some(new) });
    }

    /// `AbstractCauldronBlock.useItemOn`.
    pub(super) fn cauldron_use(&mut self, id: i32, slot: usize, p: P, state: u16) -> Use {
        let Some(stack) = self.players.get(&id).map(|pl| pl.inv.slots[slot].clone()) else { return Use::Pass };
        let info = stack.info();
        let holds = registry().block_of(state).name;
        let full = holds == "lava_cauldron" || kind::get_int(state, "level") == 3;
        let done = match info.name {
            "water_bucket" | "lava_bucket" | "powder_snow_bucket" => {
                let (block, java, ev) = match info.name {
                    "water_bucket" => ("water_cauldron", "item.bucket.empty", cauldron_event::FILL_WATER),
                    "lava_bucket" => ("lava_cauldron", "item.bucket.empty_lava", cauldron_event::FILL_LAVA),
                    _ => ("powder_snow_cauldron", "item.bucket.empty_powder_snow", cauldron_event::FILL_SNOW),
                };
                if block != "water_cauldron" && super::super::fluid::of(self.bs(rel(p, UP))).kind == behavior::WATER {
                    return Use::Done; // under water neither lava nor snow goes in
                }
                self.fill_one(id, slot, stack_of("bucket"));
                self.award_custom(id, custom::FILL_CAULDRON, 1);
                let new = kind::default_state(block);
                self.set_block_flags(p, if block == "lava_cauldron" { new } else { kind::set_int(new, "level", 3) }, fl::ALL);
                self.cauldron_sound(p, java);
                self.cauldron_event(p, ev, 3);
                self.game_event_at(GameEvent::FluidPlace, p, GameCtx { source: None, state: None });
                true
            }
            "bucket" if holds != "cauldron" && full => {
                let (item, java, ev) = match holds {
                    "water_cauldron" => ("water_bucket", "item.bucket.fill", cauldron_event::TAKE_WATER),
                    "lava_cauldron" => ("lava_bucket", "item.bucket.fill_lava", cauldron_event::TAKE_LAVA),
                    _ => ("powder_snow_bucket", "item.bucket.fill_powder_snow", cauldron_event::TAKE_SNOW),
                };
                self.fill_one(id, slot, stack_of(item));
                self.award_custom(id, custom::USE_CAULDRON, 1);
                self.set_block_flags(p, kind::default_state("cauldron"), fl::ALL);
                self.cauldron_sound(p, java);
                self.cauldron_event(p, ev, 3);
                self.game_event_at(GameEvent::FluidPickup, p, GameCtx { source: None, state: None });
                true
            }
            "glass_bottle" if holds == "water_cauldron" => {
                self.fill_one(id, slot, super::dispenser::water_bottle());
                self.award_custom(id, custom::USE_CAULDRON, 1);
                self.lower_cauldron(p, state);
                self.cauldron_event(p, cauldron_event::TAKE_WATER, kind::get_int(state, "level") as u8);
                self.sound_at(center(p), "item.bottle.fill", "bottle.fill", 1.0, 1.0);
                self.game_event_at(GameEvent::FluidPickup, p, GameCtx { source: None, state: None });
                true
            }
            "potion" if is_water_bottle(&stack) && (holds == "cauldron" || holds == "water_cauldron" && !full) => {
                // (Where there is water already vanilla looks at what is left in the hand to count the use: the last
                // bottle counts for air.)
                let last = holds == "water_cauldron" && stack.count == 1 && self.players.get(&id).is_some_and(|p| p.gamemode != 1);
                self.fill_one_as(id, slot, stack_of("glass_bottle"), if last { ItemStack::EMPTY.id } else { stack.id });
                self.award_custom(id, custom::USE_CAULDRON, 1);
                let level = if holds == "cauldron" { 1 } else { kind::get_int(state, "level") + 1 };
                self.set_block_flags(p, kind::set_int(kind::default_state("water_cauldron"), "level", level), fl::ALL);
                self.cauldron_event(p, cauldron_event::FILL_WATER, level as u8);
                self.sound_at(center(p), "item.bottle.empty", "bottle.empty", 1.0, 1.0);
                self.game_event_at(GameEvent::FluidPlace, p, GameCtx { source: None, state: None });
                true
            }
            _ => false,
        };
        if !done && (holds != "water_cauldron" || !self.wash(id, slot, p, state, &stack)) {
            return Use::Pass;
        }
        self.swing(id);
        Use::Done
    }

    /// Washing in a water cauldron: dye out of leather armour, the last pattern off a
    /// banner, the colour off a shulker box.
    fn wash(&mut self, id: i32, slot: usize, p: P, state: u16, stack: &ItemStack) -> bool {
        let name = stack.info().name;
        if tags().item("cauldron_can_remove_dye").is_some_and(|t| t.contains(stack.id)) {
            if stack.component("dyed_color").is_none() {
                return false;
            }
            let mut s = stack.clone();
            s.remove_component("dyed_color");
            if let Some(pl) = self.players.get_mut(&id) {
                pl.inv.set(slot, s);
            }
            self.award_custom(id, custom::CLEAN_ARMOR, 1);
            self.cauldron_event(p, cauldron_event::CLEAN_ARMOR, kind::get_int(state, "level") as u8);
        } else if name.ends_with("_banner") {
            let Some(mut layers) = stack.component("banner_patterns").and_then(|t| t.as_list()).map(|l| l.to_vec()).filter(|l| !l.is_empty()) else { return false };
            layers.pop();
            let mut s = stack.with_count(1);
            if layers.is_empty() {
                s.remove_component("banner_patterns");
            } else {
                s.set_component("banner_patterns", crate::nbt::Tag::List(10, layers));
            }
            self.swap_one(id, slot, s);
            self.award_custom(id, custom::CLEAN_BANNER, 1);
            self.cauldron_event(p, cauldron_event::CLEAN_BANNER, kind::get_int(state, "level") as u8);
        } else if name.ends_with("_shulker_box") {
            let mut s = stack.with_count(1);
            s.id = stack_of("shulker_box").id;
            self.swap_one(id, slot, s);
            self.award_custom(id, custom::CLEAN_SHULKER_BOX, 1);
            self.cauldron_event(p, cauldron_event::CLEAN_BOX, kind::get_int(state, "level") as u8);
        } else {
            return false;
        }
        self.lower_cauldron(p, state);
        true
    }

    // ---------- bottles ----------

    /// `BottleItem.use` on water. Java clients send no block, so the server traces the view;
    /// `hit` is the block a Bedrock client clicked.
    pub(super) fn bottle_water(&mut self, id: i32, hand: u8, hit: Option<P>) -> bool {
        let Some(pl) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { pl.inv.selected } else { inventory::OFFHAND };
        let at = [pl.snap.pos.x, pl.snap.pos.y, pl.snap.pos.z];
        let Some(p) = hit.or_else(|| self.player_sees(pl, buckets::Fluids::Sources).map(|s| s.pos)) else { return false };
        if !self.may_interact(id, p) || super::super::fluid::of(self.bs(p)).kind != behavior::WATER {
            return false;
        }
        // (From open water it is a neutral sound, from a cauldron or a hive one of blocks.)
        let sound = Event::MobSound { java: "item.bottle.fill", bedrock: "", pos: at, volume: 1.0, pitch: 1.0, source: 6, entity: "", baby: false, block: 0 };
        self.broadcast_near_except(Some(id), at, 16.0, sound);
        self.game_event_at(GameEvent::FluidPickup, p, GameCtx::by(id));
        self.fill_one(id, slot, super::dispenser::water_bottle());
        self.swing(id);
        true
    }

    /// Five drops on top of `p`: of a bottle that is emptied there.
    pub(super) fn water_splashes(&self, p: P) {
        for _ in 0..5 {
            let pos = [p[0] as f64 + fastrand::f64(), p[1] as f64 + 1.0, p[2] as f64 + fastrand::f64()];
            self.java_specks("minecraft:splash", pos, 1, [0.0; 3], 1.0);
        }
    }

    /// `PotionItem.useOn`: a water bottle turns dirt to mud.
    fn bottle_to_mud(&mut self, id: i32, slot: usize, p: P, face: u8) -> bool {
        let state = self.bs(p);
        if face == DOWN || !tags().block("convertible_to_mud").is_some_and(|t| t.contains(kind::block(state))) {
            return false;
        }
        self.broadcast_near(center(p), 16.0, Event::MobSound { java: "entity.generic.splash", bedrock: "", pos: center(p), volume: 1.0, pitch: 1.0, source: 4, entity: "", baby: false, block: 0 });
        self.java_sound_except(None, p, "item.bottle.empty");
        self.broadcast_near(center(p), 16.0, Event::LevelSound { pos: p.map(f64::from), name: "bottle.empty", extra: -1, state: 0, entity: "" });
        self.water_splashes(p);
        self.game_event_at(GameEvent::FluidPlace, p, GameCtx { source: None, state: None });
        self.set_block_flags(p, kind::default_state("mud"), fl::ALL);
        self.used_stat(id, slot);
        if let Some(pl) = self.players.get(&id).filter(|pl| pl.gamemode != 1) {
            let used = pl.inv.slots[slot].clone();
            self.consume_one(id, slot);
            // (An empty bottle, for one that is drunk. One made to be thrown leaves none, and
            // what the item's own data says comes with `after_use`.)
            if let Some(rest) = used.use_remainder().filter(|_| !used.has_own_remainder()) {
                self.hand_or_give(id, slot, rest);
            }
        }
        true
    }

    // ---------- tools ----------

    /// The held item's `useOn` for the items of this file; true when it did something.
    pub(super) fn item_use_on(&mut self, id: i32, hand: u8, slot: usize, p: P, face: u8, sneaking: bool) -> bool {
        let Some(pl) = self.players.get(&id) else { return false };
        let (stack, shield) = (pl.inv.slots[slot].clone(), pl.inv.slots[inventory::OFFHAND].is_shield());
        let name = stack.info().name;
        // (Shears cut a vine's tip before they ask what their data says.)
        let done = if name == "shears" && self.shear_vine(id, slot, p) {
            true
        } else if let Some(t) = transformer_of(&stack) {
            // `playerHasBlockingItemUseIntent`: with a shield in the other hand the tool
            // waits for a sneaking click. (Honeycomb goes by `HoneycombItem.useOn`, which waits for
            // nothing and leaves the block's shape alone.)
            let comb = name == "honeycomb";
            if hand == 0 && !sneaking && shield && !comb {
                return false;
            }
            let t = t.to_string();
            if self.transform_block(&t, p, face, &stack, Some((id, slot)), !comb).is_none() {
                return false;
            }
            self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
            if name == "powder_snow_bucket" {
                // (`SolidBucketItem.useOn`: whatever it did, the snow is out.)
                if let Some(pl) = self.players.get_mut(&id).filter(|pl| pl.survival_like()) {
                    pl.inv.set(slot, stack_of("bucket"));
                }
            }
            true
        } else {
            match name {
                "potion" | "splash_potion" | "lingering_potion" if is_water_bottle(&stack) => self.bottle_to_mud(id, slot, p, face),
                _ => false,
            }
        };
        if done {
            self.adv_used_on_block(p, &stack);
            self.swing(id);
        }
        done
    }

    /// `BlockTransformer.transformBlock`: the first entry that changes the block at `p`
    /// (clicked on `face`) wins. `user`: the player using it and the slot it is in, which pays
    /// for it; nobody for dispensers, which take the cost off the item themselves.
    pub(super) fn transform_block(&mut self, id: &str, p: P, face: u8, stack: &ItemStack, user: Option<(i32, usize)>, reshape: bool) -> Option<Cost> {
        let by = user.map(|u| u.0);
        let dice = &mut crate::world::worldgen::rand::Random::legacy(fastrand::i64(..));
        for t in transform::transformer(id) {
            if !t.allows_face(face) {
                continue;
            }
            let Some(new) = t.new_state(&super::enchant_fx::Live(self), dice, p) else { continue };
            let updated = if t.update_from_neighbors && reshape { self.update_from_neighbour_shapes(new, p) } else { new };
            let old = self.bs(p);
            // `BlockTransformer.transform`: the trigger sees the block as it was.
            if let Some(id) = by {
                self.adv_block_used(id, super::commands::triggers::kind::ITEM_USED_ON_BLOCK, p, stack);
            }
            if let Some(table) = &t.loot {
                for drop in self.harvest_loot(table, old, p, Some(stack), by) {
                    if t.drop_from_face {
                        self.pop_resource_from_face(p, face, drop);
                    } else {
                        self.pop_resource(p[0], p[1], p[2], drop);
                    }
                }
            }
            // The item pays before the block changes.
            if let Some((id, slot)) = user {
                if stack.max_stack() == 1 || stack.damage() > 0 {
                    self.tool_wears(id, slot, t.item_damage.max(0) as u16);
                } else if t.consume_on_use {
                    self.consume_one(id, slot);
                }
            }
            self.set_block_flags(p, updated, fl::ALL_IMMEDIATE);
            if let Some(s) = &t.sound {
                let usual = TOOL_SOUNDS.into_iter().find(|n| s.range.is_none() && s.id.strip_prefix("minecraft:") == Some(n));
                match usual {
                    Some(name) => self.java_sound_except(by, p, name),
                    None => self.fx_sound_except(by, s, 4, center(p)),
                }
                // Mojang's server sends no sound but the shovel's.
                if usual == Some("item.shovel.flatten") {
                    self.broadcast_near(center(p), 16.0, Event::LevelSound { pos: center(p), name: "item.use.on", extra: -1, state: updated, entity: "" });
                }
            }
            self.transform_particles(t, p, by);
            self.game_event_at(GameEvent::BlockChange, p, GameCtx { source: by, state: Some(updated) });
            if t.copper_chest
                && let Some(d) = crate::game::place::chest_other_half(old)
            {
                let other = rel(p, d);
                self.game_event_at(GameEvent::BlockChange, other, GameCtx { source: by, state: Some(self.bs(other)) });
                self.transform_particles(t, other, by);
            }
            return Some(Cost { consume: t.consume_on_use, damage: t.item_damage });
        }
        None
    }

    fn transform_particles(&self, t: &transform::Transform, p: P, by: Option<i32>) {
        let Some((java, bedrock)) = t.particle.level_events() else { return };
        let [x, y, z] = p;
        self.broadcast_near_except(by, center(p), 64.0, Event::LevelEvent { x, y, z, java, bedrock: 0, data: 0 });
        self.broadcast_near(center(p), 64.0, Event::LevelEvent { x, y, z, java: 0, bedrock, data: 0 });
    }

    /// `Block.popResourceFromFace`.
    fn pop_resource_from_face(&mut self, p: P, face: u8, stack: ItemStack) {
        if stack.is_empty() || !self.rules.bool("block_drops") {
            return;
        }
        let s = rel([0; 3], face);
        let half = ITEM_SIZE / 2.0;
        let pos = std::array::from_fn(|a| {
            let off = if s[a] == 0 { rand_range(-0.25, 0.25) } else { s[a] as f64 * (0.5 + half) };
            p[a] as f64 + 0.5 + off - if a == 1 { half } else { 0.0 }
        });
        let side = |v: i32| if v == 0 { rand_range(-0.1, 0.1) } else { v as f64 * 0.1 };
        let up = if s[1] == 0 { rand_range(0.0, 0.1) } else { s[1] as f64 * 0.1 + 0.1 };
        self.spawn_entity(pos, [side(s[0]), up, side(s[2])], Body::Item { stack, pickup_delay: 10 });
    }

    /// `ShearsItem.useOn`: the tip of a growing vine is cut and stops growing.
    fn shear_vine(&mut self, id: i32, slot: usize, p: P) -> bool {
        let state = self.bs(p);
        if !super::plants::is_growing_head(state) || kind::get_int(state, "age") >= 25 {
            return false;
        }
        let Some(stack) = self.players.get(&id).map(|pl| pl.inv.slots[slot].clone()) else { return false };
        self.adv_block_used(id, super::commands::triggers::kind::ITEM_USED_ON_BLOCK, p, &stack);
        self.java_sound_except(Some(id), p, "block.growing_plant.crop");
        let new = kind::set_int(state, "age", 25);
        self.set_block_flags(p, new, fl::ALL);
        self.game_event_at(GameEvent::BlockChange, p, GameCtx::by_block(Some(id), new));
        self.tool_wears(id, slot, 1);
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        true
    }

    /// `PumpkinBlock.useItemOn`: shears carve a face and pull out seeds.
    pub(super) fn pumpkin_use(&mut self, id: i32, slot: usize, p: P, state: u16, face: u8) -> Use {
        let Some(pl) = self.players.get(&id) else { return Use::Pass };
        let tool = pl.inv.slots[slot].clone();
        if tool.info().name != "shears" {
            return Use::Pass;
        }
        let dir = if face == DOWN || face == UP { opposite(place::horizontal(pl.snap.pos.yaw)) } else { face };
        let step = rel([0; 3], dir);
        for seeds in self.harvest_loot("carve/pumpkin", state, p, Some(&tool), Some(id)) {
            let pos = [p[0] as f64 + 0.5 + step[0] as f64 * 0.65, p[1] as f64 + 0.1, p[2] as f64 + 0.5 + step[2] as f64 * 0.65];
            let vel = [0.05 * step[0] as f64 + fastrand::f64() * 0.02, 0.05, 0.05 * step[2] as f64 + fastrand::f64() * 0.02];
            self.spawn_entity(pos, vel, Body::Item { stack: seeds, pickup_delay: 0 });
        }
        self.sound_at(center(p), "block.pumpkin.carve", "pumpkin.carve", 1.0, 1.0);
        let carved = registry().with_prop(kind::default_state("carved_pumpkin"), "facing", place::DIR_NAMES[dir as usize]);
        self.set_block_flags(p, carved, fl::ALL_IMMEDIATE);
        self.tool_wears(id, slot, 1);
        self.game_event_at(GameEvent::Shear, p, GameCtx::by(id));
        self.award_item_stat(id, crate::game::stats::USED, tool.id, 1);
        self.swing(id);
        Use::Done
    }

    /// `LightBlock.useWithoutItem`: operators in creative step the level up.
    pub(super) fn light_use(&mut self, id: i32, p: P, state: u16) -> Use {
        if self.game_master(id) {
            self.set_block_flags(p, kind::set_int(state, "level", (kind::get_int(state, "level") + 1) % 16), fl::CLIENTS);
            self.swing_server(id);
        }
        Use::Bare
    }

    /// The puff of water boiling away in the Nether (`BucketItem.emptyContents`).
    pub(super) fn boil_smoke(&self, p: P) {
        if let Some(smoke) = particle::by_name("minecraft:large_smoke").and_then(|ty| particle::parse(ty, None).ok()) {
            let ev = crate::game::command_out::CmdEvent::Drifting { particle: smoke, pos: pos_f(p), spread: [1.0; 3], speed: [0.0; 3], random: 1, count: 8 };
            self.broadcast_near_java(pos_f(p), 32.0, Event::Cmd(Arc::new(ev)));
        }
    }

    // ---------- sponges and ice ----------

    /// `SpongeBlock.tryAbsorbWater`: water within 6 steps, 64 blocks of it at most.
    pub(super) fn sponge_absorb(&mut self, p: P) {
        self.deed_at(p, |s| s.absorb(p));
    }

    fn absorb(&mut self, p: P) {
        let mut queue = std::collections::VecDeque::from([(p, 0)]);
        let mut seen = HashSet::new();
        let mut count = 0;
        while let Some((q, depth)) = queue.pop_front() {
            if !seen.insert(q) || q != p && !self.sponge_take(q) {
                continue;
            }
            count += 1;
            if count >= 65 {
                break;
            }
            if depth < 6 {
                queue.extend((0..6).map(|d| (rel(q, d), depth + 1)));
            }
        }
        if count <= 1 {
            return;
        }
        self.set_block_flags(p, kind::default_state("wet_sponge"), fl::CLIENTS);
        self.java_sound_except(None, p, "block.sponge.absorb");
        self.broadcast_near(center(p), 16.0, Event::LevelSound { pos: p.map(f64::from), name: "sponge.absorb", extra: -1, state: 0, entity: "" });
        // The water's own breaking particles, at the sponge's corner.
        const FLOWING_WATER: i32 = 1_302_137;
        self.broadcast_near(center(p), 64.0, Event::BedrockLevelEvent { pos: [p[0] as f32, p[1] as f32, p[2] as f32], id: 2021, data: FLOWING_WATER });
    }

    /// One block of the sponge's search; true when there was water to take.
    fn sponge_take(&mut self, q: P) -> bool {
        let state = self.bs(q);
        if super::super::fluid::of(state).kind != behavior::WATER {
            return false;
        }
        if self.pickup_block(q, state, false).is_some() {
            return true;
        }
        if kind::of(state) != Kind::Liquid {
            if !matches!(registry().block_of(state).name, "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass") {
                return false;
            }
            self.drop_block_resources(state, q);
        }
        self.set_block_flags(q, ids::AIR, fl::ALL);
        true
    }

    /// `WetSpongeBlock.onPlace`: it dries where water evaporates.
    pub(super) fn wet_sponge_placed(&mut self, p: P) {
        if !self.water_evaporates(p) {
            return;
        }
        self.set_block_flags(p, kind::default_state("sponge"), fl::ALL);
        let [x, y, z] = p;
        self.broadcast_near(center(p), 64.0, Event::LevelEvent { x, y, z, java: 2009, bedrock: 0, data: 0 });
        let steam = [x as f32 + 0.5, y as f32 + 0.875, z as f32 + 0.5];
        self.broadcast_near(center(p), 64.0, Event::BedrockLevelEvent { pos: steam, id: BEDROCK_STEAM, data: 0 });
        self.broadcast_near(center(p), 16.0, Event::Sound { java: "block.wet_sponge.dries", bedrock: "", pos: center(p), volume: 1.0, pitch: (1.0 + fastrand::f32() * 0.2) * 0.7 });
    }

    /// `IceBlock.playerDestroy`: ice broken without Silk Touch leaves water, over anything
    /// that holds it.
    pub(super) fn ice_player_destroyed(&mut self, p: P, state: u16, tool: &ItemStack) {
        if !matches!(registry().block_of(state).name, "ice" | "frosted_ice") || tool.enchanted_with("prevents_ice_melting") || self.water_evaporates(p) {
            return;
        }
        let below = self.bs(rel(p, DOWN));
        if tags().block("ice_melts_when_destroyed_above").is_some_and(|t| t.contains(kind::block(below))) || behavior::liquid(below) {
            self.set_block_flags(p, kind::default_state("water"), fl::ALL);
        }
    }

    /// A block next to a block of these features changed (vanilla `neighborChanged`).
    #[inline]
    pub(super) fn block_neighbor_changed(&mut self, state: u16, p: P, block: u16) {
        match ib(state) {
            Ib::Sponge => self.sponge_absorb(p),
            Ib::FrostedIce => self.frosted_ice_neighbor_changed(state, p, block),
            Ib::Skull => {
                // `AbstractSkullBlock.neighborChanged`: dragon and piglin heads move.
                let signal = self.has_neighbor_signal(p);
                if signal != kind::get_bool(state, "powered") {
                    self.set_block_flags(p, kind::set_bool(state, "powered", signal), fl::CLIENTS);
                }
            }
            _ => {}
        }
    }
}
