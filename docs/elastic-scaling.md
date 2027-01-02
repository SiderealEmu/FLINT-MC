# One World on Several Machines

**Status: an experiment, off unless it is set up, and not yet tried with real games.** [A door](#trying-a-door), [a second machine](#trying-a-second-machine) and [one that stands in](#standing-in) can be tried; a busy place on two machines cannot yet. A server on one machine stays exactly as it is.

The goal: one world, without borders players can notice, on as many machines as it needs. Every machine ticks in step, so the whole world keeps one pace, and vanilla's rules hold everywhere. The machines stand in one data centre or one home network.

## The Parts

- **Doors** keep players' connections. They run no part of the world.
- **Land** is owned by machines. Each piece has exactly one owner, and the same game code runs it as on a single server.
- **The lead**, one of the machines, says when a tick begins and who owns what.
- **The stand-in**, another one, keeps a copy of the world, and takes over when the lead fails.

All of them can be one process on one machine, which is what a normal server is.

## Building Order

1. [Multi-core ticking](multicore-ticking.md): done.
2. [Record and replay](record-and-replay.md): done, apart from plugins.
3. [Doors](#the-door): done, apart from what is listed there.
4. Patches of land that do not touch, on machines of their own ([below](#patches)): can be tried, without plugins.
5. Taking over from a machine that fails ([below](#when-a-machine-dies)): can be tried. The world goes back by about a second.
6. Borders through a patch that is too big for one machine: [measured](#a-border-through-a-busy-place) for mobs, not built.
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
- **A tick is shown once every machine in view has sent it.**
- **Both ends of a link prove that they know the world's secret** before anything else is said. Links are for the machines' own network, never for the internet.
- **Code of the door uses nothing of the game's inside**, and a test watches over that.

### Steps

1. Every `Event` can be written and read (`src/link`): done. Recordings leave some out; a link does not. In the tests everything that is sent to a player goes over a link on the way and has to come out as it was.
2. The mirror (`src/world/mirror.rs`): done. It asks for the chunks its players look at, and hears of every part of them that changes. What it is told is never older than the events that follow. The tests build at random and compare the packets of both editions.
3. The link over TCP, with its handshake, and a program that is only a door (`src/link`): done, apart from what is listed [below](#trying-a-door).
4. Several links for one door: done. It has a mirror of each machine's land, and a player is in the game of the machine that has the land they stand on.
5. A door that stays while the machine behind it is replaced: done for one machine that comes back at the same address. It uses what [live updates](live-updates.md) use: the players' connections stand still, and come back with the numbers they had. A door that updates itself to another build is still missing.

### Trying a Door <a id="trying-a-door"></a>

An experiment, for test worlds. On the machine with the world, in `flint.toml`:

```toml
[link]
bind = "10.0.0.11:25580"   # an address in your own network
secret = "a long random text"
```

On the other machine, a folder with the same Flint, the same `plugins` folder, and a `flint.toml` with the same secret (`bind` stays out) and the addresses players join at. There:

```
flint --door 10.0.0.11:25580
```

Players who join there are in the world of the first machine, together with those who join it directly.

- **The link is not encrypted.** Both ends prove that they know the secret, without saying it, but whoever can read your network can read what goes over it. Never open its port to the internet.
- Both ends have to be the same build with the same blocks and items; a door that is not is refused, and says why.
- Login, encryption, skins, resource packs and the server list are the door's, with the settings of its own `flint.toml`. The game's settings are those of the server.
- **Doors stay when the server goes.** In a [live update](live-updates.md) of the server the players of its doors are carried over like its own. If the server crashes or is killed, they stand still for up to 20 seconds and go on as soon as it runs again; the world is then as it was saved last. `stop` sends everybody home, as ever, and the door lets new players in once the server is back.
- A server that comes back as another build, or with other plugins, blocks or dimensions, needs its doors started again: they close and say so.
- When a door stops, its players leave, as if their connections had broken.

What is missing: land beyond the simulated distance ([far terrain](technical.md)), worlds that plugins make while the server runs, and blocks that data packs add if the door's folder does not have them.

Measured on one machine with 4 cores: 50 walking players cost the server as much through a door as without one (about 120 ms of CPU per second), and the door about 100 ms per second. A player joins in about 15 ms through a door, and in about 4 ms without. A server that was killed with 6 players behind its door and started again had all of them back 0.8 seconds later.

## Patches

Land is owned by **tiles** of 4 x 4 chunks, and the lead keeps the list. A chunk may only be loaded where its tile and the eight around it are owned, so that no two machines ever see each other's land. What hangs together of a machine's land is a **patch**: patches that do not touch have nothing to do with each other.

- **Each machine runs a whole Flint game** that only has its own land. To its code, land of another machine is land that is not there yet, like land the generator has not finished; there is no second kind of game code.
- **Land is asked for when somebody needs it**, and given back once nobody has for a while. What is free is given at once.
- **Where two machines want the same land, their patches have met** and become one: the lighter of them moves to where the other one is. So everybody who can see each other is always on one machine.
- **A patch that stands apart for ten seconds** moves to the machine with the fewest players, if that makes the numbers more even.
- **To move a patch**, its players' connections stand still, everything in it is saved, and the other machine loads it. The players go on there, as after a [live update](live-updates.md), with the numbers they had.
- **All machines tick in step.** The lead begins a tick when all have done the last one, and says with it what holds for the whole world: time, weather, game rules, difficulty, borders, boss bars, operators, who sleeps.
- **Chat, the list of players and the scoreboard are the same everywhere.** A command that names a player on another machine is done there, and one that is about the whole world is done by the lead.
- **Files are the lead's.** The others read and save land and players through it, and keep nothing.

On one machine none of this is there: a server without `machines = true` has no tiles, no lead and nothing to ask.

### Trying a Second Machine <a id="trying-a-second-machine"></a>

An experiment, for test worlds. On the machine with the world, in `flint.toml`:

```toml
[link]
bind = "10.0.0.11:25580"   # an address in your own network
secret = "a long random text"
machines = true
```

On each other machine, a folder with the same Flint and a `flint.toml` with the same `secret`. There:

```
flint --join 10.0.0.11:25580
```

It takes the world's settings from the first machine, and only the settings about itself from its own file (`link`, `log`, threads). Players join the first machine or a [door](#trying-a-door), as before; the second one has no address for them. `/tp` two players a few hundred blocks apart, and ten seconds later one of them is on the other machine.

- The links are not encrypted: own network only, as for doors. Connections also go from the first machine and the doors to the helpers, at a port each helper picks (or its `[link] bind`).
- Stopping a helper (`stop` at its console, or Ctrl+C) moves everybody on it to the first machine first. If it is killed, its players go on there, [about a second earlier](#when-a-machine-dies).
- Live updates and taking the world back to a backup need the helpers stopped first. Backups themselves work: every machine saves before one is taken.

What is missing or different for now:

- **Plugins.** A world with plugins stays on one machine, and says so at the start: a plugin sees one game.
- **Selectors** (`@a`, `@e`) find players and mobs on the machine where the command runs. Functions that a data pack runs in every tick run on the first machine only.
- **Command storage, stopwatches and random sequences** of a helper are a copy from when it started.
- **Split screen** works on the first machine. If the first player is on another one, the second one is asked to try again in a few seconds, while their land moves.
- **Recordings** (`/replay`) hold what one machine saw, and lie in that machine's folder. There is no journal. Players on another machine than the first cannot use `/backup` and `/history`.
- **One busy place stays on one machine** ([what was measured for it](#a-border-through-a-busy-place)).

## When a Machine Dies <a id="when-a-machine-dies"></a>

Nothing that dies may take more than a moment with it, and nothing may be there twice or be lost: a chest, the player who emptied it and what lies on the ground go back together.

- **Moments.** About once a second a helper hands over everything that has changed, as it is between two ticks: land, mobs, players. The lead keeps it beside until all of it has come, and only then saves it. So a helper that dies goes back to its last whole moment, one to two seconds ago.
- The game stands still only to gather what is in memory; packing and sending is done beside it. If that takes long, moments get rarer (at most ten seconds apart), and not the game slower.
- **Land that changes its machine** goes with a moment of its own, so nobody has any of it twice.
- **Who is gone is known at once** when a program dies, and after two seconds of silence when a machine loses its power or its network.

### Standing In <a id="standing-in"></a>

The first machine has the world's disk, so its end would be everybody's. A helper can stand in for it, with this in its own `flint.toml`:

```toml
[link]
secret = "a long random text"
bind = "10.0.0.12:25580"   # optional: a fixed address for doors
stands_in = true
```

It gets a copy of the whole world into its folder `stands-in`, and then everything that is saved, moment by moment. Both say so when it has all. If the first machine dies, it goes on as the first machine of its copy, and the doors and the other helpers go there by themselves.

- **Players have to come through [doors](#trying-a-door)**, on other machines than the first. Whoever joined the first machine directly loses the connection with it.
- It takes over only if no door hears of the first machine either. So a broken cable between the two does not make two worlds.
- A first machine that was only cut off for a while asks the other one when it is back, and stops if the world went on there. It asks at its next start, too, and then says where the world is.
- Everybody goes back to the last whole moment, one to two seconds ago. Maps, the time and game rules are at most ten seconds old.
- `stop` at the first machine ends the world everywhere, as ever. Nobody takes over then.

Afterwards the other machine has the world, in `stands-in/world`, also when it is started again with the same command. To have the old one help and stand in from now on: `flint --join <address of the other>` there, with `stands_in = true`. To go back to how it was: stop everything, copy `stands-in/world` and the files in `stands-in/server` to where they were on the first machine, delete `stand-in.json` in the world's folder there and the folder `stands-in` here, and start both as before.

Settings with a password (`rcon`, `management-server`) are not handed over, so those stay off after a takeover.

Measured with Java and Bedrock players behind a door, all on one machine with 4 cores: after the first machine was killed everybody went on 0.11 seconds later, or 2.1 when it only fell silent, and in real land 0.16. Players of a killed helper went on 0.01 seconds later. With 40 players and 240 mobs on two machines, handing everything over costs a helper about 12 ms of CPU a second, and standing in costs the first machine about 18 and the other one about 9.

An exact takeover, which loses nothing, would need the [journal](record-and-replay.md) of each machine on another one before players see a tick. That is left out for now: it costs every tick, and a second is rarely worth it.

### Later: a Door for Separate Servers

A door could also lead to servers that share no world, and move players between them on both editions. That is not being built now, but nothing should stand in its way:

- A door gets the machines behind it from one place, which hands out "the link for this player". For one world that place knows who owns which land. For a network of servers it would be a list with names.
- Login, encryption, skins and packs are finished at the door and passed on with the player, so that a server behind it need not ask again.
- Nothing of the link assumes that two machines have the same world: every mirror belongs to one world and has its name.

Until then, see [proxies](proxies.md) for what works today.

## A Border Through a Busy Place <a id="a-border-through-a-busy-place"></a>

Not built. The plan: both machines also run a strip beyond the border from a copy, and ask each other only when a turn there looked farther than the copy reaches. How often that would be was counted on one machine with a pretended border, from what each mob's turn reads (25 players walking in generated land at night, 282 mobs a tick, January 2, 2027):

| Strip that both run | Beyond it, only looked at | Ticks with a question | Mobs run twice |
| --- | --- | --- | --- |
| 2 chunks | nothing | 18.5% | 29 |
| 2 chunks | 4 chunks | 0.2% | 29 |
| 4 chunks | nothing | 0.2% | 56 |
| 6 chunks | nothing | 0.0% | 96 |

Three quarters of all turns look no farther than 16 blocks, and none looked farther than 48. This is one short run, and mobs only: farms, redstone, fluids, explosions, items and what players do are not in it.
