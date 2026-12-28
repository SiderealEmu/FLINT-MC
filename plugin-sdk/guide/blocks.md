# Blocks

*A chapter of the [guide to Flint's plugins](../README.md).*

## Blocks of your own

A plugin can add blocks the game does not have. It says what they are once, in `content`, and
Flint does the rest for both editions.

```rust
fn content() -> Content {
    Content::new()
        .item(CustomItem::new("ruby", "Ruby", include_bytes!("../assets/ruby.png")))
        // Like vanilla's ores: an iron pickaxe or better, and it drops its gems.
        .block(CustomBlock::new("ruby_ore", "Ruby Ore", include_bytes!("../assets/ruby_ore.png"))
            .hardness(3.0)
            .blast_resistance(3.0)
            .needs(ToolLevel::Iron)
            .drops("gems:ruby", 1, 2))
        // Like a block of iron, with a top of its own and a faint glow.
        .block(CustomBlock::new("ruby_block", "Block of Ruby", include_bytes!("../assets/ruby_block.png"))
            .material(BlockMaterial::Metal)
            .top(include_bytes!("../assets/ruby_block_top.png"))
            .light(6)
            .needs(ToolLevel::Stone))
        // A pillar that lies along the face it is placed against, as a log does.
        .block(CustomBlock::new("ruby_pillar", "Ruby Pillar", include_bytes!("../assets/ruby_pillar.png"))
            .top(include_bytes!("../assets/ruby_pillar_top.png"))
            .bottom(include_bytes!("../assets/ruby_pillar_top.png"))
            .turns(BlockTurn::Axis))
        // A machine whose front faces the player who placed it, as a dispenser's does,
        // and that gives off a redstone signal while it works.
        .block(CustomBlock::new("gem_cutter", "Gem Cutter", include_bytes!("../assets/gem_cutter.png"))
            .material(BlockMaterial::Metal)
            .front(include_bytes!("../assets/gem_cutter_front.png"))
            .turns(BlockTurn::Facing)
            .emits_redstone())
        // Its picture has holes, and one sees through them.
        .block(CustomBlock::new("ruby_grate", "Ruby Grate", include_bytes!("../assets/ruby_grate.png"))
            .material(BlockMaterial::Metal)
            .see_through())
        // Not drawn at all: a rod (a model, see below) turns in its place.
        .block(CustomBlock::new("drive_shaft", "Drive Shaft", include_bytes!("../assets/gem_cutter.png"))
            .material(BlockMaterial::Metal)
            .hardness(2.0)
            .turns(BlockTurn::Axis)
            .unseen())
}
```

A block is a full cube with one picture on every side, unless you give it a model or another
shape (see [Models and shapes](#models-and-shapes)). Any side can have a picture of its own: `top`,
`bottom`, `front`, `back`, and `left` and `right`, as you see them when you look at the front.

- **The id** is made like an item's (`gems:ruby_ore`), and it is the block's name
  everywhere: `set_block("gems:ruby_ore")`, `get_block`, and the block events
  (`on_block_place`, `on_block_break`, `on_block_change`) name it the same way.
- **The item** that places the block comes with it, under the same id: `give(player,
  "gems:ruby_ore", 4)`. It is in the plugin's category of the creative inventory on Bedrock,
  and pick block finds it on both editions.
- **`material`** says what the block is like: `Stone` (the default), `Wood`, `Metal`,
  `Dirt` or `Wool`. It decides the tool that digs it fast (pickaxe, axe, pickaxe, shovel,
  none), its sounds, how it burns and how mobs and pistons treat it, and it sets a usual
  hardness that `hardness` and `blast_resistance` can change. A negative hardness makes a
  block that cannot be dug.
- **`needs(level)`**: the tool a player must use for the block to drop anything: `Hand`
  (no tool needed, the default), `Wood`, `Stone`, `Iron` or `Diamond`.
- **`light(0..=15)`** makes it glow.
- **`turns(...)`**: whether it turns when placed, as vanilla's blocks of that kind do.
  `BlockTurn::Axis` lies like a log along the line through the face it was placed
  against (its `top` and `bottom` pictures on its ends). `BlockTurn::Horizontal` faces
  the player like a furnace, one of four ways; `BlockTurn::Facing` like a dispenser, up
  and down too. The `front` picture is on the side that faces the player, and the others
  turn with it; a block that does not turn has its front to the north, its `left` to the
  east. (A block that lies along an axis has only a `top`, a `bottom` and sides.) Each way is a state
  of the block under vanilla's property, so its id can say which:
  `set_block("gems:gem_cutter[facing=up]")`, `/setblock ~ ~ ~ gems:ruby_pillar[axis=x]`,
  and `get_block` and the block events give it that way. `gems:gem_cutter` alone is the
  first way (north, or `y` for an axis). In JavaScript and Python the state can stand beside the
  block as well: `server.setBlock(pos, 'oak_stairs', { facing: 'east' })`, and
  `server.set_block(pos, "oak_stairs", facing="east")`.
- **`emits_redstone()`**: it can give off a redstone signal, as a block of redstone does,
  and redstone dust leads to it. It gives nothing until the plugin says
  `server::set_redstone_output(pos, power)` (0 to 15) for one placed block; that holds
  until changed or until the block goes. Only the plugin that owns the block can set it.
- **`fireproof()`**: fire and lava never set it alight. Wood and wool blocks burn like
  planks and wool otherwise; this keeps their sounds and tools without the burning.
- **`see_through()`** and **`unseen()`** are for blocks light goes through; see
  [Blocks light goes through](#blocks-light-goes-through).
- **`model(name)`** draws it with one of your models, and **`shape(...)`** says what players
  walk against and point at: a `Cube` (the default), a `Slab` or a `Rod`; see [Models and
  shapes](#models-and-shapes).
- **Drops:** the block itself unless you say otherwise. `drops(item, min, max)` drops
  another item (vanilla's or your own), `drops_nothing()` nothing. `may_drop(item, chance)`
  adds one that comes only now and then: 0.05 is every twentieth time. Explosions drop it
  the way they drop vanilla blocks.
- **Tags** go with the content: `Content::tag(TagKind::Block, "minecraft:logs", &["gems:ruby_log"])`
  puts your block among the game's logs, and `TagKind::Item` its item. The game's own recipes go by
  those: an item in `minecraft:planks` makes sticks, chests and crafting tables, one in
  `minecraft:logs_that_burn` charcoal and campfires. See
  [data pack files](land.md#world-generation-and-other-data-pack-files) and [recipes](items.md#recipes).

In the game these are ordinary blocks. Players dig them at their own speed with the right
tool, pistons push them, TNT breaks them, mobs walk on them, light spreads from them, and
the world saves them under their own names. Commands know them: `/setblock ~ ~ ~
gems:ruby_ore`, `/fill`, `/execute if block`.

### Pictures that move

A picture that moves, as those of a sea lantern or a magma block do, is a column: square pictures of one size, one below
the other in the same PNG. Say with `moves` how it goes on:

```rust
CustomBlock::new("beacon_core", "Beacon Core", include_bytes!("../assets/beacon_core.png"))
    .light(12)
    .moves(PictureMoves::every(4).blend().order(&[0, 1, 2, 1]))
```

- `every(ticks)` is how long each is seen, `blend()` has each go over into the next, and `order(...)` says in which order they
  come, counted from 0 at the top (from top to bottom without it).
- It counts for all pictures of the block that are taller than wide, those of its sides and of the [values of its
  properties](#blocks-with-properties-of-their-own) too; square ones stand still. So an oven's front can burn while it is lit and its
  sides do not move. One of [the game's own](items.md#the-games-own-pictures) can be such a column too:
  `b"minecraft:block/sea_lantern"`.
- At most 64 pictures in a column, and 4096 pixels from top to bottom. Without `moves` a column is no square picture, and the block
  is left out with an error in the log.
- [Models](#models-and-shapes) have the same `moves`. A model in the world [on its own](machines.md#models-that-turn-and-spin)
  jumps from one picture to the next on Bedrock, also with `blend()`, and stands still there if all its pictures together
  are very large (more than 4 million pixels).
- All of this is in the packs: it costs nothing while the server runs. Checked with scripted clients of both editions and seen in
  the real Java game, not yet in a real Bedrock game.

### Redstone

A plugin's block hears the redstone around it as a dispenser does: when the
power it gets changes (a lever, a button, dust, a block of redstone next to it), plugins
are told with `on_redstone(pos, block, power, was)`. `power > 0 && was == 0` is a rising
edge, the moment to do one thing per pulse. `server::redstone_power(pos)` reads it at any
time. The gems example's gem cutter cuts a ruby out in front of it on each pulse, and gives
off a signal for a second while it works:

<!-- code: self.cutting: HashMap<u32, BlockPos> -->
```rust
fn on_redstone(&mut self, pos: BlockPos, block: String, power: u8, was: u8) -> Outcome {
    if block.starts_with("gems:gem_cutter") && was == 0 && power > 0 {
        // ... drop the ruby ...
        if server::set_redstone_output(pos, 15).is_ok() {
            self.cutting.insert(server::schedule(20, 0), pos); // on_timer sets it back to 0
        }
    }
    Outcome::Allow
}
```

Dust that a block's own signal powers leads back into it, so a block that gives off
redstone hears its own signal (one less) too: look at `was` as above rather than at any
change. (How Bedrock draws dust beside a plugin block has not been seen in a real game
yet: the signal is the server's, so it works either way.)

### Blocks light goes through

A block is solid unless you say otherwise: it stops light,
and what stands behind it is not drawn. Two kinds are not:

- `see_through()`: the block's pictures are drawn with their clear places clear. Fully
  clear pixels are holes, like glass or a grate; half-clear ones are tints, like stained
  glass. All pictures of a block are drawn one way on Bedrock, so one tinted pixel makes
  the whole block a tinted one there.
- `unseen()`: nothing is drawn in the world. Its pictures are still on its item and on the
  bits that fly when it breaks. Use it for the block of a machine that a model shows (a
  shaft, a cog, a wheel): the block does the work, is dug, pushed and powered, and the
  model turns in its place.

To the game both are like glass, whatever their material: light goes through and loses one
level, sky light too, redstone does not pass through them, mobs do not spawn on them and
nobody suffocates in them. Torches still stand on them. They are full cubes to walk on and
to click unless you give them another shape.

The gems example's drive shaft puts its rod where the block is placed:

<!-- code: fn middle(pos: BlockPos) -> Location { any() } fn axis(block: &str) -> ModelAxis { any() } -->
```rust
fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, face: Direction) -> Outcome {
    if block.starts_with("gems:drive_shaft") {
        // axis() reads the way it lies from its id: "gems:drive_shaft[axis=x]".
        if let Ok(rod) = server::spawn_model("gems:shaft", middle(pos), ModelPose::along(axis(&block))) {
            let _ = server::spin_model(rod, ModelAxis::Y, 6.0);
        }
    }
    Outcome::Allow
} // ... and on_block_break finds the rod with entities_near and removes it.
```

### Models and shapes

A block does not have to look like a cube, or take up one:

```rust
.block(
    CustomBlock::new("pedestal", "Pedestal", include_bytes!("../assets/gem_cutter.png"))
        .turns(BlockTurn::Horizontal)
        .model("pedestal")
        .shape(BlockShape::Slab),
)
.model(
    CustomModel::new("pedestal", include_str!("../assets/pedestal.json"))
        .texture("stone", include_bytes!("../assets/gem_cutter.png"))
        .texture("ruby", include_bytes!("../assets/ruby_block.png")),
)
```

- `model(name)` draws the block with a model of yours, made in Blockbench and declared as
  for [Models that turn and spin](machines.md#models-that-turn-and-spin). It stands where the block does and turns with it:
  make it with its front on the north and its top up. For a block with `BlockTurn::Axis`
  make it standing up, as a log stands. The block's own picture is then only for the bits
  that fly when it breaks. The model may stick out of the block, but on Bedrock it must fit
  in 30 sixteenths of a block each way, and part of it must be inside the block's own cube.
  A model that does not fit, or that the plugin does not have, is left off with an error in
  the log, and the block is a cube with its pictures.
- `shape(BlockShape::Slab)` is the lower half of a cube: things stand on it half a block up.
  It can turn as `Horizontal` or not at all. A model for it has to cover all of the ground it
  stands on, if only with a thin plate: Java's game draws no ground under a slab, so one would
  look into the depths beside a smaller foot. (The log warns of such a model.)
- `shape(BlockShape::Rod)` is a thin rod through the middle, a quarter of a block thick,
  along the way the block lies or faces, and upright for one that does not turn.
- The two go together or alone. A model does not change what one walks against: a statue
  that is a full block to walk into has a model and no shape. A slab or rod without a model
  is drawn as a box of its shape with the block's pictures, on each side the part of the
  picture that lies over it.
- With `unseen()` the model is only on the item, and nothing is drawn in the world: that is
  how the gems example's drive shaft, a thin rod whose model turns, looks right in a hand.
- Light goes through a block with a model or another shape, so it counts as `see_through()`
  whether you say so or not; one that is not a full cube takes nothing from the light.
- Java has few places for the smaller shapes: 30 states of slabs, and 16 states of rods along
  each of the three axes (a rod that lies along an axis takes one of each, one that faces six
  ways two of each), all plugins of a server together. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)).

### Stairs and slabs

A block can have stairs and a slab that go with it, as vanilla's stone
bricks do:

<!-- code: let content: Content -->
```rust
let bricks = CustomBlock::new("ruby_bricks", "Ruby Bricks", include_bytes!("../assets/ruby_bricks.png")).hardness(2.0);
// Adds gems:ruby_bricks, gems:ruby_brick_stairs and gems:ruby_brick_slab, and the recipes
// that craft four stairs of six blocks and six slabs of three.
content.block_with_cuts("gems", bricks, "ruby_brick", "Ruby Brick")
```

- To players and to the game they are vanilla's stairs and slabs in all but their look: stairs
  go up away from who places them, hang upside down from the upper half of a side and make
  corners with other stairs, vanilla's too; a slab lies in either half, and a second one in the
  same place fills it and drops with it. Water can stand in both, light falls past them, and
  structures and plugins that turn blocks turn them.
- They have vanilla's states, so an id says which one it is:
  `gems:ruby_brick_stairs[facing=east,half=top,shape=outer_left,waterlogged=false]`,
  `gems:ruby_brick_slab[type=double,waterlogged=false]`. They are in the block tags
  `minecraft:stairs` and `minecraft:slabs`.
- `bricks.stairs(name, display_name)` and `bricks.slab(name, display_name)` give the two as
  blocks of their own, to change before you add them (what they drop, how hard they are) or to
  add only one. They take over the block's pictures for the sides, `top` and `bottom`, its
  material, hardness and light. `shape(BlockShape::Stairs)` and `shape(BlockShape::Halves)` make
  them from nothing. They cannot have a model, other pictures or properties of their own, and
  they turn by themselves.
- Java players see four kinds of stairs and four kinds of slabs, all plugins of a server together,
  as waxed copper ones, whose looks the real blocks do not need. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)). The first by their ids, in the order of the
  alphabet, are the ones without.
- `shape(BlockShape::Slab)`, above, is the better choice for furniture and machines half a block
  high: it can have a model and properties.

### Doors, trapdoors and fence gates

These too are vanilla's in all but their look:

```rust
.block(
    // A picture for the lower half and one for the upper, with the hinge on the left.
    CustomBlock::door("ruby_door", "Ruby Door", include_bytes!("../assets/ruby_door_bottom.png"), include_bytes!("../assets/ruby_door_top.png"))
        .material(BlockMaterial::Metal),
)
.block(
    CustomBlock::trapdoor("ruby_trapdoor", "Ruby Trapdoor", include_bytes!("../assets/ruby_trapdoor.png"))
        .material(BlockMaterial::Metal)
        .redstone_only(),
)
// The picture is what the gate is made of, as planks are for vanilla's.
.block(CustomBlock::gate("ruby_gate", "Ruby Gate", include_bytes!("../assets/ruby_planks.png")))
```

- Players open them by hand and redstone opens them. A door stands in two blocks and picks its
  hinge by what is beside it, two of them make a double door, villagers use one and zombies break
  one down as they do vanilla's. A trapdoor over a ladder can be climbed, and water can stand in
  it. A gate opens away from the player, is too high to jump over while it is shut, and fences
  and walls join it.
- With `redstone_only()` a door or trapdoor opens by redstone alone, as iron ones do. A gate has no
  such kind.
- What a door or trapdoor is made of (`material`) says how it opens: metal and stone sound like
  copper, everything else like oak, and one that only redstone opens like iron. They start out as
  wood of hardness 3.
- They have vanilla's states, so plugins and commands open them as they do vanilla's:
  `server::set_block_property(pos, "open", "true")`,
  `gems:ruby_door[facing=east,half=lower,hinge=left,open=false,powered=false]`. They are in
  the block tags vanilla's are in, such as `minecraft:doors` and `minecraft:fence_gates`.
- The pictures may have holes. They cannot have a model, pictures for other sides, or properties
  of their own, and they turn by themselves. A door drops itself once, whichever half is dug.
- A door's item is a flat picture made of its two; `item_texture(png)` gives it another one. That
  works for every block whose item should not look like the block.
- On Java each kind needs a vanilla door that opens the same way, whose look with redstone power
  Flint borrows (the game draws a powered door like any other). All plugins of a server together
  have eight doors and eight trapdoors that open like oak, as many that open like copper, one of
  each that opens like iron, and eight gates. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)).

### Fences, walls and panes

They go on to what is beside them, as vanilla's do:

<!-- code: let bricks: CustomBlock -->
```rust
// The picture is what the fence is made of, as planks are for vanilla's.
.block(CustomBlock::fence("ruby_fence", "Ruby Fence", include_bytes!("../assets/ruby_planks.png")))
// A wall with the look of a block's sides, its material, hardness and light.
.block(bricks.wall("ruby_brick_wall", "Ruby Brick Wall"))
// The picture of the pane, and one for its narrow sides.
.block(CustomBlock::pane("ruby_pane", "Ruby Pane", include_bytes!("../assets/ruby_pane.png"), include_bytes!("../assets/ruby_pane_edge.png")))
```

- A fence joins the fences of its kind, vanilla's too: those of wood when it is made of wood, as it
  is to begin with, and those of nether bricks when `material` says anything else. All of them join
  fence gates and full blocks. A mob on a lead can be tied to one. Walls join walls, panes and iron
  bars, are low or tall by what stands on them and have a post where vanilla's have one. Panes
  join panes, bars and walls. Fences and walls are too high to jump over, and water can stand in
  all three.
- Their states are vanilla's: `gems:ruby_fence[east=true,north=false,south=false,waterlogged=false,west=true]`,
  `gems:ruby_brick_wall[east=low,north=none,south=tall,up=true,waterlogged=false,west=none]`. They are
  in the block tags vanilla's are in, such as `minecraft:fences` and `minecraft:walls`.
- A pane's picture lies across the whole pane and may have holes, and its narrow sides have the
  middle stripe of the other picture. Its item is flat, with the picture of the pane or that of
  `item_texture(png)`. A fence and a wall look in the hand as vanilla's do. They have no recipes
  until you add some, no model, no other pictures and no properties of their own.
- Java has room for 16 fences and walls together and for four panes, all plugins of a server
  together. Fences and walls borrow the looks of vanilla walls that no wall has by itself (one that
  goes on to one side and has no post there), and panes those of waxed copper bars.
  A `BlockShape::Rod` that can stand upright takes some of the room fences and walls have. An entity
  shows any more ([room for more blocks](../README.md#room-for-more-blocks)).
- A fence or wall that joins nothing is as high as a block, not half a block higher, so one can jump
  onto a lone post. To a Java player who builds beside one it may look like vanilla's for a moment,
  until the server has answered. A Bedrock game decides by itself what its own fences, walls and
  panes join and knows only fences from all the rest, so one of them may look joined to a block
  of yours of another kind that it does not join.

### What lies flat: rugs, pressure plates and rails

Nobody bumps into these:

```rust
// A sheet a pixel high, which turns with who lays it.
.block(CustomBlock::thin("ruby_rug", "Ruby Rug", include_bytes!("../assets/ruby_rug.png")).turns(BlockTurn::Horizontal))
// A pressure plate only players and mobs press, with another picture while it is down.
.block(
    CustomBlock::pressure_plate("ruby_plate", "Ruby Pressure Plate", include_bytes!("../assets/ruby_plate.png"), PressedBy::Mobs)
        .pressed(include_bytes!("../assets/ruby_plate_on.png")),
)
// A rail with a picture for the straight ones and one for corners, and one with redstone power.
.block(CustomBlock::rail("ruby_rail", "Ruby Rail", include_bytes!("../assets/ruby_rail.png"), include_bytes!("../assets/ruby_rail_corner.png")))
.block(CustomBlock::powered_rail("ruby_booster", "Ruby Powered Rail", include_bytes!("../assets/ruby_booster.png"), include_bytes!("../assets/ruby_booster_on.png")))
```

- A sheet lies on anything but air, as vanilla's carpets do, and drops when that goes, when a piston
  pushes it or water comes. It is a block like any other: it may have a `model`, `turns`,
  properties and light. One stands in it, not on it.
- Pressure plates work as vanilla's: `PressedBy::Anything` as one of wood, `Mobs` as one of stone and
  `Weight` as one of gold, whose signal grows with how many are on it. They give their redstone by
  themselves, so they have no `emits_redstone`. `on_plate_press` says who presses one, and may keep
  it up. The gems example's plate gives way to players who carry a ruby and to nobody else:

  <!-- code: fn rubies(by: i32) -> i32 { any() } -->
  ```rust
  fn on_plate_press(&mut self, _pos: BlockPos, block: String, by: Entity) -> Outcome {
      let may = block != "gems:ruby_plate" || by.kind == "minecraft:player" && rubies(by.id) > 0;
      if may { Outcome::Allow } else { Outcome::Cancel }
  }
  ```

  It is asked when the plate goes down, not for whoever else gets onto one that is down.
- Rails join each other and vanilla's, make corners and go up slopes, and carts run on them as on
  vanilla's. `rail`, `powered_rail`, `activator_rail` and `detector_rail` do what vanilla's of that
  name do; a powered rail hands its power on to others of its own kind only. Their pictures are
  seen from above with the north at the top: one that runs from the north to the south, and one that
  goes from the south round to the east. The powered ones have a second picture for when they have
  power instead, and no corners. Water can stand in a rail. Its item is flat, with the picture of
  the rail or that of `item_texture(png)`.
- The states of plates and rails are vanilla's: `gems:ruby_plate[powered=false]`,
  `gems:ruby_booster[powered=true,shape=ascending_north,waterlogged=false]`, and `power` from 0 to 15
  for `Weight`. They are in the block tags vanilla's are in, such as `minecraft:rails`. They have no
  model, no other pictures and no properties of their own, and no recipes until you add some.
- Java has room for 76 looks of them, all plugins of a server together (and of liquids): a sheet takes one for each
  way it turns and each value of its properties, a plate two, a plain rail ten and any other rail
  twelve. In water there is room for 25, which is two kinds of rails. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)).
- Java players see them as pressed weighted plates, as tripwires tied to their hooks and in water as
  kelp. The line around the one they point at is that of those. A tripwire breaks at a touch, so
  a rail or rug shown as one may blink once when a player starts to dig it; it takes as long as
  it has to all the same.

### What hangs, and what one climbs: ladders, chains, lanterns and boards

The rigging example has
one of each ([`rigging`](../examples/rigging/src/lib.rs)):

```rust
// A chain of wool that players climb: a rope.
.block(
    CustomBlock::chain("rope", "Rope", include_bytes!("../assets/rope.png"))
        .material(BlockMaterial::Wool)
        .hardness(0.4)
        .climbable(),
)
.block(CustomBlock::ladder("iron_ladder", "Iron Ladder", include_bytes!("../assets/iron_ladder.png")))
.block(CustomBlock::lantern("ember_lantern", "Ember Lantern", include_bytes!("../assets/ember_lantern.png")).light(9))
// A gauge that hangs on a wall and shows how full a chest is.
.block(
    CustomBlock::panel("gauge", "Gauge", include_bytes!("../assets/gauge_empty.png")).property(
        "level",
        [BlockValue::new("empty"), BlockValue::new("full").front(include_bytes!("../assets/gauge_full.png"))],
    ),
)
```

- Ladders, chains and lanterns are vanilla's in all but their look: a ladder hangs on the side of a
  full block, a chain runs along the axis it is placed on and needs no hold, a lantern stands or
  hangs, and all three let water in. Their states are vanilla's too:
  `rigging:iron_ladder[facing=east,waterlogged=false]`, `rigging:rope[axis=y,waterlogged=false]`,
  `rigging:ember_lantern[hanging=true,waterlogged=false]`. They have one picture, no model, no
  properties of their own and no recipes until you add some.
- The pictures of a chain and a lantern are laid out as vanilla's. A chain's first three columns of
  pixels are the links seen from one side, the next three those from the other. A lantern has its
  lid and its glass from the side in the upper left corner (4 by 2 and 6 by 7 pixels), their ends
  below them, and the chain in the columns 12 to 14. The items are flat pictures cut out of these;
  `item_texture(png)` gives another one.
- `climbable()` lets players and mobs climb in a chain, or in a [plant](#plants-and-crops) one block
  high that says so: a vine. A ladder needs no such word.
- A board (`panel`) hangs on the side of a solid block, shows its front to who placed it and drops
  when what it hangs on goes. It may have properties, a front, a model and light like any other
  block, and water stands in it if it says `waterlogs()`. It is three sixteenths of a block deep.
- Java has few places for these, all plugins of a server together: 4 chains, 4 lanterns, 67 looks of
  what one climbs in (a ladder takes 4, a plant one for each of its states) and 39 looks of boards
  for each way they face. In water, ladders share the 25 places of rails. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)). Only chains and ropes that an entity shows are
  not climbed on by Java players: the server's log names them.
- Java players see them as spare states of cave vines, of waxed copper chains and lanterns, and of
  crimson shelves. So a board has two ledges in the way, two sixteenths further out, at its top and
  its foot, as a shelf has.
- On Bedrock a plugin's ladders, ropes and vines are climbed by a part of blocks that Mojang still
  calls experimental, so a server that has any of them turns on the experiment "Upcoming Creator
  Features" for its Bedrock players. This has been tried with scripted clients only.

### Buttons, levers and torches

From the same example:

```rust
.block(CustomBlock::button("brass_button", "Brass Button", include_bytes!("../assets/brass_button.png")).material(BlockMaterial::Metal))
// The picture of the stick, and that of what its foot is cut from.
.block(CustomBlock::lever(
    "belaying_pin",
    "Belaying Pin",
    include_bytes!("../assets/belaying_pin.png"),
    include_bytes!("../assets/belaying_pin_rail.png"),
))
// A torch that is burning or out.
.block(CustomBlock::torch("signal_light", "Signal Light", include_bytes!("../assets/signal_light.png")).property(
    "lit",
    [BlockValue::new("true"), BlockValue::new("false").texture(include_bytes!("../assets/signal_light_out.png")).light(0)],
))
```

- Buttons and levers are vanilla's in all but their look: they go on floors, walls and ceilings, give
  power through what they are on, and drop when that goes or water comes. A button of stone or metal
  works and sounds like vanilla's of stone (for a second, by hand alone), any other like one of oak
  (for a second and a half, and arrows press it too). `on_interact` comes first: cancel it and nothing
  is pressed, or do more than the game does. Their states are vanilla's:
  `rigging:brass_button[face=wall,facing=west,powered=true]`. They are in the block tags vanilla's are
  in, such as `minecraft:buttons`, and have no model and no properties of their own.
- A torch is one block, where vanilla has two: `facing` is `up` for one that stands on the ground, and
  for one on a wall the way it leans, `rigging:signal_light[facing=east,lit=true]`. It breaks at a touch
  and drops when what it is on goes. It has vanilla's light unless you say another, may have properties,
  and shows no flame that flickers and no smoke by itself: [say so](sounds.md#blocks-that-smoke-spark-and-hum),
  `BlockEffect::torch()` is what vanilla's shows.
- A button shows the middle of a picture of what it is made of, as vanilla's do of planks. The
  pictures of a lever's stick and of a torch are laid out as vanilla's: the two columns of pixels in the
  middle, from the seventh row down. The items of levers and torches are flat pictures made of those;
  `item_texture(png)` gives another one.
- There is no end to those Java players can see. On floors and ceilings nine kinds of wooden buttons
  and two of stone are blocks to them, and on ceilings two kinds of levers; on the ground levers and
  torches share the places of [plants](#plants-and-crops); and on walls there is one place for all of
  them. Entities show the others ([room for more blocks](../README.md#room-for-more-blocks)), so on a server with
  several kinds those on walls are entities.
- To a Java player's game those on walls are hooks for strings, those on the ground sugar cane or
  saplings, and buttons on floors other buttons: the line around the one they point at is that of
  those. Real buttons of these kinds on floors and ceilings are shown turned half round on a server
  with such a plugin, which only their grain tells.

### Beds

A bed of your own (API 0.133) needs two pictures, its foot half and its head half from above. Flint
makes the rest: a bed of the form of vanilla's, whose cover hangs down at the sides over a frame of
wood. From [`parlour`](../examples/parlour/src/lib.rs):

```rust
// The foot of the bed is at the bottom of the first picture, the pillow at the top of the second.
.block(CustomBlock::bed("bed", "Quilted Bed", include_bytes!("../assets/quilt.png"), include_bytes!("../assets/pillow.png")))
```

Or give it a [model](machines.md#models-that-turn-and-spin), as [`rigging`](../examples/rigging/src/lib.rs)
does for its hammock. The foot half of that is in its own block (0 to 16), the head half in the one to
the north (-16 to 0), and it has to be in both:

<!-- code: let canvas: &'static [u8] -->
```rust
.block(CustomBlock::bed("hammock", "Hammock", canvas, canvas).model("hammock").material(BlockMaterial::Wool))
```

- It is vanilla's in all but its look: players and villagers sleep in it, the night passes, one comes
  back to it, Java players bounce on it, and it blows up where vanilla's do. So `on_sleep`, `on_wake` and
  `on_set_spawn` tell of it too, and it is in `minecraft:beds`. Its states are vanilla's,
  `parlour:bed[facing=east,occupied=false,part=head]`, it goes as a whole, and it drops once.
- It has no properties of its own, holds no items, has no seats, and no water stands in it. Whatever it looks like, one points at it
  and lies on it nine sixteenths of a block high, so a model looks best with its cloth about there.
- Its item is a flat picture that Flint draws of the bed, or your `item_texture`. One lies in a slot.
- While somebody is in it, Bedrock players see one of vanilla's beds in its place, of the colour nearest
  to the first picture: their game lays nobody down in any other block.
- Java players can see 16 of them, all plugins of a server together, and entities show them any more
  ([room for more blocks](../README.md#room-for-more-blocks)). Games older than 26.2 draw every bed by
  themselves, so they show one of vanilla's of the nearest colour instead.
- Tried with scripted players of both editions; not seen on a Bedrock device yet.

### What a block sounds like

As what it is made of (`material`), or as you say:

```rust
.block(
    CustomBlock::new("bell_stone", "Bell Stone", include_bytes!("../assets/bell_stone.png")).sounds(
        BlockSounds::new()
            .breaks("minecraft:block.bell.resonate") // one of the game's
            .places("gems:chime")                    // or one of your own
            .steps("")                               // or none at all
            .volume(0.6)
            .pitch(1.4),
    ),
)
```

What you leave out stays as it is, but for the volume and the pitch, which are for all of them.
`BlockSounds::all("gems:chime")` is the same sound for everything. `hits` is heard again and again
while somebody digs the block, and `falls` when somebody falls onto it and is hurt. Players of both
editions hear them, but for a Java player's own steps: those sound like steps on the vanilla block
their game shows it as. (With the companion mod, all that a player does to the block themselves
sounds like its material.)

### Blocks that stand in water

Water washes round a vanilla slab or fence; round a block of
yours it does when you say `.waterlogs()`:

```rust
CustomBlock::new("ruby_grate", "Ruby Grate", include_bytes!("../assets/ruby_grate.png"))
    .see_through()
    .waterlogs()
```

- Placed into water the block leaves the water there. Buckets, dispensers and
  `server::place_fluid` fill it, and take the water out again. Broken it leaves its water
  behind, and a piston pushes it dry, as with a vanilla slab.
- Water flows into and out of a rod or a slab. A full cube keeps its water in, as vanilla's
  leaves do, and none flows into it.
- Its id says whether water is in it: `gems:ruby_grate[waterlogged=true]`.
  `block_property(&block, "waterlogged")` reads it, and
  `server::set_block_property(pos, "waterlogged", "true")` changes it. The rest of the block
  stays as it is.
- It is for blocks light goes through: see-through and unseen ones, slabs and rods, and those
  drawn with a model. A solid cube leaves no room for water: it stays dry, with a warning in
  the log.
- The block has each of its states twice, dry and in water. Java has as many places for the
  ones in water as for the dry ones, so this takes nothing from the numbers here.

### Blocks that hold items

`holds` gives a block slots for items, as a chest or a furnace
has them:

```rust
.block(
    CustomBlock::new("crusher", "Gem Crusher", include_bytes!("../assets/crusher.png"))
        .top(include_bytes!("../assets/crusher_top.png"))
        // Two rows that open like a chest: hoppers fill the upper one, empty the lower one.
        .holds(BlockHolds::chest(2).takes(0..9).gives(9..18)),
)
```

- `BlockHolds::chest(rows)` has one to six rows of nine slots. A player who uses the block
  sees them in a chest screen with the block's name on it, and can put anything in and take
  anything out. Answer `Cancel` to `on_interact` to keep it shut.
- `BlockHolds::new(slots)` has 1 to 54 slots that no screen shows: only the plugin, hoppers
  and commands reach them (a funnel, a depot, a machine with a menu of its own).
- `takes` and `gives` name the slots that hoppers, droppers and `insert_item` fill, and that
  hoppers and `extract_item` empty; all of them unless you say. The side does not matter.
- The world keeps the items, the block spills them when it breaks, a comparator reads how
  full it is, `/item` and `/data` work on it, and an item that is renamed on an anvil and
  placed gives its name to the screen. Pistons cannot move the block, as they cannot move a
  chest.
- `server::container(pos)` reads the slots, `set_container_slot` changes one, and `set_container` all of them.

`on_contents_change(pos, block)` tells the plugin that something was put in or taken out, at
the end of the tick and once however much changed, so a machine need not look all the time.
It also comes when the block's chunk comes into play with items in it, after a restart or
`/plugins reload` too: that is when a machine goes on with its work. What plugins change
themselves is not told. The gems example's crusher makes three rubies of each ruby ore:

<!-- code: self.crushing: HashMap<u32, BlockPos>; fn next_ore(slots: &[Option<ItemStack>]) -> Option<usize> { any() }
  -->
```rust
fn on_contents_change(&mut self, pos: BlockPos, block: String) -> Outcome {
    let ready = block.starts_with("gems:crusher") && server::container(pos).is_some_and(|slots| next_ore(&slots).is_some());
    if ready && !self.crushing.values().any(|p| *p == pos) {
        self.crushing.insert(server::schedule(20, 0), pos); // on_timer swaps the ore for rubies
    }
    Outcome::Allow
}
```

A Bedrock game opens a chest screen on a chest only, so that player alone is shown one above
the head while the screen is open, as for [item menus](screens.md#menus-and-the-screen). Its screen
always has three rows or six: slots in rows the block does not have take nothing. Do not give
a block fewer slots in a new version of a plugin: what was in the last ones is lost.

### Blocks that keep data

How fast a machine runs, whose it is, what it has done so far: a
block with `keeps_data` holds what a plugin puts there. It is saved with the world, goes
where the block goes (with a [structure](machines.md#structures-that-move) that moves, with `/clone`)
and is gone when the block breaks, so nothing has to be looked after:

```rust
CustomBlock::new("pedestal", "Pedestal", include_bytes!("../assets/pedestal.png")).keeps_data()

fn on_block_place(&mut self, player: Player, pos: BlockPos, block: String, _face: Direction) -> Outcome {
    if block.starts_with("gems:pedestal") {
        let _ = pos.set_data("owner", &player.uuid);
    }
    Outcome::Allow
}
// Later: pos.data("owner"), pos.remove_data("owner"), server::data_keys(DataHolder::Block(pos))
```

- Blocks that hold items keep data without asking for it, and so do vanilla's chests, signs,
  furnaces and all others that have data of their own. On any other block `set_data` fails.
- Entities keep data the same way: `entity.set_data("tame", "yes")`, for as long as they live.
  Players do not: keep that in `storage` under the player's uuid.
- Keys and values are text. Each plugin sees only its own, and may keep 64 KiB on one block
  or entity. No player's game is sent any of it.
- Pistons cannot push a block that keeps data or holds items.

### Signs of the game

A shop whose offer stands on a sign needs three things: hear what a player writes (`on_sign_change`), give it back in
colours, and read it when somebody clicks:

```rust
fn on_sign_change(&mut self, player: Player, _pos: BlockPos, _front: bool, lines: Vec<String>) -> SignOutcome {
    // (On Bedrock a player can write colours, too: `§1[Buy]`.)
    if !lines[0].ends_with("[Buy]") {
        return SignOutcome::Allow;
    }
    if player.op_level < 2 {
        return SignOutcome::Cancel;
    }
    SignOutcome::Rewrite(vec!["§1[Buy]".into(), lines[1].clone(), lines[2].clone()])
}

fn on_interact(&mut self, player: Player, _hand: Hand, _item: Option<ItemStack>, block: Option<BlockPos>) -> Outcome {
    let lines = block.and_then(|pos| server::sign_lines(pos, false));
    let Some(lines) = lines.filter(|lines| lines[0] == "§1[Buy]") else { return Outcome::Allow };
    player.send_message(&format!("That is {} for {}", lines[1], lines[2]));
    // (Or the game lets them write on it.)
    Outcome::Cancel
}
```

- `set_sign_lines(pos, &["§1[Buy]".into(), "16 bread".into()], false)` writes on a sign that is there, on its back with `true`. In
  JavaScript and Python the front is meant if nothing is said: `server.signLines(pos)`, `server.set_sign_lines(pos, ["§1[Buy]", "16 bread"])`.
- Look at every sign that is written, as above, and a line `§1[Buy]` is always yours.
- [`signs.js`](../js/examples/signs.js) is a whole shop, as a script.
- Dye, glow and wax are in the sign's data: `server::merge_block_data(pos, "{is_waxed:1b}")` keeps players from writing on it.

### Blocks with properties of their own

A machine that glows while it works, a plant that
grows, a valve that is open or shut: `property` gives a block a property with 2 to 16
values, each with the pictures, model and light it has then.

```rust
CustomBlock::new("crusher", "Gem Crusher", include_bytes!("../assets/crusher.png"))
    .top(include_bytes!("../assets/crusher_top.png"))
    .holds(BlockHolds::chest(2).takes(0..9).gives(9..18))
    .property("lit", [
        BlockValue::new("false"),
        BlockValue::new("true")
            .texture(include_bytes!("../assets/crusher_lit.png"))
            .top(include_bytes!("../assets/crusher_top_lit.png"))
            .light(7),
    ])
```

- The block is placed with the first value. `server::set_block_property(pos, "lit", "true")`
  changes it. It stays the same block: the way it is turned, the items it holds, an open
  screen and the redstone it gives stay as they are. (The call works on vanilla's blocks too:
  `("lit", "true")` on a furnace, `("open", "true")` on a door.)
- Its id says which value it has, in events, commands and `server::get_block`:
  `gems:crusher[lit=true]`. `block_property(&block, "lit")` reads it.
- What a value does not say is as the block itself says. The item looks like the first value.
- A block can have several, up to 6: say `property` again for each. It then has a state for
  each way to combine their values, at most 64: `gems:wind_rose[points=east,lit=true]`. What
  two of them say about different sides goes together; where both say something about the
  same side, the model or the light, the later one has the say. Here `points` turns the arrow
  on the top, and `lit` is about the light alone:

  <!-- code: const NORTH: &[u8] = b"1"; const SOUTH: &[u8] = NORTH; const EAST: &[u8] = NORTH; const WEST: &[u8] =
    NORTH; const TO_NORTH: &[u8] = NORTH; const TO_SOUTH: &[u8] = NORTH; const TO_EAST: &[u8] = NORTH; const TO_WEST:
    &[u8] = NORTH -->
  ```rust
  CustomBlock::new("wind_rose", "Wind Rose", include_bytes!("../assets/wind_rose.png"))
      .front(NORTH).back(SOUTH).left(EAST).right(WEST) // a letter on each side
      .property("points", [
          BlockValue::new("north").top(TO_NORTH), BlockValue::new("east").top(TO_EAST),
          BlockValue::new("south").top(TO_SOUTH), BlockValue::new("west").top(TO_WEST),
      ])
      .property("lit", [BlockValue::new("false"), BlockValue::new("true").light(10)])
  ```
- Names are lowercase letters, digits and `_`. `facing`, `axis` and `waterlogged` are taken.
- A block has a state for each value (or each way to combine several properties') in each way it can be turned, and each of them counts
  against the limits below. For something with many looks, such as a gauge's needle, let a
  [model of your own](machines.md#models-that-turn-and-spin) stand on the block instead.

How they reach players, with nothing installed on their side:

- **Bedrock** players get real blocks of their own. The server names them when a player
  joins, with their textures in the same pack as the items, and the game draws them,
  digs them and plays their sounds by itself.
- **Java** players see them through the resource pack. A Java game cannot learn new
  blocks from a server, so each plugin block is shown as a note block state the game
  does not otherwise need, and the pack gives that state the plugin's model. Blocks light
  goes through are shown as spare states of leaves instead (the game lets light through
  those), rods as spare states of waxed lightning rods, slabs as spare states of sculk
  sensors, and stairs, doors, fences and the like as those of vanilla's, which have just those shapes. The real ones of all these keep working and look
  as always.

What follows from that on Java, for a game with nothing installed:

- There are 1,325 spare note block states for solid blocks. A block that turns uses one for each
  way (three for an axis, four or six for a front), times the values of each property of its own.
  Blocks light goes through have 168 states of their own, spare states of leaves; an unseen block
  needs only one of them for each value, whatever ways it turns (an unseen rod one for each axis it
  can lie along). There are as many again of each kind, solid cubes aside, for blocks that
  [stand in water](#blocks-of-your-own). Past those, an entity is a block's look
  ([room for more blocks](../README.md#room-for-more-blocks)).
- A block light goes through is a leaf block to the player's game, which shows in small
  ways: water drips from under it in the rain, a leaf may fall from one now and then
  (never from the first 12 states of a server), the bits that fly when it breaks may be
  tinted green, and walking on it sounds like leaves (grass, for most kinds). With the video option "Cutout
  Leaves" off, the game draws leaves solid, and see-through blocks with them: their
  holes are filled in. An unseen block shows nothing either way. Slabs and rods have
  smaller marks of the kind: they sound like a sculk sensor or copper to walk on, a slab
  gives off a light of 1, and a rod that is the highest thing around sparks in a
  thunderstorm.
- The server does the digging: while a player digs a plugin block the server counts the
  progress with the block's real hardness and tool, shows the cracks and breaks the
  block, because the player's game would dig it like a note block.
- The bits that fly off a fence, wall or pane while it is dug are those of the game's block it is
  shown as. When it breaks, they are its own.
- Walking on a plugin block and hitting it sound like wood (the note block's sounds).
  Placing and breaking sound right, except to a creative player breaking one, who hears
  wood too.
- The server sends the light of a glowing plugin block: the player's game lights its
  world itself, takes the block for a note block, which gives none, and would take the
  glow away again whenever it works out the light around a change close by. So the
  light goes out when the block appears and again after every change near it.
- A player who declined the pack sees note blocks, or leaves for the blocks light goes
  through.

### The optional companion mod

Java players who want plugin blocks to feel like real
blocks can install the Flint companion, a small mod for Fabric and NeoForge (`companion/` in Flint's
repository; it needs one of the two and nothing else). The server sends every Java player
a table of its plugin blocks while they join; a game without the mod drops it unread,
and the mod answers it. From then on that player's game knows which states are which plugin
blocks: it digs them itself at their real speed with the right tools
(the server still checks the time a dig took, as for any block), plays their own step,
hit, place and break sounds (those of their material), lights them itself, gives them their own
shape where Java lends them a block of another (one aims at the lever, not at the sugar
cane it is shown as), and lets no
leaves fall and no sparks fly from the ones light goes through. The plugin does nothing for this: the same block definition serves all three kinds of
player. The mod changes nothing on other servers and adds nothing to the game's
registries; it still shows the blocks through the pack, so a player with the mod who
declines the pack sees note blocks that dig like the plugin's blocks.

Good to know:

- Blocks are fixed when the server starts, like items. A world remembers a plugin block
  by name: start the server without the plugin and its blocks stay in the world, as said
  in [Running plugins](../README.md#running-plugins).
- A block that breaks a rule (the rules for items, and light above 15) is left out with
  an error in the log. A block told to drop an item nobody knows drops itself instead,
  also with an error. Vanilla items are named in full: `minecraft:diamond`.
- A solid block whose picture has clear places gets a warning in the log: it probably
  wants `see_through()`.
- Checked so far with scripted clients of both editions: they place the blocks (a block
  that turns facing them), read the states and ids the server sends, dig them and
  collect the drops, and one plays the
  companion mod's part (reads the table, answers, digs at the real speed). They were
  seen in the real Java game, without the mod. The Bedrock block definitions follow the form the
  official server uses for its own blocks and, for the ones light goes through, for an
  add-on's blocks, not a custom block seen working in a game.

### Furniture: blocks larger than a block, and seats

A table two blocks long, a wardrobe, a statue, a large machine: a block with a
[model](machines.md#models-that-turn-and-spin) can take more places than its own (API 0.105). `takes` says
how far each of the others is from it, -1 to 1 to the east, up and to the south, as the model
stands as made: with its front to the north, so that the east is to the left of who looks at it.

```rust
CustomBlock::new("sofa", "Sofa", include_bytes!("../assets/cloth.png"))
    .model("sofa") // 32 sixteenths wide
    .turns(BlockTurn::Horizontal)
    .takes(&[(1, 0, 0)])
    .seat(0.5, 0.45, 0.4)
    .seat(1.5, 0.45, 0.4)
```

It is one block with one item, and Flint does what is to be done for that:

- It is placed where there is room for all of it: with one of its lowest places on the ground that
  was clicked (its own, if there is room for the others then), or its highest under a ceiling.
- Whichever of its places is dug, blown up or replaced, it goes as a whole and drops once. Pistons
  do not move it.
- Its model goes over all its places, so it can be up to three blocks wide each way. A picture
  shows again in every block a box goes through, unless the face has a `uv` of its own.
- In a slot it is a picture that Flint draws of the model, or your `item_texture`.
- Players walk against a full cube in each of its places. Name those the model fills: the others
  may stay out (the space under a table's end, say, cannot be walked through if you name it).

In the world each place is a block with the property `part`: `0` is its own, `1` the first of the
list and so on. All that belongs to the block is in the first one: its data, its items, the
redstone it gives. Every event tells of that one, whichever was clicked, and the calls about data,
items and redstone find it from any of them, so most plugins never look at `part`.
`server::whole_block(pos)` tells all its places, and `server::set_block` puts it down whole (over
whatever is there). Only `on_block_place` is asked for each place, so that protected land stays
protected.

**Seats.** Any block can have up to 16, of one place or several: `seat(x, y, z)` is a point in
blocks from the lower corner of its own place, where whoever sits has their seat. A right click
without sneaking takes the free seat nearest to it, and sneaking gets up again, to a free place
before the block or beside it. They look to the block's front as they sit down; `seat_turned(x, y, z,
180.0)` is a seat that looks the other way, for a table with a bench on both sides. A block that opens
(`holds`) opens instead. What a plugin can do:

- `server::sit_down(entity, pos, 0)` seats a player or a mob, `server::sitters(pos)` tells who sits
  on each seat, and `server::dismount(entity)` has them get up. On anything else, stairs or the ground, they sit with
  [`sit_at`](players.md#sitting-lying-down-crawling).
- Who sits rides something nobody sees, so `on_mount` is asked first and can say no, and
  `on_dismount` tells that they got up. It is gone when they do, and never saved: whoever leaves the
  game sitting comes back standing beside the block.

On Java the whole model is drawn at the first place, and the others are barriers, which look like
nothing; the server does the digging. On Bedrock each place draws its part of the model. The example
[`parlour`](../examples/parlour/src/lib.rs) has a table, a sofa, an armchair, a wardrobe, a clock and a
statue, and has creatures sit down beside you.

## Plants and crops

A flower, a sapling, a mushroom, a crop: `CustomBlock::plant` makes a block that is two
crossed sheets with its picture on them. Nobody bumps into it, it breaks at a touch, and it
comes off by itself when what it stands on is gone or water reaches it.

```rust
// A flower: it stands where the game's own do.
CustomBlock::plant("ruby_rose", "Ruby Rose", include_bytes!("../assets/ruby_rose.png")).light(3)

// A crop: planted with seeds on farmland, ripe after a while, and the seeds come back.
CustomBlock::plant("ruby_wheat", "Ruby Seeds", include_bytes!("../assets/ruby_wheat_0.png"))
    .item_texture(include_bytes!("../assets/ruby_seeds.png"))
    .grows_on(["minecraft:farmland"])
    .property("age", [
        BlockValue::new("0"),
        BlockValue::new("1").texture(include_bytes!("../assets/ruby_wheat_1.png")),
        BlockValue::new("2").texture(include_bytes!("../assets/ruby_wheat_2.png"))
            .drops("gems:ruby", 1, 2)
            .drops("gems:ruby_wheat", 1, 3),
    ])
    .grows("age", 8)
    .least_light(9)
    .bone_meal()

// Two blocks high: the picture of the lower one, and that of the upper one, which its item has too.
CustomBlock::tall_plant(
    "ruby_rose_bush",
    "Ruby Rose Bush",
    include_bytes!("../assets/ruby_rose_bush.png"),
    include_bytes!("../assets/ruby_rose_bush_top.png"),
)
.bone_meal_multiplies()
```

- `grows_on` names the blocks it can stand on, vanilla's, your own (`gems:ruby_soil`) or all in
  a `#tag`. Without it that is `#minecraft:supports_vegetation`: grass, dirt and farmland. (The
  game's tag `minecraft:dirt` has no grass blocks in it.) Commands and data packs' features ask
  the same question, so land you make with `LandAddition` has no flowers on stone.
  A plant that can stand on farmland keeps it from turning back to dirt.
- `replaceable()` lets another block be put right in its place, as with short grass.
- The item is a flat picture: the plant's, or the one `item_texture` gives (as for any block).
- `grows(property, one_in)` lets a block go through the values of one of its
  [properties](#blocks-of-your-own) by itself, from each to the next up to the last. A block
  gets a random tick every 68 seconds on average (the game rule `random_tick_speed`), and at one in
  `one_in` of those it takes a step. `least_light` is what it needs for that (vanilla's crops
  want 9), and `bone_meal()` lets bone meal help. Any block can grow, not only a plant.
  `server::set_block_property` changes its age as well, and never waits for light.
- `tall_plant` is two blocks high, as the game's rose bush is. Placing it puts both there if
  there is room, and when one goes so does the other, with one drop for both. Its property `half`
  is `lower` or `upper`: a plugin that places one by itself sets `gems:ruby_rose_bush[half=lower]`
  and, above it, `gems:ruby_rose_bush[half=upper]`. In a data pack's feature a `minecraft:simple_block`
  places both. A tall plant has no properties of its own, no model, and does not grow; a sapling
  can grow into one (a template of the two blocks as its tree).
- On a plant that does not grow, `bone_meal_turns_into(id)` says which other plant bone meal makes
  of it, vanilla's or yours, as short grass becomes tall grass, and `bone_meal_multiplies()` lets its
  item drop once more, as with the game's rose bush.
- `drops` on a value says what the block drops then, in place of its own drops: say it once for
  each item (the plant's own id is its seeds). `drops_nothing()` is for one picked too early.
- A plant can have a [model](machines.md#models-that-turn-and-spin), light, tags, redstone and data like any other
  block. It cannot turn, hold items or stand in water, and its material, hardness and tool do
  not matter: it sounds like grass and burns like a flower.
- **Java** players see a plant as a state of a vanilla one that their game does not need:
  sugar canes of other ages, saplings, then tripwires that hang free. There are 72 of those,
  and a plant takes one for each way to combine the values of its properties, and a tall one two,
  so that is 72 flowers or 18 crops with four ages. An entity shows any more
  ([room for more blocks](../README.md#room-for-more-blocks)). The
  first 24 sound like grass to break, the others like stone; the real canes, saplings and
  tripwires keep working and look as always. **Bedrock** players get real plants of
  the plugin's, as many as there are.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

## Trees

A tree of your own is a log, leaves and a sapling, and the tree itself:

```rust
Content::new()
    .block(
        CustomBlock::new("ruby_log", "Ruby Log", include_bytes!("../assets/ruby_log.png"))
            .top(include_bytes!("../assets/ruby_log_top.png"))
            .bottom(include_bytes!("../assets/ruby_log_top.png"))
            .turns(BlockTurn::Axis)
            .material(BlockMaterial::Wood),
    )
    // The game's rules go by its tags: this makes the log a trunk that leaves hold on to.
    // (`logs_that_burn` is in `logs`, and the recipes for charcoal and campfires ask for its items.)
    .tag(TagKind::Block, "minecraft:logs_that_burn", &["gems:ruby_log"])
    .tag(TagKind::Item, "minecraft:logs_that_burn", &["gems:ruby_log"])
    .block(
        CustomBlock::leaves("ruby_leaves", "Ruby Leaves", include_bytes!("../assets/ruby_leaves.png"))
            .may_drop("gems:ruby_sapling", 0.05),
    )
    .block(
        CustomBlock::sapling("ruby_sapling", "Ruby Sapling", include_bytes!("../assets/ruby_sapling.png"), Tree::feature("gems:ruby_tree"))
            .big_tree(Tree::feature("gems:big_ruby_tree"), 1),
    )
    // The trees, as a data pack writes them (`minecraft:tree`).
    .world_file("gems/worldgen/feature/ruby_tree.json", include_str!("../assets/ruby_tree.json"))
    .world_file("gems/worldgen/feature/big_ruby_tree.json", include_str!("../assets/big_ruby_tree.json"))
```

- **A sapling** is a [plant](#plants-and-crops), so `grows_on` says where it stands, and it can
  go through a few looks first (`grows`). Then it turns into its tree as vanilla's do: at one in
  14 random ticks (`turns_into_tree(n)` for another number), in a light of 9 or more
  (`least_light`), and with bone meal in 45 of 100 cases. If there is no room it stays a sapling.
- `or_tree(tree, weight)` adds another tree that it becomes `weight` times as often as the first,
  and `big_tree(tree, weight)` one that four saplings in a square become.
- **A tree** is a `Tree::feature`, one of the game's (`minecraft:cherry`) or of a data pack file
  of yours, or a `Tree::template`: a file (`gems/structure/ruby_tree.nbt`), or what your plugin
  saved with [`template::save`](land.md#templates-trees-and-structures). A template is turned any way by
  chance, stands with the middle of its lowest layer where the sapling was, and grows only where all of its
  blocks find air, leaves or plants. It is at most 32 blocks wide.
- **Leaves** go away by themselves, at a random tick, when no block of the tag `minecraft:logs` is
  within six blocks, from leaves to leaves, vanilla's too. The game's own leaves do not hold on
  through yours. Those a player places stay: they have a property `persistent`, `true` for those.
  They drop only what you say, and shears and Silk Touch take them whole. A hoe digs them quickly.
- In the block tags the leaves are where oak leaves are, and the sapling where oak saplings are.
- Let trees grow in new land with [`LandAddition::surface`](land.md#ores-and-plants-in-the-land), as
  the gems example does in birch forests, or put one down at any time with `server::place_feature`.
- Leaves take two of Java's places for blocks light goes through, and a sapling one of those for
  plants.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.

## Liquids of your own

Honey, oil, acid: `CustomBlock::fluid` makes a block that flows. From
[`vats`](../examples/vats/src/lib.rs):

<!-- code: const HONEY: &str = "" -->
```rust
.block(
    CustomBlock::fluid("honey", "Honey", include_bytes!("../assets/honey.png"))
        .pace(20)
        .reach(3)
        .hardens("minecraft:water", "minecraft:honeycomb_block")
        .hardens("minecraft:lava", "minecraft:magma_block"),
)
.block(
    CustomBlock::fluid("acid", "Acid", include_bytes!("../assets/acid.png"))
        .bucket_name("Bucket of Acid")
        .reach(5)
        .light(7)
        .hardens(HONEY, "minecraft:slime_block"),
)
```

- **It flows as water does**: down wherever it can, towards the nearest drop, round corners and
  through gaps, and dries up without its source. `pace` says how many ticks it takes for each
  block (5 for water, 30 for lava), `reach` how many blocks it goes on level ground (7 and 3), and
  with `renews()` a place between two sources becomes one too, as with water.
- **Where it meets another fluid** it turns into the block you name with `hardens`, whichever of
  the two came first: vanilla's water and lava, or another plugin's liquid by its id. What you
  do not name it stops at.
- **Its item is a bucket of it**, with the block's id. Players pour it out and take it up again
  with an empty bucket, dispensers do both, creative players find it with the items, and used in
  a recipe it leaves an empty bucket. Without `item_texture(png)` Flint draws a bucket with
  the liquid's own colour in it.
- **Whoever is in it swims** where it is deep, floats, holds their breath and stops burning, as in
  water, and wades through what flows or falls. What else it does is for you to say.
  `on_fluid_touch` tells within half a second who got in, and again every half second:

  <!-- code: const ACID: &str = "vats:acid"; impl Shown { fn dissolve(&mut self, entity: &Entity, item: &ItemStack) {} }
    -->
  ```rust
  fn on_fluid_touch(&mut self, entity: Entity, _pos: BlockPos, fluid: String, eyes: bool) -> Outcome {
      match (fluid.as_str(), &entity.item) {
          (ACID, Some(item)) => self.dissolve(&entity, item),
          // Twice as bad for who is in over their head.
          (ACID, None) => _ = entity.damage(if eyes { 4.0 } else { 2.0 }),
          _ => {}
      }
      Outcome::Allow
  }
  ```

- **For your code** it is a block with water's property: `vats:honey[level=0]` is a source, 1 to 7
  flow (1 is the most), 8 falls, and 9 is a source with more of it on top. `get_fluid`,
  `take_fluid` and `place_fluid` know it by its id, so a pump that moves water moves honey too.
- **How it looks:** `texture` is the liquid itself, and `top(png)` another picture for its
  surface. It goes down in steps where vanilla's water slopes, and its picture stands still. Give it
  no see-through places: there is water behind it in the deep parts, and who dives sees blue. It
  has no shape, model, turns, properties or items of its own.
- **Java** players can see 12 liquids with a look of their own, all plugins of a server together.
  The rest look like water to them. What flows is shown on the same room as rugs, plates and rails,
  a liquid taking 8 of the 76 looks there. They see the deep parts as the tip of a kelp and the rest
  as a pressed plate, and aim at it as at those: a click on it reaches what is behind it all the
  same. **Bedrock** players see as many as there are, and look right through them.
- Liquids that new land comes with (a data pack's lake) flow once something next to them changes.
- Checked with unit tests and scripted clients of both editions, and seen in the real Java game, not yet in a real Bedrock game.
