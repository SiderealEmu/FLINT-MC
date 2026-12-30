# Items

*A chapter of the [guide to Flint's plugins](../README.md).*

## Items of your own

A plugin can add items the game does not have. It says what they are once, in `content`,
and Flint builds what each edition needs and sends it to players while they join:

```rust
impl Plugin for Gems {
    fn content() -> Content {
        Content::new()
            .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
            .item(CustomItem::new("wand", "Magic Wand", include_bytes!("../assets/wand.png"))
                .max_stack(1)
                .handheld()
                .glint())
    }
    // ...
}
```

- **The id** is the plugin's id and the item's name: plugin `gems` and item `ruby` make
  `gems:ruby`. Use it wherever the API takes an item id (`give`, `take_item`,
  `drop_item`, `set_slot`, `ItemStack::new("gems:ruby", 3)`). In what a plugin brings (recipes,
  loot, drops, ore, what a plant grows on) and in what it asks the server for, the short name will
  do: `dirt` is `minecraft:dirt`, `#planks` is `#minecraft:planks`, and `ruby`, which the game does
  not have, the plugin's own. That goes for its blocks, mobs, sounds, particles, enchantments,
  recipes and biomes as well. Events always tell the whole id: `stack.id == "gems:ruby"`.
- **The picture** is a PNG file's bytes: square, 16x16 like the game's own items (up to
  512x512), or the name of [one of the game's](#the-games-own-pictures). Names use lowercase
  letters, digits and `_`.
- **Options:** `max_stack(n)` (64 unless you say otherwise), `handheld()` to hold it
  like a tool, `glint()` for the shimmer of an enchanted item.
- **What the item does** is up to the plugin. A plain item is inert: it stacks, drops,
  sits in chests and is saved with the world. Give it a use through the usual events,
  for example `on_interact` when a player uses it or `on_block_break` to drop it, or
  make it food, a tool, armour or something to hold in use (below).

How it reaches players, with nothing installed on their side:

- **Bedrock** players get real items of their own. Flint builds a resource pack and sends
  it over the game connection while the player joins, as a server with add-ons does. The
  items are also in the creative inventory, where every plugin has a category with its name:
  its blocks under Construction, its plants under Nature, everything else under Items, in the
  order the plugin declares them. The first one is the category's picture. The name is the
  one your `info` gives (`PluginInfo { name: "Unique Mobs".into(), ..info }`), or else made
  from the plugin's id.
- **Java** players are offered a resource pack while they join, as on any server with a
  pack. Flint builds it and serves it **on the game port itself**, so there is no web
  host to set up and no second port to open. A player who declines the pack still plays:
  the items then look like recovery compasses, with the right names.

Server owners have two settings for this in `flint.toml`:

```toml
[plugins]
require_pack = false   # true: players must accept the pack to play
java_pack_url = ""     # the pack's address for Java players, when the server is not
                       # reached directly (a proxy, a tunnel): host the file
                       # plugins/resource.packs/java.zip there
```

Good to know:

- Commands take the id: `/give @s gems:ruby 3`, `/clear @s gems:ruby`,
  `/execute if items entity @s container.* gems:ruby`. (A Java client marks an id it
  does not know in red while you type and offers no completion for it; the command
  works all the same.)
- In the world a plugin item is a vanilla recovery compass carrying the item's look, name
  and a mark, so saves stay readable by vanilla tools.
- `content` is asked once when the server starts, before `enable`, and the server is not
  there yet: calls to it do nothing. `/plugins reload` reloads a plugin's code but keeps
  the items the server started with, and says so when a plugin's items changed. Restart
  the server to apply new or changed items.
- An item that breaks a rule (a name with other characters, a picture that is not a
  square PNG, the same name twice) is left out with an error in the log, and the rest of
  the plugin still loads.
- Checked so far with scripted clients of both editions, which read the packs and the
  items as the games would, and seen in the real Java game. Not yet looked at in a real Bedrock game.

## The game's own pictures

Not everything needs a picture that you draw. Wherever `content` takes the bytes of a PNG, for an item, a block,
a model, an icon, a painting, the name of one of the game's own pictures can stand instead, as text:

```rust
fn content() -> Content {
    Content::new()
        .item(CustomItem::new("charged_shard", "Charged Shard", b"minecraft:item/amethyst_shard").glint())
        .block(CustomBlock::new("safe", "Safe", b"minecraft:block/netherite_block").front(b"minecraft:block/barrel_top"))
}
```

- **The name** is that of the file in Java's resource packs, without `textures/` and `.png`:
  `minecraft:block/oak_planks` is `assets/minecraft/textures/block/oak_planks.png`. There are
  `item/...`, `block/...`, `entity/...`, `painting/...`, `mob_effect/...`, `gui/...` and more, for players of
  both editions. An item's id does as well: `b"stick"` is what players see of a stick.
- In the other languages: `'minecraft:block/oak_planks'` in JavaScript and Python,
  `[]byte("minecraft:block/oak_planks")` in Go, `"minecraft:block/oak_planks".getBytes()` in Java,
  `"minecraft:block/oak_planks"u8.ToArray()` in C#.
- Neither Flint nor your plugin has these pictures in it. The server gets each from Mojang the first time that a
  plugin names it, keeps it in its cache folder, and puts it into the packs it sends. If Mojang cannot be reached at that
  first start, the picture is pink and black, as a missing one is in the game, and comes with the next start. The log
  says so, and also when the game has no picture of that name.
- It has to fit where it stands, like one of yours: an item's is square, a skin 64x64. Of one that moves (water, a sea lantern) you
  get the first picture, or all of them for a block that [moves](blocks.md#pictures-that-move).
- The script [`lamps`](../js/examples/lamps.js) is a whole plugin in one file that way.

## Food, tools, armour and shields

An item can be food, a tool or a weapon, an armour piece or a shield. It then works like the
vanilla item it is modelled on, with numbers of your own, and needs no events at all:

```rust
use flint_plugin::prelude::*;

Content::new()
    // Digs like an iron pickaxe (speed, what it gets drops from), but lasts 800 uses.
    .item(CustomItem::new("ruby_pickaxe", "Ruby Pickaxe", include_bytes!("../assets/ruby_pickaxe.png"))
        .tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron).durability(800)))
    // A diamond sword that hits for 9 (4.5 hearts).
    .item(CustomItem::new("ruby_sword", "Ruby Sword", include_bytes!("../assets/ruby_sword.png"))
        .tool(ToolSpec::new(ToolKind::Sword, ToolTier::Diamond).attack_damage(9.0)))
    // Worn on the head with 3 armour points; looks like an iron helmet when worn.
    .item(CustomItem::new("ruby_helmet", "Ruby Helmet", include_bytes!("../assets/ruby_helmet.png"))
        .armour(ArmourSpec::new(ArmourPiece::Helmet, ArmourLook::Iron).protection(3)))
    // A shield that covers a little less than vanilla's and lasts longer.
    .item(CustomItem::new("ruby_shield", "Ruby Shield", include_bytes!("../assets/ruby_shield.png"))
        .shield(ShieldSpec::new(include_bytes!("../assets/ruby_shield_worn.png")).durability(500).arc(150)))
    // Fills 6 hunger and 9.6 saturation in 24 ticks, even when full, and gives Speed.
    .item(CustomItem::new("candied_ruby", "Candied Ruby", include_bytes!("../assets/candied_ruby.png"))
        .food(FoodSpec::new(6, 9.6).eat_ticks(24).always_edible().effect(Effect::new("minecraft:speed", 10, 0), 1.0)))
```

- **Food** (`FoodSpec::new(nutrition, saturation)`): `eat_ticks(n)` (32 unless you say
  otherwise), `always_edible()`, `drink()` for the drinking look and sound, and
  `effect(effect, chance)` for effects it gives (up to 16).
- **Tools and weapons** (`ToolSpec::new(kind, tier)`): a pickaxe, axe, shovel, hoe or
  sword like vanilla's of that tier (wood, stone, copper, iron, gold, diamond,
  netherite): how fast it digs, which blocks it gets drops from, its durability, damage
  and attack speed. Change these with `durability(uses)`, `attack_damage(half hearts)`
  and `attack_speed(hits per second)`. A sword breaks nothing in creative mode. Tools
  are held like tools and stack to 1.
- **Armour** (`ArmourSpec::new(piece, look)`): a helmet, chestplate, leggings or boots
  with the numbers of vanilla's piece of that look (leather, chainmail, copper, iron,
  gold, diamond, netherite), and that look when worn. Change them with
  `protection(points)`, `toughness(t)`, `knockback_resistance(r)` and
  `durability(hits)`. Armour stacks to 1.

  `worn(picture)` gives it a look of your own when worn: a PNG laid out as the game's
  armour pictures are, 64x32 (or two, four or eight times that). A helmet, chestplate or
  boots use the layout of `textures/entity/equipment/humanoid/iron.png`, leggings that of
  `humanoid_leggings/iron.png`. See-through parts show the wearer. Zombies, skeletons and
  other mobs with a body like a player's wear it too, so this is also how to give a mob
  another face or clothes. Baby mobs have a body of another shape on Java; give them
  `worn_by_babies(picture)`, 64x64 like `humanoid_baby/iron.png`, or they show nothing.
  `no_shade()` is for a mask: an undead mob that wears it still burns in daylight.

  `view(picture)` is what the wearer of a helmet sees round them, as with a carved pumpkin on
  the head: a PNG laid over the whole screen with a see-through hole to look through, 16 wide for
  9 tall (640x360, at most 1280 wide). Nobody else sees it, nor does the wearer from outside. Draw
  each pixel fully or not at all, because Bedrock knows nothing in between, and nothing important
  at the edges: Bedrock players with a wide field of view see them go on, and those with a narrow
  one do not see them.

  `glides()` lets whoever wears a chestplate fly with it as with elytra. It wears off by one each second of it, and has the wings of
  the game's elytra on its back, or `wings(picture)`: a PNG laid out as the game's `textures/entity/equipment/wings/elytra.png`, 64x32 (or
  two, four or eight times that), one wing that is mirrored for the other. A cape of wings that carries nobody is `wings` alone, and
  wings with no chestplate to be seen have an empty picture for `worn`, as the paper wings of the
  [`masks`](../examples/masks/src/lib.rs) example do:

  ```rust
  use flint_plugin::prelude::*;

  CustomItem::new("paper_wings", "Paper Wings", include_bytes!("../assets/paper_wings.png")).armour(
      ArmourSpec::new(ArmourPiece::Chestplate, ArmourLook::Leather)
          .protection(0)
          .durability(60)
          .glides()
          .worn(&[])
          .wings(include_bytes!("../assets/paper_wings_worn.png")),
  )
  ```

  Bedrock's game glides with its own elytra and nothing else. While a Bedrock player wears such a thing, their own game
  shows them elytra in that slot, by the name of what it is, and on their own back. Everybody else sees what they wear.

  A smithing table puts trims on it as on vanilla's armour, over the look it has, and its icon shows the trim's
  material, too.
- **Shields** (`ShieldSpec::new(picture)`): raised as vanilla's is (Java players hold the use
  button, Bedrock players sneak), from either hand, with vanilla's numbers. Change them with
  `durability(hits)`, `delay(ticks)` from raising it until it stops anything, `arc(degrees)` it
  covers (180 is all that comes from ahead, 360 all round), `stops(share)` of the damage it
  takes, and `disabled_for(ticks)` when an axe hits it (0: axes do nothing to it). The picture
  is what the shield looks like on the arm, a PNG laid out as the game's
  `textures/entity/shield/shield_base_nopattern.png`, 64x64 (or two, four or eight times that). Who
  holds it sees its back, as with vanilla's, so give that the look of the front;
  the item's own picture is what lies in a slot. `on_shield_block` hears each hit a shield is
  about to stop, vanilla's too: the example's ruby shield burns whoever strikes it. Shields
  stack to 1 and carry no banners. (Seen in the official Java game beside vanilla's shield; on
  Bedrock checked with a scripted client.)

Players eat, dig, fight with, wear and raise these items as they would vanilla's, on both
editions: Java clients get the item components vanilla's own items carry for the same
thing, Bedrock clients get the matching item components in the item list and, for
armour and shields, a model in the pack. They wear down and break, and the server works out digging
speed, damage, armour and hunger with the same rules as for vanilla's items.

Good to know:

- The numbers are not saved with the stacks: change them and restart, and every stack
  of the item follows.
- Where the game goes by what an item is, a tool or armour piece counts as the vanilla one it
  is modelled on. An axe strips logs, scrapes copper and disables shields, a shovel makes
  paths, a hoe tills, a sword sweeps (where the server's combat rules have that), leather keeps
  the cold out and gold calms piglins. `server::has_tag(TagKind::Item, ..)`, commands and data
  packs see it in that item's tags (`#minecraft:axes`). It is still an item of its own: no
  vanilla recipe takes it in that one's place.
- Checked with scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

## Items held in use

A bow, a wand that charges, a horn: `held(..)` makes an item one that a player holds in use
for as long as they keep the button down. When they let go, `on_item_release` tells the
plugin for how many ticks they held it, and the plugin does the rest:

```rust
Content::new()
    .item(CustomItem::new("ruby_bow", "Ruby Bow", include_bytes!("../assets/ruby_bow.png"))
        .held(HeldSpec::bow()
            // Other pictures while it is drawn, each from a number of ticks on.
            .stage(0, include_bytes!("../assets/ruby_bow_1.png"))
            .stage(13, include_bytes!("../assets/ruby_bow_2.png"))
            .stage(18, include_bytes!("../assets/ruby_bow_3.png"))
            .durability(500)))

fn on_item_release(&mut self, player: Player, item: ItemStack, hand: Hand, ticks: u32, _finished: bool) -> Outcome {
    if item.id == "gems:ruby_bow" && ticks >= 5 {
        let power = (ticks as f32 / 20.0).min(1.0);
        let _ = player.shoot(&Shot::new("minecraft:arrow", 3.0 * power).damage(9.0 * power));
        let _ = server::wear_item(player.id, hand, 1);
        let _ = server::set_item_cooldown(player.id, "gems:ruby_bow", 20);
    }
    Outcome::Allow
}
```

- **How it is held:** `HeldSpec::new(pose)` with `HeldPose::Bow` (drawn with both arms),
  `Spear` (raised to throw), `Block` (held before the body), `Crossbow`, `Brush` or `Still`.
  `speed(share)` is how fast they walk meanwhile (0.2 as with a drawn bow), and `lasts(ticks)`
  ends it by itself, which also comes as `on_item_release`, with `finished` set.
- **Pictures:** `stage(after, picture)`, at most eight. Java players see them. Bedrock
  players see the pose, and the item keeps its one picture.
- **Starting:** `on_interact` comes first, when the button goes down. Cancel it, and the
  player does not start (without ammunition, say). Turning to another slot ends the use
  without `on_item_release`.
- **While it is held:** `item_in_use(player)` tells the item, the hand and the ticks so far,
  for vanilla's items too, so a timer can show how far a wand is charged.
- **Wear:** `wear_item(player, hand, amount)` wears down the item in a hand by the game's
  rules (Unbreaking spares it now and then, creative mode always) and says whether that
  broke it. It works for any item that wears: your own tools, vanilla's swords.
- **Cooldowns:** `set_item_cooldown(player, item, ticks)` keeps a player from using an item, a
  vanilla one or your own, and greys it out for them; `item_cooldown` tells how long still.
  `on_interact` does not come for an item that rests, but it does for the block they click
  with it in hand: the block can still be used.
- **Shooting:** `shoot(shot)` on a player or a mob gives the id of what flies.
  `Shot::new(kind, speed)` takes arrows, tridents, snowballs, eggs, ender pearls, bottles,
  potions, wind charges, fireballs and skulls, which do on impact what they always do. It
  leaves the eyes the way the shooter looks, or `towards(direction)`; `spread(0.0)`
  makes it fly straight. An arrow can have a `damage` of its own, be `critical()`, and lie
  there for nobody (`no_pickup()`). `item(stack)` is what an arrow gives when it is picked
  up and what a thrown one looks like, a picture of your own included (for Java players).
- **When it hits:** mark what you shoot and look for the mark in `on_projectile_hit`:

  <!-- code: let projectile: Entity -->
  ```rust
  let arrow = player.shoot(&Shot::new("minecraft:arrow", 3.0))?;
  server::set_data(DataHolder::Entity(arrow), "burst", Some("yes"))?;
  // and in on_projectile_hit:
  if projectile.data("burst").is_some() { /* sparks */ }
  ```

Checked with scripted clients of both editions; not yet seen in a real game.

## Larger in the hand

An item may lie in the hand larger than the game's own do, with another picture than in a slot, and
its blows may take another time or go straight ahead:

```rust
CustomItem::new("claymore", "Claymore", include_bytes!("claymore.png"))
    .tool(
        ToolSpec::new(ToolKind::Sword, ToolTier::Iron)
            .attack_damage(10.0)
            .attack_speed(1.0)
            .swing(ArmMotionKind::Whack, 10), // ticks; `Stab` goes straight ahead
    )
    .texture_in_hand(include_bytes!("claymore_hand.png")) // or the one it has in a slot
    .size_in_hand(1.8) // next to one of the game's swords
    .grip(0.15) // where the hand holds it, from the lower left corner to the upper right one
    .lean(0.0) // how far it leans forward: a lance at 80 points where the arm does
```

The picture goes from the lower left (the grip) to the upper right, as the game's swords do. A bow
or crossbow is held as the game's are; Bedrock players see it there in its plain size. Bedrock also
has one blow for everything, so `swing` is for Java. How a blow really looks is up to
[animations](players.md#animations-for-players).

## What an item is good for, and what its tooltip says

Whatever else it does, an item can burn in a furnace, go into a composter, stay in the
crafting grid it was used in, and be described:

```rust
Content::new()
    .item(CustomItem::new("ruby_crown", "Ruby Crown", include_bytes!("../assets/ruby_crown.png"))
        .description("Fit for a king of the hill.\n§cOpen at the top: no shade.")
        .rarity(Rarity::Epic)
        .fireproof())
    .item(CustomItem::new("hammer", "Hammer", include_bytes!("../assets/hammer.png"))
        .tool(ToolSpec::new(ToolKind::Pickaxe, ToolTier::Iron).durability(200))
        // Each time something is made with it in a grid, it is worn by one.
        .leaves(Leftover::Worn(1)))
    .block(CustomBlock::new("ruby_planks", "Ruby Planks", include_bytes!("../assets/ruby_planks.png"))
        .material(BlockMaterial::Wood)
        .item_traits(ItemTraits::new().burns(300)))
```

- **`description(text)`**: the lines under its name, at most 16 of up to 128 characters. They
  are grey unless `§` codes in them say otherwise. Lines that a stack has of its own
  (`ItemStack::lore`) come below them.
- **`rarity(..)`**: the colour of its name in the tooltip and in the chat: `Common` white,
  `Uncommon` yellow, `Rare` light blue, `Epic` pink.
- **`burns(ticks)`**: it is fuel. A stick burns for 100 ticks, planks for 300, coal for 1600;
  cooking one thing takes 200. A smoker and a blast furnace burn it twice as fast, as they do
  everything. A hopper beside a furnace brings it to the fuel, too.
- **`composts(chance)`**: a composter takes it, by hand and from a hopper, and it adds a layer
  with this chance: seeds 0.3, crops 0.65, bread 0.85, cake 1.0.
- **`leaves(..)`**: what stays where one is used up to make something, in a crafting grid, a
  crafter, a furnace or a brewing stand: `Leftover::Item("minecraft:bucket".into())` for
  anything in a bucket, `Leftover::Itself` for a mould or a pattern, `Leftover::Worn(n)` for a
  hammer or a saw, which breaks in the end.
- **`leaves_eaten(item)`**: what is left in the hand after eating or drinking it, such as
  `minecraft:bowl`.
- **`fireproof()`**: neither fire nor lava destroys it where it lies, as with netherite. (For a
  block, `CustomBlock::fireproof` says that the block in the world does not burn; its item is
  fireproof when its traits say so.)

A block's item has the same as `CustomBlock::item_traits(ItemTraits::new()...)`. A wooden block
is no fuel by itself: say how long it burns.

## What else an item has

Whatever an item can have in the game besides its name, lore, enchantments and damage is in its `components`, of vanilla
items and of your own, written as commands write it:

| | |
| --- | --- |
| `{unbreakable:{}}` | it never wears down |
| `{dyed_color:16711680}` | leather in a colour (`0xff0000`) |
| `{enchantment_glint_override:true}` | it glitters |
| `{max_stack_size:16}` | how many lie in one slot |
| `{potion_contents:{potion:"strength"}}` | which potion or tipped arrow it is |
| `{profile:"Steve"}` | whose head it is |
| `{trim:{material:"gold",pattern:"coast"}}` | trimmed armour |
| `{attribute_modifiers:[{type:"attack_damage",id:"my:hit",amount:5,operation:"add_value"}]}` | what it does to whoever holds or wears it |
| `{custom_data:{door:3}}` | what your plugin wants to know of it later |

The last one makes a key of a tripwire hook, and nobody can make one themselves:

```rust
let key = ItemStack::new("tripwire_hook", 1).named("§6Key").components("{custom_data:{door:3}}");
```

`key.component("custom_data.door")` is `Some("3")` then: a text comes as it is, a number as digits, and more than that as
JSON. `server::read_data` reads any data of the game's so, a mob's (`Health`) or a sign's (`front_text.messages[0]`).
In JavaScript and Python the usual ones stand beside the name of the item: `{ id: 'leather_boots', color: '#ff0000', unbreakable: true }`,
`ItemStack("potion", potion="strength")`. So do `glow`, `maxStackSize`, `customModelData`, `itemModel`, `rarity`, `maxDamage`, `hideTooltip`,
`profile`, `trim`, `attributes` and `customData` (`max_stack_size` and so on in Python). All others are said as an object or a dict in `components`, and `itemData(item).door` and
`item_data(item)["door"]` read what is yours. Told back as a whole, the names in it are whole:
`{"minecraft:custom_data":{door:3}}`. A component the game does not
know, or one with a value that it cannot read, does nothing: the log says so once, and what may have been meant.

## Enchanting and repairing

Tools and armour take the enchantments of the vanilla item they are modelled on: at an
enchanting table, from books at an anvil, from `/enchant` and from loot. The enchantments do
what they always do. An anvil repairs them with that item's material, iron ingots for an iron
one, and two of a kind go together at an anvil, a grindstone or in a crafting grid. Two things
can be said about any item:

```rust
Content::new()
    .item(CustomItem::new("ruby_axe", "Ruby Axe", include_bytes!("../assets/ruby_axe.png"))
        .tool(ToolSpec::new(ToolKind::Axe, ToolTier::Iron).durability(800))
        // Rubies instead of iron ingots: each gives back a quarter of its durability.
        .repaired_by(&["gems:ruby"]))
    .item(CustomItem::new("ruby_bow", "Ruby Bow", include_bytes!("../assets/ruby_bow.png"))
        .held(HeldSpec::bow().durability(500))
        // Power, Punch, Flame, Infinity and what else a bow takes.
        .enchanting("minecraft:bow", 1)
        .repaired_by(&["gems:ruby", "minecraft:string"]))
```

- **`repaired_by(items)`**: ids of vanilla's items and of plugins', and item tags
  (`#minecraft:planks`), at most 32. An empty list: no material repairs it. Only an item that
  wears down can be repaired.
- **`enchanting(like, value)`**: the vanilla item whose enchantments it takes, and how good
  those are that the table gives it: a bow or a book 1, stone 5, diamond 10, iron 14, gold 22.
  With 0 the table does not take it, but books do.
- **What an item says nothing about:** a held item with a durability takes Unbreaking, Mending
  and Curse of Vanishing from books, as a brush does. Everything else takes none.
- **What an enchantment does** is the game's business for a tool, a weapon and armour. For an
  item held in use it is the plugin's: read it with `item.enchantment("minecraft:power")`
  (the example's bow does). Unbreaking and Mending work by themselves.

## Enchantments of your own

A plugin can bring enchantments that nobody has seen before. They are enchantments like the
game's: they stand on the item in both editions, turn up at enchanting tables, in chests and with
librarians, go from book to tool at an anvil and come off at a grindstone, and `/enchant` knows
them (`/enchant @s runes:ember`). From [`runes`](../examples/runes/src/lib.rs):

```rust
Content::new()
    // For everything that digs. Never together with Silk Touch.
    .enchantment(CustomEnchantment::new("ember", "Ember Touch", &["#minecraft:enchantable/mining"])
        .cost(15, 0, 50).weight(2).anvil_cost(4)
        .excludes(&["minecraft:silk_touch"])
        .works_in(&[EquipmentSlot::MainHand]))
    // The game does all of this one.
    .enchantment(CustomEnchantment::new("leap", "Leap", &["#minecraft:enchantable/foot_armor"])
        .levels(3)
        .works_in(&[EquipmentSlot::Feet])
        .attribute("minecraft:jump_strength", AttributeChange::AddShare, 0.2, 0.2)
        .attribute("minecraft:safe_fall_distance", AttributeChange::Add, 2.0, 2.0))
    // For an item of the plugin's own.
    .enchantment(CustomEnchantment::new("echo", "Echo", &["runes:wand"]).levels(4).cost(1, 8, 40))
```

**What it does** is said in one of three ways, or in all of them:

- **In your events.** `player.enchantment("runes:ember")` (and the same of an `Entity`) is the
  highest level of it on what they hold and wear, counting only where it `works_in`. When an event
  hands you the item, ask that: `item.enchantment("runes:rust")`. Both know the game's
  enchantments too.

  ```rust
  fn on_block_drops(&mut self, player: Option<Player>, _pos: BlockPos, _block: String, mut drops: Drops) -> DropsOutcome {
      if player.is_none_or(|p| p.enchantment("runes:ember") == 0) {
          return DropsOutcome::Allow;
      }
      // ... what a furnace makes of each item in `drops.items`
      DropsOutcome::Change(drops)
  }
  ```

- **With `attribute(name, change, amount, per_level)`**: a strength of whoever has the item where it
  works is more or less by `amount` at level 1 and by `per_level` more for every level after that.
  The game sees to it, and players' own games know it: a higher jump feels like one.
- **With `effects(json)`**: whatever a data pack's enchantment can do, as it stands under `effects`
  in its file (more damage to some mobs, fire on arrows, a sound). A mistake in there stops the
  start of the server with a report, as one in a data pack does.

**Who takes it and where it is found:**

- `fits` names items (`"minecraft:bow"`), plugins' items (`"runes:wand"`) and item tags
  (`"#minecraft:swords"`). A plugin's own tool, armour or shield also takes what the vanilla item it
  is modelled on takes. For an enchanting table to accept any other item of a plugin's, the item
  needs a value: `.enchanting("minecraft:stick", 15)` gives it one and none of the game's
  enchantments. `at_table` narrows down what the table gives it to.
- `found(...)` says where it turns up: `EnchantmentFound::TABLE`, `LOOT`, `TRADES` and `GEAR`
  (on what mobs carry), joined with `|`; everywhere unless you say. Without `TABLE` it is a treasure
  as Mending is. `EnchantmentFound::empty()`: only from commands and plugins.
- `weight` is how often it comes next to others, `cost(first, per_level, span)` how strong an
  enchantment must be to be this one. For the table to say exactly what you want, answer
  [`on_prepare_enchant`](game.md#what-the-game-does-by-itself).
- `curse()` makes it red, and no grindstone takes it off.

**On Bedrock** the game itself only knows its own enchantments. Flint writes a plugin's under the
item's name, lets the item shimmer, and does all the rest on the server. Higher jumps come as Jump Boost
(whole levels of 0.1, and its icon shows); other strengths that only Java's game knows, such as
`gravity` and `step_height`, change nothing for Bedrock players. Two more things they
do without: the button of an enchanting table does not say that it is a plugin's enchantment, and
their anvil may show no result for a book that has only such ones, as it works that out by itself
(giving the item a new name at the same time should bring the result up; tested with scripted
players only). An enchanting table there takes only what Bedrock's own takes, and plugins' items
that have a value.

Enchantments are fixed when the server starts, like the rest of `content`. While a plugin is
switched off its enchantments stay on their items and do nothing. If it is gone for good, they are
no longer shown, and are there again should it come back.

## Recipes

Recipes go into `content` too, and work at the game's own crafting table (and the
inventory's small grid, for a recipe that fits it), furnaces, campfires, stonecutter,
smithing table and brewing stand, for players of both editions:

```rust
Content::new()
    // Nine rubies make a block of ruby, and the block makes nine rubies again.
    .recipe(CustomRecipe::shaped("ruby_block", &["###", "###", "###"]).key('#', "gems:ruby").makes("gems:ruby_block", 1))
    .recipe(CustomRecipe::shapeless("ruby", &["gems:ruby_block"]).makes("gems:ruby", 9))
    // Ruby ore smelts into a ruby, in a furnace (100 ticks) and a blast furnace (50).
    .recipe(
        CustomRecipe::cooking("ruby_from_ore", "gems:ruby_ore")
            .stations(&[CookingStation::Furnace, CookingStation::BlastFurnace])
            .cook_ticks(100)
            .experience(1.0)
            .makes("gems:ruby", 1),
    )
    // A ruby on a stick; planks of any wood would be "#minecraft:planks".
    .recipe(CustomRecipe::shaped("wand", &[" #", "/ "]).key('#', "gems:ruby").key('/', "minecraft:stick").makes("gems:wand", 1))
    .recipe(CustomRecipe::stonecutting("ruby_from_redstone", "minecraft:redstone_block").makes("gems:ruby", 2))
    // The smithing table: template, base and addition (the template and the addition
    // may be left out with None).
    .recipe(
        CustomRecipe::smithing("ruby_pickaxe_upgrade", Some("gems:ruby_upgrade"), "minecraft:diamond_pickaxe", Some("gems:ruby"))
            .makes("gems:ruby_pickaxe", 1),
    )
    // The brewing stand: a ruby brewed into an awkward potion makes a ruby tonic...
    .recipe(CustomRecipe::brewing("ruby_tonic", "minecraft:potion", Some("minecraft:awkward"), "gems:ruby").makes("gems:ruby_tonic", 1))
    // ...a tonic is a bottle that more can be brewed into...
    .recipe(CustomRecipe::brewing("strong_ruby_tonic", "gems:ruby_tonic", None, "minecraft:glowstone_dust").makes("gems:strong_ruby_tonic", 1))
    // ...and an emerald turns a thick potion into a potion of luck.
    .recipe(CustomRecipe::brewing("luck", "minecraft:potion", Some("minecraft:thick"), "minecraft:emerald").makes_potion("minecraft:potion", "minecraft:luck"))
```

- An ingredient is a vanilla item (`minecraft:stick`), a vanilla item tag
  (`#minecraft:planks`, any item in it, plugins' items too) or a plugin item (`gems:ruby`, this
  plugin's or another's). Java players may mix the items of a tag as they like. So may Bedrock
  players where a recipe has few places for them (sticks, a crafting table); for a chest they take
  all of the game's planks or all of one plugin's. What a recipe makes is a vanilla item or a plugin item, up to its stack size.
- A shaped recipe is drawn in one to three rows of one to three characters, all as wide,
  with a space for an empty cell. It works anywhere in the grid, and mirrored too.
  A shapeless one takes one to nine ingredients.
- A cooking recipe names where it cooks: the furnace time is `cook_ticks` (200, ten
  seconds, is the game's usual), a blast furnace or a smoker takes half as long, a
  campfire three times.
- The stonecutter takes vanilla items and tags only: a Java game lists the stonecutter's
  choices itself and tells items apart only by their vanilla item, which all plugin items
  share. Crafting and cooking take plugin items: the server works those out.
- A smithing recipe works like the game's own: what it makes keeps the base item's
  enchantments, name and damage. Its three ingredients may be plugin items.
- A brewing recipe takes a bottle, which is a vanilla item (`minecraft:potion`,
  `minecraft:splash_potion` or `minecraft:lingering_potion`), with or without a
  particular potion in it (`None` takes any), or a plugin item, such as what another recipe
  brewed; and a reagent, which may be a plugin item too.
  It makes one item: a plugin item, or with `makes_potion` a vanilla bottle with a
  potion in it. Each of the stand's three bottles brews on its own.
- A recipe the game already has for the same items keeps the game's result. A recipe that
  breaks a rule is left out with an error in the log.
- The recipe book has them on both editions. Bedrock's lists every recipe from the start.
  On Java a player learns a recipe, as with the game's own, when they first get something
  that goes into it: one of the plugins' items, if it takes any, or else any of its
  ingredients. A click in the book then lays it out. A plugin can teach a recipe itself
  (a scroll, a quest) and take it away again:
  `player.learn_recipe("gems:wand")?`, `forget_recipe`, `knows_recipe`; these work for the
  game's recipes too. A Java game guesses from vanilla items whether a recipe can be made,
  so it may show one in white when the player holds another plugin item; a click then
  shows what is missing.
- Checked with scripted clients of both editions (crafting in the inventory grid on both,
  Java's recipe book, a blast furnace, the stonecutter's list and cut, a smithing table and a brewing stand
  on Java, the smithing and brewing recipes a Bedrock game is sent). The recipe book and the
  inventory grid were seen in the real Java game.

A plugin can also look up what there is, for a recipe browser, a shop or a machine that
crafts:

```rust
for item in server::items() {
    // "minecraft:oak_planks", "Oak Planks", 64, Some(CreativeTab::Construction)
    info!("{} is called {}", item.id, item.name);
    if let Some(food) = item.food {
        // 5 half drumsticks and a saturation of 6 for bread; other plugins' food has it too.
        server::set_item_lines(&item.id, &[format!("§7Fills {} of 20", food.nutrition)])?;
    }
}
for recipe in server::recipes_for("gems:wand") {
    // Each ingredient is a list of the items that will do.
    let cells = recipe.ingredients.iter().map(|any| any.first());
}
```

`set_item_lines` puts lines under the name of an item, the game's own or another plugin's, wherever a
player sees it: colours (`§7`) and icons work in them. They are only in what players are sent. The items
stay as they are, stack as ever and lose the lines when the plugin stops. Say them in `enable`: who has
the item already reads new lines when it is sent to them again.

- `items` lists every item once: the game's in the order of the creative inventory, those in
  no tab (command blocks, barriers), then every plugin's own. The list stays the same while
  the server runs, so ask for it once and keep it.
- `recipes_for` gives the recipes that make an item, `recipes_using` those it goes into: the
  game's, data packs' and plugins', for the crafting grid, all furnaces, the campfire, the
  stonecutter, the smithing table and the brewing stand. Ask when a player looks something
  up, not every tick: each call goes through all the recipes.
- A recipe with a `width` has a shape: its `ingredients` are the cells row by row, empty
  lists where nothing goes. Recipes without a fixed result (fireworks, dyed armour, armour
  trims, copies of books and maps, banners on shields, repairs in the grid) are left out.
- `would_make` answers for all of them: what these things make in that place. A machine that
  crafts asks it once when what it holds has changed, takes one of each away and puts out what
  is made and what is `left` (the buckets of a cake):

  <!-- code: let grid: Vec<Option<ItemStack>> -->
  ```rust
  // A grid of nine, row by row, 3 wide. A furnace takes one item, a smithing table the
  // template, the base and the addition, a brewing stand the bottle and what goes into it.
  if let Some(cake) = server::would_make(RecipePlace::Crafting, &grid, 3)?.first() {
      info!("{} makes {} {}", cake.recipe, cake.makes.count, cake.makes.id);
  }
  ```

  A stonecutter gives every cut there is to choose from, `cook_ticks` and `experience` are
  there for what cooks. Nothing is used up by asking.

## Where things come from

What mobs and blocks drop, what lies in chests and what traders sell can be read too:

```rust
for table in server::loot_with("minecraft:saddle") {
    for line in server::loot_of(&table)? {
        // minecraft:chests/nether_bridge: minecraft:saddle 1 to 1, 0.33
        info!("{table}: {} {} to {}, {:.2}", line.item.id, line.least, line.most, line.chance);
    }
}
for trade in server::known_trades(Some("minecraft:librarian")) {
    info!("level {}: {} for {} {}", trade.level, trade.gives.id, trade.wants.count, trade.wants.id);
}
```

- `loot_tables` lists every table: `minecraft:entities/zombie`, `minecraft:blocks/stone`,
  `minecraft:chests/simple_dungeon`, `minecraft:gameplay/fishing/treasure`, data packs' own and
  those of plugins' blocks (`gems:blocks/ruby_ore`).
- `loot_of` tells what a table gives, with every change plugins make to it and with what is in the
  tables it names: each item, how many come at once and how likely it is that any do. The chance is
  the one of somebody without luck or enchantments, for whom all of the line's `conditions` hold:
  `minecraft:killed_by_player`, `minecraft:tool/can_silk_touch`, with `not` where it must not be
  so. What a condition says in full is in its `json`.
- `loot_with` finds the tables that can give an item. The first call after a start or `/reload`
  looks through all of them (more than a thousand); after that it is quick.
- `loot_json` is the table itself, as data packs write it, for what `loot_of` leaves out: which
  enchantments, how much Fortune adds. `roll_loot` rolls it.
- `known_trades` tells what villagers of a profession may offer at each level, or wandering
  traders: the price (`wants`, up to `wants_most`), a second item, the goods, and how likely a
  villager learns it. What one villager sells is `villager_trades`.
