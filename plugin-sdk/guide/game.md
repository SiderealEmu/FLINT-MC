# Changing the game itself

*A chapter of the [guide to Flint's plugins](../README.md).*

## Loot

A plugin can change what the game's loot tables give: what mobs drop, what blocks drop,
what chests hold, fishing, archaeology and the rest. The changes go into `content` too:

```rust
Content::new()
    // Any chest may hold a few rubies (each chest rolls once, with a chance of 3 in 10).
    .loot(LootChange::table("minecraft:chests/*").add(LootPool::new().item("gems:ruby", 1..=3, 1).chance(0.3)))
    // Buried treasure always holds a block of ruby, on top of what it held before.
    .loot(LootChange::table("minecraft:chests/buried_treasure").add(LootPool::new().item("gems:ruby_block", 1..=1, 1)))
    // Zombies drop rubies instead of rotten flesh, half the time, when a player kills them.
    .loot(
        LootChange::table("minecraft:entities/zombie")
            .remove(&["minecraft:rotten_flesh"])
            .add(LootPool::new().item("gems:ruby", 1..=2, 1).chance(0.5).killed_by_player()),
    )
```

- A change names one table (`minecraft:entities/zombie`, `minecraft:blocks/stone`,
  `minecraft:gameplay/fishing/treasure`) or every table in a folder
  (`minecraft:chests/*`, which takes the folders inside it too).
- Its edits are done in order: `clear()` takes everything out, `remove(&[...])` takes
  out the entries for those items (wherever they are in the table), `add(pool)` adds a
  pool. A pool rolls `rolls(min, max)` times (once if not said) and picks an entry by
  weight each time; `chance` and `killed_by_player` decide whether it rolls at all.
- For what `LootPool` cannot say (enchanted items, conditions on tools or the weather,
  bonus from Fortune or Looting), `add_json` takes a pool written the way data packs write
  one, `{"rolls": 1, "entries": [...]}`. Its items may be plugin items too.
- Items are vanilla items or plugin items (this plugin's or another's), up to their stack
  size. A data pack's tables are changed the same way, and so are the tables a
  `/reload` brings. When several plugins change the same table, they take turns in the
  order of their ids.
- A change that breaks a rule is left out with an error in the log; a table the game does
  not have gets a warning (a data pack may add it).
- Checked with scripted clients of both editions (`/loot` from a chest table and from a
  zombie on Java, `/loot` on Bedrock); not yet in a real game.

### What is in a chest this time

A chest that came with a loot table is empty until somebody looks into it: then the game rolls the
table, once. `on_loot` hears of that moment, with who opened it (nobody, if it is broken or a
hopper reaches in), and may put something else there:

<!-- code: self.birthdays: HashSet<String> -->
```rust
fn on_loot(&mut self, table: String, at: Location, player: Option<Player>, mut items: Vec<ItemStack>) -> LootOutcome {
    let Some(player) = player else { return LootOutcome::Allow };
    if table.starts_with("minecraft:chests/") && self.birthdays.contains(&player.uuid) {
        items.push(ItemStack::new("minecraft:cake", 1));
        return LootOutcome::Change(items);
    }
    LootOutcome::Allow
}
```

It is there for carts, barrels, pots and whatever else holds loot too, in the land and in what a
plugin builds. The example [`treasure`](../examples/treasure/src/lib.rs) goes further: everybody finds
loot of their own in such a chest, however many were there before.

## What is left behind

A loot table says what drops everywhere and always. A plugin that has to know who dug, or
where, decides on the spot:

```rust
fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, block: String, mut drops: Drops) -> DropsOutcome {
    // Iron ore comes out smelted. (Under the wrong tool `drops.items` is empty.)
    if player.is_some() && block == "minecraft:iron_ore" && !drops.items.is_empty() {
        drops.items = vec![ItemStack::new("minecraft:iron_ingot", drops.items.iter().map(|i| i.count).sum())];
        drops.experience += 1;
        return DropsOutcome::Change(drops);
    }
    DropsOutcome::Allow
}
```

- `drops` is what would fall now: tool, Fortune, Silk Touch and Looting are counted, and
  so are the changes to loot tables. When several plugins change it, each sees what the one
  before made of it.
- **`on_block_drops`** comes for blocks that players break, and for those that go by
  themselves: blown up, washed away, pushed off by a piston, with nothing to stand on any
  more (`player` is `None` then). For a player in survival mode it comes even when nothing
  would drop, so that glass can drop itself. Creative players' blocks drop nothing, and nobody
  asks. What was in a chest or a machine falls out by itself and is not told, and the game rule
  `block_drops` has the last word.
- **`on_entity_drops`** comes for mobs, with all they drop: their loot, what they wore and
  carried, and their experience. Add to it to have a mob drop something it never did. It does
  not come for one that leaves nothing at all.
- **`on_player_drops`** comes when a player dies, before `on_death`. `drops.items` is what is
  about to fall, `drops.keep` what they will have as they come back. Move something from the
  one to the other and it is back in the slot it was in; what is in neither is gone.
  `drops.keep_if(|item| ...)` does the moving. `keep_levels` lets them keep their levels, and
  `experience` is what falls. Where the game rule `keep_inventory` is on, all is in `keep`
  already.

```rust
fn on_player_drops(&mut self, _player: Player, drops: PlayerDrops) -> PlayerDropsOutcome {
    PlayerDropsOutcome::Change(drops.keep_if(|item| item.lore.iter().any(|line| line == "§7Soulbound")))
}
```

- An item you hand back as you were told it is the same item, with all that a plugin is not
  shown (a map's number, a banner's pattern). One with another name, line or enchantment is
  made anew from what you wrote.
- The [`graves`](../examples/graves/src/lib.rs) example uses all of these: gravestones that hold
  what a dead player had, items bound to their owner, and ground where no tree grows.
- Checked with scripted clients of both editions; not yet in a real game.

## The game's own screens

Chests, crafting tables, anvils and the inventory itself stay the game's, and a plugin has a
say in them. Two examples from [`locks`](../examples/locks/src/lib.rs):

<!-- code: impl Shown { fn owner(&self, chest: BlockPos) -> Option<String> { any() } } -->
```rust
// Others may leave something in a locked chest, but not take anything out of it.
fn on_move_items(&mut self, player: Player, _screen: String, block: Option<BlockPos>, _entity: Option<i32>, changes: Vec<SlotChange>, _dropped: Vec<ItemStack>) -> Outcome {
    let theirs = block.is_none_or(|b| self.owner(b) == Some(player.uuid));
    Outcome::allow_if(theirs || !changes.iter().any(SlotChange::takes_out))
}

// Swords say who made them.
fn on_prepare_result(&mut self, player: Player, _screen: String, _block: Option<BlockPos>, _inputs: Vec<Option<ItemStack>>, made: Made) -> MadeOutcome {
    if !made.item.id.ends_with("_sword") {
        return MadeOutcome::Allow;
    }
    let mut item = made.item;
    item.lore.push(format!("§7Made by {}", player.name));
    MadeOutcome::Change(Made::new(item).for_levels(made.levels))
}
```

- **`on_move_items`** comes before anything moves, however they do it: a click, a drag over
  several slots, a double click that gathers a stack, a number key, the recipe book, the button
  of an enchanting table. `changes` has every slot that will hold something else, with what is in
  it now (`before`) and what will be (`after`): `ScreenSlot::Inventory` is the player's own slot,
  numbered as in `inventory`, `ScreenSlot::Screen` one of the chest or the work block, and
  `ScreenSlot::Cursor` what hangs on the mouse pointer. `dropped` is what they throw out of the
  screen. `takes_out()` and `puts_in()` say which way things go in a slot of the screen.
- `screen`, `block` and `entity` are as in `on_open_container`; the inventory is
  `minecraft:inventory`, and what is in its small grid is `Screen(0)` to `Screen(3)`. In creative
  mode, what a player takes out of nowhere is told too. A plugin's own item menus and trade
  screens have events of their own, and do not come here.
- `cursor_item` tells at any time what hangs on the pointer, and `set_cursor_item` hangs something else there.
- Cancel it and the player's screen is put right: for them the items jump back. The event comes
  for every click that moves something, so be quick, and look at `block` first.
- **`on_prepare_result`** comes when the game has something to make of what lies in a crafting
  grid (also the small one), an anvil, a smithing table, a grindstone, a stonecutter, a loom or
  a cartography table. `inputs` are the slots, `made.item` is the result and `made.levels` what an
  anvil takes for it. Change either, or cancel it and nothing comes out. When several plugins
  change it, each sees what the one before made of it.
- It is asked once for what lies there, not for each piece that is taken: how many of a thing
  lie in a slot does not matter. An anvil takes one level at least.
- It cannot make something of what the game makes nothing of: that is what
  [recipes](items.md#recipes) are for.
- A Bedrock player's game works out the result by itself, and the screen shows that one until
  they take it: then they have yours. What you cancel, they cannot take.
- **`on_hopper_move`** has `from` and `to` as `DataHolder`s, the same that `server::get_data`
  takes: blocks, or entities for carts and for an item that lies on a hopper. A hopper that is
  kept from one thing tries the next it has, so this makes a filter too. It comes only when
  there is room for the item. What a plugin's own block may take and give at all is better said
  once, with `BlockHolds`.
- Checked with scripted clients of both editions; not yet in a real game.

## How many mobs there are, and the dragon

```rust
// Half as many monsters in the overworld, looked for as often as ever.
server::set_spawning(Dimension::Overworld, SpawnGroup::Monsters, Some(Spawning { most: 35, every: 1 }))?;
// No bats, and all as it was.
server::set_spawning(Dimension::Overworld, SpawnGroup::Bats, Some(Spawning { most: 0, every: 1 }))?;
server::set_spawning(Dimension::Overworld, SpawnGroup::Bats, None)?;

// The dragon comes back, as if players had put four crystals around the exit.
if server::dragon_fight(Dimension::TheEnd).is_some_and(|f| f.beaten && !f.returning) {
    server::respawn_dragon(Dimension::TheEnd)?;
}
```

- `most` counts for each player and what is around them: the game has 70 monsters, 10 animals, 15 bats, 20
  fish and 5 each of axolotls, squids and glow squids. More of them take more of the server.
- `every` is in ticks: 1 for all but animals, which the game looks for every 400. Farther apart, a place
  that was cleared stays empty for longer. 0 is never.
- It holds until the plugin stops, so set it in `on_enable`. Spawners, raids, patrols and phantoms have
  rules of their own; `on_entity_spawn` says no to single mobs.
- The dragon only comes back while somebody is near the middle of the End: the fight stands still without
  players. It takes about half a minute, and breaking one of the crystals calls it off.

The script [`dragon`](../js/examples/dragon.js) brings it back some time after it was beaten.

## What the game does by itself

Furnaces cook, enchanting tables offer, tools wear down, mobs turn into others. A plugin is asked
before any of it happens. From [`smithy`](../examples/smithy/src/lib.rs):

```rust
// A blast furnace makes two ingots of a raw one.
fn on_prepare_make(&mut self, _pos: BlockPos, block: String, _used: Vec<ItemStack>, mut made: Vec<ItemStack>) -> MachineOutcome {
    if !block.starts_with("minecraft:blast_furnace") {
        return MachineOutcome::Allow;
    }
    made.iter_mut().filter(|i| i.id.ends_with("_ingot")).for_each(|i| i.count *= 2);
    MachineOutcome::Change(made)
}

// An enchanting table takes sticks.
fn on_prepare_enchant(&mut self, _player: Player, _pos: Option<BlockPos>, item: ItemStack, _bookshelves: u32, _offers: Vec<EnchantOffer>) -> EnchantOutcome {
    if item.id != "minecraft:stick" || !item.enchantments.is_empty() {
        return EnchantOutcome::Allow;
    }
    EnchantOutcome::Change(vec![EnchantOffer::new(1, [("minecraft:knockback", 1)]), EnchantOffer::new(5, [("minecraft:knockback", 3)])])
}

// Nothing breaks: its last bit stays.
fn on_item_wear(&mut self, _player: Player, _item: ItemStack, amount: u32, left: u32) -> AmountOutcome {
    if amount < left { AmountOutcome::Allow } else { AmountOutcome::Change(left.saturating_sub(1)) }
}
```

- **`on_prepare_make`** comes from furnaces, smokers, blast furnaces, campfires, brewing stands and
  crafters, each time one is done. `used` is what goes into it and `made` what comes out: the
  bottles of a brewing stand in their order, a crafter's result before the buckets it leaves.
- What you put into `made` has to fit where the machine puts it. A furnace has one slot for it, so
  only the first item counts, and it waits while there is no room; a stand has its bottles, in the
  places they had. A campfire and a crafter throw out as many as you like.
- An empty list uses up what goes in and gives nothing. `Cancel` keeps it: a furnace or a campfire
  starts to cook the same again, a stand to brew, and a crafter clicks as it does for no recipe.
- **`on_prepare_enchant`** comes when an item is put into an enchanting table, and again when the
  number of bookshelves around it changes. `offers` are the three buttons from top to bottom, each with the
  level it asks for and all the enchantments it would give; `EnchantOffer::nothing()` is a button
  without an offer. The first enchantment is the one the button names to the player.
- The first button takes one level and one lapis lazuli, the second two, the third three, whatever level
  it asks for. An offer may have enchantments the item cannot have otherwise, and higher levels
  than the game gives. (An item of a plugin's own can be made to take enchantments by the game's
  rules: see [enchanting and repairing](items.md#enchanting-and-repairing).)
- **`on_item_wear`** comes after Unbreaking had its say, at the player's next tick: what wore down
  several times since the last one comes once, with the sum. `server::wear_item` does not ask.
- **`on_fuel`** comes when a machine takes the next piece of its fuel. `lasts` is in ticks, and an item takes
  200 in a furnace; in a brewing stand it is the number of potions it brews with that powder, 20.
  A machine that may not burn it asks again after five seconds.
- **`on_mend`**: the piece takes as many points as you say for the same experience. One that must not be
  mended leaves the experience to the player's other things with Mending, and then to the player.
- **`on_barter`** comes when a piglin has looked at the gold for its six seconds. Change the list and it throws
  that. `player` is who it throws to, if it sees somebody.
- **`on_split`** and **`on_hatch`** say how many slimes a slime leaves and how many chicks an egg. `on_hatch` comes
  for every egg that breaks, so `chicks` is mostly 0, and up to 16 can come out of any of them.
- **`on_transform`** does not come for slimes that split (`on_split`), nor for mobs a command changes. A
  villager who stays a villager was still killed by that zombie, and dies.
- **`BlockPos::portal_exit`** tells where a nether portal at that place would lead: the portal on
  the other side, or none if one would have to be built. (It loads land that exists there to look.)
- Checked with scripted clients of both editions; not yet in a real game.
