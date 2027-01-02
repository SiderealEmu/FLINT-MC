//! Container screens ("menus"): which item each slot of a screen shows, what may go where,
//! and vanilla's click rules (`AbstractContainerMenu.doClick`, `moveItemStackTo` and each
//! menu's `quickMoveStack`), applied by the server for any screen. Java clicks and Bedrock
//! item stack requests both run through here.

use super::hashed::Guess;
use super::inventory::{self, Drops, Inventory, ReqSlot, StackAction, CRAFT, FEET, HEAD, MAIN_END, OFFHAND, RESULT};
use super::item::ItemStack;
use super::machine;
use super::mob::gear;
use super::recipe::{self, recipes};
use crate::data::items::slot;

pub mod bundle;
pub mod judge;
mod work;
#[cfg(test)]
pub(crate) use work::{anvil, grindstone};
#[cfg(test)]
pub(crate) use work::accepts;
pub(crate) use work::smithing;
pub use work::{Check, Fx, Trade, Work, WorkReq, result_slot};

/// Where a slot's item is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The player's inventory (internal slot numbering, see `inventory`).
    Inv(usize),
    /// The block's container (chest contents, furnace slots...).
    Cont(usize),
    /// Slots owned by the screen itself (the crafting table's grid and result...).
    Own(usize),
}

/// What a slot accepts and how taking from it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Any,
    /// An armor slot for this equipment slot (one item, curse of binding sticks).
    Armor(u8),
    /// A crafting result: nothing may be placed, taking takes the whole stack and uses up
    /// the grid.
    CraftResult,
    /// A shulker box slot: anything but another shulker box.
    NoShulker,
    /// A furnace's fuel slot: fuel, or one empty bucket (for a wet sponge).
    FurnaceFuel,
    /// A furnace's output: nothing may be placed; taking hands out the experience.
    FurnaceResult,
    /// A brewing stand's bottle slot (one bottle each).
    Potion,
    /// A brewing stand's reagent slot.
    BrewIngredient,
    /// A brewing stand's fuel slot (blaze powder).
    BrewFuel,
    /// A work block's input slot.
    In(Check),
    /// A work block's result: nothing may be placed, taking uses up the inputs.
    Out,
    /// A crafter grid slot: nothing goes into a switched-off one.
    CrafterGrid,
    /// What the mob of this type wears in this slot (saddle, armour, carpet): one item.
    Worn { mob: u16, slot: u8 },
    /// The crafter's result preview (vanilla `NonInteractiveResultSlot`): look, don't touch.
    Preview,
    /// An open slot of a plugin's item menu: what this one of the menu's `filters` lets in.
    Open(u8),
    /// A slot of a plugin's item menu to take things out of: the whole stack, nothing goes in.
    Take,
}

/// What an open slot of a plugin's item menu lets in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Item ids and `#tags`; empty: everything.
    pub only: Vec<String>,
    pub most: u8,
}

impl Filter {
    fn takes(&self, s: &ItemStack) -> bool {
        if self.only.is_empty() {
            return true;
        }
        self.only.iter().any(|o| s.is_named(o))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub at: At,
    pub rule: Rule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum MenuKind {
    /// The player's own inventory screen (window 0).
    Inventory,
    /// Crafting table: own[0..9] is the grid, own[9] the result.
    Crafting,
    /// A chest, trapped chest or copper chest: 3 rows, or 6 for a double chest.
    Chest(u8),
    Barrel,
    EnderChest,
    ShulkerBox,
    Dispenser,
    Dropper,
    Hopper,
    Furnace,
    BlastFurnace,
    Smoker,
    BrewingStand,
    Stonecutter,
    Smithing,
    Grindstone,
    Anvil,
    Enchanting,
    Loom,
    /// Cartography table: map, paper/map/glass pane, result.
    Cartography,
    Beacon,
    /// Crafter: its nine grid slots, the player's, then the result preview (slot 45).
    Crafter,
    /// A single chest standing on a jukebox (vanilla `JukeboxMenu`): the chest's three rows,
    /// with the jukebox's playlist slot as data.
    Playlist,
    /// Trading with a villager (vanilla `MerchantMenu`): two payment slots and the result.
    Merchant,
    /// A horse, donkey, llama, camel or nautilus: its saddle, its armour or carpet, then its
    /// chest, three rows of this many columns (vanilla `AbstractMountInventoryMenu`).
    Mount { mount: u16, columns: u8 },
}

/// Where a container screen's items are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// A block's inventory (its block entity).
    Block([i32; 3]),
    /// The player's ender chest inventory.
    Ender,
    /// The chest of a vehicle (chest boats; minecarts with chests and hoppers): the mob's id.
    Entity(i32),
    /// Another player's backpack, hotbar, armour and offhand (`guest_slot`), or their
    /// ender chest: a plugin shows them to someone.
    Player { id: i32, ender: bool },
    /// What a mount wears and carries (`mob::gear::items`): the mob's id.
    Mount(i32),
    /// Items the server keeps for a plugin (`plugin::stash`).
    Stash(u32),
}

/// The screen a block opens when used, if any (a chest's double form is decided by the
/// caller, which can see the neighbour).
pub fn screen_of(block: &str) -> Option<MenuKind> {
    if block.contains(':') {
        // A plugin's block that holds items, if it is one to look into.
        let (_, holds) = crate::data::blocks::holds(block)?;
        return holds.opens.then_some(MenuKind::Chest(holds.slots / 9));
    }
    Some(match block {
        "crafting_table" => MenuKind::Crafting,
        "chest" | "trapped_chest" => MenuKind::Chest(3),
        b if b.ends_with("copper_chest") => MenuKind::Chest(3),
        "barrel" => MenuKind::Barrel,
        "ender_chest" => MenuKind::EnderChest,
        b if b.ends_with("shulker_box") => MenuKind::ShulkerBox,
        "dispenser" => MenuKind::Dispenser,
        "dropper" => MenuKind::Dropper,
        "hopper" => MenuKind::Hopper,
        "furnace" => MenuKind::Furnace,
        "blast_furnace" => MenuKind::BlastFurnace,
        "smoker" => MenuKind::Smoker,
        "brewing_stand" => MenuKind::BrewingStand,
        "stonecutter" => MenuKind::Stonecutter,
        "smithing_table" => MenuKind::Smithing,
        "grindstone" => MenuKind::Grindstone,
        "anvil" | "chipped_anvil" | "damaged_anvil" => MenuKind::Anvil,
        "enchanting_table" => MenuKind::Enchanting,
        "loom" => MenuKind::Loom,
        "cartography_table" => MenuKind::Cartography,
        "beacon" => MenuKind::Beacon,
        "crafter" => MenuKind::Crafter,
        _ => return None,
    })
}

impl MenuKind {
    /// Java `minecraft:menu` registry id (None for the inventory, which is never opened).
    pub fn java_type(self) -> Option<i32> {
        Some(match self {
            MenuKind::Inventory => return None,
            MenuKind::Crafting => 13,
            MenuKind::Chest(rows) => rows.clamp(1, 6) as i32 - 1,
            MenuKind::Barrel | MenuKind::EnderChest => 2,
            MenuKind::ShulkerBox => 21,
            MenuKind::Dispenser | MenuKind::Dropper => 6,
            MenuKind::Hopper => 17,
            MenuKind::Furnace => 15,
            MenuKind::BlastFurnace => 11,
            MenuKind::Smoker => 23,
            MenuKind::BrewingStand => 12,
            MenuKind::Stonecutter => 25,
            MenuKind::Smithing => 22,
            MenuKind::Grindstone => 16,
            MenuKind::Anvil => 9,
            MenuKind::Enchanting => 14,
            MenuKind::Loom => 19,
            MenuKind::Cartography => 24,
            MenuKind::Beacon => 10,
            MenuKind::Crafter => 7,
            MenuKind::Playlist => 8,
            MenuKind::Merchant => 20,
            // Opened by a packet of its own.
            MenuKind::Mount { .. } => return None,
        })
    }

    /// What plugins call it (`on-open-container`): the game's own name for the kind of screen.
    pub fn name(self) -> &'static str {
        const ROWS: [&str; 6] =
            ["minecraft:generic_9x1", "minecraft:generic_9x2", "minecraft:generic_9x3", "minecraft:generic_9x4", "minecraft:generic_9x5", "minecraft:generic_9x6"];
        match self {
            MenuKind::Inventory => "minecraft:inventory",
            MenuKind::Crafting => "minecraft:crafting",
            MenuKind::Chest(rows) => ROWS[rows.clamp(1, 6) as usize - 1],
            MenuKind::Barrel | MenuKind::EnderChest => ROWS[2],
            MenuKind::ShulkerBox => "minecraft:shulker_box",
            MenuKind::Dispenser | MenuKind::Dropper => "minecraft:generic_3x3",
            MenuKind::Hopper => "minecraft:hopper",
            MenuKind::Furnace => "minecraft:furnace",
            MenuKind::BlastFurnace => "minecraft:blast_furnace",
            MenuKind::Smoker => "minecraft:smoker",
            MenuKind::BrewingStand => "minecraft:brewing_stand",
            MenuKind::Stonecutter => "minecraft:stonecutter",
            MenuKind::Smithing => "minecraft:smithing",
            MenuKind::Grindstone => "minecraft:grindstone",
            MenuKind::Anvil => "minecraft:anvil",
            MenuKind::Enchanting => "minecraft:enchantment",
            MenuKind::Loom => "minecraft:loom",
            MenuKind::Cartography => "minecraft:cartography_table",
            MenuKind::Beacon => "minecraft:beacon",
            MenuKind::Crafter => "minecraft:crafter_3x3",
            MenuKind::Playlist => "minecraft:jukebox",
            MenuKind::Merchant => "minecraft:merchant",
            // A mount's saddle and chest: no menu of the game's list.
            MenuKind::Mount { .. } => "minecraft:mount",
        }
    }

    /// Number of slots before the player's inventory slots.
    pub fn own_count(self) -> usize {
        match self {
            MenuKind::Inventory => 0,
            MenuKind::Crafting => 10,
            MenuKind::Chest(rows) => rows as usize * 9,
            MenuKind::Barrel | MenuKind::EnderChest | MenuKind::ShulkerBox | MenuKind::Playlist => 27,
            MenuKind::Dispenser | MenuKind::Dropper | MenuKind::Crafter => 9,
            MenuKind::Hopper | MenuKind::BrewingStand => 5,
            MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker => 3,
            MenuKind::Stonecutter | MenuKind::Enchanting => 2,
            MenuKind::Grindstone | MenuKind::Anvil | MenuKind::Cartography | MenuKind::Merchant => 3,
            MenuKind::Smithing | MenuKind::Loom => 4,
            MenuKind::Beacon => 1,
            MenuKind::Mount { columns, .. } => gear::GEAR_SLOTS + 3 * columns as usize,
        }
    }

    /// Work blocks: screens whose slots belong to the screen, not to a block inventory.
    pub fn is_work(self) -> bool {
        matches!(
            self,
            MenuKind::Stonecutter
                | MenuKind::Smithing
                | MenuKind::Grindstone
                | MenuKind::Anvil
                | MenuKind::Enchanting
                | MenuKind::Loom
                | MenuKind::Cartography
                | MenuKind::Beacon
                | MenuKind::Merchant
        )
    }

    /// How many data slots the Java client's menu has: a value past them would crash it.
    pub fn java_data(self) -> usize {
        match self {
            MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker | MenuKind::BrewingStand => 4,
            MenuKind::Stonecutter | MenuKind::Smithing | MenuKind::Anvil | MenuKind::Loom | MenuKind::Playlist => 1,
            MenuKind::Enchanting => 10,
            MenuKind::Beacon => 3,
            MenuKind::Crafter => 10,
            _ => 0,
        }
    }

    /// Storage screens whose block has data slots: furnaces and brewing stands (progress
    /// bars), the crafter (switched-off slots).
    pub fn has_data(self) -> bool {
        matches!(self, MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker | MenuKind::BrewingStand | MenuKind::Crafter)
    }

    /// Furnace screens.
    pub fn is_furnace(self) -> bool {
        matches!(self, MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker)
    }

    /// Size of one block's inventory for a storage screen (None for other screens).
    pub fn block_size(self) -> Option<usize> {
        match self {
            MenuKind::Chest(_) | MenuKind::Playlist => Some(27),
            MenuKind::Barrel
            | MenuKind::ShulkerBox
            | MenuKind::Dispenser
            | MenuKind::Dropper
            | MenuKind::Hopper
            | MenuKind::Furnace
            | MenuKind::BlastFurnace
            | MenuKind::Smoker
            | MenuKind::BrewingStand
            | MenuKind::Crafter => Some(self.own_count()),
            _ => None,
        }
    }

    /// The same kind of screen (a single chest, a double chest and a chest on a jukebox
    /// count as the same).
    pub fn same(self, other: MenuKind) -> bool {
        let chest = |k| matches!(k, MenuKind::Chest(_) | MenuKind::Playlist);
        (chest(self) && chest(other)) || self == other
    }

    /// Default screen title (translation key).
    pub fn title(self) -> &'static str {
        match self {
            MenuKind::Inventory => "container.inventory",
            MenuKind::Crafting => "container.crafting",
            MenuKind::Chest(6) => "container.chestDouble",
            MenuKind::Chest(_) | MenuKind::Playlist => "container.chest",
            MenuKind::Barrel => "container.barrel",
            MenuKind::EnderChest => "container.enderchest",
            MenuKind::ShulkerBox => "container.shulkerBox",
            MenuKind::Dispenser => "container.dispenser",
            MenuKind::Dropper => "container.dropper",
            MenuKind::Hopper => "container.hopper",
            MenuKind::Furnace => "container.furnace",
            MenuKind::BlastFurnace => "container.blast_furnace",
            MenuKind::Smoker => "container.smoker",
            MenuKind::BrewingStand => "container.brewing",
            MenuKind::Stonecutter => "container.stonecutter",
            MenuKind::Smithing => "container.upgrade",
            MenuKind::Grindstone => "container.grindstone_title",
            MenuKind::Anvil => "container.repair",
            MenuKind::Enchanting => "container.enchant",
            MenuKind::Loom => "container.loom",
            MenuKind::Cartography => "container.cartography_table",
            MenuKind::Beacon => "container.beacon",
            MenuKind::Crafter => "container.crafter",
            MenuKind::Merchant => "merchant.trades",
            // The client names the mount itself.
            MenuKind::Mount { .. } => "",
        }
    }
}

/// How many of a player's slots a screen over their inventory shows.
pub const GUEST_SLOTS: usize = 41;

/// The inventory slot shown at place `i` of a screen over a player's inventory: the
/// backpack, the hotbar, helmet to boots, the offhand.
pub fn guest_slot(i: usize) -> usize {
    match i {
        0..27 => i + 9,
        27..36 => i - 27,
        36 => HEAD,
        37 => inventory::CHEST,
        38 => inventory::LEGS,
        39 => FEET,
        _ => OFFHAND,
    }
}

/// Whether an item may go inside a shulker box (vanilla `canFitInsideContainerItems`).
pub fn fits_in_shulker(s: &ItemStack) -> bool {
    !s.info().name.ends_with("shulker_box")
}

#[derive(Default, Clone)]
struct Drag {
    status: u8,
    kind: u8,
    slots: Vec<usize>,
}

#[derive(Clone)]
pub struct Menu {
    pub kind: MenuKind,
    /// Java container id / Bedrock window id.
    pub window: u8,
    pub slots: Vec<Slot>,
    pub own: Vec<ItemStack>,
    /// The block this screen belongs to (for distance checks and shared containers).
    pub block: Option<[i32; 3]>,
    /// What the Java client was last told each non-player slot holds.
    pub sent: Vec<ItemStack>,
    /// For storage screens: where the container slots' items are kept, in slot order.
    pub sources: Vec<Store>,
    /// The source versions the client was last told about (skips unchanged containers).
    pub seen: Vec<u32>,
    /// The data slot values the client was last told (progress bars, costs...).
    pub data_sent: [i32; 10],
    /// Work block state (stonecutter recipes, anvil cost, enchanting offers...).
    pub work: Work,
    /// The stack a Java player scrolled to inside a bundle: (screen slot, index in the
    /// bundle). See `bundle.rs`.
    pub bundle_sel: Option<(u16, u16)>,
    /// A click with the shift key takes what a result slot gives until it gives no more. With this
    /// it stops after each, so that what that one set off is over before the next (`by_rounds`), and
    /// leaves here what it took: the same click goes on from there.
    pub by_rounds: bool,
    pub again: Option<u16>,
    /// What the `Rule::Open` slots let in.
    filters: Vec<Filter>,
    drag: Drag,
    /// What plugins say about its results (None: nobody asked to).
    pub judge: Option<Box<judge::Judge>>,
    /// The lid stays shut over it: others are not to notice who looks in
    /// (`Onlookers::PLAYERS`).
    pub unseen: bool,
}

/// The player's main inventory and hotbar as screen slots (Java order: main, then hotbar).
fn player_slots(v: &mut Vec<Slot>) {
    v.extend((9..MAIN_END).chain(0..9).map(|i| Slot { at: At::Inv(i), rule: Rule::Any }));
}

impl Menu {
    fn new(kind: MenuKind, window: u8, slots: Vec<Slot>, own: usize) -> Menu {
        let n = slots.len();
        Menu {
            kind,
            window,
            slots,
            own: vec![ItemStack::EMPTY; own],
            block: None,
            sent: vec![ItemStack::EMPTY; n],
            sources: Vec::new(),
            seen: Vec::new(),
            data_sent: [i32::MIN; 10],
            work: Work::default(),
            bundle_sel: None,
            by_rounds: false,
            again: None,
            filters: Vec::new(),
            drag: Drag::default(),
            judge: None,
            unseen: false,
        }
    }

    /// A storage screen (chest, barrel, ender chest, shulker box, dispenser, dropper,
    /// hopper) over the given sources.
    pub fn storage(kind: MenuKind, window: u8, block: [i32; 3], sources: Vec<Store>) -> Menu {
        let rule = |i: usize| match kind {
            MenuKind::ShulkerBox => Rule::NoShulker,
            MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker => [Rule::Any, Rule::FurnaceFuel, Rule::FurnaceResult][i],
            MenuKind::BrewingStand => [Rule::Potion, Rule::Potion, Rule::Potion, Rule::BrewIngredient, Rule::BrewFuel][i],
            MenuKind::Crafter => Rule::CrafterGrid,
            MenuKind::Mount { mount, .. } if i < gear::GEAR_SLOTS => Rule::Worn { mob: mount, slot: gear::SLOTS[i] as u8 },
            _ => Rule::Any,
        };
        let mut v: Vec<Slot> = (0..kind.own_count()).map(|i| Slot { at: At::Cont(i), rule: rule(i) }).collect();
        player_slots(&mut v);
        let own = if kind == MenuKind::Crafter {
            v.push(Slot { at: At::Own(0), rule: Rule::Preview });
            1
        } else {
            0
        };
        let mut m = Menu::new(kind, window, v, own);
        m.block = Some(block);
        m.seen = vec![u32::MAX; sources.len()];
        m.sources = sources;
        m
    }

    /// A screen of items to look at and click but not to take (a plugin's item menu):
    /// `rows` rows of nine slots that belong to the screen, then the player's. It looks
    /// like a chest and has no block behind it.
    pub fn display(rows: u8, window: u8, items: Vec<ItemStack>) -> Menu {
        let kind = MenuKind::Chest(rows.clamp(1, 6));
        let n = kind.own_count();
        let mut v: Vec<Slot> = (0..n).map(|i| Slot { at: At::Own(i), rule: Rule::Preview }).collect();
        player_slots(&mut v);
        let mut m = Menu::new(kind, window, v, n);
        for (slot, item) in m.own.iter_mut().zip(items) {
            *slot = item;
        }
        m
    }

    /// Let players use these slots of a `display`: put in what a filter lets in, or (None)
    /// only take. With a `stash` they show the slots of the same numbers there.
    pub fn with_open(mut self, open: Vec<(usize, Option<Filter>)>, stash: Option<u32>) -> Menu {
        for (i, f) in open {
            let rule = match f {
                Some(f) => {
                    let k = self.filters.iter().position(|x| *x == f).unwrap_or_else(|| {
                        self.filters.push(f);
                        self.filters.len() - 1
                    });
                    Rule::Open(k as u8)
                }
                None => Rule::Take,
            };
            self.slots[i] = Slot { at: if stash.is_some() { At::Cont(i) } else { At::Own(i) }, rule };
        }
        if let Some(s) = stash {
            self.seen = vec![u32::MAX];
            self.sources = vec![Store::Stash(s)];
        }
        self
    }

    /// The open slots of a plugin's item menu, in order.
    pub fn open_slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots.iter().enumerate().filter(|(_, s)| matches!(s.rule, Rule::Open(_) | Rule::Take)).map(|(i, _)| i)
    }

    /// A screen of `rows` rows to throw things away in: the items are the screen's own and
    /// go with it.
    pub fn disposal(rows: u8, window: u8) -> Menu {
        let mut m = Menu::display(rows, window, Vec::new());
        for s in m.slots.iter_mut().filter(|s| s.rule == Rule::Preview) {
            s.rule = Rule::Any;
        }
        m
    }

    /// Another player's items: their ender chest, or what they carry and wear in five rows
    /// (`guest_slot`; the four places left over hold panes). `change`: the viewer may move
    /// them, not only look.
    pub fn guest(window: u8, source: Store, change: bool) -> Menu {
        let ender = matches!(source, Store::Ender | Store::Player { ender: true, .. });
        let kind = if ender { MenuKind::EnderChest } else { MenuKind::Chest(5) };
        let mut m = Menu::storage(kind, window, [0; 3], vec![source]);
        m.block = None;
        for (i, s) in m.slots.iter_mut().take(kind.own_count()).enumerate() {
            if !ender && i >= GUEST_SLOTS {
                *s = Slot { at: At::Own(i - GUEST_SLOTS), rule: Rule::Preview };
            } else if !change {
                s.rule = Rule::Preview;
            } else if !ender {
                s.rule = match guest_slot(i) {
                    HEAD => Rule::Armor(slot::HEAD),
                    inventory::CHEST => Rule::Armor(slot::CHEST),
                    inventory::LEGS => Rule::Armor(slot::LEGS),
                    FEET => Rule::Armor(slot::FEET),
                    _ => Rule::Any,
                };
            }
        }
        if !ender {
            let mut pane = ItemStack::new(crate::data::items::item_id("gray_stained_glass_pane").unwrap_or(1), 1);
            pane.set_component("custom_name", crate::nbt::Tag::String(" ".into()));
            m.own = vec![pane; kind.own_count() - GUEST_SLOTS];
        }
        m
    }

    /// A screen of slots that belong to it, opened without a block.
    pub fn without_block(mut self) -> Menu {
        self.block = None;
        self
    }

    /// A storage screen over a vehicle's chest: no block behind it.
    pub fn entity_storage(kind: MenuKind, window: u8, vehicle: i32) -> Menu {
        let mut m = Menu::storage(kind, window, [0; 3], vec![Store::Entity(vehicle)]);
        m.block = None;
        m
    }

    /// A mount's screen: what it wears and carries.
    pub fn mount(kind: MenuKind, window: u8, mount: i32) -> Menu {
        let mut m = Menu::storage(kind, window, [0; 3], vec![Store::Mount(mount)]);
        m.block = None;
        m
    }

    /// A work block (stonecutter, smithing table, grindstone, anvil, enchanting table): its
    /// own slots, then the player's.
    pub fn work_screen(kind: MenuKind, window: u8, block: [i32; 3]) -> Menu {
        let n = kind.own_count();
        let res = work::result_slot(kind);
        let rule = |i: usize| match (kind, i) {
            _ if Some(i) == res => Rule::Out,
            (MenuKind::Smithing, 0) => Rule::In(Check::Template),
            (MenuKind::Smithing, 1) => Rule::In(Check::Base),
            (MenuKind::Smithing, _) => Rule::In(Check::Addition),
            (MenuKind::Grindstone, _) => Rule::In(Check::Grind),
            (MenuKind::Enchanting, 0) => Rule::In(Check::EnchantItem),
            (MenuKind::Enchanting, _) => Rule::In(Check::Lapis),
            (MenuKind::Loom, 0) => Rule::In(Check::Banner),
            (MenuKind::Loom, 1) => Rule::In(Check::Dye),
            (MenuKind::Loom, _) => Rule::In(Check::Pattern),
            (MenuKind::Cartography, 0) => Rule::In(Check::Map),
            (MenuKind::Cartography, _) => Rule::In(Check::MapExtra),
            (MenuKind::Beacon, _) => Rule::In(Check::Payment),
            // A merchant's payment slots take anything (plain `Slot`s).
            _ => Rule::Any,
        };
        let mut v: Vec<Slot> = (0..n).map(|i| Slot { at: At::Own(i), rule: rule(i) }).collect();
        player_slots(&mut v);
        let mut m = Menu::new(kind, window, v, n);
        m.block = Some(block);
        m
    }

    /// Data slot values for a work screen, and how many there are.
    pub fn work_data(&self) -> Option<([i32; 10], usize)> {
        work::data(self)
    }

    /// The inventory screen (vanilla `InventoryMenu` slot order).
    pub fn inventory() -> Menu {
        let mut v = vec![Slot { at: At::Inv(RESULT), rule: Rule::CraftResult }];
        v.extend((0..4).map(|i| Slot { at: At::Inv(CRAFT + i), rule: Rule::Any }));
        for (i, k) in [(HEAD, slot::HEAD), (inventory::CHEST, slot::CHEST), (inventory::LEGS, slot::LEGS), (FEET, slot::FEET)] {
            v.push(Slot { at: At::Inv(i), rule: Rule::Armor(k) });
        }
        player_slots(&mut v);
        v.push(Slot { at: At::Inv(OFFHAND), rule: Rule::Any });
        Menu::new(MenuKind::Inventory, 0, v, 0)
    }

    /// A crafting table.
    pub fn crafting(window: u8, block: [i32; 3]) -> Menu {
        let mut v = vec![Slot { at: At::Own(9), rule: Rule::CraftResult }];
        v.extend((0..9).map(|i| Slot { at: At::Own(i), rule: Rule::Any }));
        player_slots(&mut v);
        let mut m = Menu::new(MenuKind::Crafting, window, v, 10);
        m.block = Some(block);
        m
    }

    /// The item in screen slot `i`, now told to the client (a Bedrock stack response
    /// carries it).
    pub fn mark_sent(&mut self, i: usize, cont: &[ItemStack], inv: &mut Inventory) -> ItemStack {
        let Some(s) = self.slots.get(i) else { return ItemStack::EMPTY };
        let v = match s.at {
            At::Inv(j) => {
                inv.dirty &= !(1u64 << j);
                return inv.slots[j].clone();
            }
            At::Cont(c) => cont.get(c).cloned().unwrap_or_default(),
            At::Own(o) => self.own[o].clone(),
        };
        self.sent[i] = v.clone();
        v
    }

    /// A client says what a click came to (`setRemoteSlotUnsafe`): it is told of the slots it got
    /// wrong, and of no others it named.
    pub fn guessed(&mut self, guess: &Guess, cont: &[ItemStack], inv: &mut Inventory) {
        for (i, h) in &guess.slots {
            let Some((i, s)) = usize::try_from(*i).ok().and_then(|i| Some((i, self.slots.get(i)?))) else { continue };
            let now = match s.at {
                At::Inv(j) => {
                    inv.dirty = inv.dirty & !(1u64 << j) | (!h.is(&inv.slots[j]) as u64) << j;
                    continue;
                }
                At::Cont(c) => cont.get(c).cloned().unwrap_or_default(),
                At::Own(o) => self.own[o].clone(),
            };
            if h.is(&now) {
                self.sent[i] = now;
            } else {
                // (Nothing is like this, so the slot is told.)
                self.sent[i] = ItemStack { id: u16::MAX, count: u8::MAX, components: None };
                self.seen.fill(u32::MAX);
            }
        }
        inv.cursor_dirty = !guess.cursor.is(&inv.cursor);
    }

    /// The slots of the inventory that this screen shows.
    pub fn shows(&self) -> u64 {
        self.slots.iter().fold(0, |m, s| if let At::Inv(i) = s.at { m | 1 << i } else { m })
    }

    /// Screen slot showing an internal inventory slot, if any.
    pub fn slot_of_inv(&self, i: usize) -> Option<usize> {
        self.slots.iter().position(|s| s.at == At::Inv(i))
    }

    /// The crafting grid of this screen: (grid slots, width, result slot).
    fn grid(&self) -> Option<(Vec<At>, usize, At)> {
        match self.kind {
            MenuKind::Inventory => Some(((0..4).map(|i| At::Inv(CRAFT + i)).collect(), 2, At::Inv(RESULT))),
            MenuKind::Crafting => Some(((0..9).map(At::Own).collect(), 3, At::Own(9))),
            _ => None,
        }
    }

    /// Non-player slots whose contents differ from what the Java client was told.
    pub fn take_changes(&mut self, cont: &[ItemStack], inv: &Inventory) -> Vec<(i16, ItemStack)> {
        let mut out = Vec::new();
        for (i, s) in self.slots.iter().enumerate() {
            let cur = match s.at {
                At::Inv(_) => continue,
                At::Cont(c) => cont.get(c).cloned().unwrap_or_default(),
                At::Own(o) => self.own[o].clone(),
            };
            if self.sent[i] != cur {
                self.sent[i] = cur.clone();
                out.push((i as i16, cur));
            }
        }
        let _ = inv;
        out
    }

    /// Every slot of the screen, for a full resend.
    pub fn contents(&mut self, cont: &[ItemStack], inv: &Inventory) -> Vec<ItemStack> {
        let all: Vec<ItemStack> = self
            .slots
            .iter()
            .map(|s| match s.at {
                At::Inv(i) => inv.slots[i].clone(),
                At::Cont(c) => cont.get(c).cloned().unwrap_or_default(),
                At::Own(o) => self.own[o].clone(),
            })
            .collect();
        for (i, s) in self.slots.iter().enumerate() {
            if !matches!(s.at, At::Inv(_)) {
                self.sent[i] = all[i].clone();
            }
        }
        all
    }
}

/// Vanilla `Inventory.isUsableForCrafting`: worn, enchanted or renamed items are left alone.
fn usable_for_crafting(s: &ItemStack) -> bool {
    !s.is_empty() && s.damage() == 0 && s.component("enchantments").is_none() && s.component("custom_name").is_none()
}

/// An item as recipes tell them apart: its number, and which plugin item it is, if one.
type Stock = (u16, Option<&'static str>);

fn stock(s: &ItemStack) -> Stock {
    (s.id, crate::plugin::content::item_id_of(s))
}

/// How many of an item stack.
fn stock_limit(item: Stock) -> u32 {
    let of_plugin = item.1.and_then(|id| crate::plugin::content::get()?.item(id));
    of_plugin.map_or_else(|| ItemStack::new(item.0, 1).max_stack(), |i| i.max_stack) as u32
}

/// One item per ingredient such that each is available `n` times (vanilla
/// `StackedItemContents.canCraft` with an output), preferring the most plentiful items.
fn pick(ings: &[&recipe::Ing], counts: &[(Stock, u32)], n: u32) -> Option<Vec<Stock>> {
    /// Give one more ingredient to an item, others changing theirs if need be.
    fn give(item: usize, takes: &dyn Fn(usize, usize) -> bool, owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        for i in 0..owner.len() {
            if seen[i] || owner[i] == Some(item) || !takes(i, item) {
                continue;
            }
            seen[i] = true;
            if owner[i].is_none_or(|o| give(o, takes, owner, seen)) {
                owner[i] = Some(item);
                return true;
            }
        }
        false
    }
    // (Vanilla takes the items by chance; this takes what there is most of first.)
    let mut have: Vec<(Stock, u32)> = counts.iter().filter(|(s, c)| *c >= n && ings.iter().any(|i| i.takes(s.0, s.1))).copied().collect();
    have.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
    let mut owner = vec![None; ings.len()];
    for item in 0..have.len() {
        while have[item].1 >= n && give(item, &|i, k| ings[i].takes(have[k].0.0, have[k].0.1), &mut owner, &mut vec![false; ings.len()]) {
            have[item].1 -= n;
        }
    }
    owner.into_iter().map(|o| Some(have[o?].0)).collect()
}

/// Vanilla `PlaceRecipeHelper.placeRecipe`: which grid slot each recipe entry goes to
/// (small recipes are centred in a big grid). Returns (entry, grid index) pairs.
fn place_positions(gw: usize, gh: usize, rw: usize, rh: usize, entries: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut next = 0;
    let mut gi = 0;
    let mut y = 0;
    while y < gh {
        let center_y = (rh as f32) < gh as f32 / 2.0;
        let start_y = (gh as f32 / 2.0 - rh as f32 / 2.0).floor() as usize;
        if center_y && start_y > y {
            gi += gw;
            y += 1;
        }
        for x in 0..gw {
            if next >= entries {
                return out;
            }
            let center_x = (rw as f32) < gw as f32 / 2.0;
            let start_x = (gw as f32 / 2.0 - rw as f32 / 2.0).floor() as usize;
            let mut total = rw;
            let mut add = x < rw;
            if center_x {
                total = start_x + rw;
                add = start_x <= x && x < start_x + rw;
            }
            if add {
                out.push((next, gi));
                next += 1;
            } else if total == x {
                gi += gw - x;
                break;
            }
            gi += 1;
        }
        y += 1;
    }
    out
}

/// A screen together with the storage behind it, for applying clicks.
pub struct View<'a> {
    pub inv: &'a mut Inventory,
    pub cont: &'a mut [ItemStack],
    pub menu: &'a mut Menu,
    pub creative: bool,
    /// What the clicks did outside the screen (a furnace's output taken, levels spent...).
    pub fx: Vec<Fx>,
    /// The world's maps, for results that make new ones (a locked or zoomed-out map).
    pub maps: Option<&'a mut super::map::Maps>,
    /// The only recipes that can be crafted (`limited_crafting`), or None for all.
    pub only: Option<&'a std::collections::HashSet<u16>>,
}

impl<'a> View<'a> {
    pub fn new(inv: &'a mut Inventory, cont: &'a mut [ItemStack], menu: &'a mut Menu, creative: bool) -> View<'a> {
        View { inv, cont, menu, creative, fx: Vec::new(), maps: None, only: None }
    }
}

impl View<'_> {
    fn at(&self, at: At) -> &ItemStack {
        match at {
            At::Inv(i) => &self.inv.slots[i],
            At::Cont(c) => &self.cont[c],
            At::Own(o) => &self.menu.own[o],
        }
    }

    fn put(&mut self, at: At, s: ItemStack) {
        match at {
            At::Inv(i) => {
                let was = &self.inv.slots[i];
                if was.id == s.id && !s.is_empty() && !was.stacks_with(&s) {
                    self.inv.replaced |= 1 << i;
                }
                self.inv.set(i, s)
            }
            At::Cont(c) => self.cont[c] = s,
            At::Own(o) => self.menu.own[o] = s,
        }
    }

    fn get(&self, i: usize) -> ItemStack {
        self.at(self.menu.slots[i].at).clone()
    }

    /// Set a slot's item and react (a changed crafting grid gets a new result).
    fn set(&mut self, i: usize, s: ItemStack) {
        let at = self.menu.slots[i].at;
        self.set_at(at, s);
    }

    fn set_at(&mut self, at: At, s: ItemStack) {
        if *self.at(at) == s {
            return;
        }
        self.put(at, s);
        if let Some((grid, _, _)) = self.menu.grid() {
            if grid.contains(&at) {
                self.update_result();
            }
        }
        if let At::Own(o) = at {
            if self.menu.kind.is_work() && work::result_slot(self.menu.kind) != Some(o) {
                self.work_changed();
            }
        }
    }

    /// Recompute the crafting result from the grid (`slotChangedCraftingGrid`).
    pub fn update_result(&mut self) {
        let Some((grid, w, res)) = self.menu.grid() else { return };
        let items: Vec<ItemStack> = grid.iter().map(|&a| self.at(a).clone()).collect();
        let out = recipes().craft(&items, w).filter(|c| self.may_craft(c.0)).map(|(_, s)| s).unwrap_or_default();
        let (out, _) = self.judged(items, out, 0);
        self.put(res, out);
    }

    /// `RecipeCraftingHolder.setRecipeUsed`: with `limited_crafting` a recipe has to be known.
    fn may_craft(&self, recipe: u16) -> bool {
        self.only.is_none_or(|known| known.contains(&recipe) || recipes().get(recipe).kind.is_special())
    }

    fn rule(&self, i: usize) -> Rule {
        self.menu.slots[i].rule
    }

    pub fn may_place(&self, i: usize, s: &ItemStack) -> bool {
        match self.rule(i) {
            Rule::Any => true,
            Rule::Armor(k) => crate::game::mob::pickup::fits_player(s, k),
            Rule::Worn { mob, slot } => crate::game::mob::pickup::worn_by(mob, s, slot as usize),
            Rule::CraftResult => false,
            Rule::NoShulker => fits_in_shulker(s),
            Rule::FurnaceFuel => machine::is_fuel(s) || s.info().name == "bucket",
            Rule::FurnaceResult => false,
            Rule::Potion => machine::is_potion_input(s),
            Rule::BrewIngredient => machine::is_reagent(s),
            Rule::BrewFuel => machine::is_brewing_fuel(s),
            Rule::In(c) => work::accepts(c, s),
            Rule::Out | Rule::Preview | Rule::Take => false,
            Rule::Open(f) => self.menu.filters[f as usize].takes(s),
            Rule::CrafterGrid => self.menu.work.crafter[i] == 0,
        }
    }

    fn may_pickup(&self, i: usize) -> bool {
        match self.rule(i) {
            Rule::Armor(_) | Rule::Worn { .. } => {
                let s = self.get(i);
                self.creative || s.is_empty() || !super::enchant_fx::prevents_change(&s)
            }
            Rule::Out => self.work_may_take(),
            Rule::Preview => false,
            _ => true,
        }
    }

    /// `Slot.getMaxStackSize(stack)`.
    fn max_size(&self, i: usize, s: &ItemStack) -> u8 {
        let slot_max = match self.rule(i) {
            Rule::Armor(_) | Rule::Worn { .. } | Rule::Potion => 1,
            Rule::FurnaceFuel if s.info().name == "bucket" => 1,
            Rule::In(c) => work::max_in(c),
            Rule::Open(f) => self.menu.filters[f as usize].most,
            _ => 99,
        };
        slot_max.min(s.max_stack())
    }

    /// `Slot.remove`: a crafting result is always taken whole.
    fn remove(&mut self, i: usize, n: u8) -> ItemStack {
        let mut s = self.get(i);
        // Result slots hand out the whole stack whatever was asked (`ResultContainer.removeItem`).
        let out = if matches!(self.rule(i), Rule::CraftResult | Rule::Out | Rule::Take) { std::mem::take(&mut s) } else { s.split(n) };
        // Taking the result must not recompute it before `on_take` uses the grid up.
        let at = self.menu.slots[i].at;
        self.put(at, s);
        // Something taken out of a crafting grid may leave another recipe, or none
        // (`TransientCraftingContainer.removeItem`).
        if !out.is_empty() && self.menu.grid().is_some_and(|(grid, _, _)| grid.contains(&at)) {
            self.update_result();
        }
        // A work screen's input taken out changes its result (`slotsChanged`; a merchant's
        // `MerchantContainer.removeItem` looks for the trade again).
        if let At::Own(o) = at {
            if self.menu.kind.is_work() && !matches!(self.rule(i), Rule::Out) && work::result_slot(self.menu.kind) != Some(o) && !out.is_empty() {
                self.work_changed();
            }
        }
        out
    }

    /// `Slot.tryRemove`.
    fn try_remove(&mut self, i: usize, amount: u8, max: u8) -> Option<ItemStack> {
        if !self.may_pickup(i) {
            return None;
        }
        let cur = self.get(i);
        let allow_modification = self.may_place(i, &cur);
        if !allow_modification && max < cur.count {
            return None;
        }
        let mut out = self.remove(i, amount.min(max));
        if matches!(self.rule(i), Rule::CraftResult | Rule::Out) {
            self.crafted(&mut out);
        }
        if self.taking_counts(i) {
            self.count_crafted(&out, out.count);
        }
        if out.is_empty() { None } else { Some(out) }
    }

    /// Whether what is taken out of this slot counts as crafted (`ItemStack.onCraftedBy`):
    /// not what an anvil, a grindstone, a loom or a cartography table gives.
    fn taking_counts(&self, i: usize) -> bool {
        match self.rule(i) {
            Rule::CraftResult | Rule::FurnaceResult => true,
            Rule::Out => matches!(self.menu.kind, MenuKind::Stonecutter | MenuKind::Smithing | MenuKind::Merchant),
            _ => false,
        }
    }

    /// The statistic of things made: `n` of this item.
    fn count_crafted(&mut self, s: &ItemStack, n: impl Into<u32>) {
        let n = n.into();
        if !s.is_empty() && n > 0 {
            self.fx.push(Fx::Stat(super::stats::Stat::item(super::stats::CRAFTED, s.id), n as i32));
        }
    }

    /// `Item.onCraftedBy`: a map result with `map_post_processing` becomes a new map.
    pub(super) fn crafted(&mut self, s: &mut ItemStack) {
        if s.component("map_post_processing").is_some() {
            if let Some(maps) = self.maps.as_deref_mut() {
                maps.post_process(s);
            }
        }
    }

    /// `Slot.onTake` with what was taken: a crafting result uses up the grid; a potion
    /// taken out of a brewing stand counts for advancements (`PotionSlot.onTake`).
    fn on_take(&mut self, i: usize, taken: &ItemStack) {
        match self.rule(i) {
            Rule::CraftResult => self.consume_grid(),
            Rule::FurnaceResult => self.fx.push(Fx::FurnaceOutput),
            Rule::Out => self.work_take(),
            Rule::Potion => {
                if let Some(contents) = taken.component("potion_contents") {
                    self.fx.push(Fx::Brewed(contents.clone()));
                }
            }
            _ => {}
        }
    }

    fn safe_take(&mut self, i: usize, amount: u8, max: u8) -> ItemStack {
        match self.try_remove(i, amount, max) {
            Some(s) => {
                self.on_take(i, &s);
                s
            }
            None => ItemStack::EMPTY,
        }
    }

    /// `Slot.safeInsert`: returns what is left of `stack`.
    fn safe_insert(&mut self, i: usize, mut stack: ItemStack, amount: u8) -> ItemStack {
        if stack.is_empty() || !self.may_place(i, &stack) {
            return stack;
        }
        let cur = self.get(i);
        let n = amount.min(stack.count).min(self.max_size(i, &stack).saturating_sub(cur.count));
        if n == 0 {
            return stack;
        }
        if cur.is_empty() {
            let put = stack.split(n);
            self.set(i, put);
        } else if cur.stacks_with(&stack) {
            stack.shrink(n);
            self.set(i, cur.with_count(cur.count + n));
        }
        stack
    }

    /// `ResultSlot.onTake`: one of each grid item is used; remainders (buckets, bottles)
    /// go back into the grid, or the inventory, or are dropped.
    fn consume_grid(&mut self) {
        let Some((grid, w, res)) = self.menu.grid() else { return };
        let items: Vec<ItemStack> = grid.iter().map(|&a| self.at(a).clone()).collect();
        let rem = match recipes().craft(&items, w) {
            Some((r, made)) => {
                let (made, _) = self.judged(items.clone(), made, 0);
                self.fx.push(Fx::Crafted(r, items.clone(), made, 1));
                recipes().remaining(r, &items)
            }
            None => items.clone(),
        };
        for (k, &a) in grid.iter().enumerate() {
            let mut cur = self.at(a).clone();
            if !cur.is_empty() {
                cur.shrink(1);
                self.put(a, cur.clone());
            }
            let r = rem[k].clone();
            if r.is_empty() {
                continue;
            }
            if cur.is_empty() {
                self.put(a, r);
            } else if cur.stacks_with(&r) {
                self.put(a, r.with_count(r.count + cur.count));
            } else {
                let left = self.inv.add(r);
                if !left.is_empty() {
                    self.fx.push(Fx::Spill(left, false));
                }
            }
        }
        let _ = res;
        self.update_result();
    }

    fn carried(&self) -> ItemStack {
        self.inv.cursor.clone()
    }

    fn set_carried(&mut self, s: ItemStack) {
        self.inv.set_cursor(s);
    }

    /// `moveItemStackTo`: true when anything moved.
    fn move_to(&mut self, stack: &mut ItemStack, start: usize, end: usize, backwards: bool) -> bool {
        let mut changed = false;
        let order: Vec<usize> = if backwards { (start..end).rev().collect() } else { (start..end).collect() };
        if stack.max_stack() > 1 {
            for &d in &order {
                if stack.is_empty() {
                    break;
                }
                let target = self.get(d);
                // (Buttons of a plugin's menu may look like the item that is put away.)
                let shut = matches!(self.rule(d), Rule::Preview | Rule::Take | Rule::Open(_)) && !self.may_place(d, stack);
                if !target.is_empty() && !shut && target.stacks_with(stack) {
                    let max = self.max_size(d, &target);
                    let total = target.count as u16 + stack.count as u16;
                    if total <= max as u16 {
                        stack.count = 0;
                        *stack = ItemStack::EMPTY;
                        self.set(d, target.with_count(total as u8));
                        changed = true;
                    } else if target.count < max {
                        stack.shrink(max - target.count);
                        self.set(d, target.with_count(max));
                        changed = true;
                    }
                }
            }
        }
        if !stack.is_empty() {
            for &d in &order {
                if self.get(d).is_empty() && self.may_place(d, stack) {
                    let n = self.max_size(d, stack).min(stack.count);
                    let put = stack.split(n);
                    self.set(d, put);
                    changed = true;
                    break;
                }
            }
        }
        changed
    }

    /// Where shift-click sends a slot's item: alternatives tried in order (the next only if
    /// the previous moved nothing), each a (start, end, backwards) range. With `last`, the
    /// shift-click does not repeat after that route moved something (vanilla returns EMPTY).
    fn quick_routes(&self, i: usize, stack: &ItemStack) -> (Vec<(usize, usize, bool)>, Option<usize>) {
        match self.menu.kind {
            // AbstractFurnaceMenu.quickMoveStack.
            MenuKind::Furnace | MenuKind::BlastFurnace | MenuKind::Smoker => {
                let station = self.station();
                let r = match i {
                    2 => vec![(3, 39, true)],
                    0 | 1 => vec![(3, 39, false)],
                    _ if recipes().cooking(station, stack).is_some() => vec![(0, 1, false)],
                    _ if machine::is_fuel(stack) => vec![(1, 2, false)],
                    3..=29 => vec![(30, 39, false)],
                    30..=38 => vec![(3, 30, false)],
                    _ => vec![],
                };
                (r, None)
            }
            // BrewingStandMenu.quickMoveStack.
            MenuKind::BrewingStand => match i {
                0..=4 => (vec![(5, 41, true)], None),
                _ if machine::is_brewing_fuel(stack) => {
                    // Fuel first; a successful move there ends the shift-click.
                    if machine::is_reagent(stack) { (vec![(4, 5, false), (3, 4, false)], Some(0)) } else { (vec![(4, 5, false)], Some(0)) }
                }
                _ if machine::is_reagent(stack) => (vec![(3, 4, false)], None),
                _ if machine::is_potion_input(stack) => (vec![(0, 3, false)], None),
                5..=31 => (vec![(32, 41, false)], None),
                32..=40 => (vec![(5, 32, false)], None),
                _ => (vec![(5, 41, false)], None),
            },
            // StonecutterMenu.quickMoveStack.
            MenuKind::Stonecutter => (
                match i {
                    1 => vec![(2, 38, true)],
                    0 => vec![(2, 38, false)],
                    _ if !recipes().stonecutting(stack).is_empty() => vec![(0, 1, false)],
                    2..=28 => vec![(29, 38, false)],
                    29..=37 => vec![(2, 29, false)],
                    _ => vec![],
                },
                None,
            ),
            // ItemCombinerMenu.quickMoveStack (smithing table, anvil).
            MenuKind::Smithing | MenuKind::Anvil => {
                let r = work::result_slot(self.menu.kind).unwrap_or(2);
                let into_inputs = self.menu.kind == MenuKind::Anvil
                    || [(0, Check::Template), (1, Check::Base), (2, Check::Addition)].iter().any(|&(k, c)| work::accepts(c, stack) && self.get(k).is_empty());
                let (inv, use_row, end) = (r + 1, r + 28, r + 37);
                let v = match i {
                    _ if i == r => vec![(inv, end, true)],
                    _ if i < r => vec![(inv, end, false)],
                    _ if into_inputs && i >= inv && i < end => vec![(0, r, false)],
                    _ if i >= inv && i < use_row => vec![(use_row, end, false)],
                    _ if i >= use_row && i < end => vec![(inv, use_row, false)],
                    _ => vec![],
                };
                (v, None)
            }
            // MerchantMenu.quickMoveStack: payments and the result go to the inventory, the
            // inventory moves between its main part and the hotbar.
            MenuKind::Merchant => {
                let v = match i {
                    2 => vec![(3, 39, true)],
                    0 | 1 => vec![(3, 39, false)],
                    3..=29 => vec![(30, 39, false)],
                    30..=38 => vec![(3, 30, false)],
                    _ => vec![],
                };
                (v, None)
            }
            // AbstractMountInventoryMenu.quickMoveStack: armour and saddles onto the mount,
            // anything else into its chest, else between the inventory and the hotbar.
            MenuKind::Mount { .. } => {
                let n = self.menu.kind.own_count();
                let (bar, end) = (n + 27, n + 36);
                let free = |s: usize| self.may_place(s, stack) && self.get(s).is_empty();
                match i {
                    _ if i < n => (vec![(n, end, true)], None),
                    _ if free(1) => (vec![(1, 2, false)], None),
                    _ if free(0) => (vec![(0, 1, false)], None),
                    _ => {
                        let over = if i >= bar { (n, bar, false) } else { (bar, end, false) };
                        if n > gear::GEAR_SLOTS { (vec![(gear::GEAR_SLOTS, n, false), over], Some(1)) } else { (vec![over], Some(0)) }
                    }
                }
            }
            // GrindstoneMenu.quickMoveStack.
            MenuKind::Grindstone => {
                let full = !self.get(0).is_empty() && !self.get(1).is_empty();
                let v = match i {
                    2 => vec![(3, 39, true)],
                    0 | 1 => vec![(3, 39, false)],
                    _ if !full => vec![(0, 2, false)],
                    3..=29 => vec![(30, 39, false)],
                    30..=38 => vec![(3, 30, false)],
                    _ => vec![],
                };
                (v, None)
            }
            // LoomMenu.quickMoveStack: banners, dyes and pattern items to their slots.
            MenuKind::Loom => {
                let v = match i {
                    3 => vec![(4, 40, true)],
                    0..=2 => vec![(4, 40, false)],
                    _ if work::accepts(Check::Banner, stack) => vec![(0, 1, false)],
                    _ if work::accepts(Check::Dye, stack) => vec![(1, 2, false)],
                    _ if work::accepts(Check::Pattern, stack) => vec![(2, 3, false)],
                    4..=30 => vec![(31, 40, false)],
                    31..=39 => vec![(4, 31, false)],
                    _ => vec![],
                };
                (v, None)
            }
            // CartographyTableMenu.quickMoveStack: maps to the first slot, paper, empty maps
            // and glass panes to the second.
            MenuKind::Cartography => (
                match i {
                    2 => vec![(3, 39, true)],
                    0 | 1 => vec![(3, 39, false)],
                    _ if work::accepts(Check::Map, stack) => vec![(0, 1, false)],
                    _ if work::accepts(Check::MapExtra, stack) => vec![(1, 2, false)],
                    3..=29 => vec![(30, 39, false)],
                    30..=38 => vec![(3, 30, false)],
                    _ => vec![],
                },
                None,
            ),
            // BeaconMenu.quickMoveStack: one payment item into the empty payment slot.
            MenuKind::Beacon => (
                match i {
                    0 => vec![(1, 37, true)],
                    _ if self.get(0).is_empty() && work::accepts(Check::Payment, stack) && stack.count == 1 => vec![(0, 1, false)],
                    1..=27 => vec![(28, 37, false)],
                    28..=36 => vec![(1, 28, false)],
                    _ => vec![],
                },
                None,
            ),
            // EnchantmentMenu.quickMoveStack: lapis to its slot, anything else one item into
            // the (empty) item slot.
            MenuKind::Enchanting => (
                match i {
                    0 | 1 => vec![(2, 38, true)],
                    _ if stack.info().name == "lapis_lazuli" => vec![(1, 2, true)],
                    _ if self.get(0).is_empty() => vec![(0, 1, false)],
                    _ => vec![],
                },
                None,
            ),
            _ => (self.plain_routes(i, stack), None),
        }
    }

    fn plain_routes(&self, i: usize, stack: &ItemStack) -> Vec<(usize, usize, bool)> {
        match self.menu.kind {
            MenuKind::Inventory => {
                // (Where it is made to go, though not everything may be worn by players: then it
                // stays where it is.)
                let eq = crate::game::mob::decor::stand::made_for(stack).map_or(slot::NONE, |s| s as u8 + 1);
                let armor_pos = match eq {
                    slot::HEAD => Some(5),
                    slot::CHEST => Some(6),
                    slot::LEGS => Some(7),
                    slot::FEET => Some(8),
                    _ => None,
                };
                match i {
                    0 => vec![(9, 45, true)],
                    1..=8 => vec![(9, 45, false)],
                    _ if armor_pos.is_some_and(|p| self.get(p).is_empty()) => {
                        let p = armor_pos.unwrap();
                        vec![(p, p + 1, false)]
                    }
                    _ if eq == slot::OFFHAND && self.get(45).is_empty() => vec![(45, 46, false)],
                    9..=35 => vec![(36, 45, false)],
                    36..=44 => vec![(9, 36, false)],
                    _ => vec![(9, 45, false)],
                }
            }
            MenuKind::Crafting => match i {
                0 => vec![(10, 46, true)],
                10..=36 => vec![(1, 10, false), (37, 46, false)],
                37..=45 => vec![(1, 10, false), (10, 37, false)],
                _ => vec![(10, 46, false)],
            },
            // ChestMenu, ShulkerBoxMenu, DispenserMenu, HopperMenu: container slots go to the
            // inventory from the end, inventory slots fill the container from the start.
            _ => {
                let n = self.menu.kind.own_count();
                if i < n { vec![(n, n + 36, true)] } else { vec![(0, n, false)] }
            }
        }
    }

    /// `quickMoveStack`: returns a copy of what was clicked, or empty when nothing moved.
    fn quick_move(&mut self, i: usize) -> ItemStack {
        let mut stack = self.get(i);
        if stack.is_empty() {
            return ItemStack::EMPTY;
        }
        let clicked = stack.clone();
        let is_result = matches!(self.rule(i), Rule::CraftResult | Rule::Out | Rule::Take);
        if is_result {
            // The result is about to be taken: take it out first so the grid stays as is
            // until `on_take`.
            let at = self.menu.slots[i].at;
            self.put(at, ItemStack::EMPTY);
            self.crafted(&mut stack);
        }
        let mut moved = false;
        let mut stop = false;
        let (routes, last) = self.quick_routes(i, &clicked);
        for (k, (s, e, b)) in routes.into_iter().enumerate() {
            if self.move_to(&mut stack, s, e, b) {
                moved = true;
                stop = last == Some(k);
                break;
            }
        }
        if !moved {
            if is_result {
                // Vanilla leaves the (already post-processed) result in its slot.
                let at = self.menu.slots[i].at;
                self.put(at, stack);
            }
            return ItemStack::EMPTY;
        }
        // `Slot.onQuickCraft`: what went over counts as crafted. A stonecutter and a smithing
        // table have none and count only what found no room.
        if self.taking_counts(i) {
            let left = matches!(self.menu.kind, MenuKind::Stonecutter | MenuKind::Smithing);
            self.count_crafted(&clicked, if left { stack.count } else { clicked.count - stack.count });
        }
        if !is_result {
            self.set(i, stack.clone());
        }
        if stop {
            return ItemStack::EMPTY;
        }
        if stack.count == clicked.count {
            return ItemStack::EMPTY;
        }
        // (`ItemCombinerMenu.slotsChanged`: its result slot tells of being emptied, before it is paid for.)
        if is_result && matches!(self.menu.kind, MenuKind::Anvil | MenuKind::Smithing) {
            self.fx.push(Fx::Changed);
        }
        self.on_take(i, &clicked);
        // What did not fit: thrown for the crafting grid, the stonecutter and a plugin's menu,
        // lost for the other work blocks (their result is recomputed over it).
        if is_result && !stack.is_empty() && (matches!(self.rule(i), Rule::CraftResult | Rule::Take) || self.menu.kind == MenuKind::Stonecutter) {
            self.fx.push(Fx::Spill(stack, false));
        }
        clicked
    }

    /// Apply a Java container click. Returns what to throw into the world.
    pub fn click(&mut self, slot_num: i16, button: u8, mode: u8) -> Drops {
        let mut drops = Drops::new();
        let n = self.menu.slots.len();
        let idx = if slot_num >= 0 && (slot_num as usize) < n { Some(slot_num as usize) } else { None };
        if mode != inventory::mode::PICKUP {
            self.menu.bundle_sel = None;
        }
        if mode == inventory::mode::QUICK_CRAFT {
            self.quick_craft(idx, button, &mut drops);
            return drops;
        }
        if self.menu.drag.status != 0 {
            self.menu.drag = Drag::default();
            return drops;
        }
        match mode {
            inventory::mode::PICKUP | inventory::mode::QUICK_MOVE if button <= 1 => {
                if slot_num == -999 {
                    let mut c = self.carried();
                    if !c.is_empty() {
                        let out = if button == 0 { std::mem::take(&mut c) } else { c.split(1) };
                        self.set_carried(c);
                        drops.push(out);
                    }
                    return drops;
                }
                let Some(i) = idx else { return drops };
                if mode == inventory::mode::QUICK_MOVE {
                    if self.menu.again.take().is_some_and(|id| self.get(i).id != id) || !self.may_pickup(i) {
                        return drops;
                    }
                    let mut clicked = self.quick_move(i);
                    if self.menu.by_rounds {
                        self.menu.again = (!clicked.is_empty()).then_some(clicked.id);
                        return drops;
                    }
                    let mut guard = 0;
                    while !clicked.is_empty() && self.get(i).id == clicked.id && guard < 200 {
                        clicked = self.quick_move(i);
                        guard += 1;
                    }
                    return drops;
                }
                if self.bundle_click(i, button) {
                    self.clicked_on(i);
                    return drops;
                }
                let clicked = self.get(i);
                let mut carried = self.carried();
                if clicked.is_empty() {
                    if !carried.is_empty() {
                        let amount = if button == 0 { carried.count } else { 1 };
                        let left = self.safe_insert(i, carried, amount);
                        self.set_carried(left);
                    }
                } else if self.may_pickup(i) {
                    if carried.is_empty() {
                        let amount = if button == 0 { clicked.count } else { clicked.count.div_ceil(2) };
                        if let Some(taken) = self.try_remove(i, amount, u8::MAX) {
                            self.set_carried(taken.clone());
                            self.on_take(i, &taken);
                        }
                    } else if self.may_place(i, &carried) {
                        if clicked.stacks_with(&carried) {
                            let amount = if button == 0 { carried.count } else { 1 };
                            let left = self.safe_insert(i, carried, amount);
                            self.set_carried(left);
                        } else if carried.count <= self.max_size(i, &carried) {
                            self.set_carried(clicked);
                            self.set(i, carried);
                        }
                    } else if clicked.stacks_with(&carried) {
                        let room = carried.max_stack().saturating_sub(carried.count);
                        if let Some(taken) = self.try_remove(i, clicked.count, room) {
                            carried.count += taken.count;
                            self.set_carried(carried);
                            self.on_take(i, &taken);
                        }
                    }
                }
                self.clicked_on(i);
            }
            inventory::mode::SWAP if button < 9 || button == 40 => {
                let Some(i) = idx else { return drops };
                let src_slot = if button == 40 { OFFHAND } else { button as usize };
                let mut source = self.inv.slots[src_slot].clone();
                let target = self.get(i);
                if source.is_empty() && target.is_empty() {
                    return drops;
                }
                if source.is_empty() {
                    if self.may_pickup(i) {
                        let mut target = target;
                        if matches!(self.rule(i), Rule::CraftResult | Rule::Out) {
                            self.crafted(&mut target);
                        }
                        self.inv.set(src_slot, target.clone());
                        let t = self.remove(i, 99);
                        let _ = t;
                        // `Slot.onSwapCraft`: a furnace and a trader do not count this way.
                        if self.taking_counts(i) && self.rule(i) != Rule::FurnaceResult && self.menu.kind != MenuKind::Merchant {
                            self.count_crafted(&target, target.count);
                        }
                        self.on_take(i, &target);
                    }
                } else if target.is_empty() {
                    if self.may_place(i, &source) {
                        let max = self.max_size(i, &source);
                        if source.count > max {
                            let put = source.split(max);
                            self.inv.set(src_slot, source);
                            self.set(i, put);
                        } else {
                            self.inv.set(src_slot, ItemStack::EMPTY);
                            self.set(i, source);
                        }
                    }
                } else if self.may_pickup(i) && self.may_place(i, &source) {
                    let max = self.max_size(i, &source);
                    if source.count > max {
                        let put = source.split(max);
                        self.inv.set(src_slot, source);
                        self.set(i, put);
                        self.on_take(i, &target);
                        let left = self.inv.add(target);
                        if !left.is_empty() {
                            drops.push(left);
                        }
                    } else {
                        self.inv.set(src_slot, target.clone());
                        self.set(i, source);
                        self.on_take(i, &target);
                    }
                }
            }
            inventory::mode::CLONE => {
                if self.creative && self.carried().is_empty() {
                    if let Some(i) = idx {
                        let s = self.get(i);
                        if !s.is_empty() {
                            self.set_carried(s.with_count(s.max_stack()));
                        }
                    }
                }
            }
            inventory::mode::THROW => {
                let Some(i) = idx else { return drops };
                if !self.carried().is_empty() {
                    return drops;
                }
                let amount = if button == 0 { 1 } else { self.get(i).count };
                let mut out = self.safe_take(i, amount, u8::MAX);
                if !out.is_empty() {
                    drops.push(out.clone());
                }
                if button == 1 {
                    let mut guard = 0;
                    while !out.is_empty() && self.get(i).id == out.id && guard < 200 {
                        out = self.safe_take(i, amount, u8::MAX);
                        if !out.is_empty() {
                            drops.push(out.clone());
                        }
                        guard += 1;
                    }
                }
            }
            inventory::mode::PICKUP_ALL => {
                let Some(i) = idx else { return drops };
                let mut carried = self.carried();
                if carried.is_empty() || (!self.get(i).is_empty() && self.may_pickup(i)) {
                    return drops;
                }
                let order: Vec<usize> = if button == 0 { (0..n).collect() } else { (0..n).rev().collect() };
                for pass in 0..2 {
                    for &t in &order {
                        if carried.count >= carried.max_stack() {
                            break;
                        }
                        let s = self.get(t);
                        // `canTakeItemForPickAll`: never from a crafting, stonecutter, smithing or
                        // cartography result, and nothing at all while trading.
                        let result = matches!(self.rule(t), Rule::CraftResult | Rule::Take) || (self.rule(t) == Rule::Out && matches!(self.menu.kind, MenuKind::Stonecutter | MenuKind::Smithing | MenuKind::Cartography)) || self.menu.kind == MenuKind::Merchant;
                        if s.is_empty() || !s.stacks_with(&carried) || !self.may_pickup(t) || result {
                            continue;
                        }
                        if pass == 0 && s.count == s.max_stack() {
                            continue;
                        }
                        let room = carried.max_stack() - carried.count;
                        let taken = self.safe_take(t, s.count, room);
                        carried.count += taken.count;
                    }
                }
                self.set_carried(carried);
            }
            _ => {}
        }
        drops
    }

    /// A plain click on a slot looks at the screen again, whether it moved anything or not
    /// (`Slot.setChanged`). Only a loom's picked pattern can tell.
    fn clicked_on(&mut self, i: usize) {
        if self.menu.kind == MenuKind::Loom && matches!(self.menu.slots[i].at, At::Own(0..=2)) {
            self.work_changed();
        }
    }

    /// Mouse drag across slots (QUICK_CRAFT): start, add slots, then spread the carried stack.
    fn quick_craft(&mut self, idx: Option<usize>, button: u8, drops: &mut Drops) {
        let expected = self.menu.drag.status;
        let status = button & 3;
        let kind = (button >> 2) & 3;
        self.menu.drag.status = status;
        if (expected != 1 || status != 2) && expected != status {
            self.menu.drag = Drag::default();
            return;
        }
        if self.carried().is_empty() {
            self.menu.drag = Drag::default();
            return;
        }
        match status {
            0 => {
                if kind <= 1 || (kind == 2 && self.creative) {
                    self.menu.drag = Drag { status: 1, kind, slots: Vec::new() };
                } else {
                    self.menu.drag = Drag::default();
                }
            }
            1 => {
                let Some(i) = idx else { return };
                let carried = self.carried();
                let cur = self.get(i);
                let quick_replace = cur.is_empty() || cur.stacks_with(&carried);
                let k = self.menu.drag.kind;
                if quick_replace
                    && self.may_place(i, &carried)
                    && (k == 2 || carried.count as usize > self.menu.drag.slots.len())
                    && self.rule(i) != Rule::CraftResult
                    && !self.menu.drag.slots.contains(&i)
                {
                    self.menu.drag.slots.push(i);
                }
            }
            2 => {
                let d = std::mem::take(&mut self.menu.drag);
                if d.slots.is_empty() {
                    return;
                }
                if d.slots.len() == 1 {
                    let s = d.slots[0];
                    let r = self.click(s as i16, d.kind, inventory::mode::PICKUP);
                    drops.extend(r);
                    return;
                }
                let source = self.carried();
                let mut remaining = source.count as i32;
                let n = d.slots.len();
                for &s in &d.slots {
                    let carried = self.carried();
                    let cur = self.get(s);
                    let quick_replace = cur.is_empty() || cur.stacks_with(&carried);
                    if quick_replace && self.may_place(s, &carried) && (d.kind == 2 || carried.count as usize >= n) {
                        let carry = if cur.is_empty() { 0 } else { cur.count as i32 };
                        let max = source.max_stack().min(self.max_size(s, &source)) as i32;
                        let place = match d.kind {
                            0 => (source.count as usize / n) as i32,
                            1 => 1,
                            _ => source.max_stack() as i32,
                        };
                        let new = (place + carry).min(max);
                        remaining -= new - carry;
                        self.set(s, source.with_count(new as u8));
                    }
                }
                let left = if remaining <= 0 { ItemStack::EMPTY } else { source.with_count(remaining as u8) };
                self.set_carried(left);
            }
            _ => self.menu.drag = Drag::default(),
        }
    }

    /// Whether the player gets something back when the screen closes.
    pub fn gives_back(&self) -> bool {
        let lies = |o: usize| !self.menu.own[o].is_empty();
        self.inv.in_hand()
            || (self.menu.kind.is_work() || self.menu.kind == MenuKind::Crafting) && (0..self.menu.own.len()).any(lies)
            || self.menu.slots.iter().any(|s| matches!((s.at, s.rule), (At::Own(o), Rule::Open(_)) if lies(o)))
    }

    /// Screen closed: the cursor and any crafting grid go back into the inventory, or are
    /// thrown when there is no room.
    /// `gone`: with the player, who takes none of it back (`dropOrPlaceInInventory`).
    pub fn close(&mut self, gone: bool) -> Drops {
        let mut back = vec![std::mem::take(&mut self.inv.cursor)];
        if !back[0].is_empty() {
            self.inv.cursor_dirty = true;
        }
        if let Some((grid, _, res)) = self.menu.grid() {
            for a in grid {
                let s = std::mem::take(match a {
                    At::Inv(i) => {
                        // (An empty slot has nothing to tell.)
                        self.inv.dirty |= u64::from(!self.inv.slots[i].is_empty()) << i;
                        &mut self.inv.slots[i]
                    }
                    At::Own(o) => &mut self.menu.own[o],
                    At::Cont(c) => &mut self.cont[c],
                });
                back.push(s);
            }
            self.put(res, ItemStack::EMPTY);
        }
        let mut drops = Drops::new();
        // A work block hands back its inputs (`clearContainer`); a beacon drops its payment
        // at the player's feet instead (`BeaconMenu.removed`).
        if self.menu.kind.is_work() {
            let res = work::result_slot(self.menu.kind);
            for o in 0..self.menu.own.len() {
                let s = std::mem::take(&mut self.menu.own[o]);
                if Some(o) == res || s.is_empty() {
                    continue;
                }
                if self.menu.kind == MenuKind::Beacon {
                    drops.push(s);
                } else {
                    back.push(s);
                }
            }
        }
        // What was put into a plugin's menu goes back, unless something keeps it.
        for s in &self.menu.slots {
            if let (At::Own(o), Rule::Open(_)) = (s.at, s.rule) {
                back.push(std::mem::take(&mut self.menu.own[o]));
            }
        }
        for s in back {
            if !s.is_empty() {
                let rest = if gone { s } else { self.inv.add(s) };
                if !rest.is_empty() {
                    drops.push(rest);
                }
            }
        }
        drops
    }

    // ---------- the recipe book ----------

    /// The station of a furnace screen.
    fn station(&self) -> recipe::Station {
        match self.menu.kind {
            MenuKind::BlastFurnace => recipe::Station::Blast,
            MenuKind::Smoker => recipe::Station::Smoker,
            _ => recipe::Station::Furnace,
        }
    }

    /// Fill the crafting grid (or a furnace's input) from the inventory for a recipe-book
    /// click (vanilla `ServerPlaceRecipe`). Returns whether the client should show the recipe
    /// as a ghost (items missing). What the grid held falls out if it has no room.
    pub fn place_recipe(&mut self, recipe: u16, max: bool) -> bool {
        // A furnace's result goes back to the player along with its input, and what is in any
        // of its slots counts as there to use (`AbstractFurnaceMenu.handlePlacement`).
        let (grid, gw, clear, count) = match self.menu.grid() {
            Some((g, w, _)) => (g.clone(), w, g.clone(), g),
            None if self.menu.kind.is_furnace() => (vec![At::Cont(0)], 1, vec![At::Cont(0), At::Cont(2)], (0..3).map(At::Cont).collect()),
            None => return false,
        };
        let gh = grid.len() / gw;
        let r = recipes();
        // (What a furnace takes in a crafting grid, or the other way round, is a client's error.)
        let mut ings: Vec<&recipe::Ing> = Vec::new();
        let mut slot_ing: Vec<i32> = Vec::new();
        let (rw, rh) = match &r.get(recipe).kind {
            recipe::Kind::Shaped { w, h, cells, .. } => {
                // (One too big for the grid is laid out as far as it goes. Clients offer none.)
                for c in cells.iter() {
                    match c {
                        Some(i) => {
                            slot_ing.push(ings.len() as i32);
                            ings.push(i);
                        }
                        None => slot_ing.push(-1),
                    }
                }
                (*w as usize, *h as usize)
            }
            recipe::Kind::Shapeless { ings: list, .. } => {
                ings.extend(list.iter());
                (gw, gh)
            }
            recipe::Kind::Transmute { input, material, max, .. } => {
                ings.push(input);
                ings.extend(std::iter::repeat_n(material, *max as usize));
                (gw, gh)
            }
            recipe::Kind::Dye { target, dye, .. } => {
                ings.extend([target, dye]);
                (gw, gh)
            }
            recipe::Kind::Imbue { source, material, .. } => {
                ings.extend((0..9).map(|i| if i == 4 { source } else { material }));
                (gw, gh)
            }
            recipe::Kind::Cooking { ing, .. } if self.menu.kind.is_furnace() => {
                ings.push(ing);
                (1, 1)
            }
            _ => return false,
        };
        // (`isImpossibleToPlace`: nothing is one of the ingredients.)
        if ings.is_empty() || ings.iter().any(|i| i.items().is_empty()) {
            return false;
        }
        if slot_ing.is_empty() {
            slot_ing = (0..ings.len() as i32).collect();
        }
        if !self.creative && !self.test_clear_grid(&grid) {
            return false;
        }
        // What can be used: the inventory (not armor) and what is already in the grid.
        let mut counts: Vec<(Stock, u32)> = Vec::new();
        let mut account = |s: &ItemStack| {
            if usable_for_crafting(s) {
                let item = stock(s);
                match counts.iter_mut().find(|(i, _)| *i == item) {
                    Some((_, n)) => *n += s.count as u32,
                    None => counts.push((item, s.count as u32)),
                }
            }
        };
        self.inv.slots[..MAIN_END].iter().for_each(&mut account);
        count.iter().for_each(|&a| account(&self.at(a).clone()));
        let assign = |n: u32| -> Option<Vec<Stock>> { pick(&ings, &counts, n) };
        if assign(1).is_none() {
            self.lay_free(&clear);
            self.update_result();
            return true;
        }
        let items: Vec<ItemStack> = grid.iter().map(|&a| self.at(a).clone()).collect();
        let placed = match &r.get(recipe).kind {
            recipe::Kind::Cooking { ing, .. } => ing.test(&items[0]),
            _ => r.craft_with(recipe, &items, gw).is_some(),
        };
        let (mut lo, mut hi) = (1u32, counts.iter().map(|&(_, n)| n).max().unwrap_or(1));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if assign(mid).is_some() { lo = mid } else { hi = mid - 1 }
        }
        let biggest = lo;
        if placed && items.iter().any(|s| !s.is_empty() && biggest.min(s.max_stack() as u32) < s.count as u32 + 1) {
            return false;
        }
        let amount = if max {
            biggest
        } else if placed {
            items.iter().filter(|s| !s.is_empty()).map(|s| s.count as u32).min().map_or(1, |m| m + 1)
        } else {
            1
        };
        let Some(mut used) = assign(amount) else { return false };
        let adjusted = used.iter().fold(amount, |a, &i| a.min(stock_limit(i)));
        if adjusted != amount {
            match assign(adjusted) {
                Some(u) => used = u,
                None => return false,
            }
        }
        self.lay_free(&clear);
        for (entry, gi) in place_positions(gw, gh, rw, rh, slot_ing.len()) {
            let e = slot_ing[entry];
            if e < 0 {
                continue;
            }
            let item = used[e as usize];
            let mut left = adjusted;
            while left > 0 {
                match self.move_to_grid(grid[gi], item, left) {
                    Some(l) => left = l,
                    None => break,
                }
            }
        }
        self.update_result();
        false
    }

    /// Vanilla `testClearGrid`: whether the grid's items would all fit back in the inventory.
    fn test_clear_grid(&self, grid: &[At]) -> bool {
        let mut free: Vec<ItemStack> = Vec::new();
        let free_slots = self.inv.slots[..MAIN_END].iter().filter(|s| s.is_empty()).count();
        for &a in grid {
            let mut s = self.at(a).clone();
            if s.is_empty() {
                continue;
            }
            let room = (0..MAIN_END).chain([OFFHAND]).any(|i| {
                let t = &self.inv.slots[i];
                t.stacks_with(&s) && t.count < t.max_stack()
            });
            if room {
                continue;
            }
            if free.len() > free_slots {
                return false;
            }
            for f in &mut free {
                if f.stacks_with(&s) && f.count != f.max_stack() && f.count as u32 + s.count as u32 <= f.max_stack() as u32 {
                    f.count += s.count;
                    s.count = 0;
                    break;
                }
            }
            if s.count > 0 {
                if free.len() >= free_slots {
                    return false;
                }
                free.push(s);
            }
        }
        true
    }

    /// `clearGrid`: room for a recipe from the book.
    fn lay_free(&mut self, clear: &[At]) {
        self.clear_grid(clear);
        if self.menu.kind.is_furnace() {
            self.fx.push(Fx::Emptied);
        }
    }

    /// Put the grid's items back in the inventory (thrown when there is no room).
    fn clear_grid(&mut self, grid: &[At]) {
        for &a in grid {
            let s = self.at(a).clone();
            if s.is_empty() {
                continue;
            }
            self.put(a, ItemStack::EMPTY);
            let rest = self.inv.add(s);
            if !rest.is_empty() {
                self.fx.push(Fx::Spill(rest, true));
            }
        }
    }

    /// Vanilla `moveItemToGrid`: move up to `count` of `item` from the inventory into a grid
    /// slot. Returns how many are still wanted, or None when the inventory has no more.
    fn move_to_grid(&mut self, target: At, item: Stock, count: u32) -> Option<u32> {
        let cur = self.at(target).clone();
        let from = (0..MAIN_END).find(|&i| {
            let s = &self.inv.slots[i];
            s.id == item.0 && stock(s) == item && usable_for_crafting(s) && (cur.is_empty() || cur.stacks_with(s))
        })?;
        let mut src = self.inv.slots[from].clone();
        let n = (count.min(src.count as u32)) as u8;
        let taken = src.split(n);
        self.inv.set(from, src);
        let dst = if cur.is_empty() { taken } else { cur.with_count(cur.count + n) };
        self.put(target, dst);
        Some(count - n as u32)
    }

    // ---------- Bedrock item stack requests ----------

    fn req_at(&self, s: ReqSlot) -> Option<At> {
        match s {
            ReqSlot::Slot(i) => Some(At::Inv(i as usize)),
            ReqSlot::Menu(i) => self.menu.slots.get(i as usize).map(|s| s.at),
            _ => None,
        }
    }

    fn req_get(&self, s: ReqSlot, created: &ItemStack) -> ItemStack {
        match s {
            ReqSlot::Cursor => self.inv.cursor.clone(),
            ReqSlot::Created => created.clone(),
            _ => self.req_at(s).map(|a| self.at(a).clone()).unwrap_or_default(),
        }
    }

    fn req_set(&mut self, s: ReqSlot, v: ItemStack, created: &mut ItemStack) {
        match s {
            ReqSlot::Cursor => self.set_carried(v),
            ReqSlot::Created => *created = v,
            _ => {
                if let Some(a) = self.req_at(s) {
                    self.put(a, v);
                }
            }
        }
    }

    /// The screen slot index behind a request slot (for its placement rules).
    fn req_index(&self, s: ReqSlot) -> Option<usize> {
        match s {
            ReqSlot::Menu(i) => Some(i as usize),
            ReqSlot::Slot(i) => self.menu.slot_of_inv(i as usize),
            _ => None,
        }
    }

    fn req_accepts(&self, s: ReqSlot, item: &ItemStack) -> bool {
        match s {
            ReqSlot::Cursor => true,
            ReqSlot::Created => false,
            ReqSlot::Slot(i) if self.menu.slot_of_inv(i as usize).is_none() => {
                // A player slot this screen does not show (the 2×2 grid while a table is open).
                (i as usize) < inventory::SIZE && i as usize != RESULT && self.inv.may_place(i as usize, item)
            }
            _ => self.req_index(s).is_some_and(|i| self.may_place(i, item)),
        }
    }

    /// A Bedrock game finds the place for a quick move itself, the first one with room, and does not
    /// know which slots of a plugin's menu take what. The slot of the screen such a move is out of,
    /// if one of those it goes to does not take what is sent there.
    pub fn quick_move_astray(&self, actions: &[StackAction]) -> Option<usize> {
        let (mut out_of, mut sum, mut astray) = (None, 0, false);
        for a in actions {
            let &StackAction::Move { count, from: ReqSlot::Slot(from), to: ReqSlot::Menu(to) } = a else { return None };
            let (from, to) = (from as usize, to as usize);
            // (Rows a chest has below the menu's come after all others: no game picks those.)
            let stack = self.inv.slots.get(from).filter(|s| !s.is_empty() && out_of.is_none_or(|o| o == from) && to < self.menu.kind.own_count())?;
            out_of = Some(from);
            sum += count as u32;
            astray |= !self.may_place(to, stack) || self.get(to).count as u32 + count as u32 > self.max_size(to, stack) as u32;
        }
        let from = out_of.filter(|&f| astray && sum == self.inv.slots[f].count as u32)?;
        self.menu.slot_of_inv(from)
    }

    /// A request takes `count` of the items in a slot away (to another slot, or into the
    /// world): whether the slot gives them, and what comes of it.
    fn req_taken(&mut self, from: ReqSlot, src: &ItemStack, count: u8, to: Option<ReqSlot>) -> Result<(), &'static str> {
        if src.is_empty() {
            return Ok(());
        }
        let Some(i) = self.req_index(from) else {
            // Armour a curse binds, while a screen is open that does not show it.
            let bound = matches!(from, ReqSlot::Slot(i) if [FEET, inventory::LEGS, inventory::CHEST, HEAD].contains(&(i as usize))) && !self.creative && super::enchant_fx::prevents_change(src);
            return if bound { Err("slot does not give that item") } else { Ok(()) };
        };
        if !self.may_pickup(i) || (self.rule(i) == Rule::Take && count != src.count) {
            return Err("slot does not give that item");
        }
        if self.rule(i) == Rule::FurnaceResult {
            self.fx.push(Fx::FurnaceOutput);
            self.count_crafted(src, count);
        }
        // A potion taken out of a brewing stand (`PotionSlot.onTake`).
        if self.rule(i) == Rule::Potion && !matches!(to, Some(ReqSlot::Menu(t)) if self.rule(t as usize) == Rule::Potion) {
            let taken = src.with_count(count);
            self.on_take(i, &taken);
        }
        Ok(())
    }

    fn req_max(&self, s: ReqSlot, item: &ItemStack) -> u8 {
        match self.req_index(s) {
            Some(i) => self.max_size(i, item),
            None => item.max_stack(),
        }
    }

    /// Apply one Bedrock item stack request: every action or none. Returns the slots it
    /// changed and what it threw out; nothing changes on failure.
    pub fn apply_request(&mut self, actions: &[StackAction]) -> Result<(Vec<ReqSlot>, Drops), &'static str> {
        let saved = (self.inv.slots.clone(), self.inv.cursor.clone(), self.inv.state_id, self.inv.dirty, self.inv.cursor_dirty);
        let saved_cont = self.cont.to_vec();
        let saved_own = self.menu.own.clone();
        let saved_work = self.menu.work.clone();
        let saved_fx = self.fx.len();
        let mut created = ItemStack::EMPTY;
        let mut changed = Vec::new();
        let mut drops = Drops::new();
        let mut craft: Option<Craft> = None;
        // What was made beyond the 255 `created` can hold.
        let mut spare = 0u32;
        let mut work = false;
        let creative = self.creative;
        if let Some(j) = &mut self.menu.judge {
            (j.open, j.surprise) = (None, false);
        }
        let mut run = |v: &mut Self| -> Result<(), &'static str> {
            for a in actions {
                match *a {
                    // What a plugin has come out is not what the client saw: it fits where there
                    // is room for it.
                    StackAction::Move { count, from: ReqSlot::Created, to } if v.surprise() && !created.is_empty() => {
                        let n = count.min(created.count);
                        let (out, dst) = (created.with_count(n), v.req_get(to, &created));
                        created.shrink(n);
                        let there = if dst.stacks_with(&out) { dst.count } else { 0 };
                        if v.req_accepts(to, &out) && (dst.is_empty() || there > 0) && there as u32 + n as u32 <= v.req_max(to, &out) as u32 {
                            v.req_set(to, out.with_count(there + n), &mut created);
                        } else {
                            v.hand_out(out);
                        }
                        changed.push(to);
                    }
                    StackAction::Move { count, from, to } => {
                        let mut src = v.req_get(from, &created);
                        let mut dst = v.req_get(to, &created);
                        if count == 0 || src.count < count || from == to {
                            return Err("bad move count");
                        }
                        if !v.req_accepts(to, &src) {
                            return Err("slot does not take that item");
                        }
                        v.req_taken(from, &src, count, Some(to))?;
                        let max = v.req_max(to, &src);
                        if dst.is_empty() {
                            if count > max {
                                return Err("stack too large");
                            }
                            dst = src.with_count(count);
                        } else if dst.stacks_with(&src) && dst.count as u32 + count as u32 <= max as u32 {
                            dst.count += count;
                        } else {
                            return Err("stacks do not merge");
                        }
                        src.shrink(count);
                        v.req_set(from, src, &mut created);
                        v.req_set(to, dst, &mut created);
                        changed.extend([from, to]);
                    }
                    StackAction::BundleIn { count, from, bundle } => {
                        v.bundle_put(count, from, bundle, &mut created)?;
                        changed.extend([from, bundle]);
                    }
                    StackAction::BundleOut { count, bundle, slot, to } => {
                        v.bundle_take(count, bundle, slot, to, &mut created)?;
                        changed.extend([bundle, to]);
                    }
                    StackAction::Swap { a, b } => {
                        let (x, y) = (v.req_get(a, &created), v.req_get(b, &created));
                        if (!y.is_empty() && !v.req_accepts(a, &y)) || (!x.is_empty() && !v.req_accepts(b, &x)) {
                            return Err("slot does not take that item");
                        }
                        v.req_taken(a, &x, x.count, Some(b))?;
                        v.req_taken(b, &y, y.count, Some(a))?;
                        v.req_set(a, y, &mut created);
                        v.req_set(b, x, &mut created);
                        changed.extend([a, b]);
                    }
                    StackAction::Drop { count, from } => {
                        let mut src = v.req_get(from, &created);
                        if count == 0 || src.count < count {
                            return Err("bad drop count");
                        }
                        v.req_taken(from, &src, count, None)?;
                        drops.push(src.split(count));
                        v.req_set(from, src, &mut created);
                        changed.push(from);
                    }
                    StackAction::Destroy { from, .. } if work && v.menu.kind == MenuKind::Beacon => {
                        // The client destroys the payment the beacon already took.
                        changed.push(from);
                    }
                    StackAction::Destroy { count, from } => {
                        if !creative {
                            return Err("destroying items needs creative");
                        }
                        let mut src = v.req_get(from, &created);
                        if count == 0 || src.count < count {
                            return Err("bad destroy count");
                        }
                        src.shrink(count);
                        v.req_set(from, src, &mut created);
                        changed.push(from);
                    }
                    StackAction::Creative { ref item } => {
                        if !creative {
                            return Err("creative pick outside creative");
                        }
                        created = item.clone();
                    }
                    StackAction::Craft { recipe, times, .. } if v.menu.kind.is_work() => {
                        if craft.is_some() || work || times == 0 {
                            return Err("one craft per request");
                        }
                        let recipe = recipe.ok_or("no recipe")?;
                        let req = match v.menu.kind {
                            MenuKind::Enchanting => WorkReq::Enchant(recipe.min(255) as u8),
                            _ => WorkReq::Recipe(recipe, times),
                        };
                        created = v.work_request(&req)?;
                        if matches!(v.menu.kind, MenuKind::Stonecutter | MenuKind::Smithing) {
                            v.count_crafted(&created, created.count);
                        }
                        work = true;
                    }
                    StackAction::Work(ref req) => {
                        if craft.is_some() || work {
                            return Err("one craft per request");
                        }
                        created = v.work_request(req)?;
                        if v.menu.kind == MenuKind::Merchant {
                            v.count_crafted(&created, created.count);
                        }
                        work = true;
                    }
                    StackAction::Consume { count, from } if work => {
                        // The craft already used up what it needs; the client's consume
                        // actions only name the slots its response should report.
                        let at = v.req_at(from).ok_or("bad consume slot")?;
                        if !matches!(at, At::Own(_)) || count == 0 {
                            return Err("consumed from outside the screen");
                        }
                        changed.push(from);
                    }
                    StackAction::Craft { recipe, times, auto } => {
                        if craft.is_some() || work || times == 0 {
                            return Err("one craft per request");
                        }
                        let (grid, w, _) = v.menu.grid().ok_or("no crafting grid here")?;
                        let items: Vec<ItemStack> = grid.iter().map(|&a| v.at(a).clone()).collect();
                        let recipe = match recipe {
                            Some(r) => r,
                            None => recipes().craft(&items, w).ok_or("the grid makes nothing")?.0,
                        };
                        // What goes into it, for plugins: out of the grid, or from wherever the
                        // recipe book takes it.
                        let mut inputs = items.clone();
                        if !v.may_craft(recipe) {
                            return Err("an unknown recipe");
                        }
                        let out = if auto {
                            // The recipe book: ingredients come straight from the inventory
                            // (the consume actions); check them once all are known.
                            let taken = actions.iter().filter_map(|a| if let StackAction::Consume { from, .. } = a { Some(v.req_get(*from, &created)) } else { None });
                            inputs = taken.collect();
                            match &recipes().get(recipe).kind {
                                recipe::Kind::Shaped { w: rw, h: rh, result, .. } if *rw as usize <= w && *rh as usize * w <= grid.len() => result.clone(),
                                recipe::Kind::Shapeless { ings, result } if ings.len() <= grid.len() => result.clone(),
                                _ => return Err("cannot auto-craft that recipe here"),
                            }
                        } else {
                            let out = recipes().craft_with(recipe, &items, w).ok_or("grid does not match the recipe")?;
                            // Each crafting repeat needs one of every grid item.
                            if items.iter().any(|s| !s.is_empty() && s.count < times) {
                                return Err("not enough items for that many crafts");
                            }
                            out
                        };
                        let out = v.judged_now(inputs, out)?;
                        // (The book makes nine stacks of nuggets with one tap: more than a stack counts.)
                        let total = out.count as u32 * times as u32;
                        created = out.with_count(total.min(255) as u8);
                        v.crafted(&mut created);
                        spare = total - created.count as u32;
                        craft = Some(Craft { recipe, times, auto, grid, items, consumed: Vec::new(), made: created.clone(), total });
                    }
                    StackAction::Consume { count, from } => {
                        let c = craft.as_mut().ok_or("consume without a craft")?;
                        let mut src = v.req_get(from, &created);
                        if count == 0 || src.count < count {
                            return Err("bad consume count");
                        }
                        let at = v.req_at(from).ok_or("bad consume slot")?;
                        if !c.auto && !c.grid.contains(&at) {
                            return Err("consumed from outside the grid");
                        }
                        c.consumed.push((at, src.with_count(count)));
                        src.shrink(count);
                        v.req_set(from, src, &mut created);
                        changed.push(from);
                    }
                }
                if spare > 0 && let Some(c) = &craft {
                    // (What was taken is never all there was: a stack is smaller than 255.)
                    let more = spare.min(255 - created.count as u32);
                    created = c.made.with_count(created.count + more as u8);
                    spare -= more;
                }
            }
            if let Some(c) = &craft {
                v.finish_craft(c)?;
            }
            if v.surprise() {
                // More came out than the client had a place for.
                v.hand_out(std::mem::take(&mut created));
            }
            Ok(())
        };
        match run(self) {
            Ok(()) => {
                changed.retain(|s| *s != ReqSlot::Created);
                changed.sort_unstable_by_key(|s| match s {
                    ReqSlot::Slot(i) => *i as u16,
                    ReqSlot::Menu(i) => 500 + *i as u16,
                    ReqSlot::Cursor => 1000,
                    ReqSlot::Created => 1001,
                });
                changed.dedup();
                if self.menu.grid().is_some() && craft.is_none() {
                    self.update_result();
                }
                // Moving items in or out of a work block's inputs updates its offers (the
                // enchanting table's costs, the anvil's price); a craft already did.
                let kind = self.menu.kind;
                if kind.is_work()
                    && !work
                    && changed.iter().any(|s| matches!(self.req_at(*s), Some(At::Own(o)) if work::result_slot(kind) != Some(o)))
                {
                    self.work_changed();
                }
                Ok((changed, drops))
            }
            Err(e) => {
                self.fx.truncate(saved_fx);
                (self.inv.slots, self.inv.cursor, self.inv.state_id, self.inv.dirty, self.inv.cursor_dirty) = saved;
                self.cont.clone_from_slice(&saved_cont);
                self.menu.own = saved_own;
                self.menu.work = saved_work;
                Err(e)
            }
        }
    }

    /// Into the inventory, or out into the world.
    fn hand_out(&mut self, s: ItemStack) {
        let mut left = s;
        while !left.is_empty() {
            // (More than a stack of something may have been made at once.)
            let one = left.split(left.max_stack());
            let rest = self.inv.add(one);
            if !rest.is_empty() {
                self.fx.push(Fx::Spill(rest, false));
            }
        }
    }

    /// Check what a craft consumed and leave the remainders behind.
    fn finish_craft(&mut self, c: &Craft) -> Result<(), &'static str> {
        self.count_crafted(&c.made, c.total);
        let r = recipes();
        if c.auto {
            // Every repeat must be makeable from what was consumed.
            let used: Vec<&ItemStack> = c.consumed.iter().map(|(_, s)| s).collect();
            let ings: Vec<recipe::Ing> = match &r.get(c.recipe).kind {
                recipe::Kind::Shaped { cells, .. } => cells.iter().flatten().cloned().collect(),
                recipe::Kind::Shapeless { ings, .. } => ings.to_vec(),
                _ => return Err("cannot auto-craft that recipe"),
            };
            if !recipe::covers(&ings, c.times as u32, &used) {
                return Err("consumed items do not make the recipe");
            }
            self.fx.push(Fx::Crafted(c.recipe, c.consumed.iter().map(|(_, s)| s.clone()).collect(), c.made.clone(), c.times));
            // Remainders (milk buckets for a cake) go to the inventory.
            for (_, s) in &c.consumed {
                if let Some(rem) = r.left_of(s) {
                    for _ in 0..s.count {
                        let left = self.inv.add(rem.clone());
                        if !left.is_empty() {
                            self.fx.push(Fx::Spill(left, false));
                        }
                    }
                }
            }
            return Ok(());
        }
        // A grid craft: every filled grid slot gives exactly `times` items.
        for (k, &a) in c.grid.iter().enumerate() {
            let used: u32 = c.consumed.iter().filter(|(at, _)| *at == a).map(|(_, s)| s.count as u32).sum();
            let want = if c.items[k].is_empty() { 0 } else { c.times as u32 };
            if used != want {
                return Err("consumed items do not match the grid");
            }
        }
        self.fx.push(Fx::Crafted(c.recipe, c.items.clone(), c.made.clone(), c.times));
        let rem = r.remaining(c.recipe, &c.items);
        for (k, &a) in c.grid.iter().enumerate() {
            let rm = &rem[k];
            if rm.is_empty() {
                continue;
            }
            let total = rm.with_count((rm.count as u32 * c.times as u32).min(64) as u8);
            let cur = self.at(a).clone();
            if cur.is_empty() {
                self.put(a, total);
            } else {
                let left = self.inv.add(total);
                if !left.is_empty() {
                    self.fx.push(Fx::Spill(left, false));
                }
            }
        }
        Ok(())
    }
}

struct Craft {
    recipe: u16,
    times: u8,
    auto: bool,
    grid: Vec<At>,
    items: Vec<ItemStack>,
    consumed: Vec<(At, ItemStack)>,
    /// What comes out (up to 255 of them), and how many in all.
    made: ItemStack,
    total: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;
    use inventory::mode;

    fn stack(name: &str, n: u8) -> ItemStack {
        ItemStack::new(item_id(name).unwrap(), n)
    }

    /// How many of an item the screen counted as crafted since the last look.
    fn counted(v: &mut View, name: &str) -> i32 {
        let want = crate::game::stats::Stat::item(crate::game::stats::CRAFTED, item_id(name).unwrap());
        v.fx.drain(..).map(|f| if let Fx::Stat(s, n) = f { if s == want { n } else { 0 } } else { 0 }).sum()
    }

    /// No way of a Bedrock request around a slot that keeps its items.
    #[test]
    fn requests_take_nothing_from_a_locked_slot() {
        let mut inv = Inventory::default();
        let mut cont = vec![ItemStack::EMPTY; 27];
        cont[0] = stack("diamond", 5);
        let mut menu = Menu::storage(MenuKind::Chest(3), 1, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        menu.slots[0].rule = Rule::Preview;
        let mut bound = stack("iron_helmet", 1);
        let mut curse = crate::nbt::Compound::new();
        curse.insert("minecraft:binding_curse", crate::nbt::Tag::Int(1));
        bound.set_component("enchantments", crate::nbt::Tag::Compound(curse));
        inv.set(inventory::HEAD, bound);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
        for from in [ReqSlot::Menu(0), ReqSlot::Slot(inventory::HEAD as u8)] {
            let count = v.req_get(from, &ItemStack::EMPTY).count;
            let to = ReqSlot::Slot(9);
            for a in [StackAction::Move { count, from, to }, StackAction::Drop { count, from }, StackAction::Swap { a: from, b: to }, StackAction::Swap { a: to, b: from }] {
                assert!(v.apply_request(&[a.clone()]).is_err(), "{a:?}");
            }
        }
        assert!(v.inv.slots[9].is_empty());
        // A swap out of a furnace's result hands out the experience too.
        let mut cont = vec![ItemStack::EMPTY, ItemStack::EMPTY, stack("iron_ingot", 3)];
        let mut menu = Menu::storage(MenuKind::Furnace, 1, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
        v.apply_request(&[StackAction::Swap { a: ReqSlot::Menu(2), b: ReqSlot::Slot(9) }]).unwrap();
        assert!(v.fx.iter().any(|f| matches!(f, Fx::FurnaceOutput)));
        assert_eq!(counted(&mut v, "iron_ingot"), 3);
    }

    /// Whatever a Bedrock client asks for, right or wrong: nothing is made and nothing is lost.
    #[test]
    fn random_requests_neither_make_nor_lose_items() {
        fn count(sum: &mut std::collections::BTreeMap<u16, i32>, s: &ItemStack, sign: i32) {
            if s.is_empty() {
                return;
            }
            *sum.entry(s.id).or_default() += sign * s.count as i32;
            for inside in bundle::Contents::open(s, None).map(|c| c.items).unwrap_or_default() {
                count(sum, &inside, sign);
            }
        }
        fn all(v: &View, drops: &Drops) -> std::collections::BTreeMap<u16, i32> {
            let mut sum = Default::default();
            v.inv.slots.iter().chain([&v.inv.cursor]).chain(v.cont.iter()).chain(v.menu.own.iter()).chain(drops).for_each(|s| count(&mut sum, s, 1));
            v.fx.iter().for_each(|f| if let Fx::Spill(s, _) = f { count(&mut sum, s, 1) });
            sum
        }
        let mut rng = crate::game::enchant::JavaRandom::new(5);
        let mut n = |k: usize| rng.next_int(k as i32) as usize;
        let things = ["dirt", "bundle", "iron_helmet", "potion", "coal", "bucket", "blaze_powder", "ender_pearl", "glass_bottle", "shulker_box", "raw_iron"];
        let mut done = 0;
        for kind in [MenuKind::Chest(3), MenuKind::Furnace, MenuKind::BrewingStand, MenuKind::Hopper, MenuKind::ShulkerBox, MenuKind::Dispenser] {
            for _ in 0..60 {
                let mut cont = vec![ItemStack::EMPTY; kind.own_count()];
                let mut inv = Inventory::default();
                for i in 0..kind.own_count() + 41 {
                    if n(3) > 0 {
                        let s = ItemStack::new(item_id(things[n(things.len())]).unwrap(), 1);
                        let most = s.max_stack() as usize;
                        let s = s.with_count(1 + n(most) as u8);
                        if i < 41 { inv.set(i, s) } else { cont[i - 41] = s }
                    }
                }
                let own = kind.own_count();
                let mut menu = Menu::storage(kind, 1, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
                let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
                let slot = |n: &mut dyn FnMut(usize) -> usize| match n(8) {
                    0 => ReqSlot::Cursor,
                    1 => ReqSlot::Created,
                    2..=4 => ReqSlot::Menu(n(own) as u8),
                    _ => ReqSlot::Slot(n(46) as u8),
                };
                for _ in 0..200 {
                    let actions: Vec<StackAction> = (0..1 + n(4))
                        .map(|_| {
                            let (a, b, c) = (slot(&mut n), slot(&mut n), [0, 1, 1, 2, 16, 64, 200][n(7)]);
                            match n(8) {
                                0..=2 => StackAction::Move { count: c, from: a, to: b },
                                3 => StackAction::Swap { a, b },
                                4 => StackAction::Drop { count: c, from: a },
                                5 | 6 => StackAction::BundleIn { count: c, from: a, bundle: b },
                                _ => StackAction::BundleOut { count: c, bundle: a, slot: n(3) as u8, to: b },
                            }
                        })
                        .collect();
                    let before = all(&v, &Drops::new());
                    let drops = match v.apply_request(&actions) {
                        Ok((_, drops)) => {
                            done += 1;
                            drops
                        }
                        Err(_) => Drops::new(),
                    };
                    assert_eq!(before, all(&v, &drops), "{actions:?}");
                }
            }
        }
        assert!(done > 1000, "only {done} were taken");
    }

    #[test]
    fn every_way_out_of_a_result_counts_as_crafted() {
        let mut inv = Inventory::default();
        let mut cont = vec![ItemStack::EMPTY; 3];
        let mut menu = Menu::storage(MenuKind::Furnace, 1, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
        let iron = stack("iron_ingot", 7);
        // Shift-clicked, by half, by the drop key: counted. By a number key: not from a furnace.
        v.set(2, iron.clone());
        v.click(2, 0, mode::QUICK_MOVE);
        assert_eq!(counted(&mut v, "iron_ingot"), 7);
        v.set(2, iron.clone());
        v.click(2, 1, mode::PICKUP);
        assert_eq!(counted(&mut v, "iron_ingot"), 4);
        v.set_carried(ItemStack::EMPTY);
        v.set(2, iron.clone());
        v.click(2, 0, mode::THROW);
        assert_eq!(counted(&mut v, "iron_ingot"), 1);
        v.set(2, iron);
        v.click(2, 0, mode::SWAP);
        assert_eq!(counted(&mut v, "iron_ingot"), 0);
    }

    #[test]
    fn storage_screens() {
        // A double chest: 54 container slots, then the player's 36.
        let mut inv = Inventory::default();
        let mut cont = vec![ItemStack::EMPTY; 54];
        let mut menu = Menu::storage(MenuKind::Chest(6), 1, [0, 0, 0], vec![Store::Block([0, 0, 0]), Store::Block([1, 0, 0])]);
        assert_eq!(menu.slots.len(), 90);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
        v.inv.set(0, stack("cobblestone", 64));
        v.inv.set(1, stack("cobblestone", 10));
        // Shift-click from the hotbar (screen slot 54 + 27) fills the chest from its start.
        v.click(81, 0, mode::QUICK_MOVE);
        assert_eq!((v.cont[0].count, v.inv.slots[0].count), (64, 0));
        v.click(82, 0, mode::QUICK_MOVE);
        assert_eq!((v.cont[0].count, v.cont[1].count), (64, 10));
        // Shift-click from the chest goes to the inventory from its end (the hotbar's last slot).
        v.click(1, 0, mode::QUICK_MOVE);
        assert_eq!((v.cont[1].count, v.inv.slots[8].count), (0, 10));
        // Pick up and put down inside the chest.
        v.click(0, 0, mode::PICKUP);
        v.click(53, 0, mode::PICKUP);
        assert_eq!((v.cont[0].count, v.cont[53].count), (0, 64));

        // A shulker box refuses another shulker box.
        let mut inv = Inventory::default();
        let mut cont = vec![ItemStack::EMPTY; 27];
        let mut menu = Menu::storage(MenuKind::ShulkerBox, 2, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, false);
        v.inv.set(0, stack("red_shulker_box", 1));
        v.inv.set(1, stack("dirt", 1));
        v.click(54, 0, mode::QUICK_MOVE);
        v.click(55, 0, mode::QUICK_MOVE);
        assert!(v.cont[0].id == item_id("dirt").unwrap() && v.cont[1].is_empty());
        v.click(54, 0, mode::PICKUP);
        v.click(5, 0, mode::PICKUP);
        assert!(v.cont[5].is_empty() && !v.inv.cursor.is_empty());

        // A hopper: 5 slots.
        let menu = Menu::storage(MenuKind::Hopper, 3, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        assert_eq!((menu.slots.len(), MenuKind::Hopper.java_type()), (41, Some(17)));
    }

    #[test]
    fn inventory_clicks() {
        let mut inv = Inventory::default();
        let mut menu = Menu::inventory();
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        assert!(v.inv.add(stack("dirt", 70)).is_empty());
        assert_eq!((v.inv.slots[0].count, v.inv.slots[1].count), (64, 6));
        // Right-click picks up half (rounded up), left-click on an empty slot puts it down.
        v.click(36, 1, mode::PICKUP);
        assert_eq!((v.inv.cursor.count, v.inv.slots[0].count), (32, 32));
        v.click(20, 0, mode::PICKUP);
        assert_eq!((v.inv.cursor.count, v.inv.slots[20].count), (0, 32));
        // Shift-click from the main inventory goes to the hotbar, merging first.
        v.click(20, 0, mode::QUICK_MOVE);
        assert_eq!((v.inv.slots[20].count, v.inv.slots[0].count, v.inv.slots[1].count), (0, 64, 6));
        // Armor only fits its slot; shift-click equips it.
        assert!(v.inv.add(stack("iron_helmet", 1)).is_empty());
        let h = (0..36).find(|&i| v.inv.slots[i].id == item_id("iron_helmet").unwrap()).unwrap();
        v.click(inventory::to_java(h), 0, mode::QUICK_MOVE);
        assert_eq!(v.inv.slots[HEAD].id, item_id("iron_helmet").unwrap());
        // Dirt cannot be worn.
        v.click(36, 0, mode::PICKUP);
        v.click(8, 0, mode::PICKUP);
        assert!(v.inv.slots[FEET].is_empty());
        // Drag 64 dirt left across 3 empty slots: 21 each, 1 left on the cursor.
        for (s, b) in [(-999, 0), (30, 1), (31, 1), (32, 1), (-999, 2)] {
            v.click(s, b, mode::QUICK_CRAFT);
        }
        assert_eq!((v.inv.slots[30].count, v.inv.slots[31].count, v.inv.slots[32].count, v.inv.cursor.count), (21, 21, 21, 1));
        // Q on a slot throws one (only with nothing on the cursor).
        v.click(33, 0, mode::PICKUP);
        let d = v.click(30, 0, mode::THROW);
        assert_eq!((d.len(), d[0].count, v.inv.slots[30].count), (1, 1, 20));
        // Closing returns the cursor to the inventory.
        assert!(v.close(false).is_empty());
        assert!(v.inv.cursor.is_empty());
    }

    /// Taking an ingredient back takes the result away with it, or shows another recipe's.
    #[test]
    fn taking_from_the_grid_changes_the_result() {
        let mut inv = Inventory::default();
        let mut table = Menu::crafting(1, [0, 0, 0]);
        let mut v = View::new(&mut inv, &mut [], &mut table, false);
        v.inv.set_cursor(stack("oak_log", 1));
        v.click(1, 0, mode::PICKUP);
        assert_eq!(v.menu.own[9], stack("oak_planks", 4));
        v.click(1, 0, mode::PICKUP);
        assert_eq!((v.inv.cursor.clone(), v.menu.own[9].clone()), (stack("oak_log", 1), ItemStack::EMPTY));
        v.click(1, 0, mode::PICKUP);
        // Swapped onto the hotbar, and thrown out of the grid.
        v.click(1, 3, mode::SWAP);
        assert_eq!((v.inv.slots[3].clone(), v.menu.own[9].clone()), (stack("oak_log", 1), ItemStack::EMPTY));
        v.click(1, 3, mode::SWAP);
        assert_eq!(v.menu.own[9], stack("oak_planks", 4));
        assert_eq!(v.click(1, 0, mode::THROW).len(), 1);
        assert!(v.menu.own[9].is_empty());
        // Two hay blocks make nothing, one alone wheat.
        v.inv.set_cursor(stack("hay_block", 2));
        v.click(2, 1, mode::PICKUP);
        v.click(9, 1, mode::PICKUP);
        assert!(v.menu.own[9].is_empty());
        v.click(9, 0, mode::PICKUP);
        assert_eq!(v.menu.own[9], stack("wheat", 9));
    }

    /// A drag that ends up over one slot only is a click on it.
    #[test]
    fn drags_over_one_slot() {
        let mut inv = Inventory::default();
        let mut cont = vec![ItemStack::EMPTY; 27];
        let mut menu = Menu::storage(MenuKind::Chest(3), 1, [0, 0, 0], vec![Store::Block([0, 0, 0])]);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, true);
        v.inv.set(6, stack("oak_log", 44));
        v.inv.set_cursor(stack("diamond_sword", 1));
        for (s, b) in [(-999, 0), (60, 1), (23, 1), (-999, 2)] {
            v.click(s, b, mode::QUICK_CRAFT);
        }
        assert_eq!((v.cont[23].clone(), v.inv.cursor.clone()), (stack("diamond_sword", 1), ItemStack::EMPTY));
        // Air has no count (`/item replace .. with air`): there is room for a sword.
        let mut nbt = crate::nbt::Compound::new();
        nbt.insert("id", crate::nbt::Tag::String("minecraft:air".into()));
        for air in [ItemStack::with_patch(0, 1, None), ItemStack::from_nbt(&nbt), ItemStack::EMPTY.with_count(1)] {
            assert_eq!(air, ItemStack::EMPTY);
        }
    }

    /// While trading, a double click gathers nothing (`MerchantMenu.canTakeItemForPickAll`).
    #[test]
    fn double_clicks_while_trading() {
        for (kind, gathered) in [(MenuKind::Merchant, 1), (MenuKind::Anvil, 6)] {
            let mut inv = Inventory::default();
            let mut menu = Menu::work_screen(kind, 1, [0, 0, 0]);
            let mut v = View::new(&mut inv, &mut [], &mut menu, false);
            v.inv.set(20, stack("emerald", 5));
            v.inv.set_cursor(stack("emerald", 1));
            v.click(3 + 27, 0, mode::PICKUP_ALL);
            assert_eq!(v.inv.cursor.count, gathered, "{kind:?}");
        }
    }

    /// A loom shows pattern 0 until something happens in it: even a click that moves nothing.
    #[test]
    fn loom_number() {
        let mut inv = Inventory::default();
        let mut menu = Menu::work_screen(MenuKind::Loom, 1, [0, 0, 0]);
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        v.click(3, 0, mode::PICKUP);
        assert_eq!(work::data(v.menu).unwrap().0[0], 0);
        v.click(2, 0, mode::PICKUP);
        assert_eq!(work::data(v.menu).unwrap().0[0], -1);
    }

    #[test]
    fn crafting_in_the_inventory_and_at_a_table() {
        let mut inv = Inventory::default();
        let mut menu = Menu::inventory();
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        v.inv.add(stack("oak_log", 3));
        // Put the logs in the 2×2 grid: four planks appear in the result.
        v.click(36, 0, mode::PICKUP);
        v.click(1, 0, mode::PICKUP);
        assert_eq!(v.inv.slots[RESULT], stack("oak_planks", 4));
        // Shift-clicking the result crafts all three logs.
        v.click(0, 0, mode::QUICK_MOVE);
        let planks: u32 = v.inv.slots[..MAIN_END].iter().filter(|s| s.id == item_id("oak_planks").unwrap()).map(|s| s.count as u32).sum();
        assert_eq!(planks, 12);
        assert!(v.inv.slots[CRAFT].is_empty() && v.inv.slots[RESULT].is_empty());
        // A crafting table: sticks from two planks, taking the result by clicking.
        let mut table = Menu::crafting(1, [0, 0, 0]);
        let mut v = View::new(&mut inv, &mut [], &mut table, false);
        let p = (0..36).find(|&i| v.inv.slots[i].id == item_id("oak_planks").unwrap()).unwrap();
        let js = v.menu.slot_of_inv(p).unwrap() as i16;
        v.click(js, 0, mode::PICKUP); // pick up the planks
        v.click(2, 1, mode::PICKUP); // one into the top middle
        v.click(5, 1, mode::PICKUP); // one below it
        assert_eq!(v.menu.own[9], stack("stick", 4));
        v.click(js, 0, mode::PICKUP); // put the rest back
        v.click(0, 0, mode::PICKUP); // take the sticks
        assert_eq!(v.inv.cursor, stack("stick", 4));
        assert!(v.menu.own[1].is_empty() && v.menu.own[4].is_empty() && v.menu.own[9].is_empty());
        // Closing hands back whatever is left in the grid.
        v.click(-999, 0, mode::PICKUP);
        v.click(js, 1, mode::PICKUP);
        v.click(7, 0, mode::PICKUP);
        assert!(v.close(false).is_empty());
        assert!(v.menu.own.iter().all(|s| s.is_empty()));
    }

    #[test]
    fn limited_crafting_makes_known_recipes_only() {
        let (mut inv, mut menu) = (Inventory::default(), Menu::inventory());
        let planks = recipes().by_key["minecraft:oak_planks"];
        let mut known = std::collections::HashSet::new();
        let ask = [
            StackAction::Craft { recipe: Some(planks), times: 1, auto: false },
            StackAction::Consume { count: 1, from: ReqSlot::Slot(CRAFT as u8) },
            StackAction::Move { count: 4, from: ReqSlot::Created, to: ReqSlot::Slot(5) },
        ];
        for learned in [false, true] {
            if learned {
                known.insert(planks);
            }
            let mut v = View::new(&mut inv, &mut [], &mut menu, false);
            v.only = Some(&known);
            v.inv.slots[CRAFT] = stack("oak_log", 1);
            v.update_result();
            let result = v.menu.grid().unwrap().2;
            assert_eq!(v.at(result).is_empty(), !learned);
            assert_eq!(v.apply_request(&ask).is_ok(), learned);
        }
        assert_eq!(inv.slots[5], stack("oak_planks", 4));
    }

    /// A game that asks for more than the open grid can hold gets nothing.
    #[test]
    fn a_recipe_from_the_book_has_to_fit_the_grid() {
        let (mut inv, mut menu) = (Inventory::default(), Menu::inventory());
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        v.inv.add(stack("cobblestone", 16));
        let ask = |key: &str, n: u8| {
            [
                StackAction::Craft { recipe: Some(recipes().by_key[key]), times: 1, auto: true },
                StackAction::Consume { count: n, from: ReqSlot::Slot(0) },
                StackAction::Move { count: 1, from: ReqSlot::Created, to: ReqSlot::Slot(5) },
            ]
        };
        assert!(v.apply_request(&ask("minecraft:furnace", 8)).is_err());
        assert_eq!(v.inv.slots[0].count, 16);
        // A lever is only one wide, but its two items are what fits.
        v.inv.slots[1] = stack("stick", 1);
        let mut lever = ask("minecraft:lever", 1).to_vec();
        lever.insert(2, StackAction::Consume { count: 1, from: ReqSlot::Slot(1) });
        assert!(v.apply_request(&lever).is_ok());
        assert_eq!(v.inv.slots[5], stack("lever", 1));
    }

    /// As Mojang's server does it: one tap in the recipe book makes nine stacks of nuggets.
    #[test]
    fn one_request_can_make_many_stacks() {
        let (mut inv, mut menu) = (Inventory::default(), Menu::inventory());
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        v.inv.add(stack("gold_ingot", 64));
        let ask = |times: u8, used: u8, stacks: u8| {
            let mut a = vec![StackAction::Craft { recipe: Some(recipes().by_key["minecraft:gold_nugget"]), times, auto: true }, StackAction::Consume { count: used, from: ReqSlot::Slot(0) }];
            a.extend((0..stacks).map(|i| StackAction::Move { count: 64, from: ReqSlot::Created, to: ReqSlot::Slot(9 + i) }));
            a
        };
        assert!(v.apply_request(&ask(64, 64, 10)).is_err(), "more than were made");
        assert!(v.apply_request(&ask(64, 63, 9)).is_err(), "made of too little");
        assert_eq!(v.inv.slots[0].count, 64);
        assert!(v.apply_request(&ask(64, 64, 9)).is_ok());
        assert!(v.inv.slots[0].is_empty() && (9..18).all(|i| v.inv.slots[i] == stack("gold_nugget", 64)));
        assert!(v.fx.iter().any(|f| matches!(f, Fx::Stat(_, 576))));
    }

    #[test]
    fn ingredients_are_shared_out() {
        use recipe::{Ing, covers};
        let id = |n: &str| item_id(n).unwrap();
        let any = |names: &[&str]| {
            Ing::new(names.iter().map(|n| id(n)).collect(), Vec::new())
        };
        let (a, b, both) = (any(&["dirt"]), any(&["sand"]), any(&["dirt", "sand"]));
        let (dirt, sand) = (|n| stack("dirt", n), |n| stack("sand", n));
        // The first dirt takes the place that would do for sand too, and has to give it up.
        assert!(covers(&[both.clone(), a.clone()], 64, &[&dirt(64), &sand(64)]));
        assert!(covers(&[both.clone(), both.clone(), b.clone()], 20, &[&dirt(30), &sand(10), &dirt(5), &sand(15)]));
        assert!(!covers(&[both.clone(), b.clone()], 20, &[&dirt(21), &sand(19)]));
        assert!(!covers(&[both, a], 2, &[&dirt(3)]) && !covers(&[b], 2, &[&dirt(2)]));
        let ingots = stack("iron_ingot", 64);
        assert!(covers(&vec![any(&["iron_ingot"]); 9], 64, &[&ingots; 9]));
    }

    #[test]
    fn bedrock_crafting_request() {
        let mut inv = Inventory::default();
        let mut menu = Menu::inventory();
        let mut v = View::new(&mut inv, &mut [], &mut menu, false);
        v.inv.add(stack("oak_log", 2));
        let planks = recipes().by_key["minecraft:oak_planks"];
        // Log into the grid, craft twice: consume 2, get 8 planks into slot 5.
        let r = v.apply_request(&[StackAction::Move { count: 2, from: ReqSlot::Slot(0), to: ReqSlot::Slot(CRAFT as u8) }]);
        assert!(r.is_ok());
        let r = v.apply_request(&[
            StackAction::Craft { recipe: Some(planks), times: 2, auto: false },
            StackAction::Consume { count: 2, from: ReqSlot::Slot(CRAFT as u8) },
            StackAction::Move { count: 8, from: ReqSlot::Created, to: ReqSlot::Slot(5) },
        ]);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(v.inv.slots[5], stack("oak_planks", 8));
        // Asking for more crafts than the grid holds is refused and changes nothing.
        v.inv.slots[CRAFT] = stack("oak_log", 1);
        let r = v.apply_request(&[
            StackAction::Craft { recipe: Some(planks), times: 2, auto: false },
            StackAction::Consume { count: 1, from: ReqSlot::Slot(CRAFT as u8) },
            StackAction::Move { count: 8, from: ReqSlot::Created, to: ReqSlot::Slot(6) },
        ]);
        assert!(r.is_err());
        assert_eq!(v.inv.slots[CRAFT].count, 1);
        assert!(v.inv.slots[6].is_empty());
        // Without a recipe the grid says what is made: two worn swords are one better one.
        let worn = |damage: u16| {
            let mut s = stack("iron_sword", 1);
            s.set_damage(damage);
            s
        };
        let mend = |v: &mut View| {
            v.apply_request(&[
                StackAction::Craft { recipe: None, times: 1, auto: false },
                StackAction::Consume { count: 1, from: ReqSlot::Slot(CRAFT as u8) },
                StackAction::Consume { count: 1, from: ReqSlot::Slot(CRAFT as u8 + 1) },
                StackAction::Move { count: 1, from: ReqSlot::Created, to: ReqSlot::Slot(7) },
            ])
        };
        (v.inv.slots[CRAFT], v.inv.slots[CRAFT + 1]) = (worn(200), worn(200));
        assert!(mend(&mut v).is_ok());
        // 50 + 50 left, and a twentieth of 250.
        assert_eq!(v.inv.slots[7].damage(), 138);
        (v.inv.slots[CRAFT], v.inv.slots[CRAFT + 1]) = (worn(200), stack("dirt", 1));
        assert!(mend(&mut v).is_err(), "a sword and dirt make nothing");
    }
}
