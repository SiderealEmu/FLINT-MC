# Flint

Flint is a Minecraft server written from scratch in Rust. Its goal is to use as little
CPU, memory and bandwidth as possible. **Java Edition** and **Bedrock Edition** clients
connect to it natively and play in the same world, with no proxy and no plugin.

| | Version | Protocol |
|---|---|---|
| Java Edition | 26.4.1 | 779 |
| Bedrock Edition | 1.26.70 | 2259 (RakNet) |

Flint runs natively on Windows, macOS and Linux as a single executable of about 2 MB.
It has no runtime dependencies and needs no JVM.

## Performance

The numbers below come from the same machine, the same settings and the same load (see
[`bench/`](bench/)): 100 bots walking near spawn, then 50 bots moving 10 blocks/s in
straight lines to force constant chunk streaming. CPU is shown as a percentage of one
core.

| | Flint 0.1.0 | Vanilla 26.4.1 | Paper 26.4.1 |
|---|---:|---:|---:|
| Startup time | **0.01 s** | 7.6 s | 14.3 s |
| Idle RAM | **20 MB** | 1,021 MB | 1,417 MB |
| Idle CPU | **0.0 %** | 2.0 % | 3.7 % |
| 100 players: CPU | **8.2 %** | 180.6 % | 242.3 % |
| 100 players: RAM | **48 MB** | 1,327 MB | 1,561 MB |
| 50 players exploring: CPU | **5.0 %** | 150.3 % | 128.9 % |
| 50 players exploring: RAM | **45 MB** | 1,441 MB | 1,676 MB |
| Join time (median) | **5 ms** | 195 ms | 756 ms |

Test setup: a Linux container with 4 vCPUs and 15 GB RAM, with the bots running on the
same machine as the server. OpenJDK 25 ran vanilla and Paper with `-Xms1G -Xmx2G`. All
three servers used offline mode, a flat world and view distance 10. The raw results are in
[`bench/results-2026-12-19.json`](bench/results-2026-12-19.json). Each server was measured
in a single run, so treat small differences as noise. The gaps of 20 to 30 times are not
noise.

**This is not a like-for-like comparison of features.** Vanilla and Paper simulate a whole
game: mobs, physics, redstone, block ticks, lighting, saving and more. Flint does much
less, as the scope list below shows. The numbers show what that scope costs when it is
built for efficiency. They do not show Flint running the full vanilla game 25 times faster.

## Why it is cheap

- **Chunks are copy-on-write.** Every chunk nobody has changed is one shared template.
  RAM grows only with the chunks players edit, not with the area they explore.
- **Chunks are encoded once.** The network form of a chunk (Java and Bedrock) is built a
  single time and reused for every player until the chunk changes.
- **Chunks are compressed once.** Chunk packets differ only in their X/Z header. Flint
  compresses the shared part a single time, then puts each header in front as an
  uncompressed deflate block. For Java it computes the zlib checksum by combining the two
  halves. Sending a chunk to a player costs a memory copy, not a compression pass.
- **Compression state lives per thread, not per player.** zlib state takes hundreds of KB.
  Each worker thread keeps one copy that every connection borrows.
- **The game loop sleeps when nothing happens.** It wakes on events, and runs at 20 Hz only
  while someone is moving. Movement is batched into one shared message per tick, and each
  connection sends everything queued in a single system call.
- **Small binary, small heap.** It uses mimalloc, fat LTO and `panic=abort`, with no
  garbage collector and no JIT warm-up.

## What works

- Both editions in one world, seeing each other's block changes and chat.
- Java: status ping, offline login, the configuration phase with vanilla registries and
  tags, chunk streaming and unloading, movement, other players (tab list, spawning,
  movement, arm swing), chat, `/list` and `/flint`, block breaking and placing.
- Bedrock: LAN/server-list ping, RakNet (reliability, ordering, splitting, ACK/NACK,
  resends), offline login, resource-pack handshake, StartGame, item registry, chunk
  streaming, movement, chat, commands, block breaking (server-authoritative) and placing.
- Block states are translated between editions (37,840 Java states mapped to Bedrock).
- A flat world (bedrock, two dirt, grass), with the default game mode set to creative.

## Not in scope yet

- No online-mode authentication (Mojang/Xbox) and no encryption. Run Flint behind a
  firewall or allowlist, or on a LAN.
- Bedrock clients do not yet see other players' bodies; they see their chat and blocks.
  That needs the PlayerList and skin packets.
- No mobs, items, inventories, survival mechanics, redstone, lighting updates, terrain
  generation beyond the flat world, or saving to disk. Changes live in memory.
- Bedrock uses RakNet. Bedrock 1.26.50 and later can also use NetherNet (WebRTC); current
  clients still speak RakNet. The transport is kept separate so NetherNet can be added later.

## Running

Download a build for your platform from the latest CI run (Actions, then Artifacts), or
build it yourself:

```sh
cargo build --release
./target/release/flint            # first run writes flint.toml with defaults
```

Players then join the server in one of two ways:

- **Java:** connect to `your-host:25565`.
- **Bedrock:** add a server with `your-host` and port `19132`. Flint also appears under
  LAN games.

Type `list` or `stop` in the console. Set `FLINT_LOG=debug` for verbose logs.

### Configuration (`flint.toml`)

```toml
motd = "A Flint server"
max_players = 100
view_distance = 10        # chunks, upper bound for both editions
gamemode = "creative"     # survival | creative | adventure | spectator
compression_level = 4     # 1-9; chunks are precompressed once, so this mainly affects other packets
worker_threads = 0        # 0 = one per CPU core

[java]
enabled = true
bind = "0.0.0.0:25565"
compression_threshold = 256   # -1 disables compression (good on a LAN)

[bedrock]
enabled = true
bind = "0.0.0.0:19132"
compression_threshold = 256
```

## How it was checked

- **Byte-exact chunks.** A unit test checks that Flint's Java flat chunk is byte-for-byte
  identical to the chunk a real vanilla 26.4.1 server sent (`tests/fixtures`).
- **Decoded by vanilla's own code.** Every packet Flint sent during a Java test session was
  decoded with the vanilla server's own packet codecs ([`tools/validator`](tools/validator)).
  All 490 decoded with no bytes left over. The login packet needs the world registries to
  decode and was compared by hand instead. Vanilla's own login packet is in the same position.
- **Independent Bedrock client.** The PrismarineJS `bedrock-protocol` client for 1.26.70
  logged in, spawned, decoded all 317 chunks and the StartGame packet, and exchanged chat
  with a Java player.
- **Not yet checked: real game clients.** Testing with the official Java and Bedrock games
  is the next step.

## Repository layout

```
src/
  main.rs, config.rs, logger.rs
  game.rs            game actor: players, chat, block edits, movement batching
  world/             copy-on-write chunk storage, Java + Bedrock chunk encoders
  net/               byte buffers, deflate splicing, thread-local compression
  java/              TCP framing, login/config/play state machine
  bedrock/           RakNet, batches, login/StartGame/play
  data/              generated ids and mappings (from tools/gen_assets.py)
assets/              generated binary data embedded in the executable
tools/
  bench/             flint-bench: Java bot swarm used for the numbers above
  validator/         decodes captured packets with vanilla's own codecs
  gen_assets.py      regenerates assets/ and src/data/generated.rs
  java_capture.py    minimal Java client that records a server's packets
bench/run_bench.py   benchmark harness (Linux; reads /proc)
```

### Regenerating data

`tools/gen_assets.py` reads the following inputs. Their paths can be changed with
environment variables:

- `VANILLA_REPORTS`: vanilla data-generator reports.
- `JAVA_CAPTURE`: the configuration packets of a vanilla server, recorded with
  `tools/java_capture.py`.
- `MINECRAFT_DATA`: a PrismarineJS/minecraft-data checkout, for the Java-to-Bedrock block map.
- `DRAGONFLY`: a df-mc/dragonfly checkout, for the Bedrock item table.

## Credits

- Protocol references: [gophertunnel](https://github.com/Sandertv/gophertunnel) (MIT) for
  Bedrock, and decompiled vanilla 26.4.1 classes for Java. Pumpkin was read as
  documentation only; no code was copied.
- Data: [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data)
  (MIT) for block mappings, and [dragonfly](https://github.com/df-mc/dragonfly) (MIT) for
  the Bedrock item table. Registry, tag and block data comes from Mojang's own data
  generator.
- Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or
  Microsoft.

## License

MIT (see [LICENSE](LICENSE)). This covers Flint's own code. Data derived from Minecraft
stays subject to Mojang's terms.
