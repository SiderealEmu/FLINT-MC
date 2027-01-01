# One World on Several Machines

**Status: being built.** Nothing here can be used yet, and a server on one machine stays exactly as it is.

The goal: one world, without borders players can notice, on as many machines as it needs. Every machine ticks in step, so the whole world keeps one pace, and vanilla's rules hold everywhere. The machines stand in one data centre or one home network.

## The Parts

- **Doors** keep players' connections. They run no part of the world.
- **Land** is owned by machines. Each piece has exactly one owner, and the same game code runs it as on a single server.
- **The lead**, one of the machines, says when a tick begins and who owns what.
- **Partners** hold a copy of another machine's land and its journal since then, and take over when it fails.

All of them can be one process on one machine, which is what a normal server is.

## Building Order

1. [Multi-core ticking](multicore-ticking.md): done.
2. [Record and replay](record-and-replay.md): done, apart from plugins.
3. Doors (below).
4. Patches of land that do not touch, on machines of their own.
5. Partners, and taking over from a machine that fails.
6. Borders through a patch that is too big for one machine.
7. Moving land by itself to where there is room.

## The Door

A door speaks Java and Bedrock to players and one protocol of Flint's own, the **link**, to the machines behind it. It is a part of its own: what is before the link knows nothing of ticks, and what is behind it knows nothing of sockets.

### The Border

Connections already talk to the game through few things, all in `GameHandle`:

| Direction | Today | Over a link |
| --- | --- | --- |
| Player to game | `ToGame` messages | The same messages. The journal already writes them all |
| Game to player | `Event`s, a channel for each player | The same events |
| Questions | `join`, `admit`, the server menu: a message with a reply | The reply gets a number |
| Server list | The list of who is online | Sent when it changes |
| Land | Read from `World` in memory | Read from a **mirror** |

The mirror is the same `World` type without generator, ticks or files. The machines fill it with chunks and then with each change, in order with the events. Connection code goes on reading `world.java_chunk_ready(…)` and does not know the difference, so there is one connection code for both cases and not two.

### Rules

- **Nothing changes on one machine.** There the link is the memory channel there is today: no copies, nothing to encode, no second process.
- **What a player gets through a door is what they would get without one**, packet for packet. That is how it is tested.
- **The door decides nothing about the game.** What it has is a cache, which can be thrown away and filled again.
- **An entity keeps its number** when it changes machines, so no player sees it vanish and come back.
- **A tick is shown once every machine in view has sent it**, and, from step 5, once its partner has the journal for it.
- **Both ends of a link prove that they know the world's secret** before anything else is said. Links are for the machines' own network, never for the internet.
- **Code of the door uses nothing of the game's inside**, and a test watches over that.

### Steps

1. Every `Event` can be written and read (`src/link`): done. Recordings leave some out; a link does not. In the tests everything that is sent to a player goes over a link on the way and has to come out as it was.
2. The mirror, filled from a real world in the same process. The tests compare what players get.
3. The link over TCP, with its handshake, and a program that is only a door.
4. Several links for one door: a player's messages go to the owner of the land they stand on.
5. A door that stays while the machine behind it is replaced. Today's [live update](live-updates.md) becomes a case of this.

### Later: a Door for Separate Servers

A door could also lead to servers that share no world, and move players between them on both editions. That is not being built now, but nothing should stand in its way:

- A door gets the machines behind it from one place, which hands out "the link for this player". For one world that place knows who owns which land. For a network of servers it would be a list with names.
- Login, encryption, skins and packs are finished at the door and passed on with the player, so that a server behind it need not ask again.
- Nothing of the link assumes that two machines have the same world: every mirror belongs to one world and has its name.

Until then, see [proxies](proxies.md) for what works today.
