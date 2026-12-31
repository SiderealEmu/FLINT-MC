# Coming from Paper

*A chapter of the [guide to Flint's plugins](../README.md).*

You have written plugins for Bukkit, Spigot or Paper, or know one that you want to have on Flint.
Their `.jar` files do not run here: they are made of Minecraft's own Java classes, which Flint does
not have. Flint says so of each one it finds in `plugins/`. What they do can be done, mostly with
less code, and Bedrock players get it too. This chapter says where things are.

With `flint --new-plugin my-plugin java` (or `kotlin`) you stay in the language you know:
[its page](../java/README.md) shows the same names in Java's spelling (`onBlockBreak`,
`Player.sendMessage`).

## What is different

- **No `plugin.yml`.** A plugin says its name, version and what it needs in `info`, and its commands
  when it starts ([Commands with parts](texts.md#commands-with-parts)).
- **An event is a method**, and its answer decides: `Outcome::Cancel` is `setCancelled(true)`. There
  are no listeners to register, and no priorities: plugins are asked one after the other, those that
  others need first, and one `Cancel` is enough. In place of priorities a plugin that forbids things is
  asked before the rest, and one that only watches after it
  ([Plugins that go together](../README.md#plugins-that-go-together)).
- **There is one thread and no `runTaskAsynchronously`.** Every call is made in the game's own turn, so
  nothing has to be handed back to a main thread. Web requests and web sockets wait for nobody, a
  database answers at once, and long sums are [jobs on another core](events.md#work-on-other-cores).
- **Ids are text**, as in commands: `minecraft:oak_stairs[facing=east]` in place of `Material` and
  `BlockData`, `gems:ruby` for an item of a plugin's own.
- **Nothing is to be hacked.** What needs packets, NMS or ProtocolLib there has a call here: mobs and
  people that only look like something, blocks one player sees, menus, glowing, cameras.
- **Everything has to work for Bedrock too.** Ask for what you want ("a menu with these buttons"), and
  each edition gets its own. `player.edition` is there for the rare case.
- **A reload is safe.** `/plugins reload changed` starts one plugin anew while the others go on, and what
  a plugin did to players ends with it ([When a plugin starts and stops](../README.md#when-a-plugin-starts-and-stops)).

## Where the well-known plugins' work is

| There | Here |
| --- | --- |
| Vault, an economy | plugins [ask each other](data.md#asking-another-plugin): `bank` answers what somebody has, `bakery` sells for it |
| PlaceholderAPI | [words that stand for something](texts.md#words-that-stand-for-something): `{player.health}`, `{bank.balance}`, in every text |
| LuckPerms | built in: `/perm`, groups, prefixes, ranks that end ([Permissions](server.md#permissions)) |
| WorldEdit, FAWE, schematics | [many blocks at once](events.md#many-blocks-at-once) and [buildings from other programs](land.md#buildings-from-other-programs); `mason` is an example: shapes, copies, brushes, undo |
| WorldGuard, claims | [protecting land](players.md#protecting-land), with all the ways a change can come |
| CoreProtect | built into the server: `/history` and what goes with it |
| GSit, chairs one can sit on | [sitting, lying down, crawling](players.md#sitting-lying-down-crawling); `lounge` is an example |
| Citizens | [people who are no players](mobs.md#people-who-are-no-players) |
| MythicMobs, ModelEngine | [mobs of your own](mobs.md#mobs-of-your-own), with shapes and movements from Blockbench |
| ItemsAdder, Oraxen, Nexo | [items](items.md), [blocks](blocks.md), armour, icons, sounds and [menus with pictures](screens.md#menus-with-a-picture-of-your-own) of your own, for Bedrock as well |
| EssentialsX's `/afk`, a menu plugin such as DeluxeMenus | [the server's menu](screens.md#the-servers-menu) and [forms](screens.md#menus-and-the-screen); `afk` is an example |
| HolographicDisplays | text in the air is an entity: `minecraft:text_display`; [some players only](screens.md#what-only-one-player-sees), if you like |
| ProtocolLib | what it is used for: [what only one player sees](screens.md#what-only-one-player-sees), [scenes](screens.md#scenes-the-camera-and-the-dark), [disguises](players.md#disguises), [skins](players.md#skins-for-players) |
| Multiverse | [worlds of your own](land.md#worlds-of-your-own), made while the server runs |
| Geyser, Floodgate, ViaVersion | nothing to do: Bedrock players and older Java versions join by themselves |
| dynmap, BlueMap | [a web site](data.md#a-web-site) of the plugin's own: `atlas` draws the land on one |
| DiscordSRV | [web requests](data.md#web-requests) and [web sockets](data.md#web-sockets): `bridge` carries the chat to another place |

## Events by their names there

Those with the same name are left out: `BlockBreakEvent` is `on_block_break`. The rest of the
[list of events](events.md#events) has no counterpart there, or one that is easy to find.

| There | Here |
| --- | --- |
| `AsyncPlayerPreLoginEvent`, `PlayerLoginEvent`, `PlayerServerFullCheckEvent` | `on_login`; `LoginOutcome::Admit` for a full server |
| `PlayerQuitEvent`, `PlayerKickEvent` | `on_quit`, with `Player::kicked` |
| `PlayerClientLoadedWorldEvent` | `on_ready`, for Bedrock players too |
| `PlayerResourcePackStatusEvent` | `Player::client`: `pack` says whether their game took it |
| `setJoinMessage`, `setQuitMessage`, `setDeathMessage` | `on_announce` |
| `AsyncChatEvent` with its renderer | `on_chat` and `ChatOutcome::Format` |
| `PlayerCommandPreprocessEvent`, `TabCompleteEvent` | `on_player_command`; commands of your own complete [by themselves](texts.md#commands-with-parts) |
| `ServerCommandEvent`, `RemoteServerCommandEvent` | `on_console_command` |
| `BlockDamageEvent` | `on_block_hit` |
| `BlockDropItemEvent`, `BlockExpEvent`, `EntityDeathEvent.getDrops` | `on_block_drops`, `on_entity_drops` |
| `PlayerDeathEvent` | `on_dying` before it, `on_player_drops` for what they keep, `on_death` after it |
| `EntityResurrectEvent` | `on_dying`, with the totem |
| `BlockGrowEvent`, `BlockSpreadEvent`, `BlockFormEvent`, `BlockFadeEvent`, `BlockBurnEvent`, `BlockFromToEvent`, `LeavesDecayEvent`, `EntityChangeBlockEvent`, `BlockFertilizeEvent`, `SpongeAbsorbEvent` | `on_block_change`, with the cause, and `hear_changes` for [the ones you need](events.md#only-the-changes-you-need) |
| `BlockPhysicsEvent` | none, as it costs too much there already; to know what becomes of your blocks, [follow them](machines.md#where-your-machines-are) |
| `BlockRedstoneEvent` | `on_redstone`, for blocks of your own |
| `StructureGrowEvent`, `PortalCreateEvent` | `on_tree_grow`, `on_portal_open` |
| `PlayerBucketFillEvent`, `PlayerBucketEmptyEvent` | `on_interact` and `on_block_place` |
| `PlayerArmorStandManipulateEvent`, `PlayerShearEntityEvent`, `PlayerItemFrameChangeEvent`, `PlayerNameEntityEvent` | `on_interact_entity` |
| `PlayerAnimationEvent`, `PlayerArmSwingEvent` | `on_swing`, `on_blow` |
| `PlayerInputEvent`, `Player.getCurrentInput` | `server::held_keys`, at any time |
| `PlayerPickBlockEvent`, `PlayerPickEntityEvent` | `on_pick_item` |
| `PlayerSetSpawnEvent` | `on_set_spawn` |
| `PlayerChangedWorldEvent`, `PlayerPortalEvent` | `on_change_dimension` after it, `on_portal` before it |
| `PlayerBedEnterEvent`, `PlayerBedLeaveEvent`, `TimeSkipEvent` | `on_sleep`, `on_wake`, `on_night_skip` |
| `FoodLevelChangeEvent`, `EntityRegainHealthEvent`, `EntityPotionEffectEvent` | `on_hunger`, `on_heal`, `on_effect` and `on_effect_end` for players, `on_mob_effect` for mobs |
| `PlayerStatisticIncrementEvent` | `on_statistics`, after `hear_statistics` |
| `PlayerRecipeDiscoverEvent` | `on_recipe_unlock` |
| `PlayerInventorySlotChangeEvent` | `on_inventory_change` |
| `PlayerItemHeldEvent`, `PlayerArmorChangeEvent` | `on_hold_slot`, `on_wear` |
| `PlayerItemDamageEvent`, `PlayerItemBreakEvent` | `on_item_wear`, `on_item_break` |
| `PlayerItemMendEvent` | `on_mend` |
| `CreatureSpawnEvent` with its reason, `ItemSpawnEvent`, `EntityPlaceEvent` | `on_entity_spawn`, and `server::spawn_reason` |
| `EntityTargetEvent`, `EntityTransformEvent` | `on_target`, `on_transform` |
| `SlimeSplitEvent` | `on_split` |
| `PlayerEggThrowEvent`, `ThrownEggHatchEvent` | `on_hatch` |
| `PiglinBarterEvent` | `on_barter` |
| `EntityPickupItemEvent` | `on_pickup_item` for players, `on_mob_pickup` for mobs |
| `EntityTeleportEvent`, `EndermanEscapeEvent` | `on_mob_teleport` |
| `VillagerCareerChangeEvent`, `VillagerAcquireTradeEvent` | `on_villager_job`, `on_offers` |
| `EntityShootBowEvent`, `ProjectileLaunchEvent`, `ProjectileHitEvent` | `on_launch`, `on_projectile_hit` |
| `PotionSplashEvent`, `LingeringPotionSplashEvent`, `AreaEffectCloudApplyEvent`, `WaterBottleSplashEvent` | `on_splash` |
| `BeaconEffectEvent` | `on_beacon` |
| `ExplosionPrimeEvent`, `EntityExplodeEvent`, `BlockExplodeEvent` | `on_explode`, and `on_block_change` for single blocks |
| `EntityMountEvent`, `VehicleEnterEvent`, `VehicleExitEvent` | `on_mount`, `on_dismount` |
| `LootGenerateEvent` | `on_loot` |
| `InventoryOpenEvent`, `InventoryClickEvent`, `InventoryDragEvent`, `InventoryCloseEvent` | in the game's own screens `on_open_container`, `on_move_items`, `on_close_container`; in [menus of yours](screens.md#menus-and-the-screen) `on_menu_click`, `on_menu_take`, `on_menu_change`, `on_menu_close` |
| `InventoryMoveItemEvent`, `InventoryPickupItemEvent` | `on_hopper_move` |
| `PrepareItemCraftEvent`, `PrepareAnvilEvent`, `PrepareSmithingEvent`, `PrepareGrindstoneEvent` | `on_prepare_result` |
| `FurnaceSmeltEvent`, `BrewEvent`, `CrafterCraftEvent` | `on_prepare_make`, `on_make` |
| `FurnaceBurnEvent`, `BrewingStandFuelEvent` | `on_fuel` |
| `PrepareItemEnchantEvent`, `EnchantItemEvent` | `on_prepare_enchant`, `on_enchant` |
| `ServerListPingEvent` | no event: say what the list shows with `set_server_list` |
| `WorldGameRuleChangeEvent` | `on_game_rule` |
| `PluginMessageListener` | `on_mod_message` ([mods in players' games](sounds.md#mods-in-players-games)) |

## Calls by their names there

| There | Here |
| --- | --- |
| `Bukkit.getOnlinePlayers`, `getPlayer`, `getOfflinePlayer` | `server::online_players`, `server::find_player`, `KnownPlayer::find` |
| `player.hasPlayedBefore`, `getStatistic` (also of an `OfflinePlayer`) | `player.has_played_before`, `player.statistic`, `server::statistic_of`; `server::top_statistic` says who has the most |
| `Bukkit.dispatchCommand`, with a sender of `createCommandSender` | `server::run_command`, `run_command_as`, and `run_quietly`, which says whether it worked |
| `Bukkit.getScheduler().runTaskLater`, `runTaskTimer` | [`tasks::after`, `tasks::every`](events.md#later-and-waiting-for-an-answer), or `server::schedule` with `on_timer` |
| Cron-like tasks ("every day at 5:00") | [`server::schedule_at`](events.md#times-of-the-day) |
| `World.getBlockAt(..).setType`, `getHighestBlockAt`, `getChunkAtAsync` | `server::set_block`, `server::highest_block`, `server::hold_chunks` with `on_chunks_ready` |
| `World.regenerateChunk` | `server::renew_land`, for any box of blocks ([Land as it was the first time](land.md#land-as-it-was-the-first-time)) |
| `Chunk.getStructures`, `World.getStructures` | `BlockPos::structures` |
| `World.spawnEntity`, `dropItem`, `strikeLightning`, `createExplosion` with its source | `server::spawn_entity`, `drop_item`, `strike_lightning`, `explode` |
| `World.setGameRule`, `setDifficulty`, `setTime`, `setStorm` of one world | the same calls as for the server, [with that dimension](land.md#a-world-with-rules-of-its-own) |
| `LivingEntity.damage` with a `DamageSource` | [`damage_with`](players.md#fights) |
| `TextColor.color(0xff8800)`, MiniMessage's `<gradient>` | [`§#ff8800`, `color::gradient`](texts.md#colours) |
| `getAttribute`, `AttributeInstance.setBaseValue`, `addTransientModifier`, `removeModifier` | `server::attribute`, `set_attribute`, `add_bonus`, `remove_bonus` |
| `Material.values`, `Registry`, `Bukkit.getTags`, `Tag` | `server::registry` and `items`, `tags`, `tag_members`, `has_tag` |
| `Bukkit.getCommandMap`, `getHelpMap` | `server::commands`, of all plugins and the game, or those one player may use |
| `Player.sendBlockChange` | `Player::show_block`, which stays until you take it back |
| Particles along a border, block displays as lines | [`Player::draw`](screens.md#drawing-into-the-world) |
| `Player.setCompassTarget`, `setViewDistance` | `Player::set_compass`, `Player::set_view_distance` |
| `Mob.getPathfinder().findPath` | [`find_way`](mobs.md#guards-and-companions) |
| `World.setSpawnLimit`, `setTicksPerSpawns` | [`server::set_spawning`](game.md#how-many-mobs-there-are-and-the-dragon) |
| `World.getEnderDragonBattle`, `initiateRespawn` | [`server::dragon_fight`, `respawn_dragon`](game.md#how-many-mobs-there-are-and-the-dragon) |
| `spawnParticle(..., force)`, `ParticleBuilder.force` | [`server::spawn_particle_far`](sounds.md#particles-of-your-own) |
| `Player.showElderGuardian`, `playEffect(EntityEffect.TOTEM_RESURRECT)` | `Player::show_screen_effect` |
| `Player.sendHurtAnimation` | `Player::shake_camera`, which is the same on Java and shakes the camera on Bedrock |
| `World.sendGameEvent` | `server::make_vibration` |
| `Player.hidePlayer`, `hideEntity` | `Player::hide`, `Entity::show_only_to` |
| `rayTraceBlocks`, `getTargetBlock` | `Player::looking_at`, `server::raycast` |
| `PersistentDataContainer` | `data` and `set_data` on items, blocks, entities and players |
| `getConfig`, `saveDefaultConfig` | [settings](server.md#settings-for-the-servers-owner), with forms for the owner in the game |
| `Player.getClientBrandName`, `getProtocolVersion`, `getClientViewDistance` | `Player::client` |
| `Player.setPose(pose, true)` | `Player::set_pose`: lying and crawling, as their own game shows it too |
| `Player.getIdleDuration` | `Player::idle` |
| `Bukkit.selectEntities` | `server::select`, `Player::select` |
| `Block.randomTick` | `server::random_tick` |
| `Dialog` in the pause screen, `ServerLinks` | [the server's menu](screens.md#the-servers-menu), for Bedrock too |
| `Bukkit.createInventory` | `ItemMenu`, and `open(slots)` for slots that keep what is put there |
| `InventoryView.setTitle` | `Player::set_menu_title` |
| `BossBar`, `Scoreboard`, `sendTitle`, `sendActionBar` | [the same](screens.md#menus-and-the-screen), and [scores and teams](players.md#scores-and-teams) |
| `MapRenderer` | [pictures and maps](screens.md#pictures-and-maps) |
| `Bukkit.addRecipe`, `ShapedRecipe` | `CustomRecipe` in `content` ([Items of your own](items.md#items-of-your-own)) |
| `ChunkGenerator`, `BiomeProvider` | [land you make yourself](land.md#land-you-make-yourself) |
| `ServicesManager` | `offers` in `info`, and [asking another plugin](data.md#asking-another-plugin) |

Something is missing? Say so in an [issue](https://github.com/SiderealEmu/FLINT-MC/issues): the list
of events was held against Paper's own (version 26.4.1), and grows with what plugins need.
