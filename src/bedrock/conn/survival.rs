//! Bedrock survival: the server-authoritative inventory (item stack requests), health and
//! hunger attributes, death and respawn, item and experience-orb entities, equipment and the
//! combat and mining effects other players see.

use super::*;
use crate::bedrock::item;
use crate::game::inventory::{self, ReqSlot, StackAction};
use crate::game::menu::{MenuKind, WorkReq};
use crate::game::mob::gear;
use crate::game::{EntityKind, EntitySnapshot, ItemStack};
use crate::nbt::{Compound, Tag};

/// Internal slots plus the cursor at the end; the open screen's slots follow.
pub(super) const CURSOR: usize = inventory::SIZE;
pub(super) const TRACKED: usize = inventory::SIZE + 1;
/// Screen slots tracked for stack ids (a double chest has 54, plus the player's 36).
pub(super) const MENU_SLOTS: usize = 96;

/// What a MovePlayer does to the client's own player.
const MOVE_RESET: u8 = 1;
const MOVE_TELEPORT: u8 = 2;
const MOVE_ROTATION: u8 = 3;

/// How steeply somebody looked who goes to another dimension (`Conn::look_as_before`).
pub(super) struct LookKept {
    pitch: f32,
    /// The loading screen is gone.
    arrived: bool,
    /// For so many more of the client's inputs.
    inputs: u16,
}

const LOOK_AGAIN: u16 = 8;

impl LookKept {
    pub(super) fn new(pitch: f32) -> Self {
        Self { pitch, arrived: false, inputs: 1200 }
    }

    pub(super) fn arrive(&mut self) {
        (self.arrived, self.inputs) = (true, LOOK_AGAIN * 3);
    }
}

/// Bedrock `ContainerType` of a screen.
pub(super) fn container_type(kind: MenuKind) -> u8 {
    match kind {
        MenuKind::Inventory => 0xff,
        MenuKind::Crafting => 1, // workbench
        MenuKind::Chest(_) | MenuKind::Barrel | MenuKind::EnderChest | MenuKind::ShulkerBox => 0,
        MenuKind::Dispenser => 6,
        MenuKind::Dropper => 7,
        MenuKind::Hopper => 8,
        MenuKind::Furnace => 2,
        MenuKind::BrewingStand => 4,
        MenuKind::BlastFurnace => 27,
        MenuKind::Smoker => 28,
        MenuKind::Enchanting => 3,
        MenuKind::Anvil => 5,
        MenuKind::Grindstone => 26,
        MenuKind::Stonecutter => 29,
        MenuKind::Smithing => 33,
        MenuKind::Loom => 24,
        MenuKind::Cartography => 30,
        MenuKind::Beacon => 13,
        MenuKind::Crafter => 36,
        // Opened as the chest it is (`open_screen_event`).
        MenuKind::Playlist => 0,
        MenuKind::Merchant => 15, // trade
        MenuKind::Mount { .. } => CONTAINER_HORSE,
    }
}

/// A work block's input slots as Bedrock names them: (container, slot in the UI container),
/// in Java slot order.
fn work_ui(kind: MenuKind) -> &'static [(u8, u8)] {
    match kind {
        MenuKind::Stonecutter => &[(SLOT_STONECUTTER_INPUT, 3)],
        MenuKind::Smithing => &[(SLOT_SMITHING_TEMPLATE, 53), (SLOT_SMITHING_INPUT, 51), (SLOT_SMITHING_MATERIAL, 52)],
        MenuKind::Grindstone => &[(SLOT_GRINDSTONE_INPUT, 16), (SLOT_GRINDSTONE_ADDITIONAL, 17)],
        MenuKind::Anvil => &[(SLOT_ANVIL_INPUT, 1), (SLOT_ANVIL_MATERIAL, 2)],
        MenuKind::Enchanting => &[(SLOT_ENCHANTING_INPUT, 14), (SLOT_ENCHANTING_MATERIAL, 15)],
        MenuKind::Loom => &[(SLOT_LOOM_INPUT, 9), (SLOT_LOOM_DYE, 10), (SLOT_LOOM_MATERIAL, 11)],
        MenuKind::Cartography => &[(SLOT_CARTOGRAPHY_INPUT, 12), (SLOT_CARTOGRAPHY_ADDITIONAL, 13)],
        MenuKind::Beacon => &[(SLOT_BEACON_PAYMENT, 27)],
        // BDS: the payment goes into slots 4 and 5 of the UI container.
        MenuKind::Merchant => &[(SLOT_TRADE2_INGREDIENT_1, 4), (SLOT_TRADE2_INGREDIENT_2, 5)],
        _ => &[],
    }
}

/// The container name a storage screen's own slots go by in item stack requests (for
/// screens whose slots all share one name).
fn storage_name(kind: MenuKind) -> Option<u8> {
    match kind {
        MenuKind::Chest(_) | MenuKind::EnderChest | MenuKind::Dispenser | MenuKind::Dropper | MenuKind::Hopper => Some(SLOT_LEVEL_ENTITY),
        MenuKind::Barrel => Some(SLOT_BARREL),
        MenuKind::ShulkerBox => Some(SLOT_SHULKER_BOX),
        MenuKind::Crafter => Some(SLOT_CRAFTER),
        _ => None,
    }
}

/// Screens whose own slots are block inventory slots (one InventoryContent fills them).
fn block_screen(kind: MenuKind) -> bool {
    storage_name(kind).is_some() || kind.has_data() || matches!(kind, MenuKind::Mount { .. })
}

/// The container name of a block screen's own slot `i` (Java numbering).
fn slot_name(kind: MenuKind, i: usize) -> Option<u8> {
    if let Some(n) = storage_name(kind) {
        return (i < kind.own_count()).then_some(n);
    }
    if let MenuKind::Mount { mount, .. } = kind {
        return match mount_gear(mount).contains(&i) {
            true => Some(SLOT_HORSE_EQUIP),
            false => (gear::GEAR_SLOTS..kind.own_count()).contains(&i).then_some(SLOT_LEVEL_ENTITY),
        };
    }
    Some(match (kind, i) {
        (MenuKind::Furnace, 0) => SLOT_FURNACE_INGREDIENT,
        (MenuKind::BlastFurnace, 0) => SLOT_BLAST_FURNACE_INGREDIENT,
        (MenuKind::Smoker, 0) => SLOT_SMOKER_INGREDIENT,
        (k, 1) if k.is_furnace() => SLOT_FURNACE_FUEL,
        (k, 2) if k.is_furnace() => SLOT_FURNACE_RESULT,
        (MenuKind::BrewingStand, 0..=2) => SLOT_BREWING_RESULT,
        (MenuKind::BrewingStand, 3) => SLOT_BREWING_INPUT,
        (MenuKind::BrewingStand, 4) => SLOT_BREWING_FUEL,
        _ => return None,
    })
}

/// A block screen's own slot: Java index <-> Bedrock index. Only the brewing stand differs
/// (Bedrock puts the reagent first: reagent, three bottles, fuel), and mounts, whose Bedrock
/// screens leave out the gear slots they have no use for (`None`).
fn bedrock_index(kind: MenuKind, java: usize) -> Option<usize> {
    Some(match (kind, java) {
        (MenuKind::BrewingStand, 0..=2) => java + 1,
        (MenuKind::BrewingStand, 3) => 0,
        // The chest follows the gear the mount has room for.
        (MenuKind::Mount { mount, .. }, gear::GEAR_SLOTS..) => java - gear::GEAR_SLOTS + mount_gear(mount).len(),
        (MenuKind::Mount { mount, .. }, _) => return mount_gear(mount).iter().position(|&g| g == java),
        _ => java,
    })
}

fn java_index(kind: MenuKind, bedrock: usize) -> usize {
    match (kind, bedrock) {
        (MenuKind::BrewingStand, 1..=3) => bedrock - 1,
        (MenuKind::BrewingStand, 0) => 3,
        (MenuKind::Mount { mount, .. }, b) if b >= mount_gear(mount).len() => b + gear::GEAR_SLOTS - mount_gear(mount).len(),
        (MenuKind::Mount { mount, .. }, b) => mount_gear(mount)[b],
        _ => bedrock,
    }
}

/// Which of a mount's gear slots (0 saddle, 1 armour or carpet) its Bedrock kind has.
fn mount_gear(mount: u16) -> &'static [usize] {
    use crate::game::mob::types_gen::id;
    match mount {
        id::LLAMA | id::TRADER_LLAMA => &[1],
        id::HORSE | id::ZOMBIE_HORSE | id::NAUTILUS | id::ZOMBIE_NAUTILUS => &[0, 1],
        _ => &[0],
    }
}

/// What BDS tells the client about a mount's gear slots (`UpdateEquip`): what goes into each,
/// and the item drawn in it while it is empty.
fn mount_slots_nbt(mount: u16) -> Compound {
    use crate::game::mob::types_gen::id;
    const HORSE: [&str; 6] = ["leather_horse_armor", "iron_horse_armor", "horsearmorgold", "horsearmordiamond", "copper_horse_armor", "netherite_horse_armor"];
    const NAUTILUS: [&str; 5] = ["copper_nautilus_armor", "iron_nautilus_armor", "golden_nautilus_armor", "diamond_nautilus_armor", "netherite_nautilus_armor"];
    let item = |name: &str, any: bool| {
        let mut c = Compound::new();
        if any {
            c.insert("Aux", Tag::Short(32767));
        }
        c.insert("Name", Tag::String(format!("minecraft:{name}")));
        Tag::Compound(c)
    };
    let slots = mount_gear(mount).iter().map(|&slot| {
        let (accepted, drawn): (&[&str], &str) = match mount {
            _ if slot == 0 => (&["saddle"], "saddle"),
            id::LLAMA | id::TRADER_LLAMA => (&["carpet"], "carpet"),
            id::HORSE | id::ZOMBIE_HORSE => (&HORSE, "horsearmoriron"),
            _ => (&NAUTILUS, "nautilusarmor"),
        };
        let accepted = accepted.iter().map(|n| {
            let mut c = Compound::new();
            c.insert("slotItem", item(n, *n != "carpet"));
            Tag::Compound(c)
        });
        let mut c = Compound::new();
        c.insert("acceptedItems", Tag::List(10, accepted.collect()));
        c.insert("item", item(drawn, true));
        c.insert("slotNumber", Tag::Int(slot as i32));
        Tag::Compound(c)
    });
    let mut c = Compound::new();
    c.insert("slots", Tag::List(10, slots.collect()));
    c
}

/// A screen's own slot -> InventorySlot window and slot (None for slots the client keeps
/// itself, such as the crafting result).
fn menu_window_slot(kind: MenuKind, window: u8, i: usize) -> Option<(u32, u32)> {
    match kind {
        // The table's 3×3 grid lives in the UI container at 32..41.
        MenuKind::Crafting if (1..10).contains(&i) => Some((WINDOW_UI, 31 + i as u32)),
        _ if kind.is_work() => work_ui(kind).get(i).map(|&(_, ui)| (WINDOW_UI, ui as u32)),
        // The crafter's result preview is slot 50 of its own window (as Geyser does).
        MenuKind::Crafter if i == 45 => Some((window as u32, 50)),
        _ if block_screen(kind) && i < kind.own_count() => Some((window as u32, bedrock_index(kind, i)? as u32)),
        _ => None,
    }
}

/// Names the enchanting table shows in the Standard Galactic Alphabet (they mean nothing).
const ENCHANT_WORDS: [&str; 8] = [
    "the elements ",
    "free inside creature ",
    "bless galvanize ",
    "abyss imbue range ",
    "elder shrink ",
    "spirit fire scrolls ",
    "light klaatu ",
    "sphere earth thaumaturgy ",
];

/// Base entity flags for a player body.
pub(super) const PLAYER_FLAGS: i64 =
    (1 << FLAG_SHOW_NAME) | (1 << FLAG_CLIMB) | (1 << FLAG_BREATHING) | (1 << FLAG_HAS_COLLISION) | (1 << FLAG_HAS_GRAVITY);

/// A player's full breath, in ticks.
pub(super) const MAX_AIR: i32 = 300;
/// Actor data key: how strongly the powder snow overlay shows (0..1).
const KEY_FREEZING_EFFECT_STRENGTH: u32 = 120;
const KEY_AIR: u32 = 7;
/// Actor data keys for players: their flags (bit 1: asleep) and the bed they sleep in.
const KEY_PLAYER_FLAGS: u32 = 26;
const KEY_BED_POSITION: u32 = 28;
/// Actor data keys of the interact button of touch screens: its text, and a byte beside
/// it (gophertunnel's name for key 141, FireworkShooterID, is out of date).
const KEY_INTERACT_TEXT: u32 = 100;
const KEY_LAST_DEATH_POS: u32 = 127;
const KEY_LAST_DEATH_DIMENSION: u32 = 128;
const KEY_HAS_DIED: u32 = 129;
const KEY_INTERACT_BUTTON: u32 = 141;
const PLAYER_FLAG_SLEEP: u8 = 2;
/// Actor data type of block positions.
const META_T_POS: u32 = 6;
const META_NAME: u32 = 4;
const META_ALWAYS_SHOW_NAME: u32 = 81;
const SET_SPAWN_POSITION_ID: u32 = 43;
/// Bedrock draws falling blocks and lit TNT around their middles, so far above their feet.
const BLOCK_MIDDLE: f64 = 0.49;
/// What goes further than this in one tick was put there.
const LEAP: f32 = 8.0;
/// The sides of an orb's box, and of a falling block's and lit TNT's.
const ORB_SIZE: f32 = 0.25;
const BLOCK_SIZE: f32 = 0.98;

/// An item, orb, falling block or lit TNT as this client has it.
pub(super) struct Thing {
    /// Where it was last told to be, so far above its feet.
    at: [f32; 3],
    rise: f64,
}

/// Shivers, as all do who are frozen through (`isFullyFrozen`, after so many ticks).
const FLAG_SHAKING: i64 = 40;
const FULLY_FROZEN: i32 = 140;

/// The flags of a player body: visible effects, burning, using an item, and whether it holds
/// its breath (the client shows the bubble bar while the flag is off).
pub(super) fn body_flags(look: &crate::game::effect::Look, using: bool, sneaking: bool, air: i32) -> i64 {
    // (Fire Resistance puts the flames out on Bedrock, and nobody reads an unseen player's name.)
    let burns = look.on_fire && !look.fireproof;
    let mut f = PLAYER_FLAGS | (look.invisible as i64) << FLAG_INVISIBLE | (burns as i64) << FLAG_ON_FIRE | (look.gliding as i64) << FLAG_GLIDING;
    f |= (look.fireproof as i64) << FLAG_FIRE_IMMUNE;
    if look.invisible {
        f &= !(1 << FLAG_SHOW_NAME);
    }
    if using {
        f |= 1 << FLAG_USING_ITEM;
    }
    if sneaking {
        f |= 1 << FLAG_SNEAKING;
    }
    if air < MAX_AIR {
        f &= !(1 << FLAG_BREATHING);
    }
    if look.frozen >= FULLY_FROZEN {
        f |= 1 << FLAG_SHAKING;
    }
    f
}

/// Actor data key of the flags from 64 up, and the ones of them every player body carries
/// on Mojang's server: HiddenWhenInvisible (89) and PushTowardsClosestSpace (109).
pub(super) const KEY_FLAGS_TWO: u32 = 92;
pub(super) const PLAYER_FLAGS_TWO: i64 = 1 << (89 - 64) | 1 << (109 - 64);
/// Crawling (114): a player lying flat outside water, in a gap too low to crouch in.
/// Lies in a bed.
pub(super) const FLAG2_SLEEPING: i64 = 76 - 64;
const FLAG2_CRAWLING: i64 = 114 - 64;
/// Swimming (57), the flag Bedrock draws a swimming player from.
const FLAG_SWIMMING: i64 = 57;
/// Moving (34): Mojang's server sets it while a player's steps are more than a hundredth
/// of a block (stance.rs).
const FLAG_MOVING: i64 = 34;
/// Blocking (72) and TransitionBlocking (73): Mojang's server raises both when a Bedrock
/// player sneaks (its sneak raises a shield), with or without a shield. TransitionBlocking
/// goes off again two ticks after a shield moved; with no shield in hand it stays on.
pub(super) const FLAG2_BLOCKING: i64 = 72 - 64;
const FLAG2_TRANSITION_BLOCKING: i64 = 73 - 64;
/// Its shield stopped a blow (BDS sets the one for a damaged shield, 75, with it, also when the shield is new).
const FLAGS2_GUARDED: i64 = 1 << (74 - 64) | 1 << (75 - 64);
pub(super) const KEY_SCALE: u32 = 38;
pub(super) const KEY_WIDTH: u32 = 53;
pub(super) const KEY_HEIGHT: u32 = 54;

/// Another player's body as a Bedrock client draws it: the flags, with its pose (Bedrock
/// draws a crouch, a sprint, a swim and a crawl from flags rather than from a pose), the
/// flags above 63, and the size of the box the pose gives it (0.6 x 1.5 crouching, 0.6 x
/// 0.6 swimming, crawling or gliding). `acting`: bit 0 using an item, bit 1 spinning,
/// bit 2 holding up a shield. `bedrock`: the player plays Bedrock (its sneak blocks); `turning`: TransitionBlocking is on.
pub(super) struct Body {
    pub flags: i64,
    pub flags2: i64,
    pub width: f32,
    pub height: f32,
}

impl Body {
    /// What a SetActorData of it carries, with the visible effects.
    /// In the order of their keys: flags (0), width (53), height (54), flags from 64 (92),
    /// visible effects (131).
    pub fn key(&self, effects: i64) -> [i64; 5] {
        [self.flags, self.width.to_bits() as i64, self.height.to_bits() as i64, self.flags2, effects]
    }
}

/// Another player's body as one client knows it: whether it uses an item (bit 0) or spins
/// (bit 1) or holds up a shield (bit 2), which hands hold one, and the data last sent, so an update only goes out when the client would see a
/// difference (a Java player's sneak key shows a tick before its crouch, and only to Java),
/// whether TransitionBlocking is on, and what it holds.
#[derive(Default)]
pub(super) struct Shown {
    pub acting: u8,
    pub shields: [bool; 2],
    pub equipment: Option<Box<[ItemStack; 6]>>,
    pub turning: bool,
    /// Its shield stopped a blow this very tick.
    pub guarded: bool,
    /// Its shield was put down, and rests.
    pub rests: bool,
    pub sent: Option<[i64; 5]>,
}

impl Shown {
    /// Its shield goes up or down: whether TransitionBlocking is on, and what follows when.
    fn turn(&mut self, id: i32, blocking: bool, turns: &mut Vec<(Instant, i32, ShieldTurn)>) {
        if self.sent.is_none_or(|s| (s[3] & 1 << FLAG2_BLOCKING != 0) == blocking) {
            return;
        }
        self.turning = true;
        if self.shields != [false; 2] {
            self.turning = blocking;
            turns.retain(|t| t.1 != id || !matches!(t.2, ShieldTurn::Turning(_)));
            let now = Instant::now();
            if !blocking {
                turns.push((now + Duration::from_millis(50), id, ShieldTurn::Turning(true)));
            }
            turns.push((now + Duration::from_millis(100), id, ShieldTurn::Turning(false)));
        }
    }
}

/// What a shield does a little later.
pub(super) enum ShieldTurn {
    /// TransitionBlocking goes on or off.
    Turning(bool),
    /// The blow it stopped is over.
    Unstruck,
    /// It has rested.
    Rested,
}

/// Whether it blocks: a Bedrock player by sneaking or sitting on something, a Java player by
/// using a shield.
pub(super) fn blocks(look: &crate::game::effect::Look, acting: u8, bedrock: bool) -> bool {
    if bedrock { acting & ACTING_SITS != 0 || look.stance.pose == crate::game::stance::pose::CROUCHING } else { acting & ACTING_BLOCKS != 0 }
}

/// Whether it lies in a bed. Such a player is told of by a place just above the mattress
/// (`eyes`), not by where the eyes of one who stands are.
pub(super) fn lies(look: &crate::game::effect::Look) -> bool {
    look.stance.pose == crate::game::stance::pose::SLEEPING
}

/// How big a player is told to be (the `scale` attribute).
pub(super) fn scale_of(p: &crate::game::PlayerSnapshot) -> f32 {
    p.attrs.iter().find(|a| a.id == crate::game::attribute::SCALE).map_or(1.0, |a| a.value() as f32)
}

const ACTING_USES: u8 = 1;
const ACTING_SPINS: u8 = 2;
const ACTING_BLOCKS: u8 = 4;
/// Only told to `blocks` and `other_body`: who sits is known by the seats.
const ACTING_SITS: u8 = 8;

pub(super) fn other_body(look: &crate::game::effect::Look, acting: u8, bedrock: bool, turning: bool) -> Body {
    use crate::game::stance;
    let st = look.stance;
    let crouching = st.pose == stance::pose::CROUCHING;
    let mut flags = body_flags(look, acting & ACTING_USES != 0, crouching, MAX_AIR);
    flags |= (st.sprinting as i64) << FLAG_SPRINTING | (st.swimming as i64) << FLAG_SWIMMING | (st.moving as i64) << FLAG_MOVING;
    flags |= ((acting & ACTING_SPINS != 0) as i64) << FLAG_DAMAGE_NEARBY_MOBS;
    let blocking = blocks(look, acting, bedrock);
    let flags2 = PLAYER_FLAGS_TWO
        | (st.crawling() as i64) << FLAG2_CRAWLING
        | (lies(look) as i64) << FLAG2_SLEEPING
        | (blocking as i64) << FLAG2_BLOCKING
        | (turning as i64) << FLAG2_TRANSITION_BLOCKING;
    // Mojang's server makes a crouching player 1.49 high.
    let height = if st.pose == stance::pose::CROUCHING { 1.49 } else { stance::height(st.pose) as f32 };
    Body { flags, flags2, width: stance::width(st.pose) as f32, height }
}

/// What a stack request slot means: the slot itself, and the container the client named.
#[derive(Clone, Copy)]
pub(super) struct Named {
    slot: ReqSlot,
    container: u8,
    index: u8,
}

/// Bedrock container slot -> Flint slot, with screen `screen` open.
fn req_slot(container: u8, slot: u8, screen: Option<MenuKind>) -> Option<ReqSlot> {
    Some(match container {
        SLOT_CRAFTING_INPUT if screen == Some(MenuKind::Crafting) && (32..41).contains(&slot) => ReqSlot::Menu(slot - 31),
        c if screen.is_some_and(|k| work_ui(k).contains(&(c, slot))) => ReqSlot::Menu(work_ui(screen.unwrap()).iter().position(|&x| x == (c, slot)).unwrap() as u8),
        c if screen.is_some_and(|k| block_screen(k) && (slot as usize) < k.own_count() && same_name(slot_name(k, java_index(k, slot as usize)), c)) => {
            ReqSlot::Menu(java_index(screen.unwrap(), slot as usize) as u8)
        }
        SLOT_HOTBAR | SLOT_INVENTORY | SLOT_COMBINED_INVENTORY if (slot as usize) < inventory::MAIN_END => ReqSlot::Slot(slot),
        SLOT_ARMOR => ReqSlot::Slot(match slot {
            0 => inventory::HEAD,
            1 => inventory::CHEST,
            2 => inventory::LEGS,
            3 => inventory::FEET,
            _ => return None,
        } as u8),
        SLOT_OFFHAND => ReqSlot::Slot(inventory::OFFHAND as u8),
        SLOT_CURSOR => ReqSlot::Cursor,
        SLOT_CRAFTING_INPUT if (28..32).contains(&slot) => ReqSlot::Slot((inventory::CRAFT + (slot - 28) as usize) as u8),
        SLOT_CREATED_OUTPUT => ReqSlot::Created,
        _ => return None,
    })
}

/// Flint slot -> the container and index a response names by default.
fn default_container(s: ReqSlot, screen: Option<MenuKind>) -> (u8, u8) {
    match s {
        ReqSlot::Menu(i) => match screen {
            Some(MenuKind::Crafting) if (1..10).contains(&i) => (SLOT_CRAFTING_INPUT, 31 + i),
            Some(k) if k.is_work() => work_ui(k).get(i as usize).copied().unwrap_or((SLOT_CREATED_OUTPUT, 50)),
            Some(k) if block_screen(k) => (slot_name(k, i as usize).unwrap_or(SLOT_LEVEL_ENTITY), bedrock_index(k, i as usize).unwrap_or(i as usize) as u8),
            _ => (SLOT_CRAFTING_INPUT, 0),
        },
        ReqSlot::Slot(i) => match i as usize {
            i @ 0..9 => (SLOT_HOTBAR, i as u8),
            i @ 9..36 => (SLOT_INVENTORY, i as u8),
            inventory::HEAD => (SLOT_ARMOR, 0),
            inventory::CHEST => (SLOT_ARMOR, 1),
            inventory::LEGS => (SLOT_ARMOR, 2),
            inventory::FEET => (SLOT_ARMOR, 3),
            inventory::OFFHAND => (SLOT_OFFHAND, 1),
            i => (SLOT_CRAFTING_INPUT, (28 + i.saturating_sub(inventory::CRAFT)) as u8),
        },
        ReqSlot::Cursor => (SLOT_CURSOR, 0),
        ReqSlot::Created => (SLOT_CREATED_OUTPUT, 50),
    }
}

/// Whether a container name a client used fits the expected one (the three furnaces'
/// ingredient names are taken for one another).
fn same_name(want: Option<u8>, got: u8) -> bool {
    const INGREDIENTS: [u8; 3] = [SLOT_FURNACE_INGREDIENT, SLOT_BLAST_FURNACE_INGREDIENT, SLOT_SMOKER_INGREDIENT];
    match want {
        // The crafter's grid goes by its own name or the generic block container's.
        Some(SLOT_CRAFTER) => got == SLOT_CRAFTER || got == SLOT_LEVEL_ENTITY,
        Some(w) => w == got || (INGREDIENTS.contains(&w) && INGREDIENTS.contains(&got)),
        None => false,
    }
}

/// The window and slot of what is worn on the chest.
const ON_CHEST: (u32, usize) = (WINDOW_ARMOUR, 1);

/// Tracked index (internal slot, or CURSOR) -> InventorySlot window and slot.
fn window_slot(i: usize) -> Option<(u32, u32)> {
    Some(match i {
        0..36 => (WINDOW_INVENTORY, i as u32),
        inventory::HEAD => (WINDOW_ARMOUR, 0),
        inventory::CHEST => (WINDOW_ARMOUR, 1),
        inventory::LEGS => (WINDOW_ARMOUR, 2),
        inventory::FEET => (WINDOW_ARMOUR, 3),
        inventory::OFFHAND => (WINDOW_OFFHAND, 0),
        i if (inventory::CRAFT..inventory::RESULT).contains(&i) => (WINDOW_UI, (28 + i - inventory::CRAFT) as u32),
        CURSOR => (WINDOW_UI, 0),
        _ => return None,
    })
}

fn tracked(s: ReqSlot) -> Option<usize> {
    match s {
        ReqSlot::Slot(i) => Some(i as usize),
        ReqSlot::Menu(i) => ((i as usize) < MENU_SLOTS).then_some(TRACKED + i as usize),
        ReqSlot::Cursor => Some(CURSOR),
        ReqSlot::Created => None,
    }
}

fn custom_name(s: &ItemStack) -> String {
    let mut out = String::new();
    if let Some(crate::nbt::Tag::String(n)) = s.component("custom_name") {
        out.push_str(n);
    } else if let Some(crate::nbt::Tag::Compound(c)) = s.component("custom_name") {
        out.push_str(c.str("text").unwrap_or(""));
    }
    out
}

/// Skip a `StackRequestItemDescriptorCount` (auto-craft ingredients: the server checks
/// what was consumed instead).
fn skip_descriptor_count(r: &mut Reader) -> DResult<()> {
    let v = r.uvar()?;
    r.u8()?;
    match v {
        0 => {}
        1 => {
            r.str(256)?;
            r.zz32()?;
        }
        2 => {
            r.str(4096)?;
            r.i16_le()?;
        }
        3 => {
            r.str(256)?;
        }
        _ => return Err(DecodeError("bad item descriptor")),
    }
    r.u16_le()?;
    Ok(())
}

/// Skip a `StackRequestItem` (deprecated craft results: informational only).
fn skip_request_item(r: &mut Reader) -> DResult<()> {
    let v = r.uvar()?;
    r.u8()?;
    match v {
        0 => {}
        1 => {
            r.str(256)?;
            r.zz32()?;
        }
        _ => return Err(DecodeError("bad stack request item")),
    }
    r.i16_le()?;
    r.uvar()?;
    let n = r.uvar()? as usize;
    r.skip(n)?;
    Ok(())
}

/// A slot of a request: its container, the index in it, and for a dynamic container (a
/// bundle) its id.
fn read_slot_info(r: &mut Reader) -> DResult<(u8, u8, Option<u32>)> {
    let container = r.u8()?;
    let dynamic = if r.bool()? { Some(r.u32_le()?) } else { None };
    let slot = r.u8()?;
    r.i32_le()?; // stack network id: the server's own contents decide
    Ok((container, slot, dynamic))
}

impl Conn {
    // ---------- inventory sync ----------

    /// The stack network id for what a slot now holds: kept while the same item only changes
    /// count, new when the item changes, none when empty.
    fn stack_id(&mut self, i: usize, s: &ItemStack) -> i32 {
        let (old, old_id) = &self.inv[i];
        let id = if s.is_empty() {
            0
        } else if !old.is_empty() && *old_id != 0 && (old.stacks_with(s) || self.bundle_same(old, s)) {
            *old_id
        } else {
            self.next_stack_id += 1;
            self.next_stack_id
        };
        self.inv[i] = (s.clone(), id);
        self.bundle_track(i, s, id);
        id
    }

    /// Tracked index -> the window and slot an InventorySlot names it by.
    pub(super) fn tracked_window_slot(&self, i: usize) -> Option<(u32, u32)> {
        match i.checked_sub(TRACKED) {
            Some(m) => self.screen.and_then(|(window, kind)| menu_window_slot(kind, window, m)),
            None => window_slot(i),
        }
    }

    pub(super) fn inventory_event(&mut self, slots: &[(u8, ItemStack)], cursor: Option<&ItemStack>) {
        if slots.len() >= inventory::SIZE {
            // Everything (join, respawn, resync): whole windows.
            let mut all: Vec<ItemStack> = vec![ItemStack::EMPTY; inventory::SIZE];
            for (i, s) in slots {
                if let Some(x) = all.get_mut(*i as usize) {
                    *x = s.clone();
                }
            }
            let main: Vec<(ItemStack, i32)> = (0..inventory::MAIN_END).map(|i| (all[i].clone(), self.stack_id(i, &all[i]))).collect();
            self.inventory_content(WINDOW_INVENTORY, &main);
            let off = vec![(all[inventory::OFFHAND].clone(), self.stack_id(inventory::OFFHAND, &all[inventory::OFFHAND]))];
            self.inventory_content(WINDOW_OFFHAND, &off);
            let mut armor: Vec<(ItemStack, i32)> = [inventory::HEAD, inventory::CHEST, inventory::LEGS, inventory::FEET]
                .into_iter()
                .map(|i| (all[i].clone(), self.stack_id(i, &all[i])))
                .collect();
            // The fifth place is what animals wear on their bodies.
            armor.push((ItemStack::EMPTY, 0));
            self.inventory_content(WINDOW_ARMOUR, &armor);
            for i in inventory::CRAFT..inventory::RESULT {
                self.inventory_slot(i, &all[i]);
            }
        } else {
            for (i, s) in slots {
                self.inventory_slot(*i as usize, s);
            }
            self.hands_swapped(slots);
        }
        if let Some(c) = cursor {
            self.inventory_slot(CURSOR, c);
        }
        self.bundle_flush();
    }

    /// Mojang's server tells who swaps the two hands what each holds now, after the slots.
    fn hands_swapped(&mut self, slots: &[(u8, ItemStack)]) {
        if !self.hands_swap || !slots.iter().any(|(i, _)| *i as usize == inventory::OFFHAND) {
            return;
        }
        self.hands_swap = false;
        let hotbar = self.hotbar;
        let hands = [(hotbar as usize, hotbar, 0), (inventory::OFFHAND, 1, WINDOW_OFFHAND as u8)];
        for (i, slot, window) in hands {
            let stack = self.inv[i].0.clone();
            let id = self.id as u64;
            self.send(MOB_EQUIPMENT, |b| {
                b.uvar64(id);
                item::write_instance(b, &stack, 0);
                b.u8(slot);
                b.u8(hotbar);
                b.u8(window);
            });
        }
    }

    fn inventory_content(&mut self, window: u32, items: &[(ItemStack, i32)]) {
        let items: Vec<_> = items.iter().map(|(s, id)| (s, *id, self.bundle_tag(*id))).collect();
        self.window_content(window, &items);
    }

    /// A whole window: each stack with its stack network id and, for a bundle, its own id.
    fn window_content(&mut self, window: u32, items: &[(&ItemStack, i32, Option<u32>)]) {
        self.send(INVENTORY_CONTENT, |b| {
            b.uvar(window);
            b.uvar(items.len() as u32);
            for (i, (s, id, bundle)) in items.iter().enumerate() {
                match (window, i) {
                    ON_CHEST => item::wings::write_on_chest(b, s, *id),
                    _ => item::write_instance_bundle(b, s, *id, *bundle),
                }
            }
            b.u8(0); // full container name: id
            b.bool(false); // no dynamic id
            item::write_instance(b, &ItemStack::EMPTY, 0); // storage item
        });
    }

    fn inventory_slot(&mut self, i: usize, s: &ItemStack) {
        let Some((window, slot)) = window_slot(i) else { return };
        // A bundle that only changed inside is not sent again: its contents are (bundle.rs).
        let inside = self.bundle_known(i).is_some() && self.bundle_same(&self.inv[i].0, s);
        let id = self.stack_id(i, s);
        if inside {
            return;
        }
        let bundle = self.bundle_tag(id);
        self.window_slot_event(window, slot, s, id, bundle);
    }

    /// One slot of a window. The off hand is sent as its whole window, as Geyser does: the
    /// client takes no notice of a single slot there, and showed what the server had put in
    /// it only after joining again.
    pub(super) fn window_slot_event(&mut self, window: u32, slot: u32, s: &ItemStack, id: i32, bundle: Option<u32>) {
        if window == WINDOW_OFFHAND {
            return self.window_content(window, &[(s, id, bundle)]);
        }
        self.send(INVENTORY_SLOT, |b| {
            b.uvar(window);
            b.uvar(slot);
            b.bool(false); // no container name
            b.bool(false); // no storage item
            match (window, slot as usize) {
                ON_CHEST => item::wings::write_on_chest(b, s, id),
                _ => item::write_instance_bundle(b, s, id, bundle),
            }
        });
    }

    pub(super) fn select_slot_event(&mut self, slot: u8) {
        self.send(PLAYER_HOT_BAR, |b| {
            b.uvar(slot as u32);
            b.u8(0);
            b.bool(true);
        });
    }

    // ---------- item stack requests ----------

    /// ItemStackRequest packet (several requests) or the one inside PlayerAuthInput.
    pub(super) fn stack_requests(&mut self, r: &mut Reader) -> DResult<()> {
        let n = r.uvar()?.min(64);
        for _ in 0..n {
            if !self.stack_request(r)? {
                break; // could not parse past an unsupported action
            }
        }
        Ok(())
    }

    /// One request. Returns false when the rest of the packet cannot be parsed.
    pub(super) fn stack_request(&mut self, r: &mut Reader) -> DResult<bool> {
        let req = r.zz32()?;
        let n = r.uvar()?.min(64);
        let mut actions = Vec::new();
        let mut named = Vec::new();
        let mut refuse = false;
        let mut anvil_name: Option<(usize, i32)> = None;
        let mut bundles = super::bundle::Pending::default();
        let screen = self.screen.map(|(_, k)| k);
        let name = |c: u8, s: u8, named: &mut Vec<Named>| -> Option<ReqSlot> {
            let slot = req_slot(c, s, screen)?;
            named.push(Named { slot, container: c, index: s });
            Some(slot)
        };
        for _ in 0..n {
            let variant = r.uvar()?;
            r.u8()?; // legacy id
            // The two removed container actions (7, 8) are skipped in the variant numbering.
            let id = if variant >= 7 { variant + 2 } else { variant };
            match id {
                0 | 1 => {
                    let count = r.u8()?;
                    let (sc, ss, sd) = read_slot_info(r)?;
                    let (dc, ds, dd) = read_slot_info(r)?;
                    if sc == super::bundle::SLOT_DYNAMIC || dc == super::bundle::SLOT_DYNAMIC {
                        // Into or out of a bundle, whose contents are a container (bundle.rs).
                        let into = dc == super::bundle::SLOT_DYNAMIC;
                        let other = if into { name(sc, ss, &mut named) } else { name(dc, ds, &mut named) };
                        let (id, slot) = if into { (dd, ds) } else { (sd, ss) };
                        match self.bundle_action(count, other, id, slot, into, &mut bundles) {
                            Some((holder, a)) => {
                                // Named in the request's order: the source of the move first.
                                let at = if into { named.len() } else { named.len().saturating_sub(1) };
                                named.insert(at, Named { slot: holder, container: super::bundle::SLOT_DYNAMIC, index: slot });
                                actions.push(a)
                            }
                            None => refuse = true,
                        }
                        continue;
                    }
                    match (name(sc, ss, &mut named), name(dc, ds, &mut named)) {
                        (Some(from), Some(to)) => {
                            if let (Some(a), Some(b)) = (tracked(from), tracked(to)) {
                                bundles.moves.push((a, b, false));
                            }
                            actions.push(StackAction::Move { count, from, to })
                        }
                        _ => refuse = true,
                    }
                }
                2 => {
                    let (sc, ss, _) = read_slot_info(r)?;
                    let (dc, ds, _) = read_slot_info(r)?;
                    match (name(sc, ss, &mut named), name(dc, ds, &mut named)) {
                        (Some(a), Some(b)) => {
                            if let (Some(x), Some(y)) = (tracked(a), tracked(b)) {
                                bundles.moves.push((x, y, true));
                            }
                            actions.push(StackAction::Swap { a, b })
                        }
                        _ => refuse = true,
                    }
                }
                3 => {
                    let count = r.u8()?;
                    let (sc, ss, _) = read_slot_info(r)?;
                    r.bool()?; // randomly
                    match name(sc, ss, &mut named) {
                        Some(from) => actions.push(StackAction::Drop { count, from }),
                        None => refuse = true,
                    }
                }
                4 => {
                    let count = r.u8()?;
                    let (sc, ss, _) = read_slot_info(r)?;
                    match name(sc, ss, &mut named) {
                        Some(from) => actions.push(StackAction::Destroy { count, from }),
                        None => refuse = true,
                    }
                }
                5 => {
                    // Consume: crafting inputs used up by the craft.
                    let count = r.u8()?;
                    let (sc, ss, _) = read_slot_info(r)?;
                    match name(sc, ss, &mut named) {
                        Some(from) => actions.push(StackAction::Consume { count, from }),
                        None => refuse = true,
                    }
                }
                6 => {
                    r.u8()?; // create: the created output is already filled
                }
                9 => refuse = true, // lab table
                10 => {
                    // Beacon payment: the chosen effects (Bedrock ids, 0 for none). The client
                    // follows it with a destroy of the payment, which the beacon already took.
                    let effect = |id: i32| crate::game::effect::from_bedrock(id);
                    let (p, s) = (r.zz32()?, r.zz32()?);
                    match (effect(p), effect(s)) {
                        (Some(primary), Some(secondary)) => actions.push(StackAction::Work(WorkReq::Beacon(primary, secondary))),
                        _ => refuse = true,
                    }
                }
                11 => {
                    // Mine block: the client predicts tool damage; the server applies its own.
                    r.zz32()?;
                    r.zz32()?;
                    r.i32_le()?;
                }
                12 | 13 => {
                    // Craft (from the grid) or auto-craft (the recipe book, straight from
                    // the inventory).
                    let net = r.uvar()?;
                    let times = r.u8()?.max(1);
                    if id == 13 {
                        let n = r.uvar()?.min(64);
                        for _ in 0..n {
                            skip_descriptor_count(r)?;
                        }
                    }
                    let enchant = super::super::recipes::enchant_net_base();
                    if screen == Some(MenuKind::Merchant) {
                        // A trade: the offer's `netId` is its index + 1 (`trade.rs`).
                        match u16::try_from(net).ok().and_then(|n| n.checked_sub(1)) {
                            Some(index) => actions.push(StackAction::Work(WorkReq::Trade(index, times))),
                            None => refuse = true,
                        }
                    } else if screen == Some(MenuKind::Enchanting) && (enchant..enchant + 3).contains(&net) {
                        // One of the enchanting table's offers (see `enchant_options_event`).
                        actions.push(StackAction::Craft { recipe: Some((net - enchant) as u16), times: 1, auto: false });
                    } else if super::super::recipes::is_multi(net) {
                        // A built-in recipe: the cartography table's result, or whatever the
                        // things in the crafting grid make.
                        match screen {
                            Some(MenuKind::Cartography) => actions.push(StackAction::Work(WorkReq::Cartography)),
                            _ if id == 12 => actions.push(StackAction::Craft { recipe: None, times, auto: false }),
                            _ => refuse = true,
                        }
                    } else {
                        match super::super::recipes::recipe_of(net) {
                            recipe @ Some(_) => actions.push(StackAction::Craft { recipe, times, auto: id == 13 }),
                            None => refuse = true,
                        }
                    }
                }
                14 => {
                    let cid = r.uvar()?;
                    r.u8()?;
                    match item::creative_item(cid) {
                        Some(item) => {
                            if item::creative_differs(cid) {
                                self.differing_req = Some(req);
                            }
                            actions.push(StackAction::Creative { item });
                        }
                        None => refuse = true,
                    }
                }
                15 => {
                    // Craft with an optional name: taking the anvil's result. The name is
                    // one of the filter strings at the end of the request.
                    r.uvar()?;
                    let index = r.i32_le()?;
                    match screen {
                        Some(MenuKind::Anvil) => {
                            anvil_name = Some((actions.len(), index));
                            actions.push(StackAction::Work(WorkReq::Anvil(None)));
                        }
                        // Bedrock can also rename a map here; Java cannot, so the name is
                        // ignored (and a rename alone has no result).
                        Some(MenuKind::Cartography) => actions.push(StackAction::Work(WorkReq::Cartography)),
                        _ => refuse = true,
                    }
                }
                16 => {
                    r.i32_le()?;
                    r.u8()?;
                    r.zz32()?; // the client's idea of the cost: the server works it out
                    match screen {
                        Some(MenuKind::Grindstone) => actions.push(StackAction::Work(WorkReq::Grindstone)),
                        _ => refuse = true,
                    }
                }
                17 => {
                    // Loom: the pattern's Bedrock name and how many banners.
                    let code = r.str(256)?;
                    let times = r.u8()?;
                    match screen {
                        Some(MenuKind::Loom) => actions.push(StackAction::Work(WorkReq::Loom(code.to_string(), times))),
                        _ => refuse = true,
                    }
                }
                18 => {
                    // Disc press (not a vanilla Java block): a track and a count.
                    r.str(256)?;
                    r.u8()?;
                    refuse = true;
                }
                19 => {} // not implemented (no payload)
                20 => {
                    // Deprecated craft results: what the client thinks it made.
                    let n = r.uvar()?.min(64);
                    for _ in 0..n {
                        skip_request_item(r)?;
                    }
                    r.u8()?;
                }
                _ => {
                    self.stack_response(req, false, &[]);
                    return Ok(false);
                }
            }
        }
        let nf = r.uvar()?.min(64);
        let mut filters = Vec::new();
        for _ in 0..nf {
            filters.push(r.str(1024)?.to_string());
        }
        if let Some((at, index)) = anvil_name {
            let name = usize::try_from(index).ok().and_then(|i| filters.get(i)).cloned();
            actions[at] = StackAction::Work(WorkReq::Anvil(name));
        }
        r.i32_le()?; // filter cause
        if refuse || actions.is_empty() {
            self.stack_response(req, !refuse, &[]);
            return Ok(true);
        }
        self.pending_reqs.insert(req, named);
        if self.pending_reqs.len() > 64 {
            // A client that never sees responses: forget the oldest.
            let oldest = *self.pending_reqs.keys().min().unwrap();
            self.pending_reqs.remove(&oldest);
        }
        self.bundle_pending(req, bundles);
        self.game.send(ToGame::StackRequest { id: self.id, req, actions });
        Ok(true)
    }

    /// ItemStackResponse: the request's outcome and the final contents of the slots it
    /// changed, named the way the client named them.
    pub(super) fn stack_response(&mut self, req: i32, ok: bool, slots: &[(ReqSlot, ItemStack)]) {
        let named = self.pending_reqs.remove(&req).unwrap_or_default();
        // The bundle slots the request named: a bundle that was filled or emptied is answered
        // with the slots of its own container, not with the slot it lies in (bundle.rs).
        let bundle_slots = self.bundle_answered(req, ok);
        let screen = self.screen.map(|(_, k)| k);
        // Group by container, in the order the client named them: (container, a bundle's
        // id, slots as index, count, stack id, custom name, damage).
        type Group = (u8, Option<u32>, Vec<(u8, u8, i32, String, i32)>);
        let mut groups: Vec<Group> = Vec::new();
        fn add(groups: &mut Vec<Group>, container: u8, dynamic: Option<u32>, slot: (u8, u8, i32, String, i32)) {
            match groups.iter_mut().find(|g| g.0 == container && g.1 == dynamic) {
                Some(g) if dynamic.is_some() && g.2.iter().any(|x| x.0 == slot.0) => {}
                Some(g) => g.2.push(slot),
                None => groups.push((container, dynamic, vec![slot])),
            }
        }
        // The game lists the slots by number; Mojang's server answers in the order the
        // request named them (the source of a move before its destination).
        let mut slots: Vec<&(ReqSlot, ItemStack)> = slots.iter().collect();
        slots.sort_by_key(|(slot, _)| named.iter().position(|n| n.slot == *slot).unwrap_or(usize::MAX));
        for (slot, s) in slots.iter().copied() {
            let (container, index) = named
                .iter()
                .find(|n| n.slot == *slot && n.container != SLOT_CREATED_OUTPUT && n.container != super::bundle::SLOT_DYNAMIC)
                .map_or_else(|| default_container(*slot, screen), |n| (n.container, n.index));
            let t = tracked(*slot);
            let had = t.and_then(|t| self.bundle_known(t));
            let inside = had.is_some() && t.is_some_and(|t| self.bundle_same(&self.inv[t].0, s));
            let id = match t {
                Some(t) => self.stack_id(t, s),
                None => 0,
            };
            if let (Some(bundle), true) = (had, inside) {
                if bundle_slots.iter().any(|x| x.0 == bundle) {
                    for &(_, k) in bundle_slots.iter().filter(|x| x.0 == bundle) {
                        let (count, stack) = self.bundle_slot_info(bundle, k);
                        add(&mut groups, super::bundle::SLOT_DYNAMIC, Some(bundle), (k, count, stack, String::new(), 0));
                    }
                    continue;
                }
            }
            if let (None, Some(t)) = (had, t) {
                // A bundle the request made: the client has to be told its id.
                self.bundle_tell(t);
            }
            add(&mut groups, container, None, (index, s.count, id, custom_name(s), s.damage() as i32));
        }
        self.send(ITEM_STACK_RESPONSE, |b| {
            b.uvar(1);
            b.u8(if ok { 0 } else { 1 });
            b.zz32(req);
            b.bool(ok && !groups.is_empty());
            if ok && !groups.is_empty() {
                b.uvar(groups.len() as u32);
                for (container, dynamic, list) in &groups {
                    b.u8(*container);
                    b.bool(dynamic.is_some());
                    if let Some(d) = dynamic {
                        b.u32_le(*d);
                    }
                    b.uvar(list.len() as u32);
                    for (index, count, id, name, damage) in list {
                        b.u8(*index);
                        b.u8(*index);
                        b.u8(*count);
                        b.bool(*id > 0);
                        if *id > 0 {
                            b.zz32(*id);
                        }
                        b.str(name);
                        b.bool(false); // filtered name
                        b.zz32(*damage);
                    }
                }
            }
        });
        self.bundle_flush();
        // The client holds what it picked; show it what it was given.
        let differs = self.differing_req.take_if(|r| *r == req).is_some();
        for (slot, s) in slots.into_iter().filter(|_| ok) {
            // (What glides is elytra to the client on its chest, and itself anywhere else.)
            if let Some(t) = tracked(*slot).filter(|_| differs || item::wings::is_shown_as(s)) {
                self.inventory_slot(t, s);
            }
        }
    }

    // ---------- client packets ----------

    /// InventoryTransaction: using items on blocks, in the air and on entities.
    pub(super) fn inventory_transaction(&mut self, r: &mut Reader) -> DResult<()> {
        let legacy = r.zz32()?;
        if r.bool()? {
            skip_legacy_slots(r)?;
        }
        let _ = legacy;
        let ty = r.uvar()?;
        let dropped = read_drop(r)?;
        match ty {
            // Normal: the drop key (D-pad down). Everything else that moves items is an item
            // stack request.
            0 => {
                self.game.send(ToGame::DropFrom { id: self.id, what: dropped });
                Ok(())
            }
            2 => self.use_item_data(r),
            3 => {
                let target = self.entity_of(r.uvar64()? as i32);
                let action = r.zz32()?;
                let slot = r.zz32()?;
                let hand = r.u8()?.min(1);
                item::read_instance(r)?;
                // The player's position, then the point clicked in world coordinates
                // (armor stands tell their parts apart by its height above their feet).
                let mut at = [0.0f32; 3];
                if let Ok(clicked) = (|| -> crate::net::buf::DResult<[f32; 3]> {
                    for _ in 0..3 {
                        r.f32_le()?;
                    }
                    Ok([r.f32_le()?, r.f32_le()?, r.f32_le()?])
                })() && let Some(m) = self.mobs.get(&target)
                {
                    at = [clicked[0] - m.pos[0] as f32, clicked[1] - m.pos[1] as f32, clicked[2] - m.pos[2] as f32];
                }
                if (0..9).contains(&slot) {
                    self.game.send(ToGame::SelectSlot { id: self.id, slot: slot as u8 });
                }
                if action == 1 && target != self.id {
                    self.acts_now();
                    self.game.send(ToGame::Attack { id: self.id, target });
                }
                if action == 0 && target != self.id {
                    self.game.send(ToGame::InteractEntity { id: self.id, target, hand, at });
                }
                Ok(())
            }
            4 => {
                let action = r.zz32()?;
                // 0: released early (bows, stopping eating); 1: finished eating, which the
                // server times itself.
                if action == 0 {
                    self.game.send(ToGame::ReleaseUse { id: self.id });
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// UseItem transaction data (also inside PlayerAuthInput).
    pub(super) fn use_item_data(&mut self, r: &mut Reader) -> DResult<()> {
        let action = r.zz32()?;
        let _trigger = r.u8()?;
        let (x, y, z) = (r.zz32()?, r.zz32()?, r.zz32()?);
        let face = r.u8()?;
        let slot = r.zz32()?;
        let hand = r.u8()?;
        item::read_instance(r)?;
        let _pos = (r.f32_le()?, r.f32_le()?, r.f32_le()?);
        let cursor = [r.f32_le()?, r.f32_le()?, r.f32_le()?];
        let _block = r.uvar()?;
        let _prediction = r.u8()?;
        let _cooldown = r.u8()?;
        let hand = hand.min(1);
        // (With the off hand the slot in the hotbar means nothing.)
        if hand == 0 {
            if !(0..9).contains(&slot) {
                return Ok(());
            }
            self.game.send(ToGame::SelectSlot { id: self.id, slot: slot as u8 });
        }
        // A click on an item frame's block is a click on the frame.
        if action == 0 && self.frame_click((x, y, z), hand) {
            return Ok(());
        }
        match action {
            0 if face <= 5 => self.game.send(ToGame::UseItemOn { id: self.id, hand, x, y, z, face, cursor, sneaking: self.sneaking, seq: 0 }),
            1 => self.game.send(ToGame::UseItem { id: self.id, hand, seq: 0 }),
            // "Use as attack": a spear's jab.
            3 => self.game.send(ToGame::Stab { id: self.id }),
            _ => {}
        }
        Ok(())
    }

    /// PlayerAuthInput's item interaction: legacy slots, actions, then UseItem data.
    pub(super) fn auth_item_interaction(&mut self, r: &mut Reader) -> DResult<()> {
        r.zz32()?;
        if r.bool()? {
            skip_legacy_slots(r)?;
        }
        skip_actions(r)?;
        self.use_item_data(r)
    }

    pub(super) fn mob_equipment(&mut self, r: &mut Reader) -> DResult<()> {
        r.uvar64()?;
        item::read_instance(r)?;
        let _inv_slot = r.u8()?;
        let hotbar = r.u8()?;
        let window = r.u8()?;
        if window == 0 && hotbar < 9 {
            self.hotbar = hotbar;
            self.game.send(ToGame::SelectSlot { id: self.id, slot: hotbar });
        }
        Ok(())
    }

    /// The middle mouse button on a block (with ctrl held, for all its data).
    pub(super) fn pick_block(&mut self, r: &mut Reader) -> DResult<()> {
        let (x, y, z) = (r.zz32()?, r.zz32()?, r.zz32()?);
        let data = r.bool()?;
        self.game.send(ToGame::PickBlock { id: self.id, x, y, z, data });
        Ok(())
    }

    /// The same on an entity.
    pub(super) fn pick_actor(&mut self, r: &mut Reader) -> DResult<()> {
        let target = self.entity_of(r.i64_le()? as i32);
        let _slot = r.u8()?;
        let data = r.bool()?;
        self.game.send(ToGame::PickEntity { id: self.id, target, data });
        Ok(())
    }

    pub(super) fn interact(&mut self, r: &mut Reader) -> DResult<()> {
        const LEAVE_VEHICLE: u8 = 3;
        const MOUSE_OVER: u8 = 4;
        const OPEN_INVENTORY: u8 = 6;
        let action = r.u8()?;
        // What the player points at (0: nothing), for the interact button of touch screens
        // (sim/touch.rs). The point on the entity that follows is not needed.
        if action == MOUSE_OVER {
            let target = self.entity_of(r.uvar64()? as i32);
            if self.stage == Stage::Playing && target != self.id {
                self.game.send(ToGame::LookAt { id: self.id, target });
            }
            return Ok(());
        }
        if action == LEAVE_VEHICLE && self.stage == Stage::Playing {
            self.game.send(ToGame::Dismount { id: self.id });
            return Ok(());
        }
        // The inventory key in a chest boat opens the boat's chest (Geyser does the same), on
        // a horse, camel or nautilus its own screen.
        if action == OPEN_INVENTORY && self.stage == Stage::Playing && self.screen.is_none() && self.rides_storage() {
            self.game.send(ToGame::VehicleInventory { id: self.id });
            return Ok(());
        }
        if action == OPEN_INVENTORY && !self.inv_open {
            self.inv_open = true;
            let p = self.pos;
            self.send(CONTAINER_OPEN, |b| {
                b.u8(0);
                b.u8(0xff); // the player's own inventory
                b.block_pos(p.x as i32, p.y as i32, p.z as i32);
                b.zz64(-1);
            });
        }
        Ok(())
    }

    pub(super) fn container_close(&mut self, r: &mut Reader) -> DResult<()> {
        let window = r.u8()?;
        let mut ty = r.u8()?;
        if self.close_is_an_answer(window) {
            return Ok(());
        }
        if matches!(self.screen, Some((w, _)) if w == window) || self.lectern.take() == Some(window) {
            // BDS answers the close of every screen but the player's own with container type
            // "none" (-9).
            ty = 0xf7;
        }
        self.inv_open = false;
        self.screen = None;
        self.bundle_screen_gone();
        self.fake_chest_restore();
        self.shopkeeper_gone();
        self.game.send(ToGame::CloseScreen { id: self.id });
        self.send(CONTAINER_CLOSE, |b| {
            b.u8(window);
            b.u8(ty);
            b.bool(false);
        });
        Ok(())
    }

    // ---------- container screens ----------

    pub(super) fn open_screen_event(&mut self, window: u8, kind: MenuKind, block: Option<[i32; 3]>, entity: Option<i32>, title: Option<&crate::nbt::Tag>) {
        // Bedrock has no playlist screen: a chest on a jukebox opens as a chest.
        let kind = if kind == MenuKind::Playlist { MenuKind::Chest(3) } else { kind };
        let pictures = self.menu_pictures.take();
        for t in &mut self.inv[TRACKED..] {
            *t = (ItemStack::EMPTY, 0);
        }
        self.bundle_screen_gone();
        self.inv_open = false;
        self.screen = Some((window, kind));
        // A screen with nothing behind it (a plugin's item menu, a workstation a plugin
        // opened) gets a block of its own to open on.
        // (The entity is the player for who is on the move.)
        let along = entity == Some(self.id);
        if block.is_none() && (entity.is_none() || along) && plugin_menu::fake_block(kind).is_some() {
            return self.fake_chest_open(window, kind, title, pictures, along);
        }
        self.fake_chest_restore();
        self.shopkeeper_gone();
        if kind == MenuKind::Merchant {
            // The trading screen opens with its offers (`merchant_offers_event`).
            return;
        }
        let [x, y, z] = block.unwrap_or([self.pos.x as i32, self.pos.y as i32, self.pos.z as i32]);
        self.screen_block = [x, y, z];
        if let Some(e) = entity {
            if let MenuKind::Mount { mount, .. } = kind {
                let mut nbt = Vec::new();
                crate::nbt::write_bedrock_network(&mount_slots_nbt(mount), &mut nbt);
                self.send(UPDATE_EQUIP, |b| {
                    b.u8(window);
                    b.u8(container_type(kind));
                    b.zz32(0); // size
                    b.zz64(e as i64);
                    b.bytes(&nbt);
                });
                return;
            }
            // A vehicle's chest (a chest boat, a chest or hopper minecart): the container is
            // the actor's, opened like a block's of its size where the actor is (BDS 1.26.71).
            let at = self.mobs.get(&e).map_or([0; 3], |m| m.origin().map(|v| v.floor() as i32));
            self.send(CONTAINER_OPEN, |b| {
                b.u8(window);
                b.u8(container_type(kind));
                b.block_pos(at[0], at[1], at[2]);
                b.zz64(e as i64);
            });
            return;
        }
        self.send(CONTAINER_OPEN, |b| {
            b.u8(window);
            b.u8(container_type(kind));
            b.block_pos(x, y, z);
            b.zz64(-1);
        });
    }

    pub(super) fn screen_slots_event(&mut self, window: u8, slots: &[(i16, ItemStack)]) {
        let Some((w, kind)) = self.screen else { return };
        if w != window || self.fake_chest_keeps_slots(window, slots) {
            return;
        }
        for (i, s) in slots {
            let i = *i as usize;
            let Some((win, slot)) = menu_window_slot(kind, window, i) else { continue };
            if i >= MENU_SLOTS {
                continue;
            }
            let inside = self.bundle_known(TRACKED + i).is_some() && self.bundle_same(&self.inv[TRACKED + i].0, s);
            let id = self.stack_id(TRACKED + i, s);
            if inside {
                continue; // a bundle that only changed inside: its contents are sent
            }
            let bundle = self.bundle_tag(id);
            self.send(INVENTORY_SLOT, |b| {
                b.uvar(win);
                b.uvar(slot);
                b.bool(false);
                b.bool(false);
                item::write_instance_bundle(b, s, id, bundle);
            });
        }
        self.bundle_flush();
    }

    /// A screen's whole contents: storage goes in one InventoryContent, other screens slot
    /// by slot.
    pub(super) fn screen_content_event(&mut self, window: u8, slots: &[ItemStack]) {
        let Some((w, kind)) = self.screen else { return };
        if w != window || self.fake_chest_keeps(window, slots) {
            return;
        }
        if block_screen(kind) {
            let n = kind.own_count().min(slots.len()).min(MENU_SLOTS);
            let mut items: Vec<(ItemStack, i32)> = (0..n).map(|i| (slots[i].clone(), self.stack_id(TRACKED + i, &slots[i]))).collect();
            // In Bedrock's slot order.
            let java = items.clone();
            items.truncate((0..n).filter(|&j| bedrock_index(kind, j).is_some()).count());
            for (j, it) in java.into_iter().enumerate() {
                if let Some(at) = bedrock_index(kind, j) {
                    items[at] = it;
                }
            }
            self.inventory_content(window as u32, &items);
            if kind == MenuKind::Crafter && slots.len() > 45 {
                self.screen_slots_event(window, &[(45, slots[45].clone())]);
            }
            self.bundle_flush();
            return;
        }
        let changed: Vec<(i16, ItemStack)> = slots.iter().cloned().enumerate().map(|(i, s)| (i as i16, s)).collect();
        self.screen_slots_event(window, &changed);
    }

    /// Progress bars (Java data slot values, mapped onto Bedrock's keys and scales).
    pub(super) fn screen_data_event(&mut self, window: u8, data: [i32; 10], changed: u16) {
        let Some((w, kind)) = self.screen else { return };
        if w != window {
            return;
        }
        let mut send = |key: i32, value: i32| {
            self.send(CONTAINER_SET_DATA, |b| {
                b.u8(window);
                b.zz32(key);
                b.zz32(value);
            });
        };
        let ch = |i: usize| changed & (1 << i) != 0;
        if kind.is_furnace() {
            // Bedrock draws cooking progress against 200 ticks (100 in the fast furnaces).
            let full = if kind == MenuKind::Furnace { 200 } else { 100 };
            if ch(2) || ch(3) {
                send(0, if data[3] > 0 { data[2] * full / data[3] } else { 0 });
            }
            if ch(0) {
                send(1, data[0]);
            }
            if ch(1) {
                send(2, data[1]);
            }
            // The experience the furnace holds is the server's business; BDS says 0 too.
            if ch(0) && ch(1) && ch(2) && ch(3) {
                send(3, 0);
            }
        } else if kind == MenuKind::Crafter {
            // Bedrock shows the switched-off slots and the powered look from the block actor.
            let [x, y, z] = self.screen_block;
            let mut c = crate::nbt::Compound::new();
            crate::world::encode::bedrock_crafter(x, y, z, &data, &mut c);
            self.send(BLOCK_ACTOR_DATA, |b| {
                b.block_pos(x, y, z);
                crate::nbt::write_bedrock_network(&c, b);
            });
        } else if kind == MenuKind::BrewingStand {
            // Bedrock counts brewing down from 400.
            if ch(0) || ch(2) {
                send(0, if data[2] > 0 { data[0] * 400 / data[2] } else { 0 });
            }
            if ch(1) {
                send(1, data[1]);
            }
            // The full tank: 0 for a stand without fuel, told again at each blaze powder.
            if ch(3) || ch(1) && data[1] == data[3] {
                send(2, if data[1] > 0 { data[3] } else { 0 });
            }
        }
    }

    /// The enchanting table's offers (Bedrock shows them from this packet, not data slots).
    pub(super) fn enchant_options_event(&mut self, options: &[(u8, i32, Vec<(u16, i32)>)]) {
        if self.screen.map(|(_, k)| k) != Some(MenuKind::Enchanting) {
            return;
        }
        let base = super::super::recipes::enchant_net_base();
        let all = crate::game::enchant::all();
        self.send(PLAYER_ENCHANT_OPTIONS, |b| {
            b.uvar(options.len() as u32);
            for (slot, cost, list) in options {
                b.u8((*cost).clamp(0, 255) as u8);
                b.i32_le(*slot as i32);
                let bedrock: Vec<(u8, u8)> =
                    list.iter().filter_map(|&(e, l)| Some((item::ENCHANTMENTS.iter().position(|&n| n == all[e as usize].key)? as u8, l.clamp(1, 255) as u8))).collect();
                // Three lists by activation; the vanilla server puts most in the second.
                b.uvar(0);
                b.uvar(bedrock.len() as u32);
                for (id, lvl) in &bedrock {
                    b.u8(*id);
                    b.u8(*lvl);
                }
                b.uvar(0);
                b.str(ENCHANT_WORDS[(*slot as usize * 7 + *cost as usize) % ENCHANT_WORDS.len()]);
                b.uvar(base + *slot as u32);
            }
        });
    }

    pub(super) fn screen_closed_event(&mut self, window: u8) {
        if self.lectern == Some(window) {
            self.lectern = None;
            if self.screen_shown() {
                self.closing = Some((window, Instant::now()));
            }
            self.send(CONTAINER_CLOSE, |b| {
                b.u8(window);
                b.u8(super::blockfx::CONTAINER_LECTERN);
                b.bool(true); // server initiated
            });
            return self.fake_chest_restore();
        }
        let Some((w, kind)) = self.screen.take() else { return };
        if w != window {
            self.screen = Some((w, kind));
            return;
        }
        self.bundle_screen_gone();
        if self.screen_shown() {
            self.closing = Some((window, Instant::now()));
        }
        self.send(CONTAINER_CLOSE, |b| {
            b.u8(window);
            b.u8(container_type(kind));
            b.bool(true); // server initiated
        });
        self.fake_chest_restore();
        self.shopkeeper_gone();
    }

    pub(super) fn respawn_packet(&mut self, r: &mut Reader) -> DResult<()> {
        r.skip(12)?;
        let state = r.u8()?;
        const CLIENT_READY: u8 = 2;
        if state == CLIENT_READY && self.dead {
            self.game.send(ToGame::Respawn { id: self.id });
        }
        Ok(())
    }

    // ---------- own state ----------

    fn attributes(&mut self, list: &[(&str, f32, f32, f32)]) {
        let (id, boost) = (self.id, self.sprint_boost);
        self.send(UPDATE_ATTRIBUTES, |b| {
            b.uvar64(id as u64);
            b.uvar(list.len() as u32);
            for &(name, value, max, default) in list {
                b.f32_le(0.0);
                b.f32_le(max);
                b.f32_le(value);
                b.f32_le(0.0);
                b.f32_le(max);
                b.f32_le(default);
                b.str(name);
                // Its modifiers: the client takes the sprint's away again by its id.
                let boost = boost && name == "minecraft:movement";
                b.uvar(boost as u32);
                if boost {
                    b.str("d208fc00-42aa-4aad-9276-d5446530de43");
                    b.str("Sprinting speed boost");
                    b.f32_le(0.3);
                    b.i32_le(2); // times the total
                    b.i32_le(2); // the current value
                    b.bool(false);
                }
            }
            b.uvar64(0);
        });
    }

    pub(super) fn health_event(&mut self, health: f32, max: f32, food: u8, saturation: f32, absorption: f32) {
        self.max_health = max;
        self.attributes(&[
            ("minecraft:health", health.max(0.0), max, 20.0),
            ("minecraft:player.hunger", food as f32, 20.0, 20.0),
            ("minecraft:player.saturation", saturation, 20.0, 5.0),
        ]);
        if absorption != self.absorption {
            self.absorption = absorption;
            self.attributes(&[("minecraft:absorption", absorption, 1024.0, 0.0)]);
        }
    }

    /// One of this player's effects started or changed (MobEffect add 1 / modify 2).
    pub(super) fn effect_event(&mut self, effect: u8, amplifier: u8, duration: i32, flags: u8, new: bool) {
        let mut amplifier = amplifier as i32;
        if effect == crate::game::effect::JUMP_BOOST {
            self.jump_effect = Some((amplifier as u8, duration, flags, std::time::Instant::now()));
            amplifier += self.jump_more;
        }
        if effect == crate::game::effect::DOLPHINS_GRACE {
            // (Endless is less than nothing.)
            self.driven(crate::game::blockfx::Drive::Dolphin, if duration < 0 { i32::MAX } else { duration });
        }
        self.tell_effect(effect, amplifier, duration, flags, new);
    }

    fn tell_effect(&mut self, effect: u8, amplifier: i32, duration: i32, flags: u8, new: bool) {
        let be = crate::game::effect::bedrock_id(effect);
        if be == 0 {
            return; // Bedrock has no such effect (glowing, luck...)
        }
        let id = self.id;
        self.send(MOB_EFFECT, |b| {
            b.uvar64(id as u64);
            b.u8(if new { 1 } else { 2 });
            b.zz32(be);
            b.zz32(amplifier);
            b.bool(flags & 2 != 0 && crate::game::effect::swirls_on_bedrock(effect));
            b.zz32(duration);
            b.uvar64(0);
            b.bool(flags & 1 != 0);
        });
    }

    pub(super) fn effect_removed(&mut self, effect: u8) {
        if effect == crate::game::effect::JUMP_BOOST {
            self.jump_effect = None;
            if self.jump_more > 0 {
                return self.tell_effect(effect, self.jump_more - 1, -1, 0, false);
            }
        }
        if effect == crate::game::effect::DOLPHINS_GRACE {
            self.driven(crate::game::blockfx::Drive::Dolphin, 0);
        }
        self.tell_effect_gone(effect);
    }

    fn tell_effect_gone(&mut self, effect: u8) {
        let be = crate::game::effect::bedrock_id(effect);
        if be == 0 {
            return;
        }
        let id = self.id;
        self.send(MOB_EFFECT, |b| {
            b.uvar64(id as u64);
            b.u8(3);
            b.zz32(be);
            b.zz32(0);
            b.bool(false);
            b.zz32(0);
            b.uvar64(0);
            b.bool(false);
        });
    }

    /// Bedrock's players have no strength of their own for jumping. What is above the usual
    /// (`jump_strength`, of an enchantment or a plugin) comes as levels of Jump Boost, each of
    /// which has them leave the ground 0.1 blocks a tick faster, as on Java.
    pub(super) fn jump_event(&mut self, list: &[crate::game::attribute::Attr]) {
        use crate::game::{attribute, effect::JUMP_BOOST};
        let Some(jump) = list.iter().find(|a| a.id == attribute::JUMP_STRENGTH) else { return };
        let more = ((jump.value() - attribute::player_default(attribute::JUMP_STRENGTH)) * 10.0).round().clamp(0.0, 200.0) as i32;
        let was = std::mem::replace(&mut self.jump_more, more);
        // (Told again when nothing changed too: a client forgets it between dimensions.)
        if more == 0 && was == 0 {
            return;
        }
        match self.jump_effect {
            Some((amplifier, duration, flags, since)) => {
                let left = if duration < 0 { duration } else { (duration - (since.elapsed().as_millis() / 50) as i32).max(1) };
                self.tell_effect(JUMP_BOOST, amplifier as i32 + more, left, flags, false)
            }
            None if more > 0 => self.tell_effect(JUMP_BOOST, more - 1, -1, 0, true),
            None => self.tell_effect_gone(JUMP_BOOST),
        }
    }

    /// Movement speed (effects and sprinting), as Bedrock's `minecraft:movement`.
    pub(super) fn speed_event(&mut self, speed: f32, list: &[crate::game::attribute::Attr]) {
        if speed != self.speed {
            self.speed = speed;
            let moves = list.iter().find(|a| a.id == crate::game::attribute::MOVEMENT_SPEED);
            self.sprint_boost = moves.is_some_and(|a| a.mods.iter().any(|m| m.id == "minecraft:sprinting"));
            self.attributes(&[("minecraft:movement", speed, f32::MAX, 0.1)]);
        }
    }

    /// Another player's effects: invisibility and the particles around them.
    pub(super) fn look_event(&mut self, id: i32, look: std::sync::Arc<crate::game::effect::Look>) {
        if id == self.id {
            let mut look = look;
            if look.stance.flat {
                std::sync::Arc::make_mut(&mut look).stance = look.stance.for_themselves();
            }
            // The client moves its own body: a change of pose alone (it started sneaking or
            // sprinting) is the client's own doing and needs no answer.
            // (Nor do the health, which Bedrock shows with attributes, and what only Java
            // clients are told of.)
            let mut rest = (*look).clone();
            let old = &self.look;
            (rest.stance, rest.health, rest.absorption, rest.score) = (old.stance, old.health, old.absorption, old.score);
            (rest.spectator, rest.left_handed, rest.skin_parts) = (old.spectator, old.left_handed, old.skin_parts);
            rest.breathless = old.breathless;
            // (Lying down is the server's doing.)
            // (A crawl told along with something else is taken back, else it would stay.)
            let up = self.own_crawl && !look.stance.crawling();
            let flat = look.stance.flat != self.look.stance.flat;
            let changed = up || flat || rest != *self.look || lies(&look) != lies(&self.look);
            self.look = look;
            if changed {
                self.send_own_data();
            }
            return;
        }
        let Some(o) = self.others.get_mut(&id) else { return };
        // (Nobody sees how much air others have.)
        let lay = lies(&o.look);
        let unbedded = (o.look.stance.flat || look.stance.flat) && lies(&look) != lay;
        let breath = look.breathless != o.look.breathless && *o.look == crate::game::effect::Look { breathless: o.look.breathless, ..(*look).clone() };
        o.look = look;
        let (moved, pos) = (lies(&o.look) != lay, o.pos);
        if !breath {
            self.other_data(id);
        }
        if unbedded {
            self.lie_down(id);
        }
        // The same place has another height for one who lies.
        if moved && self.stage == Stage::Playing {
            self.move_player(id, pos);
        }
    }

    /// Another player's body: flags, pose, size and visible effects.
    pub(super) fn other_data(&mut self, id: i32) {
        if id == self.id || self.stage != Stage::Playing {
            return;
        }
        let Some(o) = self.others.get(&id) else { return };
        let shown = self.bodies.entry(id).or_default();
        let bedrock = o.edition == crate::game::Edition::Bedrock;
        let acting = shown.acting | if self.seated.contains(&id) { ACTING_SITS } else { 0 };
        let rests = bedrock && shown.rests;
        shown.turn(id, blocks(&o.look, acting, bedrock) && !rests, &mut self.shield_turns);
        let mut body = other_body(&o.look, acting, bedrock, shown.turning);
        if rests {
            body.flags2 &= !(1 << FLAG2_BLOCKING);
        }
        if shown.guarded {
            body.flags2 |= FLAGS2_GUARDED;
        }
        let effects = o.look.bedrock;
        let key = body.key(effects);
        // Only what changed, as Mojang's server sends it (everything the first time).
        let old = shown.sent.replace(key);
        let changed: Vec<usize> = (0..key.len()).filter(|&i| old.is_none_or(|o| o[i] != key[i])).collect();
        // The flags from 64 up (blocking, crawling) come in an update of their own, as
        // Mojang's server sends them.
        let (two, rest): (Vec<usize>, Vec<usize>) = changed.into_iter().partition(|&i| i == 3);
        for part in [rest, two] {
            if part.is_empty() {
                continue;
            }
            self.send(SET_ACTOR_DATA, |b| {
                b.uvar64(id as u64);
                b.uvar(part.len() as u32);
                for &i in &part {
                    match i {
                        0 => {
                            meta(b, META_FLAGS, META_T_I64);
                            b.zz64(body.flags);
                        }
                        1 => {
                            meta(b, KEY_WIDTH, META_T_F32);
                            b.f32_le(body.width);
                        }
                        2 => {
                            meta(b, KEY_HEIGHT, META_T_F32);
                            b.f32_le(body.height);
                        }
                        3 => {
                            meta(b, KEY_FLAGS_TWO, META_T_I64);
                            b.zz64(body.flags2);
                        }
                        _ => {
                            meta(b, META_VISIBLE_EFFECTS, META_T_I64);
                            b.zz64(effects);
                        }
                    }
                }
                b.uvar(0);
                b.uvar(0);
                b.uvar64(0);
            });
        }
    }

    /// The player's own breath changed.
    pub(super) fn air_event(&mut self, air: i32) {
        self.air = air;
        self.send_own_data();
    }

    /// The player's own flags (burning, breath), breath and powder snow overlay.
    fn send_own_data(&mut self) {
        if self.stage != Stage::Playing {
            self.own_late = true;
            return;
        }
        self.own_data();
    }

    /// What the client needs before it moves its own player, as BDS sends it after StartGame:
    /// abilities, adventure settings, the player's actor data and its movement attributes.
    /// Without the gravity and collision flags the player floats: it cannot jump or fall, and
    /// it mines five times slower, as anyone off the ground does.
    pub(super) fn own_setup(&mut self) {
        self.send_abilities();
        self.send(UPDATE_ADVENTURE_SETTINGS, |b| {
            b.bool(false); // no PvM
            b.bool(false); // no MvP
            b.bool(false); // immutable world
            b.bool(true); // show name tags
            b.bool(true); // auto jump
        });
        self.own_data();
        self.tell_last_death();
        let speed = self.speed;
        self.attributes(&[
            ("minecraft:movement", speed, f32::MAX, 0.1),
            ("minecraft:underwater_movement", 0.02, f32::MAX, 0.02),
            ("minecraft:lava_movement", 0.02, f32::MAX, 0.02),
        ]);
    }

    /// How a plugin lets the player fly, and whether it holds them where they are. The client
    /// then leaves the walking keys and the jump key alone, but still says which are down
    /// (`auth_input`: the raw stick).
    pub(super) fn flight_event(&mut self, f: crate::game::Flight) {
        let was = std::mem::replace(&mut self.flight, f);
        self.send_abilities();
        if was.still != f.still {
            self.tell_locks();
        }
    }

    /// The player's own abilities, from its game mode: one base layer that sets every ability.
    pub(super) fn send_abilities(&mut self) {
        let (id, values, speed, still) = (self.id, with_flight(ability_values(self.gamemode), &self.flight), self.flight.wire_speed(), self.flight.still);
        // Member with normal commands, or operator (the commands side knows the level).
        let (player, command, extra) = self.view.permissions();
        self.send(UPDATE_ABILITIES, |b| {
            b.i64_le(id as i64);
            b.u8(player);
            b.u8(command);
            b.uvar(1);
            b.u16_le(1); // base layer
            b.u32_le(ABILITY_ALL);
            b.u32_le(values | extra);
            b.f32_le(speed); // fly speed
            b.f32_le(if still { 0.0 } else { 1.0 }); // vertical fly speed
            b.f32_le(0.1); // walk speed
        });
    }

    /// In which hands the player itself holds a shield.
    fn own_shields(&self) -> [bool; 2] {
        [self.hotbar as usize, crate::game::inventory::OFFHAND].map(|i| self.inv[i].0.is_shield())
    }

    /// The player's own flags from 64 on. Its shield counts as raised while it sneaks or sits, as
    /// Mojang's server tells it (with none in its hands too).
    fn own_flags_two(&mut self) -> i64 {
        let shields = self.own_shields();
        self.own_crawl = self.look.stance.crawling();
        let shown = self.bodies.entry(self.id).or_default();
        shown.shields = shields;
        let blocking = (self.sneaking || self.seated.contains(&self.id)) && !shown.rests;
        shown.turn(self.id, blocking, &mut self.shield_turns);
        let two = PLAYER_FLAGS_TWO
            | (self.look.stance.crawling() as i64) << FLAG2_CRAWLING
            | (lies(&self.look) as i64) << FLAG2_SLEEPING
            | (blocking as i64) << FLAG2_BLOCKING
            | (shown.turning as i64) << FLAG2_TRANSITION_BLOCKING
            | if shown.guarded { FLAGS2_GUARDED } else { 0 };
        shown.sent = Some([0, 0, 0, two, 0]);
        two
    }

    /// The player sneaks or stands up: it is told of both, as by Mojang's server (which names its
    /// height too, that the game knows by itself).
    pub(super) fn own_sneak(&mut self) {
        if self.stage != Stage::Playing {
            return;
        }
        let (id, flags) = (self.id, body_flags(&self.look, false, self.sneaking, self.air));
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(1);
            meta(b, META_FLAGS, META_T_I64);
            b.zz64(flags);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
        self.own_shield();
    }

    /// The player's own shield went up or down, or stopped a blow.
    pub(super) fn own_shield(&mut self) {
        if self.stage != Stage::Playing {
            return;
        }
        let old = self.bodies.get(&self.id).and_then(|b| b.sent).map(|s| s[3]);
        let two = self.own_flags_two();
        if old == Some(two) {
            return;
        }
        let id = self.id;
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(1);
            meta(b, KEY_FLAGS_TWO, META_T_I64);
            b.zz64(two);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    pub(super) fn own_data(&mut self) {
        let two = self.own_flags_two();
        let flags = body_flags(&self.look, false, self.sneaking, self.air);
        let (id, air) = (self.id, self.air.clamp(i16::MIN as i32, MAX_AIR) as i16);
        let freezing = (self.look.frozen as f32 / FULLY_FROZEN as f32).clamp(0.0, 1.0);
        // (No swirls are told only when there were some.)
        let swirls = self.look.bedrock;
        let tell_swirls = std::mem::replace(&mut self.own_swirls, swirls) != 0 || swirls != 0;
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(4 + tell_swirls as u32);
            meta(b, META_FLAGS, META_T_I64);
            b.zz64(flags);
            meta(b, KEY_FLAGS_TWO, META_T_I64);
            b.zz64(two);
            meta(b, KEY_AIR, META_T_I16);
            b.i16_le(air);
            meta(b, KEY_FREEZING_EFFECT_STRENGTH, META_T_F32);
            b.f32_le(freezing);
            // (The swirls around its own body, which it sees from behind.)
            if tell_swirls {
                meta(b, META_VISIBLE_EFFECTS, META_T_I64);
                b.zz64(swirls);
            }
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    /// The interact button of touch screens (the player's own InteractText data, with the
    /// byte Mojang's server sends beside it: 0 while the button shows, 2 without one).
    pub(super) fn interact_text_event(&mut self, text: &str) {
        if self.stage != Stage::Playing {
            return;
        }
        let id = self.id;
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(2);
            meta(b, KEY_INTERACT_TEXT, META_T_STRING);
            b.str(text);
            meta(b, KEY_INTERACT_BUTTON, META_T_BYTE);
            b.u8(if text.is_empty() { 2 } else { 0 });
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    /// A totem of undying saved someone: its animation, and the sound where they are.
    pub(super) fn totem_event(&mut self, id: i32) {
        let pos = if id == self.id { Some(self.pos) } else { self.others.get(&id).map(|o| o.pos) };
        self.actor_event(id, ACTOR_EVENT_TOTEM, 0);
        if let Some(p) = pos {
            self.send(LEVEL_EVENT, |b| {
                b.zz32(LEVEL_EVENT_SOUND_TOTEM);
                b.vec3(p.x as f32, p.y as f32, p.z as f32);
                b.zz32(0);
            });
        }
    }

    pub(super) fn experience_event(&mut self, progress: f32, level: i32) {
        self.attributes(&[("minecraft:player.level", level as f32, 24791.0, 0.0), ("minecraft:player.experience", progress.clamp(0.0, 1.0), 1.0, 0.0)]);
    }

    /// The size of the player's own body, which the client collides with. A client shrinks
    /// its player when it dies or lies down in a bed and does not grow it back by itself:
    /// Mojang's server sends 0.2 x 0.2 then and 0.6 x 1.8 after the respawn or on getting up.
    /// Without the second one the player walks part of the way into blocks from then on (and
    /// suffocates in them).
    pub(super) fn own_size(&mut self, width: f32, height: f32) {
        let id = self.id;
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(2);
            meta(b, KEY_WIDTH, META_T_F32);
            b.f32_le(width);
            meta(b, KEY_HEIGHT, META_T_F32);
            b.f32_le(height);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    /// How big the player is (the `scale` attribute). The client makes its body's size bigger or
    /// smaller by it, so that size is told as ever (as by Mojang's server, for which a pack made
    /// players twice as big). One that does not know that it is bigger walks into blocks.
    pub(super) fn own_scale_event(&mut self, list: &[crate::game::attribute::Attr]) {
        if let Some(scale) = list.iter().find(|a| a.id == crate::game::attribute::SCALE) {
            self.tell_own_scale(scale.value() as f32);
        }
    }

    fn tell_own_scale(&mut self, scale: f32) {
        if std::mem::replace(&mut self.own_scale, scale) != scale {
            self.tell_scale(self.id, scale);
        }
    }

    /// Another player grew or shrank (`own_scale_event`).
    pub(super) fn other_scale_event(&mut self, id: i32, list: &[crate::game::attribute::Attr]) {
        let Some(new) = list.iter().find(|a| a.id == crate::game::attribute::SCALE) else { return };
        let Some(o) = self.others.get_mut(&id) else { return };
        let old = scale_of(o);
        // (Kept for when its body is shown later.)
        let attrs = std::sync::Arc::make_mut(&mut o.attrs);
        attrs.retain(|a| a.id != new.id);
        attrs.push(new.clone());
        let scale = scale_of(o);
        if scale != old && self.stage == Stage::Playing {
            self.tell_scale(id, scale);
        }
    }

    fn tell_scale(&mut self, id: i32, scale: f32) {
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(1);
            meta(b, KEY_SCALE, META_T_F32);
            b.f32_le(scale);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    /// Alive again, in a new body: as big as any player's. (If it is to be bigger, that is told
    /// with its attributes.)
    pub(super) fn own_new_body(&mut self) {
        self.own_size(0.6, 1.8);
        self.tell_own_scale(1.0);
    }

    /// Where recovery compasses point: the player's last death.
    pub(super) fn tell_last_death(&mut self) {
        let Some((dim, [x, y, z])) = self.last_death else { return };
        // Of two dimensions that are one to Bedrock the other one does not count.
        let there = dim == self.dim || dim.bedrock_id() != self.dim.bedrock_id();
        let id = self.id;
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(3);
            meta(b, KEY_LAST_DEATH_POS, META_T_POS);
            b.block_pos(x, y, z);
            meta(b, KEY_LAST_DEATH_DIMENSION, META_T_I32);
            b.zz32(dim.bedrock_id());
            meta(b, KEY_HAS_DIED, META_T_BYTE);
            b.u8(there as u8);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
    }

    pub(super) fn died_event(&mut self, message: &str) {
        self.dead = true;
        self.attributes(&[("minecraft:health", 0.0, 20.0, 20.0)]);
        self.own_size(0.2, 0.2);
        let msg = message.to_string();
        self.send(DEATH_INFO, |b| {
            b.str(&msg);
            b.uvar(0);
        });
    }

    pub(super) fn respawned_event(&mut self, pos: Pos) {
        self.dead = false;
        self.pos = pos;
        // (Of the new body only what is unlike the usual is told.)
        self.jump_effect = None;
        if std::mem::take(&mut self.jump_more) > 0 {
            self.tell_effect_gone(crate::game::effect::JUMP_BOOST);
        }
        let id = self.id;
        self.send(RESPAWN, |b| {
            b.vec3(pos.x as f32, (pos.y + EYE) as f32, pos.z as f32);
            b.u8(1); // ready to spawn
            b.uvar64(id as u64);
        });
        self.own_data();
        self.own_new_body();
        self.put_again(pos);
        self.center = None;
        self.update_chunks();
    }

    /// Take the client's player somewhere else, as Mojang's server does for /tp. It keeps the look it is told.
    pub(super) fn teleport(&mut self, pos: Pos) {
        self.place(pos, MOVE_TELEPORT);
    }

    /// The same for one who starts anew there: back from the dead, or whoever only watches.
    pub(super) fn put_again(&mut self, pos: Pos) {
        self.place(pos, MOVE_RESET);
    }

    fn place(&mut self, pos: Pos, mode: u8) {
        if self.stage == Stage::Playing {
            self.tp_wait = Some((pos, 0));
        }
        self.move_self(pos, mode);
    }

    /// The client has come out of a dimension change and looks straight ahead, though it was told to look up or
    /// down as before (seen on an Xbox). `pos`: from the input it sent just now. It is told once more, now that
    /// it is there; where it stands and which way it faces stay its own.
    pub(super) fn look_as_before(&mut self, pos: &mut Pos) {
        let Some(l) = &mut self.look_kept else { return };
        let (left, pitch) = (l.inputs, l.pitch);
        let level = l.arrived && pos.pitch.abs() < 0.01 && pitch.abs() > 1.0;
        l.inputs -= 1;
        if l.inputs == 0 {
            self.look_kept = None;
        }
        if level {
            pos.pitch = pitch;
            // (Its answer takes a while.)
            if left.is_multiple_of(LOOK_AGAIN) {
                self.move_self(*pos, MOVE_ROTATION);
            }
        }
    }

    fn move_self(&mut self, pos: Pos, mode: u8) {
        let id = self.id;
        self.send(MOVE_PLAYER, |b| {
            b.uvar64(id as u64);
            b.vec3(pos.x as f32, (pos.y + EYE) as f32, pos.z as f32);
            b.f32_le(pos.pitch);
            b.f32_le(pos.yaw);
            b.f32_le(pos.yaw);
            b.u8(mode);
            b.bool(pos.on_ground);
            b.uvar64(0);
            b.bool(mode == MOVE_TELEPORT);
            if mode == MOVE_TELEPORT {
                b.i32_le(3); // why: a command
                b.i32_le(1); // what did it, as Mojang says it of a command
            }
            b.uvar64(0);
        });
    }

    /// The Java game events Bedrock has no packet for, as Geyser plays them: 6, an arrow
    /// of this player's hitting another player, is the orb sound at the player, low.
    /// 10, an elder guardian's curse, is an event of the player's own (BDS 1.26.71).
    pub(super) fn game_event(&mut self, event: u8) {
        if event == 10 {
            return self.actor_event(self.id, 35, 0);
        }
        if event != 6 {
            return;
        }
        let pos = [self.pos.x as f32, self.pos.y as f32, self.pos.z as f32];
        self.send(PLAY_SOUND, |b| {
            b.str("random.orb");
            b.zz32((pos[0] * 8.0) as i32);
            b.zz32((pos[1] * 8.0) as i32);
            b.zz32((pos[2] * 8.0) as i32);
            b.f32_le(1.0);
            b.f32_le(0.5);
            b.zz32(0); // loop count
            b.bool(false); // bypass the listener range check
            b.bool(false); // handle
            b.bool(false); // playback position
            b.bool(false); // start delay
            b.bool(false); // attach options
        });
    }

    pub(super) fn velocity_event(&mut self, id: i32, v: [f64; 3]) {
        self.send(SET_ACTOR_MOTION, |b| {
            b.uvar64(id as u64);
            b.vec3(v[0] as f32, v[1] as f32, v[2] as f32);
            b.uvar64(0);
        });
    }

    /// Vanilla's explosion packet as Geyser translates it: the block explosion level event
    /// (BDS sends it), the explosion particle and the explode sound.
    pub(super) fn explosion(&mut self, center: [f64; 3], radius: f32, small: bool, blast: crate::game::Blast, silent: bool) {
        use crate::game::Blast;
        if !self.loaded.contains(&ChunkPos::of_block(center[0].floor() as i32, center[2].floor() as i32)) {
            return;
        }
        let (small_p, large_p, _, block_particles) = blast.look();
        let sound = match blast {
            Blast::Normal => "explode",
            Blast::WindCharge | Blast::WindBurst(_) | Blast::WindCharged => "wind_charge.burst",
            Blast::BreezeWindCharge => "breeze_wind_charge.burst",
            Blast::Own(..) => "",
        };
        let own = if let Blast::Own(o, _) = blast { Some(o) } else { None };
        let block_particles = own.map_or(block_particles, |o| !o.block_particles.is_empty());
        let mut tag = crate::nbt::Compound::new();
        tag.insert("originX", crate::nbt::Tag::Float(center[0] as f32));
        tag.insert("originY", crate::nbt::Tag::Float(center[1] as f32));
        tag.insert("originZ", crate::nbt::Tag::Float(center[2] as f32));
        let mut nbt = Vec::new();
        crate::nbt::write_bedrock_network(&tag, &mut nbt);
        // The event data is the compound's tags without the root's type and name.
        let body = nbt[2..].to_vec();
        if block_particles || blast == Blast::WindCharge {
            self.send(LEVEL_EVENT_GENERIC, |b| {
                b.zz32(LEVEL_EVENT_PARTICLE_BLOCK_EXPLOSION);
                b.bytes(&body);
            });
        }
        let ty = crate::game::particle::by_name(if small { small_p } else { large_p }).unwrap_or(0);
        let particle = match own {
            Some(o) => if small { &o.small } else { &o.large }.as_ref().map_or("", |p| p.bedrock),
            None => crate::game::particle::bedrock_name(ty),
        };
        // What Mojang's server sends for a wind charge, the Wind Burst enchantment and the wind
        // charged.
        let gust = match blast {
            Blast::WindCharge => 1,
            Blast::WindBurst(_) => 3,
            Blast::WindCharged => 4,
            _ => 0,
        };
        if gust != 0 {
            self.send(LEVEL_EVENT, |b| {
                b.zz32(3614);
                b.vec3(center[0] as f32, center[1] as f32, center[2] as f32);
                b.zz32(gust);
            });
        } else if blast == Blast::BreezeWindCharge {
            self.send(LEVEL_EVENT, |b| {
                b.zz32(LEVEL_EVENT_BREEZE_WIND_EXPLOSION);
                b.vec3(center[0] as f32, center[1] as f32, center[2] as f32);
                b.zz32(3);
            });
        } else if blast == Blast::Normal {
            self.send(LEVEL_EVENT, |b| {
                b.zz32(LEVEL_EVENT_PARTICLES_EXPLOSION);
                b.vec3(center[0] as f32, center[1] as f32, center[2] as f32);
                b.zz32(radius as i32);
            });
        } else if !particle.is_empty() {
            let dim = self.dim.bedrock_id();
            self.send(SPAWN_PARTICLE_EFFECT, |b| {
                b.u8(dim as u8);
                b.zz64(-1);
                b.vec3(center[0] as f32, center[1] as f32, center[2] as f32);
                b.str(particle);
                b.bool(false);
            });
        }
        if silent {
            return;
        }
        if let Some(o) = own {
            if let Some(id) = &o.sound {
                self.cmd_event(&crate::game::command_out::CmdEvent::Sound { id: id.id.clone(), range: id.range, category: 4, pos: center, volume: 4.0, pitch: 0.7, seed: 0 });
            }
            return;
        }
        self.send(LEVEL_SOUND_EVENT, |b| {
            b.str(sound);
            b.vec3(center[0] as f32, center[1] as f32, center[2] as f32);
            b.zz32(-1);
            b.str(""); // no entity
            b.bool(false); // baby
            b.bool(false); // relative volume
            b.i64_le(-1);
            b.bool(false); // no separate firing position
        });
    }

    pub(super) fn game_mode_event(&mut self, gm: u8) {
        self.gamemode = gm;
        self.flight.game_mode(gm);
        self.send(SET_PLAYER_GAME_TYPE, |b| b.zz32(game_type(gm)));
        self.send_abilities();
    }

    // ---------- entities ----------

    pub(super) fn spawn_entity(&mut self, e: &EntitySnapshot) {
        if self.stage != Stage::Playing || !self.loaded.contains(&ChunkPos::of_block(e.pos[0].floor() as i32, e.pos[2].floor() as i32)) {
            // Not before the client has its chunk: it goes out with it (`entities_in_chunks`).
            self.pending_entities.insert(e.id, e.clone());
            return;
        }
        let rise = if matches!(e.kind, EntityKind::Tnt { .. } | EntityKind::FallingBlock(..)) { BLOCK_MIDDLE } else { 0.0 };
        let (p, v) = ([e.pos[0], e.pos[1] + rise, e.pos[2]], e.vel);
        self.late.remove(&e.id);
        self.entities.insert(e.id, Thing { at: p.map(|c| c as f32), rise });
        let gravity = entity_flags(e);
        // A name that always shows (Java shows the others only on what can be aimed at).
        let name = e.look.as_ref().filter(|l| l.name_visible).and_then(|l| l.name.as_ref()).map(|n| crate::text::Text((**n).clone()).to_bedrock());
        match &e.kind {
            EntityKind::Item(s) => {
                let s = s.clone();
                self.send(ADD_ITEM_ACTOR, |b| {
                    b.zz64(e.id as i64);
                    b.uvar64(e.id as u64);
                    item::write_instance(b, &s, 0);
                    b.vec3(p[0] as f32, p[1] as f32, p[2] as f32);
                    b.vec3(v[0] as f32, v[1] as f32, v[2] as f32);
                    b.uvar(1 + name_meta_len(&name));
                    meta(b, META_FLAGS, META_T_I64);
                    b.zz64(gravity);
                    name_meta(b, &name);
                    b.bool(e.fished);
                });
            }
            EntityKind::Xp(value) => {
                let value = *value;
                self.send(ADD_ACTOR, |b| {
                    b.zz64(e.id as i64);
                    b.uvar64(e.id as u64);
                    b.str("minecraft:xp_orb");
                    b.vec3(p[0] as f32, p[1] as f32, p[2] as f32);
                    b.vec3(v[0] as f32, v[1] as f32, v[2] as f32);
                    for _ in 0..4 {
                        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
                    }
                    b.uvar(0); // attributes
                    b.uvar(4 + name_meta_len(&name));
                    meta(b, META_FLAGS, META_T_I64);
                    b.zz64(gravity);
                    meta(b, META_VALUE, META_T_I32);
                    b.zz32(value as i32);
                    box_meta(b, ORB_SIZE);
                    name_meta(b, &name);
                    b.uvar(0); // int properties
                    b.uvar(0); // float properties
                    b.uvar(0); // links
                    b.bool(false); // not riding a block
                });
            }
            EntityKind::Tnt { fuse, .. } => {
                let fuse = *fuse;
                self.send(ADD_ACTOR, |b| {
                    b.zz64(e.id as i64);
                    b.uvar64(e.id as u64);
                    b.str("minecraft:tnt");
                    b.vec3(p[0] as f32, p[1] as f32, p[2] as f32);
                    b.vec3(v[0] as f32, v[1] as f32, v[2] as f32);
                    for _ in 0..4 {
                        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
                    }
                    b.uvar(0); // attributes
                    b.uvar(4 + name_meta_len(&name));
                    meta(b, META_FLAGS, META_T_I64);
                    b.zz64(gravity | 1 << FLAG_IGNITED);
                    meta(b, META_FUSE_TIME, META_T_I32);
                    b.zz32(fuse);
                    box_meta(b, BLOCK_SIZE);
                    name_meta(b, &name);
                    b.uvar(0); // int properties
                    b.uvar(0); // float properties
                    b.uvar(0); // links
                    b.bool(false); // not riding a block
                });
            }
            EntityKind::FallingBlock(state, _) => {
                let block = crate::data::java_to_bedrock()[*state as usize];
                self.send(ADD_ACTOR, |b| {
                    b.zz64(e.id as i64);
                    b.uvar64(e.id as u64);
                    b.str("minecraft:falling_block");
                    b.vec3(p[0] as f32, p[1] as f32, p[2] as f32);
                    b.vec3(v[0] as f32, v[1] as f32, v[2] as f32);
                    for _ in 0..4 {
                        b.f32_le(0.0); // pitch, yaw, head yaw, body yaw
                    }
                    b.uvar(0); // attributes
                    b.uvar(4 + name_meta_len(&name));
                    meta(b, META_FLAGS, META_T_I64);
                    b.zz64(gravity);
                    meta(b, META_VARIANT, META_T_I32);
                    b.zz32(block as i32);
                    box_meta(b, BLOCK_SIZE);
                    name_meta(b, &name);
                    b.uvar(0); // int properties
                    b.uvar(0); // float properties
                    b.uvar(0); // links
                    b.bool(false); // not riding a block
                });
            }
        }
    }

    pub(super) fn remove_entities(&mut self, ids: &[i32]) {
        for &id in ids {
            if self.settling.iter().any(|s| s.0 == id) {
                continue;
            }
            if self.entities.remove(&id).is_some() {
                self.send(REMOVE_ACTOR, |b| b.zz64(id as i64));
            }
        }
    }

    /// What fell and landed goes once the client had the time to build its block into the world.
    pub(super) fn tick_settling(&mut self) {
        let mut gone = Vec::new();
        self.settling.retain_mut(|(id, ticks)| {
            *ticks -= 1;
            if *ticks == 0 {
                gone.push(*id);
            }
            *ticks > 0
        });
        self.remove_entities(&gone);
    }

    /// Entities the game showed before the client had their chunk go out with it.
    pub(super) fn entities_in_chunks(&mut self, sent: &[ChunkPos]) {
        if self.stage != Stage::Playing || self.pending_entities.is_empty() {
            return;
        }
        let mut here: Vec<i32> = self.pending_entities.values().filter(|e| sent.contains(&ChunkPos::of_block(e.pos[0].floor() as i32, e.pos[2].floor() as i32))).map(|e| e.id).collect();
        here.sort_unstable();
        for id in here {
            if let Some(e) = self.pending_entities.remove(&id) {
                self.spawn_entity(&e);
            }
        }
    }

    /// They were put somewhere: this is told at once.
    pub(super) fn entities_moved(&mut self, moves: &[(i32, [f64; 3], [f64; 3])]) {
        self.things_go(moves, None);
    }

    /// They go on, by themselves: `at` says which tick of a round this is, and so of which far
    /// ones it is time to say where they are.
    pub(super) fn things_go(&mut self, moves: &[(i32, [f64; 3], [f64; 3])], at: Option<u8>) {
        let profile = self.tune.tuner.profile();
        let near = if profile.entity_every <= 1 { f64::INFINITY } else { (profile.entity_near as f64).powi(2) };
        for &(id, p, v) in moves {
            if let Some(e) = self.pending_entities.get_mut(&id) {
                (e.pos, e.vel) = (p, v);
                // (It may have come from a chunk that is not there to one that is.)
                if self.stage == Stage::Playing && self.loaded.contains(&ChunkPos::of_block(p[0].floor() as i32, p[2].floor() as i32)) {
                    let e = self.pending_entities.remove(&id).expect("it is there");
                    self.spawn_entity(&e);
                }
                continue;
            }
            if !self.entities.contains_key(&id) {
                continue;
            }
            let far = (p[0] - self.pos.x).powi(2) + (p[1] - self.pos.y).powi(2) + (p[2] - self.pos.z).powi(2);
            let pace = if at.is_some() { crate::game::sim::light_tracker::pace(far) } else { 1 };
            if far >= near {
                // (As with mobs: fewer packets, but always the last place.)
                self.late.insert(id, p);
                self.late_due.get_or_insert_with(|| Instant::now() + Duration::from_millis(50 * profile.entity_every as u64));
                continue;
            }
            if at.is_some_and(|at| at % pace != 0) {
                continue;
            }
            self.late.remove(&id);
            self.entity_goes(id, p, pace as u16);
        }
    }

    /// Tell of the moves that waited (`late`).
    pub(super) fn entities_late(&mut self, now: Instant) {
        if self.late_due.is_none_or(|t| now < t) {
            return;
        }
        self.late_due = None;
        let ticks = self.tune.tuner.profile().entity_every.max(1) as u16;
        for (id, p) in std::mem::take(&mut self.late) {
            self.entity_goes(id, p, ticks);
        }
    }

    /// An item, orb, falling block or lit TNT is there within `ticks`.
    fn entity_goes(&mut self, id: i32, p: [f64; 3], ticks: u16) {
        let Some(t) = self.entities.get_mut(&id) else { return };
        let was = std::mem::replace(&mut t.at, [p[0], p[1] + t.rise, p[2]].map(|c| c as f32));
        let (to, news) = (t.at, (0..3).filter(|&k| was[k] != t.at[k]).fold(0, |n, k| n | 1 << k));
        if news != 0 {
            let at_once = (0..3).any(|k| (to[k] - was[k]).abs() > LEAP * ticks as f32);
            self.send(MOVE_ACTOR_DELTA, |b| crate::bedrock::mobs::put_delta(b, id, to, [0; 3], news, false, at_once, ticks));
        }
    }

    /// Riders of what nothing rides here, or that ride nothing here (items, falling blocks
    /// and the like): they are held up by being put on their seats.
    pub(super) fn seats_moved(&mut self, seats: &[(i32, [f64; 3])]) {
        for &(id, pos) in seats {
            if let Some(m) = self.mobs.get_mut(&id) {
                let moved = crate::bedrock::mobs::seated(id, m, pos);
                self.send_all(moved);
                self.note_step(id);
            } else {
                self.entities_moved(&[(id, pos, [0.0; 3])]);
            }
        }
    }

    /// An item or orb started or stopped burning: its flags again.
    pub(super) fn entity_flags_changed(&mut self, e: &EntitySnapshot) {
        if !self.entities.contains_key(&e.id) {
            return;
        }
        let flags = entity_flags(e);
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(e.id as u64);
            b.uvar(1);
            meta(b, META_FLAGS, META_T_I64);
            b.zz64(flags);
            b.uvar(0); // int properties
            b.uvar(0); // float properties
            b.uvar64(0); // tick
        });
    }

    pub(super) fn entity_changed(&mut self, e: &EntitySnapshot) {
        // Bedrock cannot change an item entity's stack in place: replace it.
        if self.entities.remove(&e.id).is_some() {
            self.send(REMOVE_ACTOR, |b| b.zz64(e.id as i64));
        }
        self.spawn_entity(e);
    }

    pub(super) fn take_item(&mut self, collector: i32, item: i32) {
        let visible_collector = collector == self.id || self.others.contains_key(&collector);
        if (self.entities.contains_key(&item) || self.mobs.contains_key(&item)) && visible_collector {
            self.send(TAKE_ITEM_ACTOR, |b| {
                b.uvar64(item as u64);
                b.uvar64(collector as u64);
            });
        }
    }

    pub(super) fn equipment(&mut self, id: i32, eq: &[ItemStack; 6]) {
        if id == self.id || self.stage != Stage::Playing || !self.others.contains_key(&id) {
            return;
        }
        let eq = eq.clone();
        let shown = self.bodies.entry(id).or_default();
        shown.shields = [0, 1].map(|h| eq[h].is_shield());
        // Only what changed (everything when the player appears).
        let old = shown.equipment.replace(Box::new(eq.clone()));
        let same = |i: usize| old.as_ref().is_some_and(|o| o[i] == eq[i]);
        if shown.turning && shown.shields != [false; 2] && !self.shield_turns.iter().any(|t| t.1 == id) {
            shown.turning = false;
            self.other_data(id);
        }
        for (i, window) in [(0, 0u8), (1, WINDOW_OFFHAND as u8)] {
            if same(i) {
                continue;
            }
            let stack = &eq[i];
            self.send(MOB_EQUIPMENT, |b| {
                b.uvar64(id as u64);
                item::write_instance(b, stack, 0);
                b.u8(0);
                b.u8(0);
                b.u8(window);
            });
        }
        if (2..6).all(same) {
            return;
        }
        self.send(MOB_ARMOUR_EQUIPMENT, |b| {
            b.uvar64(id as u64);
            for i in [5, 4, 3, 2] {
                item::write_instance(b, &eq[i], 0); // head, chest, legs, feet
            }
            item::write_instance(b, &ItemStack::EMPTY, 0); // body
        });
    }

    /// The hurt animation. A fall says where, as Mojang's server does.
    pub(super) fn hurt_event(&mut self, id: i32, cause: i32, pos: &Pos) {
        let at = (cause == crate::bedrock::mobs::HURT_BY_FALL).then_some([pos.x, pos.y + EYE, pos.z]);
        self.actor_event_at(id, ACTOR_EVENT_HURT, cause, at);
    }

    pub(super) fn actor_event(&mut self, id: i32, event: u8, data: i32) {
        self.actor_event_at(id, event, data, None);
    }

    fn actor_event_at(&mut self, id: i32, event: u8, data: i32, at: Option<[f64; 3]>) {
        if id != self.id && !self.others.contains_key(&id) && !self.entities.contains_key(&id) {
            return;
        }
        self.send(ACTOR_EVENT, |b| {
            b.uvar64(id as u64);
            b.u8(event);
            b.zz32(data);
            b.bool(at.is_some());
            if let Some([x, y, z]) = at {
                b.vec3(x as f32, y as f32, z as f32);
            }
        });
    }

    pub(super) fn crit(&mut self, id: i32, magic: bool) {
        if id != self.id && !self.others.contains_key(&id) && !self.mobs.contains_key(&id) {
            return;
        }
        self.send(ANIMATE, |b| {
            b.u8(if magic { 5 } else { 4 }); // (magic) critical hit
            b.uvar64(id as u64);
            b.f32_le(55.0);
            b.bool(false);
            b.u8(0);
        });
    }

    /// A player lay down in a bed (`Some`) or got up: the sleeping player flag and the bed
    /// position, and the wake-up animation.
    /// Another player lies without a bed, or got up from there: the block they are in is their bed.
    pub(super) fn lie_down(&mut self, id: i32) {
        let Some(o) = self.others.get(&id) else { return };
        let at = [o.pos.x, o.pos.y, o.pos.z].map(|v| v.floor() as i32);
        self.sleeping(id, lies(&o.look).then_some(at));
    }

    pub(super) fn sleeping(&mut self, id: i32, bed: Option<[i32; 3]>) {
        if self.stage != Stage::Playing || (id != self.id && !self.others.contains_key(&id)) {
            return;
        }
        if bed.is_none() {
            self.send(ANIMATE, |b| {
                b.u8(3); // wake up
                b.uvar64(id as u64);
                b.f32_le(0.0);
                b.bool(false);
                b.u8(0);
            });
        }
        let [x, y, z] = bed.unwrap_or_default();
        self.send(SET_ACTOR_DATA, |b| {
            b.uvar64(id as u64);
            b.uvar(2);
            meta(b, KEY_PLAYER_FLAGS, META_T_BYTE);
            b.u8(if bed.is_some() { PLAYER_FLAG_SLEEP } else { 0 });
            meta(b, KEY_BED_POSITION, META_T_POS);
            b.block_pos(x, y, z);
            b.uvar(0);
            b.uvar(0);
            b.uvar64(0);
        });
        // The client shrinks its own player in bed too, and has to be told that it is up again.
        if id == self.id {
            self.abed = bed.is_some();
            match bed {
                Some(_) => self.own_size(0.2, 0.2),
                None => self.own_size(0.6, 1.8),
            }
        }
    }

    /// The player's own spawn point moved to a bed or anchor (SetSpawnPosition, player
    /// spawn): the client then doesn't announce the bed as a new spawn point itself.
    pub(super) fn spawn_point(&mut self, dim: Dim, pos: [i32; 3]) {
        if self.stage != Stage::Playing {
            return;
        }
        self.send(SET_SPAWN_POSITION_ID, |b| {
            b.zz32(0); // player spawn
            b.block_pos(pos[0], pos[1], pos[2]);
            b.zz32(dim.bedrock_id());
            b.block_pos(pos[0], pos[1], pos[2]);
        });
    }

    /// The shields that moved a tick or two ago (TransitionBlocking).
    pub(super) fn flush_shield_turns(&mut self) {
        if self.shield_turns.is_empty() {
            // (With no shield in its hands TransitionBlocking stays on, until it takes one.)
            if self.bodies.get(&self.id).is_some_and(|b| b.turning) && self.own_shields() != [false; 2] {
                self.bodies.entry(self.id).or_default().turning = false;
                self.own_shield();
            }
            return;
        }
        let now = Instant::now();
        while let Some(i) = self.shield_turns.iter().position(|t| t.0 <= now) {
            let (_, id, turn) = self.shield_turns.remove(i);
            if let Some(b) = self.bodies.get_mut(&id) {
                match turn {
                    ShieldTurn::Turning(on) => b.turning = on,
                    ShieldTurn::Unstruck => b.guarded = false,
                    ShieldTurn::Rested => b.rests = false,
                }
                self.shield_data(id);
            }
        }
    }

    /// A shield stopped a blow (`Event::Guarded`): both flags for a tick; one that was put down
    /// is up no longer, however low its holder crouches, until it has rested.
    pub(super) fn guarded(&mut self, id: i32, rests: u16) {
        if self.stage != Stage::Playing || id != self.id && !self.others.contains_key(&id) {
            return;
        }
        self.bodies.entry(id).or_default().guarded = true;
        self.shield_data(id);
        self.shield_turns.retain(|t| t.1 != id || !matches!(t.2, ShieldTurn::Unstruck));
        self.shield_turns.push((Instant::now() + Duration::from_millis(50), id, ShieldTurn::Unstruck));
        if rests > 0 {
            self.shield_rests(id, rests);
        }
    }

    /// A Bedrock player's arm swings (`Event::ShieldDown`): no shield is up meanwhile.
    pub(super) fn shield_down(&mut self, id: i32, ticks: u16) {
        if self.stage != Stage::Playing || id != self.id && !self.others.contains_key(&id) {
            return;
        }
        self.shield_rests(id, ticks);
        self.shield_data(id);
    }

    /// Nothing blocks for so many ticks, or for as long as it was told before if that is longer.
    fn shield_rests(&mut self, id: i32, ticks: u16) {
        let until = Instant::now() + Duration::from_millis(ticks as u64 * 50);
        self.bodies.entry(id).or_default().rests = true;
        if self.shield_turns.iter().any(|t| t.1 == id && matches!(t.2, ShieldTurn::Rested) && t.0 >= until) {
            return;
        }
        self.shield_turns.retain(|t| t.1 != id || !matches!(t.2, ShieldTurn::Rested));
        self.shield_turns.push((until, id, ShieldTurn::Rested));
    }

    /// What a player, itself or another, is seen doing with its shield.
    pub(super) fn shield_data(&mut self, id: i32) {
        if id == self.id { self.own_shield() } else { self.other_data(id) }
    }

    /// Another player started or stopped using the item in a hand. A shield goes up by the
    /// blocking flag instead (Geyser: `LivingEntity.setLivingEntityFlags`).
    pub(super) fn using(&mut self, id: i32, hand: Option<u8>) {
        let shield = hand.is_some_and(|h| self.bodies.get(&id).is_some_and(|b| b.shields[(h != 0) as usize]));
        self.set_acting(id, ACTING_USES | ACTING_BLOCKS, match hand {
            None => 0,
            Some(_) if shield => ACTING_BLOCKS,
            Some(_) => ACTING_USES,
        });
    }

    /// Another player started or stopped doing something: its flags again, with its pose,
    /// so none undoes the other. `on` are the bits of `bits` that are set now.
    fn set_acting(&mut self, id: i32, bits: u8, on: u8) {
        if id == self.id || !self.others.contains_key(&id) {
            return;
        }
        let a = &mut self.bodies.entry(id).or_default().acting;
        *a = *a & !bits | on;
        self.other_data(id);
    }

    /// Another player's riptide spin (Geyser: Java's spin attack flag is DAMAGE_NEARBY_MOBS).
    /// The spinning player's own client spins by itself.
    pub(super) fn spin_attack(&mut self, id: i32, on: bool) {
        self.set_acting(id, ACTING_SPINS, if on { ACTING_SPINS } else { 0 });
    }

    /// A player's body plays one of the plugins' animations, or is done with it.
    pub(super) fn player_move(&mut self, id: i32, play: Option<usize>) {
        if self.stage != Stage::Playing || !(id == self.id || self.others.contains_key(&id)) {
            return;
        }
        let name = play
            .and_then(|i| crate::plugin::content::get()?.moves().get(i))
            .map(|m| m.bedrock_name());
        let name = name
            .as_deref()
            .unwrap_or(crate::plugin::player_moves::bedrock_rest());
        let (packet, body) = super::super::held::animate(id, (name, "flint.player_move"), "");
        self.send(packet, |b| b.bytes(&body));
    }

    /// A player stands still on a ship that sails, or does no more: their legs are not to walk because of
    /// where that takes them.
    pub(super) fn stands_aboard(&mut self, id: i32, on: bool) {
        use crate::plugin::player_moves as moves;
        if self.stage != Stage::Playing || !(id == self.id || self.others.contains_key(&id)) {
            return;
        }
        let name = if on { moves::ABOARD } else { moves::bedrock_rest() };
        let (packet, body) = super::super::held::animate(id, (name, "flint.aboard"), "");
        self.send(packet, |b| b.bytes(&body));
    }

    /// A block broke: its particles and sound, for the breaker too (with server-authoritative
    /// breaking its client waits for them, as Dragonfly and PocketMine send them).
    pub(super) fn block_broken(&mut self, by: i32, x: i32, y: i32, z: i32, state: u16) {
        // (Mojang's server lets fire go without a word when water comes, and has an event of its own
        // for a player who puts it out. A portal falls to nothing as quietly.)
        let reg = data::blocks::registry();
        let quiet = matches!(reg.block_of(state).name, "fire" | "soul_fire" | "nether_portal");
        if by == crate::game::JAVA_ONLY || quiet && by <= 0 || !self.loaded.contains(&ChunkPos::of_block(x, z)) {
            return;
        }
        let hash = data::java_to_bedrock().get(state as usize).copied().unwrap_or(0);
        let mut event = LEVEL_EVENT_DESTROY_BLOCK;
        if let Some((ox, oy, oz)) = crate::game::place::other_half(x, y, z, state) {
            // (Both go within a moment of the same tick.)
            match self.half_broken.filter(|(.., when)| when.elapsed().as_millis() < 30) {
                // Java's game tells twice of the half a creative player hits; Bedrock's once.
                Some((heard, ..)) if heard == [x, y, z] => return,
                // Beds are heard once: the second half goes without a sound.
                Some((_, other, _)) if other == [x, y, z] => {
                    if reg.prop(state, "part").is_some() {
                        event = LEVEL_EVENT_DESTROY_BLOCK_SILENTLY;
                    }
                }
                _ => self.half_broken = Some(([x, y, z], [ox, oy, oz], Instant::now())),
            }
        }
        self.level_event(event, x, y, z, hash as i32);
        // Pots have sounds of their own, whether they come down whole or in sherds.
        if reg.block_of(state).name == "decorated_pot" {
            let name = if reg.prop(state, "cracked") == Some("true") { "shatter_pot" } else { "break_pot" };
            self.level_sound_at(name, [x as f32, y as f32, z as f32], hash as i32);
        }
    }

    /// Someone's mining progress: the crack overlay, which the client animates from the speed
    /// it gets at the start. The breaker's own client needs it too: with server-authoritative
    /// breaking it shows no cracks of its own.
    pub(super) fn break_progress(&mut self, by: i32, x: i32, y: i32, z: i32, stage: i8, ticks: u16) {
        // (Each place of a plugin block that takes several is drawn by itself.)
        let mut places: Vec<_> = match self.world.loaded_block(x, y, z).and_then(crate::data::places::of) {
            Some(w) => w.all(w.first([x, y, z])).map(|([x, y, z], _)| (x, y, z)).collect(),
            None => vec![(x, y, z)],
        };
        places.retain(|&(x, _, z)| self.loaded.contains(&ChunkPos::of_block(x, z)));
        // A client's own dig began when it said so, and the answer has been on its way since.
        let late = if by == self.id { self.tune.tuner.latency_ms().map_or(0, |ms| (ms.min(5000) + 25) / 50) as u16 } else { 0 };
        for (ev, at, data) in self.cracking.told(by, &places, stage, ticks, late) {
            self.crack_event(ev, at, data);
        }
    }

    pub(super) fn block_changed_crack(&mut self, x: i32, y: i32, z: i32, state: u16) {
        if self.cracking.is_empty() {
            return;
        }
        let air = data::blocks::registry().info(state).has(data::blocks::flag::AIR);
        if let Some((ev, at, data)) = self.cracking.changed((x, y, z), air) {
            self.crack_event(ev, at, data);
        }
    }

    /// The client punched the block it is breaking (every tick): the particles on that face
    /// and, every fifth punch, the hit sound, as Dragonfly sends them.
    pub(super) fn punch_block(&mut self, x: i32, y: i32, z: i32, face: i32) {
        self.digging.blows += 1;
        self.dug(x, y, z, face, self.digging.blows % 5 == 0);
    }

    /// One tick of digging: the splinters on that face and, on every fifth (for others from
    /// the first on, as Mojang's server does it), the sound of the blow.
    pub(super) fn dug(&mut self, x: i32, y: i32, z: i32, face: i32, knock: bool) {
        if !(0..6).contains(&face) || !self.loaded.contains(&ChunkPos::of_block(x, z)) {
            return;
        }
        let state = self.world.get_block(x, y, z);
        let hash = data::java_to_bedrock().get(state as usize).copied().unwrap_or(0) as i32;
        self.send(LEVEL_EVENT, |b| {
            b.zz32(LEVEL_EVENT_PARTICLE_PUNCH_BLOCK_DOWN + face);
            // At the block's centre, where Mojang's server puts it.
            b.vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
            b.zz32(hash);
        });
        if knock {
            self.level_sound_at("hit", [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5], hash);
        }
    }

    /// A level sound that nobody in particular makes.
    fn level_sound_at(&mut self, name: &str, at: [f32; 3], extra: i32) {
        self.send(LEVEL_SOUND_EVENT, |b| {
            b.str(name);
            b.vec3(at[0], at[1], at[2]);
            b.zz32(extra);
            b.str(""); // no entity
            b.bool(false); // baby
            b.bool(false); // relative volume
            b.i64_le(-1);
            b.bool(false); // no separate firing position
        });
    }

    /// A crack overlay event: at the block's own coordinates, as Mojang's server sends it.
    fn crack_event(&mut self, ev: i32, (x, y, z): (i32, i32, i32), data: i32) {
        if !self.loaded.contains(&ChunkPos::of_block(x, z)) {
            return;
        }
        self.send(LEVEL_EVENT, |b| {
            b.zz32(ev);
            b.vec3(x as f32, y as f32, z as f32);
            b.zz32(data);
        });
    }

    fn level_event(&mut self, ev: i32, x: i32, y: i32, z: i32, data: i32) {
        self.send(LEVEL_EVENT, |b| {
            b.zz32(ev);
            b.vec3(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
            b.zz32(data);
        });
    }
}

/// One entity-metadata key and its type (with the legacy type byte).
pub(super) fn meta(b: &mut Vec<u8>, key: u32, ty: u32) {
    b.uvar(key);
    b.uvar(ty);
    b.u8(ty as u8);
}

fn skip_legacy_slots(r: &mut Reader) -> DResult<()> {
    let n = r.uvar()?.min(64);
    for _ in 0..n {
        r.u8()?;
        let k = r.uvar()? as usize;
        r.skip(k)?;
    }
    Ok(())
}

fn skip_actions(r: &mut Reader) -> DResult<()> {
    read_drop(r).map(|_| ())
}

/// A transaction's actions, and what they drop if that is what they do: the slot of the
/// inventory and how many. The client says so with two actions, one that puts the items into
/// the world and one that takes as many out of the slot, in either order.
fn read_drop(r: &mut Reader) -> DResult<Option<(u8, u8)>> {
    let n = r.uvar()?.min(64);
    let (mut slot, mut count) = (None, None);
    for _ in 0..n {
        let source = r.uvar()?;
        let window = if r.bool()? { Some(r.u8()?) } else { None };
        let flags = if r.bool()? { r.uvar()? } else { 0 };
        let at = r.uvar()?;
        // (Their counts as they stand: an item Flint has no name for is dropped as well.)
        let mut counts = [0; 2];
        for c in &mut counts {
            let mut item = r.clone();
            let (id, many) = (item.i16_le()?, item.u16_le()?);
            *c = if id == 0 { 0 } else { many };
            item::read_instance(r)?;
        }
        let [old, new] = counts;
        match source {
            0 if window == Some(0) && at < inventory::MAIN_END as u32 => slot = Some((at as u8, old.checked_sub(new))),
            // (Flag 1 is picking an item up, which the server does itself.)
            2 if at == 0 && flags == 0 => count = Some(new),
            _ => {}
        }
    }
    Ok(match (n, slot, count) {
        (2, Some((slot, Some(taken))), Some(count)) if taken == count && (1..=99).contains(&count) => Some((slot, count as u8)),
        _ => None,
    })
}

/// The first of the ids for markers on maps that stand for no entity.
const NO_ENTITY: i64 = 1 << 40;

impl Conn {
    /// A map's picture and markers (`ClientboundMapItemData`, 1.26.70 layout: optional
    /// fields instead of update flags). Pixels are ABGR, as Geyser sends them; every marker
    /// needs a tracked object for the client to draw it: a player's is that player, the others
    /// get ids no entity has.
    pub(super) fn map_event(&mut self, u: &crate::game::map::Update) {
        self.send(CLIENTBOUND_MAP_ITEM_DATA, |b| {
            b.zz64(u.id as i64);
            b.u8(u.dimension.bedrock_id() as u8);
            b.bool(u.locked);
            b.block_pos(u.center[0], 0, u.center[1]);
            b.bool(true); // the maps this one is part of: itself
            b.uvar(1);
            b.zz64(u.id as i64);
            b.bool(true);
            b.u8(u.scale);
            match &u.decorations {
                Some(list) => {
                    let shown: Vec<_> = list.iter().zip(&u.marked).filter_map(|(d, who)| Some((d, *who, bedrock_decoration(d.ty)?))).collect();
                    b.bool(true);
                    b.uvar(shown.len() as u32);
                    for (i, (_, who, _)) in shown.iter().enumerate() {
                        b.i32_le(0); // an entity
                        b.bool(true);
                        b.zz64(if *who != 0 { *who as i64 } else { NO_ENTITY + i as i64 });
                        b.bool(false);
                    }
                    b.bool(true);
                    b.uvar(shown.len() as u32);
                    for (d, _, (ty, color)) in shown {
                        b.u8(ty);
                        b.u8(d.rot & 15);
                        b.u8(d.x as u8);
                        b.u8(d.y as u8);
                        b.str(&d.name.as_ref().map(|n| crate::text::Text((*n).clone()).to_bedrock()).unwrap_or_default());
                        b.i32_le(color as i32);
                    }
                }
                None => {
                    b.bool(false);
                    b.bool(false);
                }
            }
            match &u.patch {
                Some(p) => {
                    for v in [p.w as i32, p.h as i32, p.x as i32, p.y as i32] {
                        b.bool(true);
                        b.zz32(v);
                    }
                    b.bool(true);
                    b.uvar(p.colors.len() as u32);
                    for (i, &c) in p.colors.iter().enumerate() {
                        let abgr = match crate::game::map::tints::rgb(c, p.tints.get(i).copied().unwrap_or(0)) {
                            Some([r, g, bl]) => 0xff00_0000u32 | (bl as u32) << 16 | (g as u32) << 8 | r as u32,
                            None => 0,
                        };
                        b.u32_le(abgr);
                    }
                }
                None => {
                    for _ in 0..5 {
                        b.bool(false);
                    }
                }
            }
        });
    }
}

/// Bedrock's marker image and tint for a Java decoration type (Geyser's
/// map_decorations.json); banners are one tinted image.
fn bedrock_decoration(ty: u8) -> Option<(u8, u32)> {
    let name = crate::game::map::DECORATIONS.get(ty as usize)?.0;
    Some(match name {
        "player" => (0, 0xffffffff),
        "frame" => (7, 0xffffffff),
        "red_marker" => (2, 0xffffffff),
        "blue_marker" => (3, 0xffffffff),
        "target_x" => (4, 0xff000000),
        "target_point" => (5, 0xffffffff),
        "player_off_map" => (6, 0xffffffff),
        "player_off_limits" => (13, 0xffffffff),
        "mansion" => (14, 0xffffffff),
        "monument" => (15, 0xffffffff),
        "red_x" => (4, 0xffffffff),
        "village_desert" => (17, 0xffffffff),
        "village_plains" => (18, 0xffffffff),
        "village_savanna" => (19, 0xffffffff),
        "village_snowy" => (20, 0xffffffff),
        "village_taiga" => (21, 0xffffffff),
        "jungle_temple" => (22, 0xffffffff),
        "swamp_hut" => (23, 0xffffffff),
        "trial_chambers" => (24, 0xffffffff),
        "abandoned_camp" => (25, 0xffffffff),
        "ancient_city" => (26, 0xffffffff),
        "mineshaft" => (27, 0xffffffff),
        "desert_pyramid" => (28, 0xffffffff),
        "ocean_ruin_warm" => (29, 0xffffffff),
        "banner_white" => (13, 0xffffffff),
        b if b.starts_with("banner_") => (13, item::DYE_COLOR[(ty - crate::game::map::BANNER) as usize & 15]),
        _ => return None,
    })
}

/// An item's, orb's, block's or TNT's actor flags: NoGravity clears HasGravity (the client
/// then holds the actor still; a falling block only with NoAI, as Geyser sends it), and a
/// burning one shows flames.
fn entity_flags(e: &EntitySnapshot) -> i64 {
    let gravity: i64 = match e.kind {
        _ if !(e.no_gravity || e.held) => 1 << FLAG_HAS_GRAVITY,
        EntityKind::FallingBlock(..) => 1 << FLAG_NO_AI,
        _ => 0,
    };
    let named = e.look.as_ref().is_some_and(|l| l.name_visible && l.name.is_some());
    1 << FLAG_HAS_COLLISION | gravity | (e.on_fire as i64) << FLAG_ON_FIRE | (named as i64) << FLAG_SHOW_NAME
}

/// Entity data for a name tag that always shows, after the entries it follows.
fn name_meta(b: &mut Vec<u8>, name: &Option<String>) {
    if let Some(n) = name {
        meta(b, META_NAME, META_T_STRING);
        b.str(n);
        meta(b, META_ALWAYS_SHOW_NAME, META_T_BYTE);
        b.u8(1);
    }
}

/// The entity data of a box as wide as high.
fn box_meta(b: &mut Vec<u8>, side: f32) {
    for key in [KEY_WIDTH, KEY_HEIGHT] {
        meta(b, key, META_T_F32);
        b.f32_le(side);
    }
}

fn name_meta_len(name: &Option<String>) -> u32 {
    if name.is_some() { 2 } else { 0 }
}

#[cfg(test)]
mod body_tests {
    use super::*;

    /// A shield goes up with the blocking flag alone, on whichever edition its holder plays.
    #[test]
    fn a_raised_shield_blocks() {
        let look = crate::game::effect::Look::default();
        let blocks = |b: &Body| b.flags2 & 1 << FLAG2_BLOCKING != 0;
        let idle = other_body(&look, 0, false, false);
        let raised = other_body(&look, ACTING_BLOCKS, false, false);
        assert!(!blocks(&idle) && blocks(&raised));
        assert_eq!(idle.flags, raised.flags);
        let eating = other_body(&look, ACTING_USES, false, false);
        assert!(!blocks(&eating) && eating.flags != idle.flags);
    }

    /// One who sleeps carries the flag for it, and a place 0.2 above the mattress.
    #[test]
    fn a_sleeper_lies_low() {
        let mut look = crate::game::effect::Look::default();
        let asleep = |l: &crate::game::effect::Look| other_body(l, 0, false, false).flags2 & 1 << FLAG2_SLEEPING != 0;
        assert!(!asleep(&look));
        look.stance.pose = crate::game::stance::pose::SLEEPING;
        assert!(asleep(&look));
        assert_eq!(other_body(&look, 0, false, false).height, 0.2);
        let height = |eye| {
            let mut b = Vec::new();
            super::super::put_player_move(&mut b, 1, Pos { y: 64.0, ..Default::default() }, eye);
            f32::from_le_bytes(b[6..10].try_into().unwrap())
        };
        assert_eq!((height(super::super::EYE), height(super::super::EYE_ABED)), (65.62001, 64.2));
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    /// What a drop looks like: `count` of a slot's stack go into the world.
    fn action(b: &mut Vec<u8>, source: u32, at: u32, old: u8, new: u8) {
        b.uvar(source);
        b.bool(source == 0);
        if source == 0 {
            b.u8(0);
        }
        b.bool(source == 2);
        if source == 2 {
            b.uvar(0);
        }
        b.uvar(at);
        for n in [old, new] {
            let stack = if n == 0 { ItemStack::EMPTY } else { ItemStack::new(crate::data::items::item_id("oak_planks").unwrap(), n) };
            item::write_instance(b, &stack, 0);
        }
    }

    #[test]
    fn the_drop_key_is_read() {
        let read = |list: &[(u32, u32, u8, u8)]| {
            let mut b = Vec::new();
            b.uvar(list.len() as u32);
            for &(source, at, old, new) in list {
                action(&mut b, source, at, old, new);
            }
            let mut r = Reader::new(&b);
            let got = read_drop(&mut r).unwrap();
            assert!(r.u8().is_err(), "all of it is read");
            got
        };
        // One of five, in either order, some of them, and a whole stack.
        assert_eq!(read(&[(2, 0, 0, 1), (0, 3, 5, 4)]), Some((3, 1)));
        assert_eq!(read(&[(0, 3, 5, 4), (2, 0, 0, 1)]), Some((3, 1)));
        assert_eq!(read(&[(2, 0, 0, 2), (0, 3, 5, 3)]), Some((3, 2)));
        assert_eq!(read(&[(2, 0, 0, 64), (0, 35, 64, 0)]), Some((35, 64)));
        // Not from outside the inventory, not more than what leaves the slot, nothing, or half a drop.
        assert_eq!(read(&[(2, 0, 0, 1), (0, 36, 5, 4)]), None);
        assert_eq!(read(&[(2, 0, 0, 5), (0, 3, 5, 4)]), None);
        assert_eq!(read(&[(2, 0, 0, 1), (0, 3, 4, 5)]), None);
        assert_eq!(read(&[(2, 0, 0, 0), (0, 3, 5, 5)]), None);
        assert_eq!(read(&[(2, 0, 0, 1)]), None);
        assert_eq!(read(&[(2, 0, 0, 1), (0, 3, 5, 4), (0, 4, 5, 4)]), None);
        assert_eq!(read(&[]), None);
    }
}

#[cfg(test)]
mod shiver_tests {
    use super::*;

    #[test]
    fn who_is_frozen_through_shivers() {
        let mut look = crate::game::effect::Look::default();
        let shivers = |look: &crate::game::effect::Look| body_flags(look, false, false, MAX_AIR) >> FLAG_SHAKING & 1;
        look.frozen = 139;
        assert_eq!(shivers(&look), 0);
        look.frozen = 140;
        assert_eq!(shivers(&look), 1);
    }
}
