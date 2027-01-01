# Players

*A chapter of the [guide to Flint's plugins](../README.md).*

## Looking after players

What a server's staff needs is about one player at a time. All of it works for Java and
Bedrock players, and ends when your plugin stops or the player leaves.

<!-- code: let other: Player -->
```rust
p.allow_flight(true);                                   // fly in survival
p.set_flight(Flight { allowed: true, flying: true, speed: 4.0 });
p.hold_still(true);                                     // their keys move them no more
p.hide(Some("staff.vanish"));                           // seen only with that permission
p.show();
p.open_inventory(&other, PlayerItems::Inventory, true)?; // move things in and out of it
p.open_workstation(Workstation::Anvil)?;                 // an anvil, with no anvil
server::open_disposal(p.id, "Trash", 3)?;                // a chest that forgets
server::set_player_time(p.id, Some(PlayerTime { ticks: 18000, moving: false }));
server::set_player_weather(p.id, Some(Weather::Clear));
p.set_list_name(Some("§c[Admin] §fSteve"));
p.set_list_order(10);                                    // near the top of Java's list
p.set_name_tag(Some(&NameTag::new().prefix("[Admin] ").colour(TextColour::Red)))?;
```

- **Flying:** a player who may fly takes no fall damage. `speed` is a multiple of creative
  mode's, 0 to 10. It outlives a change of game mode; creative and spectator players may
  always fly. Who glides with an elytra gets a push from `p.boost_glide(None)`, as from a firework
  rocket: for rings in the air to fly through, or a wind that carries.
- **Hiding:** other players lose the hidden one from the world and from the player list,
  and are not told when they come or go in it. With a permission named, whoever has it
  sees them still, and that follows `/perm` within a second. A player who joins is shown
  to the others *after* `on_announce`, so hide them there to have nobody catch a glimpse.
  `online_players` still lists them: ask `can_see` before you tell one player about
  another.
- **Out of the picture:** `p.keep_out_of_view(&[&other.uuid])` leaves a player's body out of what one other
  sees, and nothing else: they stay in the player list, in chat and in commands. For whoever looks through a
  doorway into another place and must not see who really stands behind it.
- **Unnoticed:** hiding is for the eyes alone: mobs still attack a hidden player, commands
  find them, a pressure plate gives them away. `p.set_unnoticed_by(Onlookers::all())` ends that,
  or name what you mean: `Onlookers::MOBS`, `BLOCKS` (plates, tripwires, sculk), `ITEMS` (nothing is
  picked up), `SLEEPERS`, `COMMANDS` (of players who may not see them: names, selectors, `/list`)
  and `PLAYERS` (the same players hear and see nothing of what they do; a block that is
  placed or broken is there or gone all the same). `p.vanish(seen_by)` does both, `p.appear()` takes both back.
- **Another player's things:** `open_inventory` shows the real inventory (backpack, then
  hotbar, then armour from the head down and the offhand) or ender chest, wherever its
  owner is. Changes go both ways at once. With `can_change` false nothing can be moved.
  It closes when the owner leaves.
- **Players who are away** are found with `KnownPlayer::find(name or UUID)`, or
  `server::known_players()` for the names of everybody the server remembers:

  <!-- code: let spawn: Location -->
  ```rust
  let who = KnownPlayer::find("Steve").ok_or("never been here")?;
  if let Some(a) = who.away() {
      // a.location, a.game_mode, a.health, a.food, a.level, a.last_seen (seconds since 1970)
  }
  let carried = who.items(PlayerItems::Inventory)?;       // 41 slots, or 27 of the ender chest
  who.set_item(PlayerItems::Inventory, 0, None)?;
  who.move_to(spawn)?;                                     // they come back there
  p.open_items_of(&who, PlayerItems::EnderChest, true)?;   // like `open_inventory`
  ```

  All of these do the same for a player who is online, so a command need not ask. What is
  changed is in the player's file within a second, and is what they find when they come
  back, even in the next moment. Each player who is asked for is read from the disk: go
  through hundreds of them over several ticks, not in one call.
- **Room on a full server** for some: their permission is asked for by UUID, as they are not here yet.
  Bans and the allow list come first, and another plugin may still refuse them.

  ```rust
  fn on_login(&mut self, _name: String, uuid: String, _edition: Edition, _address: Option<String>) -> LoginOutcome {
      if permission::of(&uuid, "club.slot") { LoginOutcome::Admit } else { LoginOutcome::Allow }
  }
  ```
- **Why somebody left:** in `on_quit`, `player.kicked()` is the reason the server sent them away with
  (`/kick`, a ban, a plugin, too long without a move). None: they went by themselves, or their line broke.
- **What they play with:** `player.client()` has the game's version, the device (`Android`, `Xbox`, `Windows`;
  Java does not tell), whether they use a keyboard, a touch screen or a controller, how far they want to see and
  whether they are left-handed. A Java game says what it calls itself (`brand`: `vanilla`, `fabric`), which may be
  anything. Use it to be kind (bigger buttons for a thumb), not to shut somebody out.
- **Away from the keyboard:** `player.idle()` is for how long they have done nothing: no step, no click, no
  word, no look around. The example [`afk`](../examples/afk/src/lib.rs) shows who is away and lets the others sleep
  without them.
- **Workstations:** crafting table, anvil, grindstone, cartography table, loom, smithing
  table and stonecutter. What is left in them goes back to the player, and an anvil opened
  this way never wears down.
- **A sky of their own:** `ticks` is the time of day it starts at. It goes on from there as
  the world's time does when `moving` is true, and stands still when it is false.
  From 24000 on it is a time of another day than the world's, and the player sees that day's moon:
  `ticks: 4 * 24000 + 18000` is a midnight without one. `server::day(None)` says which day it is.
- **The player list:** `set_list_name` has it show another name (Java's Tab key, Bedrock's
  pause screen). A Bedrock player is sent the renamed player's skin again with it, so do not
  use it for something that changes every second. `set_list_order` moves a player up or down
  in Java's list; Bedrock sorts its own.
- **The name above a player's head:** `set_name_tag` puts text before and after it, gives it
  a colour, or shows none at all (`NameTag::new().hidden()`). Everyone else sees it, on both
  editions; the name itself stays, for commands and in the chat. Java's list shows the same
  unless `set_list_name` says otherwise. Java knows such names from teams alone, so for its
  clients the player is on a team of their own: the rules of the team they really are on
  (`/team`) stay, but teammates no longer see them while they are invisible.
- **Lines about players:** answer `on_announce` with other words or with silence.
- **Other servers:** `p.transfer("play.example.org", 25565)` sends a player there: their game leaves
  this server and joins that one by itself, on both editions. Java and Bedrock players most often
  need another port or address (`p.edition`), and a Java server must let such players in
  (`accepts_transfers = true` in Flint's `flint.toml`). Nothing goes along with them, so servers that
  share anything do it themselves, with web requests or a database. The example
  [`hub`](../examples/hub/src/lib.rs) has a menu of servers.

## What the anti-cheat finds

Flint knows how fast players can run, how far their arms reach and how long digging takes, and
undoes what no honest game does ([docs/anti-cheat.md](../../docs/anti-cheat.md)). Plugins hear of
each such thing, and may see it another way than the server's settings do:

<!-- code: self.testers: Vec<String> -->
```rust
fn on_suspicion(&mut self, player: Player, what: Suspicion, details: String, times: u32, prevents: bool) -> SuspicionOutcome {
    if self.testers.contains(&player.uuid) {
        return SuspicionOutcome::LetThrough;      // nothing is undone, written down or counted
    }
    if what == Suspicion::Reach && times == 10 {
        flint_plugin::warn!("{} {details}", player.name);   // hits from too far away: 4.12 blocks at least, ...
    }
    SuspicionOutcome::Allow                       // as the server's owner set it up
}
```

- `times` is how often it was the same thing within a minute. It can come with every tick of a
  player who flies, so do little, and wait for a few of them before you tell anybody: a bad line
  alone can look odd now and then.
- `prevents` says what is going to happen: whether it is undone, or only watched (as with Bedrock
  players, unless the owner wants it otherwise). `Cancel` undoes it in any case.
- When several plugins answer, `LetThrough` counts more than `Cancel`.
- Kinds that the owner switched off are not looked for, and players who may fly or are in creative
  mode are left alone anyway: a plugin that moves players in its own way needs none of this if it
  pushes them (`set_velocity`), moves them (`teleport`) or lets them fly.
- `player.suspicions()` is what there was since they joined, and how often.

The [`staff`](../examples/staff/src/lib.rs) example tells whoever has its permission, with a word to
click on that takes them there, and has `/suspects` and `/trust <player>`.

## Scores and teams

The game's own scoreboard is open to plugins: what `/scoreboard` and `/team` show and change.
It is saved with the world, both editions' players see it, and data packs and the owner's
commands work on the same scores.

```rust
Objective::new("arena.points", "§6Points").show(ScorePlace::Sidebar)?;
player.add_score("arena.points", 1)?;
for (who, points) in server::scores("arena.points") { /* the highest first */ }

Team::new("arena.red", "Red").colour(TextColour::Red).no_friendly_fire().set()?;
player.join_team("arena.red")?;
```

- **An objective** is a score with a name. `new` makes one that only plugins and commands
  count; with `counting("playerKillCount")` (`deathCount`, `health`,
  `minecraft.mined:minecraft.stone`...) the game counts by itself. `show` puts it in the
  sidebar, in the player list or below the names above heads, for everybody. A sidebar for
  one player alone is `set_sidebar`.
- **`set`** can be called again at any time, in `enable` for example: it makes the objective
  or the team only if there is none of that name, and otherwise changes how it looks. Scores
  and members stay.
- **Who has a score** is named by a string: a player's name (also while they are away), an
  entity's `uuid`, or any word, for a line in the sidebar that is nobody's.
- **A team** gives its players' names a colour and something before and after them, says
  whether they can hurt each other, and who sees the names above their heads, hears of
  their deaths and is pushed out of the way: `TeamSide::{Everyone, Nobody, OwnTeam,
  OtherTeams}`.
- There is one list for everybody, so begin the names with your plugin's id, and take away
  with `remove_objective` and `remove_team` what is not to outlast the plugin.
- Bedrock knows no teams of its own: its players see the colours and the words around the
  names, and the rules hold for them too, but for who sees which name: there, a name is
  hidden from everybody or from nobody.
- **A tag** (`/tag`) is a word that a player or a mob has, for commands and data packs to find them by:
  `player.add_tag("arena.red")?` and then `@a[tag=arena.red]`, also in `server::select`. `has_tag`, `remove_tag` and `tags` go with it, in
  JavaScript `player.addTag('arena.red')`. The world keeps them, so take away what is over.

## Records, borders and finding places

**Statistics** are what the game counts for each player, as in Java's statistics screen. The
kinds are `mined` (blocks), `crafted`, `used`, `broken`, `picked_up` and `dropped` (items),
`killed` and `killed_by` (kinds of entity), and `custom` for the rest (`play_time`, `jump`,
`walk_one_cm`, `deaths`...). **Advancements** are those of the game and of data packs:

```rust
let stone = p.statistic("mined", "minecraft:stone");
let blocks = p.statistic("mined", "");                    // all of a kind together
let hours = p.statistic("play_time", "") / 72_000;       // those of `custom` go by their names alone, too
p.set_statistic("custom", "jump", 0)?;
for (kind, what, count) in server::statistics(p.id) { /* all that are not 0 */ }

if !p.has_advancement("minecraft:story/mine_diamond") { /* ... */ }
p.grant_advancement("mypack:welcome")?;                  // with its toast and its rewards
p.grant_step("minecraft:adventure/adventuring_time", "minecraft:plains")?;
for a in server::advancements() { /* a.id, a.title, a.parent, a.criteria */ }
```

**Who has the most of it**, of everybody who was ever here, online or not, `top_statistic` says, and `statistic_of`
is how much one of them has, by their UUID. `/top` takes no more than this:

```rust
for (i, r) in server::top_statistic(10, "play_time", "")?.iter().enumerate() {
    p.send_message(&format!("§6{}. §f{} §7{} h", i + 1, r.name, r.value / 72_000));
}
for known in server::known_players() {
    let deaths = server::statistic_of(&known.uuid, "deaths", "")?;
}
```

`p.has_played_before()` is false for who comes for the first time, for as long as they stay: a starter kit, a word to
everybody who is here.

### As it is counted

`on_statistics` tells of each of those numbers when it grows. That is the shortest way to quests, jobs
and rankings: the game has done the counting, whichever way a player did it. Say first which of them you
need, or your plugin is called for every block and every step:

<!-- code: impl Shown { fn pays(&mut self, player: &Player, coins: i32) {} } -->
```rust
fn enable() -> Result<Self, String> {
    server::hear_statistics(&["mined", "killed:zombie", "custom:walk_one_cm"])?;    // whole kinds, or single ones
    Ok(Self::default())
}

fn on_statistics(&mut self, player: Player, counted: Vec<Counted>) {
    for c in counted.iter().filter(|c| c.kind == "mined" && c.what.ends_with("_ore")) {
        self.pays(&player, 5 * c.by);                       // `by`: so many more; `now`: all of them
    }
}
```

It comes after the tick, with all that was counted in it, and for ways and times (`play_time`,
`walk_one_cm`...) once a second. What a plugin writes itself with `set_statistic` is not told.
`on_inventory_change` does the same for what a player has with them: which slots hold something else
now, and what was in them, whether they picked it up, were given it, ate it or lost it.

The example [`quests`](../examples/quests/src/lib.rs) is made of these two: things to mine, to strike
down, to make and to bring, with a bar that says how far one is.

### Advancements and coming back

An advancement of the plugin's own is a file (`data/<plugin>/advancement/welcome.json`): see
[data pack files](land.md#world-generation-and-other-data-pack-files). Bedrock players have no
advancements screen: they get the message in the chat and the rewards.

**Where players come back:** `p.set_respawn_point(Some(location))` works without a bed there, and
`None` sends them to the world's spawn, which is `server::set_spawn_location(location)`.

**Borders** are the world border of a dimension, or one that a single player has in its place:

<!-- code: let x: f64; let z: f64 -->
```rust
Dimension::Overworld.set_border(Border::around(0.0, 0.0, 2000.0))?;                 // for all
let ring = Border::around(x, z, 200.0).moving_to(20.0, 5 * 60 * 20).harm(1.0, 0.0); // 5 minutes
p.set_border(Some(ring))?;                                                          // for p only
p.set_border(None)?;
```

In JavaScript and Python the middle may be a place or whoever is there: `server.setBorder('overworld', { center: [0, 0], size: 2000 })`,
`player.set_border({"center": player, "size": 200})`.

Bedrock's own game has no world border: Flint shows its players a wall that they cannot walk
through either. A player's own border holds in the dimension they were in when they got it, is
what they see, are stopped and harmed by, and cannot build past, and ends when they leave or
your plugin stops. Mobs, arrows and blocks go by the dimension's.

**Finding places:** the nearest structure or biome, or the nearest of a tag. This can take
seconds, so it goes on in the background, and the answer comes later:

<!-- code: self.search: u32 -->
```rust
self.search = p.block_pos().find_structure("#minecraft:village")?;

fn on_place_found(&mut self, request: u32, found: Option<FoundPlace>) {
    // found.id: "minecraft:village_plains"; found.pos (a structure's y says nothing)
}
```

A search asks what the world generator would build, so it finds land nobody has been to, as
`/locate` does. A plugin can have four under way. `pos.structures()` is the other way round:
[which structures a place is in](land.md#land-as-it-was-the-first-time).

**Points of interest** are what mobs look for: beds (`minecraft:home`), bells (`minecraft:meeting`),
villagers' workstations (`minecraft:farmer`: a composter), hives, Nether portals, lodestones and
lightning rods. The game keeps a list of them, so nobody has to go through the blocks:

```rust
let here = p.block_pos();
let beds = here.points_of_interest(48, "minecraft:home")?; // up to 128 blocks, the nearest first
let empty = beds.iter().filter(|b| b.free > 0).count();    // `taken`: the mobs that have it
p.send_message(&format!("{} beds, {empty} of them empty", beds.len()));
here.find_point_of_interest("minecraft:nether_portal")?;   // the nearest up to 256 blocks away
```

The list knows only what is loaded; the search also looks at land that is saved, and its answer comes
to `on_place_found` too.

**Showing the way:** `p.set_compass(Some(pos))` has a player's compass point to a place instead of
the world spawn (`None`: there again), and [a mark on the locator bar](screens.md#marks-on-the-locator-bar)
shows it without a compass. Compasses turn in circles in another dimension than the place's, and in
the Nether and the End altogether on Bedrock and on Java before 1.21.9.

**The land:** `server::set_biome(from, to, "minecraft:cherry_grove")` changes the biome of a box
of blocks (its colours and weather, and which mobs come), `pos.light()` says how light it is from
torches, from the sky, and as a mob feels it now, and `server::roll_loot(table, location, who,
luck)` gives what a chest, a mob or a data pack's own table would hold.

The [`scout`](../examples/scout/src/lib.rs) example has a command for each of these.

## All that they carry

A kit, a shop, a game that lends everybody the same things:

<!-- code: let gate: BlockPos; let kit: Vec<Option<ItemStack>> -->
```rust
// Five diamonds for a pearl, if they have them and there is room for it.
let pearl = ItemStack::new("ender_pearl", 1);
if server::count_items(player.id, "diamond") >= 5 && server::room_for(player.id, &pearl) > 0 {
    server::take_item(player.id, "diamond", 5);
    player.give_stack(&pearl)?;
}

// Into the game: their own things are kept in a stash, which outlives a restart.
for (slot, item) in server::inventory(player.id).iter().enumerate() {
    stash::set(&player.uuid, slot as u32, item.as_ref())?;
}
server::set_inventory(player.id, &kit)?;

// And out of it again.
let mut own = vec![None; 41];
for kept in stash::items(&player.uuid)? {
    own[kept.slot as usize] = Some(kept.item);
}
server::set_inventory(player.id, &own)?;
stash::remove(&player.uuid)?;
```

- The slots are those of `inventory`: hotbar 0 to 8, the rest of the backpack to 35, armour from the feet (36) to the head
  (39), and the other hand (40).
- `set_inventory` replaces all of it. Slots the list does not reach are empty then, so `&[]` takes everything, also what they
  hold on the mouse pointer or have lying in a crafting grid. If one of the items is wrong, nothing changes.
- In JavaScript and Python it can be said by slot: `server.setInventory(player, { 0: 'iron_sword', 39: 'iron_helmet' })`, and
  `server.setInventory(player)` takes everything.
- Their ender chest, level and effects stay as they are: `set_ender_slot`, `set_experience` and `clear_effects` change those.

## Fights

What a fight feels like is made of three things, and plugins have a say in each: how far a blow throws
somebody, how soon the next one counts, and what happens when nothing is left.

<!-- code: impl Shown { fn falls(&mut self, player: i32) -> bool { any() } } -->
```rust
fn on_dying(&mut self, entity: Entity, _cause: String, _attacker: Option<i32>, totem: Option<ItemStack>) -> DyingOutcome {
    if entity.kind == "minecraft:player" && totem.is_none() && self.falls(entity.id) {
        return DyingOutcome::Save(2.0);                     // knocked out: they live, with one heart
    }
    DyingOutcome::Allow                                     // `Die` would not even let a totem help
}

fn on_knockback(&mut self, _entity: Entity, push: Vec3, cause: KnockbackCause, _by: Option<i32>) -> KnockbackOutcome {
    match cause {
        KnockbackCause::Shot => KnockbackOutcome::Cancel,   // arrows throw nobody
        _ => KnockbackOutcome::Change(Vec3 { x: push.x * 0.5, y: push.y, z: push.z * 0.5 }),
    }
}

player.set_rest_after_hurt(Some(0))?;                       // every blow counts; None: as the game has it
player.set_absorption(8.0)?;                                // four golden hearts, until harm uses them up
player.set_breath(300)?;                                    // and `breath()` says how much is left
```

- `push` is all that belongs to one blow, whichever way the server's rules of combat work it out:
  sprinting, Knockback, Punch, the resistance of armour. It is asked about once, and the same on both
  editions. What a player does themselves (jump, run) is not in it.
- `player.damage_with(6.0, "magic", None)?` hurts somebody in a way of its own: the kind of damage, one of the game's or a
  [data pack's](land.md#world-generation-and-other-data-pack-files) (`"arena:laser"`), says whether armour and shields help, how
  it sounds and what the message says when they die of it. With `Some(id)` at the end it is that player's or mob's doing.
- After a blow the game lets nobody be hurt for half a second, except by something stronger, and then
  only by as much as it is stronger. That time is what `set_rest_after_hurt` changes: 0 for fights with
  fast blows, longer for calmer ones. A mob keeps it, a player has it until they leave.
- `p.attack_strength()` is how far what a player hits with has recharged since their last blow, from 0 to 1: a
  weapon of yours can wait for the full swing before it does something special.
- Whoever is saved is saved where they are: in the void or in lava they are asked about again soon, so
  put them somewhere else. `/kill` and what plugins do themselves ask nobody, and neither do the ender
  dragon and armour stands.
- `on_ignite` is about the burning, not about the flames: who stands in them is hurt by them anyway
  (`on_damage`, `minecraft:in_fire`).

The example [`brawl`](../examples/brawl/src/lib.rs) has players knocked out until a friend helps them up, and
`/brawl` changes the rules: combos, sumo, or a last round in which no totem helps.

### Potions and beacons

`on_splash` comes once for each bottle that breaks and each time a cloud does its work, before
anybody gets anything. It says whom it reaches, with how much of it (1 next to it, less farther away),
and you say who is spared:

<!-- code: impl Shown { fn team_of(&self, who: Option<i32>) -> Option<u32> { any() } } -->
```rust
fn on_splash(&mut self, splash: Splash) -> SplashOutcome {
    let team = self.team_of(splash.thrower);
    splash.sparing(|id| self.team_of(Some(id)) == team)     // or `Change`, with other strengths
}
```

`potion` is the bottle, `cloud` the cloud's id if it is one, `effects` what is in it (none in a bottle of
water, which puts out fires and hurts endermen). Afterwards `on_effect` and `on_mob_effect` still ask
about each effect by itself, wherever it comes from: an arrow, a command, a witch. A beacon asks
`on_beacon` about each player and each effect, so that it can be there for those who built it only.

## Protecting land

Land that strangers cannot change is asked of plugins more than anything else, and it has many doors: a
bucket, a boat, a bow from afar, a bed whose other half lies across the border, bone meal, a piston or
water from next door. The example [`claims`](../examples/claims/src/lib.rs) shuts them all. Flint's own
tests have a stranger try every item on every kind of block and creature in such a claim, and all sorts
of things next door, so it is a good place to start from. What it hears of:

- **What players do with their hands:** `on_block_break`, `on_block_hit`, `on_block_place`, `on_interact`,
  `on_interact_entity`, `on_plate_press`, `on_mount`. In `on_interact` look at the clicked block and at the
  one in front of the clicked side (`server::clicked()`): a painting or fire goes there.
  `server::other_half(pos, &block)` is where the head of a bed, the upper part of a door or the second chest of
  a large one is, which may lie on the other side of the border.
- **What they do from afar:** `on_projectile_hit`, `on_entity_damage` (`attacker`), `on_push`.
- **What the world does:** `on_block_change`, `on_piston`, `on_dispense`, `on_hopper_move`,
  `on_tree_grow`, `on_portal_open`, `on_lightning`. Here the question is where it comes from:

<!-- code: impl Shown { fn may(&self, who: &Player, at: BlockPos) -> bool { any() } fn reaches(&self, from: BlockPos,
  to: BlockPos) -> bool { any() } } -->
```rust
fn on_block_change(&mut self, pos: BlockPos, _old: String, _new: String, cause: BlockCause) -> Outcome {
    let from = server::get_origin();
    if let Some(player) = from.entity.and_then(|e| server::get_player(e.id)) {
        return Outcome::allow_if(self.may(&player, pos)); // jumps on the crops, freezes the pond, has bone meal
    }
    // Water, fire and sculk from outside stay outside.
    Outcome::allow_if(from.block.is_none_or(|block| self.reaches(block, pos)))
}
```

A block that is kept does nothing else either: TNT does not light, sand does not fall, a bucket stays empty.

Give Flint the land that is protected with `server::hear_changes` whenever it changes, as the example does. Then
nothing waits for your plugin where nobody's land is (see [only the changes you need](events.md#only-the-changes-you-need)).

## Disguises

A mask that makes a fox of whoever puts it on, a king among his people whom nobody knows, a game of
hide and seek in which everybody is a barrel: a disguised player looks like something else to
everybody but themself, on both editions.

```rust
player.disguise(&Disguise::of("minecraft:fox").nameless())?;
player.disguise(&Disguise::of("minecraft:sheep").data("{Color:14b}"))?; // as /summon takes it
player.disguise(&Disguise::of("ruby_knight").name("§cSir Ruby"))?;     // a mob of this plugin's
player.disguise(&Disguise::person(NpcSkin::Custom("stranger".into())).nameless())?;
player.undisguise();

player.disguised_as(); // Option<Disguise>: also one that another plugin made
```

- What others see goes where the player goes and looks where they look. It swings its arm, crouches,
  burns, glows, sits in a boat, is hurt and dies with them, and holds and wears what they do, where
  games draw that on its kind: a zombie wears their helmet, a cow does not. Mobs with a shape of their
  own play their movements for walking, attacking, being hurt and dying.
- A click or a blow on it is one on the player, for the game and for your events. What can be clicked
  and hit is as large as the kind they are seen as, though they are as large as ever for walls
  and arrows.
- Over its head is the name that is over the player's without it (`set_name_tag`'s too), another one
  (`name`) or none (`nameless`). Chat, death messages and the player list still name the player.
- `Disguise::person` has a skin of yours, a player's or the game's own, as
  [people](mobs.md#people-who-are-no-players) do.
- A `minecraft:block_display` or `minecraft:item_display` stands there as a block or a thing
  (`.data("{block_state:\"minecraft:barrel\"}")`). It hangs from its corner, so give it
  a `transformation` that moves it half a block back; and games let nobody click on a display or hit it.
- It cannot be anything that is not alive (a boat, an arrow) nor the ender dragon.
- It stays through death and other worlds, and goes when the player leaves or your plugin
  stops: put it on again in `on_join`, as the example does.
- Players do not see their own disguise, so tell them of it.

The [`masks`](../examples/masks/src/lib.rs) example has two masks to wear, and `/mask as <what>` for
operators.

## Models on their bodies

A backpack, a quiver, a hiker's blanket roll: a player can wear a [model of yours](blocks.md#models-and-shapes) on the
trunk of their body, where everybody sees it, and they too from the outside. Java and Bedrock players need
nothing for it but your pack.

```rust
player.wear_model("pack", &WornModel::new("leather_pack"))?;
player.wear_model("pack", &WornModel::new("leather_pack").moved(0.0, 0.05, 0.0).posed(ModelPose::new(0.0, 180.0)).scaled(0.9))?;
player.take_off_model("pack");
player.worn_models(); // what this plugin has them wear, by its names
```

- The name is yours: another model under it takes the place of the first. A plugin can put up to
  four on one player.
- **Where it sits:** the model is drawn as if the player stood in it and looked north. Their trunk
  fills the box from 4, 0, 6 to 12, 12, 10 of it. What they have on their back begins behind 10, or behind 11
  where it should clear a chestplate. `moved` goes by blocks: to their right, up, and behind them.
- It turns, leans and lies down as their body does when they sneak, swim, crawl, glide and ride.
- **Before their own eyes** it would be in the way, so a player who looks down that far does not see their own.
  Flint works out for each model how far that is: soon for what is ahead of the eyes, such as straps, and only far
  down for what is on the back. Make the two models of their own, so that one doesn't take the other with
  it. (A server doesn't know who looks at themself from outside: it is gone there too while they look down.)
- It is a look and nothing else: it takes no slot, nobody can hit it, and it is no entity that
  another call would find. What is in a backpack is up to you (a stash, say, as [item menus](screens.md#menus-and-the-screen) show them).
- It can't be seen on somebody who is invisible, [disguised](#disguises), a spectator, asleep or dead.
- It stays through death and other worlds, and goes when they leave or your plugin stops: put it on again in
  `on_join` and for everybody who is online in `enable`.
- An elytra or a cape on the same back goes through it. Take the model off while they wear one, if it looks bad
  with yours (`on_wear`).

The [`masks`](../examples/masks/src/lib.rs) example has a tortoise shell for the back.

## Skins for players

A uniform for each team, a costume from a shop, the skin of a friend: a plugin can give players
another skin while they play. It is on their body, in their hand, in the menus and on the player list,
for everybody and for themself, on both editions.

<!-- code: let value: String; let signature: String -->
```rust
player.set_skin(NpcSkin::Player("Notch".into()))?;      // anybody who has the game
player.set_skin(NpcSkin::Custom("knight".into()))?;     // one of your `Content::skin`s
player.set_skin(NpcSkin::Textures((value, Some(signature))))?; // one that a skin service signed
player.reset_skin();

player.skin();         // Option<NpcSkin>: what a plugin gave them, also another one
player.signed_skin();  // Option<NpcSkin>: what they wear now, to keep or give to somebody else
```

- What the server has is on them at once: your own skins, signed ones and those of players who are
  here. The skin of anybody else is asked for at Mojang, which takes a moment. `on_skin(player, skin,
  problem)` tells you when it is on them, or why it cannot be had.
- **Java games show only skins that Mojang signed on a player**, and your own are not. Flint has them
  signed if the server's owner has a free key for it (`mineskin_key`, see [skins](../../docs/skins.md)):
  once for each skin, for all players and for good. Without a key, or in the few seconds until it is
  back, other Java players see a person with your skin in the player's place, much as with a
  [disguise](#disguises), and the player sees their old skin on themself. Bedrock games take any skin.
- A Java player's own game has to make their body anew to show it to them: they see the screen
  *Loading terrain* for a blink. It waits until they are neither dead, asleep, riding, eating nor
  in a screen.
- It stays through death and other worlds, and goes when the player leaves or your plugin stops. So
  write down who wears what, and put it on again in `on_join`, as the example does.
- A disguise goes before it, and brings it back when it ends.

The [`wardrobe`](../examples/wardrobe/src/lib.rs) example has three skins in a menu, and
`/skin of <player>`.

## Animations for players

A plugin can move the bodies of players too: a slash from below, a roll, a bow before the king. Draw
the animations in Blockbench (*Bedrock Entity*, with the bones `root`, `waist`, `head`, `rightArm`,
`leftArm`, `rightLeg` and `leftLeg`), hand over the exported file, and play them by the last word of
their names:

```rust
// In content():
Content::new().player_animations(
    include_str!("moves.animation.json"),
    // What a Java game without the companion mod shows in place of them.
    &[("slash", PlainMove::Whack), ("roll", PlainMove::Spin)],
)

// Later:
player.play("slash")?;
```

A bone the animation has stands as it says, whatever else the player does; the others go on walking,
sneaking or holding a shield. The head goes on looking where the player looks, turned by that much
more. An animation fades in and out by itself, and the next one takes over from where the last one
is, so blows of a combo flow into each other. (It takes 0.15 seconds to fade out: have a whole turn
of the body done by then, or it turns back.) One that loops, or stays at its end, goes on until
`Player::stop_playing`. Formulas work as in mobs' animations if they ask for the time only
(`query.anim_time`) and the animation has a length. [Particles and sounds](mobs.md#mobs-of-your-own) work as there
too: sparks along a blade, a stamp. They come from the player's feet, from one of the bones above, or from
`rightItem` and `leftItem`, the hands, and every player near sees and hears them, with or without the mod.

- **Bedrock** players see it on others and on themselves from outside. Through their own eyes they
  see the game's own blow.
- **Java** players with the [companion mod](../../companion/README.md) see the same, and through their own
  eyes what the bone `view` does: their hand and the item in it.
- **Java** players without it see the movement named for it, if any: a blow (`Whack`), a thrust
  (`Stab`), or a body that lies flat and spins (`Spin`; on others only, since the game would make
  their own player small).

Only looks change: the player's box, reach and speed stay. `on_blow` says when a player strikes, at
somebody or at nothing, and how far the weapon had recharged. The
[`duel`](../examples/duel/src/lib.rs) example has a greatsword with three blows that follow each other.

## Sitting, lying down, crawling

```rust
// On the ground where they stand. (On stairs: the middle of the lower half, looking away from the upper one.)
player.sit_at(player.location)?;

player.set_pose(BodyPose::Lying)?;
player.set_pose(BodyPose::Crawling)?;
player.set_pose(None)?;
```

It works on both editions with nothing installed, and everybody sees it. The example
[`lounge`](../examples/lounge/src/lib.rs) has `/sit`, `/lay` and `/crawl`, and a right click that sits down on
stairs and slabs.

- **Sitting:** `sit_at` takes any place and any player or mob (`server::sit_at`). They sit on that
  point and look the way it does. When the block under it goes, they get up. It is a ride on something
  nobody sees, so `on_mount` is asked first, and `on_dismount` tells that they got up, to a free place
  before it. Blocks of your own can have [seats](blocks.md#furniture-blocks-larger-than-a-block-and-seats) instead.
- **Lying:** on the back, as in a bed. They look about from close to the ground and can click and chat,
  but not walk. From outside they see themselves on the belly.
- **Crawling:** they go about as in a gap one block high, slowly, and fit through one. Steps of half a
  block are no obstacle for a Java player. A Bedrock player crouches on slabs and the like, for
  there it takes a whole block over the head.
- Whoever plays with Java 1.20.4 or older sees a small yellow box over themselves from outside.
- They get up by sneaking, and when they take off, glide, sit down on something or go to bed:
  `on_get_up` tells of it. Set the pose again there to keep somebody down. Dying ends it, and so
  does the plugin that asked for it when it stops.
- Checked with unit tests and the test players of both editions, not yet in a real Bedrock game.

## Players see their own body

Through their own eyes the game shows players a hand and nothing else. With one line in `content()`
they look down and see themselves, with what they wear, walking, sneaking and sitting as they do:

```rust
Content::new().own_body()
```

- **Bedrock** players need nothing for it. A character creator's skin has a layout that the server's
  pack cannot know: such a body is drawn in the colours of its shirt, trousers and shoes. Patterns on
  armour (trims) do not show.
- **Java** players see it with the [companion mod](../../companion/README.md); without it nothing changes.
- Head and arms are left out: the hand and what it holds are the game's own, as ever. While somebody
  swims, crawls, glides or sleeps there is no body to see.
- `player.show_own_body(false)` turns it off for one player, until they leave. Write down who wants
  that, and say it again in `on_join`.

## Clicks on a phone

With a mouse or a controller one button hits and another uses. On a touch screen a tap on somebody is a
blow. To use them players press a button on the screen, which Bedrock's game shows only while the server
says what stands on it. Flint says it for all that the game does with a mob ("Milk", "Trade", "Feed"), and
"Talk" for people who are no players as soon as a plugin has `on_interact_entity`. For everybody else with
whom a click does something because of your plugin, say it, or nobody can click on them on a phone:

<!-- code: let npc: Entity -->
```rust
let cow = server::spawn_entity("minecraft:cow", at, None)?;
server::set_touch_button(cow, Some("Ask the oracle"))?;
npc.set_touch_button(Some("action.interact.opencontainer"))?; // "Open", in each player's language
player.set_touch_button(Some("Trade with me"))?;              // for a click on another player
```

- Your word takes the place of the game's own. An empty one takes the button away, `None` leaves it to
  the game again.
- It is one line of up to 64 characters, better one or two words. The keys of Bedrock's own texts
  work as well: `action.interact.talk`, `action.interact.trade`, `action.interact.ride.horse` ("Ride"),
  `action.interact.use` ("Use Item"), `action.interact.read`, `action.interact.give`.
- A mob keeps it when it is saved, a player until they leave.
- Nobody else sees any of it, and nobody else needs it: `on_interact_entity` is the same for all.

The [`watchman`](../examples/watchman/src/lib.rs) example has one who is asked for news, and tests that say
what the button shows. The words were checked with scripted clients, not on a real phone yet.
