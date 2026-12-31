//! The interact button of Bedrock touch screens. A phone or tablet player taps an entity to
//! hit it; to ride, feed, leash or trade with it they press a button that appears while
//! they point at it, and it appears only when the server names it. The client says what it
//! points at (Interact "mouse over"), and Mojang's server answers by setting the player's own
//! InteractText data to `action.interact.*` (Geyser does the same for Java servers).
//!
//! The texts below are the ones Mojang's server 1.26.71 sends (checked with the `touch`
//! script of tools/bedrock_diff); the conditions follow each Java interaction in Flint, so
//! the button shows when a tap would do something. Only Bedrock players send what they
//! point at, so Java players cost nothing here.

use super::*;
use crate::game::mob::kinds::animal::{self, ItemRef, ItemTag};
use crate::game::mob::kinds::{copper_golem, sulfur_cube};
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{self, Mob};
use crate::nbt::Tag;
use std::borrow::Cow;

static LEAD: ItemRef = ItemRef::new("lead");
static NAME_TAG: ItemRef = ItemRef::new("name_tag");
static BUCKET: ItemRef = ItemRef::new("bucket");
static BOWL: ItemRef = ItemRef::new("bowl");
static SADDLE: ItemRef = ItemRef::new("saddle");
static CHEST: ItemRef = ItemRef::new("chest");
static BONE: ItemRef = ItemRef::new("bone");
static IRON_INGOT: ItemRef = ItemRef::new("iron_ingot");
static PARROT_FOOD: ItemTag = ItemTag::new("parrot_food");

/// How often the button is worked out again while a player keeps pointing at something
/// (what they hold, sneaking and the entity itself change under it).
const REFRESH_TICKS: u64 = 4;

/// What a mob's custom data keeps a plugin's word for the button as.
const BUTTON: &str = "flint:touch_button";

const TALK: &str = "action.interact.talk";
const RIDE_BOAT: &str = "action.interact.ride.boat";
const RIDE_MINECART: &str = "action.interact.ride.minecart";
const RIDE_CUSHION: &str = "action.interact.ride.cushion";
const OPEN_CONTAINER: &str = "action.interact.opencontainer";
const LEASH: &str = "action.interact.leash";
const UNLEASH: &str = "action.interact.unleash";
const RETRIEVE: &str = "action.interact.retrieve";
const NAME: &str = "action.interact.name";
const SADDLE_UP: &str = "action.interact.saddle";
const MOUNT: &str = "action.interact.mount";
const RIDE_HORSE: &str = "action.interact.ride.horse";
const ATTACH_CHEST: &str = "action.interact.attachchest";
const MILK: &str = "action.interact.milk";
const SHEAR: &str = "action.interact.shear";
/// A mooshroom's mushrooms, and stew from it into a bowl.
const MOOSHEAR: &str = "action.interact.mooshear";
const MOOSTEW: &str = "action.interact.moostew";
const REPAIR: &str = "action.interact.repair";
const FEED: &str = "action.interact.feed";
const BRUSH: &str = "action.interact.brush";
const ALLAY: &str = "action.interact.allay";
/// Bamboo for a panda that is not after a mate: it sits down and eats it.
const GIVE: &str = "action.interact.give";
const DROP_ITEM: &str = "action.interact.drop_item";
const WAX_ON: &str = "action.interact.wax_on";
const WAX_OFF: &str = "action.interact.wax_off";
const SCRAPE: &str = "action.interact.scrape";
const TAME: &str = "action.interact.tame";
const SIT: &str = "action.interact.sit";
const STAND: &str = "action.interact.stand";
const TRADE: &str = "action.interact.trade";
const GIVE_SULFUR_CUBE: &str = "action.interact.give_sulfur_cube";
const TAKE_SULFUR_CUBE: &str = "action.interact.take_sulfur_cube";
const IGNITE: &str = "action.interact.creeper";
const DYE: &str = "action.interact.dye";
const BARTER: &str = "action.interact.barter";
const CURE: &str = "action.interact.cure";
const EGG_BABY: &str = "action.interact.spawn_egg_baby";
const EQUIP_WOLF_ARMOR: &str = "action.interact.equipwolfarmor";
const REPAIR_WOLF_ARMOR: &str = "action.interact.repairwolfarmor";
const ARMOR_STAND_EQUIP: &str = "action.interact.armorstand.equip";

impl Sim {
    /// A Bedrock player now points at `target` (0: at nothing).
    pub(super) fn touch_look(&mut self, id: i32, target: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.touch.target = target;
        self.touch_update(id);
    }

    /// Every few ticks, the button of each player who points at something is worked out
    /// again (in player id order; each player only hears about their own button).
    pub(super) fn tick_touch(&mut self) {
        if self.tick % REFRESH_TICKS != 0 {
            return;
        }
        let mut ids: Vec<i32> = self.players.iter().filter(|(_, p)| p.touch.target != 0 || !p.touch.text.is_empty()).map(|(&id, _)| id).collect();
        if ids.is_empty() {
            return;
        }
        ids.sort_unstable();
        for id in ids {
            self.touch_update(id);
        }
    }

    /// Tell the player what the button says, if that changed.
    fn touch_update(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let text = self.touch_text(id, p.touch.target);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.touch.text != text {
            p.touch.text = text.clone();
            p.send(Event::InteractText { text });
        }
    }

    /// What the button says: a plugin's word first.
    fn touch_text(&self, id: i32, target: i32) -> Cow<'static, str> {
        if target == 0 || self.players.get(&id).is_none_or(|p| p.dead || p.gamemode == 3) {
            return "".into();
        }
        if let Some(text) = self.own_touch_text(target) {
            return text.to_string().into();
        }
        let text = self.interact_text(id, target);
        // (The game does nothing with a click on a person who is no player.)
        let person = || self.mobs.list.get(&target).is_some_and(|m| m.ty == ty::MANNEQUIN && !m.removed && !m.dead);
        if text.is_empty() && person() && self.plugins.subscribed(crate::plugin::Ev::InteractEntity) { TALK.into() } else { text.into() }
    }

    /// What a plugin has it say for a mob or a player.
    pub(super) fn own_touch_text(&self, target: i32) -> Option<&str> {
        match self.mobs.list.get(&target) {
            Some(m) => m.custom_data.as_ref()?.str(BUTTON),
            None => self.players.get(&target)?.touch.own.as_deref(),
        }
    }

    /// (With the mob, among its custom data, so that it is saved with it.)
    pub(super) fn set_own_touch_text(&mut self, target: i32, text: Option<String>) -> Result<(), String> {
        if let Some(m) = self.mobs.list.get_mut(&target).filter(|m| !m.removed) {
            m.keep_for_plugins(BUTTON, text.map(Tag::String));
            return Ok(());
        }
        let p = self.players.get_mut(&target).ok_or("there is no such entity")?;
        p.touch.own = text.map(Arc::from);
        Ok(())
    }

    /// What a tap on `target` would do, as Bedrock's button names it (empty: nothing, no button):
    /// with the main hand, or else with the off hand, where Bedrock players may use it.
    pub(super) fn interact_text(&self, id: i32, target: i32) -> &'static str {
        let Some(p) = self.players.get(&id) else { return "" };
        let main = self.interact_text_with(id, target, p.inv.selected);
        if main.is_empty() && self.s.combat.any_offhand && !p.inv.slots[inventory::OFFHAND].is_empty() {
            return self.interact_text_with(id, target, inventory::OFFHAND);
        }
        main
    }

    /// The same for what lies in one slot of the player's.
    fn interact_text_with(&self, id: i32, target: i32, slot: usize) -> &'static str {
        let Some(p) = self.players.get(&id) else { return "" };
        if target == 0 || p.dead || p.gamemode == 3 {
            return "";
        }
        let Some(m) = self.mobs.list.get(&target).filter(|m| !m.removed && !m.dead) else { return "" };
        let item = &p.inv.slots[slot];
        let sneaking = p.env.sneaking;
        let uuid = p.snap.uuid;
        // Entity.interact: leads come first.
        if m.t.is_a(base::LEASHABLE) && m.alive() {
            let holder = m.leash.and_then(|l| l.holder());
            if holder == Some(id) {
                return UNLEASH;
            }
            let held_by_player = holder.is_some_and(|h| self.players.contains_key(&h));
            if LEAD.is(item.id) && !held_by_player && mob::leash::can_be_leashed(m) {
                return LEASH;
            }
        }
        if let Some(text) = vehicle_text(m, item, sneaking) {
            return text;
        }
        // What is tied to the knot comes with the player.
        if m.ty == ty::LEASH_KNOT {
            return RETRIEVE;
        }
        if !m.t.is_a(base::MOB) || !m.alive() {
            return "";
        }
        // Mob.checkAndHandleImportantInteractions: a named tag names the mob.
        let nameable = m.t.has(mob::MobType::SAVE) && m.t.has(mob::MobType::LIVING);
        if nameable && NAME_TAG.is(item.id) && item.component("custom_name").is_some() {
            return NAME;
        }
        if mob::from_item::egg_has_baby(m, item) {
            return EGG_BABY;
        }
        // The mount this player rides: its screen is what is left to open.
        if m.passengers.contains(&id) {
            return if mob::gear::has_screen(m.ty) && m.tame() { OPEN_CONTAINER } else { "" };
        }
        if let Some(text) = shear_text(m, item, sneaking, uuid) {
            return text;
        }
        mob_text(m, item, sneaking, uuid)
    }
}

/// Shears that would take something off the mob (`Mob.attemptToShearEquipment`): the armour
/// before the saddle.
fn shear_text(m: &Mob, item: &ItemStack, sneaking: bool, player: uuid::Uuid) -> Option<&'static str> {
    if !animal::is_shears(item.id) || sneaking || !mob::gear::can_shear(m, player) {
        return None;
    }
    let body = &m.equipment[mob::slot::BODY];
    if !body.is_empty() {
        return Some(match body.info().name {
            n if n.ends_with("_horse_armor") => "action.interact.removehorsearmor",
            n if n.ends_with("_nautilus_armor") => "action.interact.removenautilusarmor",
            n if n.ends_with("_harness") => "action.interact.removeharness",
            n if n.ends_with("_carpet") => "action.interact.removecarpet",
            "wolf_armor" => "action.interact.removewolfarmor",
            _ => return None,
        });
    }
    // Not a copper golem's flower (`mob_text`).
    (m.ty != ty::COPPER_GOLEM && !m.equipment[mob::slot::SADDLE].is_empty()).then_some("action.interact.removesaddle")
}

/// Horses, donkeys, mules, skeleton and zombie horses, llamas (`horse::mount_interact`).
fn horse_text(m: &Mob, item: &ItemStack, sneaking: bool, food: bool) -> &'static str {
    use mob::pickup::equippable_in_slot;
    let tame = m.tame();
    if !m.passengers.is_empty() || (m.ty == ty::SKELETON_HORSE && !tame) {
        return "";
    }
    if tame && sneaking && !m.is_baby() {
        return OPEN_CONTAINER;
    }
    if food {
        // What it would not eat now still gets the rider on, or nothing.
        return FEED;
    }
    if m.is_baby() || (!tame && !item.is_empty()) {
        return "";
    }
    if CHEST.is(item.id) && m.t.is_a(base::ABSTRACTCHESTEDHORSE) && mob::kinds::horse::chest(m).is_none() {
        return ATTACH_CHEST;
    }
    if m.equipment[mob::slot::SADDLE].is_empty() && equippable_in_slot(m, item, mob::slot::SADDLE) {
        return SADDLE_UP;
    }
    if m.equipment[mob::slot::BODY].is_empty() && equippable_in_slot(m, item, mob::slot::BODY) {
        return if m.t.is_a(base::LLAMA) { "action.interact.equipcarpet" } else { "action.interact.equiphorsearmor" };
    }
    if tame { RIDE_HORSE } else { MOUNT }
}

/// `Camel.mobInteract`.
fn camel_text(m: &Mob, item: &ItemStack, sneaking: bool, food: bool) -> &'static str {
    if sneaking && !m.is_baby() {
        return OPEN_CONTAINER;
    }
    if m.equipment[mob::slot::SADDLE].is_empty() && mob::pickup::equippable_in_slot(m, item, mob::slot::SADDLE) {
        return SADDLE_UP;
    }
    if food {
        return FEED;
    }
    if m.is_baby() || m.passengers.len() >= 2 { "" } else { RIDE_HORSE }
}

/// `AbstractNautilus.mobInteract`.
fn nautilus_text(m: &Mob, item: &ItemStack, sneaking: bool, food: bool, feeds: bool) -> &'static str {
    use mob::pickup::equippable_in_slot;
    if m.is_baby() {
        return if feeds { FEED } else { "" };
    }
    if !m.tame() {
        return if food { TAME } else { "" };
    }
    if sneaking {
        return OPEN_CONTAINER;
    }
    if food {
        return if feeds || m.health < m.max_health() { FEED } else { "" };
    }
    if m.equipment[mob::slot::SADDLE].is_empty() && equippable_in_slot(m, item, mob::slot::SADDLE) {
        return SADDLE_UP;
    }
    if m.equipment[mob::slot::BODY].is_empty() && equippable_in_slot(m, item, mob::slot::BODY) {
        return "action.interact.equipnautilusarmor";
    }
    if m.passengers.is_empty() { RIDE_HORSE } else { "" }
}

/// `HappyGhast.mobInteract`.
fn ghast_text(m: &Mob, item: &ItemStack, sneaking: bool, food: bool) -> &'static str {
    if m.is_baby() {
        return if food { FEED } else { "" };
    }
    let bare = m.equipment[mob::slot::BODY].is_empty();
    if bare && mob::pickup::equippable_in_slot(m, item, mob::slot::BODY) {
        return "action.interact.equipharness";
    }
    if !bare && !sneaking && m.passengers.len() < 4 { RIDE_HORSE } else { "" }
}

/// Boats, minecarts, cushions and armour stands.
fn vehicle_text(m: &Mob, item: &ItemStack, sneaking: bool) -> Option<&'static str> {
    let free = m.b.can_add_passenger(m);
    if m.t.is_a(base::ABSTRACTBOAT) {
        // ChestBoat.interact: sneaking (or a full boat) opens the chest.
        if m.t.is_a(base::ABSTRACTCHESTBOAT) && (sneaking || !free) {
            return Some(OPEN_CONTAINER);
        }
        return Some(if free && !sneaking { RIDE_BOAT } else { "" });
    }
    if m.t.is_a(base::ABSTRACTMINECARTCONTAINER) {
        return Some(OPEN_CONTAINER);
    }
    if m.ty == ty::MINECART {
        return Some(if free && !sneaking { RIDE_MINECART } else { "" });
    }
    if m.t.is_a(base::ABSTRACTMINECART) {
        // Furnace and command carts: nothing Mojang's server names.
        return Some("");
    }
    if m.ty == ty::CUSHION {
        return Some(if free && !sneaking { RIDE_CUSHION } else { "" });
    }
    if m.ty == ty::ARMOR_STAND {
        // A marker stand cannot be clicked; otherwise what is held goes on, or an empty
        // hand takes something off.
        let marker = mob::decor::stand::is_marker(m);
        let dressed = m.equipment.iter().any(|s| !s.is_empty());
        return Some(if !marker && (!item.is_empty() || dressed) { ARMOR_STAND_EQUIP } else { "" });
    }
    None
}

/// What the mob's own `mobInteract` would do with the click.
fn mob_text(m: &Mob, item: &ItemStack, sneaking: bool, player: uuid::Uuid) -> &'static str {
    let b = m.b;
    let food = !item.is_empty() && b.is_food(m, item);
    // Animal.mobInteract: food makes an adult fall in love or a baby grow.
    let feeds = food && ((m.baby_age == 0 && b.can_fall_in_love(m)) || animal::can_age_up(m));
    match m.ty {
        ty::COW | ty::MOOSHROOM | ty::GOAT if BUCKET.is(item.id) && !m.is_baby() => return MILK,
        ty::ARMADILLO if mob::kinds::armadillo::BRUSH.is(item.id) => return if m.is_baby() { "" } else { BRUSH },
        // Rolled up it takes no food.
        ty::ARMADILLO if mob::kinds::armadillo::scared(m) => return "",
        ty::PANDA if food && !feeds && !m.is_baby() => return GIVE,
        ty::MOOSHROOM if BOWL.is(item.id) && !m.is_baby() => return MOOSTEW,
        ty::MOOSHROOM if animal::is_shears(item.id) => return if m.is_baby() { "" } else { MOOSHEAR },
        ty::SHEEP if animal::is_shears(item.id) => return if !animal::sheep_sheared(m) && !m.is_baby() { SHEAR } else { "" },
        ty::SHEEP if animal::sheep_takes_dye(m, item) => return DYE,
        ty::BOGGED => return if animal::is_shears(item.id) && !mob::kinds::skeleton::sheared(m) { SHEAR } else { "" },
        // (Mojang's server shows nothing once the creeper hisses, which it does beside a player.)
        ty::CREEPER => return if mob::kinds::creeper::lights(item) && !mob::kinds::creeper::is_ignited(m) { IGNITE } else { "" },
        ty::PIGLIN => return if mob::kinds::piglin::can_admire(m, item) { BARTER } else { "" },
        ty::ZOMBIE_VILLAGER => return if mob::kinds::zombie_villager::curable(m, item) { CURE } else { "" },
        // An iron ingot mends a hurt iron golem; shears take a snow golem's pumpkin off.
        ty::IRON_GOLEM => return if IRON_INGOT.is(item.id) && m.health < m.max_health() { REPAIR } else { "" },
        ty::SNOW_GOLEM => {
            return if animal::is_shears(item.id) && mob::kinds::snow_golem::has_pumpkin(m) && m.alive() { SHEAR } else { "" };
        }
        // Take what it carries, its flower, the wax or the rust off it, or wax it.
        ty::COPPER_GOLEM => {
            let waxed = copper_golem::waxed(m);
            return if item.is_empty() {
                if copper_golem::carried(m).is_empty() { "" } else { DROP_ITEM }
            } else if animal::is_shears(item.id) {
                if copper_golem::has_flower(m) { SHEAR } else { "" }
            } else if copper_golem::is_honeycomb(item) {
                if waxed { "" } else { WAX_ON }
            } else if copper_golem::is_axe(item) && waxed {
                WAX_OFF
            } else if copper_golem::is_axe(item) && copper_golem::weather(m) > 0 {
                SCRAPE
            } else {
                ""
            };
        }
        // Hand it an item, or take one back.
        ty::ALLAY => return if mob::kinds::allay::duplicates(m, item) || mob::kinds::allay::hand(m).is_empty() != item.is_empty() { ALLAY } else { "" },
        ty::TADPOLE => return if mob::kinds::tadpole::eats(m, item) || animal::golden_dandelion_works(m, item) { FEED } else { "" },
        // Flowers that harm a bee, which it takes all the same.
        ty::BEE if mob::kinds::bee::flower_effect(item).is_some() => return FEED,
        // Mojang's server shows no button for a fish and a water bucket.
        ty::DOLPHIN if !item.is_empty() && mob::kinds::dolphin::FISHES.has(item.id) => return FEED,
        ty::HORSE | ty::DONKEY | ty::MULE | ty::SKELETON_HORSE | ty::ZOMBIE_HORSE | ty::LLAMA | ty::TRADER_LLAMA => {
            return horse_text(m, item, sneaking, food);
        }
        ty::HAPPY_GHAST => return ghast_text(m, item, sneaking, food),
        ty::NAUTILUS | ty::ZOMBIE_NAUTILUS => return nautilus_text(m, item, sneaking, food, feeds),
        ty::CAMEL | ty::CAMEL_HUSK => return camel_text(m, item, sneaking, food),
        ty::PIG | ty::STRIDER => {
            if !food && !m.equipment[mob::slot::SADDLE].is_empty() && m.passengers.is_empty() && !sneaking && !m.is_baby() {
                return MOUNT;
            }
            if feeds {
                return FEED;
            }
            if SADDLE.is(item.id) && m.equipment[mob::slot::SADDLE].is_empty() && !m.is_baby() {
                return SADDLE_UP;
            }
            return "";
        }
        // Blocks go in and out of a grown sulfur cube, until it is lit.
        ty::SULFUR_CUBE if !m.is_baby() => {
            let inside = m.equipment[mob::slot::BODY].id;
            return if sulfur_cube::primed(m) || item.is_empty() {
                ""
            } else if animal::is_shears(item.id) {
                if inside != 0 { TAKE_SULFUR_CUBE } else { "" }
            } else if sulfur_cube::can_explode(m) && matches!(item.info().name, "flint_and_steel" | "fire_charge") {
                IGNITE
            } else if sulfur_cube::swallowable(item.id) && item.id != inside {
                GIVE_SULFUR_CUBE
            } else {
                ""
            };
        }
        ty::SULFUR_CUBE => return if feeds { FEED } else { "" },
        ty::VILLAGER | ty::WANDERING_TRADER => {
            let busy = mob::kinds::villager::trading(m).is_some() || mob::sleep::sleeping(m);
            return if !busy && !m.is_baby() { TRADE } else { "" };
        }
        ty::WOLF | ty::CAT | ty::PARROT if !m.tame() => {
            let tames = match m.ty {
                ty::WOLF => BONE.is(item.id),
                ty::PARROT => PARROT_FOOD.has(item.id),
                _ => food,
            };
            return if tames {
                TAME
            } else if food || feeds {
                FEED
            } else {
                ""
            };
        }
        ty::WOLF | ty::CAT | ty::PARROT => {
            // A tame pet: its owner dyes its collar and dresses a wolf; food heals or
            // breeds it; its owner's empty click sits it down or stands it up.
            let own = m.owner == Some(player);
            if own && mob::kinds::wolf::takes_dye(m, item) {
                return DYE;
            }
            if own && mob::kinds::wolf::takes_armor(m, item) {
                return EQUIP_WOLF_ARMOR;
            }
            if own && mob::kinds::wolf::mends_armor(m, item) {
                return REPAIR_WOLF_ARMOR;
            }
            if food {
                return FEED;
            }
            if own && item.is_empty() {
                return if m.sitting { STAND } else { SIT };
            }
            return "";
        }
        _ => {}
    }
    if m.t.is_a(base::ANIMAL) && (feeds || animal::golden_dandelion_works(m, item)) { FEED } else { "" }
}
