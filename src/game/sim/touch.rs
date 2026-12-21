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
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::{self, Mob};
use crate::game::player::Touch;

static LEAD: ItemRef = ItemRef::new("lead");
static NAME_TAG: ItemRef = ItemRef::new("name_tag");
static BUCKET: ItemRef = ItemRef::new("bucket");
static BOWL: ItemRef = ItemRef::new("bowl");
static SADDLE: ItemRef = ItemRef::new("saddle");
static BONE: ItemRef = ItemRef::new("bone");
static IRON_INGOT: ItemRef = ItemRef::new("iron_ingot");
static PARROT_FOOD: ItemTag = ItemTag::new("parrot_food");

/// How often the button is worked out again while a player keeps pointing at something
/// (what they hold, sneaking and the entity itself change under it).
const REFRESH_TICKS: u64 = 4;

const RIDE_BOAT: &str = "action.interact.ride.boat";
const RIDE_MINECART: &str = "action.interact.ride.minecart";
const RIDE_CUSHION: &str = "action.interact.ride.cushion";
const OPEN_CONTAINER: &str = "action.interact.opencontainer";
const LEASH: &str = "action.interact.leash";
const UNLEASH: &str = "action.interact.unleash";
const NAME: &str = "action.interact.name";
const SADDLE_UP: &str = "action.interact.saddle";
const MOUNT: &str = "action.interact.mount";
const MILK: &str = "action.interact.milk";
const SHEAR: &str = "action.interact.shear";
/// A mooshroom's mushrooms, and stew from it into a bowl.
const MOOSHEAR: &str = "action.interact.mooshear";
const MOOSTEW: &str = "action.interact.moostew";
const REPAIR: &str = "action.interact.repair";
const FEED: &str = "action.interact.feed";
/// Bamboo for a panda that is not after a mate: it sits down and eats it.
const GIVE: &str = "action.interact.give";
const TAME: &str = "action.interact.tame";
const SIT: &str = "action.interact.sit";
const STAND: &str = "action.interact.stand";
const TRADE: &str = "action.interact.trade";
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
        let text = self.interact_text(id, p.touch.target);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.touch.text != text {
            p.touch = Touch { target: p.touch.target, text };
            p.send(Event::InteractText { text });
        }
    }

    /// What a tap on `target` with the main hand would do, as Bedrock's button names it
    /// (empty: nothing, no button).
    pub(super) fn interact_text(&self, id: i32, target: i32) -> &'static str {
        let Some(p) = self.players.get(&id) else { return "" };
        if target == 0 || p.dead || p.gamemode == 3 {
            return "";
        }
        let Some(m) = self.mobs.list.get(&target).filter(|m| !m.removed && !m.dead) else { return "" };
        let item = &p.inv.slots[p.inv.selected];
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
        if !m.t.is_a(base::MOB) || !m.alive() {
            return "";
        }
        // Mob.checkAndHandleImportantInteractions: a named tag names the mob.
        if NAME_TAG.is(item.id) && item.component("custom_name").is_some() && m.t.has(mob::MobType::SAVE) {
            return NAME;
        }
        mob_text(m, item, sneaking, uuid)
    }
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
        ty::COW | ty::MOOSHROOM if BUCKET.is(item.id) && !m.is_baby() => return MILK,
        ty::PANDA if food && !feeds && !m.is_baby() => return GIVE,
        ty::MOOSHROOM if BOWL.is(item.id) && !m.is_baby() => return MOOSTEW,
        ty::MOOSHROOM if animal::is_shears(item.id) => return if m.is_baby() { "" } else { MOOSHEAR },
        ty::SHEEP if animal::is_shears(item.id) => return if !animal::sheep_sheared(m) && !m.is_baby() { SHEAR } else { "" },
        // An iron ingot mends a hurt iron golem; shears take a snow golem's pumpkin off.
        ty::IRON_GOLEM => return if IRON_INGOT.is(item.id) && m.health < m.max_health() { REPAIR } else { "" },
        ty::SNOW_GOLEM => {
            return if animal::is_shears(item.id) && mob::kinds::snow_golem::has_pumpkin(m) && m.alive() { SHEAR } else { "" };
        }
        // Flowers that harm a bee, which it takes all the same.
        ty::BEE if mob::kinds::bee::flower_effect(item).is_some() => return FEED,
        // Mojang's server shows no button for a fish and a water bucket.
        ty::DOLPHIN if !item.is_empty() && mob::kinds::dolphin::FISHES.has(item.id) => return FEED,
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
        ty::VILLAGER | ty::WANDERING_TRADER => {
            let busy = mob::kinds::villager::trading(m).is_some() || mob::sleep::sleeping(m);
            return if !busy && !m.is_baby() { TRADE } else { "" };
        }
        ty::WOLF | ty::CAT | ty::PARROT if !m.tame() => {
            let tames = match m.ty {
                ty::WOLF => BONE.is(item.id),
                ty::PARROT => PARROT_FOOD.has(item.id),
                // Mojang's server calls feeding a stray cat feeding.
                _ => false,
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
            // A tame pet: food heals or breeds it; its owner's empty click sits it down
            // or stands it up.
            if food {
                return FEED;
            }
            if m.owner == Some(player) && item.is_empty() {
                return if m.sitting { STAND } else { SIT };
            }
            return "";
        }
        _ => {}
    }
    if m.t.is_a(base::ANIMAL) && feeds { FEED } else { "" }
}
