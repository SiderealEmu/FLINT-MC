# Older Java versions

Players whose Java game is older than the server can join it as they are: no mod, no plugin and
no proxy. Flint speaks the newest version, and for every player on an older one it turns what it
sends into what that game understands, and what the game says into today's words.

| Versions | Can join |
|---|---|
| 1.20 to 26.4 | yes |
| 1.19 and older | not planned |

## What they see

- **The same world, by the same rules.** Everything is decided by the server, so an older game
  plays by today's rules: damage, mobs, redstone, recipes and loot are those of the newest
  version for everyone.
- **New things as the closest thing their game has.** A block, item, mob, sound or particle that
  came later is shown as something that looks and behaves alike: poplar planks as oak planks, a
  concrete slab as a slab of about that colour. An item keeps its real name, and nothing is lost
  by moving it around: only the picture differs.
- **Nothing of what came later on their screens.** What a newer version changed in the game
  itself (menus, the look of things, how the player moves) an older game does not have.
- **Small limits of the oldest games.** Before 1.20.3 a game keeps one resource pack of a
  server, so where a server sends several, the last one counts. Before 1.20.5 the attack lines
  of an item that stands in for a newer one are written as "+5" instead of "5". Before 1.21.2 a
  game glides with elytra only, not with what else data packs and plugins make glide.

## What plugins add

Blocks, items, models and mobs that plugins add are drawn with a resource pack, and older games draw
them too. The plugin does nothing for it, and the player installs nothing: Flint puts what each
version needs into the one pack it sends. What differs:

| The game is older than | What differs there |
|---|---|
| 26.1 | Babies wear no armour, as in that game itself |
| 1.21.11 | Slanted parts of a model that are turned in several ways at once are turned as nearly so as that game can |
| 1.21.9 | Plugins' panes, chains, lanterns and boards on a wall look like the game's own |
| 1.21.6 | Slanted parts lie at steps of 22.5 degrees |
| 1.21.4 | An item that is one picture in the menu and a model in the hand is the picture everywhere. The parts of a joined fence or a pane in an entity's hands are vanilla's |
| 1.21.2 | Plugins' armour is not drawn on who wears it (a helmet is seen as its picture) |
| 1.20.3 | Plugins' copper doors and trapdoors look like the game's own |

The more of the plugins' blocks an older game has to be shown by entities (leaves and rods of later
versions carry them on the newest one), the more work it has to draw them.

The [companion mod](../companion/README.md) is for the newest version only. It cannot be installed on
an older game, and is not needed for any of this.

## Setting

```toml
[java]
oldest_version = "1.20"   # the oldest version that may join; "26.4.1" lets only the newest in
```

A game that may not join gets the usual message that it is not compatible, and shows the server
in its list as being of another version.

Players on the newest version are not affected: what is sent to them is not touched.
