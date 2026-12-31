# nethernet_bot

A scripted Bedrock client that joins over NetherNet, the WebRTC transport Bedrock 1.26.60
and newer use instead of RakNet. It is built on gophertunnel and df-mc/go-nethernet, whose
packet decoders are strict (a packet with bytes left over fails), so a passing join also
checks Flint's packet formats.

```sh
cd tools/nethernet_bot
go build -o nethernet_bot .
./nethernet_bot ping http://HOST:19132          # GET /v1/join (the server's status JSON)
./nethernet_bot join http://HOST:19132 5        # join by address, stay 5 s, count packets
./nethernet_bot same http://HOST:PORT http://HOST:PORT  # do two servers tell who joins the same
./nethernet_bot lan [HOST:7551]                 # LAN discovery request (default: broadcast)
./nethernet_bot lanjoin [HOST:7551] 5           # discover, then join over LAN signaling
./nethernet_bot split http://HOST:19132 3 5     # split screen: 3 players on one connection
./nethernet_bot split raknet:HOST:19132 4       # the same over RakNet, 4 players
./nethernet_bot tune http://HOST:19132          # device-aware tuning, server with default settings
./nethernet_bot tune http://HOST:19132 12 6 10  # ... with view_distance 12 and [tuning] limits 6 (weak) and 10 (mid-range)
./nethernet_bot skins raknet:HOST:19132 10      # join with a skin, print the skins of everyone listed
./nethernet_bot far http://HOST:19132 HOST:25575   # far terrain: surface chunks past the real distance (see far.go for the server settings)
./nethernet_bot farview raknet:HOST:19132 HOST:25575 96   # how long a view of 96 chunks takes, and a tower built far away
./nethernet_bot farwalk raknet:HOST:19132 HOST:25575 32 160 10   # walks 160 blocks through a view of 32 chunks: no chunk may come twice, and the blocks must be those a new player gets
./nethernet_bot farfly raknet:HOST:19132 HOST:25575 28 70 20   # flies over new land at 70 blocks a second for 20 seconds: how full the view of 28 chunks is, by direction (MAP=1 draws it)
./nethernet_bot cavefly raknet:HOST:19132 HOST:25575 raknet:HOST:19134 HOST:25577 32 20 300 0 0   # flies through the longest cave around 0 0 at 20 blocks a second; the second server has the same seed and no far terrain
./nethernet_bot link ...   # the player of tools/link_bench.py (see link.go)
```

With `DUMP=<file>`, `join` and `lanjoin` also record every packet (one line each: time,
sender, packet id, length, payload in hex). From such a dump of Mojang's server,
`./nethernet_bot blocks <dump> <out>` writes StartGame's block definitions and
`./nethernet_bot payload <dump> <id> <out>` the first payload of a packet; Flint's
`src/assets/bedrock_block_definitions.bin` and `src/assets/bedrock_biome_definitions.bin` come
from these.

With `DIG=<ticks>` the bot also breaks the block under its feet over that many ticks, sending
the block actions a real client sends with server-authoritative breaking (StartBreak, a
CrackBreak every tick, PredictDestroyBlock), so a dump shows the cracks, particles and sounds
the server answers with. `DIG_AT=x,y,z` sets the bot's eye position first (Mojang's server
moves a new player away from the StartGame position).

With `CHAT_EVERY=<ms>` the bot says "still here N" in chat that often, so the server's log
shows how long it stayed (through a live update, for one: send the server SIGHUP while the
bot is on, see [docs/live-updates.md](../../docs/live-updates.md)). `SPAWN_DELAY=<ms>` keeps
it on the loading screen that long before it finishes spawning.

With `RESPAWN=1`, `join` waits to be killed (run `kill NetherBot` on the server's console
meanwhile), respawns the way the game does and fails unless the server then sends the
player's own body size again: a client shrinks its player to 0.2 x 0.2 at death and only
grows it back when told to, so a server that forgets lets the player walk into blocks.

To compare Flint with Mojang's server, record a join to each and read the dumps:

- `./nethernet_bot decode <dump> [id,id...]` prints every server packet (or only those ids)
  as gophertunnel reads it, flagging bytes left over. `MAX=<n>` cuts long lines (default 2000).
- `./nethernet_bot roundtrip <dump>` decodes the first three packets of each kind, encodes
  them again and lists those that come back different or don't decode whole. NBT and actor
  metadata come back in another key order without being wrong, so StartGame and
  ItemRegistry always show up; Mojang's own dump shows the same differences in
  CreativeContent and CraftingData (shields' blocking tick).

`split` plays a console in split screen: the first player joins through gophertunnel, the
other one to three ("sub-clients") are scripted in `split.go`, since no library plays them.
It checks that each gets a login, StartGame, entity, chunks and spawn of their own, that all
players list and see each other, that walking and chat of each one reach the others, that
one of them can leave without the others noticing and join again, and that the packet
headers are tagged as Mojang's server tags them. `SPLIT_SCENARIO` picks another script:
`refused` (server with `split_screen = false`: the extra logins are refused, player 1 plays
on), `kick` (run `kick <name>` for the last player on the server's console meanwhile; names
are `<SPLIT_NAME>1..4`), `samename` (the second player logs in under the first one's name),
`update` (send the server SIGHUP or run `upgrade` on its console meanwhile: every player of
the console must carry on through the live update as the same entity, without a new
StartGame, and the rest of the script must still pass).
`SPLIT_TRACE=<file>` writes one line per packet with the player it was for. `refused` and
`kick` need NetherNet: gophertunnel closes a connection on any Disconnect packet, and only
on that path does the bot hide the ones meant for a sub-client from it. Against Mojang's
server everything passes except "player 1 sees every sub-client walk" (it does not move
players on the bot's input).

`tune` (`tune.go`) joins eight times, each time claiming another device in its login (an
Xbox with and without a memory tier, an old Android phone, a mid-range and a new iPhone, a
PC whose `MaxViewDistance` is 8, a Switch with and without a memory tier) and asking for a
view distance of 16. It checks the view distance Flint answers with for each device, that
the chunks of exactly that view arrive, that a later request for less is granted and one
for more is still capped, and that the latency probe (NetworkStackLatency) is sent and
answered. Run it against an offline, flat Flint and pass that server's `view_distance`
(default 36) and its `[tuning]` limits for weak and mid-range devices (default 0: none).

`skins` (`skins.go`) joins with a skin of its own and prints what the server says about
every player: a `LIST` line per player-list entry (name, skin size and SHA-256 of the
pixels, slim or wide arms, cape, geometry name, the persona, override, trusted and primary
flags, persona pieces and tints), `UNLIST` when one is removed, `BODY` when a player's
entity appears, `PLAYERSKIN` for a skin-change packet. `SKIN_NAME` is the bot's name,
`SKIN_PNG` its skin (a PNG file), `SKIN_SLIM=1` slim arms, `SKIN_GEOMETRY` and
`SKIN_GEOMETRY_NAME` a 3D model of its own, `SKIN_PERSONA=1` makes it a character creator
skin with pieces and tints, and `SKIN_CHANGE_PNG` with `SKIN_CHANGE_AFTER` (ms) changes the
skin while playing. `tools/skin_bot.py` drives it together with Java bots
and stand-ins for the skin services ([docs/skins.md](../../docs/skins.md)).

Each command prints `PASS ...` or `FAIL: ...` and exits non-zero on failure. Run the server
with `online_mode = false`: the bot has no Xbox Live account. `NN_SIGLOG=1` prints every
signal (SDP offer and answer), `NN_DEBUG=1` turns on the libraries' debug logs.

`127.0.0.1` works against Flint: for a client on the same machine Flint also offers the
machine's network address, because WebRTC stacks do not pair loopback candidates.

Mojang's Bedrock Dedicated Server makes a good reference: run the same commands against it
(it also serves signaling on its game port and LAN discovery on UDP 7551).
