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
./nethernet_bot lan [HOST:7551]                 # LAN discovery request (default: broadcast)
./nethernet_bot lanjoin [HOST:7551] 5           # discover, then join over LAN signaling
```

With `DUMP=<file>`, `join` and `lanjoin` also record every packet (one line each: time,
sender, packet id, length, payload in hex). From such a dump of Mojang's server,
`./nethernet_bot blocks <dump> <out>` writes StartGame's block definitions and
`./nethernet_bot payload <dump> <id> <out>` the first payload of a packet; Flint's
`assets/bedrock_block_definitions.bin` and `assets/bedrock_biome_definitions.bin` come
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

To compare Flint with Mojang's server, record a join to each and read the dumps:

- `./nethernet_bot decode <dump> [id,id...]` prints every server packet (or only those ids)
  as gophertunnel reads it, flagging bytes left over. `MAX=<n>` cuts long lines (default 2000).
- `./nethernet_bot roundtrip <dump>` decodes the first three packets of each kind, encodes
  them again and lists those that come back different or don't decode whole. NBT and actor
  metadata come back in another key order without being wrong, so StartGame and
  ItemRegistry always show up; Mojang's own dump shows the same differences in
  CreativeContent and CraftingData (shields' blocking tick).

Each command prints `PASS ...` or `FAIL: ...` and exits non-zero on failure. Run the server
with `online_mode = false`: the bot has no Xbox Live account. `NN_SIGLOG=1` prints every
signal (SDP offer and answer), `NN_DEBUG=1` turns on the libraries' debug logs.

`127.0.0.1` works against Flint: for a client on the same machine Flint also offers the
machine's network address, because WebRTC stacks do not pair loopback candidates.

Mojang's Bedrock Dedicated Server makes a good reference: run the same commands against it
(it also serves signaling on its game port and LAN discovery on UDP 7551).
