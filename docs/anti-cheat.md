# The built-in anti-cheat

Flint knows exactly how the game moves players, how far their arms reach and how long digging
takes. The anti-cheat uses that: what no honest game does is undone. Someone who flies or runs
too fast is put back where they were in order, a hit through a wall does not count, and a block
that was dug too fast stays until its time has come.

It is on by default, and nothing is installed on any client. **Java players** are corrected.
**Bedrock players** are only watched for now: what would have been undone is written to the log
and goes through, because no real phone or console has played with it yet. It follows one rule above all: **an honest player must never notice it.** So

- everyone is held to the most the game could allow, not to what is likely;
- whatever the server cannot know (what a slow line has not delivered yet, land the client may
  still lack, a push that is on its way) counts for the player;
- a single odd move does nothing. What goes too far is added up and wears off again, and only
  about a whole block of it (three for Bedrock) has an effect;
- nobody is kicked or banned, unless you ask for it.

That also means that small cheats can get through. It stops the ones that spoil the game for
others; it does not catch every trick there is.

## Settings

```toml
[anticheat]
enabled = true
movement = "correct"      # "correct" (undo it), "watch" (only write it to the log) or "off"
combat = "correct"
blocks = "correct"
bedrock = "watch"         # the most that happens to Bedrock players: "watch", "correct" or "off"
tolerance = 1.0           # higher: players get away with more before anything happens
tell_operators = true     # a line in operators' chat for what was undone, once a minute per player and kind at most
kick_after = 0            # kick after this many corrections within a minute; 0: never
```

**To turn it off quickly**, set `enabled = false` and type `upgrade` on the console: Flint reads its
settings again and nobody is disconnected. For movement alone `/gamerule player_movement_check false`
does it at once.

To see what it would do on your server before it does anything, set `movement`, `combat` and
`blocks` to `"watch"` and read the log. Each line says who, what and by how much:

```
Anti-cheat: Steve moves faster than the game allows (3 times): moved 0.600 0.000 0.000 in 1 tick(s) to ...
```

If it ever touches somebody who plays fair, please
[open an issue](https://github.com/SiderealEmu/FLINT-MC/issues) with that line.

Players in creative or spectator mode, players a plugin or a command lets fly, and servers with
`allow_flight = true` or the game rule `player_movement_check` off are left out of the movement
checks. So are servers whose tick rate was changed with `/tick`.
Next to blocks that a plugin shows only to them, how players move is not judged either.

Plugins hear of everything it finds, and can let it through or undo it ("What the anti-cheat finds" in
[the guide](../plugin-sdk/README.md)). The example plugin `staff` tells your moderators in the game, with
a word to click on that takes them to the player.

## What is checked

**How players move** (`src/game/sim/guard_moves.rs`)

| What | How |
|---|---|
| Speed | The speed after one tick follows from the one before: ground, ice, air, water and wings slow a player down by known amounts, and legs add a known amount. More than that is too much. |
| Flying, hovering, climbing walls, high jumps | The same for up and down: gravity pulls unless there is ground, a ladder, water, wings, levitation, a bounce or a push. |
| A faster game | The client's ticks are counted against real time. Time a bad line held up may be made up for. |
| Falling without harm | Who says that they stand on the ground in the middle of a fall goes on falling. Who lies on the ground, or goes up from it, and says nothing of it has landed. A move up that nothing in the game explains does not end a fall. |
| Walls | Java players are held to every wall by the game's own rules. Bedrock players cannot go through whole blocks. |

**Fights** (`guard_blows.rs`): a hit from further away than the arm is long, through a wall, or on
two targets in the same tick of the client does not count. The target is looked for everywhere
it has been since the client can have seen it, so that a slow line costs nobody a hit.

**Digging and building** (`guard_blows.rs`): a block that was dug faster than the tool can, time and
again, breaks when its time has come. A block with whole blocks on every side cannot be dug or
used, and Java players cannot click a side that is turned away from them.

## How it stays out of the way

- **The client's own clock.** Java clients say when each of their ticks ends and Bedrock clients
  send one input for each, so Flint knows how many ticks a move took, however late it comes.
  (Java before 1.21.2 does not say it, so those players are held to a little less.)
- **What the client has seen.** After a push, a teleport, an effect that ends or a block that
  changes next to a player, Flint asks the client a small question (a ping) and goes by the old
  state too until the answer is back.
- **No grudges.** Each move is taken as it is for the next one. A move that could not be explained
  does not make those after it wrong.

It costs next to nothing: nearly every move is settled by a dozen multiplications, and blocks are
only looked at for a move that needs a reason.
