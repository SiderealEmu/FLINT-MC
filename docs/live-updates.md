# Live updates

Flint can switch to a new version of itself while it runs. Players of both editions stay
connected: nobody sees a disconnect, a loading screen or a respawn. The game stands still for
a moment (a tick or two), then carries on in the new version. (When plugins or data packs change
with it, some players may see a short loading screen:
[below](#when-plugins-or-data-packs-changed).)

## Using it

1. Put the new `flint` binary where the running one is. Replace the file in one step
   (`mv new-flint flint`, or `install`); the running server keeps using the old file until
   it hands over.
2. Ask for the update, in any of these ways:
   - type `upgrade` in the server console, or send it over RCON;
   - send the process SIGHUP (`systemctl reload` with the unit below);
   - or set `watch = true` under `[upgrade]` in `flint.toml` and do nothing: Flint notices
     the new file a few seconds after it stops changing and updates by itself. (The program that
     runs already, written once more, is no update. `upgrade` switches to that one as well.)

`upgrade <path>`, in the console only, starts a binary somewhere else, and
`[upgrade] binary = "<path>"` makes that the default (and the file `watch` looks at).

The console then shows something like:

```
Updating to /srv/flint/flint (version 0.2.0) without disconnecting anyone
Game saved and paused for the update (12 player(s) carried over)
Taking over from the running server: 12 player(s) stay connected
Flint took over in 3.2 ms (world 0 ms, game 0 ms, Java listener 2 ms, Bedrock listener 0 ms)
Updated to version 0.2.0 (process 48213); 12 player(s) stayed connected, paused 14 ms: 0 ms
to stop the connections, 10 ms to save (1 chunk(s)), 3 ms for the new version to open the
world. Before the pause the new version took 358 ms to get ready.
```

The pause is short because the slow parts happen before it. The new version is started
while the game still runs, and loads everything that does not depend on the saved game:
its data, the plugins, the terrain generator, the packets every Bedrock player gets. The
old version writes out the chunks that changed. Only then does the game stop, for as long
as it takes to save what changed in the last moment and for the new version to open the
world. On a generated world with two plugins and a Bedrock player online we measure a pause
of about 15 ms (it was 300 to 400 ms when the new version started inside the pause); the
line above says where the time went on your server.

The new version reads `flint.toml` again, so an update is also how settings that need a
restart take effect without one, and plugins are loaded again from the `plugins` folder.

**If the new version does not work, nothing happens.** Flint asks the new binary what it is
before anything changes. A binary that cannot start, or crashes while it gets ready, never
gets as far as a pause: the game was running all along. And the old process only lets go
once the new one has opened the world and is ready, so if that last step fails (or takes
longer than a minute), the old process takes the game back and everyone carries on in the
old version:

```
Update failed, still running the old version: the new version stopped while starting (exit
status: 1): cannot read flint.toml: ...
```

### What came of an update: `live-updates.log`

Every update that was asked for is written down in `live-updates.log`, in the folder the
server runs in, with the date and time (UTC) and the process that wrote it: that it was asked
for, what went wrong in the new version before it took over, and how it ended. So the reason
is still there when the terminal is gone, and a script can read it:

```
2026-12-24 00:29:03 UTC [812] Asked to update to /srv/flint/flint
2026-12-24 00:29:04 UTC [812] Updated to version 0.2.0 (process 871); 3 player(s) stayed connected, paused 14 ms
```

The last line starts with `Updated to` or with `Update failed` once the update is over. Where
updates were asked for before, Flint also writes down when it is told to stop and by what
(Ctrl+C, a terminate signal, a stop command): `The server stops: told to by Ctrl+C`. Flint keeps
the file short by itself.

**Only a stop ends the server.** An update that fails never does, whatever happens to the new
version. If the server is told to stop while an update is under way, the update is called off,
the new version is ended, the world is saved and the server stops: `Update failed: the server
was told to stop by Ctrl+C`. If the new version has taken over by then, it is the one that stops.
A terminal that is closed does not stop Flint: the signal it sends is the one that asks for an
update, so the server goes on without a terminal. Nor does Flint wait for a terminal that is held
(Ctrl+S) or for a program that no longer reads its output: up to 1 MB of log lines is kept for it.

### When plugins or data packs changed

An update starts with the plugins and data packs that are there now, like a restart. A game is
told only when it joins which biomes, enchantments, items, blocks and the like there are, and
in what order, so what matters is who is online:

- As long as those lists mean the same to the players who are online, they notice nothing: new code
  in a plugin, other world generation, an enchantment that does something else. What an entry looks
  like stays as it was for them until they join again.
- If the lists changed (a plugin brings a new enchantment or takes a biome away, say), the players
  whose lists they are get the new ones, and nobody has to leave and join by hand. The line about
  the update says how many that were: `12 player(s) stayed connected, 5 of whom are told anew what a
  game hears on joining`. Everybody else goes on as ever.
  - **Java** games are told the lists again in the connection they have. The player sees a short
    loading screen, as on the way to another dimension, and is back where they were. What counts for
    them is the registries of data packs, and for a game older than the server only those of its
    entries that game knows.
  - **Bedrock** games read the lists only while they join. So Flint sends them to the address
    they came from, as `/transfer` does, and the game joins again by itself: the player
    sees the loading screen of joining. For them the items, blocks and entities of plugins
    count as well.
  - Their places on the server are kept until they are back, and nobody is told that they left or
    joined. What they had on the screen (an open chest, a book) is closed.
- Java players whose game has the pack built from what plugins add are given the new one if theirs
  would show things as what they are not: when plugins bring items, blocks, sounds or menus that were
  not there, or take some away. Their game loads it as it does when they join, so they see its loading
  screen for a few seconds. (A plugin's block is shown as a spare state of a vanilla one, and
  which state that is is up to all the plugins together.) Whoever said no to the pack is not asked again.
- Some players cannot be told while they are online: games on Java 1.20.1, a Bedrock console on which
  several people play, Bedrock players for whom Flint knows no address that leads back to it, and
  all Bedrock players with `bedrock_rejoin = false` under `[upgrade]`. If their lists changed the
  update is refused, and the message names what changed and the edition of the players it is
  about. Ask again when they have left, or restart the server. With `watch` there is nothing to do:
  Flint tries again by itself when they have left.
- A game with the [companion mod](../companion/README.md) is told while its player goes on which
  blocks and animations the plugins have now, so it never stands in the way.

The first time, the running server has to know about live updates: a Flint from before this
feature needs one normal restart to get there. The same goes for telling players new lists: the
version that runs decides whether an update goes ahead, and one from before December 27, 2026
refuses it until the players it is about have left.

### As a systemd service

```ini
[Service]
ExecStart=/srv/flint/flint
WorkingDirectory=/srv/flint
ExecReload=/bin/kill -HUP $MAINPID
NotifyAccess=all
KillMode=control-group
```

`systemctl reload flint` then updates to the binary on disk. `NotifyAccess=all` lets Flint
tell systemd which process is the server after an update, so old processes can exit once
they have nobody left to carry (see below). Without it everything still works: on Linux
one tiny waiter stays for the server, however many updates follow.

### Inside tmux or screen

When a unit (or you) starts Flint inside tmux or screen to keep its console, the server is
not the unit's main process, and since tmux 3.5 it is not even in the unit's control group
(tmux puts each pane in a scope of its own). `kill -HUP $MAINPID` would then signal tmux,
and `NotifyAccess` has nothing to say. Type the command into the console instead:

```ini
[Service]
ExecReload=/usr/bin/tmux send-keys -t flint "upgrade" Enter
```

or run that `tmux send-keys` line by hand, or set `watch = true`. Leave `NotifyAccess` out.
The first process then stays in the pane as a tiny waiter, so the pane and the console stay
open; what you type there reaches the server that runs now. On Linux there are never more
than two Flint processes after updates (the waiter and the server), plus one for each
earlier update while players who were online during it are still connected.

## What players notice

- The world stops for the length of the pause, like a short lag spike, and then catches up.
- Their own position, inventory, health, effects and game mode are exactly as they were:
  the old version saves every player and the world, the new one loads them.
- What they are doing goes on: the block they dig still breaks, and who eats or draws a bow does
  not have to start again. A piston that was pushing ends its push.
- Everything else is shown again by the new version: other players, mobs, dropped items,
  chunks, the tab list, scoreboards and boss bars. Open chests and crafting screens close.
  Mobs carry on from their saved state; what a mob was thinking about at that instant (its
  current path or target) starts over.
- Plugins stop and start again. They see everybody leave and join, and can ask of each player
  whether they are only carried over (`player.carried_over()`, see
  [when a plugin starts and stops](../plugin-sdk/README.md#when-a-plugin-starts-and-stops)). Nobody
  is told that players left or came. A new version first makes the plugins ready for this machine
  while the game goes on, and says in the log how far it is.
- Split screen: every player on a console is carried over, the extra players with the
  console's first one, since they share its connection.
- A player who is still logging in when the update starts gets up to 15 seconds to finish
  first. New connections during the pause wait and are answered by the new version.
- If the new version speaks another Minecraft version than a player's game, that player is
  told to update their game and disconnected; everyone else stays.
- Players whose lists of enchantments, blocks and the like changed see a loading screen, see
  [above](#when-plugins-or-data-packs-changed).

## How it works

A running server (the *old process*) hands over to a *new process* started from the new
binary:

1. **Check.** The old process runs `flint --upgrade-check` on the new binary. It answers
   with its version, the handoff format it understands and the protocol versions it speaks.
   Nothing has changed yet.
2. **Start.** The old process starts the new binary with the same arguments, while the
   game goes on. The new one inherits the listening sockets (TCP and UDP), loads what does
   not depend on the saved game (its data, plugins, the terrain generator, shared packets
   and keys), and connects back over a loopback socket with a one-time token to say it is
   ready. Meanwhile the old process writes out the chunks that changed since the last
   autosave. If the new binary fails here, the update is simply called off.
3. **Park.** Listeners stop taking new connections (they wait in the operating system's
   queue). Every connection in play stops where it is and writes down a *record*: who the
   player is, what the client was shown (entities, chunks, tab list, screens) and where its
   byte stream stands (compression, encryption keys and counters).
4. **Freeze.** The game takes every player out quietly, stops plugins, saves players, mobs
   and the chunks that changed since step 2, releases the world's `session.lock` and stands
   still. It does not exit: it can still be woken up. The new process gets the records,
   opens the world and starts its game and plugins (which read their saved data now, after
   the old ones wrote it).
5. **Commit.** The new process says it has the world; the old one confirms and from then on
   never touches the world again. If anything fails between the pause and this point, the
   old process kills the new one, takes the world lock back, wakes its game and puts every
   parked connection back in. Players only notice a longer pause.
6. **Resume.** Each connection joins the new game with its old entity id and without a
   login. The client is told to forget what the old game showed it and is shown the new
   game's state: no respawn, no teleport, no loading screen.

A client whose lists changed takes another way in step 6. With its hello the new process says what a
joining client would hear of it; the old one compares that with what each player heard, and marks
those who have to hear it anew. A Java client is sent back to the configuration phase of the protocol
(`start_configuration`), gets registries, tags and packs as if it had just logged in, and is let into
the world with its old entity id. A Bedrock client gets a Transfer packet to the address its login
named (`ServerAddress`), or, from the same network, to this machine's address there. The game
([`returning.rs`](../src/game/sim/returning.rs)) keeps the places of both: two minutes for a Bedrock
player, for a Java player as long as the connection lasts. Who does not come back has left the
game then.

### Where the connections live afterwards

A connection's network end stays with the process that accepted it:

- A Java connection's TCP socket could be passed on, but a Bedrock connection's transport
  cannot: RakNet has resend queues and timers, and NetherNet is a whole WebRTC stack (ICE,
  DTLS, SCTP) whose state no library can serialise. So Flint treats both the same way.
- The old process keeps the socket or transport and becomes a small relay: it passes the
  client's bytes (Java) or whole game batches (Bedrock) to the new process over the loopback
  socket, and the answers back. Minecraft's own encryption moves to the new process with
  the record; the relay only sees ciphertext.
- The new process reads the shared UDP socket. Datagrams from addresses that belong to the
  old process's Bedrock sessions are passed back to it; the old process sends its own
  datagrams on the same socket.
- Remote console (RCON) connections are closed at the switch: whoever connects again talks to
  the new process.
- Players who join after the update talk to the new process directly. While an old process
  still carries players it uses about as much memory as an idle server, and it forwards
  stop signals, reload signals and console lines to the process that runs the game.
- When the last player it carries has left, an old process is only needed as the process
  your terminal or service manager started. If systemd was told about the new main process
  (see above) it exits. On Linux every Flint process is a "child subreaper": it takes in the
  processes its descendants leave behind. So an old process that an update started simply
  exits, and the server it started becomes the child of the oldest Flint process. That one
  replaces itself with `flint --upgrade-wait <pid>`: a tiny process with the same process id
  that follows the server from process to process, passes stop and reload signals on to it
  and ends with its exit code. (Its command line keeps the first server's process id.)
  On macOS every old process becomes such a waiter for the next one, so one waiter is added
  per update; on Windows the old process stays as it is. A server that was started by a
  version from before this change keeps the waiters it made until it is restarted, but stops
  adding new ones.
- Updates can follow each other: a third process takes over from the second while the
  first still relays, and so on.

The pieces are in [`src/upgrade/`](../src/upgrade): `mod.rs` (the sequence on both sides),
`relay.rs` (the framed loopback connection), `told.rs` (what players know, and who can be told
again), `journal.rs` (`live-updates.log`) and `sockets.rs` (socket inheritance, starting
the process, systemd). The connection side is in `src/java/conn.rs` (`Record`, `Parked`,
`resume`) and `src/bedrock/conn/resume.rs`; for lists that changed in `src/java/conn/lists_again.rs`
and `src/bedrock/conn/come_back.rs`.

### Limits

- Both versions must be able to open the same world and understand the same handoff format
  (`HANDOFF` in `src/upgrade/mod.rs`); the check in step 1 refuses otherwise, and a normal
  restart does the switch.
- A player in the middle of logging in for longer than 15 seconds when the update starts is
  disconnected and can join again at once.
- A sign someone is writing on at that instant keeps the text it had: the editor stays
  open on their screen, but the new version does not take text for a sign it did not open.
  They open the sign again.
- Java players who are carried over keep the resource pack they have: what a plugin adds in an
  update looks right to them after they join again.
- Whether every Bedrock device joins again by itself is not tried yet. The packet is the one
  `/transfer` uses, which Mojang's own server sends too. A game that does not follow it is told after
  a few seconds to join again. With `bedrock_rejoin = false` nobody is sent away.
- It needs the same machine: this is not a way to move a server to another host.
- On Windows the same mechanism is used (inherited socket handles); SIGHUP does not exist
  there, so use the console, RCON or `watch`.

## How it is checked

- [`tools/upgrade_bot.py`](../tools/upgrade_bot.py): two Java bots through a binary that
  fails to start (they must notice nothing), an update that is called off after the pause
  (the new version gives up once the old one has saved and stopped for it), and two real
  updates in a row. After each of the last three:
  no disconnect, login, respawn or teleport packets; the other player was removed and shown
  again with the same entity id; chunks and inventory came again; placing and breaking
  blocks, movement and chat work; a block placed before the update is still there; a player
  leaving through the relays is seen; a new player joins the newest process.
- [`tools/upgrade_stop.py`](../tools/upgrade_stop.py): a stop signal at many moments of an
  update, a reload signal while the server still starts, a new version that is killed while it
  gets ready, Ctrl+C in a terminal, a closed terminal, and output that nobody reads.
- [`tools/upgrade_packs_bot.py`](../tools/upgrade_packs_bot.py): plugins and data packs that
  change under the running server, with a player online and without, and what
  `live-updates.log` says of the updates that go ahead or fail; that Java players are told new lists in
  the connection they have, stand where they stood, and nobody hears that they left; what a game with
  the companion mod is told again, and when a game is given another pack.
- [`tools/bedrock_tests/brejoin.js`](../tools/bedrock_tests/brejoin.js): blocks that come and go
  under two Bedrock players, who follow the transfer as the game does, one from the port it had: they are
  back where they stood with the new lists, and nobody hears of it. With `bedrock_rejoin = false` the
  update waits until both have left.
- [`tools/bedrock_tests/bupgrade.js`](../tools/bedrock_tests/bupgrade.js): the same for two
  Bedrock bots over RakNet (42 checks), also with Minecraft's encryption on
  (`FLINT_TEST_BEDROCK_ENCRYPTION=1`), which checks that the cipher state moves.
- `tools/nethernet_bot` with `CHAT_EVERY=1100`: a NetherNet (WebRTC) client stays connected
  and keeps chatting through two updates; its strict decoders accept every packet of the
  resume. With `SPAWN_DELAY=6000` the client is still on its loading screen when the update
  happens, and finishes loading in the new version.
- A failed update with a NetherNet client and an encrypted RakNet client online: both carry
  on in the old process.
- `tools/nethernet_bot split <url> 3 25` with `SPLIT_SCENARIO=update`: a split-screen
  console with three players (over NetherNet and over RakNet) through an update and through
  a failed one. Every player keeps its entity and position with no new StartGame, sees the
  others again, walks and chats; afterwards one leaves and joins again in the same slot.
- [`tools/upgrade_watch.py`](../tools/upgrade_watch.py): a Java bot that watches while the
  Bedrock check runs, for a run with both editions online.
- CI does a real update on every platform it builds for: the server watches for a new
  binary, three bots are connected, the binary appears, and the bots must still be
  connected afterwards.
