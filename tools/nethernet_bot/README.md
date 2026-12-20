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

Each command prints `PASS ...` or `FAIL: ...` and exits non-zero on failure. Run the server
with `online_mode = false`: the bot has no Xbox Live account. `NN_SIGLOG=1` prints every
signal (SDP offer and answer), `NN_DEBUG=1` turns on the libraries' debug logs.

`127.0.0.1` works against Flint: for a client on the same machine Flint also offers the
machine's network address, because WebRTC stacks do not pair loopback candidates.

Mojang's Bedrock Dedicated Server makes a good reference: run the same commands against it
(it also serves signaling on its game port and LAN discovery on UDP 7551).
