# Sound and looks

*A chapter of the [guide to Flint's plugins](../README.md).*

## Sounds of your own

```rust
fn content() -> Content {
    Content::new().sound(
        CustomSound::new("chime", include_bytes!("../assets/chime.ogg"))
            .subtitle("A gem rings")
            .range(24)
            .category(SoundCategory::Player),
    )
}
```

Play it like any of the game's: `server::play_sound("gems:chime", at, 1.0, 1.0, None)` for
everyone near, `player.play_sound("gems:chime")` for one player. `/playsound` and
`/stopsound` know it too, and `player.stop_sound("gems:chime")` ends it. The recordings
travel in the pack Flint sends to players of both editions.

- A recording is an **Ogg Vorbis** file with **one channel**, at most 4 MiB. With two
  channels it is as loud from everywhere, which only suits music. To make
  one from any other file: `ffmpeg -i in.wav -c:a libvorbis -ac 1 chime.ogg`. Neither game
  plays Opus, which many `.ogg` files are; Flint says so in the log.
- `or(...)` adds another recording. One of them is picked at random each time, so steps or
  hammer blows do not all sound the same.
- `range` is how many blocks away it is heard at volume 1: 16 like most of the game's
  sounds, up to 256.
- `category` is the volume slider it goes by, `long()` is for music and anything else that
  takes longer than a few seconds, and `subtitle` is what Java players with subtitles on
  read.

## Changing what players hear

A plugin can have a say in every sound of the game before a player hears it: softer behind a wall, with
an echo in a cave, another one altogether, or none.

```rust
fn on_join(&mut self, player: Player) -> Outcome {
    let _ = player.shape_sounds(true);
    Outcome::Allow
}

fn on_sounds(&mut self, sounds: Vec<HeardSound>, hearers: Vec<Hearer>) -> SoundsOutcome {
    let mut change = Vec::new();
    for (i, s) in sounds.iter().enumerate() {
        // Creepers are heard twice as well.
        if s.sound == "minecraft:entity.creeper.primed" {
            let louder = PlayedSound { sound: s.sound.clone(), at: s.at, volume: s.volume * 2.0, pitch: s.pitch };
            change.extend(s.hearers.iter().map(|&player| HeardAs { sound: i as u32, player, instead: vec![louder.clone()] }));
        }
    }
    SoundsOutcome::Change(change)
}
```

- Name players when they join, and those of `server::online_players()` in `enable`: your plugin may start
  while people play. It ends when they leave.
- You are asked **once a tick**, at its very end, about all that the players you named are about to hear,
  and not at all in a tick without a sound. Each sound is in the list once, with the players who hear it
  (`hearers`), so what is the same for all of them needs to be worked out only once. The second list has
  where their ears are.
- Sounds have their names on Java, for Bedrock's players too, and so do yours. Whatever you say nothing
  about is heard as ever, also when your plugin fails.
- An answer is a list of up to eight sounds, and an empty one for silence. They go by the same volume
  slider as the sound they stand for. What comes later, such as an echo, is yours to play a few ticks
  on: `server::play_sound_as(s.category, ...)` goes by that slider, too. What you play for one player is
  never asked about.
- For a player whose sounds are shaped, what happens between two ticks (a block they place) is heard at
  the end of the next one: up to a twentieth of a second later. Nothing changes for anybody else.
- Where two plugins shape the sounds of one player, the second is asked about what the first left alone.

Some sounds never pass through the server, as players' games make them by themselves. They **can't be
changed**, and you are not told of them:

| | Java | Bedrock |
| --- | --- | --- |
| a player's own steps, landings and swings | made by their game | made by their game |
| the blocks they place and use themselves | made by their game | yours to change |
| blocks that are broken | made by the game that is told of it | made by the game that is told of it |
| rain, wind, caves, portals, music, what blocks hum | made by their game | made by their game |
| what only Bedrock has a sound for | | heard as it is |

Music and records from `/playsound` (the categories `master`, `music`, `record` and `ui`) are left alone
as well. At most 512 sounds and 8192 pairs of a sound and a player are told in a tick; the rest is
heard as it is.

## Music discs, goat horns and paintings

```rust
fn content() -> Content {
    Content::new()
        .sound(CustomSound::new("waltz", include_bytes!("../assets/waltz.ogg")).category(SoundCategory::Record).long())
        .song(CustomSong::new("waltz", "waltz", "Flint - Waltz for Sparks").comparator(9))
        .item(CustomItem::new("waltz_disc", "Music Disc", include_bytes!("../assets/waltz_disc.png")).disc("waltz"))
        .sound(CustomSound::new("muster", include_bytes!("../assets/muster.ogg")).category(SoundCategory::Record))
        .horn(CustomHorn::new("muster", "muster", "Muster").seconds(3.0).range(128.0))
        .painting(CustomPainting::new("dawn", include_bytes!("../assets/dawn.png"), 4, 2).title("Dawn").author("Flint"))
}

player.give("gallery:waltz_disc", 1)?;
player.give_stack(&ItemStack::horn("gallery:muster"))?;
player.give_stack(&ItemStack::painting("gallery:dawn"))?;
```

All three work as the game's own do, for players of both editions.

- **A song** has a sound, one of the plugin's or any other by its id, and a title that players read as
  it starts. `.disc("waltz")` makes an item a music disc with it. Players put it into jukeboxes, and so
  do hoppers; everybody within 64 blocks hears it, the jukebox gives off redstone power until it is
  over, allays dance, and a comparator reads what `.comparator(...)` says. It plays as long as its
  recording is. For a sound that is not the plugin's say how long: `.seconds(95.0)`.
- An item can play a song of the game (`.disc("minecraft:cat")`) or of another plugin. Any other item
  becomes a disc by the component `{"minecraft:jukebox_playable":"gallery:waltz"}`.
- **A horn's call** has a sound, how long a player holds the horn up (and has to wait until any horn
  sounds for them again), and how far it carries. The item is the game's goat horn with that call.
- **A painting** has a picture with the painting's proportions, 16 pixels to a block like the game's or
  finer, and a size in blocks, up to 16 on a side. Only its own item becomes it, and that is what it
  drops. With `.common()` the game's painting items turn into it by chance too, and it drops one of
  those again.
- To put one of the last two into a recipe's result, a chest or an offer, use the stack
  `ItemStack::horn` and `ItemStack::painting` give.
- Titles can be in several [languages](texts.md#several-languages): `song.waltz`, `horn.muster` and
  `painting.dawn`.
- The paintings of a plugin that is switched off stay where they hang. Once the plugin is gone
  altogether, one of the game's own hangs there, for good, as with those of a data pack.

The [`gallery`](../examples/gallery/src/lib.rs) example has one of each: `/gallery`.

## Particles of your own

```rust
fn content() -> Content {
    Content::new().particle(
        CustomParticle::new("paper", include_bytes!("../assets/paper.png"))
            .size(0.18)
            .life(50, 90)
            .gravity(0.012)
            .drag(0.09)
            .spin(6.0),
    )
}
```

Show it like any of the game's:

<!-- code: let spread: Vec3 -->
```rust
// Twenty of them, spread out by half a block, that fly any way.
server::spawn_particle("party:paper", at, 20, Vec3 { x: 0.5, y: 0.5, z: 0.5 }, 0.05, None)?;
// With a count of 0 there is one, and it flies this way: half a block a tick, straight up.
server::spawn_particle("party:paper", at, 0, Vec3 { x: 0.0, y: 1.0, z: 0.0 }, 0.5, None)?;
// In red, and twice as large.
server::spawn_particle("party:paper{color:[1.0,0.2,0.2],scale:2.0}", at, 20, spread, 0.05, None)?;
```

`/particle party:paper ~ ~1 ~ 0.5 0.5 0.5 0.05 20` knows it too, so command blocks and data packs can
use it. (Java's own game marks the name in red while you type, as it only knows its own. It works.)

- The picture is a PNG as wide as it is high, at most 64x64. For one that **changes** put up to 32 such
  pictures below one another: they follow each other during the particle's life. Draw it in **white** or
  grey to give it a colour as it is spawned: the colours are multiplied.
- `size` is how wide it is in blocks (0.2 unless said, like most of the game's), `end_size` how wide it
  is at the end of its life. `life(16, 24)` is how many ticks it lives, up to 200: chance picks one
  between the two for each.
- `gravity` is what its fall gains each tick: 0.04 falls like a dropped item, 0.002 like a feather, and
  less than 0 rises like smoke. `drag` is how much of its speed the air takes each tick: 0.1 slows it down
  soon, and with both it sinks evenly.
- `spin` turns it by so many degrees a tick, some to the left and some to the right. `fades` has it
  fade away during its life, and `glows` makes it as bright at night as by day.
- They go through blocks, and nobody can touch them.
- A player is shown 64 of them at most from one call, and fewer where the game is set to fewer
  particles or the line is slow.
- Players within 32 blocks see them. `server::spawn_particle_far` takes the same and shows them as far as
  512 blocks away, also to those who play with fewer particles: smoke over a mountain, a signal (API
  0.133). It is for the game's own particles as well. A call shows at most 500 of them. Let there be few
  and large ones, as everybody far around is told of each. (How far away Bedrock's game still draws
  them is its own matter.)

Bedrock's game draws them by itself. Java's knows no new particles, so Flint shows each one as a small
picture of its own that flies, which costs a Java player's line 200 to 500 bytes (the most where it
grows, fades and changes its picture) before they are packed: a fountain that never stops is better
made of a few than of hundreds a second. At most 512 are there for a Java player at the same time, and
fewer on a slow line. One who refused the server's pack sees dust in the particle's colour instead.

### Whole effects from a file

A fountain, a portal that swirls, a ring of sparks: such an effect has many particles, and a rule for each part of what
they do. [Snowstorm](https://snowstorm.app/) is a free editor for them that runs in the browser and shows what you make while you
make it. It saves a `.particle.json`, the kind of file Bedrock's resource packs have. Give Flint that file and its
picture, and players of both editions see the effect:

```rust
fn content() -> Content {
    let sparks = include_bytes!("../assets/sparks.png");
    Content::new().particle(CustomParticle::from_file("fountain", sparks, include_bytes!("../assets/fountain.particle.json")))
}
```

<!-- code: -->
```rust
let nowhere = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
server::spawn_particle("party:fountain", at, 1, nowhere, 0.0, None)?;
// This one flies higher: the file asks for `variable.high`.
server::spawn_particle("party:fountain{variables:{high:12.0}}", at, 1, nowhere, 0.0, None)?;
```

- One effect starts with each call, and the file says all the rest: how long it lasts, how many particles come and when,
  how they fly. A count, a spread and a speed change nothing, nor does what else `CustomParticle` has.
- The file's formulas may ask for **variables** that you give: `variable.high ?? 7` is 7 where nobody gave one. As with the
  particles above, `color:[1.0,0.2,0.2]` works too, as `variable.color.r`, `.g` and `.b`, and `scale` as `variable.scale`.
- What the file calls itself and its picture does not matter: Flint puts in `party:fountain` and the picture it was given,
  which may be up to 512x512 with many small ones on it. (A picture that lies in Snowstorm as a texture has to
  be saved from there as well.)
- An effect that never ends (`emitter_lifetime_looping`) goes on until the player is far away. To end one when you
  want to, let it last a second or two and spawn it again.
- Bedrock's game plays the file by itself. For Java's game the server works out each particle's way and tells
  it only where that bends, so a Java player sees the same with nothing installed. There, particles fly **through** blocks
  where the file has them bounce off, one effect has at most 96 particles at a time, and the most pictures that
  one effect picks from is 32.
- A file with a mistake is left out, and the log says which part of it is wrong.

The [`party`](../examples/party/src/lib.rs) example has one: `/party fountain`.

## Blocks that smoke, spark and hum

A torch flickers, a chimney smokes, a machine hums: say once what blocks give off, and Flint shows it
to whoever is near them, wherever they stand and whoever put them there.

```rust
fn enable() -> Result<Self, String> {
    // The flame and the smoke of the game's torches, while it burns.
    server::set_block_effects("rigging:signal_light[lit=true]", &BlockEffect::torch())?;
    // Smoke that leaves the back of the machine, whichever way it faces, and a hum.
    server::set_block_effects("works:engine[running=true]", &[
        BlockEffect::particles("minecraft:large_smoke").at(0.5, 0.8, 1.0).flies([0.0, 0.05, 0.1]).every(8),
        BlockEffect::sound("works:hum").volume(0.5).every(60),
    ])?;
    Ok(Works)
}
```

- The **blocks** are an id, a tag (`#minecraft:beds`) or all of a plugin's (`works:*`), the game's own
  too, and after it the values their properties must have, if not any: `[lit=true]`. What you say later
  for the very same text takes the place of this, and an empty list ends it. It ends with the plugin
  too, so all of it can change with a reload.
- **Particles** are those of `spawn_particle`: the game's or [your own](#particles-of-your-own), with
  their options. `many(5, [0.2, 0.0, 0.2])` shows five at once, spread out so far, and `speed` has them
  fly any way. `flies` is for one that goes this way, so many blocks a tick.
- **Sounds** are the game's or [your own](#sounds-of-your-own). A hum that never stops is a sound of
  three seconds that comes every 60 ticks: by chance, so the pauses differ, as with vanilla's fires.
- `at` is a point in the block, `0.5, 1.0, 0.5` the middle of its top, as its model stands as made: with
  its front to the north, z = 0. It turns with the block, and so does the way of `flies`. For a torch say
  where the flame is on one that stands on the ground.
- `every` is how many ticks go by on average, for one block and a player within 16 blocks. Particles come
  a quarter as often further away, and not at all past 32 blocks. Each player sees them at other moments.
- A player is shown 12 a tick at most, whatever stands around: of a hundred torches some flicker at a
  time. Vanilla's torch would be `every(8)` close by.
- The blocks of [structures that move](machines.md#structures-that-move) do it too, where they are and turned as
  they are. Those that only one player is shown give nothing off.

This costs you nothing while the game runs: no plugin is called for it. It costs players' lines some 50
bytes for each.

## Files of your own in the resource packs

### Other pictures for the game's own things

One picture (PNG) is enough for players of both editions:

```rust
Content::new()
    .picture_change(PictureChange::new("block/stone", include_bytes!("../assets/stone.png")))
    .picture_change(PictureChange::new("entity/pig/pig_temperate", include_bytes!("../assets/pig.png")))
    // Four pictures, one below the other.
    .picture_change(PictureChange::new("block/lava_still", include_bytes!("../assets/lava.png")).moves(PictureMoves::every(4)))
```

- The name is that of Java's resource packs, without `textures/` and `.png`. Flint knows what Bedrock calls the same picture
  (`blocks/log_oak`, `entity/pig/pig_v3`), and puts right what lies otherwise there, such as chests.
- Things lie in it where they lie in the game's own. It may be larger, by two, four or eight times. Those of blocks and items are
  squares.
- About 600 of Java's 2,900 have none like them on Bedrock. Then only Java players see the new one, and the server says so as it starts.
  Where several of Java's are one picture there (a sheep and its wool, most paintings), those that nobody changes stay in it as the game has them.
- Players of Bedrock see items stand still.
- The [`gallery`](../examples/gallery/src/lib.rs) example lets the disc on top of the game's jukeboxes turn.
- A whole texture pack needs no plugin around it, whether it is [Bedrock's](addons.md#texture-packs-and-what-an-add-on-changes-of-the-games-looks)
  or [Java's](addons.md#resource-packs-for-java): put it into `plugins/`.

### Any other file

Anything a resource pack can change, a plugin can: how blocks take light, the colours of the sky, the game's screens. The two
editions have packs of different kinds, so each file is for one of them:

```rust
Content::new()
    // Below the pack's `assets/`.
    .java_file("minecraft/post_effect/creeper.json", include_str!("../assets/creeper.json"))
    // As it is in the pack.
    .bedrock_file("lighting/global.json", include_str!("../assets/lighting.json"))
    // For Java players with the companion mod.
    .look("sun.strength", 3.0)
```

- Flint checks that JSON is JSON and a PNG is a PNG, and nothing more: what is in the files is
  between the plugin and the game.
- A file Flint makes itself (a plugin block's model, the list of its pictures) stays as it is, and
  of two plugins that bring the same file the first one counts. The log names what was left out.
  Lists are put together instead, so that each file need only have what the plugin changes: Java's texts
  (`minecraft/lang/`), sounds (`minecraft/sounds.json`), fonts and atlases, and Bedrock's `blocks.json`, `sounds.json`,
  `biomes_client.json`, `texts/*.lang`, `textures/terrain_texture.json`, `textures/item_texture.json`,
  `textures/flipbook_textures.json`, `sounds/sound_definitions.json`, `ui/_ui_defs.json` and `ui/_global_variables.json`. And
  `ui/chest_screen.json`, which Flint writes if a plugin has
  [pictures behind menus](screens.md#menus-with-a-picture-of-your-own).
- The pictures of a plugin block have fixed places: `gems:ruby_block` has its at
  `gems/textures/block/ruby_block.png` on Java and `textures/blocks/gems/ruby_block.png` on
  Bedrock, so files that belong next to them (`ruby_block_n.png`, `ruby_block.texture_set.json`)
  go there.
- The Bedrock pack says that it goes with Vibrant Visuals (`pbr`). Each player turns that on in
  the video settings; a server cannot.
- `look` settings are for shaders, which a plain Java game has none of. The
  [companion mod](../../companion/README.md#the-servers-look) hands them to its own and lists them.
- Paths have small letters only, but for the names of Bedrock's own that have large ones (`texts/en_US.lang`,
  `textures/ui/White.png`). Consoles take at most 80 letters.

## Mods in players' games

A Java player may have mods in their game, and some of those talk with servers: maps, voice, far
land. They do it with the game's custom payload packets, on a channel that has a name. A plugin can be
the other end:

```rust
fn enable() -> Result<Self, String> {
    server::open_mod_channel("example:hello")?;
    Ok(Self)
}

fn on_mod_message(&mut self, player: Player, channel: String, data: Vec<u8>) -> Outcome {
    info!("{}'s game says {} bytes on {channel}", player.name, data.len());
    if let Err(why) = player.send_to_mod(&channel, b"hello yourself") {
        warn!("{why}");
    }
    Outcome::Allow
}
```

- What the bytes mean is up to the mod. They come from a player's machine, so check them like
  anything from outside.
- `player.has_mod("example:hello")` says whether the game told the server that a mod listens there. Not
  every mod says so, and in the first moments after joining none has. Sending to a game without the
  mod does no harm.
- One message holds up to 1 MiB from the server, and what the game allows from the player (32 KiB).
- Up to 32 channels for each plugin; those of `minecraft` and `flint` are the server's. A plugin hears
  only of the channels it opened, and they close when it stops.
- Bedrock players have no mods: nothing comes from them, and sending is an error. Nobody needs a mod to
  play, so give the others another way to the same thing where there is one.
