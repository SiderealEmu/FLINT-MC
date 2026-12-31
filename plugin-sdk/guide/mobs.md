# Mobs and people

*A chapter of the [guide to Flint's plugins](../README.md).*

## Mobs of your own

```rust
fn content() -> Content {
    Content::new().mob(
        CustomMob::new("ruby_knight", "Ruby Knight", "minecraft:zombie")
            .person(include_bytes!("../assets/ruby_knight.png"))
            .health(40.0)
            .damage(4.0)
            .burns_in_daylight(false)
            .data(r#"{IsBaby:0b,equipment:{mainhand:{id:"gems:ruby_sword"}},drop_chances:{mainhand:0.0f}}"#)
            .drops("gems:ruby", 1, 3)
            .experience(12)
            .sounds("gems:chime", "minecraft:entity.iron_golem.hurt", "minecraft:entity.iron_golem.death")
            .spawns(&["#minecraft:is_forest"], 15, 1, 2)
            .egg(include_bytes!("../assets/ruby_knight_egg.png")),
    )
}
```

A mob of your own is one of the game's mobs underneath: it moves, thinks, fights, breeds and
is hit as the one it is made like, until you say otherwise. `server::spawn_entity`,
`/summon`, `/kill @e[type=gems:ruby_knight]`, spawners and trial spawners know it by its id,
events give that id as the entity's `kind`, and the world keeps it.

- **Its look** is that of the mob it is made like, or with `person` (`slim_person` for thin
  arms) a player's shape with a skin you draw, 64x64 pixels like any player's skin, or with
  `shape` one you make (below). A person holds and wears what it is given. Some zombies are young, which shows as a small person: say
  `{IsBaby:0b}` in its `data` to have grown ones only.
- **Its strengths** are attributes: `health`, `speed`, `damage`, `size`, or `attribute` with
  any the game's mob has (`"minecraft:follow_range"`, `"minecraft:armor"`).
- `data` is what every new one gets, written as for `/summon`: what it holds, a name over its
  head, `{PersistenceRequired:1b}`. What `/summon` or a plugin gives a single one goes first.
- `drops` replaces what the game's mob drops; say it once for each item. What it holds and
  wears still drops by the game's chances (`drop_chances`).
- `spawns` lets it turn up by itself in some biomes, in the light and on the ground the game's
  mob needs, counted against the same limit. Mobs that never do so in the game (golems,
  villagers) don't here either.
- It does not turn into another mob: no drowned zombie, no zombified piglin. Its young, and
  the zombies that come to help one, are of its own kind. It never turns up on another mob's back
  or with one on its own, as young zombies on chickens do.
- `egg` makes `gems:ruby_knight_spawn_egg`, an item for hands, dispensers and spawners.
- Without the plugin its mobs stay in the world as plain ones, and are themselves again when
  it is back.

**A shape of its own** is made in [Blockbench](https://www.blockbench.net), as a *Bedrock
Entity*. Export the geometry and the animations, and save the picture:

```rust
CustomMob::new("ruby_beetle", "Ruby Beetle", "minecraft:spider").shape(
    MobShape::new(include_str!("../assets/ruby_beetle.geo.json"), include_bytes!("../assets/ruby_beetle.png"))
        .animations(include_str!("../assets/ruby_beetle.animation.json"))
        .head("head"),
)
```

Players of both editions see it with nothing installed. It plays its animations by their
names (`walk` is what Blockbench writes as `animation.beetle.walk`):

| Name | When |
| --- | --- |
| `idle`, `walk` | all the time, one or the other |
| `attack` | it strikes a blow |
| `hurt` | something hurts it |
| `death` | it dies; without one it falls over, as the game's mobs do |

`entity.play("flutter")` plays any of them on top of `idle` or `walk`, before `attack` and
`hurt`, until it ends (one that loops, or stays as it ended, plays until
`entity.stop_playing()`). Whatever has no animation of that name is just not moved.
The bone named with `head` turns to where the mob looks.

- The mob underneath gives it its box (what one hits and bumps into) and its seats, so pick
  one of about the same size. `size` makes both larger, and its young are small.
- It is made of boxes: at most 64 bones and 512 boxes, within 32 blocks of its feet. Java
  players have an entity for every bone with boxes, so a mob that turns up in dozens should
  have few.
- Smooth and straight keyframes both work, up to 64 animations of at most ten minutes. When a
  bone is larger one way than another, bones on it that are turned look a little different on
  Java.
- The picture is a PNG, 16 to 512 pixels a side. Pixels that are half see-through work.
- On Java, players in spectator mode see the mob underneath as a ghost, and a name is over its
  head only when it is always to be seen (`CustomNameVisible`).
- The dead are gone after a second, so a `death` may take that long.

*What it holds* is in a bone called `rightItem` (its main hand) or `leftItem` (its off hand),
on the arm that is to move it. Such a bone needs no boxes. The game's own people have them at
`[-6, 15, 1]` and `[6, 15, 1]`, on arms that hang down from `[-5, 22, 0]` and `[5, 22, 0]`: an item is
three pixels below its bone and three before it, and points ahead. A shape without these bones
shows nothing in its hands. The ruby beetle carries the ruby you give it below its horn:

```rust
entity.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new("gems:ruby", 1)))?;
```

*What it wears* counts as it does for any mob, and is seen on it with `.armour()`:

```rust
MobShape::new(include_str!("../assets/clockwork_guard.geo.json"), include_bytes!("../assets/clockwork_guard.png"))
    .armour()
```

It is drawn on the bones called `head`, `body`, `rightArm`, `leftArm`, `rightLeg` and `leftLeg`, those
that are there, and moves with them. It is as large as the largest box of the bone, so it looks right where
that has about the form of a person's: 8x8x8 pixels for a head, 8x12x4 for a body, 4x12x4 for arms and legs. A
bone without boxes wears it at a person's size. The game's armour is seen, dyed leather too, and
plugins' own with the look they have on players; trims, the shimmer of enchantments, elytra and
blocks on heads are not. Players on Java before 1.21.4 do not see it, nor copper before 1.21.9. The
clockwork guard of the `gems` example puts on what you give it.

*Formulas* (Molang) can stand for any number of an animation, as you type them into Blockbench:
`math.sin(query.anim_time * 180) * 20` swings a tail once every two seconds. Angles are in
degrees. An animation that is all formulas and has no length goes on for ever. The legs of the
game's own mobs go by how far they went, so that they keep step at any speed, and yours can too:

```json
"leg_left": { "rotation": ["math.cos(query.modified_distance_moved * 38.17) * 80 * query.modified_move_speed", 0, 0] }
```

| After `query.` or `q.` | What it is |
| --- | --- |
| `anim_time`, `life_time`, `delta_time` | seconds since the animation began, since the mob is there, since the last look |
| `modified_distance_moved`, `modified_move_speed` | how far it has walked, and how long its strides are (0 to 1) |
| `ground_speed`, `vertical_speed` | blocks a second |
| `target_x_rotation`, `target_y_rotation` | where its head looks, in degrees |
| `health`, `max_health` | half hearts |
| `is_on_ground`, `is_moving`, `is_in_water`, `is_on_fire`, `is_baby`, `is_alive`, `is_riding`, `has_rider` | 1 or 0, as in `query.is_on_fire ? 30 : 0` |

All of `math.` is there but what is random (`random`, `die_roll`): the players around it are to see the
same. There are no variables. `anim_time_update` can make an animation's time go by
something else than time, such as `"query.modified_distance_moved * 0.1"`. The plugin's log says
which formula cannot be read, and why.

*Particles and sounds* can come with a movement: dust under a foot, a breath, a roar. In Blockbench, add keyframes to
the *Particle* and *Sound* lines of an animation's *Effects*, and type what it gives off as the *Effect*. The ruby beetle sheds red dust from its wings
as it beats them, and one hears them:

```json
"particle_effects": {
    "0.6": [
        { "effect": "minecraft:dust{color:[0.9,0.1,0.3],scale:0.6}", "locator": "wing_tip_left", "pre_effect_script": "variable.count = 3; variable.spread = 0.1;" },
        { "effect": "minecraft:dust{color:[0.9,0.1,0.3],scale:0.6}", "locator": "wing_tip_right", "pre_effect_script": "variable.count = 3; variable.spread = 0.1;" }
    ]
},
"sound_effects": {
    "0.6": { "effect": "minecraft:entity.parrot.fly", "pre_effect_script": "variable.volume = 0.6; variable.pitch = 0.7;" }
}
```

- An effect is named as in [`spawn_particle`](sounds.md#particles-of-your-own), a sound as in `play_sound`. A name without a colon
  is the plugin's own, or else the game's.
- It comes from a *locator* of the shape (a point you put on a bone), from the middle of a bone's turning if you name a bone, and
  from the mob's feet if you name nothing. It stays where it came out while the mob goes on.
- The script says how much: `variable.count`, `variable.spread` and `variable.speed` for particles, `variable.volume` and
  `variable.pitch` for sounds, with formulas if you like. One [from a file](sounds.md#whole-effects-from-a-file) is told whatever variables
  you name.
- What a movement that loops gives off comes each time round.

**Telling mobs what to do** works for every mob, the game's too:

<!-- code: let intruder: Entity -->
```rust
let id = server::spawn_entity("gems:ruby_knight", at, None)?;
let there_is_a_way = server::walk_to(id, player.location.point(), 1.2)?;
server::set_attack_target(id, Some(intruder.id))?;
```

- `walk_to` sends it somewhere, 1.2 times as fast as it usually walks. It finds the way
  itself and forgets about wandering until it is there or gets no closer (`is_walking` says
  whether it is still on its way). `stop_walking` calls it off. A mob with somebody to fight
  does that first and goes on afterwards. Slimes, squid, bats, shulkers, phantoms, ghasts and
  vexes find no ways, so it fails for them. The order does not outlast a restart; a
  [task](#guards-and-companions) does. A place on a [ship or lift](machines.md#lifts-ships-and-trains) goes along
  with it.
- `set_attack_target` sets it on a player or mob, or has it let go (`None`), and
  `attack_target` says whom it is after. What cannot fight only looks.
- `look_at` turns its head; call it each tick to keep it there.
- `attribute` and `set_attribute` read and change strengths of players and mobs
  (`"minecraft:scale"`, `"minecraft:attack_damage"`). The world keeps them.
- `add_bonus` adds to one of them, or takes from it, for as long as there is a reason, and `remove_bonus` takes that away again: see
  [below](#stronger-for-a-while).

### Stronger for a while

More reach while a player holds your tool, less weight on the deck of a ship, a mob that grows with each fight: a bonus stands beside the
attribute's own value under a name of yours. So plugins do not get in each other's way, and nobody has to remember what it was before.

<!-- code: let mob: Entity -->
```rust
player.add_bonus("block_interaction_range", "grip", AttributeChange::Add, 3.0)?;     // three blocks further
player.add_bonus("movement_speed", "boots", AttributeChange::AddShare, 0.2)?;         // a fifth faster
mob.add_bonus("scale", "rage", AttributeChange::Multiply, 0.5)?;                      // half as large again
player.remove_bonus("block_interaction_range", "grip")?;                              // as before
```

- The same name again takes the place of the first; saying the same thing twice costs nothing.
- A bonus stays when a player dies, and is gone when they leave, when a mob's chunk goes out of play and when your plugin stops. The world
  does not keep it: give it in `on_join`, and in `enable` to whoever is on already. A player who gets a bonus on `max_health` back in
  `on_join` has the health they left with.
- `server::bonuses(player.id, "movement_speed")` tells of all of them, whoever they are from: items, effects, sprinting, other plugins,
  `/attribute`.
- Reach is something only Java's game is told. On Bedrock `block_interaction_range` says how far Flint lets a player reach, and no arm gets
  longer than Bedrock's game makes it.

### An entity's data in plain words

What `spawn_entity`, `merge_entity_data`, a mob of your own and a disguise take is the data Java's game keeps of an entity, under
[its names](https://minecraft.wiki/w/Entity_format). Plain words will do as well:

<!-- code: let at: Location -->
```rust
let boss = server::spawn_entity("minecraft:zombie", at, Some("{name:'§cBoss',health:200,scale:2,equipment:{hand:'iron_sword'}}"))?;
server::merge_entity_data(boss, "{glowing:true,ai:false}")?;
```

- The game's names may be written small, large or with `_`: `customName`, `noAi`, `line_width`, `lineWidth`.
- `name`, `nameVisible`, `baby`, `persistent` (it stays when nobody is near), `velocity`, `effects`, `ai: false` and `gravity: false` mean
  what they say.
- `health: 200` is as much as it has from now on, more than such a mob can have usually, too. (`Health`, the game's own word, stays
  within what it can have.) `maxHealth` and `scale` are its attributes.
- `saved: false` and `seenBy: ['<uuid>']` are [`set_saved` and `show_only_to`](screens.md#what-only-one-player-sees) in the same call.
- An item is just named, in `item` of an `item_display` and in `equipment`: `{ hand: 'bow', helmet: 'gems:crown' }`; a block as in
  commands, `block_state: 'oak_log[axis=x]'`. (Not in the `data` of a mob of your own: it is read before there are any items.)
- The `color` of a sheep is `'red'`, the `size` of a slime `3`, and the `value` of an `experience_orb` is how much it gives.
- A firework is a `firework_rocket` with `colors` (`['red', '#ffcc00']`), and if you like `fade` (colours too), `shape` (`small_ball`,
  `large_ball`, `star`, `creeper`, `burst`), `trail`, `twinkle` and `flight` (1 to 3 as in the game; 0: it goes off where it is). Several
  bursts at once are a list, `explosions: [{ colors: ['red'] }, { colors: ['blue'], shape: 'star' }]`.

### Mobs that trade

A mob made like a villager or a wandering trader trades as soon as there is a file for what it sells: `trade_set/<its name>/level_1.json`,
under the plugin's id. The files are those of Java's own data packs for its villagers, so what you know of them holds here, and a
[world file](land.md#world-generation-and-other-data-pack-files) brings them.

```rust
Content::new()
    .mob(CustomMob::new("pedlar", "Pedlar", "minecraft:villager").attribute("minecraft:max_health", 24.0))
    .world_file("gems/trade_set/pedlar/level_1.json", r#"{ "amount": 1, "trades": ["gems:lamp", "gems:ruby"] }"#)
    .world_file(
        "gems/villager_trade/lamp.json",
        r#"{ "wants": { "id": "minecraft:emerald", "count": 2 }, "gives": { "id": "gems:lamp" }, "max_uses": 8, "xp": 5 }"#,
    )
    .world_file(
        "gems/villager_trade/ruby.json",
        r#"{ "wants": { "id": "gems:ruby" }, "gives": { "id": "minecraft:emerald", "count": 3 }, "max_uses": 4, "xp": 10 }"#,
    )
```

- **Items of plugins** stand in `wants`, `additional_wants` and `gives` by their ids. That goes for every data pack on the server.
- **Levels**: with a file for `level_2` the mob gets a bar of experience and learns that too, after 10 points, then up to `level_5` after
  70, 150 and 250. Those numbers are the game's, on both editions.
- **New goods** come when something has sold, twice a day at most, and what is asked for a lot costs more, as at any villager. It
  needs no workplace for that and never takes up a job. With `"flint:restocks": false` in `level_1.json` nothing comes after it has sold out.
- **Flint's own words** in these files: a set with `"flint:groups": [{ "amount": 1, "trades": [...] }, ...]` is drawn from several lists, one after the
  other. A trade with `"flint:one_of": [{...}, {...}]` is one of these trades, for each mob another. With `"flint:reward_experience": false` the
  player gets no experience.
- The offers of one mob are there to be read and changed as [a villager's](screens.md#trade-screens) are, `on_trade` and `on_offers`
  tell of it, and `known_trades(Some("gems:pedlar"))` lists what it may sell.
- The game's own villagers sell other things with a file in their place: `minecraft/trade_set/farmer/level_1.json`.

### Changing the game's own mobs

```rust
fn content() -> Content {
    Content::new()
        .mob_change(MobChange::new("minecraft:zombie").health(30.0).damage(5.0).burns_in_daylight(false))
        .mob_change(MobChange::new("minecraft:creeper").speed(0.3).experience(15).sounds("", "gems:growl", "gems:growl"))
        .mob_change(MobChange::new("minecraft:enderman").never_spawns(&["*"]).spawns(&["#minecraft:is_end"], 10, 2, 4))
}
```

Every zombie there is has 30 half hearts now, on both editions, wherever it comes from. Endermen turn up in the End only. Whatever
you leave out stays as the game has it.

- **Its strengths** are the same attributes as for a mob of your own. `experience`, `fireproof`, `burns_in_daylight` and `sounds`
  (now and then, when hurt, when dying; `""` is silence) can be changed too. What it drops is changed by a
  [`LootChange`](game.md#loot).
- **Where it turns up by itself**: `spawns` says how often and how many at once in some biomes, instead of what the game or a data
  pack has there, and `never_spawns` that it does not. Biomes you do not name stay as they are, and where you name one twice, the last
  counts (`"*"` is all of them). It still needs the light and the ground it needs in the game. Spawners stay, and so does what comes with
  a structure: blazes in fortresses, guardians, patrols. Animals mostly come with new land, so land that is there already keeps those it has.
- **It is never saved in the world.** Zombies that were there before have it as well, and when the plugin goes they are as they
  were. A zombie that a command or a plugin gave other strengths keeps those.
- **What the game deals by chance or by size**: a horse has just the health and speed that you say, and so have all horses. Slimes,
  magma cubes and sulfur cubes keep the health, speed and strength of their size. A tame wolf has at least the 40 it has in the game.
- A mob of your own that is made like a zombie has what is said of zombies, but for what you say of it.
- Where two plugins say something of the same strength of the same mob, the later one's word counts, and the log names both.

## Guards and companions

`walk_to` sends a mob somewhere once. A **task** is what it does until it is told something else, and a
**fighter** is whom it fights meanwhile, and how. Both work for the game's mobs, for a plugin's own and
for [people who are no players](#people-who-are-no-players), on both editions:

<!-- code: let gate: Location; let tower: Location -->
```rust
let guard = Npc::new("Guard").movable().vulnerable().spawn(gate)?;
guard.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new("minecraft:iron_sword", 1)))?;
guard.set_task(PatrolTask::back_and_forth([gate, tower]).resting(100))?;
guard.set_fighter(Some(&Fighter::against(["#flint:monsters"]).striking_back().blows(6.0)))?;
```

| Task | |
|---|---|
| `FollowTask::after(&player.uuid)` | after a player, a mob or a person. They set out when it is 6 blocks and stand when it is 3 (`between(3.0, 6.0)`). With `jumping(12.0)` they appear next to whom they lost, as pets do |
| `StayTask::near(at, 8.0)` | they do as they like within so many blocks of a place. With less than 1.0 they stand there, and come back when they are pushed off |
| `PatrolTask::round(places)` | from place to place and from the last to the first; with `back_and_forth` the way they came. `resting(100)` is how many ticks they stand at each. `on_arrive` tells of each place |
| `AvoidTask::from(["#flint:monsters"], 10.0)` | they do as they like, and run when one of these comes nearer than so many blocks |

- A fight comes first, then `walk_to`, then the task, which goes on where it was. It takes the place of
  their wandering and of nothing else: a sheep that follows still eats.
- `at_speed(1.3)` makes them hurry. Pets that sit, mobs on a lead and those who ride something wait.
- Whom they follow may be away for a while, or in another dimension: they do as they like until they meet
  again.

A `Fighter` goes after whom you say, and after nobody else: `Fighter::default()` is a zombie that leaves
everybody alone.

- `Fighter::against` takes kinds of creatures (`minecraft:creeper`, `minecraft:player`, `gems:ruby_knight`,
  `minecraft:mannequin` for persons), tags (`#minecraft:raiders`), and `#flint:monsters` and
  `#flint:animals` for all that the game counts as such. They have to see them, within 16 blocks or what
  `seeing` says.
- `striking_back`: also whoever hurts them. `guarding(&player.uuid)`: also those who hurt that player, and
  those that player hurts, as a wolf does. `and_natural_foes`: also those their kind goes after.
- They fight as their kind does: a skeleton with its bow, a creeper with a bang. With `blows(6.0)` they
  walk up to them and hit for so much damage (2.0 is a heart), with `arrows(4.0)` they shoot from up to 15
  blocks away, `every(20)` ticks. So pigs, villagers and persons can fight, who by nature do not. A bow in
  the hand is drawn; without one the arrows come all the same.
- They spare whom they guard and follow, and everybody on their own team: put guards into one
  ([teams](players.md#scores-and-teams)), and none is hit back for an arrow that went astray. Players in creative and
  spectator mode, and all players on peaceful, are safe from them.
- One with a task does not leave it far behind: after as many blocks as they see they give up, and go back.
- `on_target` tells of each fight, and can call it off. `set_attack_target` sets a fighter on somebody of
  whatever kind.

Tasks and fighters are saved with the mob. They go on after a restart, and without your plugin, until
`end_task` and `set_fighter(None)`. Monsters vanish as ever when nobody is near (`set_stays`).

`find_way` tells which way they would take, without sending them there. For a player it is the way of
somebody who walks, opens doors and swims, to be shown to them for instance:

<!-- code: let exit: Location -->
```rust
let way = server::find_way(player.id, exit.into())?; // up to 96 blocks of it
for step in way.steps.iter().step_by(2).take(20) {
    server::spawn_particle("minecraft:happy_villager", step.center(), 1, Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 0.0, Some(&[player.id]))?;
}
if !way.arrives {
    player.send_message("There is no way all the way there.");
}
```

The example [`garrison`](../examples/garrison/src/lib.rs) has guards with swords and bows who stand, walk their
rounds or come with you, and a baker who runs from monsters: `/guard`.

## Pets, young ones and leads

`entity.mob()` tells what a mob is like: whose it is, whether it sits, how old it is, whether it looks for a
mate, what its lead is tied to, whom it is angry at, its saddle and what it wears. All of that can be
changed too:

<!-- code: let wolf: Entity; let friend: Player; let foal: Entity; let cow: Entity; let horse: Entity; let post:
  BlockPos; let statue: Entity; let boss: Entity -->
```rust
// `wolf` and the others are entities of an event, `entities_near` or `target_entity`.
if wolf.belongs_to(&player) {
    wolf.set_sitting(true)?;
}
wolf.set_owner(Some(&friend.uuid))?;                    // the friend need not be here; None: wild again
foal.set_baby(Some(24_000))?;                           // grown up in 20 minutes; None: now
cow.set_in_love(600, Some(&player))?;                   // as if the player had fed it
horse.set_saddle(Some(&ItemStack::new("minecraft:saddle", 1)))?;
horse.set_body_gear(Some(&ItemStack::new("minecraft:diamond_horse_armor", 1)))?;
horse.set_lead(Some(LeadEnd::Fence(post)))?;            // or LeadEnd::Entity(player.id); None: off it
statue.set_thinks(false)?;                              // stands still, looks at nobody
boss.set_stays(true)?;                                  // does not vanish when nobody is near
```

- A pet that gets an owner is tamed as with bones or fish, with the health that comes with it. From one
  owner to the next it stays as it is, sitting or hurt.
- The game's own rules hold, and an error says which one is in the way: a horse does not sit, a
  villager goes on no lead, a cow that had a calf rests, a lead reaches no further than twelve blocks.
- Zombies and piglins stay babies, whatever the number.
- `on_lead` asks before a player puts something on a lead, ties it or takes it off, `on_lightning`
  before a bolt strikes. What plugins do themselves is not asked.

The example [`kennel`](../examples/kennel/src/lib.rs) keeps pets and horses safe from everybody but their
owner, and lightning away from them; `/pets` calls them, has them stay and gives them away.

## People who are no players

A shopkeeper, a guide, a guard at the gate: `Npc` is a person who looks like a player on both
editions and is none.

<!-- code: let coin: ItemStack -->
```rust
Content::new().skin("keeper", include_bytes!("../assets/keeper.png"), false) // a player's skin

let otto = Npc::new("§6Otto")
    .described("§fClick to trade")             // a line under the name
    .skin(NpcSkin::Custom("keeper".into()))    // or Player("Notch"), Textures(..), Default
    .watching(8.0)                             // looks at the nearest player in 8 blocks
    .movable()                                 // can walk, fall and be pushed
    .spawn(at)?;                               // `at` says where they look as well
server::set_equipment(otto.id, EquipmentSlot::MainHand, Some(&coin), None)?;
otto.walk_to(player.location, 1.0)?;           // at 1.0 as fast as a player walks
otto.swing_arm(Hand::MainHand)?;
```

- Without `movable` and `vulnerable` nothing moves them and nobody hurts them but players in
  creative mode. `posed` has them crouch, sleep, swim or glide; for one who sits, `mount` them
  on something, such as a display.
- A click on them is `on_interact_entity` and a blow `on_blow`, for both hands and also when
  nothing can hurt them. On phones there is a [button](players.md#clicks-on-a-phone) for the click. To know them again, look at what they are like (`entity.npc()`), or
  keep their UUID.
- `NpcSkin::Player` is the skin that player wears now. The games ask Mojang for it, so it can
  take a moment to appear, and a player who is not found leaves one of the game's own skins.
  Your own skins come with the resource pack on Java; Bedrock players are sent them.
- In the game they are mannequins (`minecraft:mannequin`): `/kill` and `/data` know them, and
  the world keeps them, also when your plugin is gone. With `server::set_saved(id, false)`
  they go when the server stops, for plugins that put them back themselves.
- `entity.set_npc(&npc)` changes them where they stand. Start from `entity.npc()`.

The [`market`](../examples/market/src/lib.rs) example has somebody who sells its things. In [JavaScript](../js/README.md#people-and-floating-texts)
and [Python](../python/README.md#people-and-floating-texts) people who always stand in the same place are just said.

## Raids

```rust
let raid = Raid::start(player.block_pos(), 2)?; // as an omen of level 2 does; it needs a village
for raid in Raid::all(Dimension::Overworld) {
    server::broadcast(&format!("Wave {} of {}: {} raiders", raid.wave, raid.waves, raid.raiders.len()));
}
raid.stop();
```

`on_raid` tells of each step. A raid that a player's omen is about to bring (`RaidStep::Starts`) can be
cancelled there. `raid.raiders` are entities of the wave that are still in it, to make them glow or to give
them something; `raid.heroes` are the UUIDs of the players who killed one. The example
[`watchman`](../examples/watchman/src/lib.rs) announces the waves and rewards the heroes.
