# Machines and structures

*A chapter of the [guide to Flint's plugins](../README.md).*

## Models that turn and spin

A model is a shape of your own put into the world on its own, not as a block: a shaft, a
cog, a wheel, a fan blade. It can stand any way and spin round an axle, smoothly, on both
editions, with nothing installed. Machines are made of a block that does the work and
models that show it moving.

Make the shape in [Blockbench](https://www.blockbench.net) as a Java block model and
export it (File, Export, Export Block/Item Model): boxes from `[0, 0, 0]` to
`[16, 16, 16]` for one block (-16 to 32 allowed), each face naming a picture as
`#key`. Declare it in `content` with the pictures by those keys:

```rust
.model(
    CustomModel::new("cog", include_str!("../assets/cog.json"))
        .texture("ruby", include_bytes!("../assets/ruby_block.png"))
        .texture("axle", include_bytes!("../assets/gem_cutter.png")),
)
```

Then put it where it goes and set it spinning:

<!-- code: let x: i32; let y: i32; let z: i32; let location: Location -->
```rust
// The middle of the model goes at `at`. Made lying flat (its axle up), it is turned to
// lie east-west, as a log placed against the side of a block does.
let at = Location { x: x as f64 + 0.5, y: y as f64 + 0.5, z: z as f64 + 0.5, ..location };
let cog = server::spawn_model("gems:cog", at, ModelPose::along(ModelAxis::X))?;
// 18 degrees a tick (a turn a second) round its own axle: the y of the shape as made.
server::spin_model(cog, ModelAxis::Y, 18.0)?;
// Later: a new pose, at once, keeping the spin; 0 stops it.
server::pose_model(cog, ModelPose::facing(Direction::Up))?;
server::spin_model(cog, ModelAxis::Y, 0.0)?;
```

- **The pose** turns the model as a block state turns its block model: `x` degrees round
  the east-west line (90 turns its north side down), then `y` round the vertical (90
  turns north to east). `ModelPose::along(axis)` lays a model made standing up along an
  axis, as a log; `ModelPose::facing(direction)` turns one made facing north to face a
  way, as a dispenser.
- **The spin** is degrees a tick (-360 to 360) round the model's own `x`, `y` or `z` as
  you made it, before the pose turns it. The model keeps spinning by itself until you
  stop it, also after a restart; a model that stops stands as it was posed.
- The model is an entity: `spawn_model` returns its id, `remove_entity` takes it away,
  `entities_near` finds it again (its kind is `minecraft:item_display`), and the world
  keeps it. Only the plugin that declared a model may put it into the world, pose it or
  spin it. Nothing collides with it and it cannot be hit.
- Java players see an item display holding the model (the server's resource pack has
  it), which the server turns; a spinning one is sent a few ticks ahead and the client
  glides there, so spinning costs one small packet every few ticks. Bedrock players see
  an entity type of the plugin's own (`gems:cog`) that the Bedrock pack draws, and their
  game spins it by itself from the speed the server gives it.
- A model may be drawn larger or smaller than a block: give it a scale with
  `merge_entity_data(id, "{transformation:{scale:[4f,4f,4f]}}")`. Bedrock's entities have one
  size for every direction, so they take the middle number (up and down). Players on both
  editions then see the same size, and one model can stand for a picture many blocks wide.
- It may also stand off its entity's place, and glide there: give it a translation and the
  ticks it takes, as for any Java display:
  `{start_interpolation:0,interpolation_duration:10,transformation:{translation:[0f,2f,0f]}}`.
  Both editions draw the way there by themselves, and the server does such a change quickly, so
  a plugin can keep many hundred models moving with a few changes a second each. Turn one at
  once with `Rotation` (without a `teleport_duration`). Bedrock leaves out other changes of the
  transformation (its own rotations, or a size that is not the same in every direction).
- Say how far such a model is seen from its entity's place, or a very large one: `"flint:reach": 40` beside the
  `elements` in its JSON, in blocks (2 without it, 4096 at most). Bedrock does not draw a model while nothing within that
  reach is in view, wherever its translation has put it. Java draws it in any case. (Not yet seen on a Bedrock device.)
- Models whose names differ only in a number at the end (`wave0`, `wave1`, up to 64 of them) are
  one family: a model can go from one of them to another by getting the other's `item`
  (`entity_data` of one that shows it) without vanishing for a moment on Bedrock.
- Pictures may be half see-through, as water or coloured glass is; both editions blend them
  with what is behind.
- A model is lit by the block its middle is in. Inside a solid block it is drawn dark on
  Java, so make the block of a machine `unseen()` or `see_through()` when the model stands
  in its place (the gems example's drive shaft), or put the model beside it (its gem
  cutter's cog).
- Up to 512 models in all, with 256 boxes and 16 pictures each (square PNG, 8x8 to
  256x256, or [one that moves](blocks.md#pictures-that-move)). A box may be turned up to 45 degrees round one axis, as in Java models.
  Bedrock does not draw pictures turned by a quarter turn on a face.
- Checked so far with scripted clients of both editions: Java gets the display, the
  pack's files and rotations a quarter turn apart every five ticks; Bedrock gets the
  entity type in its list, the properties, the pack's files and the entity with its
  pose and spin. Seen in the real Java game, not yet in a real Bedrock game; the Bedrock geometry's
  directions follow Mojang's sample models and Blockbench's export. On Bedrock a spin
  that changes speed jumps to a new angle.

## Machines

A machine is a block of your own that does something to the world: `on_redstone` or a timer
starts it, a model shows it moving, and these calls do the work. A drill, for one, digs the
block in front of it and puts what it drops into the chest behind it:

<!-- code: let facing: Direction; self.progress: f32 -->
```rust
let front = pos.next(facing); // facing: Direction::facing(&block), from the block's state
let there = server::get_block(front);
let Some(info) = server::get_block_info(&there) else { return Ok(()) };
if info.replaceable || info.hardness < 0.0 {
    return Ok(()); // air, water or grass; or bedrock
}

// Each time the timer fires, a little further: everyone near sees the cracks grow.
self.progress += 4.0 / (info.hardness * 5.0).max(1.0);
if self.progress < 1.0 {
    server::show_cracks(front, Some(self.progress))?;
} else if server::break_block(front, true) {
    for lying in server::entities_near(front.center(), 0.8) {
        let Some(item) = lying.item else { continue };
        // Through the side of the chest that looks at the machine.
        let left = server::insert_item(pos.next(facing.opposite()), &item, Some(facing))?;
        server::set_item_entity(lying.id, &left.unwrap_or(ItemStack { count: 0, ..item }))?;
    }
}
```

- **What a block is like:** `get_block_info` gives the hardness (as vanilla counts it), the
  blast resistance, the light, the kind of tool that digs it and the least level that gets
  its drops, and whether it is solid, fills its whole space, or gives way to a block placed
  there. It takes any block id or state, a plugin's own too.
- **Cracks:** `show_cracks(pos, Some(progress))` with 0 to 1; there are ten steps, and calls
  in between send nothing. `None` takes them away, and so does the block changing. Without a
  call for 20 seconds they go too, so a machine that digs slowly should call now and then.
  They are only a look: `break_block` breaks the block.
- **Items in and out:** `insert_item(pos, &item, side)` puts items where a hopper would and
  returns what did not fit; `extract_item(pos, id, count, side)` takes up to a stack of one
  item out and returns it. `side` is the side of the block they go through, which matters
  for furnaces (ore from above, fuel from the sides, results out below), brewing stands and
  the like; `None` uses any slot. Double chests, and chest and hopper minecarts that stand
  there, work as well. With `None` a machine also does what a hand does and a hopper cannot:
  it puts food on a campfire and a book on a lectern, and takes them off again. A disc put
  into a jukebox plays. Both fail where nothing holds items.
- **Water, lava and [plugins' liquids](blocks.md#liquids-of-your-own):** `get_fluid(pos)` tells which is there, whether it is a
  source, how high it stands and which way it pushes: a water wheel turns with
  `fluid.flow`, which has length 1 and is all 0 in still water. `take_fluid(pos)` takes a
  source as an empty bucket does and says what it was; `place_fluid(pos, "minecraft:water")`
  pours one out as a full bucket does, and answers `false` when there is no room or the place
  is full already. That is a pump, with nothing lost on the way:

  <!-- code: let from: BlockPos; let to: BlockPos -->
  ```rust
  if let Some(fluid) = server::take_fluid(from) {
      if server::place_fluid(to, &fluid) != Ok(true) {
          let _ = server::place_fluid(from, &fluid); // no room: back where it was
      }
  }
  ```

  The water in a block that stands in water counts, a cauldron's does not (that is a block:
  `minecraft:water_cauldron[level=3]`).
- **Looking along a line:** `raycast` for a laser, a deployer or a sensor: it stops at
  blocks by their outline, at fluids, at entities by their hitbox, or at whichever of them
  comes first. `ignore` names one entity it goes through. For what a player points at use
  `Player::looking_at(range)`.
- `Direction` has `step()`, `opposite()` and `name()`, `BlockPos` has `next(direction)`, and
  a `BlockPos` can be the key of a map.
- Checked so far with tests on the server and scripted clients of both editions. A Bedrock
  game moves cracks on by itself, so the server tells it the pace the machine has kept;
  one whose speed changes a lot is up to a step ahead or behind for a moment.

### Where your machines are

A machine gets into the world in many ways: a player places it, `/setblock` or `/fill` does, a building
or another plugin brings it along, a piston pushes it, it was there last year. And it goes in as many.
Instead of an event for each of these, follow the blocks:

<!-- code: self.machines: HashMap<BlockPos, String> -->
```rust
fn enable() -> Result<Self, String> {
    server::follow_blocks(&["sprinkler:sprinkler"], true)?;
    Ok(Self::default())
}

fn on_followed_blocks(&mut self, blocks: Vec<FollowedBlock>) -> Outcome {
    for b in blocks {
        match b.news {
            // It is there now, or its chunk came into play. / Its state is another one (`true` above).
            BlockNews::Here | BlockNews::Turned => _ = self.machines.insert(b.pos, b.block),
            // It is not there any more. / Its chunk left play.
            BlockNews::Gone | BlockNews::Away => _ = self.machines.remove(&b.pos),
        }
    }
    Outcome::Allow
}
```

- That is all there is to it: `machines` holds every one of them in the land that is in play, with its
  state, after a restart and after `/plugins reload` too. A list in a file is not needed, and what a
  machine has to remember is best kept on its block (`BlockPos::set_data`).
- Kinds are ids of blocks, yours, the game's or another plugin's, and block tags (`#minecraft:beds`).
  Another call takes the place of the one before; with an empty list you hear of nothing any more.
- It is told at the beginning of the next tick, before the timers, as things are then: what came and
  went within one tick is not among it, and nothing is told twice. What you do yourself is told as
  well. With `false` you do not hear of a block that only turns into another state of its own: say so
  if your plugin changes the states of many machines all the time and has no use for it.
- It is for blocks that stand here and there, not for stone: a plugin can follow 100,000 at a time. One
  that has more is told of none from then on, and the log says so. While nobody follows blocks this costs
  nothing, and else next to nothing for all the other blocks that change.
- To *stop* something from changing a block, use the events that ask: `on_block_place`,
  `on_block_break`, `on_block_change`, `on_piston`, `on_explode`.

The example [`sprinkler`](../examples/sprinkler/src/lib.rs) is a machine that keeps fields wet, in some
hundred lines.

## Structures that move

Blocks of the world can be picked up as one piece, moved and turned, and put down again: a
lift, a drawbridge, a door that swings open, a sail, a train. Any block goes, vanilla or a
plugin's own, and what it holds goes with it: a chest keeps its items, a machine its data.

<!-- code: let platform: Vec<BlockPos>; let middle: BlockPos -->
```rust
// A platform goes up ten blocks in four seconds. `middle` is the block it turns round.
let id = server::lift_structure(&platform, middle)?; // platform: Vec<BlockPos>
let to = Vec3 { x: middle.x as f64 + 0.5, y: middle.y as f64 + 10.5, z: middle.z as f64 + 0.5 };
server::move_structure(id, to, Turn::NONE, 80)?;
```

```rust
fn on_structure_arrive(&mut self, id: i32) -> Outcome {
    if let Err(why) = server::land_structure(id) {
        info!("the platform cannot be put down: {why}"); // something is in its way
    }
    Outcome::Allow
}
```

- **Make one** with `lift_structure(blocks, middle)`, which takes blocks out of the world, or
  with `spawn_structure(blocks, at)`, which makes one out of nothing
  (`StructureBlock::new(0, 1, 0, "minecraft:oak_log[axis=x]")`, counted from the middle). Up to
  2048 blocks. What was fixed to a block that is picked up (a torch, a carpet) falls off unless
  it is picked up too, and water that stood in a block stays behind.
- **Send it somewhere** with `move_structure(id, to, turn, ticks)`: evenly, and the short way
  round. `on_structure_arrive` tells you when it is there. With 0 ticks it is there at once,
  and there is no event.
- **Keep it moving** with `drive_structure(id, motion)`:
  `StructureMotion::turning(Direction::Up, 2.0)` turns it two degrees a tick,
  `StructureMotion::going(Direction::East, 0.1)` takes it two blocks a second, and
  `StructureMotion { velocity, axis, degrees }` does both. `StructureMotion::STILL` stops it.
- **A turn** is `Turn::about(line, degrees)`, anticlockwise for who looks at it from where the
  line points to: `Turn::about(Direction::Up, 90.0)` turns north to west. `a.then(b)` is one
  turn and then another, `turn.apply(point)` turns a point. It is counted from how the blocks
  were picked up, not from how the structure stands now.
- **Put it down** with `land_structure(id)`. Each block goes to the nearest place, turned the
  nearest way it can stand: logs lie down, stairs and furnaces face the new way. Grass and
  water make way. When another block is in the way nothing is put down and the structure
  stays, so you can send it back, as the gems example does.
- It is one entity, so `remove_entity` takes it away (**with all it holds**), and the world
  keeps it. It goes on moving after a restart, but its id is a new one: keep the `uuid`
  that `get_entity` gives, and find it again among `structures()`. It waits where the
  world ahead of it is not loaded.
- **Players and mobs pass through it** unless you make it solid, see below. Its blocks do
  nothing by themselves until they are put down: no redstone, no hoppers, no screens. A plugin
  can make them do something, see [further below](#clicks-and-chests-on-the-way), and hoppers of
  the world can [fill and empty](#shots-and-hoppers) its chests.
- Java players see it move and turn smoothly, for one small packet every five ticks however
  many blocks it has, and one more for each block while it turns. Bedrock cannot show a block
  at any angle but its own: there each block goes round the middle but stands the nearest
  quarter turn, and every block is moved on its own, ten times a second, so keep the big
  ones for Java or for short ways.
- Only blocks one could see are sent (not those shut in on all six sides). Signs, chests, beds
  and other blocks that a game draws in a way of its own may show plain or not at all while
  they move.
- Seen in the official Java game: lifted, moved, turned and put down. On Bedrock checked with
  scripted clients only.

### Lifts, ships and trains

`set_structure_solid(id, true)` makes a structure as solid as the world: players, mobs and
items stand on it, bump into it and go along as it moves.

<!-- code: let platform: Vec<BlockPos>; let middle: BlockPos; let up: Vec3 -->
```rust
let lift = server::lift_structure(&platform, middle)?;
server::set_structure_solid(lift, true)?;
server::move_structure(lift, up, Turn::NONE, 60)?;
```

<!-- code: let ship: i32 -->
```rust
// Off it goes once somebody is on board.
let aboard = server::structure_standing(ship).iter().any(|&id| server::get_player(id).is_some());
if aboard {
    server::drive_structure(ship, StructureMotion::going(Direction::North, 0.3))?;
}
```

- Players walk, jump and sneak on it as on the ground, however it goes: sideways, up, down,
  round, or all at once. One that comes up from below picks them up, and its walls push them. It
  carries players up by at most half a block a tick (ten blocks a second), and any other way as
  fast as it goes.
- Make it solid in the same event that lifts it: whoever stood on the blocks stands on the
  structure then, and on the blocks again once it is put down.
- `structure_standing(id)` says who is on it: the entity ids of players, mobs and items, also of
  who has just jumped.
- Whole blocks are solid as they are. Others are as solid as the halves of a block they fill (a
  slab, stairs, a chest), a fence or a wall is a block and a half high, and carpets, plates,
  torches and plants are not solid. While it turns, its blocks are upright cubes round where they
  are, so walls are a bit rough then, and it has to turn round an upright line for anyone to stay
  on it.
- A player's view does not turn with it.
- Mobs find their way on it: round its walls and through its doorways while it goes and turns, aboard from a
  quay that is level with its deck (or half a block apart) and ashore again, and pets appear next to
  their owner on it. A place on it that you [send a mob to](mobs.md#guards-and-companions) goes along with
  it, also those of a task. For all else they see the world's blocks only: nobody opens a door of it
  or eats its grass. While it lies askew, zombies and villagers pass a doorway one block wide, but cows need two
  blocks. One that leans over by more than 30 degrees has no floor of its own to them.
- What is shot or thrown [hits it](#shots-and-hoppers).
- It is saved with the structure, and costs little: each player near one gets an unseen box for
  each block close to them, up to 160, and nobody else gets any.
- **Java:** walked, jumped and ridden on in the official game, at up to ten blocks a second in
  each direction. **Bedrock:** its blocks are said to be as solid as boats, and players are taken
  along by their speed, so they may slip a little when it starts, stops or turns, and stay behind
  when they jump on a fast one. That was tried with scripted clients only.

### Clicks and chests on the way

A `StructurePos` is one block of a structure: the structure's entity id, and the place as it
was before any turn, counted from the block the structure turns round. With it a plugin
changes the block, reaches into it, and knows it again in a click, wherever the structure is
by then and however it stands.

<!-- code: let cart: i32 -->
```rust
let lever = StructurePos::new(cart, 1, 1, 0);
let barrel = StructurePos::new(cart, -1, 1, 0);
server::set_structure_clicks(cart, &StructureClicks::These(vec![lever, barrel]))?;
barrel.insert(&ItemStack::new("minecraft:coal", 16))?;
```

```rust
fn on_structure_click(&mut self, player: Player, click: StructureClick) -> Outcome {
    let pos = click.target.pos;
    if click.target.block.starts_with("minecraft:lever") {
        // Off it goes, two blocks a second.
        let _ = pos.set_block("minecraft:lever[face=floor,facing=east,powered=true]");
        let _ = server::drive_structure(pos.structure, StructureMotion::going(Direction::East, 0.1));
    } else if let Ok(Some(item)) = pos.extract(None, 1) {
        let _ = player.give_stack(&item);
    }
    Outcome::Allow
}
```

- **Clicks:** `set_structure_clicks(id, ...)` says which blocks take them: `These(places)`,
  `All`, or `None` as for a new structure. It is saved with the structure. The event says
  which block and which side of it (`target.pos`, `target.face`, both before any turn), where
  in the world, how far away, which button (`attack`: the one that hits and digs) and which
  hand. A button that is held down clicks again and again, as on a lever in the world.
- A player reaches as far as for blocks of the world. What is behind a block of the world or
  behind another block of a structure is out of reach.
- A block that takes clicks takes them all: a player who looks at one from near can't eat,
  draw a bow or place a block behind it. So let only the ones that do something take them.
- **What a player looks at:** `player.target_structure(range)`, and
  `server::raycast_structures(start, direction, distance)` for any line. These find every
  block, whether it takes clicks or not.
- **Changes:** `pos.block()`, `pos.set_block("minecraft:lever[...]")`, which adds one where
  there is none, and `pos.remove_block()`. A block of the same kind keeps what it holds. A
  change of a block's state is one small packet; adding or removing one sends all of the
  blocks again, so do that seldom with big ones.
- **What they hold:** `pos.items()`, `pos.insert(&item)` and `pos.extract(kind, count)` work as
  `insert_item` and `extract_item` do in the world, by the rules hoppers follow, and with
  `server::structure_insert(pos, &item, Some(side))` from one side. `set_structure_slot` sets a slot,
  `structure_data` and `merge_structure_data` read and change the rest (the words on a sign).
  Your own data on blocks goes along: `pos.data("owner")`, `pos.set_data(...)`.
- **Where a point of it is** right now: `pos.center()`, or `server::structure_point(id, point)`
  for any point, to put particles or sounds there.
- For players of both editions each clickable block near them is an unseen entity just big
  enough to click on, for that player alone and only while the block is in reach. Structures
  with clicks nobody is near cost next to nothing.

### Shots and hoppers

What is shot or thrown hits a solid structure as it hits blocks of the world: snowballs burst,
fireballs go off, an ender pearl takes its thrower there, and arrows and tridents stick in it, go
along and turn with it, and can be picked up. Its blocks do nothing of their own accord: a target
gives no signal, a bell does not ring, TNT is not lit. `on_structure_shot` says what was hit, and
your plugin what comes of it. Cancel the event and the shot flies on, through all of that
structure.

```rust
fn on_structure_shot(&mut self, projectile: Entity, shooter: Option<i32>, hit: StructureHit) -> Outcome {
    if hit.block.starts_with("minecraft:target") {
        let _ = server::drive_structure(hit.pos.structure, StructureMotion::STILL);
    }
    if projectile.kind == "minecraft:snowball" { Outcome::Cancel } else { Outcome::Allow }
}
```

`set_structure_hoppers(id, true)` lets hoppers, hopper carts, droppers and crafters of the world,
and `insert_item` and `extract_item`, reach the chests, barrels, furnaces and plugin blocks of a
structure while it stands beside them or goes past: a wagon that is loaded at one station and
unloaded at the other.

<!-- code: let wagon: i32 -->
```rust
server::set_structure_hoppers(wagon, true)?;
```

- Each block of the structure counts as if it stood in the place of the world that its middle is
  in, upright. A block of the world in the same place that holds items comes first.
- A hopper beside a structure looks 8 ticks after its last look, as it does after each item.
  `on_hopper_move` tells of every item (`DataHolder::Structure`), and can be cancelled.
- It is off for a new structure, and saved with it. Hoppers that are blocks of a structure
  themselves do nothing.
- A structure of one barrel, which nobody needs to see move, is also a way to give an entity of
  yours something hoppers can feed.
- The example `wagon` does both. Tried with scripted clients of both editions.
