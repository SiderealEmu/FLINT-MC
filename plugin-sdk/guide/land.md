# The land

*A chapter of the [guide to Flint's plugins](../README.md).*

## Worlds of your own

A plugin can make a world while the server runs and everybody plays on: an arena for each
match, plots, a lobby, a mine that is new every Monday. It is a dimension like any other,
for both editions, and it is there at once:

<!-- code: let monday: i64 -->
```rust
let arena = NewWorld::empty("arena").open()?;                       // nothing in it
let plots = NewWorld::flat("plots", &[("bedrock", 1), ("dirt", 3), ("grass_block", 1)]).open()?;
let mine = NewWorld::like("mine", Dimension::Overworld).seed(monday).structures().open()?;
player.teleport(plots.at(0.5, -59.0, 0.5));
```

- **Its id** is the plugin's and the name: `arenas:plots`. Commands know it too
  (`/execute in arenas:plots run ...`), and `Dimension::named("arenas:plots")` finds it.
- **`open` gives back the world the plugin has of that name**, if there is one, and makes it
  only if there is not. Made worlds are saved with everything built in them and are there
  again after a restart (without the plugin too: the owner loses nothing by switching it
  off). So call `open` whenever you need the world, in `enable` for example, and keep no
  notes about it. What it was made of the first time stays.
- **What is in it:** `empty`; `flat` with layers from the lowest block up; `like` another
  dimension (its terrain, by another `seed`; with a `biome`, that one everywhere); `copy`
  of another ([below](#a-world-as-a-copy)); `own`, land the plugin makes itself
  ([below](#land-you-make-yourself)); or `generator`, the JSON a data pack would write into `dimension/<id>.json`, which can name
  noise settings and biomes the plugin brings as [files](#world-generation-and-other-data-pack-files).
  Villages and the like are built only with `structures()`, or of all structures some alone:
  `only_structures(&["villages", "mazes:towers"])` names the game's sets of structures, or a data pack's.
- **`dimension_type`** decides about the sky, the height, beds and water: the overworld's,
  unless the world is `like` another, `the_nether`, `the_end`, or one of a data pack. A
  type cannot be new while the server runs, because players' games are told of them when they
  join.
  Bedrock players see it as the one of their game's own three dimensions that it is like, so
  of a world taller than that one they see the part that fits (a data pack's dimensions,
  which their game is told of as they join, show their own heights).
- **`world.remove()`** throws the world away for good, at the end of the tick. Whoever is in
  it is put at the world spawn, and whoever left the server in it comes back there, also
  when a new world has the name by then. The name is free again a tick later:
  `server::schedule(1, 0)` and `open` make a fresh one.
  A plugin can only remove its own worlds, and none that has the world spawn in it.
- The world border is the world's own. The clock, the weather, the game rules and the difficulty are the
  server's until the world gets [its own](#a-world-with-rules-of-its-own).
- Making a world with terrain takes some tenths of a second, in the background: a plugin
  that sends players there in the same tick makes everybody wait for it. `hold_chunks` and
  `on_chunks_ready` (below) say when it is ready.
- Plugins can have 64 worlds in all. An empty one nobody is in costs next to nothing.

### A world as a copy

```rust
let round = NewWorld::copy("round-7", Dimension::named("arenas:spleef").unwrap()).open()?;
```

`copy` makes a world with everything in it that is in another one at that moment: blocks and
what is in them, mobs, items lying about, the world border, the rules it has for itself. Build an arena once, by hand if
you like, and give every match a copy that can be blown up and removed afterwards. Any
dimension can be copied, the overworld too, up to a gigabyte of saved land.

- The copying is done in the background, and players go on playing in the first world. Go on
  when `on_chunks_ready` says so, as with any new world. What is changed in the first world
  in the very moment it is being copied can be in the copy or not.
- The mobs in it are others than those in the first world: they have a `uuid` of their own,
  and scores or notes a plugin keeps by the old one are not theirs. What was put on them with
  `set_data` is copied. Players, raids and the dragon fight stay where they are.
- If it cannot be copied after all (the disk is full), the server's log says why, and the
  world is removed again.

### A world with rules of its own

Game rules, the difficulty, the time and the weather can be others in one dimension than on the rest of the server: an arena in
which nobody loses what they carry, a lobby where it is noon for good, a mine that is hard while the overworld is easy. The calls
that set them take a dimension at the end, and `None` there is the whole server:

```rust
let world = NewWorld::empty("arena").open()?;
server::set_game_rule("keep_inventory", Some("true"), Some(world))?;
server::set_game_rule("natural_health_regeneration", Some("false"), Some(world))?;
server::set_difficulty(Some(Difficulty::Hard), Some(world))?;
server::set_time_of_day(Some(6000), Some(world))?;                     // noon,
server::set_game_rule("advance_time", Some("false"), Some(world))?;    // for good
server::set_weather(Some(Weather::Clear), None, Some(world))?;         // and never rain
```

- It works in every dimension, in the overworld and in a data pack's as well, and the players there see it: their sky, their
  health, what is left of them when they die. Whoever goes somewhere else has the rules of that place at once.
- **Nothing in place of the value** gives it back to the server: `server::set_time_of_day(None, Some(world))`. What the server's
  owner changes with `/gamerule`, `/difficulty` or `/time` is the server's, and leaves alone what a dimension has for itself.
- **Asking** takes a dimension too: `server::game_rule("pvp", Some(world))`, `time_of_day`, `day`, `get_weather`, `get_difficulty`.
- **The weather** stays for as many ticks as you say, or without a number for good. In one valley only it is
  [another matter](#weather-in-one-place).
- It is saved with the world and there again after a restart, goes with the world when it is removed, and a copy has it from the
  start.
- Seven rules are about the server as a whole, and an error says so: `advance_weather` and those about commands.

### Land you make yourself

A maze without an end, islands in the sky, a city by your own rules: with `NewWorld::own` the
game asks the plugin for each chunk as somebody comes near it, and saves it like any other.

```rust
let hills = NewWorld::own("hills", "gentle").biomes(&["meadow", "cherry_grove"]).features().open()?;

fn make_chunk(chunk: &mut LandChunk) -> Result<(), String> {
    let hills = Noise::new(chunk.seed(), 4);
    let stone = chunk.kind("stone");
    for (x, z) in chunk.columns() {
        let top = 70 + (hills.at(x as f64 / 200.0, z as f64 / 200.0) * 40.0) as i32;
        chunk.fill(x, z, ..=top, stone);
        chunk.biome(x, z, (top > 80) as usize);         // the second biome of the list, up there
    }
    chunk.dress();                                      // grass, earth, deepslate and bedrock
    Ok(())
}
```

- **`make_chunk` belongs to no running plugin**: there is no `self`. Several copies of the plugin
  make chunks on several cores at once, in any order, while the game goes on. The game is not
  there: no players, no other blocks, nothing to change. So everything has to come from what
  `chunk` says (its place, the `seed` and the `land` you gave with the world, a name or a
  few settings as text), and a chunk has to be the same whenever it is made. What takes long to
  work out can be kept in a `thread_local!`, since a copy is asked for one chunk after another,
  and the plugin's own folder can be read.
- **Blocks** go by their place in the world: `set`, `fill` for a column, `fill_box`. What lies
  outside the chunk is left out, so a house at the edge is simply built by every chunk that it
  stands in. A block is written as for `set_block`, one of the plugin's own too, and with what is
  in it: `chest{LootTable:"minecraft:chests/simple_dungeon"}`. `kind` looks a block up once, for
  those that are put down thousands of times.
- **`Noise`** gives smooth numbers for hills and caves, **`chunk.dice(salt)`** and `Dice::at`
  dice that always fall the same way in the same place: is there a tower in this square, how
  high is it, and the chunk beside it comes to the same answer.
- **`dress`** has the game put on the `stone` what belongs to the biome, down to snow, sand and
  bedrock; other blocks stay as they are. **`features()`** has it grow the biomes' trees and
  flowers and put their ores and other [additions](#ores-and-plants-in-the-land) into the
  land. Mobs come as in the biomes named.
- **`caves()`** has the game dig its caves through the ground, the wide ones and the winding ones,
  with the water and lava that is in them. They go through stone, earth, sand, ores and whole blocks
  of plugins' own; planks, bricks and whatever else you built stay, so a tunnel of bricks can run
  through a cave. `sea_level(y)` says how high the water of your seas stands, if that is not 63,
  so that caves under them are flooded and none of them runs dry; for a land without a sea, name
  something far below it.
- **`structures()`** (or `only_structures`) has the game build its villages, mineshafts, temples and
  whatever else there is in the biomes named, where it finds the ground, and it levels the ground
  under the houses as it does in its own land. A plugin's or a data pack's
  [structures](#world-generation-and-other-data-pack-files) come too. `/locate`, maps and
  [`find_place`](players.md#records-borders-and-finding-places) find them, but no further away than eight times the distance there is
  between two of a kind, as the land has to be made to look at it. A plugin that changes what
  `make_chunk` does can end up with half a house where old land meets new.
- **It should take a few milliseconds** a chunk: a player who flies sees a hundred new ones in a
  few seconds. After ten seconds it is stopped. A chunk that failed (an `Err`, a block nobody knows,
  a crash) is empty and is not saved, so it is made after all when somebody comes by again after
  a minute or so; the log says what was wrong. After 16 failures in a row the plugin is not asked again until
  `/plugins reload`.
- **Without the plugin** the world stays, with all that was made of it, and new chunks are empty
  until the plugin is back. Change what `make_chunk` does, and what is made from then on is
  different while the rest stays: give the new land another name if they would not fit together.
- **The server's own worlds** can have such land from the first day: a data pack's, or the
  plugin's own, `minecraft/dimension/overworld.json` says so.

```json
{
  "type": "minecraft:overworld",
  "generator": {"type": "flint:plugin", "plugin": "hills", "land": "gentle", "biomes": ["meadow", "cherry_grove"], "features": true,
                "caves": true, "structures": ["minecraft:villages"], "sea_level": 63}
}
```

(`"structures": true` for all of them.)

The example [`realms`](../examples/realms/src/lib.rs) makes a maze, islands in the sky, and hills with
the game's caves and villages in them.

### Chunks that stay loaded

Blocks can only be read and changed where the land is loaded, and nobody is in a new world
yet. `hold_chunks` brings chunks in, made anew if need be, and keeps them loaded and running
as `/forceload` does; `on_chunks_ready` gives the same list back when all of them are there,
with the creatures and things that are in them:

```rust
fn enable() -> Result<Self, String> {
    let arena = NewWorld::empty("arena").open()?;
    server::hold_chunks(&arena.chunks((-20, -20), (20, 20)))?;      // the chunks of a box of blocks
    Ok(Arena)
}

fn on_chunks_ready(&mut self, chunks: Vec<ChunkPos>) {
    let arena = chunks[0].dimension;
    server::fill_blocks(arena.block(-20, 64, -20), arena.block(20, 64, 20), "glass").ok();
    server::release_chunks(&chunks);                                // built: they may go
}
```

- It works in every dimension: for a machine that has to run while its owner is away, hold
  its chunk and do not release it. Up to 1,024 chunks for each plugin.
- Chunks stay held until `release_chunks` or until the plugin stops: ask again in
  `enable`. Two plugins, or a plugin and `/forceload`, can hold the same chunk; it goes
  when the last of them lets go.

## Land as it was the first time

`server::renew_land` puts a box of land back as it was when the world was made: a quarry that fills
up again overnight, a world for resources that never runs out, a village after the raid. The land is
made anew from the seed beside the game, which goes on meanwhile, and comes into the world a few
chunks at a time:

<!-- code: let low: BlockPos; let high: BlockPos; self.coming: Option<u32> -->
```rust
self.coming = Some(server::renew_land(low, high, true)?);    // true: with who lived there

fn on_land_renewed(&mut self, number: u32, changed: Result<u32, String>) {
    if let (true, Ok(blocks)) = (self.coming == Some(number), changed) {
        server::broadcast(&format!("The quarry is as new: {blocks} blocks came back"));
    }
}
```

- Blocks, biomes, ores and what is in chests come back; what players built in the box is gone for
  good. Keep what is worth it first: `template::save`, or [a building](#buildings-from-other-programs).
  Outside of the box nothing changes.
- Players and mobs stay where they are, so take whoever is down there out of the ground before. With
  `true` at the end the animals of the meadow and the people of the village come back too, besides
  those that are still there.
- It does not have to be loaded. Where nobody ever was there is nothing to do, so a box may be as wide
  as you like within 1,024 chunks. For more, ask again when the first piece is there.
- It is made as Flint makes land today. If the world is older than your last update, or a data pack
  or a plugin has changed how land is made since, it may not fit what lies next to it. And even
  without that a few plants may stand otherwise than before, the moss of a cave say: where chunks
  meet, the game lets the one that is made first plant first, and that is another each time.

`pos.structures()` says which structures a place is in that the land was made with, how far each
goes, and whether the place is in one of its houses or rooms (`in_piece`) or between them:

```rust
let safe = p.location.block().structures().iter().any(|s| s.id == "minecraft:village_plains");
```

The example [`quarry`](../examples/quarry/src/lib.rs) has a quarry that fills up every hour: the
ground trembles, whoever is in it stands at its edge, and the ore is back.

## Ores and plants in the land

A plugin can put things into land as it is made: ore in the stone, flowers on the ground.
They go into `content` too:

```rust
Content::new()
    // Four small veins in each chunk of the overworld, most of them around height 8.
    .land(LandAddition::ore("ruby_ore").replaces("#minecraft:stone_ore_replaceables", "gems:ruby_ore").size(6).veins(4.0).heights_around_middle(-32, 48))
    // The same ore in the Nether, at every height alike.
    .land(LandAddition::ore("nether_ruby_ore").replaces("minecraft:netherrack", "gems:ruby_ore").dimension(Dimension::Nether).size(9).veins(6.0).heights(10, 117))
    // Now and then a lump of layered stone with ruby in it, 20 blocks across.
    .land(
        LandAddition::layers("ruby_beds")
            .size(20)
            .veins(0.05)
            .heights(-20, 50)
            .bed(OreBed::new(1, 3).weight(3).block("minecraft:calcite"))
            .bed(OreBed::new(1, 2).weight(2).stone())
            .bed(OreBed::new(1, 1).block("gems:ruby_ore").block("minecraft:diorite")),
    )
    // Pillars on the End's outer islands, written as a data pack writes them.
    .land(LandAddition::surface("ruby_pillar", include_str!("../assets/ruby_pillar.json")).dimension(Dimension::TheEnd).biomes(&["minecraft:end_highlands"]))
```

- **An ore** takes the place of a block or of every block in a `#tag`. Call `replaces` once
  for each kind of stone, to have a deepslate ore of its own for example
  (`"#minecraft:deepslate_ore_replaceables"`); up to 16. The block it puts there is the
  plugin's or one of the game's, always with its full id.
- `size` (1 to 64) counts like vanilla's: coal has 17, iron 9. `veins` is how many a chunk
  gets, up to 256; `0.25` is one in every four chunks. `heights(lowest, highest)` makes
  every height as likely, `heights_around_middle` puts most in the middle, as iron has it.
  `hidden(0.5)` leaves out half of the ore that would show in the walls of caves.
- **Stone in layers** (`LandAddition::layers`) comes in lumps: beds of several stones, one on
  another, level, at a slant or on end. Which bed comes next is chance (`weight`), but the same
  never lies on itself. `OreBed::new(thinnest, thickest)` says how thick one is, in blocks, and
  `block` what is in it: with several, each place gets one of them, so
  `.block(ore).block(stone).block(stone)` has ore in a third. `stone()` leaves the stone as it
  is, and `ore(block, &[(kind of stone, other block)])` has another look in deepslate, say. The
  lumps go into the overworld's stone and deepslate, or into what `within` names. `size` is how
  far one goes from end to end (4 to 32 blocks), `veins` how many a chunk gets (up to 16, and
  0.05 is one in twenty chunks: they are big).
- **Anything else** a data pack can describe goes in as JSON: a placed feature with its
  `feature` and its `placement`, as in the
  [data pack format](https://minecraft.wiki/w/Placed_feature), with plugin blocks by their
  full ids. `LandAddition::surface` is for what stands on the ground (it comes after
  vanilla's plants, before the snow), `LandAddition::underground` for the rest (it comes
  with vanilla's ores). In place of JSON, the name of one of the game's own features
  (`"minecraft:ore_diamond"`) puts that there once more.
- `dimension` is the overworld unless said; `in_dimension("mypack:moon")` names one that a
  data pack adds (in a world without it, the addition does nothing). `biomes` names the
  only biomes it is in, by id or `#tag`; without it, it is in all of them.
- Only land made from then on has it: chunks that were made before stay as they are. The
  same world seed always gives the same places, they depend on the addition's name, and
  vanilla's own ores stay where they are. Superflat worlds have it only when
  their settings turn features on.
- An addition that breaks a rule, or names a block, biome or feature there is none of, is
  left out with a warning in the log.
- Checked with unit tests, and the ore in the Nether with a scripted Java client;
  not yet in a real game.

## Weather in one place

`server::set_weather` changes the sky over everybody. With areas it rains in one valley and is fine in the next:

```rust
server::set_weather_areas(Dimension::Overworld, Some(&[
    WeatherArea::rain(120.0, -300.0, 200.0),   // x, z, and how far it reaches
    WeatherArea { thunder: 0.4, ..WeatherArea::storm(900.0, 0.0, 350.0) },
]))?;
let sky = server::weather_at(location);         // sky.rain and sky.thunder, 0 to 1
server::set_weather_areas(Dimension::Overworld, None)?; // the world's own weather again
```

- All goes by it: fires go out, farmland is wet, cauldrons fill, snow lies and lightning strikes only where the
  weather is, and each player sees and hears that of the place they are at, on both editions. It
  fades in and out over up to five seconds.
- Say the areas anew once or twice a second to let them drift. The new list takes the place of the old one.
- The biome still decides what falls: rain, snow or, in a desert, nothing at all.
- While areas are set, `/weather` and the world's own cycle change nothing that anybody notices there.
  `on_weather_change` still tells of them, if your plugin wants to answer with a storm of its own.
- Not everything knows of places: bees stay in their hives and predicates in data packs say it rains by the
  whole dimension.

## Templates, trees and structures

A template is a piece of land to put down as often as one likes. The server has the game's own
(every house of every village), those among a plugin's
[data pack files](#world-generation-and-other-data-pack-files), and those saved in the world with
a structure block or by a plugin:

<!-- code: let at: BlockPos -->
```rust
template::save("stall", corner, corner.offset(4, 3, 4), true)?; // true: with who lives in it
template::place("market:stall", at, TemplatePlacing::turned(TemplateTurn::Right))?;
template::place("market:stall", at, TemplatePlacing::default().integrity(0.4))?; // a ruin
template::show(&player, "market:stall", at, TemplatePlacing::default())?; // only they see it
```

In JavaScript and Python a turn may be so many degrees clockwise: `server.placeTemplate('market:stall', at, { turn: 90 })`.

- `at` is where the corner with the smallest x, y and z goes. A turned template lies round that
  corner, as with `/place template`, so a quarter to the right reaches to the west of it.
  `template::blocks` says what would go where: look there first if something is in the way.
- A template of a plugin's own is called `<plugin>:<name>`, is at most 48 blocks a side, stays
  with the world, and is there for structure blocks and `/place template` too.
  `template::remove(name)` throws it away. `template::ids` and `template::size` are about all of
  them. Files of other programs become templates as [buildings](#buildings-from-other-programs), larger
  ones too.
- `pos.place_feature("minecraft:cherry")` lets a tree, a flower patch or a lump of ore grow at a
  block, `pos.place_structure("minecraft:igloo")` builds a whole structure in its chunk, and
  `pos.bone_meal()` helps what grows there. `server::random_tick(pos)` gives a block one of the turns by
  which crops grow, leaves fall and ice melts, which come by themselves about once in 68 seconds.
- All of it needs loaded chunks, and happens at once: a large structure takes the server a
  moment, in which nothing else happens.

The [`market`](../examples/market/src/lib.rs) example saves a stall, shows it and builds it.

## Buildings from other programs

A `Building` is an area with what lives in it: mobs, item frames, armor stands. It comes out of the
files that other programs write, and goes into them:

<!-- code: let how: AreaPlacing -->
```rust
let file = std::fs::read(flint_plugin::data_dir().join("castle.schem")).map_err(|e| e.to_string())?;
let castle = Building::read(&file)?;                     // Flint sees by itself which kind it is
castle.place(corner)?;                                   // up to 1,048,576 blocks at a time
for (at, part) in castle.parts(corner, how) {            // or in parts, a few each tick
    part.place_as(at, how)?;
}
let house = Building::copy(corner, other_corner)?;       // out of the world
let file = house.write(BuildingFormat::Bedrock)?;        // for a structure block on Bedrock
```

| File | Whose | Read | Write |
|---|---|---|---|
| `.schem` | WorldEdit, FastAsyncWorldEdit (Sponge schematics 1 to 3) | yes | `Schematic` |
| `.litematic` | Litematica; all its regions become one | yes | `Litematic` |
| `.nbt` | Java's structure blocks and data packs | yes | `Structure` |
| `.mcstructure` | Bedrock's structure blocks | yes | `Bedrock` |
| `.schematic` | MCEdit and WorldEdit before 1.13 | yes | no |

- **Old files:** blocks, items, signs and mobs become what they are called today, numbered blocks
  included. Where a file does not say how fences, walls, panes and stairs join (before 1.13, and on
  Bedrock), Flint works it out from what stands beside them.
- Blocks the server does not have (those of mods) are left out, and `unknown` counts them by name.
  A plugin's own blocks keep their names (`gems:ruby_block`) in every format.
- `offset` is where the lowest corner was from whoever copied it, as WorldEdit keeps it: paste at
  the player's feet plus `offset`, and it lies as it did.
- `parts` cuts it along the lines between chunks. The parts that come last hold who lives there, once
  the walls are up. Use the same `how` for all of them.
- **Large files:** the server waits while one is read or written. A million blocks took 10 to 20 ms
  as `.schem` and `.litematic`, but half a second to a second as `.nbt` and `.mcstructure`. For
  such files, `read_building` and `write_building` work in a [job](events.md#work-on-other-cores) as well,
  away from the game. 16,777,216 blocks are the most.
- `Building::of_template` turns a [template](#templates-trees-and-structures) into one, and
  `save("castle")` keeps one as the template `<plugin>:castle`, for structure blocks and saplings.
- Where players may give files, trust none of them: a file can hold chests full of diamonds,
  command blocks and any mob. Look through `area.palette` and `entities` first.

`/mason load castle.schem` in [`mason`](../examples/mason/src/lib.rs) reads one from its folder to paste it,
`/mason save castle.litematic` writes what was copied.

## World generation and other data pack files

A plugin can bring everything a data pack can: terrain, biomes, features, carvers,
structures and their templates, dimensions, the loot in chests, tags. The files go into
`content`, by their path below a data pack's `data/`:

```rust
Content::new()
    // A file of its own, or one in place of the game's.
    .world_file("gems/worldgen/biome/ruby_cave.json", include_str!("../data/ruby_cave.json"))
    .world_file("gems/structure/shrine.nbt", include_bytes!("../data/shrine.nbt").as_slice())
    // Tags add to what is there, as in a data pack.
    .world_file("minecraft/tags/worldgen/biome/is_overworld.json", r#"{"values": ["gems:ruby_cave"]}"#)
    // Only a part of one of the game's files.
    .merge_world_file("minecraft/worldgen/noise_settings/overworld.json", r#"{"sea_level": 100}"#)
```

- `merge_world_file` takes a JSON merge patch: objects are merged key by key, `null` takes
  a key out, and anything else, a list too, takes the old value's place. So one plugin can
  shape the terrain (`noise_router`) while another lays its biomes over it (`material_rule`,
  the biome source), and they work together. It is for the files read at the start: world
  generation, dimensions and the other registries `/reload` leaves alone.
  Tags go in with `world_file`, which adds to them already, or in short with
  `tag(kind, tag, members)`: `.tag(TagKind::Biome, "minecraft:is_overworld", &["gems:ruby_cave"])`.
- Biomes look the same on both editions: Java players are told their colours, fog, sounds, music
  and what floats in the air, and for Bedrock players Flint writes the same into the resource
  pack it builds (their game has no other way to learn it): the colours of grass, leaves, sky and
  water, the fog, the ambient sounds, the music, ash and spores. A sound of your own can be among
  them, by its id (`gems:hum`). To say it better for Bedrock, add the biome's file yourself with
  `bedrock_file`, under `biomes/`: Flint leaves out its own then.
- A biome that is to be somewhere in the game's own land needs one more key:
  [A biome among the game's own](#a-biome-among-the-games-own).
- To lay out all biomes of the overworld anew, merge into `minecraft/dimension/overworld.json`:
  `{"generator": {"biome_source": {...}}}`. This changes what the world's own settings say
  for as long as the plugin is there, and is never saved in the world. (When the old source
  names a `preset`, take it out with `"preset": null`.) Superflat and debug worlds
  and worlds of a single biome are left alone.
- Each plugin's files are a data pack of their own, `plugin/<id>` in `/datapack list`,
  right above the vanilla one, in the order the plugins start: the files of a plugin that
  yours `needs` or `can_use` come before yours, so yours can build on them. The world's own
  data packs come after and win. A plugin's pack cannot be disabled: switch the plugin off
  instead.
- A loot table among them (`gems/loot_table/chests/shrine.json`) names plugins' items as it does the game's:
  `{"type": "minecraft:item", "name": "gems:ruby"}`. That goes for the tables of any data pack. A template may also be a
  file of Bedrock's structure blocks: `gems/structure/shrine.nbt` with what was in `shrine.mcstructure`.
- Flint compares the files. When two plugins bring the same file, or set the same key of one
  to different things, `/plugins` says which file and key, and whose counts. A plugin that
  names the other with `needs` or `can_use` means to, and nothing is said.
- Vanilla builds ocean monuments at y 39 however deep the sea is. Where a plugin makes it
  deeper, `"flint:on_sea_floor": true` in `minecraft/worldgen/structure/monument.json`
  (a key only Flint knows) sets them on its floor.
- `content` runs before the world opens, and can read the plugin's data folder: files can
  depend on its config. After `/plugins reload` other functions, recipes, loot tables, predicates,
  advancements, tags and templates take the place of those there were, as with `/reload`. If there are
  others among the files that are read at the start, all of the plugin's wait for a restart.
- Land that was made before stays as it is, so a plugin that shapes terrain is best there
  from the start: new land will not fit the old at its edge. The log warns when a plugin is
  new to a world, and the log and `/plugins` when one the world was made with does not run.
  Without it the world still opens: biomes it does not know become plains.
- A file the game cannot use stops the server with a report that names it and the plugins
  that had a hand in it, as a data pack's does, because land made from half of the files
  would stay for good. The owner can start without the plugin (its id in `plugins/off.txt`),
  or with vanilla's files alone (`--safeMode`).

Nobody appears on top of a huge tree or a pillar of rock in such land: as soon as a plugin shapes it
(with files like these, with something that grows on the surface, or by making the land itself), Flint
looks for safe ground for new players and for those who come back without a bed. A plugin has nothing
to do for that. Trees are known by the tags `leaves` and `logs`, so put blocks of your own into them.

### A biome among the game's own

Minecraft's files name all biomes of a dimension in one place, so of two plugins that each want to add one, only the last would
have its way. With Flint a biome says in its own file where it wants to be:

```json
{
  "flint:like": "minecraft:forest",
  "flint:land": {
    "takes": [{"dimension": "minecraft:overworld", "from": ["minecraft:plains", "#minecraft:is_forest"], "share": 0.2, "size": 400}],
    "ground": {
      "type": "minecraft:condition",
      "if_true": {"type": "minecraft:stone_depth", "offset": 0, "add_surface_depth": false, "secondary_depth_range": 0, "surface_type": "floor"},
      "then_run": {"type": "minecraft:block", "result_state": {"id": "minecraft:podzol"}}
    }
  },
  "temperature": 0.4,
  "effects": {"grass_color": "#8a9a4b", "water_color": "#3f6f73"}
}
```

That is all of `gems/worldgen/biome/old_wood.json`, and it goes in with `world_file` like any other; a script puts it into
`content.worldFiles`.

- **`takes`**: of the places where one of the biomes `from` would be, this biome gets a `share` (0 to 1), in patches about `size` blocks
  wide (16 to 10,000, 300 if you leave it out). Where two biomes want the same place, one of them gets it, always the same one for a seed.
- **`ground`** is a material rule, as in `noise_settings`, for this biome alone. Where it says nothing the dimension's own rule counts, and
  without it the ground is that of any land. Plugins' blocks may be in it.
- **`flint:like`**: whatever the file does not say is as in that biome, its features and mobs too.
  `{"biome": "minecraft:forest", "without": ["minecraft:forest_flowers"]}` leaves out some of what grows there.
- **One of the game's own** can name itself: `minecraft/worldgen/biome/forest.json` with `"flint:like": "minecraft:forest"` and only what is
  to be different there. Colours, fog, sounds and the climate change for players of both editions, in land that is there already too.
- The shape of the land stays: such a biome lies on the hills, rivers and coasts that are there. For other hills there are `noise_settings`.
- Tags do the rest, with `tag(TagKind::Biome, ...)`: `minecraft:is_overworld`, `minecraft:has_structure/village_plains` and the like.
- The files of any data pack may have these keys. In superflat worlds and those of a single biome they do nothing.
- To see where it is: `/locate biome gems:old_wood`.

## The Nether without a loading screen

```rust
// in content(): players walk into the Nether and back out, by any portal, command or plugin
.no_nether_loading_screen("gates")
```

- It holds from the next start of the server on, for the whole server. A data pack can ask for it too: the file
  `data/gates/dimension_crossing/nether.json` with
  `{"between": ["minecraft:overworld", "minecraft:the_nether"], "loading_screen": false}`.
- **Java, the game as it is**: the newest version, without mods. The player's game goes on believing that it is in the
  Overworld. It is sent the Nether's land, and the Nether's biomes bring its fog, light and sounds along. What differs from
  the usual Nether: the undersides of blocks are a little darker, clocks stand at noon, and a lodestone's compass
  does not point. (`/fillbiome` with a biome of the Nether makes a dark spot in the Overworld.)
- **Java with mods**: with Flint's companion mod there is no loading screen and the game knows which dimension it is in,
  as shaders and maps ask for it. Without the companion mod all stays as it was.
- **Bedrock and older versions of Java** keep their loading screen, and so does the way to the End.
- An older Flint takes no notice of the file.

## Biomes that look different for a time

A biome can put on a look, and take it off again, while everybody plays on: a wood in autumn,
plains under snow. A look says what is different about one biome; the rest stays as it is.

```rust
// in content()
.biome_look("moods", "winter/plains", "minecraft:plains", r##"{"temperature": 0.0, "effects": {"grass_color": "#8f8a5c"}}"##)
// whenever you like
server::set_biome_looks(&[("minecraft:plains".into(), Some("moods:winter/plains".into()))])?;
server::set_biome_looks(&[("minecraft:plains".into(), None)])?;   // its own again
```

- Both editions show it: the colours of grass, leaves and water, the sky, fog, sounds and music,
  and rain or snow. (Leaves of birch and spruce have a colour of their own in the Java game.)
- The weather goes by the look too. Below 0.15 it snows, snow stays and water freezes. Nothing
  melts by itself when it gets warm: that is up to you.
- Everything else stays the biome's: its name in `server::biome`, its mobs, what grows, new land.
- It holds for all worlds and all players, until you say otherwise or the plugin stops.
- Players are told of all looks when they join, so new ones come with a restart, as new biomes do.
  `server::biome_looks()` lists those for the biomes of this world. A look for a biome that is not
  there (another plugin's) is left out without a word.
- There can be 2,000. A change is sent chunk by chunk, the nearest first, and each client
  draws them anew: something for a new season, not for every minute.
