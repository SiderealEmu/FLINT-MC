# Events and calls

*A chapter of the [guide to Flint's plugins](../README.md).*

## Events

Implement any of these `Plugin` methods. Leave out the ones you don't need: Flint stops
sending an event that no plugin handles, so unused events cost nothing.

A method you do write answers `Outcome::Allow` when one event is none of its business.
`Outcome::Unhandled` is what the methods you leave out answer: Flint takes it as "never tell me
of these again".

An event that comes often and matters only at times need not be heard in between.
`server::hear("on_block_hit", false)` stops it from the next one on, whatever its method would say,
and `true` has it come again:

```rust
server::hear("on_block_hit", true)?; // the duel begins: blows on blocks matter now
```

A plugin that starts, or starts anew, hears of everything it has a method for. What was asked for by
itself (timers, forms, commands, settings, answers from the web) can't be stopped this way. `herald`
hears of what shots hit only as long as that is forbidden.

A plugin with items of its own needs clicks and dug blocks only when one of them is in the hand. Say so in
`enable`, and all the others cost it nothing:

```rust
server::hear_with("on_interact", &["gems:*"])?;          // all of this plugin's items
server::hear_with("on_block_break", &["gems:drill"])?;   // what is in the main hand as a block breaks
```

This is for `on_interact`, `on_item_release` and `on_consume` (the item that is used) and for `on_block_break`,
`on_block_hit` and `on_swing` (what is in the main hand). An empty list brings all of them back.

A plugin with blocks of its own says the same of those, whatever is in the hand:

```rust
server::hear_on("on_interact", &["gems:*"])?;            // clicks on this plugin's blocks
server::hear_on("on_block_break", &["#minecraft:beds"])?; // and beds that somebody breaks
```

This is for `on_interact`, `on_block_hit` and `on_block_break`. Said together with `hear_with` for the same event,
one of the two is enough: it comes with your items on any block, and on your blocks with any item.

| Method | When | Can cancel |
| --- | --- | --- |
| `on_login` | someone is about to join (name, UUID, edition, address) | `LoginOutcome::Deny(reason)`, or `Admit`: they come in even if the server is full |
| `on_join`, `on_quit` | a player joined or is leaving (`Player::kicked` tells why the server sent them away, if it did) | |
| `on_ready` | the game of a player who joined shows the world now, a moment after `on_join` or many seconds on a slow device: the time for a title, a scene or a sound | |
| `on_announce` | the server is about to tell everyone that a player joined, left or died (`Announcement`) | yes (nothing is said), or other words (`ChatOutcome::Rewrite`) |
| `on_chat` | a chat message | yes, or rewrite it (`ChatOutcome::Rewrite`), or say how the whole line looks (`ChatOutcome::Format("§6[VIP] Alex§7: §f{message}")`) |
| `on_command`, `on_complete` | one of your commands is used, or tab-completed (Java) | `Cancel` shows the usage |
| `on_player_command` | a player runs any command, vanilla ones too (operators may write those `minecraft:pardon`) | yes |
| `on_console_command` | the console runs a command, or somebody by RCON (`remote`); what plugins run is not told | yes |
| `on_block_break`, `on_block_place` | a player breaks or places a block, or pours out a bucket (`face`: the side of the clicked block a new one goes against) | yes |
| `on_block_drops`, `on_entity_drops` | a block that goes, or a mob that dies, is about to drop its items and experience (see [what is left behind](game.md#what-is-left-behind)) | `DropsOutcome::Cancel` (nothing drops), or other drops (`Change`) |
| `on_block_hit` | a player hits a block, which starts to dig it (`face`: the side they hit) | yes (the block stays whole) |
| `on_shown_block_click` | a player clicked on a block that only they are shown (`attack`: with the button that hits) | |
| `on_interact` | a player uses an item or right-clicks a block (`server::clicked()` tells which side, and where on it; for a bucket or a boat used in the air, where it will act) | yes |
| `on_interact_entity` | a player right-clicks a mob or another entity | yes |
| `on_move` | a player moved (every movement packet, so keep it quick) | yes (they are put back) |
| `on_toggle_sneak` | a player starts or stops sneaking | |
| `on_jump`, `on_toggle_sprint` | a player jumped; started or stopped sprinting | |
| `on_toggle_flight` | a player who may fly takes off, or stops flying in the air. With `set_flight` anybody may, so a plugin that lets them and cancels the take-off hears of a second jump in the air | yes (they go on as they were) |
| `on_toggle_glide` | a player starts to glide with an elytra, or has stopped | starting: yes |
| `on_get_up` | a player whom a plugin had [lie down or crawl](players.md#sitting-lying-down-crawling) got up by themselves | |
| `on_wear` | a player's armour or off hand is another item than before (`was`), whichever way it came to be | |
| `on_item_break` | something a player held or wore is worn out and gone | |
| `on_effect`, `on_effect_end` | a player is about to get an effect, or a stronger one than they have (`source` is the entity that gives it, if one does); one ran out or was taken away | getting one: yes |
| `on_splash` | a thrown potion broke, or a cloud of one does its work (`reached`: which players and mobs, and how strongly from 0 to 1; see [potions](players.md#potions-and-beacons)) | `SplashOutcome::Cancel` (it does nothing to anybody), or only to some (`Change`, `Splash::sparing`) |
| `on_beacon` | a beacon is about to give a player its effect, as it does every four seconds | yes |
| `on_heal` | a player who is hurt is about to get health back (`HealCause`: food, a peaceful world, regeneration or a potion) | `HealOutcome::Cancel`, or another amount (`Change`) |
| `on_experience` | a player is about to get the experience of an orb they picked up | `ExperienceOutcome::Cancel`, or another number (`Change`) |
| `on_swap_hands` | a player presses the swap-hands key (handy for opening a menu) | yes |
| `on_emote` | a Bedrock player does an emote; its id is a UUID (a way to open a menu without a command, where there is no key for it) | yes (others do not see it; the player's own game plays it anyway) |
| `on_drop_item`, `on_pickup_item` | a player throws an item out, or walks over one | yes |
| `on_consume` | a player finishes eating or drinking | yes |
| `on_item_release` | a player lets go of an item they held in use for `ticks` ticks: one of your own that is held, or a bow, a trident, a shield, a meal they did not finish (see [items held in use](items.md#items-held-in-use)) | |
| `on_game_mode_change` | a player's game mode is about to change | yes |
| `on_change_dimension` | a player arrived in another dimension | |
| `on_teleport` | a command, an ender pearl or a chorus fruit is about to put a player somewhere else (`TeleportCause`; portals: `on_portal`) | yes (they stay) |
| `on_sleep`, `on_wake` | a player lies down in a bed, or got up from it | sleeping: yes (they stay up) |
| `on_night_skip` | enough players have slept long enough, and the morning is about to come | yes (the night goes on, they sleep on, and it asks again after five seconds at the soonest) |
| `on_set_spawn` | a bed or a respawn anchor is about to be the place where a player comes back | yes (that place stays where it was) |
| `on_hold_slot` | a player turned to another slot of the hotbar | |
| `on_pick_item` | a player wants the item of what they point at in their hand, with the middle mouse button (`Picked`: a block or an entity) | yes (they go on holding what they hold) |
| `on_hunger` | a player is about to lose a point of food | yes |
| `on_swing` | a player swung their arm at nothing: a click of the attack button with no block or entity in reach (`item` is what they hold; `Player::looking_at` finds what is further away) | |
| `on_blow` | a player swung their arm at somebody or at nothing: whom it struck and how far the weapon had recharged | |
| `on_level_change` | a player's experience level changed | |
| `on_craft` | a player crafted something, at any table that makes things from a recipe (`item` with how many; `recipe` is its id) | |
| `on_recipe_unlock` | a player is about to learn a recipe for their recipe book | yes |
| `on_make` | a machine made something: a furnace, a smoker, a blast furnace or a campfire cooked, a brewing stand brewed, a crafter crafted (`used` and `made` are the items; once for each time) | |
| `on_fuel` | a furnace, a smoker, a blast furnace or a brewing stand is about to use one of its `fuel`, which `lasts` so many ticks (in a stand: potions) | `AmountOutcome::Cancel` (it goes out, and asks again after five seconds), or for longer or shorter (`Change`) |
| `on_prepare_make` | one of those machines is done and about to give what it made (see [what the game does by itself](game.md#what-the-game-does-by-itself)) | `MachineOutcome::Cancel` (it makes nothing and starts anew), or other items (`Change`) |
| `on_enchant` | a player enchanted an item at an enchanting table | |
| `on_prepare_enchant` | an enchanting table is about to offer a player something for the item in it (see [what the game does by itself](game.md#what-the-game-does-by-itself)) | `EnchantOutcome::Cancel` (it offers nothing), or other offers (`Change`) |
| `on_item_wear` | something a player holds or wears is about to wear down by `amount`, with `left` until it breaks | `AmountOutcome::Cancel` (it does not), or another amount (`Change`) |
| `on_mend` | the experience a player picked up is about to repair something they hold or wear, by so many `points` | `AmountOutcome::Cancel` (it goes to their other things, and to them), or another number (`Change`) |
| `on_trade` | a player bought something from a villager or a wandering trader | |
| `on_offers` | a villager has these new offers besides those it had, or a wandering trader comes to know what they sell | `OffersOutcome::Cancel` (nothing new), or other offers (`Change`) |
| `on_villager_job` | a villager is about to take up a job (`farmer`), or to lose the one it had, as its block is gone and it never sold anything | yes (it stays what it was; its block is free for another) |
| `on_advancement` | a player finished an advancement (its id, and its title when it has a place on the screen) | |
| `on_statistics` | something was counted of a player: blocks mined, mobs killed, items made (after the tick, all at once; ways and times once a second). Say which with `hear_statistics` ([records](players.md#as-it-is-counted)) | |
| `on_inventory_change` | there is something else in a player's slots than before, whatever the reason (after the tick, with what `was` there; 0 to 8 the hotbar, 9 to 35 the rest, 36 to 39 armour from the feet up, 40 the off hand) | |
| `on_sounds` | the players named with `shape_sounds` are about to hear all this (once a tick, at its end; see [changing what players hear](sounds.md#changing-what-players-hear)) | other sounds for a player in place of one, or none (`SoundsOutcome::Change`) |
| `on_open_container`, `on_close_container` | a player looks into a block or an entity: a chest, a furnace, a cart, a villager's trades (`screen` is the game's name for it, `minecraft:generic_9x3`); or closed that screen | opening: yes (it stays shut) |
| `on_loot` | a chest, a barrel or a cart that came with a loot table is looked into for the first time, or broken, or reached into by a hopper (`items` are what the table gives) | `LootOutcome::Cancel` (it is empty), or other items (`Change`) |
| `on_move_items` | a player is about to move items on a screen of the game's, their own inventory too (`changes` are the slots that will hold something else; see [the game's own screens](game.md#the-games-own-screens)) | yes (nothing moves) |
| `on_prepare_result` | something is about to come out of a crafting grid, an anvil or another work block (see [the game's own screens](game.md#the-games-own-screens)) | `MadeOutcome::Cancel` (nothing does), or something else (`Change`) |
| `on_hopper_move` | a hopper, a cart with a hopper or a dropper is about to move an item from one block or entity into another | yes (it stays, and a hopper asks again after its usual pause) |
| `on_damage` | a player is about to be hurt (`cause` is the vanilla damage type, `amount` is before armor) | `DamageOutcome::Cancel`, or another amount (`Change`) |
| `on_shield_block` | a player's raised shield, vanilla's or a plugin's, is about to stop `amount` of a hit (`on_damage` came before) | yes (the hit goes past the shield, which takes no harm) |
| `on_player_drops` | a player died and is about to drop what they had (see [what is left behind](game.md#what-is-left-behind)) | `PlayerDropsOutcome::Cancel` (they keep it all), or some of it (`Change`) |
| `on_dying` | a player or a mob is about to die (`totem`: what would save them; see [fights](players.md#fights)) | `DyingOutcome::Save` (they live on), or `Die` in spite of a totem |
| `on_knockback` | a blow or a shot is about to throw a player or a mob back (`push` is what it adds to their speed; see [fights](players.md#fights)) | `KnockbackOutcome::Cancel` (they stay), or another push (`Change`) |
| `on_ignite` | a player or a mob that did not burn is about to (`FireCause`: flames, lava, the sun, a blow, a shot, lightning) | `AmountOutcome::Cancel`, or for longer or shorter (`Change`) |
| `on_death`, `on_respawn` | a player died (`Player::killer` tells by whose hand) or came back | |
| `on_entity_spawn` | a mob, dropped item, projectile or other entity appears (mobs that spawn by themselves and items are asked about together at the end of the tick, before anybody sees them) | yes |
| `on_entity_damage`, `on_entity_death` | a mob is about to be hurt (by a player, a mob, an explosion, a fall, fire, lava or drowning), or died (with its killer) | damage: `Cancel`, or another amount (`Change`) |
| `on_target` | a mob goes after someone now | yes (it leaves them alone, and asks again after five seconds at the earliest) |
| `on_arrive` | a mob or a person is where `walk_to` sent it, or at a place of its rounds (`there` is false when it gave up on the way): see [guards and companions](mobs.md#guards-and-companions) | |
| `on_transform` | a mob is about to turn into another: a villager into a zombie villager, a pig struck by lightning, a zombie under water, a tadpole that grows up (`into` is the kind) | yes (it stays what it is, and asks again after five seconds at the earliest) |
| `on_split` | a slime or a magma cube fell apart and is about to leave so many smaller ones | `AmountOutcome::Cancel` (none), or up to 16 (`Change`) |
| `on_hatch` | a thrown egg broke, with so many chicks in it: mostly none | `AmountOutcome::Cancel` (none), or up to 16 (`Change`) |
| `on_barter` | a piglin is about to throw these `items` for the gold it was given | `LootOutcome::Cancel` (it gives nothing), or others (`Change`) |
| `on_mob_pickup` | a mob is about to pick up an item from the ground | yes (it leaves it, and asks about the same one again after five seconds at the soonest) |
| `on_mob_effect` | a mob is about to get an effect it does not have, or a stronger one (`source` is the entity that gives it, if one does) | yes |
| `on_mob_teleport` | a mob is about to be somewhere else at once: an enderman, a shulker, a dog that follows its owner, somebody who ate a chorus fruit | yes (it stays, and tries again after a second at the soonest) |
| `on_item_despawn` | an item has lain on the ground for five minutes and is about to vanish | yes (it lies there for another five) |
| `on_mount`, `on_dismount` | a player or a mob is about to get on something, or got off | getting on: yes |
| `on_plate_press` | somebody or something is about to press a pressure plate, vanilla's or a plugin's (a player comes as an entity of the kind `minecraft:player` with their player id) | yes (it stays up, and asks about the same one again after a second) |
| `on_fluid_touch` | somebody or something is in a [liquid of a plugin's own](blocks.md#liquids-of-your-own): within half a second of getting in, and every half second while they stay (`eyes`: in over their head) | |
| `on_tame` | a player tamed an animal | |
| `on_breed` | two animals had a young one, or laid eggs (`player` fed them) | (cancel the young one's `on_entity_spawn`) |
| `on_lead` | a player is about to put something on a lead, to tie it to a fence or another mob, or to take the lead off ([pets and leads](mobs.md#pets-young-ones-and-leads)) | yes |
| `on_lightning` | lightning is about to strike, from a storm or a trident with Channeling | yes (no bolt, no fire, no charged creeper) |
| `on_bell` | a bell is about to ring: a player clicked on it or shot at it, a villager warns of a raid, or redstone does it (`by` is none) | yes (nobody hears it) |
| `on_note` | a note block is about to play: which note on which instrument, and the player who clicked or hit it (none: redstone) | yes (it is silent) |
| `on_raid` | a [raid](mobs.md#raids) begins, sends a wave, is won, lost or called off | that a player's omen starts one: yes |
| `on_ban` | somebody was banned or their ban was lifted, by a command, a plugin or a tool that manages the server | |
| `on_allow` | somebody was put on the allow list (whitelist), or taken off it | |
| `on_operator` | somebody became an operator, is one of another level now, or is none any more | |
| `on_suspicion` | the server's anti-cheat finds something wrong with a player, maybe many times a second (see [What the anti-cheat finds](players.md#what-the-anti-cheat-finds)) | `SuspicionOutcome::Cancel` (it does not happen), or `LetThrough` |
| `on_weather_change` | the weather is about to turn: by itself, by a command, or after a night's sleep | yes (it stays as it is) |
| `on_game_rule` | a game rule is about to be another, by a command or in an operator's settings | yes |
| `on_fish` | a player reels in a catch | `FishOutcome::Cancel` (an empty hook), or another item (`Replace`) |
| `on_fish_wait` | a bobber starts to wait for a fish (`ticks`, with Lure counted) | another wait (`FishWaitOutcome::Change`) |
| `on_launch` | a player or a mob shot or threw a projectile, which is on its way (change its speed or its data right there) | yes (it is gone) |
| `on_projectile_hit` | an arrow, trident, snowball or other projectile hit a block or an entity (`ProjectileHit`) | it flies on through the entity as if nobody were there; a block does nothing (a target gives no signal, a pot does not break), but still stops it, and a potion, an egg, a pearl or a wind charge breaks without doing anything |
| `on_portal` | a player, mob or item is about to go through a portal (`to` is where it leads) | yes (it stays) |
| `on_portal_open` | a portal is about to be made: somebody lit its frame, or needs one at the other end (`blocks` are all that change for it) | yes |
| `on_sign_change` | a player finished writing on a [sign](blocks.md#signs-of-the-game) | yes, or other lines, in colours (`SignOutcome::Rewrite`) |
| `on_book_sign` | a player is signing a book and quill | yes (it stays a book and quill) |
| `on_explode` | something is about to explode | `Cancel`, or `KeepBlocks` (hurts, breaks nothing) |
| `on_push` | a blast, a wind charge or a mace's smash is about to push somebody or something, hurt or not | yes (it stays where it is) |
| `on_block_change` | a block is about to change by itself (see below); say which ones with `hear_changes` | yes |
| `on_tree_grow` | a sapling, a mushroom or a fungus is about to turn into a tree (`blocks` are all that will change; `player` used bone meal on it) | yes (it stays, and tries again some other time) |
| `on_piston` | a piston is about to push or pull blocks (`blocks` are where they are now) | yes (nothing moves) |
| `on_dispense` | a dispenser or dropper is about to fire an item | yes (the item stays) |
| `on_redstone` | a plugin's block now gets a different redstone power from the blocks around it (`power`, and `was` before; see [blocks](blocks.md#blocks-of-your-own)) | |
| `on_contents_change` | the items in a plugin's block that holds some changed: a hopper, a player or a command did it (once a tick; also when its chunk comes into play with items in it; see [blocks](blocks.md#blocks-of-your-own)) | |
| `on_structure_arrive` | a moving structure got to where `move_structure` sent it (see [structures](machines.md#structures-that-move)) | |
| `on_structure_click` | a player clicked, with either button, on a block of a moving structure that can be clicked on (see [structures](machines.md#clicks-and-chests-on-the-way)) | |
| `on_structure_shot` | an arrow, trident, snowball or other projectile hit a block of a solid moving structure (see [structures](machines.md#shots-and-hoppers)) | it flies on through that structure |
| `on_chunks_ready` | chunks the plugin asked for with `hold_chunks` are all there, with who lives in them (only that plugin hears of it) | |
| `on_land_renewed` | land the plugin wanted back [as it was the first time](land.md#land-as-it-was-the-first-time) is there, or why not (only that plugin hears of it) | |
| `on_followed_blocks` | blocks the plugin follows with `follow_blocks` came, went or turned, whatever did it, or the land they are in came into play or left it (only that plugin hears of it; see [where your machines are](machines.md#where-your-machines-are)) | |
| `on_chunk_load`, `on_chunk_unload` | a chunk came into play because a player came near (`new` when it was just made), or left play | |
| `on_settings_change` | the owner changed [settings](server.md#settings-for-the-servers-owner) of this plugin, in the file or in the game: their names (only that plugin hears of it) | |
| `on_form_response` | a player answered or closed a form the plugin showed (see below) | |
| `on_menu_entry` | a player picked something of the plugin's in [the server's menu](screens.md#the-servers-menu) | |
| `on_menu_click`, `on_menu_close` | a player clicked a slot of an item menu the plugin showed, or the menu went from their screen | |
| `on_menu_take`, `on_menu_change` | a player is about to take what is in a `take_only` slot of such a menu; they changed what is in its open slots | `on_menu_take` |
| `on_timer` | a task from `server::schedule` is due, or the clock shows a time you gave to [`server::schedule_at`](#times-of-the-day) | |
| `on_job_done`, `on_job_progress` | a job the plugin started on another core is over, or says how far it is (see [work on other cores](#work-on-other-cores)) | |
| `on_message` | another plugin published a message | |
| `on_plugin_stop` | another plugin stopped or starts anew while this one goes on (see [when another plugin stops](data.md#when-another-plugin-stops)) | |
| `on_mod_message` | a mod in a Java player's game said something on a channel the plugin opened (see [mods in players' games](sounds.md#mods-in-players-games)) | |
| `on_ask` | another plugin asks this one something and waits for the answer (see [asking another plugin](data.md#asking-another-plugin)) | `Reply` is the answer |
| `on_http_response`, `on_socket`, `on_tcp` | an answer to a web request, or news from a web socket or a TCP line (see [web requests](data.md#web-requests)) | |
| `on_offer_taken` | a player took an offer of the trade screen the plugin opened (see [trade screens](screens.md#trade-screens)) | |
| `on_place_found` | the nearest structure, biome or point of interest a plugin looked for (see [records, borders and finding places](players.md#records-borders-and-finding-places)) | |

Where the last column is empty the event only tells you something, and its function returns nothing. The others ask:
return `Outcome::Allow` to let it happen or `Outcome::Cancel` to stop it. When several
plugins handle the same event, the first `Cancel` wins. Whom of them it asks first is told in
[plugins that go together](../README.md#plugins-that-go-together).

What cannot be cancelled is told a moment later, when the plugins have their turn in the
same tick or the next: the player or the entity is as it was when it happened, and the
world as it is by then. What a plugin does itself (its teleports, `set_weather`, seats it
puts someone on) does not ask any plugin.

`on_block_change` is how a plugin controls what the world does on its own. It carries the
block before and after and a `BlockCause`:

| Cause | Examples |
| --- | --- |
| `RandomTick` | crops and saplings growing, fire spreading, ice melting, leaves decaying |
| `BlockTick` | redstone parts switching, fire burning out, furnaces lighting, farmland drying |
| `Fluid` | water and lava flowing or drying up |
| `Entity` | sand landing, an enderman taking a block, a mob or a player trampling crops, boots that freeze water |
| `Explosion` | each block an explosion breaks |
| `Deed` | what a player does further away than where they clicked: plants from bone meal, a sponge's water, a dragon egg that jumps |
| `Piston`, `Other` | pistons, commands and everything else: reported, but not cancellable (stop a piston with `on_piston`) |

Blocks that players break or place come through `on_block_break` and `on_block_place`
instead, and blocks a plugin changes are not reported back to plugins. To know where all blocks of
a kind are, whatever put them there, [follow them](machines.md#where-your-machines-are).

`server::get_origin()` tells, inside such an event, what is behind it: `block` is the block whose turn
it is (the water that flows on, the fire that spreads, the catalyst under the sculk) and `entity` whoever
does it (the player who walks over the farmland, the mob, or for an explosion the player who lit the
TNT). See [protecting land](players.md#protecting-land).

## Only the changes you need

A busy world changes dozens of blocks in every tick. A plugin with an `on_block_change` is asked about each of
them, and each waits for its answer; parts of the world that could go on side by side on several cores
wait for each other too. Most plugins want to know of a few. Say of which, and the others cost nothing:

```rust
fn enable() -> Result<Self, String> {
    server::hear_changes(&[
        // Water or lava is about to turn into stone, wherever that is.
        ChangeRule::after(["minecraft:stone", "minecraft:cobblestone"]).caused_by([BlockCause::Fluid]),
        // One of this plugin's lamps went, or was lit or put out. It is enough to know that.
        ChangeRule::before(["gems:*"]).with_turns().afterwards(),
        // Whatever happens at the spawn.
        ChangeRule::any().with_turns().within(BlockPos::new(-50, -64, -50), BlockPos::new(50, 319, 50)),
    ])?;
    Ok(Self::default())
}
```

- `on_block_change` then comes for a change that fits any one of the rules, and can stop it as before. A change fits a
  rule when all that the rule says is so: what the block was (`before`), what it turns into (`after`, or
  `into_one_of` for a rule that has a `before` already), why (`caused_by`) and where (`within`, once for each place).
- Kinds are ids of blocks, tags (`#minecraft:beds`) and all blocks of a plugin (`gems:*`). A block that goes turns
  into `minecraft:air`, or into the water it stood in.
- A change of the state alone, such as a crop that grows, a wire whose power changes or a lamp that is lit, fits only a rule
  with `with_turns()`.
- **`afterwards()`** belongs on each rule that is not there to stop something. The change is told at the end of the
  tick then, with all others of that tick and in their order, and nothing in the world has to wait for your
  plugin. It cannot be cancelled any more, the world is already as it is after that tick, and `get_origin()` knows
  nothing of it. A change that fits a rule without it as well is only asked about.
- Another call takes the place of the one before, so change the rules whenever something else matters: a plugin that
  protects land gives the places there are now. Thousands of them cost no more than one. With no rules
  (`&[]`) you are asked about nothing.
- A plugin that never calls this is asked about everything, as always. After an answer `Outcome::Unhandled`, which
  ends the event for good, a call to `hear_changes` begins it anew.

## Calls

All in `flint_plugin::server`, with helpers on `Player`, `Entity`, `ItemStack`,
`Location` and `BlockPos`. Every position names its dimension (`Dimension::Overworld`,
`Nether`, `TheEnd`, one that a data pack adds, or a [world of the plugin's
own](land.md#worlds-of-your-own)), and calls work in any of them.

- **Dimensions:** `dimensions` lists the ones the world has, each with its id
  (`minecraft:the_nether`, `mypack:moon`), the lowest and highest y a block can have, whether
  it has a sky or a ceiling, and how many blocks of the overworld one of its blocks stands
  for. `Dimension::named("mypack:moon")` finds one by its id, `location.dimension.id()` gives
  the id back and `.info()` the rest. (In JavaScript and Python the id itself stands for the
  dimension, and `dimensionId`, `dimension_id` give it back.) Three things to know:
  - A data pack's dimension is `Dimension::Other` with a number that holds until the server
    stops. **Save the id, never the number** (the warden example's homes do).
  - Don't count on -64 to 319: the Nether and the End differ, and a data pack may go from
    -2032 to 2031. Ask `info()`.
  - A `match` on `Dimension` needs an arm for `Dimension::Other(_)`, and one of vanilla's
    three may be missing from a world: then `info()` is `None`.

  ```rust
  let here = player.location.dimension;
  if let Some(d) = here.info() {
      player.send_message(&format!("{} goes from {} to {}", d.id, d.lowest, d.highest));
  }
  ```

- **Players:** `online_players`, `get_player`, `find_player`, `player_by_uuid`, `kick`,
  `teleport` (also across dimensions), `set_game_mode`, `set_health`, `set_food`, `get_hunger`
  (hunger, saturation and how tired they are),
  `add_exhaustion` (tires them, which costs hunger), `set_experience`, `give_experience`,
  `set_frozen_ticks`, `breath`, `set_breath`, `absorption` (golden hearts), `set_absorption`,
  `rest_after_hurt`, `set_rest_after_hurt`, `attack_strength` ([fights](players.md#fights); all of them for mobs too), `ping`, `language` (see [Several languages](texts.md#several-languages)).
  `Player::looking_at(range)`, `target_block` and `target_entity` tell what they point
  at (in JavaScript and Python `player.targetBlock(20)`, `player.target_entity(20)`), `Player::client` what they play with, `Player::idle` for how long they have done nothing.
  A `Player` says how they were when it was made (`get_player` how they are now; in JavaScript and Python it tells that itself). Two of
  the same player are equal, however they were, so a `HashSet<Player>` finds them again; an `Entity` is the same.
- **One player at a time:** `set_flight` and `get_flight`, `boost_glide`, `hold_still`, `hide_player`, `show_player`,
  `keep_out_of_view`, `can_see` and `set_unnoticed_by`, `set_player_time` and `set_player_weather`, `set_list_name`,
  `set_list_order`, `set_name_tag`,
  `open_inventory`, `open_workstation`, `open_disposal`, `has_played_before`, and `known_players` and
  `get_away_player` for those who are not here: see [Looking after players](players.md#looking-after-players).
- **Who may come in, and the server's settings:** `bans`, `add_ban`, `lift_ban`, `allow_list`,
  `set_allowed`, `operators`, `set_operator`, `player_address`, `server_setting` and
  `set_server_setting`: see [Running the server](server.md#running-the-server).
- **What the game counts, and where things are:** `statistic` and `set_statistic`, `statistic_of` and `top_statistic`,
  `advancements`, `get_advancement`, `grant_advancement` and `revoke_advancement`,
  `respawn_point`, `player_border` and `set_player_border`; `find_place`, `points_of_interest`, `set_biome`, `light`,
  `roll_loot`, `get_border` and `set_border`: see [Records, borders and finding places](players.md#records-borders-and-finding-places).
- **Text:** `broadcast`, `send_message`, `send_action_bar`, `send_title`, and `reply` to
  answer whoever ran the current command (a player or the console). Text is a plain string
  with `§` color codes (`flint_plugin::color` has them), which both editions show.
  `send_parts` and `broadcast_parts` send words that can be clicked on: see "Words to click
  on".
- **The server list:** `set_server_list` has it say something else than `flint.toml` does.
- **Scores and teams:** `set_objective`, `show_objective`, `set_score`, `add_score`,
  `scores`, `set_team`, `join_team`, `team_of` and the rest: see [Scores and teams](players.md#scores-and-teams).
- **The screen:** `show_form` and `close_form`, `set_menu_entry` and `remove_menu_entry`
  ([the server's menu](screens.md#the-servers-menu)), `show_menu`, `set_menu_item` and
  `close_menu`, `open_trades` and `set_trades`, `set_boss_bar` and `remove_boss_bar`, `set_sidebar` and `clear_sidebar`,
  `set_tab_list`, `show_toast`, `show_book`: see [Menus and the screen](screens.md#menus-and-the-screen).
  `show_picture`, `show_full_picture`, `new_map`, `draw_map`: see [Pictures and maps](screens.md#pictures-and-maps). `set_mark` and
  `remove_mark`: see [Marks on the locator bar](screens.md#marks-on-the-locator-bar). `move_camera`, `release_camera` and
  `fade_screen`: see [Scenes: the camera and the dark](screens.md#scenes-the-camera-and-the-dark). `icon`
  gives the text that shows a picture of the plugin's own: see "Icons in text".
- **Items:** `give_item`, `take_item`, `count_items` and `room_for` (whether they have enough, and whether more fits),
  `inventory` and `set_slot` (hotbar 0-8, main 9-35,
  armor 36-39, offhand 40), `set_inventory` (all of it at once: `inventory` before a game, and what it said after it), `held_slot` and `set_held_slot` (which of the hotbar's nine is in the hand), `ender_chest` and `set_ender_slot`, `drop_item` (an item lying
  in the world), `learn_recipe`, `forget_recipe` and `knows_recipe` (the recipe book). An `ItemStack` carries a custom name, lore, enchantments and damage, and
  every other data component as text, so a plugin can [keep its own data on an item](items.md#what-else-an-item-has).
  `item_in_use`, `wear_item`, `set_item_cooldown` and `item_cooldown` are about using
  items, `shoot` is about what flies from them: see [items held in use](items.md#items-held-in-use).

  ```rust
  let sword = ItemStack::new("minecraft:diamond_sword", 1)
      .named("§6Excalibur")
      .lore("§7Forged by a plugin")
      .enchant("minecraft:sharpness", 5)
      .components("{\"minecraft:custom_data\":{quest:3}}");
  player.give_stack(&sword)?;
  ```

  What Java's game tells of an item by itself, Flint writes on it for Bedrock's: enchantments of plugins and data packs, a potion's
  own effects (`{"minecraft:potion_contents":{custom_effects:[{id:"minecraft:haste",duration:600}]}}`) and changed attributes.
- **Entities:** `entities(dimension)`, `entities_near(center, radius)`, `select` (whom a selector finds,
  as in a command: `player.select("@e[type=zombie,distance=..8]")`), `count_entities` (only how many), `get_entity`,
  `entity_by_uuid`, `spawn_entity(kind, at, data)` (any vanilla entity or a mob of a plugin's own, with optional NBT such as
  `{CustomName:"Rex",NoAI:1b}`, or in [plain words](mobs.md#an-entitys-data-in-plain-words)), `remove_entity`, `damage`, `set_health`, `teleport`,
  `velocity`, `set_velocity` and `add_velocity` (on top of how it moves already: a player
  who walks goes on walking; a boat or animal a player steers is moved by that player's
  game, which is told of the throw and carries it out), `on_ground`, `set_on_fire` and `fire_ticks`, `eye_location`,
  `set_entity_name`, `entity_data` and `merge_entity_data` (the entity's NBT, as `/data`
  shows it). `equipment` is what a mob holds and wears, and
  `set_equipment` changes one slot of it, with the chance that it drops:
  `server::set_equipment(id, EquipmentSlot::Head, Some(&ItemStack::new("gems:ruby_helmet", 1)), Some(0.0))`.
  `spawn_reason` says why a mob is there (`natural`, `spawner`, `spawn_item_use`), so that
  `on_entity_spawn` can leave spawners alone and a mob from a spawner gives no experience,
  however often its chunk was put away meanwhile. A dropped item's `Entity` carries its stack in
  `item` (a plugin item keeps its own id), and `set_item_entity` changes that stack in
  place (count 0 removes it). `play_animation` and `stop_animation` (or `Entity::play`)
  move a mob with a shape of its own. `spawn_model`, `pose_model` and `spin_model` put models of
  your own into the world and turn them (see [models](machines.md#models-that-turn-and-spin)).
- **Telling mobs what to do:** `walk_to`, `is_walking`, `stop_walking`, `look_at`,
  `swing_arm`, `attack_target` and `set_attack_target`; `attribute` and `set_attribute` for
  the strengths of mobs and players: see [mobs of your own](mobs.md#mobs-of-your-own), and `add_bonus` for what is only
  [for a while](mobs.md#stronger-for-a-while).
  `enchantment` of a player or an entity is the level of one on what they hold and wear.
- **Mobs and persons with a job:** `Entity::set_task` has them follow somebody, stay near a place, walk
  their rounds or keep away from others; `Entity::set_fighter` says whom they fight, and how: see
  [guards and companions](mobs.md#guards-and-companions).
- **Whose a mob is, and what it is like:** `Entity::mob`, `belongs_to`, `set_owner`, `set_sitting`, `set_baby`,
  `set_in_love`, `set_lead`, `set_thinks`, `set_stays`, `set_saddle` and `set_body_gear`: see
  [pets and leads](mobs.md#pets-young-ones-and-leads).
- **People who are no players:** `Npc::new("Otto").spawn(at)` puts somebody into the world
  with a skin of your own or a player's, `Entity::npc` and `set_npc` read and change them:
  see [people](mobs.md#people-who-are-no-players).
- **Clicks on phones:** `set_touch_button` of an entity or a player says what stands on the button with
  which players on touch screens click on them: see [clicks on a phone](players.md#clicks-on-a-phone).
- **Raids:** `Raid::all`, `Raid::start` and `stop`: see [raids](mobs.md#raids).
- **Disguises:** `Player::disguise` makes a fox, a mob of your own or somebody else of a player,
  for everybody but themself: see [disguises](players.md#disguises).
- **Skins:** `Player::set_skin` gives a player another skin, one of your own or anybody else's, for
  everybody and themself: see [skins for players](players.md#skins-for-players).
- **Riding:** `mount(entity, vehicle)` seats a player or mob on any entity that takes
  riders (a display or a model of your own too), `dismount` gets it off, `vehicle` and
  `passengers` say who rides what. `held_keys(player)` gives the movement keys a rider
  holds (forward, backward, left, right, jump, sprint) on both editions, so a plugin can
  steer a vehicle of its own: read them each tick and `teleport` the vehicle; the riders
  come along. Sneaking always gets a player off. (The gems example's `/gems ride`.)
- **Controls:** `held_keys` tells the keys of a player on foot too, and `p.hold_still(true)`
  keeps those keys from moving them. So a player can stand at a machine and steer it: hold
  them still, read the keys each tick, and let them go with `p.hold_still(false)`. They look
  about, click and use things meanwhile, and what pushes or carries them still does. In deep
  water a Java player still swims, slowly. (The gems example's `/gems steer`.)
- **Effects:** `add_effect`, `remove_effect`, `clear_effects`, `effects`, for players and
  mobs (`Effect::new("minecraft:speed", seconds, amplifier)`).
- **Blocks:** `block` (air where the land is still to be made; `is_loaded` tells), `set_block`,
  `set_block_property`, `break_block` (with or without drops),
  `sign_lines` and `set_sign_lines` ([signs](blocks.md#signs-of-the-game)), `block_data` and `merge_block_data` (spawners and other block entities),
  `container`, `set_container_slot` and `set_container` (chests, barrels, hoppers, furnaces, jukeboxes,
  campfires, bookshelves, shelves, pots and lecterns, and blocks of your own that hold
  items),
  `insert_item` and `extract_item` (as a hopper does; see [machines](machines.md#machines)),
  `highest_block`, `biome`, `is_loaded`, `is_in_play` (somebody is near, and the mobs there are in the world: where
  it is only loaded, an entity you spawn is put away at once), `load_chunk` (asks for a chunk nobody is near; it
  is there a moment later), `hold_chunks` and `release_chunks` (keep them loaded; see
  [worlds](land.md#chunks-that-stay-loaded)), `renew_land` and `structures_at` (land
  [as it was the first time](land.md#land-as-it-was-the-first-time)), `hear_changes` (which changes of blocks to be asked
  about; see [only the changes you need](#only-the-changes-you-need)), `follow_blocks` (hear of every block of some kinds,
  wherever it is; see [where your machines are](machines.md#where-your-machines-are)), `fill_blocks` (a whole box at once, up to 32,768
  blocks), `redstone_power` (the power a block there would receive, 0 to
  15), `set_redstone_output` (the signal a block of your own gives off),
  `set_side_redstone_output` and `side_redstone_power` (the same for one side only, as a
  repeater gives from its front and hears its back),
  `block_hardness` and `get_block_info` (hardness, tool, light and more of any block or
  state), `block_boxes` (the boxes it is made of: what one bumps into, or what one aims at),
  `break_block_as` (see [below](#breaking-blocks-for-a-player)), `show_cracks`, `clicked` (the side of a block being clicked),
  `other_half` (where the rest of a bed, a door, a large chest is). Many blocks at once:
  `read_blocks` and `set_blocks` (see [below](#many-blocks-at-once)); files of WorldEdit, Litematica and
  others: `read_building`, `write_building` (see [Buildings from other programs](land.md#buildings-from-other-programs)); `read_chunk`,
  `changed_chunks`, `saved_chunks` (see [whole chunks](#whole-chunks)).
- **Tags:** `has_tag(TagKind::Block, &block, "minecraft:logs")`, `tag_members` and `tags` (which there are), for
  blocks, items, entity types, fluids, biomes, damage types and structures (whether a place of `structures_at` is any
  village: `has_tag(TagKind::Structure, &here.id, "minecraft:village")`), with what the server's data packs changed.
- **What there is:** `registry("block")` gives the names of all blocks, the game's first, then those of plugins and data packs:
  for a list to choose from, or to see whether a name is one. The same goes for `item`, `entity_type`, `enchantment`,
  `mob_effect`, `biome`, `sound_event`, `particle_type`, `recipe` and the game's other registries; the error for a
  wrong name lists them all. `items` says more about each item, `commands` about each command (its other names, how it is
  written, which plugin it is from), all of them or those one player may use.
- **Water and lava:** `get_fluid` (what is at a position, how high it stands and which way
  it pushes), `take_fluid` and `place_fluid` (as a bucket does): see [machines](machines.md#machines).
- **Structures that move:** `lift_structure`, `spawn_structure`, `drive_structure`,
  `move_structure`, `land_structure`, `get_structure`, `structure_blocks`, `structures`:
  blocks that move and turn as one, also to stand on and ride (`set_structure_solid`,
  `structure_standing`), with clicks on them (`set_structure_clicks`,
  `raycast_structures`), changes to them (`StructurePos::set_block`) and what they hold
  (`StructurePos::items`, `insert`, `extract`; see [structures](machines.md#structures-that-move)).
- **Lines:** `raycast(start, direction, distance, stops, ignore)` finds the first block or
  entity on a line, with the point where it meets it and the side of the block.
- **World:** `time_of_day` and `set_time_of_day`, `game_time`, `get_weather` and
  `set_weather`, `game_rule` and `set_game_rule` (`keepInventory` and the other names from before
  1.21.11 do as well), `get_difficulty` and `set_difficulty`, each for the whole server or
  [for one dimension](land.md#a-world-with-rules-of-its-own), `spawn_location` and `set_spawn_location`,
  `explode` (`by` whom: they get the credit for whom it kills), `strike_lightning`, `make_vibration` (a noise that only sculk and wardens hear), `play_sound`, `stop_sound`, `spawn_particle` (the game's, or
  [your own](sounds.md#particles-of-your-own)), `set_block_effects` ([blocks that smoke, spark and
  hum](sounds.md#blocks-that-smoke-spark-and-hum)).
- **Server:** `get_server_info` (versions, seed, view distance, player limit) and
  `plugins` (what else is loaded).
- **Commands:** `register_command` (or the `Command` builder) adds a command to both
  editions' command lists; with [forms](texts.md#commands-with-parts) the game reads, completes and
  checks its parts. `op_level(n)` hides it from players below that operator level;
  `permission("myplugin.node")` lets the server's owner decide who may use it instead
  (see [Permissions](server.md#permissions)). `run_command` runs any command as the console and returns
  its output. `run_quietly` does the same without a word to the operators' chat, and says whether it
  worked and if not, why not. `run_command_as` runs one as a player. (`/plugins` and plugins' commands run
  after the call that asked for them.) Where a plugin has a command of the same name as one of the
  game's, that is the one that runs: if your plugin has a `/pardon`, `run_command("pardon Alex")` is
  your own again. `run_command("minecraft:pardon Alex")` is always the game's, also behind
  `execute ... run`. (The console and operators can type it so too, others cannot.)
- **Time:** `schedule(delay, period)` in ticks (20 a second), `cancel_task`,
  `current_tick`. These go by the clock, 20 a second, also where the game's own ticks take longer, and timers also
  run while nobody is online. `game_time` counts the ticks that the game really did. It is less work with
  [tasks](#later-and-waiting-for-an-answer). For "every day at eight" see [Times of the day](#times-of-the-day).
- **Saved data:** `flint_plugin::storage` is a key-value store that survives restarts
  (`storage::set("home/<uuid>", "...")`, `get`, `get_as::<u32>`, `delete`, `keys(prefix)`).
  Flint keeps it in `plugins/<id>/storage.json`. For anything bigger, `std::fs` works
  inside the plugin's own data folder, `plugins/<id>/`, which the plugin sees as `/`.
  Data with more shape goes into the plugin's own SQL database: see
  [A database](data.md#a-database). What belongs to one block or entity is best kept there, with
  `pos.set_data(key, value)`: see ["Blocks that keep data"](blocks.md#blocks-of-your-own).
- **What the owner can set:** `settings::toggle("welcome")` and the like: see
  [settings for the server's owner](server.md#settings-for-the-servers-owner).
- **The network:** web requests to the hosts the server's owner allowed the plugin: see
  [Web requests](data.md#web-requests); [web sockets](data.md#web-sockets) and [TCP lines](data.md#tcp-lines), also from
  outside to a port of the plugin's own; and a web site: see [A web site](data.md#a-web-site).
- **Work on other cores:** `start_job(name, input)` has long work done beside the game: see
  [work on other cores](#work-on-other-cores).
- **The plugins folder:** `plugin_standings` lists every plugin in it, also those that are
  switched off or cannot run and why, each with its file and its commands, and
  `plugin_problems` says what else the owner should know. A plugin for the owner switches
  them with `run_command_as(player, "plugins off gems")`: the player needs the level for it as
  always, and the plugins that need that one stop too.
- **Other plugins:** `ask(who, question, details)` asks one of them and has the answer at
  once, `publish(topic, payload)` tells all of them something (`on_message`): see
  [asking another plugin](data.md#asking-another-plugin).
- **Words in texts:** `words::fill_in` puts in what stands for `{player}` or `{bank.balance}`,
  whoever knows it: see [words that stand for something](texts.md#words-that-stand-for-something).
- **Logging:** `info!`, `warn!`, `error!` write to the server log, labelled with the
  plugin's id.

## When a call fails

What can fail returns a `Result`, and its `Error` says why. `?` hands it on: a command then tells it in red to whoever typed it.
Its `message` is for people. Its `kind` is for the plugin:

| `ErrorKind` | What it means |
| --- | --- |
| `Gone` | the player has left, the entity died, the world was removed. Mostly nothing to worry about |
| `NotLoaded` | the place is in land that is not loaded: [`hold_chunks`](land.md#chunks-that-stay-loaded) first |
| `NotAllowed` | the server's owner does not let this plugin do it ([permissions](../README.md#what-a-plugin-may-do)) |
| `Other` | everything else: a name there is none of, a number out of its range |

<!-- code: let pos: BlockPos -->
```rust
match server::set_block(pos, "stone") {
    Err(e) if e.is_not_loaded() => player.send_message("Nobody is near enough to that place."),
    done => done?,
}
```

The methods of a `Player` or an `Entity` that return nothing, such as `player.send_message`, do nothing for somebody who has
just left. `player.teleport` and `entity.damage` say `false` or `None` then. In the other languages it is the same, each in its
own way: JavaScript, Python, Java and C# throw an error with a `kind`, and only for somebody who is gone the call gives back
`false` in its place. In Go every such call returns an `error`.

## Later, and waiting for an answer

`server::schedule` returns a number, and `on_timer` hears of it. The same goes for forms, web requests and jobs. With
`tasks` a plugin says at once what is to be done then:

<!-- code: struct Duel; impl Plugin for Duel { fn enable() -> Result<Self, String> { any() } }
impl Duel { fn begin(&mut self) {} fn count(&mut self) {} } -->
```rust
tasks::after(100, |me: &mut Duel| me.begin());              // once, in five seconds
let clock = tasks::every(20, |me: &mut Duel| me.count());   // each second, until it is called off
clock.cancel();
```

`every` also ends when the function answers `Outcome::Cancel`. What consists of several steps is a task of its own, which
reads from top to bottom:

<!-- code: struct Duel; impl Plugin for Duel { fn enable() -> Result<Self, String> { any() } }
impl Duel { fn begin(&mut self, who: &Player) {} } -->
```rust
tasks::start(async move {
    let form = Form::confirm("A duel", "Are you ready?", "Yes", "No");
    if tasks::ask(&player, &form).await? != FormResponse::Confirmed(true) {
        return Ok(());
    }
    for left in [3, 2, 1] {
        player.send_title(&left.to_string(), "");
        tasks::sleep(20).await;
    }
    let player = server::get_player(player.id).ok_or("they left before it began")?;
    tasks::with(|me: &mut Duel| me.begin(&player));
    Ok(())
});
```

| Wait for | |
| --- | --- |
| `tasks::sleep(ticks)` | some time |
| `tasks::ask(&player, &form)` | the answer to a [form](screens.md#menus-and-the-screen): `Closed` also when they leave |
| `shop.click()`, of `let mut shop = tasks::open(&player, &menu)?` | the next click in an [item menu](screens.md#menus-and-the-screen): `None` when it is closed |
| `tasks::fetch(request)` | a [web request](data.md#web-requests) |
| `tasks::job(name, &input)` | [work on another core](#work-on-other-cores) |
| `tasks::place(pos.find_structure("#village"))` | the nearest structure or biome |
| `tasks::land(server::renew_land(low, high, true))` | [land made anew](land.md#land-as-it-was-the-first-time) |

- **The plugin** is not there in a task, since the game goes on between two lines of it. `tasks::with(|me: &mut Duel| ..)`
  lends it for a moment, and what the function returns is there afterwards. It is for tasks only: elsewhere the plugin is `self`.
- **After an `await`** things have changed. A player is what they were when the task got them: calls such as
  `send_message` still reach them, but for where they are now look them up again.
- **An error** that `?` hands on ends the task and goes into the server's log. A task that needs no `?` returns nothing at all.
- **Calling it off:** `tasks::start` returns a `Task`; after `cancel()` it does not go on from where it waits.
- **When the plugin stops**, so does all of this, and it does not come back after a reload.
- Many tasks can wait at once. None of them is another thread: a long calculation still holds up the game, and belongs in a job.
- What is asked this way does not come to `on_timer`, `on_form_response` and the others. What is asked with
  `server::schedule` or `show_form` does, so both can be in one plugin.

A command can be a task from the start, and an error is then told to whoever typed it:
[`Command::new("shop").task(shop)?`](texts.md#commands-with-parts). The example [`wishes`](../examples/wishes/src/lib.rs) has most of it.

## Times of the day

What is to happen at eight in the evening, or every Saturday, goes by the clock on the wall where the
server stands:

<!-- code: struct Events; impl Plugin for Events { fn enable() -> Result<Self, String> { any() } } -->
```rust
tasks::at(&["fri 20:00", "sat 20:00"], |_: &mut Events| server::broadcast("The party begins!"))?;
```

(`server::schedule_at` does the same with a number, for `on_timer`.)

| Written so | it is |
| --- | --- |
| `20:00`, `8 pm` | every day |
| `sat 20:00`, `mon,wed,fri 6:30`, `mon-fri 17:00` | on these days of the week |
| `*:00`, `sat,sun *:30` | every hour, so many minutes past it |
| `2027-01-01 00:00` | once |

- That is easy to write for the owner of a server, too: take the times from a
  [setting](server.md#settings-for-the-servers-owner) that is a list of texts, and show them the error if one is wrong,
  which says what a time looks like. [`agenda`](../examples/agenda/src/lib.rs) does no more than that: a list
  of times and commands, and a server that stops itself every morning, with a word to everybody ahead of it.
- **`server::next_time(&["sat 20:00"])`** says when that is next, in seconds since 1970, and
  **`ClockTime::now()`** and `ClockTime::at(seconds)` make a date of such a number: `year`, `month`, `day`, `hour`,
  `minute`, `second`, `day_name()`, and all of it as text (`2026-12-24 18:00`).
- What the server was not running for is not made up for, nor what the machine slept through. If something
  has to be done once a day whatever happens, keep in `storage` when it was last done.
- It goes by the clock of the machine with its summer time. A time that the clocks leave out in spring comes an hour
  later, and one that comes twice in autumn counts the first time. Many rented servers have their clocks
  at UTC: `ClockTime::now().ahead` tells how many minutes ahead of that they are.
- The times come also while nobody is online and the game rests.
- In a [test](../README.md#testing-a-plugin) `it is fri 19:59` puts the clock on the wall where you want it, so nobody
  has to wait for Friday.

## Many blocks at once

A `BlockArea` is a box of blocks with what is in its chests. Read one from the world, change it,
and put it down there or anywhere else:

<!-- code: let at: BlockPos -->
```rust
let before = BlockArea::read(corner, other_corner)?;     // up to 1,048,576 blocks
let mut after = before.clone();
after.replace("oak_planks", "birch_planks");             // whatever way they lie
after.set(0, 0, 0, "lantern");                           // counted from its lowest corner
after.place(corner)?;                                    // says how many blocks changed
before.place(corner)?;                                   // as if nothing had been

let mut wall = BlockArea::new(30, 6, 1);                 // nothing in it yet
let [stone, moss] = ["stone_bricks", "mossy_stone_bricks"].map(|b| wall.kind(b));
wall.fill_with(|x, y, _, _| if (x * 7 + y * 5) % 11 == 0 { moss } else { stone });
wall.place_as(at, AreaPlacing::turned(TemplateTurn::Right))?;
```

- This is the way to change thousands of blocks: an arena that is as it was before each round, a
  world editor, a house that grows. Only what is different is changed, and where much of a chunk is,
  players are sent the chunk again rather than its blocks. Where `fill_blocks` takes 1.5 to 4.7
  millionths of a second for a block, this takes 0.02 to 0.25, the light included (longest where the
  open sky is covered or comes back).
- Nobody hears of it: water stays where it was put, sand hangs, a torch without its wall stays, until
  something else touches them, and `on_block_change` is not called. `with_updates()` has the blocks and
  those around them react as after `set_block`; it takes as long as that, too.
- A block without a name (`""`) leaves what is there: a new area is full of those. To paste
  something without its air, clear that name: `area.palette.iter_mut().filter(|b| *b ==
  "minecraft:air").for_each(|b| b.clear())`.
- `at` is where the corner with the smallest x, y and z goes, however it is turned; `size_turned`
  says how far it goes then. `server::turned_block` turns a single block.
- The chunks have to be loaded ([how](land.md#chunks-that-stay-loaded)). A tick has 50 thousandths of a
  second for everything, so change some 50,000 to 100,000 blocks in one and go on in the next
  (`schedule`); a million at once is a jolt everybody feels. Mobs, items
  and frames are not blocks: a [building](land.md#buildings-from-other-programs) can have them.

The example [`mason`](../examples/mason/src/lib.rs) is a small world editor made of this.

## Whole chunks

Asking for blocks one by one is slow when it is thousands of them. `read_chunk` hands
over a chunk at once: every block (as places in a list of block states, each with the
colour maps give it), light, the highest block of each column and the biomes there.

<!-- code: let x: usize; let z: usize; self.seen: u64 -->
```rust
if let Some(chunk) = server::read_chunk(ChunkPos { dimension: Dimension::Overworld, x: 0, z: 0 }) {
    let top = chunk.surface[z * 16 + x];
    info!("{} in {}", chunk.block(x, top, z), chunk.biomes[chunk.surface_biomes[z * 16 + x] as usize]);
}
let news = server::changed_chunks(Dimension::Overworld, self.seen);      // since the last call
self.seen = news.upto;
```

- A chunk that is not in memory is read from the world's files; one that was never made
  gives `None` and stays that way.
- `saved_regions` and `saved_chunks` list what the files hold, to go through a whole
  world a few chunks at a time (a chunk takes a millisecond or so). Going through many is work
  for a [job](#work-on-other-cores), which reads them the same way.
- `changed_chunks` lists the chunks that were made or had a block changed since the last
  call, whatever changed them. The count begins again when the server starts: do not store
  it, begin with 0 in `enable`.
- Land the server made ahead of its players (`[idle_terrain]` in `flint.toml`) is no news yet:
  until a player comes there, `read_chunk` gives `None` for it and `changed_chunks` leaves it out.
  `saved_chunks` does name it.

**Land nobody has seen yet** can be looked at too, for a map of it or for a mod that draws it:
`server::look_from_afar(&chunks)`, in a [job](#work-on-other-cores), gives up to 64 chunks as they look
from far away. What is loaded or saved is as it is. Of the rest Flint makes the surface alone from the
seed, with trees, structures and what plugins and data packs do to the land, much faster than real chunks,
and saves none of it. The ground is as high as it will be, but a tree may stand elsewhere. Chunks side by
side are quicker than scattered ones. The Nether and the End have no surface to stop at (one sees them from
inside and from below), so there it is the whole land and takes longer. Flat and empty worlds, land that a
plugin makes and other dimensions than these three are an error.

Of land that is very far away not every block shows, and `server::look_from_farther(&chunks, step)` makes
only the columns that do: with a step of 8 one chunk stands for 8 by 8, its columns 8 blocks apart, and
takes about as long as one instead of 64. Ground, biomes, structures and what is loaded or saved are the
real ones; trees are fewer and wider, and cover as much of the land.

## Breaking blocks for a player

An axe that fells the whole tree breaks many blocks for one the player dug. With
`break_block` nobody would hear of the others: a plugin that protects land would only be
asked about the first. `Player::break_block` breaks a block as if the player had just dug it:

<!-- code: fn the_trunk_above(pos: BlockPos) -> Vec<BlockPos> { any() } -->
```rust
fn on_block_break(&mut self, player: Player, pos: BlockPos, block: String) -> Outcome {
    if player.sneaking && server::has_tag(TagKind::Block, &block, "minecraft:logs") {
        for log in the_trunk_above(pos) {
            let _ = player.break_block(log); // an error says why they could not
        }
    }
    Outcome::Allow
}
```

- Every other plugin hears `on_block_break` for each block and can cancel it. Yours does not
  hear of those it asked for, so the code above does not start again at every log.
- The drops, the experience and the wear are those of what the player holds, and the
  statistics count the blocks. If the tool breaks on the way, the rest is dug with an empty
  hand: ask for no more blocks than the tool will last where that matters.
- It is done at the end of the tick, in the order you asked, not during the call.
- For a machine there is no player: that is `break_block`.

A few of the newer events, from the warden example:

```rust
fn on_sign_change(&mut self, _player: Player, _pos: BlockPos, _front: bool, lines: Vec<String>) -> SignOutcome {
    if lines.iter().any(|l| l.contains("darn")) {
        return SignOutcome::Rewrite(lines.iter().map(|l| l.replace("darn", "d*rn")).collect());
    }
    SignOutcome::Allow
}

fn on_piston(&mut self, _pos: BlockPos, _direction: Direction, _extending: bool, blocks: Vec<BlockPos>) -> Outcome {
    // Nothing pushes or pulls an emerald block.
    if blocks.iter().any(|&b| server::block(b) == "minecraft:emerald_block") {
        return Outcome::Cancel;
    }
    Outcome::Allow
}

fn on_chunk_load(&mut self, chunk: ChunkPos, new: bool) {
    info!("chunk {} {} is in play{}", chunk.x, chunk.z, if new { " (just made)" } else { "" });
}
```

A chunk is in play while a player is near enough for its mobs to move: that is when
its mobs, items and other entities are in the world.

## Work on other cores

A plugin's events run on the game's own thread, so what takes long there makes everybody wait.
Drawing a map, searching the world, counting or planning goes into a job, which runs on another
core of the machine while the game goes on:

```rust
fn on_command(&mut self, _sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
    match server::start_job("count-chests", b"12 -3") {                   // a name, and any bytes
        Ok(job) => info!("job {job} is under way"),
        Err(why) => warn!("{why}"),
    }
    Outcome::Allow
}

/// On another core, in a fresh copy of the plugin: no `self`.
fn run_job(name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
    let text = String::from_utf8(input).map_err(|e| e.to_string())?;
    let (x, z) = text.split_once(' ').ok_or("not a chunk")?;
    let (x, z) = (x.parse().map_err(|_| "no x")?, z.parse().map_err(|_| "no z")?);
    let chunk = server::read_chunk(ChunkPos { dimension: Dimension::Overworld, x, z }).ok_or("nothing there yet")?;
    let chests = chunk.palette.iter().map(|b| b.starts_with("minecraft:chest[")).collect::<Vec<_>>();
    let n = chunk.blocks.iter().filter(|&&b| chests[b as usize]).count();
    Ok(n.to_string().into_bytes())
}

fn on_job_done(&mut self, job: u32, name: String, end: Result<Vec<u8>, String>) {
    match end {
        Ok(found) => info!("{name}: {}", String::from_utf8_lossy(&found)),
        Err(why) => warn!("job {job} failed: {why}"),
    }
}
```

- Each job gets a fresh copy of the plugin, made in a moment and gone when the job is done.
  Nothing the plugin keeps in memory is there, neither its fields nor a `static`: `input` says all
  the job needs to know. Input and result are bytes, up to 64 MiB each; text, JSON or numbers,
  as the plugin likes.
- **What a job can do:** read whole chunks (`read_chunk`, `look_from_afar`, `look_from_farther`, `saved_regions`,
  `saved_chunks`, `changed_chunks`), ask what there is (`items`, `registry`, `recipes_for`, `would_make`, `loot_of`, `tag_members`,
  `name_of`, `dimensions`...), use the plugin's folder and its database, change pages of its web
  site, write to the log. A long query is no trouble there. A job that writes a lot into the database
  does so in short transactions, since the plugin has to wait for them.
- **What it cannot:** see players or change the world. There is no game in a job: such calls find
  nobody and nothing or return an error, and so do `storage_set`, `http_send` and `start_job`. That is
  for `on_job_done`.
- `server::job_progress(&bytes)` in a job tells the plugin how far it is, or a first part of what it
  found, which comes to `on_job_progress`. `server::cancel_job(number)` stops one.
- Several jobs run at once: as many as `job_threads` in `flint.toml` allows (half as many as the
  machine has cores), and the plugins take turns. The rest wait, up to 256 for each plugin. So cut
  big work into parts: a map into tiles, the land into squares.
- The game comes first: when the machine is busy, jobs get what it leaves.
- A job may take a minute (`job_seconds`). One that takes longer, crashes or runs out of memory
  (`max_memory_mb`, for each job) fails, and the plugin runs on. All of a plugin's jobs end
  with it, at a reload too.
- The example `survey` counts every block of the land around a player with them. Tested with
  scripted clients of both editions.

## Players far apart, on several cores

Players who are far from each other have nothing to do with each other for a while. Flint cuts a world into
areas then, and several cores work on them at the same time. You need not do anything for that, and what your
plugin does stays in order, as if there were one core.

**Most calls have to do with one area or none and stop nobody:** nearly all that is about one player, one entity, one
block or what is up to so far from a place, such as `get_player`, `give_item`, `set_block`, `entities_near`,
`raycast`, `drop_item`, `play_sound`, `spawn_particle`. `entities` and `select` ask one area after the other: that
takes longer the more entities there are in the world, but it does not put the areas together. Where you only want to know
how many there are, `count_entities` is lighter: it hands over a number instead of all of them.

**Some calls need the whole world in one piece.** All areas are put together for them and cut again in the next
tick, which takes a busy server tens of milliseconds, whatever the call itself does. Now and then that is no
matter: when somebody types a command, at the start, every few minutes. In every tick, or every second,
it is what makes a server with your plugin slow, and Flint leaves the world in one piece for a while
when it happens too often. So for what a plugin does all the time:

| Needs the whole world | Do this instead |
| --- | --- |
| `run_command`, `run_quietly`, `run_command_as` | the call for it: `set_block`, `give_item`, `add_effect`, `add_bonus`, `count_entities`, `grant_advancement`, `get_difficulty`, `teleport`, `play_sound`... These commands stop nobody: `execute if entity @e[...]` that only counts, `execute at @a if predicate {...}` with a `location_check` of nothing but `structures`, `biomes`, `dimension` or `position`, `summon` of an item, an experience orb, TNT or a falling block, `advancement grant <name> only <id>` when it gives nothing |
| `place_template`, `place_building` and the other calls that build, `set_biome`, `explode` with somebody behind it | `set_block`, `set_blocks` and `fill_blocks` (no more than a few hundred blocks wide) stop nobody; what is large, once and not again and again. `explode` with nobody behind it stops nobody |
| `spawn_structure`, `lift_structure`, `land_structure`, and `move_structure` with 0 ticks | `move_structure` with 1 tick or more for one that moves |
| `spawn_entity` of an item, an experience orb, TNT or a falling block outside the overworld, or with `UUID` or `Passengers` in its data | `drop_item` for items; all other entities stop nobody |
| `teleport` of a player, or of anything over a long way | `set_velocity` or `walk_to` for what is to go somewhere near |
| `damage` with an attacker who is far away | an attacker near by stops nobody, nor does `damage` without one |
| `load_chunk`, `hold_chunks`, `release_chunks`, `follow_blocks` | once for a place, not each time you look at it |
| `set_score` and the other calls for scores, teams and groups | only when the number is another one than before. A sidebar that each player has of their own (`set_sidebar`) stops nobody |
| `show_menu`, `show_form`, `close_menu` | open a menu once, and change what is in it with `set_menu_item` and `set_menu_title` |
| `set_name_tag`, `set_game_mode`, `set_flight`, `hide_player`, `show_player` | only when it changes |
| `statistic_of`, `get_known_player`, `known_players`, `get_away_player`, `bans` and the like | ask once and keep the answer; `statistic` for somebody who is online |
| `set_time_of_day`, `set_weather`, `set_game_rule`, `set_border` | once; for one player's eyes `set_player_time`, `set_player_weather` and `set_player_clock` |

**Some things keep the world in one piece for as long as they last:** a [disguise](players.md#disguises) and
a [scene](screens.md#scenes-the-camera-and-the-dark). Take them away when nobody needs them any more.

An `on_block_change` that hears of every change makes the areas wait for each other too: say [which ones you
need](#only-the-changes-you-need), with `afterwards()` where you only want to know.
