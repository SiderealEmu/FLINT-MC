# Flint: technical details

This page has the details behind the [README](../README.md): how Flint was measured, why it
is cheap to run, everything that works so far, every configuration option, how it was
tested, and how the repository is laid out. What is left to do is on the
[to-do list](../TODO.md).

| | Version | Protocol |
|---|---|---|
| Java Edition | 26.4.1 | 779 |
| Older Java versions that can join | 1.20 to 26.4 ([how](older-java.md)) | 763 to 778 |
| Bedrock Edition | 1.26.71 | 2259 (NetherNet and RakNet) |

## Performance

Flint is measured every week against vanilla and the fastest other servers that run the same
version of Minecraft, with the same bots on the same machine. All results, the settings and the past weeks are on the [benchmark page](benchmarks.md).

<!-- benchmark:start (written by bench/compare.py) -->
On a desktop computer: 6 cores, 12 threads (AMD Ryzen 5 5500), 31 GB of memory. Measured on December 24, 2026.

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.02 s** | 7.2 s | 10.4 s | 8.5 s | 9.0 s | 8.6 s | 0.03 s |
| Until the first player is in the new world | **0.16 s** | 8.7 s | 11.8 s | 10.0 s | 10.6 s | 10.2 s | 0.27 s |
| Memory with nobody online | **70 MB** | 1,192 MB | 1,230 MB | 1,462 MB | 1,463 MB | 1,461 MB | 93 MB |
| CPU with 100 players | **19 %** | 504 % | 480 % | 421 % | 420 % | 282 % | 188 % |
| Memory with 100 players | **154 MB** | 1,568 MB | 1,709 MB | 2,393 MB | 2,084 MB | 1,772 MB | 450 MB |
| Time per game tick with 100 players | **4.3 ms** | 78.7 ms | 23.1 ms | 27.7 ms | 26.8 ms | 35.0 ms | 13.4 ms |
| CPU with 10 players flying over new land | **156 %** | 390 % | 311 % | 230 % | 223 % | 243 % | 165 % |

<details>
<summary>On a virtual machine in the cloud: 4 vCPUs (Intel(R) Xeon(R) Processor @ 2.80GHz), 16 GB of memory. Measured on December 24, 2026.</summary>

| | Flint | Vanilla | Fabric with mods | Paper | Purpur | Canvas | Pumpkin |
|---|---:|---:|---:|---:|---:|---:|---:|
| Starting up with a new world | **0.06 s** | 18.0 s | 24.4 s | 20.9 s | 25.9 s | 22.3 s | 0.23 s |
| Until the first player is in the new world | **0.68 s** | 21.4 s | 29.9 s | 27.3 s | 31.6 s | 32.0 s | 1.5 s |
| Memory with nobody online | **57 MB** | 1,092 MB | 1,171 MB | 1,388 MB | 1,439 MB | 1,416 MB | 77 MB |
| CPU with 100 players | **38 %** | 316 % | 357 % | 309 % | 303 % | 343 % | 284 % |
| Memory with 100 players | **126 MB** | 1,476 MB | 2,591 MB | 1,875 MB | 1,714 MB | 2,404 MB | 620 MB |
| Time per game tick with 100 players | **8.8 ms** | 89.7 ms | 199 ms | 121 ms | 109 ms | 280 ms | 76.6 ms |
| CPU with 10 players flying over new land | **241 %** | 337 % | 345 % | 202 % (land missing) | 206 % (land missing) | 198 % (land missing) | 277 % |

"Land missing": the server sent flying players less than half of the land that came into view.

</details>
<!-- benchmark:end -->

**The servers are not exactly alike.** No feature of vanilla is known to be missing from Flint, but
small differences remain (see the [to-do list](../TODO.md)). The benchmark
runs in offline mode; with online mode on, every Java server also spends CPU time encrypting
what it sends.

## Why it is cheap

- **Chunks are stored like vanilla stores them.** Blocks and biomes are kept as a palette
  plus packed indices, so a typical section takes about 2 KB instead of 8 KB, and the Java
  encoding is mostly a copy. Chunks load lazily from the region files and unload once no
  player is near. Terrain that does not exist on disk is one shared, copy-on-write template.
- **Chunks are saved and read without a detour.** A saved chunk is a tree of thousands of named
  tags. Flint writes the sections, which are nearly all of it, straight to bytes
  ([`src/world/written.rs`](../src/world/written.rs)), and leaves out sky light that follows from
  the section above, as vanilla does: half as many bytes to compress. When it reads one, it goes
  over each section's blocks once to check and count them. Saving takes about 0.45 ms a chunk
  and reading 0.2 (`chunk_save_bench`); before, it was 0.8 and 0.35.
- **Tables that never change are one block of memory.** The names of vanilla's 10,000 data
  files and the game's texts are needed all the time but never change. Instead of a hash map
  with three allocations for each entry, each table is one block with all names and values
  one after the other, and a row of numbers that says where an entry begins
  ([`src/data/frozen.rs`](../src/data/frozen.rs)). What only loading needs is thrown away.
- **Chunks that stay in use are kept in small cubes.** The chunks near players are read all
  the time, so they cannot be compressed. In vanilla's form every block of a section takes as
  many bits as the rarest block needs. But land comes in lumps, so Flint cuts these sections
  into cubes of 4x4x4 blocks and gives each cube the smallest form that fits: two bytes for a
  cube of one kind, twelve for one of two kinds. Equal cubes are kept once. Blocks, biomes and
  light take a third of the memory this way, and any single block is still read directly. A
  section that is built in goes back to vanilla's form, and is cut into cubes again a few
  seconds after the last change. New land is cut into cubes by the generator, once, before it
  is handed over: whoever needs a copy of it copies the small form. Ten players flying over
  new land: 266 MB at the peak before, 244 MB now. All cubes of a chunk lie in one block of memory
  that its copies share ([`src/world/bricks.rs`](../src/world/bricks.rs)): as some thirty blocks
  of all sizes they left gaps between them.
- **What the rock near players is made of is packed.** Two thirds of what the blocks of such a chunk take in
  memory say which rock is where: a lump of granite here, a vein of iron there. Hardly anybody asks. The searches
  for places for mobs, random ticks and lava read these sections all the time, but they want to know where there is
  rock, not which. So once nothing in a chunk has changed for 50 seconds, its shape and its rock lie apart: the
  shape in cubes, as if all rock were of one kind, and packed beside it which rock each block is
  ([`src/world/veil.rs`](../src/world/veil.rs)). Whoever needs the block itself, such as a player who digs, gets
  the one that is there: the section is unpacked for them. The pieces are smaller now and would leave gaps, so
  chunks that stay are copied close together as well. Thirty players far apart in explored land, after three
  minutes: 212 MB of data before, 196 MB now, and 241 and 217 MB if they see 16 chunks far. Packing costs
  CPU time once, 2 to 3% of what those three minutes take. For players who fly nothing changes.
- **Biomes are kept as what they were made from.** The game chooses a biome for every 4x4x4 blocks and
  then frays the borders, block by block, by a chance that follows from the world's seed. Saved chunks have
  the frayed outcome, up to the top of the sky, and it was a quarter of all that a chunk took in memory. Flint
  works out the 4x4x4 cells it came from and keeps only those, 0.5 KB a chunk in place of 2.4
  ([`src/world/zoomed.rs`](../src/world/zoomed.rs)). It does so only where every single block comes out as it
  was, so what `/fillbiome` or a plugin has painted stays as it is. Thirty players far apart in explored
  land: 555 MB at the peak before, 514 MB now.
- **A loaded chunk is two pieces of memory.** The palettes lie behind the cubes they belong to,
  the height maps beside them, and a section of one block is just that block's number
  ([`src/world/slim.rs`](../src/world/slim.rs)); it used to be some forty pieces a chunk, most
  of them a few bytes long. The villages and mines that reach into a chunk are kept compressed until somebody
  asks ([`src/world/extra.rs`](../src/world/extra.rs)). And a saved chunk is read straight from
  the bytes of its file ([`src/world/read.rs`](../src/world/read.rs)), without building a tree of
  tags first, and cut into cubes before the next one is read. Thirty players far
  apart in explored land: 505 MB before, 440 MB now, and 690 and 610 MB at the peak.
- **The edge of explored land stays packed until it is needed.** To go on with the land beside a
  chunk, the generator has to know which of the 48 chunks around it exist, and how far they were
  made. It used to open all of them, for every player at once. Now each stays the few kilobytes
  it is in its file, and is only opened by a step that reads or builds in it. New land that waits
  for its neighbours takes one, two or four bits for a block instead of sixteen while many
  chunks wait ([`src/world/worldgen/layers.rs`](../src/world/worldgen/layers.rs)). Thirty players who
  come back to thirty places of a world: 1,200 MB at the peak before, 700 MB now.
- **A Bedrock skin is compressed once, for everybody.** Whoever joins is sent the skins of all
  players, and one from the character creator is some 350 KB with its model. Each connection
  used to write all of them down for itself and compress that: with 90 such players the server
  took 276 MB at its peak. Now a skin is compressed when its player joins and lies in memory
  only like that ([`SkinData`](../src/bedrock/skin.rs)). A deflate stream can be put together
  from parts, so a player list is a row of references to those parts with a few bytes of its own
  between them, and a part is only copied when its turn on the line comes. The peak is 138 MB,
  and the same players take a third of the processor time to get in.
- **Chunks nobody looks at are packed.** Most chunks around a player are only there to be
  seen: nothing reads them once they have been sent. Every 5 seconds Flint writes each chunk
  that was not read since the last round down in one piece and compresses it with LZ4: 80 KB
  become about 12. That takes 0.08 ms. Whatever reads the chunk next unpacks it in 0.04 ms
  without knowing about it, and saving, encoding and the generator look at a packed chunk
  without unpacking it for good. The generator packs what it keeps for later neighbours the
  same way, network forms nobody was sent for a minute go, and what comes free is given back
  to the system. A chunk further out than where the game goes on (mobs, crops, redstone) does
  not wait for the next round: it is packed the moment its network form is made. One player who sees 32
  chunks far (3,725 chunks): 830 MB at first, then 415 MB, 325 MB now at the peak in a new world;
  343 MB before and 207 MB now in a saved one ([`src/world/stow.rs`](../src/world/stow.rs)).
- **Packed chunks know what land looks like.** LZ4 and deflate look for bytes that were there
  before, and there are few of those in land: no two hills are alike. But the blocks to the west, to
  the north and below nearly always tell what the next one is. So a packed chunk that nobody looked
  at for twenty seconds, out where the game does not go on, is told again cube by cube (4x4x4 blocks):
  which kinds are in it, and for each kind where, four blocks at once. What was to be expected takes
  a fraction of a bit, by a range variant of Duda's
  [asymmetric numeral systems](https://arxiv.org/abs/1311.2540), four of them
  [side by side](https://arxiv.org/abs/1402.3392). How likely everything is was learnt once from
  land of many seeds and lies in the program (118 KB), so a chunk does not have to bring it along.
  A chunk of 7.2 KB by LZ4 takes 2.7 KB, where deflate needs 5.4. It costs 0.3 ms each way, so the game never
  does it: other threads turn a chunk back into the quick form before a player gets there
  ([`src/world/tight.rs`](../src/world/tight.rs)).
- **Blocks of middle size lie on one shelf.** An allocator such as mimalloc has pages for each
  size of block, in each thread. A page holds only a handful of
  packed chunks or packets, there are two dozen sizes from 4 to 64 KB, and most pages were nearly
  empty: with 100 players a third of the memory was room between blocks. On Linux Flint keeps
  these sizes itself. They lie in one row cut into steps of 256 bytes, each in the first gap that is
  long enough, whatever its size and whichever thread asks, and pages of the system in which
  nothing is left go back to it within a second or two. 100 players in a normal world: 150 MB of
  data before, 123 MB now, and 91 MB in place of 115 after they left, with the same CPU time
  ([`src/memory/shelf.rs`](../src/memory/shelf.rs)). A row of its own takes the chunks that stay near
  players, one behind the other.
- **Small blocks lie on trays of 4 KB that all threads share.** mimalloc's pages are 64 KB, and
  a single small thing left on one keeps all of it: a loot table read while the first players
  joined, or the biomes of a chunk. With 30 players far apart such pages were half empty, some 80 MB. On
  Linux Flint keeps blocks below 2 KB itself. A thread gets them by the handful, so most of the
  time one costs a few instructions and no lock, and it keeps what it frees for its next, whoever
  made it. What is free is written down beside the trays, new blocks come from the
  fullest ones, and an empty one serves another size or goes back to the system within two
  seconds. By itself it is about as fast as mimalloc, and up to three times as fast where one
  thread frees what another made. Together with the next point: 30 players far apart 344 MB of
  data before and 305 MB now, and 47 MB in place of 96 a minute after they left; 100 walking 105 and
  88 MB, with the same CPU time or a little less ([`src/memory/trays.rs`](../src/memory/trays.rs)).
  `FLINT_PLAIN_MEMORY=1` in the environment leaves all of this to mimalloc.
- **What is only kept in case goes sooner.** A chunk's finished packet stays for the next player who
  comes near. Where nobody else is, it goes as soon as the one player around has it, not some seconds
  later. A connection had kept room for the largest packet it ever sent, up to 150 KB for each
  player. And the scheduled ticks of a chunk where none was ever due take the room of two pointers.
  With the finer steps of the blocks above: 30 players far apart 262 MB of data in place of 280, at
  the peak 496 MB in place of 518, with the same CPU time
  (`World::have_gone`, `FrameWriter::after_flush`, [`src/world/ticks.rs`](../src/world/ticks.rs)).
- **New land's to-do list is numbers.** Water that will run and leaves that will look for their
  tree are hundreds of scheduled ticks in each new chunk, and out of players' reach they wait for
  ever. In the form they are saved in they weigh more than the chunk. The generator hands them
  over as a place and a type each, and until the chunk ticks for the first time they wait in 12
  bytes each, in order ([`src/world/ticks.rs`](../src/world/ticks.rs)).
- **Chunks are encoded once.** The network form of a chunk is built once per edition, only
  when a player of that edition needs it, and reused for every player until it changes.
- **Connections do not prepare chunks.** Reading a chunk from the world's files and building its
  network form takes a millisecond or so, and a player who joins sees thousands. A connection
  asks for them and is told when they are ready; the work waits in one queue for each world,
  nearest chunks first, and as many tasks as there are threads but one take it from there,
  one chunk at a time, so that every connection has its turn in between. What has left every
  view meanwhile is called off. A client that sees 32 chunks far has its whole view of a saved
  world after 1.6 seconds on 4 cores, and the game answers it within 8 ms all the while
  (measured without whole-program optimisation; [`src/world/packing.rs`](../src/world/packing.rs)).
- **Rock nobody can see goes out as plain rock** (`plain_buried_rock = true`; `world/buried.rs`). Neither game draws the side
  of a block that touches a solid one, so what has nothing but rock around it is on nobody's screen, yet ores, tuff,
  gravel and the ragged border of deepslate are most of what a chunk packs into. Each section goes out with the commonest of
  its hidden blocks in place of all of them. On natural land that makes a
  chunk 33% smaller for Java (5.9 to 4.0 kB) and 39 to 42% for Bedrock (5.1 to 3.1 kB), in the Nether a sixth to a third. With all that is told
  afterwards, players who fly over it are sent 28% fewer bytes a chunk on Java, and who joins on Bedrock (view of 8 chunks) 1,018 kB
  instead of 1,503; it costs 4 to 5% more processor time while land is made, and nothing to speak of on saved land.
  Players see the same as without it: hidden is only what has two blocks of rock on every side, so that what a dug block lays
  open is there before the server has heard of the digging; when rock goes in any way (dug, blown up, pushed, replaced),
  what loses its cover is told just before that; and within 12 blocks of a player's eyes nothing is hidden, for those who
  dig faster than their line answers and for spectators inside the rock. A chunk that is made before its neighbours are takes
  them to be rock, and what was wrong is told when the neighbour reaches the player. The world itself, saves, plugins and
  commands know nothing of it. Cheats that look through the ground find plain rock as well. (Paper's `anti-xray` works alike.)
  `bedrock_diff seen` and [`tools/parity/buried_watch.py`](../tools/parity/buried_watch.py) have a spectator go to the same
  places, in the air and in the rock, on a server with it and one without, while holes are made around them, and
  compare every block; random tunnels, blasts, pistons and slow lines are in `game/sim/buried_tests.rs`. Whoever compares
  what a client was sent with the world itself (`chunk_compare.py`) turns it off first.
- **Biome borders high above the land are sent straight** (`plain_high_air = true` under `[java]`; [`src/world/high_air.rs`](../src/world/high_air.rs)).
  Chunks tell Java's game the biome of each block, and where two meet the border is frayed block by block up to the top of the
  world. That does not pack: it is a quarter of what a chunk weighs, half of it in the air above the land. The game
  looks at biomes only around its player's eyes (sky, fog, rain, music, sparks in the air, at most 32 blocks away) and at
  blocks that take their colour from them (up to 7 blocks beside grass, leaves or water). So the sections more than four above
  the highest one with blocks go out with one biome each, and the client is told what is really there before
  that can be noticed: when its player gets up there, when blocks are placed there or beside it, and when a chunk with blocks
  that high comes to lie beside it. The first time it is told only up to somewhat above what it needs then: most players
  never get higher. Chunks get 2 to 11% smaller, depending on how many borders there are (3% in the
  Nether). With what is told afterwards, players flying low over natural land are sent 5% fewer bytes for it, and 2.5% fewer at the
  very top of the world, for the same processor time. [`tools/parity/air_watch.py`](../tools/parity/air_watch.py) has a
  spectator go to the same places on a server with it and one without, while blocks are placed in the air, and compares the
  biomes everywhere the game looks; pictures of the real game (26.4.1, 1.21.4 and 1.20.1) are the same.
  Whoever sends blocks to a client in a new way calls `biomes_beside` first.
- **Bedrock is told of no borders above the land** ([`src/world/frays.rs`](../src/world/frays.rs)). Bedrock's chunks carry the biome of each
  block too, and frayed borders were 13 to 37% of them. Mojang's own server does not send those above the land: from the
  first sub-chunk above all blocks on, each has "the same biomes as the one below" (all of 3,341 chunks of natural land;
  the `borders` script of `tools/bedrock_diff` looks). Flint now says the same, unless something else is up there
  (`/fillbiome`, plugins' land): in every cube of 4x4x4 blocks the two must have a biome in common, and neither may
  have one that the other lacks. Overworld chunks get 3 to 17% smaller, 11% over five worlds, and all that a joining player
  is sent 6 to 7%, for the same processor time. Chunks of the Nether, which has a roof, and of the End stay as they were.
- **Java players join in fewer trips** (`quick_join = true` under `[java]`; [`src/java/conn/ahead.rs`](../src/java/conn/ahead.rs)).
  Vanilla's server says a few words, waits for "understood" and goes on, five times before the first land (seven with
  accounts checked by Mojang), and each time a player far away waits for a trip there and back. A client reads one packet after the other,
  and what comes before it is ready it keeps in a queue. So everything that does not depend on an answer goes out at once: the
  end of the login, the registries, the end of the configuration, and as soon as the client's settings are here (or known from
  an earlier visit since the start) the world. The answers are heard as they come, and checked as ever. What has to wait
  still does: encryption, resource packs, the code of conduct, the companion mod, a pause menu in the player's language, and what the
  game answers from its network thread before it can speak in the world. Who joins over a line with a quarter of
  a second there and back, for the first time or again, sees the first land after 1.1 seconds instead of 1.9, all near land after 1.8 instead of 2.8 and the
  whole view of 16 chunks after 5.2 instead of 6.0; at home (30 ms) it is a tenth of a second, over 4 Mbit a third. The same
  bytes are sent, and other news comes as quickly meanwhile
  ([`tools/link_bench.py`](../tools/link_bench.py)). A program in between that cannot take this is noticed when
  its connection ends too early, and its address is asked step by step from then on; players of older versions always are. The packets are vanilla's,
  the same ones either way: [`tools/quick_join_bot.py`](../tools/quick_join_bot.py) holds the two ways against each other.
- **Bedrock players too** (`quick_join = true` under `[bedrock]`; [`src/bedrock/conn/ahead.rs`](../src/bedrock/conn/ahead.rs)).
  Mojang's server starts the game, waits until the client asks for land, and only then sends some. Flint sends the
  land right behind the start of the game, as far as the player's game asked to see the last time (at first 5 chunks, which every
  device shows); Geyser has always done it so with real games. The recipes, 70 kB, wait until the land around the player
  is out. The steps before (login, resource packs) go on one by one. Setting up the connection takes a trip less as
  well: Flint begins the encryption itself, as Mojang's games do when they join each other, and its first
  32 packets go out at once (Chrome's number for QUIC) instead of 10. Who comes back sees the first land after 4.0
  seconds instead of 5.1 over a line with a quarter of a second there and back, after 1.6 instead of 2.0 on a mobile
  one, 0.67 instead of 0.82 at home (30 ms), 1.1 instead of 1.4 over 4 Mbit; about 2.6 seconds of the first
  are the steps that the game itself takes one by one until it says its first word. What the line to a player carried
  is kept for a day, by address and in memory only ([`nethernet/lines.rs`](../src/bedrock/nethernet/lines.rs)): whoever
  comes back is sent half of what the line held then in the first round trip that has land in it, instead of finding out again by doubling
  (Careful Resume, RFC 9959), and a line that has become slower since is noticed within that trip. The offer to join may
  follow over the connection on which the game asked for the server's details. With both, over the line with a quarter of a
  second, who comes back has the land around them after 3.7 seconds instead of 4.8 and the view of 16 chunks after
  4.6 instead of 5.6. An address whose
  connection ends before the player is in the world is asked step by step from then on. The packets are the same ones
  either way, byte by byte ([`quick_join_bedrock.sh`](../.github/scripts/quick_join_bedrock.sh)).
- **Land a Bedrock player already has is only named** (`client_cache = true` under `[bedrock]`, off by
  default until somebody has seen it on a real device; `bedrock/parts.rs`, `bedrock/conn/keep.rs`). Bedrock
  games, but for the Switch's, keep the sub-chunks and biomes they were sent on the device, each under the hash
  of its bytes (XXH64), also after they have left. Flint then sends a chunk as the hashes of its parts, the game answers which it lacks, and only
  those are sent. On natural land with a view of 8 chunks, a player who comes back is sent 183 kB instead of
  1,455, with a view of 16 chunks 304 kB instead of 5,354, also after a restart of the server. The first visit costs 4 to 8% more
  (and about 1 ms of processor time a chunk). Until its parts are there the client counts as not having the chunk: it is
  told of nothing that happens in it, and if the chunk changed meanwhile it is sent whole. So is all
  land to a client that says it keeps land and never answers. The log says who `keeps land` in the
  line about what a player plays on. Measured with `bedrock_diff visits`.
- **Chunks are compressed once.** Chunk packets differ only in their X/Z header. Flint
  compresses the shared part a single time, then puts each header in front as an
  uncompressed deflate block. For Java it computes the zlib checksum by combining the two
  halves. Sending a chunk to a player costs a memory copy, not a compression pass.
- **Chunks are laid out to compress well.** Each block of a section is a number into the
  section's palette. Vanilla packs these numbers as tightly as it can, 5 or 6 bits for a busy
  section, so the same row of blocks gives other bytes at every offset and deflate finds little
  to repeat. Both games read wider numbers just as well, so Flint sends whole bytes there (and
  4 bits for 3): the packet is longer before compression and up to a fifth smaller after it. A chunk
  is also compressed one level harder than other packets, since that happens once for everybody.
- **Chunks have a compressor of their own** (`src/net/pack.rs`). zlib takes the longest repeat it
  finds at each place. Weighing all the ways to write a chunk against each other makes it 6%
  shorter for Java and 4% for Bedrock, but the compressors that do so take ten times as long. Flint's
  takes about twice as long as zlib: it prices every way by the code that suited the chunk before,
  so it goes over the data once and not several times. Land that keeps changing is left to zlib:
  where water still runs or leaves fall, a chunk is packed again after each change, often for one
  or two players. The clients read both the same.
- **Block changes are packed once, in the best order.** Redstone, water and `/fill` change many
  blocks of a chunk section in one tick, and Java gets them as one packet. The client sets the blocks
  one after the other, and vanilla sends them in the chance order of its hash set, so any order will do.
  Flint sorts them by state and then by place, which makes neighbours look alike, and packs them with
  the chunks' compressor. The first connection does so, the others copy the bytes
  (`src/java/sections.rs`). With 12,400 repeaters passing signals on, a packet has 135 bytes; vanilla's
  has 186.
  Bedrock is told of every block by a packet of its own, and shows nothing before it has read all
  packets of the tick. When 64 blocks or more change in a tick, those packets are sorted by the
  kind of block, then by height and row, so that most differ from the one before in a single byte, and
  they are packed once for all players who have the same of those chunks (`src/bedrock/blocks.rs`). Beside the
  same repeaters a Bedrock player gets 208 KB a second instead of 274. Fewer blocks, such as the two
  halves of a door, go out in the order they changed.
- **Mob movement is encoded once.** All mob updates of a tick are one shared message. The first
  connection of each edition that needs it writes the packets, and every other one copies the
  ranges its player sees. Clients that are slowed down (far mobs, weak devices) take theirs
  from the same bytes. On Bedrock, where everything is compressed, mobs are grouped by the
  64 by 64 block place they stand in: a place with enough to say is compressed once, into deflate
  blocks that can stand anywhere in a stream, and that piece goes into the batch of every player
  watching, also when the players see different mobs around it. With 20 Bedrock players
  among 200 mobs the connections cost about a quarter of what they did before.
- **Bedrock hears of far mobs half as often, and only what is new.** On natural land most of what a
  Bedrock player receives besides chunks is where mobs are, and that hardly gets smaller by
  compression. So Flint says it the way Mojang's own Bedrock server does (measured with
  `tools/bedrock_diff`, steps `motions` and `paces`). A move names only the coordinates and angles that changed. How
  fast a mob goes is not said at all: the client is told where it is, and in how many ticks to take
  it there. And the farther away a mob is, the less often its place is told. Mojang's server does so every
  (blocks away / 11) ticks, up to 6. Flint does so every 3 ticks as vanilla has it, and every 6 from
  66 blocks on. What those far away are told is the same for all of them, so it is still encoded and
  compressed once (`src/game/mob/far.rs`), and whoever comes closer is told what they lack. Standing on
  natural land, a Bedrock player gets 3.9 KB a second instead of 6.5; in a crowd of 200 mobs, 22 instead
  of 36. The processor has as much to do as before. The script `herd` checks that a player among a
  herd and one 80 blocks away have every cow in the same place.
- **Bedrock is not told what nobody can hear, and of far items less often.** A Bedrock client knows
  from its own files how far each sound carries, so Flint sent it the sounds of mobs in every chunk it
  had. A cow's step ends 16 blocks away, so everyday sounds of mobs now go only to players up to 32
  blocks away, and those of ghasts, wardens, phantoms and other loud ones as far as Mojang's sound list
  says, and 12 blocks more. Rare sounds and those of plugins' mobs go to everyone as before.
  `tools/bedrock_sound_reach.py` holds the distances (`src/bedrock/sounds.rs`) to that list. Items,
  orbs, falling blocks and lit TNT are told of every tick up to 22 blocks away, then every 2, 3 and,
  from 66 blocks on, 6 ticks, close to Mojang's own rule. What came to rest is named until everybody
  had a turn (`src/game/sim/light_tracker.rs`). Standing on natural land with a stream in view, a
  Bedrock player gets 2.7 KB a second instead of 5.0. The script `afar` checks both.
- **Leaving and touching the ground costs a third.** Vanilla sends Java players an absolute position
  (44 bytes) of whoever does. The game does the same with a relative move (14 bytes), so it gets that,
  and the last bits of the place (1/8192 block, half a degree) once they have stood still for 1.5
  seconds. 50 players who run and jump: 17% fewer bytes besides chunks (`Owed` in `game/mob/track.rs`).
- **A step back over a chunk border costs nothing.** Vanilla has a Java client drop a chunk as soon as
  it is out of view, and sends it all again when the player steps back, as somebody does all day who
  works around one place. The client has room for two more rows of chunks on each side than it is
  sent. Flint lets it keep them (`src/java/conn/held.rs`): it draws none of them, hears of the blocks
  that change in there like in every other chunk, and needs nothing when they come back into view.
  20 players who go about within 24 blocks of one place for 90 seconds get 113 MB, with all they are
  sent on joining; it was 172, and is 254 to 268 with vanilla. Light can reach a chunk at the edge
  of what a client has from land it does not have. Vanilla sends such a chunk's light every time it
  changes. A client draws a chunk once it has all those around it, so Flint sends the light once, at
  that moment, and only of the sections in which it has changed since the client got it
  (`src/world/relight.rs`): one or two of 26, mostly where water and lava begin to run in new land.
- **How fast a mob goes is said when it matters.** Vanilla sends the motion of a mob with nearly every
  move, about a seventh of what a Java player in the middle of living land gets besides chunks. The
  game does not move mobs by it. It needs it for the bubbles and drops of who comes into water or
  drowns, the dust of who sprints, who glides, who is mounted, and to draw some kinds: squids,
  dolphins, bees, guardians, rabbits, dragons and a few more. Flint tells it in those cases
  (`src/game/mob/felt.rs`), with the last motion the moment one of them begins, so the game always finds the
  motion that vanilla would have told. Half of these packets are left:
  everything but chunks went from 31.7 to 28.2 MB with 50 players walking over flat land for 25 seconds,
  and from 16.9 to 15.7 MB with 20 around one place in natural land for 90. Older versions of the Java
  game are told every motion, Bedrock none.
- **Path finding remembers the ground.** What a spot is to a walking mob follows from up to 26
  blocks (its own, the one below, and whatever burns, hurts or is wet around it). Each chunk
  keeps the answers, a byte a spot, in slabs of 16 x 8 x 16 blocks made where some mob first
  looks for a way, so the next search, by any mob, reads one byte instead. A block that becomes
  something else to walk on wipes the 27 spots around it, and chunks no search has come to for a
  minute drop theirs. The searches themselves work in room the thread keeps from one to the
  next. In a crowd of 200 to 400 mobs that all look for ways, path finding takes about half the
  time it did, and every way is the same as before, node by node.
- **Data packs are read once, into numbers.** A function's commands are parsed when the packs
  load, and what they name is looked up then: score holders are UUIDs or names compared as one
  value, entity types and blocks are numbers, a predicate is a tree ready to be asked. Each world
  knows at all times which entities have which tag and which type, so `@e[tag=boss]` looks at
  the bosses, not at every entity. Loot tables are made ready the same way when they are first
  rolled ([`src/game/loot/ready.rs`](../src/game/loot/ready.rs)); before, every broken block and
  every block of an explosion went through the file's text again. `tools/parity/command_speed.py`
  runs functions of thousands of commands of 26 kinds on a warmed-up vanilla server and on Flint:
  nearly all kinds take less time than on vanilla (`@e[tag=x,limit=1]` a twentieth, scores and
  storage a third to half, searches by score, team or distance and items put in chests half).
- **Maps remember the land.** A map in the hand draws an eighth of its columns or so anew in every
  tick, and at the largest scale each dot stands for 256 columns of blocks. What a column shows
  (colour, height, depth of water) is kept for each chunk, 6 bytes a column, until a block of
  the chunk changes, so most dots are a look into a table. A map also never waits for land that has
  to be read or made first: such dots are drawn when it is there. A player with a map costs 0.02
  to 0.04 ms a tick, on vanilla 0.3 to 1 ([`src/game/map/land.rs`](../src/game/map/land.rs)).
- **`/reload` reads what changed.** The game stands still while data packs are read again, on
  vanilla as on Flint, so whoever works on a pack waits for it all day. Flint knows each file by a
  hash of its bytes (of a zipped one, as it lies in the zip). If only functions changed, only those
  are parsed again; if a tag, loot table or the like did, all that may name it is read again, on
  every core, and the recipes only if one of them or a tag they name changed. A pack of
  9,500 files took 700 ms to reload before; now it takes 20 ms with a changed function and 180 ms
  with a changed tag on four cores (vanilla: 2 to 4 seconds)
  ([`src/game/sim/commands/packdata.rs`](../src/game/sim/commands/packdata.rs)).
- **Blocks that change are lit together.** A block that changes is put on a list
  ([`src/world/due.rs`](../src/world/due.rs)), and all of them are lit in one pass, every fifth
  tick or as soon as somebody asks for light near one of them, so nobody ever sees old light
  (a chunk on its way to a player is one who asks). Clients work out light themselves, so beside a
  machine often nobody does, and five ticks of it cost one pass. Light goes from the brightest place down, so
  each place gets it once however many lamps there are, and what is back as it was needs
  nothing. A roof of 1,024 blocks is lit in a fourteenth of the time it took block by block, a
  floor of 256 lamps in a sixteenth, flowing water in a half to a fifth, and new land, whose
  chunks only trade light where one side of a border is darker, in a third (`cargo test --release
  how_long_light_takes -- --ignored --nocapture`).
- **Blocks on their way are numbers.** For vanilla each block a piston moves is a block entity with
  shapes and saved data of its own. Flint keeps its state and how far it has got
  ([`src/world/movers.rs`](../src/world/movers.rs)); its boxes are worked out when something comes
  near, and what a save says of it is written down when somebody looks (`Compound::later`). With the
  light above, 517 pistons that push rows of ten slime blocks back and forth, with ten players
  around, went from 13.6 to 8.7 ms a tick, and their slowest tick from 70 to 32 ms.
- **Light moves 256 blocks at a time.** The usual way to spread light is a queue: take a block,
  look at its six neighbours, put those that get brighter into the queue. Flint
  ([`src/world/flood.rs`](../src/world/flood.rs)) keeps the levels of a layer of 16 by 16 blocks as
  four sets of 256 bits, one for each bit of a level, and what stops light as a set as well. All
  blocks of one level give their light to a neighbour at once: the set is shifted by a block, what
  stops light or is bright enough already is taken away, and what is left has the next level.
  Taking light away works the same way. Slabs, stairs and snow, which let light through some of
  their faces only, are looked at one by one, and so is a layer that light only touches in a few
  places. Changes in chunks near each other are lit in one go. Blinking copper bulbs all over a
  field cost a quarter of what they did with a queue, rows of slime blocks that pistons push and
  a new chunk's light three quarters.
- **Busy containers take turns.** What furnaces, hoppers and chests hold is written into the
  world's copy, the one that is saved, only now and then. Each has its own moment within ten
  seconds, so thousands of them never make one tick long: with 9,000 working furnaces the slowest
  tick takes 8 ms, where it took 34 when all were written together.
- **Machines at rest cost nothing.** Vanilla asks every hopper, furnace and brewing stand each
  tick whether it has something to do. In Flint one that has nothing to do goes to sleep, and
  whatever changes looks for the sleepers beside it: a block, the contents of a chest, an item or
  a cart that comes to lie over a hopper (`src/game/sim/tickers.rs`). One that waits after moving
  an item sleeps until the wait is over. A storage hall with full chests takes a twentieth of
  vanilla's time, and every hopper still moves its item in the same tick as vanilla's
  (`tools/parity/sleep_fuzz.py`). Redstone asks for the same
  blocks again and again, so the game keeps the ones it has just read and asks the world only
  which have changed since (`src/world/recent.rs`): one plain read, no lock.
  `tools/parity/machine_speed.py` times the same machines on several servers.
- **Redstone dust that knows its neighbours.** In vanilla a wire whose power changes tells 42
  blocks, and each wire among them asks some 40 blocks for its power. A square of 8 by 8 wires that
  goes on comes to more than 200 changes that way, most of them undone again. In Flint a wire
  that has changed once remembers who can give it power and who of the 42 does anything when told
  (`src/game/sim/dust.rs`), until something is built there. The changes still run in vanilla's
  order, wire by wire, so repeaters and pistons hear of them in the same order and find the same
  power. Where nobody but dust listens, that order cannot be seen, and a field that takes long
  is worked out in one go, from the strongest wire down. Fields of dust take about a sixtieth of
  vanilla's time, lines a thirtieth, dust with lamps and repeaters all along it an eighth. Tests
  hold it to the plain way in random piles, and `FAMILY=dust tools/parity/block_fuzz.py` to vanilla.
- **Repeaters that know who listens.** In vanilla a repeater that goes on or off asks twelve blocks
  whether that means anything to them, and the next one in the row looks at the ground and to both
  sides. Flint keeps the answers as sixteen bits for each repeater, comparator and observer
  (`src/game/sim/ties.rs`) until something is built within two blocks, and only tells those who
  do anything. Blocks that wait for their turn (`src/world/ticks.rs`) stand in rows, one for each
  tick and priority, to which new ones only join at the end; vanilla sorts each into a tree. Rows
  of repeaters take 0.6 times what they did. Checked like dust, with `FAMILY=diodes`.
- **Blasts, flowing water and stuck arrows.** A blast sends 1,352 rays through the blocks around it.
  Flint keeps what each block does to a ray in one small cube around the blast, so a block is looked
  up once and a step of a ray costs a few additions (`src/game/sim/explosion.rs`). Flowing water looks
  for the nearest drop a whole ring of blocks at a time, kept as the bits of one number, where vanilla
  tries every way there is (`slope_by_sets` in `src/game/sim/fluids.rs`). An arrow that sticks in a block
  only grows older until something beside it changes (`arrow_waits` in `src/game/sim/projectile.rs`).
  Tests hold all three to vanilla's own way of doing it, on random worlds.
- **A pile of sand is told in one go.** When thousands of blocks start to fall in a tick, what a
  player is told of each is made once for everyone who sees it, the blocks that went are one list, and
  so are those that land. Who sees which item or falling block is a sorted list, gone through side by
  side with the entities. 5,000 blocks of sand before 10 players: the slowest tick went from 52 to 29 ms.
- **Functions run in vanilla's order without vanilla's queue.** Vanilla puts every command into a
  queue and takes it out again. Flint keeps the same queue
  ([`chain.rs`](../src/game/sim/commands/chain.rs)) for what has to wait, and runs what would be
  taken out next right away: the next line, and the function it calls, 16 deep. When something
  comes in between (several entities, a tag of functions, an advancement's reward), each function
  puts the rest of itself into the queue. `tools/parity/function_fuzz.py` makes data packs of
  random functions that call each other in every way and compares what is left behind, step by
  step, with a vanilla server. `tools/parity/edges.py` asks both servers for the extremes: numbers
  without an end in every place that takes one, functions of 20,000 parts, data wrapped into itself.
- **What a data pack asks every tick is asked once, and only for what it needs.** Packs that do
  something every tick mostly find out that there is nothing to do: line after line begins with
  the same `execute as @a at @s if score ...`. When a function is loaded, Flint notes which
  lines begin alike and what each command can change. What a beginning came to is kept for the
  lines below until something it depends on changes, and where nobody is left, all lines that
  share it are passed over in one step ([`share.rs`](../src/game/sim/commands/share.rs)). Sums
  with scores and lines that only run if a score is right are the bulk of most packs, so they
  have a way of their own through the code that copies nothing
  ([`quick.rs`](../src/game/sim/commands/quick.rs)). A look
  at an entity's or a block's data (`if data`, `@e[nbt={...}]`, `if items`) works out the fields
  it names instead of the whole save file entry, `/data` compares without copying, predicates
  become checks when the packs load, and whether a place is loaded is remembered until players
  or forced chunks move. With five popular packs, one player and nothing going on, a tick takes
  4.7 instead of 27.1 ms, 3.4 instead of 5.9, 2.4 instead of 4.9, 1.7 instead of 3.9 and 1.2
  instead of 1.3; the vanilla server takes 26.3, 6.1, 6.2, 7.5 and 2.6. Test builds work
  the looks out the long way as well and compare. A selector starts from the shortest list there
  is: those with the tag, of the kind, near the place or with the score it asks for, and it passes
  over dimensions where nobody is. A score's made-up holder (`#timer`) could be a player's name
  too, so names are found by an index: with 200 players online that takes 0.05 µs, not 0.75. Advancements that only ask for the player's other advancements
  are looked at when one of those changed, not every tick. The words of an answer or an error are
  put together only if there is somebody to hear them.
- **Data is shared until somebody changes it.** Items, command storage, texts and saved entities
  are trees of named values, and copying them was a quarter of the work of packs whose items
  carry much data. A copy now shares its branches with the original; the first change gives the
  changed branch entries of its own and leaves the rest shared ([`nbt.rs`](../src/nbt.rs)). Two
  copies nobody touched are known to be equal without looking inside. A tree with very many
  names in one place (a pack may keep a dictionary of 170,000) gets an index once it is asked by
  name, so filling it takes 0.02 seconds; small ones are searched without, which is quicker.
- **The commands of data packs are read once and kept once.** The lines of a pack are made of the
  same parts over and over. A part that was read before (`as @a[tag=x]`, `run return 0`) is
  kept once and shared by every line that has it, so a pack with 165,000 commands takes 80 MB
  instead of 800 ([`dispatch.rs`](../src/command/dispatch.rs), `Pool`). A function macro gets its commands from
  values that are only known when it runs. The line reader follows the only path that can match without
  copies, plain data is read at a look and only text that is wrong goes through the full
  grammar (which is what finds the words for the error), lines whose values stayed the same are taken
  over, and a macro that is asked for the same values again and again gets room for up
  to 256 of them, where vanilla keeps 8
  ([`made.rs`](../src/game/sim/commands/made.rs)).
- **Compression state belongs to the server, not to a player or a thread.** zlib state takes
  hundreds of KB, and so do the buffers for a chunk's light and biomes and for a path search. Who
  needs one borrows it for a single call, so there are only as many as are in use at the same
  time, and one that nobody has needed for ten seconds goes
  ([`src/memory/kept.rs`](../src/memory/kept.rs)). Tables that grew with a crowd shrink again when it
  has left, and region files nobody reads are closed after a minute.
- **The game loop sleeps when nothing happens.** It wakes on events, and runs at 20 Hz only
  while someone is moving. Movement is batched into one shared message per tick, and each
  connection sends everything queued in a single system call.
- **NetherNet shares RakNet's socket and threads.** Bedrock's WebRTC transport runs on the
  same UDP socket as RakNet: ICE checks are routed to their connection by ICE username, then
  by address, and each connection's WebRTC state (str0m, sans-IO) lives in the task that
  already runs that player, so there are no extra threads or sockets per player. Flint is an
  ICE-lite peer with one DTLS certificate per run. Game traffic is encrypted only by DTLS
  (AES-GCM, hardware accelerated), not also by Minecraft's byte-at-a-time AES-CFB8, so online
  mode costs Bedrock players far less on NetherNet than on RakNet.
- **Lost packets do not slow Bedrock down.** NetherNet runs over SCTP, whose usual sender halves
  its speed at every lost packet: on Wi-Fi that loses 1% it gets a few percent of the line.
  Flint's copy of the library ([`vendor/sctp-proto`](../vendor/sctp-proto/FLINT.md)) measures what
  the line carries and sends that, evenly paced, and finds lost packets by time.
- **A lone lost packet holds nobody up for seconds.** What is lost in a stream of packets is noticed by the ones after it.
  A login is a conversation of single small packets, and in a quiet place a game is too: there only a timer notices, and each
  time the same packet is lost again, the usual timer waits twice as long. So while a Bedrock player joins, small
  messages go out again after 15, 90 and 250 ms until an answer comes, at most 24 kB in all
  ([`nethernet/again.rs`](../src/bedrock/nethernet/again.rs)); DTLS throws away what it has seen already. The encryption
  handshake is repeated after a quarter of a second instead of a whole one, and where little is under way the first six
  waits are equally long. For Java players Flint asks Linux for the same (`TCP_THIN_LINEAR_TIMEOUTS`, made for games).
  Of 160 joins on a mobile line that loses 2%, the slowest tenth sees the first land after 1.9 seconds instead of 2.5, the slowest twentieth
  after 2.4 instead of 3.4; a good line carries 0.4% more.
- **The world keeps one time.** In vanilla every mob tells of its moves every third tick, counted from
  when it came into the world, so with a few mobs around a player each of the 20 ticks a second has a
  message, and on Bedrock the wrapping of a message weighs more than what a quiet place has to say.
  Here all mobs speak up in the same ticks, players in every second one, and what no Bedrock client
  shows (the air a dolphin has left) waits for them. The ticks between often send nothing: a Bedrock
  player on natural land gets about 11 messages a second, not 20, and a fifth fewer bytes
  ([`mob/track.rs`](../src/game/mob/track.rs)).
- **Each player gets what their device and connection can take.** See
  [device-aware tuning](#device-aware-tuning): chunks go out only as fast as a client takes
  them in, so nothing piles up in memory or on the wire for a slow one, and weak or lagging
  clients get a shorter view and fewer far-away movement packets instead of a backlog.
- **Small binary, small heap.** It uses mimalloc, fat LTO and `panic=abort`, with no
  garbage collector and no JIT warm-up.

## What works

- Both editions in one world, seeing each other, each other's block changes and chat.
- Java: status ping, online and offline login, the configuration phase with vanilla registries and
  tags, chunk streaming and unloading, movement, other players (tab list, spawning,
  movement, arm swing), chat, commands with tab completion, block breaking and placing.
- Older Java versions ([how it looks to their players](older-java.md)): the server writes and
  reads today's packets only, and `src/java/older` turns each one for a client on an older
  version: numbers of blocks, items, mobs, sounds and particles, what later versions added as its
  closest relative, and packets whose form changed. Login, encryption, signed chat and live updates
  work as on the newest version. A connection on the newest version pays one check for a missing
  translator per packet. Checked by reading a tour of the whole game (67,000 packets) with the
  decoders of each old game itself, and by the real games playing with mouse and keys
  (`tools/older`, `tools/java_client`).
- Bedrock: both transports. NetherNet (WebRTC), the only one Bedrock 1.26.60 and newer use:
  the HTTP join endpoint on the game port, LAN discovery on UDP 7551 with LAN signaling,
  identity assertions in both directions, and NetherNet's message framing. RakNet for
  older clients (server-list ping, reliability, ordering, splitting, ACK/NACK, resends).
  Then online and offline login, resource-pack handshake, StartGame, item registry, chunk
  streaming, movement, chat, commands, block breaking (server-authoritative) and placing,
  other players (player list with skins, spawning, movement, arm swing).
- Bedrock touch screens (phones and tablets): a tap hits, and everything else (riding a
  boat, a minecart or a cushion, opening a chest boat or cart, leashing, saddling, milking,
  shearing, feeding, taming, sitting a pet down, trading, dressing an armour stand) goes
  through the interact button the game shows while the player points at something, which
  appears only when the server names it. Flint names it the way Mojang's server does, with
  the same texts, and updates it as the player changes what they hold (sim/touch.rs; the
  `touch` script of `tools/bedrock_diff` checks 16 cases against Mojang's server).
- Skins across editions: Bedrock players see Java players' skins and capes, and Java
  players see Bedrock players' skins, which are flattened to the standard model where
  needed and signed once through MineSkin ([Skins across editions](skins.md)).
- Bedrock split screen: a console's extra players (up to three more) join on the first
  player's connection and each is a full player with their own inventory, chunks and game
  events. See [Split screen](#split-screen).
- Block states are translated between editions (37,840 Java states mapped to Bedrock).
- Real worlds: Flint opens Java worlds saved by vanilla 26.4.1 (Anvil region files, with
  per-block biomes, light and block entities) and saves changes back in the same format,
  every 5 minutes and on shutdown. It holds vanilla's `session.lock`, so two servers never
  write one world.
- Backups of the running world: `/backup now` takes one while everybody plays on, and
  `/backup restore` goes back to one with nobody disconnected ([Backups](backups.md)).
- A history of who changed what, off by default: `/rollback` takes back what one player did, or what
  was done in one area, and leaves the rest alone ([History and rollbacks](rollbacks.md)).
- Replays and spectating: `/replay` records the game and plays it back inside the game, and
  `/watch` looks through a player's eyes live, for both editions ([Replays](replays.md)).
- Live updates: `upgrade` hands the running server to a new version while Java and Bedrock players
  stay connected ([Live updates](live-updates.md)).
- A world outlives a crash, a power cut and a full disk: whatever happens while Flint saves, each
  file has what it had before or what it was to have, never half of either. Small files are made
  beside the old ones and take their places once they are on the disk (`src/files.rs`; a thread
  waits for the disk, the game does not). That thread also puts together and packs what is large,
  players, scores, data packs' storages, statistics and advancements, from a copy that shares its
  memory with the game's own: with 40 players and a data pack that keeps 170,000 names, an
  autosave holds the game for some 10 ms instead of 330. A chunk goes beside its older self in the region file,
  whose header names the new one once it is on the disk (`src/world/region.rs`). Players, mobs,
  chunks, scores and plugins' data are saved together, so what went from a chest to a player is in
  one of them. A player's file or `level.dat` that cannot be read is kept under another name, and
  the one before it is used. `tools/crash` tests this: it kills the server at random moments and at
  chosen system calls, fills its disk, and cuts its power (a file system that is shut down at once).
- Worlds of older versions: a world saved by 1.18 or later is upgraded as vanilla does it
  (`src/world/datafix`). The files go to their new places and the small ones are upgraded at the
  first start; chunks and mobs when they are read. `level.dat` is written last, so an upgrade
  that was stopped halfway goes on at the next start. Worlds with chunks older than 1.18 are not
  opened, with a message that says how Minecraft's own server brings them up to date. Make a copy
  of a world first, as with vanilla: older versions can't open it afterwards. Checked with vanilla's own
  code on more than 20,000 records, and with whole worlds made by nine old servers
  (`tools/parity/old_worlds.py`). Structure files of data packs may be older, from 1.14 on
  (`src/world/datafix/early.rs`).
- Worlds of Paper and Spigot (`src/world/datafix/elsewhere.rs`): Paper since 26.1 keeps the seed, the game rules,
  the weather and the time with the files of the overworld, and older ones and Spigot make worlds of their own of the
  Nether and the End (`world_nether`, `world_the_end`). At the first start all of it goes where vanilla has it.
  What the world already has of its own is never replaced, and a warning says what was left where it is. Tried with
  worlds made by Paper 26.4.1, 26.1.2 and 1.21.11, the first of them back to Paper and here again.
  New land next to old land rises and falls to meet it, takes over its biomes at the rim, has no
  cave openings cut right into it, and structures that began in old land go on as they were begun
  (vanilla's terrain blending, `src/world/worldgen/blend.rs` and `src/world/past.rs`), checked with
  `tools/parity/seam.py`.
- Online mode (on by default, like vanilla): Java players are checked with Mojang's session
  server (real UUIDs and skins) and their connection is encrypted with AES-CFB8, keyed by
  the X25519 and HKDF-SHA256 key exchange that 26.4 brought in (a key and IV for each
  direction, and an HMAC that proves both sides saw the same exchange). Bedrock
  players are checked against Xbox Live (the multiplayer token signed by Minecraft's
  authorization service), and their connection is encrypted with AES-256 after a P-384 key exchange, with a checksum on
  every batch.
- World generation: new worlds get vanilla's terrain, biomes, caves and structures from the
  seed (or superflat with `level_type = "flat"`), generated on background threads.
  Chunks nearest to a player are made first, and work on chunks every player has moved away
  from is called off about once a second (`world::view`, `Pipeline::tidy`). Chunks that
  features already wrote into are kept half-made, so the terrain is the same whether or not
  someone turned back. They are saved half-made too, as in vanilla, and gone on with after a restart.
  The animals of new land and the mobs of structures get their looks and gear when they join the game,
  thrown with vanilla's dice for that chunk (`Rng::land`), so the same seed has the same black cat.
- Safe places to appear at where plugins shape the land
  ([`src/world/safe_spawn.rs`](../src/world/safe_spawn.rs)). Vanilla puts players on top of whatever
  stands in a column near the world spawn, trees too. As soon as a plugin has a hand in how the land
  looks, new players and those reborn without a bed appear on the ground instead: under the open sky
  if possible, else below the trees, dry, away from fire and lava, and where one can walk away from
  without a fall that hurts. If nothing around the spawn will do, the nearest place within 64 blocks
  is taken. New worlds choose their spawn the same way, and a spawn that an older world has on top of
  a grown tree is brought down at the start. With `respawn_radius` 0 it stays the spawn block itself.
  Worlds without such plugins are as in vanilla.
- The game never stands still for a chunk
  ([`src/game/sim/land.rs`](../src/game/sim/land.rs),
  [`src/world/ready.rs`](../src/world/ready.rs)). Vanilla's server thread waits when something
  needs land that is not there yet: after `/tp` to far away, for the far side of a new nether
  portal, for the exit of an end gateway, for a respawn. Flint lets only whoever needs the land
  wait. A player in such a place stands still, what their client says meanwhile is done in
  order once the land is there, and everyone else goes on. Joining and respawning players
  appear when their place around the world spawn has been found. Mobs, items and shots at a
  portal go through when the far side is there. Entities, blocks and block entities tick only
  in chunks whose neighbours are there, as in vanilla, so nothing runs into the end of the
  land; the land around each player is made as far as the simulation distance, also for clients
  that see less far. Commands, functions and command blocks still wait for a chunk they need
  (`/spreadplayers` to new land), because what comes after them counts on it. Measured with a
  scripted player in a new world (`/tp`, portals, gateways, deaths, a second player joining,
  things flying off): 14 places used to stop the game, for up to 0.5 seconds each; now only
  `/spreadplayers` does.
- Superflat worlds generate what vanilla's flat generator does: the default preset gets
  villages and strongholds, custom layers without `structure_overrides` get every structure
  set, and generator-settings can turn on lakes and the biome's features. Stronghold rings
  use seed 0 and the fixed biome's search, as in vanilla, so `/locate` and eyes of ender agree
  with a vanilla flat world of the same seed. Such chunks go through the generation
  pipeline; chunks with nothing to add still share one copy-on-write template chunk.
  `generate_structures` is saved as set, so a flat world's Nether and End get fortresses,
  bastions and End cities like vanilla. Layers that do not block motion (torches, carpets)
  are placed by a fill feature after decoration, as in vanilla. Compared with vanilla flat
  worlds of seed 12345 (ignored test `superflat_matches_vanilla`): the village and stronghold
  areas match except for tick effects and post-processing (grass spread, crop ages, bar and
  ladder connections). Test servers on flat worlds set `generate_structures = false` so bots
  do not meet villagers, iron golems or fortresses.
- The Nether and the End are real dimensions: nether portals (lit, linked and built like
  vanilla's), the End with its exit portal, end gateways, beds and respawn anchors, and the
  ender dragon fight (crystals, the boss bar, the egg, gateways and summoning the dragon
  again with four crystals).
- Everything travels: mobs, boats, minecarts, dropped items, falling sand, lit TNT, arrows
  and ender pearls go through nether portals, end portals and end gateways, whoever rides
  them comes along, and what comes out keeps the chunks around the far portal running for 15
  seconds. In another dimension it is a new entity with the old one's UUID and data, as in
  vanilla; a level nobody is in, with nothing keeping its chunks going, puts its mobs back
  into their chunks and stops. A pearl loads the chunks it flies through, finds its thrower
  in any dimension and is saved with them. Java clients keep their speed and view on the way
  (the teleport packet's relative parts), also with `/tp ~ ~ ~`, mounting and chorus fruit.
  Checked against vanilla 26.4.1 tick for tick with 20 kinds of entity
  (tools/parity/entities/travel_end.txt and travel_nether.txt: positions, speeds, angles,
  cooldowns) and with a riding client (tools/travel_bot.py, which passes on both; Bedrock:
  tools/bedrock_tests/btravel.js).
- Dropped items, experience orbs, falling blocks and lit TNT are saved with their chunk like
  every other entity, with all the data vanilla keeps (tags, names, outline, custom data, the
  one player an item is for, who threw it, who lit the TNT, what is in a falling chest). Away
  from players and chunk tickets they stand still: nothing despawns or burns down there. The
  same data answers `/data get entity`, in the order of vanilla's hash maps, so the text is
  the same letter for letter (tools/parity/entity_saves.py compares both servers before and
  after a restart). Reads and writes run on a thread of their own; each read has a number, so
  a chunk left and wanted again before the disk caught up gets the newest answer.
- Those four can ride and be ridden like any other entity: on each other, on mobs, vehicles
  and players, and with mobs and players on them (`/ride`, `/summon` with `Passengers`),
  saved as one stack. They keep how far they fell: water and lava, ladders, cobwebs and
  honey change it as for a mob, a rider is hurt by the fall of what it sits on, and sculk
  hears them land. All four move by one piece of code (src/game/sim/item_motion.rs), with
  the blocks they are in and stand on (src/game/sim/stacks.rs has the stacks). While a run
  of them ticks, the chunks they are in are kept at hand, so reading a block takes no search
  for its chunk: 5,000 falling blocks take 11.5 ms a tick instead of 17, resting items 11
  instead of 17.5.
- When a mount goes away (a boat broken, a mob dead, a landed falling block), its riders are
  set down as in vanilla: at the height of the mount, at the nearest place where they fit.
  The same search (src/game/mob/free_spot.rs) finds the spot for whoever leaves a portal and
  for new experience orbs, and for mobs whose size changes (`Mob::refit`): a baby that comes
  of age, a frog from a tadpole, a puffer that swells or a mob with another `scale` moves
  out of the walls it would otherwise stand in, and an egg's chick hatches only where it
  has room. Passengers of a boat stay dry up to its
  rim until it goes under.
- What blocks do to whoever passes through them is one piece of code for players, mobs,
  vehicles, items, orbs, falling blocks, TNT and everything shot or thrown (src/game/mob/way.rs, a port
  of `Entity.checkInsideBlocks`). It follows each move of the tick axis by axis and block by
  block, so nothing is too fast for a sheet of fire or a tripwire, and it keeps the order: an
  item flung through fire and then powder snow is cold again and has melted the snow, one
  flung through snow and then fire burns and the snow stays. Fire, lava, water, cauldrons,
  cobwebs, bubble columns, honey, plates, wires, buttons and portals are all met this way.
  Shots remember how far they fell, so powder snow catches an arrow that comes from high up.
- Who is where is always known (src/game/sim/sections.rs): each level keeps its entities by the
  cubes of 16 blocks they stand in, with their boxes, and by type and UUID. Shots, blasts,
  lightning, pistons, plates, items that merge, dispensers, beds, bells, leads, raids, spawners,
  players' walls and commands all look around themselves in it, and none looks through the whole
  level. 500 arrows in the air among 3,000 mobs cost 2 ms a tick instead of 285, 100 running
  pistons among 5,000 other entities 9 ms instead of 41, and `@e[distance=..5]` among 3,000 pigs
  0.02 ms instead of 0.8 (vanilla: 0.04). It keeps vanilla's order, so whom `limit=1` names,
  which item a hopper takes first and who is hit first are the same: by cube, and in a cube who
  came into it first. Nothing has to tell it of what moves: the lists of mobs, items and players
  (src/game/sim/moblist.rs) log whom any code borrows to change and when, and whoever keeps
  something worked out about them reads that log from its own mark on. In tests every search is
  compared with a look at everything.
  The picture mobs have of everybody around them (src/game/sim/picture.rs) is kept from
  tick to tick the same way and only put right: among 3,000 mobs a hit, an effect or a summoning costs
  0.03 ms where it took 1.5, so a blast that reaches 300 of them no longer holds the game up.
  In tests every kept picture is compared with a new one.
  Item frames, paintings, displays, interactions and markers to whom nothing happens are left out
  of everything that goes through the mobs (src/game/sim/at_rest.rs) until something is due or
  somebody asks for one to change it; then it catches up on what it missed. 2,209 item
  frames take 0.2 ms a tick instead of 4 (vanilla: 0.5), as many text displays 0.16 instead of 1.9
  (vanilla: 0.6).
  A player's way is made of the moves its client sent since the last tick and of the step the
  server makes with its own copy of the player (src/game/sim/player_blocks.rs), so somebody
  who runs or falls fast sets off every tripwire on the way and is caught by a cobweb between
  two positions.
- Where a Java client says it is, is checked as vanilla does it
  (src/game/sim/player_moves.rs): the server makes the same move with its own copy, with
  walls, steps, edges while sneaking, cobwebs, boats and the world border. Whoever went more
  than 10 blocks in one move (17 with an elytra), came out a quarter of a block away from
  where the server got, or is inside something it was not in before, is put back. The rules
  `player_movement_check` and `elytra_movement_check` turn the first of these off. Test
  clients have to walk: a jump of 20 blocks is refused on Flint now as on vanilla. Bedrock
  clients are held to the world border, and the [anti-cheat](anti-cheat.md) watches how they move.
- Lighting: sky light and block light, updated incrementally as blocks change,
  including across chunk borders. Light stops at a face a block covers whole, as in vanilla:
  under a snow layer, a slab, stairs, a dirt path or farmland the sky light is cut, and two
  part-covered faces that close the gap between them stop it too (face shapes dumped from
  vanilla by tools/extractor/LightDump.java into assets/light_faces.bin). Checked cell for
  cell against light saved by a vanilla 26.4.1 server: spawn area and a village of seed
  12345, and a superflat of slab, stair, snow and chest layers (ignored test
  `light_matches_vanilla`).
- Survival (both editions, server-authoritative): the full vanilla item set (1,686 items with
  their components), the player inventory with offhand, armour and cursor, block drops from
  vanilla's loot tables (tools, Silk Touch and Fortune), mining speed by tool, enchantment and
  effects, item entities you can drop and pick up, experience orbs, health, hunger, saturation
  and exhaustion, natural regeneration and starvation, fall and void damage, melee PvP with
  attack cooldown, critical hits, sweeping, knockback and armour, eating, death messages,
  death drops and respawn. Java and Bedrock players fight by one set of rules, Java's by
  default or Bedrock's ([Combat and reach](combat.md)), and a built-in
  [anti-cheat](anti-cheat.md) undoes flying, speeding, far reach and too fast digging (for
  Bedrock players it only writes them to the log by default). Player data (inventory, health,
  food, XP, position) is saved in vanilla's `players/data/<uuid>.dat` format, and vanilla
  26.4.1 reads Flint's saves.
- Creative mode: Java creative inventory, and Bedrock's creative inventory with
  Mojang's 2,015 entries in 124 groups, in its order (enchanted books, potions, stews,
  fireworks, goat horns and so on; its potion of decay, which Java lacks, is a potion with
  Wither II for 40 seconds).
- Bedrock uses server-authoritative inventory (item stack requests): moves, swaps, drops,
  creative picks and creative destroy are checked by the server and answered per request.
  The drop key (D-pad down) comes as a "normal" inventory transaction instead; the client is
  told what the slot holds after it, also when the drop is refused.
- Crafting (both editions): all 1,815 vanilla crafting, cooking, stonecutting and smithing recipes, the 2×2 grid and the crafting table,
  shift-crafting, the recipe book (unlocks, ghost recipes, filling the grid or a furnace)
  and Bedrock's recipe list and auto-craft. That list names smelting and campfire recipes,
  tipped arrows, stews and fireworks too, and turns on the recipes built into the Bedrock
  game: mending two tools, fireworks, decorated pots, banners on shields, and copying
  banners, books and maps.
- Storage (both editions): chests, trapped and copper chests, double chests, barrels, ender
  chests, shulker boxes, hoppers, dispensers and droppers. Several players can share one
  screen, lids and sounds play, a block on top keeps a chest shut, locks and loot tables are
  honoured, contents spill when the block breaks (shulker boxes keep theirs), and everything
  is saved in vanilla's block entity format. Loot chests get vanilla's item functions:
  random enchantments (single or by levels), potions, names, stew effects, goat horn
  instruments and ominous bottle strength, and explorer and treasure maps that lead to the
  structure they name (`sim/explore.rs`).
- Furnaces, blast furnaces, smokers and brewing stands (both editions): fuel and cooking
  times come from vanilla's data-driven values (smokers and blast furnaces cook twice as fast
  and burn fuel twice as fast), progress bars, the lit block, experience and recipe unlocks
  when the output is taken (or popped when the block breaks), lava buckets leaving their
  bucket, wet sponges drying, and all 292 brewing recipes. They keep working while their
  chunk is within view distance of a player, screen open or not, and save in vanilla's format.
- Hoppers move items like vanilla's: one item every 8 ticks into the block they face and out
  of the block above (or picked up off their top), with sided rules (a furnace takes input
  from above, fuel from the sides and gives its output below; a brewing stand takes its
  reagent from above, bottles and blaze powder from the sides), double chests as one
  inventory, hopper chains timed tick for tick, loot chests filling when a hopper touches them.
- Campfires and soul campfires: up to four foods cook on them (shown to both editions) and
  drop off when done, signal smoke over a hay bale, shovels put them out, flint and steel
  and fire charges light them (and candles), standing in a lit one burns, and their food
  spills when broken. Java clients get vanilla's block entity update tags, so chunks no
  longer carry a chest's or furnace's saved data.
- Work blocks (both editions): the stonecutter (recipe list, cutting stacks, shift-clicking),
  the smithing table (netherite upgrades keep enchantments and names, armour trims), the
  grindstone (strips enchantments but keeps curses, repairs two worn items, pays out
  experience), the anvil (combining enchantments, books and repairs, renaming, prior-work
  penalty, vanilla's prices, the "Too Expensive!" cap, anvils wearing to chipped, damaged and
  broken) and the enchanting table (bookshelves within reach, the three offers, their clues
  and the per-player seed match vanilla's draws exactly, and Bedrock gets its own offer
  packet), and the loom (all 43 banner patterns, pattern items, six layers at most). Banners
  keep their layers when placed and broken, Bedrock players see placed banners' colours and
  layers, and every screen hands its inputs back when closed.
- Mob effects (both editions): all 41 vanilla effects with vanilla's merging rules (a
  stronger effect hides a weaker, longer one until it ends), potions, golden and enchanted
  golden apples, suspicious stew, milk, honey, chorus fruit teleports, ominous bottles,
  pufferfish and other food effects, and the totem of undying. Regeneration, poison, wither,
  hunger, saturation, instant health and damage, absorption hearts, health boost, resistance,
  fire resistance, strength and weakness, haste, mining fatigue and conduit power, jump boost
  and slow falling act as in vanilla; effects are saved and come back on join, others see
  the particles, invisibility and the glowing outline.
- Attributes: Java clients get vanilla's attribute modifiers from held and worn items, their
  enchantments (Efficiency, Aqua Affinity, Respiration, Depth Strider, Swift Sneak, Sweeping
  Edge, Fire and Blast Protection), effects and sprinting, so the armour bar, the attack
  cooldown indicator and client-side mining speed are right. Bedrock gets movement speed,
  maximum health and absorption.
- Beacons (both editions): pyramids of iron, gold, emerald, diamond or netherite blocks up to
  four levels, the beam blocked by anything opaque, the effect screen with its payment slot
  and vanilla's rules for which effects each level allows (a second effect, or the same one
  at level II, from level 4), and the effects reaching every player within range every four
  seconds. The chosen effects are saved in vanilla's format.
- Crafters (both editions): placed facing the player, a 3x3 grid that previews the recipe
  result, slots switched off and on by clicking them, hoppers spreading items one per slot
  around switched-off slots, all saved in vanilla's format. A redstone pulse crafts: the
  result goes into the container in front or flies out, with vanilla's sounds.
- Maps (both editions): using an empty map draws the terrain around you as vanilla does
  (colours, shading by height, water depth), with player markers on and off the map and
  banner markers added by using a map on a banner. The cartography table copies, locks and
  zooms out maps, and so do the crafting recipes (paper around a map, empty maps to copy).
  Maps are saved in vanilla's format and its map id counter. Bedrock players get the
  same maps as pixels. Maps hang in item frames, and explorer maps show where their structure is.
- Signs and hanging signs (both editions): placing one opens its editor, each side keeps its
  own four lines, formatting codes typed into them are dropped, dyes colour the text, glow
  ink sacs light it and ink sacs put it out, honeycomb seals the sign, and one player edits
  at a time. Hanging signs hang from blocks, from wall brackets and under each other the
  way vanilla hangs them. A sign item can carry its text and wax (26.4's `sign_text_front`,
  `sign_text_back` and `waxed` item components) and is placed with them. Click commands on
  a sign run only where an operator allowed them, and only operators in creative can place
  a sign whose item carries block entity data. Java uses vanilla's sign editor packets;
  Bedrock gets sign block actors (also inside its chunks, for players who arrive later) and
  its own editor, whose text is wrapped into the sign's four lines.
- Cake, composters and flower pots (both editions), ported from vanilla's block classes. A
  click eats a slice of cake if the player can eat; a candle goes on an uneaten cake, is lit,
  pinched out from above, and drops when the cake is eaten; cake breaks when what it stands
  on goes. Compostable items add a layer to a composter with each item's chance (the first
  always lands), a full composter ripens a second later and gives bone meal to a click or to
  a hopper below, and hoppers and droppers above feed it. Plants go into flower pots and
  come out with any other click. On Bedrock a potted plant is the pot's block actor, also
  inside chunks, with the block sent again after it so the game draws the plant.
- Jukeboxes and music discs (both editions), ported from vanilla's jukebox. A disc clicked
  in plays its song and a click pops it out; anything carrying 26.4's `jukebox_playable`
  item component plays too. The song's length and comparator strength come from the data
  pack's `jukebox_song` files. While it plays the jukebox powers redstone, a comparator
  reads the song's own strength, note particles rise every second, and a hopper below waits
  for the song to end before it takes the disc; hoppers above feed it and `/item` reaches
  its slot. A chest on top turns the jukebox into a playlist player (26.4): it takes one
  disc after the other out of the chest, puts the finished one back in its place, and the
  chest opens as vanilla's playlist screen showing the slot being played. The song's
  position is saved, so a song goes on where it was after a restart. Java hears it through
  vanilla's level events. A Bedrock player is played it as soon as the jukebox is in view, from
  where the song is by then, until it ends or is out of view; who put the disc in sees the "Now
  playing" line over the hotbar.
- Decorated pots, chiseled bookshelves and shelves (both editions), ported from vanilla's
  blocks. A pot takes one kind of item up to a full stack, nods when it takes one (the
  sound a little higher each time) and shakes its head when it refuses; a tool from the
  `breaks_decorated_pots` tag without silk touch shatters it into its sherds and bricks,
  a bare hand takes it whole with its four sides, and an arrow or thrown trident breaks it
  too. A pot placed from its item gets the item's sides and contents. A chiseled bookshelf
  takes books (tag `bookshelf_books`) in the slot that was clicked on its front and gives
  them back with a click; its block state shows the six slots and a comparator reads the
  slot touched last. A shelf holds three stacks: a click swaps the held stack with the slot
  clicked, and powered shelves side by side join into a row (up to three) whose click
  swaps the whole row with the hotbar. A comparator behind a shelf reads its slots as bits.
  All three are containers of the same framework as chests, so hoppers, droppers, `/item`,
  `/data`, saving and loot tables in pots work through the same code, and what they hold
  spills when the block goes, however it goes. Bedrock gets the pot's and the shelf's block
  actors (sides, item, the wobble animation; the three stacks) and its own sounds.
- Books and lecterns (both editions), ported from vanilla's book items, lectern block and
  lectern screen. A book and quill keeps the pages its editor sends (up to 100 pages of
  1024 characters on Java, 50 pages on Bedrock, which sends each change on its own: a page
  replaced, added, deleted, two swapped); signing turns it into a written book with its
  title, the signer as the author and the pages as text. A written book is opened by the
  server, and the first time it is opened or put on a lectern the selectors, scores and
  data in its pages are filled in once, for good. A lectern takes a book with a click and
  keeps the book and its page in vanilla's save format; a click then opens the book for
  reading, for any number of readers at once, who all see a page being turned; each turn
  gives a two-tick redstone pulse that also powers through the block below, and a comparator
  reads how far the book is open. The screen's button takes the book off (not in adventure
  mode), the screen closes for a reader who walks away, and a lectern that breaks drops its
  book in front of it. Bedrock has no lectern screen: its clients read the book and the
  page from the Lectern block actor, turn pages with their own packet and take the book
  with a punch. A book typed in a command is stored the way vanilla's codec saves it.
- Bundles (both editions), ported from vanilla's bundle item and its contents component.
  A bundle holds stacks up to the weight of one full stack (an item weighs one over its
  stack size, a bundle inside a bundle its contents plus a sixteenth, shulker boxes never
  fit), newest first, in vanilla's save format. On Java the click rules of every screen
  are vanilla's: an item clicked onto a bundle goes in as far as it fits, a bundle clicked
  onto a slot swallows what lies there, a right click takes the first stack or the one
  picked by scrolling out again, and holding use throws the stacks out one by one (the
  first at once, the next after twelve ticks, then one every other tick). Players nearby
  hear the bundle's sounds; a bundle or a filled shulker box that is destroyed as a
  dropped item leaves what it held behind. Bedrock works differently and Flint follows
  Mojang's Bedrock server there: a bundle in a player's view carries an id, its contents
  are sent as a container of their own (64 slots, the oldest stack first), the client
  fills and empties it with ordinary inventory requests that name that container, part of
  a stack may leave, a request for more than fits is refused, and one use throws out one
  stack. The translation lives in the Bedrock connection
  ([`src/bedrock/conn/bundle.rs`](../src/bedrock/conn/bundle.rs)): the game itself only
  knows the bundle as Java does, so a bundle filled from one edition is the same bundle
  for the other.
- Brushing (both editions), ported from vanilla's brush item and brushable block
  ([`src/game/sim/brush.rs`](../src/game/sim/brush.rs)). A brush held on a block sweeps
  every ten ticks for up to ten seconds and stops when the player looks away or something
  stands in the way; the bristles sound for the players nearby. Suspicious sand and gravel
  count the strokes: the first rolls the block's loot table (with the brush and the
  player's luck) and keeps the find, the first, third and sixth show more of it, and the
  tenth drops it out of the face the brushing began on, leaves plain sand or gravel and
  wears the brush by one (not in creative; adventure players cannot brush). A block left
  alone for two seconds covers itself up again, two strokes every four ticks. How far a
  block is brushed is not saved, as in vanilla. Bedrock clients send a tap for every
  stroke instead of holding the use down; Flint follows Mojang's Bedrock server there (a
  tap is one try at a stroke, the block's ten-tick pause decides, the sound plays at most
  every nine ticks, the BrushableBlock actor tells the stage and the face) and was compared
  with it packet by packet.
- Sulfur springs (both editions), ported from vanilla's potent sulfur block entity
  ([`src/game/sim/springs.rs`](../src/game/sim/springs.rs)): the gas over the water, the wait
  between two eruptions (from the seed, so it is vanilla's), and the push of a geyser. A Java
  client pushes its own player. Coral that dries out and sniffer eggs are in
  [`src/game/sim/coral.rs`](../src/game/sim/coral.rs).
- Conduits (both editions), ported from vanilla's conduit block entity
  ([`src/game/sim/conduit.rs`](../src/game/sim/conduit.rs)). Every two seconds a conduit
  whose three-by-three around it is all water (its own block waterlogged) counts the
  prismarine, prismarine bricks, dark prismarine and sea lanterns of its frame (three rings
  of sixteen, forty-two spots). With sixteen or more it is awake: players within sixteen
  blocks for every seven frame blocks who are in water or rain get Conduit Power for
  thirteen seconds. With the whole frame it picks a monster in water or rain within eight
  blocks, hits it for four every two seconds and lets it go when it dies, walks eight
  blocks away or the frame breaks; the target is saved with the conduit, as vanilla saves
  it. Java clients draw the conduit from its frame themselves and hear the waking, humming,
  sleeping and attack sounds; Bedrock clients make those sounds themselves apart from the
  attack, and read whether it is awake and its target from the Conduit block actor, as
  Mojang's Bedrock server sends them.
- Redstone (both editions), ported from vanilla 26.4.1 with its block update order: block
  updates and shape updates in vanilla's order, scheduled block ticks with their priorities
  (saved with each chunk in vanilla's format), redstone wire (including its power update
  order), torches and torch burnout, repeaters (delay, locking), comparators (compare and
  subtract, reading containers, cauldrons, composters and the rest), observers, levers,
  buttons, pressure plates, redstone lamps, note blocks, doors, trapdoors, fence gates,
  copper bulbs, bells and trapped chests. Pistons and sticky pistons push and pull up to 12
  blocks, with slime and honey blocks dragging their neighbours and moving blocks saved
  mid-push; moving blocks push items and mobs, slime launches them and honey drags what
  stands on it. A block is solid on its way (src/world/movers.rs), for what stands on it,
  runs into it, flies at it or is stuck in it, and a push is a move like any other: what is
  pushed into a cobweb, fire, water or powder snow feels it in the same tick. Something that is
  inside of a block's shape already (the arm of a piston came through it) stops at the lines of
  the grid that vanilla keeps the shape on (src/game/collide.rs). Dispensers and droppers fire from a random slot as vanilla does, using 26.x's
  data-driven dispense behaviours: dropping items, passing them into containers, equipping
  players, hatching spawn eggs, placing shulker boxes and carved pumpkins, filling bottles, charging respawn
  anchors, waxing copper, shearing beehives. Rails join, curve and slope as vanilla's do
  (a signal switches a junction), and powered and activator rails pass power up to 8 rails
  along a line. Tripwire hooks attach across up to 40 strings, trip when a player or item
  touches the string or it is cut, and shears disarm it. Daylight detectors follow the
  sun, night and rain.
- The world border as part of the world (`src/world/border.rs`, `/worldborder` in
  `sim/commands/border.rs`), one for each dimension, saved in that dimension's
  `world_border.dat`. It is a wall on whole blocks for players, mobs, dropped items, boats,
  carts, falling blocks and TNT, for whoever is not already well outside. Arrows, tridents,
  bobbers and other projectiles meet it where it really is and bounce off or burst.
  Pistons move no block outside it, block entities out there rest, nothing is placed,
  used or hit across it, and mobs neither spawn, walk, teleport nor look for things past
  it. A world spawn outside moves to the middle of the border. Players more than the safe
  zone outside are hurt by the distance.
  - Bedrock's game has no world border, so its players get a stand-in
    (`src/bedrock/conn/border.rs`): near an edge the air and water just outside it are
    shown to that client as invisible barrier blocks, so it stops there by itself as at any
    wall; particles (those of deny blocks, as Geyser uses) show where the edge is, or Java's wall of
    light for players with the pack that has Java's look (docs/combat.md); and a
    red fog rises where a Java player's screen turns red. The barriers exist only on that
    client's screen. Where plants or flowing water leave a gap, or a client gets past, the
    server puts the player back at the wall. The scripted Bedrock client confirms the
    blocks, packets and movement; how the particles and the fog look has not been seen on
    a real Bedrock client yet.
- Sculk (both editions), ported from vanilla 26.4.1's game events and vibration system:
  steps, landings, splashes, blocks placed and broken, doors, levers, buttons, note
  blocks, chests, buckets, eating, armour, projectiles, explosions, damage and deaths are
  heard by sculk sensors (signal by distance, comparator output by frequency, the
  vibration particle, wool blocking it, sneaking and wool-carpeted steps silent) and
  calibrated sensors (one frequency chosen by the signal behind them, amethyst
  resonance). Sculk shriekers warn the players around them with darkness, and the fourth
  warning brings a warden out of the ground. Sculk catalysts bloom when a mob dies
  nearby, keep its experience and spread sculk and veins with vanilla's charge cursors,
  growing sensors and shriekers on the way. Sculk veins and glow lichen are placed face
  by face and let go of faces that lose their block. A level with no listeners pays one
  check per event.
- Monster spawners (both editions), ported from vanilla 26.4.1's `BaseSpawner`: they wake
  for a player within 16 blocks, count down between `MinSpawnDelay` and `MaxSpawnDelay`,
  then try `SpawnCount` mobs within `SpawnRange` with the mob's own spawner rules or the
  spawner's light limits, stop at `MaxNearbyEntities` of that mob, pick the next mob from
  the weighted `SpawnPotentials`, dress mobs from an equipment loot table and keep
  passengers. Clients get the flames, the spinning mob (Java's update tag, Bedrock's
  MobSpawner block actor with the mob's size) and the countdown restart. A spawn egg sets
  the mob, `/data` and `/setblock` changes are picked up, mined spawners drop 15 to 43
  experience and the `spawner_blocks_work` game rule switches them off. Spawners with no
  player near cost one distance check per player each tick.
- Bees and their hives (both editions), ported from vanilla 26.4.1's `Bee` and
  `BeehiveBlockEntity`: bees gather nectar for twenty seconds at a flower, make crops grow on
  the way home, stay two minutes in a hive with room and leave it with a level of honey,
  except at night and in the rain. Shears and glass bottles, by hand or from a dispenser,
  empty a full hive; without a campfire's smoke below it the bees come out angry, as they do
  when the hive is broken or something burns beside it. A sting poisons, stays in the player
  as a stinger and costs the bee its life. Silk Touch and creative mode keep the bees in the
  item. A working hive lives among the spawners and is written back like them.
- Axolotls, frogs and tadpoles (both editions), ported from vanilla 26.4.1's brains: axolotls
  hunt fish every two minutes and drowned and guardians always, play dead when hurt in the
  water, dry out on land, ride in buckets and give Regeneration to a player who kills what
  they fight. Frogs croak, leap up to four blocks to spots they cannot walk to, and pull in
  small slimes and magma cubes with their tongue (a magma cube becomes the froglight of the
  frog's climate). A pair lays frogspawn on water, which hatches into tadpoles; those grow
  into the frog of the climate around them. Lily pads and frogspawn go on water by hand.
- Allays (both editions), ported from vanilla 26.4.1: an allay collects what it was given an
  example of and throws it to the player who gave it, or to a note block it heard in the
  last half minute; it dances near a playing jukebox, where an amethyst shard makes a second
  one, and its friend cannot hurt it.
- Sniffers (both editions), ported from vanilla 26.4.1: they scent and sniff about, walk to a
  block they can dig that they have not dug lately, and dig up a torchflower seed or a
  pitcher pod, then rest for eight minutes. A pair lays an egg.
- Goats (both editions), ported from vanilla 26.4.1: they line up with whatever stands still
  four to seven blocks away, lower their head and ram it, losing a horn when they hit stone,
  a log or ore instead; they leap up to five blocks, give milk and take ten points less from
  a fall. One in fifty screams, and rams far more often.
- Armadillos (both editions), ported from vanilla 26.4.1: they roll up from the undead,
  sprinting or riding players and whoever hit them, peek out now and then, and come out four
  seconds after the danger has gone; the shell takes more than half of a blow. They shed
  scutes, and give one to a brush in a hand or a dispenser.
- Copper golems (both editions), ported from vanilla 26.4.1: they take up to 16 items from
  the nearest copper chest and look for a chest or trapped chest that is empty or holds the
  same item, remembering where they were (ten chests) and what they could not reach; the
  chest's lid goes up for a second or two, and comes down also when the golem dies or is
  startled. They queue at a chest someone has open and leave locked and blocked ones alone.
  They rust over 7 hours a stage and in the end stand still as a statue; honeycomb stops
  that, an axe takes off wax and rust, lightning rust. A pumpkin on any copper block builds
  one (also from a dispenser) and turns the copper into a copper chest. Statues are posed by
  hand, read by comparators and woken with an axe. An iron golem sometimes gives one a poppy,
  which shears take off again. Code: `src/game/mob/kinds/copper_golem.rs`,
  `src/game/sim/copper_golem.rs`.
- Copper chests keep their contents when they rust, are waxed or scraped, and join copper
  chests of another age, both becoming the less rusted one (`src/game/place.rs`).
- Entity properties on Bedrock: a cow's, pig's or chicken's climate and voice, a wolf's
  voice, a bee's nectar and the like, defined and sent as Mojang's server does
  (src/bedrock/properties.rs).
- Trial spawners and vaults (both editions), ported from vanilla 26.4.1's `TrialSpawner`
  and `VaultBlockEntity`. A trial spawner looks for survival players in range and in
  sight once a second, makes the mobs of its normal or ominous configuration (inline or
  from the data pack, more for each extra player), and with all of them dead opens,
  ejects one reward per player and cools down. A player with Bad Omen turns it ominous
  and gets Trial Omen; an ominous trial sends ominous item spawners that drop potions,
  arrows and charges on players and mobs, and is calm again after its cooldown. Spawn
  eggs set the mob. A vault wakes for players within four blocks, shows what it may
  hold, takes its key item once per player, ejects its loot one stack a second, and
  turns away wrong items and players it already paid. Clients get vanilla's level events
  and update tags on Java and the matching particles, animations, sounds and block
  actors on Bedrock. `/data get block` reads the live state of all three spawner blocks.
- Player statistics, ported from vanilla 26.4.1's `ServerStatsCounter` and the
  `awardStat` calls around the game: the nine kinds (blocks mined, items crafted, used,
  broken, picked up and dropped, mobs killed and killed by, and the 78 general ones such
  as play time, distances on foot, swimming, climbing, flying, gliding and riding, jumps,
  damage dealt, taken, blocked and absorbed, deaths, kills, animals bred, fish caught,
  and the blocks a player opens or uses). Each player's counters are saved in vanilla's
  own file, `players/stats/<uuid>.json`, so a vanilla world's statistics carry over both
  ways. Java's Statistics screen asks and gets whatever changed since it last asked.
  Bedrock has no such screen, but Bedrock players are counted the same. Scoreboard
  objectives with a statistic as their criterion (`minecraft.custom:minecraft.jump`,
  `minecraft.mined:minecraft.stone`) follow the counters. Other code reads a counter
  with `Sim::stat_value` (phantoms need the time since the last rest) and adds to one
  with `Sim::award_stat`, or `Player::stat_later` where only the player is at hand.
  `tools/parity/stats_diff.py` plays the same random session on vanilla and Flint and compares
  what both counted.
- Goat horns, lodestone compasses, the debug stick, the knowledge book and adventure
  mode's `can_break` / `can_place_on` (`sim/special_items.rs`). Bedrock asks the server
  where a lodestone compass points: its item carries a tracking handle (a hash of the
  dimension and block, so it survives a restart).
- Water and lava (both editions), ported from vanilla 26.4.1's flowing fluids: water
  spreads 7 blocks and lava 3 (with vanilla's random delay for lava climbing back), each
  heading for the nearest drop, through and around blocks by their real shapes (slabs,
  stairs, fences), two water sources making a third, waterlogging stairs, slabs and the
  rest, lava and water hardening into obsidian, cobblestone, stone or basalt with the
  fizz, water turning to brittle ice beside blue ice, and bubble columns over soul sand
  and magma blocks. Water and lava placed by world generation start flowing when their
  chunk first ticks. Buckets pick up and pour water, lava and powder snow for players
  (with a server-side line of sight check, as vanilla does) and dispensers, putting out
  campfires and candles.
- Boats, chest boats and rafts (both editions), ported from vanilla 26.4.1: they float,
  sink under still water, slide on land by the blocks under the hull (far on ice), ride
  streams, waterfalls and bubble columns (which shake them and throw riders out), and pull
  in mobs that bump into them. Players set them down from items (on water or land, turned
  the way they look), get in by clicking, sit in front of an animal passenger, and get out
  by sneaking. A Java client steers its own boat and the server checks every move like
  vanilla (a move into a block or too far is sent back); a Bedrock client either steers it
  the same way or leaves it to the server, which then rows from the stick. Hits wobble and
  break a boat into its item, chest boats keep 27 slots (opened by sneak-clicking, or with
  the inventory key while riding, filled from a loot table if they have one) and spill them
  when broken, and dispensers launch boats onto water.
- Minecarts of every kind (both editions), ported from vanilla 26.4.1: they follow rails
  round curves and over slopes, are driven by powered rails and braked by unpowered ones,
  roll off the end of a track and slide to a stop, bump each other along, stop against
  mobs in their way and take aboard the ones they come up to slowly. Players set them on
  rails from items, ride them and nudge them along with the forward key (or the stick on
  Bedrock), and break them into their items. Chest carts keep 27 slots and hopper carts 5
  (each with its own screen), slow down by how full they are, and hopper carts pull items
  from the container over them or from the track every tick; furnace carts burn coal and
  push; TNT carts light on a live activator rail, on fire, after a fall or a crash and
  blow up harder the faster they went, sparing the rails; command block carts run their
  command on a live activator rail (keeping what it said as their last output, as a
  command block does) and are edited by operators in creative mode on both editions; spawner carts carry a working spawner, which makes mobs around the block the
  cart is in, as a spawner block does, and tells clients with an entity event. Detector rails notice carts and give
  a comparator the fullness of a chest cart, activator rails shake riders out and switch
  hopper carts off, dispensers set carts on rails, and hoppers, droppers and crafters reach
  into chest carts, hopper carts and chest boats standing where a block inventory would be.
  Carts have their turns among the mobs (`sim/minecarts.rs`), one after another, in the order
  they joined the world: each sees those before it where they now are, which is what makes
  trains and collisions come out as in vanilla.
- Vanilla's `minecart_improvements` experiment, for worlds made with it
  (`initial_enabled_packs = "vanilla,minecart_improvements"` in flint.toml before the world
  is first made). Carts then follow the track rail by rail however fast they go
  (`mob/vehicle/cart_track.rs`, `sim/cart_track.rs`), lean into slopes, keep their speed
  through curves and longer on flat rails, and the `max_minecart_speed` game rule (1 to
  1000 blocks a second, 8 by default) exists. Java players are sent the way a cart took,
  so it moves smoothly over every rail; Bedrock has no such packet, so its players see the
  cart where each way ends. The world keeps its experiments in level.dat
  (`enabled_features`, as vanilla does; `game/features.rs`), Java clients are told of them
  as they join, `/datapack` lists only packs whose experiments are on and refuses the
  others with vanilla's words. The `trade_rebalance` experiment works the same way: its
  villager trades by biome and its chest loot come out of the server jar with the rest of
  vanilla's data. The third one is `redstone_experiments`
  (`sim/wire_experiment.rs`): one wire works out a whole line at once, each wire in it
  changes only once, and block updates know which way they travel. Whatever a line powers
  then hears of it in the order the signal runs, left before right, instead of in an order
  that depends on where in the world the line lies.
- What lands after a fall with someone on it passes the fall on, as in vanilla: riders of
  carts and of most mobs take it like a fall of their own, a horse's rider only when it
  hurt the horse, and a boat's never.
- Item frames, glow item frames and paintings (both editions), ported from vanilla 26.4.1:
  players hang them from items on walls, floors and ceilings (a painting takes the largest
  picture that fits the wall, picked at random among those), put an item in a frame, turn
  it through its eight positions and knock it out again, and a comparator behind the frame
  reads the turn. Anything that hurts them knocks them off the wall, as does moving them
  (pistons, blasts, `/tp`), and they drop once the wall behind them goes or something
  comes to stand in their space (checked every 100 ticks, as in vanilla); a blast under
  water spares them. Invisible and fixed frames, the item's drop chance and paintings of
  every size are kept in vanilla's save format, and `/summon` and `/data` work on them. A
  map in a frame fills the frame, is marked on that map with the frame's green pointer,
  and is kept up to date for everyone who can see it, with vanilla's limit of 256 frames
  to a map. They never run a mob's tick: a frame costs one counter step a tick, and the
  comparator finds frames through a table keyed by block rather than by searching the
  entities near it. Bedrock has no frame entities, so its players get each frame as the
  frame block Bedrock itself uses, with the item and its turn in the block's data, and
  their taps and punches on that block are passed on to the frame.
- Armor stands (both editions), ported from vanilla 26.4.1: the item stands one up on the
  clicked block, turned to the nearest eighth of a circle facing the player; a held item
  goes onto the part it is made for, and an empty hand takes what the clicked height wears
  (boots, leggings, chestplate, helmet, or what the hands hold on a stand with arms). Small
  stands, arms, the base plate, invisible stands, markers, locked slots (`DisabledSlots`)
  and all six poses are kept in vanilla's save format, and `/summon` and `/data` work on
  them. A player's hit only makes a stand wobble and a second one within five ticks breaks
  it into its item (keeping its name) and what it wore; arrows break it at once, blasts
  break it without its item, fire wears it down, a creative player removes it with nothing
  dropped and an adventure player cannot touch it. Stands fall, float and are pushed by
  pistons and water like anything living, while markers and stands without gravity stay
  put; a stand shoves away a minecart standing within half a block of it. Dispensers stand them up and
  put armor on them. As in vanilla a stand is living but never thinks: it runs the
  physics only, with no AI, despawn check or idle sounds. Bedrock players get Bedrock's
  own armor stand: small ones at half size, markers without a box, and a hidden stand
  with a shown name as floating text (how servers make holograms). Bedrock has
  thirteen fixed poses instead of Java's free ones: it shows the one whose limbs come
  nearest, and the head turned exactly as in Java by one of the client's own animations.
- Leads and leash knots (both editions), ported from vanilla 26.4.1: a lead goes onto the
  mobs that take one (animals, golems, pets, squid, dolphins, axolotls and hoglins, but not
  monsters, villagers, fish, bats, pandas or turtles) and onto boats, and the next click
  takes it off again. A click on a fence ties what the player holds to a knot on it, and a
  click on the knot takes it all back; sneaking, a click on another mob or boat ties the
  held ones to that; shears, in the hand or in a dispenser, cut every lead on what they
  touch, players included (shears used on a player cut the leads that player holds). A stretched lead pulls with vanilla's spring: past 6 blocks (10 for ghasts) it
  pulls and turns what hangs on it, with four leads for boats, horses, camels and sniffers
  under a happy ghast, and past 12 blocks (16) it snaps. A walking mob on a slack lead
  stays around its holder and comes to within two blocks. A lead falls off when either end
  dies or leaves, when its fence goes, when the mob starts riding and when a firework
  boosts a gliding holder; it is saved in vanilla's format (the fence block, or the
  holder's UUID), finds its holder again after a restart, and a mob that turns into
  another keeps it. Who holds whom is stored only on the leashed entity: an entity without
  a lead pays one branch a tick, and nothing searches for leads until one is clicked or
  comes off. Bedrock players see leads through the leashed flag and the holder in the
  actor data, and fence knots as Bedrock's own leash knot.
- Display, interaction and marker entities (both editions), ported from vanilla 26.4.1:
  text, block and item displays with their transformation (given as a matrix or as
  translation, rotations and scale), billboard, brightness, view range, shadow, glow colour,
  size and the interpolation and teleport durations; text displays with their line width,
  background, opacity, alignment, shadow and see-through settings; block states in the 26.x
  form (a plain name or `{id, properties}`, falling back to the default state or air as
  vanilla does); item displays with their item and how it is held. All of it is kept in
  vanilla's save format and works with `/summon` and `/data`, and a text's selectors,
  scores and `nbt` parts are filled in once, when the entity is made or loaded. Interaction
  entities keep who last hit and who last clicked them (with the game time), answer
  `execute on attacker` and `on target`, and play vanilla's "no damage" sound to a hit when
  they respond. Markers hold only their data and are never sent to a client. None of these
  ever ticks: they are not hurt, pushed, moved or counted by pressure plates, so a world
  full of displays costs nothing per tick, and a `/data merge` sends only the values that
  changed. Bedrock has no display entities. Bedrock players get what Geyser gives them for
  text (Bedrock's own text shape, the primitive shapes packet, on an invisible holder, placed
  and wrapped with Java's maths and glyph widths), for a block display that stands straight (a
  falling block that does not fall, at its size; the client drops one without gravity too,
  unless it has the "no AI" flag as well, and then never moves it, whatever it is told: one
  that moves or turns into another block is sent anew where it is now, in steps of a quarter
  block or more, five times a second at most, and the old one goes when the new one is drawn;
  `bedrock/conn/steps.rs`. The blocks of a structure that moves do not go that way if anything can hold
  them, see below) and for an interaction (an invisible stand
  with the same box, so a tap on it reaches the server and swings the arm). Item displays, and
  block displays that are turned or stretched, are shown the way Bedrock's map makers do it,
  without a resource pack (`bedrock/held.rs`): an invisible fox holds the item, and animations
  every client has put it where Java draws the display, with its turn, size, stretch, the pose
  of its `item_display` context, turning to the viewer, and gliding from one transformation to
  the next on the client (one of up to 4 ticks is a step: an Xbox does not follow glides that
  are cut short by the next all the time). The blocks of a moving structure of up to 600 that can be
  seen are held like that from its first move on: the fox glides. What
  is told of poses again and again within a second (these blocks, and displays that turn all the
  time) is led by numbers: an Xbox follows few of the poses that come every tick or two, so its
  fox gets one expression for good, which reads the angles from three numbers of the actor
  (`q.variant`, `q.mark_variant`, `q.skin_id`), and then only these are sent. The item always shows the side Java shows, for
  blocks turned by their state too. One axis can have a size of its own; with three different
  sizes the block gets the nearest shape. A name on a display or an interaction is an actor of
  its own. Seen on an Xbox: displays at rest and turning in steps are right, and foxes glide; turning by
  numbers has not been seen on a device. A block or item display that rides something (the parts of most
  animated models) is not seated on Bedrock, where a seat would put it on the vehicle whatever its
  transformation says: it is told of where it is whenever that changes (`mob/far.rs`). An item display
  without an item is there, unseen, as long as somebody rides it, and whoever sits on a display sits
  where Java has the seat, not where the actor stands that shows it (`Shown::seat`). The maths is held
  to the published formulas by unit tests that run the animations' expressions, and the packets
  to what `/playanimation` sends on Mojang's server (script `display` of `tools/bedrock_diff`).
  A ship is hundreds of such foxes, each with six animations to work out on every frame, which is too
  much for a console. To be tried (`hull_entity = true` under `[bedrock]`, off by default because nobody
  has seen it on a real Bedrock client yet): for clients with the pack of what plugins add, plates of the
  same block (`mob/decor/plates.rs`: up to six by six, one thick, laid once and changed only where the
  structure is) are one entity of Flint's own each (`flint:hull`, `bedrock/hull.rs`), drawn with the
  pictures the game has for its blocks and turned by the same three numbers. Only plain cubes go so
  (`assets/hull_cubes.txt`, and those of plugins). To be stood on and hit, their blocks have the foxes
  still, unseen and empty, but only within six blocks of the player (`bedrock/mobs/under.rs`).
  Another way is there to be tried (`display_entity = true` under `[bedrock]`, off by default
  because nobody has seen it on a real Bedrock client yet): an entity type of Flint's own
  (`flint:hand`, `bedrock/hand.rs`) in the packs Flint sends (Java's look and what plugins add),
  nothing but bones, the last of which is a hand. A display's whole transformation is in the
  entity's properties (at most 150 bytes, and after that only what changed), and the client
  does with it what Java's does: place, left rotation, size and right rotation by themselves,
  the turns by the same way between quaternions, the turn of the entity on a clock of its own,
  turning to the viewer, and the pose of its context. So glides of any length and three
  different sizes come out as on Java. What a resource pack for Java draws of boxes (`plugin/item_looks`)
  is always shown by the same bones: an entity type (`flint:look`) whose last bone has the boxes themselves,
  one of its properties saying which of all looks it is (not seen on a real client yet either). Bedrock draws what a hand holds small and askew, by the
  steps of the old Java client; the last bone undoes that. Unit tests run the pack's own files
  as a client would and compare every kind of display with Java's maths, at rest and gliding.
- What Java's game writes about an item by itself, Flint writes for Bedrock's, which only knows its own potions and
  attributes (`bedrock/item/tooltip.rs`): the name of a potion by what is in it, its effects with their times, "When Applied", and
  the attributes a stack changes, with the game's own words in the reader's language and in the order and colours of Java 26.4.1.
  Bottles in a colour that Bedrock has no potion of are items with a look of their own (`plugin/item_looks/bottles.rs`) where a pack
  goes to Bedrock players anyway: those that data packs give out, and if a plugin's code knows the words `custom_color` or
  `custom_effects`, one for each colour the game's effects have. The nearest stands for any other.
- Kinds of animals from data packs (`plugin/coats.rs`): Mojang's own two files about a cat (`entity/cat.entity.json` and its render
  controller, read when the server starts) go to Bedrock players with longer lists of pictures, and such a cat is told its place in
  them as its variant. So it stays Bedrock's cat in all it does. Pigs, cows and chickens go by a property for the climate there, which
  cannot have more values, so theirs is a number of its own beside it. A tame one's picture is made of Java's two, the coat and the
  collar. Paintings are an actor over one of the game's own (`plugin/arts.rs`).
- Cushions (both editions), the seats new in 26.x, ported from vanilla 26.4.1: the cushion
  items set a cushion down on top of the clicked block, at the height of the click (inside
  cauldrons, hoppers and composters, where the click meets their insides), facing the way
  the player looks in quarter turns, and only where something below can hold it, nothing
  covers it and no other cushion is in the way. What holds it is a block's outline, as in
  vanilla, not its collision box: a cushion rests on soul sand, mud, honey and cactus at the
  top of the block, on a snow layer, a torch or a flower at their own height (a flower's
  outline moves with its random offset), and not half a block above a fence or a wall. The
  outlines come from vanilla's `getShape` for every block state (assets/block_outlines.bin,
  dumped by tools/extractor/OutlineDump.java); aiming along a line at outlines (where a
  boat is put down, the block an enderman picks up) uses them too. A tap sits the player down (not while
  sneaking, not when someone already sits there), with vanilla's sit and get-up sounds; any
  entity can be put on one with `/ride`. A hit breaks it into its item (keeping a custom
  name; nothing for a creative player, nothing when `entity_drops` is off, and not at all
  for an adventure player or for anyone held back by spawn protection), with wool
  particles of its colour; it also breaks when what held it goes, in fire, in lava or by
  lightning (whose item cannot burn for its first second). It is saved in vanilla's format (its
  block and colour). Like vanilla it checks its support only every 101st tick and is never
  sent moving, so a room of cushions costs almost nothing. Bedrock players see Bedrock's own
  cushion actor with what Mojang's server sends: the colour, the box, the flags, the seat,
  and the place, sit and break sounds tied to the cushion.
- Mannequins, the player figures new in 26.x, as in vanilla 26.4.1: a mannequin is a
  living entity the size of a player that keeps a profile (a name, a whole profile with
  id and skin properties, or a skin texture and model of its own), which skin layers are
  hidden, its main hand, its pose (standing, crouching, swimming, gliding, sleeping), an
  immovable switch that holds it in the air and a description line under its name (or
  none). All of it is saved in vanilla's format and sent to Java clients in their own
  formats; like vanilla the server never looks a profile up, the client does. It can be
  hurt, killed and dressed like any living entity, and a `/data merge` changes it in place
  and sends only the values that changed, so map makers can pose one without it flickering.
  Bedrock has no mannequin, so Bedrock players see another player, as Geyser shows one: a
  player body with no name of its own (the custom name is its name tag), crouching,
  swimming and gliding with Java's sizes, and the profile's skin a moment later on a player
  list entry that is taken off the list again at once, so the mannequin never shows among
  the players. The skin is found the way a Java client finds it: the profile's own skin, or
  a name or an id alone looked up at Mojang (off the game loop, kept an hour); otherwise
  the one of the game's own skins that Java picks by the id. A `texture`, `cape` or `model`
  in the profile goes before those, and hidden layers are cut out of the picture. Another
  profile or other layers send the new skin. The description stands where Bedrock has a
  player's score, a left-handed one holds its things in the other hand (Bedrock's players
  are all right-handed), and one posed asleep is told that it sleeps in the block it is in.
- Dropped items and experience orbs in fire, lava and cactus, as in vanilla 26.4.1: both
  have 5 health; fire sets them alight for 8 seconds and lava for 15, burning takes a
  point every second, fire a point a tick (soul fire two), lava four, cactus one, so an
  item in fire is gone on the third tick and one in lava on the second, with lava's fizz.
  Water, a water cauldron (which loses a level for it) and rain put a burning item out;
  netherite (the `damage_resistant` component) never burns and floats up in lava. A
  burning bundle or shulker box leaves what it held, and a burning item melts powder snow
  (with mob griefing on) as it goes out, with vanilla's hiss. Items moving fast feel every
  block they pass through in the tick; items at rest feel their last move again. Players
  on both editions see a burning item or orb in flames, from the tick after it caught fire
  until the tick after it went out, as vanilla sends it. `Invulnerable` items and orbs burn
  but are never hurt (by fire, lightning or blasts), one with `invulnerable_time` only once
  it has run out (a cushion lightning broke drops its item with 20 ticks of it, so the same
  bolt does not burn it up), and `HasVisualFire` shows flames on one that does not burn.
- Dropped items and experience orbs move as in vanilla 26.4.1, tick for tick and to the
  last bit of the double: each runs its whole tick before the next, in id order. Water and
  lava currents carry them (lava faster in the Nether); items float up in water and orbs
  rise while their eyes are under it; up bubble columns lift them and down ones pull them
  under, harder at the surface. Soul sand and honey slow them, ice keeps them sliding (an
  item takes the friction of the block almost a whole block below it), slime blocks and
  beds bounce them back up (80% of a living thing's bounce), cobwebs and powder snow hold
  them, and they slide slowly down the sides of honey. Boats are solid to them: they land
  on a boat and bump into its side, and an orb resting against a boat hops off it, as on
  vanilla. An item stuck inside blocks works its way out to the nearest open side. An item splashes into water with vanilla's sound
  and the `splash` game event. Stacks lying still try to merge every 40 ticks and moving
  ones every 2, never past a full stack and never for an item that cannot be picked up;
  orbs merge with orbs of the same value whose ids are a multiple of 40 apart, and new
  experience joins such an orb where it appears, as vanilla's does.
- Commands (both editions and the console), parsed with vanilla 26.4.1's own command tree
  and Brigadier rules, with vanilla's messages and errors: operators and permission levels
  (`ops.json`), whitelist, bans and IP bans (vanilla's files), `execute` (as, at, positioned,
  rotated, facing, align, anchored, in, on, if/unless and store), every target selector
  argument, `/data` with command storage,
  `/scoreboard`, `/team`, `/trigger`, `/bossbar`, `/gamerule` (all 59 rules, saved in
  `game_rules.dat`), `/gamemode`, `/teleport`, `/give`, `/clear`, `/kill`, `/effect`,
  `/experience`, `/tag`, `/setblock`, `/fill`, `/clone`, `/setworldspawn`, `/title`,
  `/playsound`, `/stopsound`, `/tellraw`, `/msg`, `/say`, `/me`, `/teammsg`, `/random`,
  `/difficulty`, `/defaultgamemode`, `/seed`, `/kick`, `/list`, `/save-all`, `/save-off`,
  `/save-on`, `/stop`, `/transfer`, `/help`, `/worldborder` (one for each dimension, saved in its `world_border.dat`),
  `/time`, `/weather`, `/damage`, `/enchant`, `/rotate`, `/spreadplayers`, `/spawnpoint`,
  `/summon`, `/particle`, `/tick`, `/attribute`, `/item` (with 26.x slot sources and item
  modifiers, also in `execute if items`), `/recipe`, `/loot` and `/forceload` (saved in
  `chunk_tickets.dat`; forced chunks keep loaded and run their block ticks, and the lines of
  a function after a `/forceload add` can read and change blocks there at once). Entity commands and selectors (`@e`, `type=`, `nbt=`...) reach mobs too.
  Java gets vanilla's command tree for the player's level; Bedrock gets a matching command
  list with the names of items, blocks, mobs, effects, sounds and so on, and of this world's
  teams, objectives, boss bars and functions, which are told again when they change. RCON
  speaks vanilla's protocol.
- Late ticks are made up for as in vanilla (`game/sim/clock.rs`): what a large `/fill` or a slow
  plugin held up is run right after each other until the game is on time again. Only a game that is
  more than two seconds behind lets ticks go, at most every 15 seconds, and the log says so
  ("Can't keep up!").
- Data packs and functions: packs in the world's `datapacks` folder (folders or zip files,
  with `pack.mcmeta` overlays, and a `filter` that takes away files of the packs below, vanilla's
  among them) are enabled like vanilla (level.dat `DataPacks`, new packs switched on). Their `.mcfunction` files run with `/function`, macros (`$` lines with
  arguments from NBT, storage, blocks or entities), `return`, `return run`, `execute if
  function`, function tags with `#minecraft:load` and `#minecraft:tick`, `/schedule` (saved
  in `scheduled_events.dat`), `/datapack` and `/reload`, within `max_command_sequence_length`.
  Recipes, loot tables, item modifiers, predicates, advancements, tags and structure
  templates come from the packs too, and `/reload` puts all of it in place or, when a file
  is broken, none of it. That goes for data packs in the plugins folder as well (`game/plugin_packs.rs`), whose
  files also change with `/plugins reload`: what is left for the next start is then found by comparing the
  files of `start_files::REGISTRIES` with those the server started with.
- What vanilla reads from data packs once, before the world opens, Flint reads then too
  (`game/sim/commands/start_packs.rs`, `data/start_files.rs`): world generation (noise
  settings, density functions, material rules, biomes, features, carvers, structures and
  their pools and processors, world presets), dimensions (the three and any number of a
  pack's own), dimension types, enchantments, paintings, jukebox songs, trims, banner
  patterns, damage types, villager trades, animal variants and the other registries.
  Joining Java players are told of the new entries exactly as vanilla tells them. Bedrock
  players get new biomes with their colours, and what a pack changes in vanilla's own (climate,
  colours, fog, sounds: `plugin/biome_looks.rs`); a pack's own enchantment is a line of text on
  the item there, its songs and paintings are shown by vanilla ones. A file that cannot be
  used stops the start with vanilla's report of every error, since half a pack would leave
  its mark on the world for good; `--safeMode` starts with vanilla's data alone. These files
  never change while the server runs: `/reload` leaves them alone. A live update brings the new ones and
  tells the games of those who are online again ([Live updates](live-updates.md#when-plugins-or-data-packs-changed)). `tools/parity/world_packs.py` makes the same pack worlds on
  vanilla and Flint and compares blocks, biomes and structures.
  What each of these files may hold is written down as tables, with every limit vanilla has
  (`game/entry_format.rs`, `game/enchant_format.rs`, `game/land_format.rs`,
  `game/env_format.rs`), and is checked before anything is made of them.
  `tools/parity/broken_entries.py` spoils one thing in each of thousands of files and compares
  which ones both servers refuse. What vanilla's own files, tags and items need and a pack
  took away or broke is missed in the same way. `tools/parity/load_packs.py` loads any number
  of whole packs, each alone, on both and compares which are taken and what the logs say of
  them; `tools/parity/gone_files.py` makes one for each of vanilla's files, which takes it away.
  What a pack's own enchantments do is read from their files too
  (`game/enchant_fx.rs`, `game/sim/enchant_effects.rs`, `game/sim/enchant_fx.rs`): every
  effect vanilla knows, with its conditions and level formulas. An item that carries one goes
  through these tables for all its enchantments; everything else keeps the built-in fast
  path, and a world without such packs never looks. `tools/enchantfx_bot.py` plays some
  thirty-five scenes with them on vanilla and on Flint, to compare. Damage types are an open
  list in the same way (`game/damage.rs`): vanilla's come first, a pack's own follow, and what
  a blow does is decided by the damage type tags, which packs may change
  (`tools/damage_bot.py` plays nineteen scenes on both servers).
- What an item component, a text or a dialog has to look like is written down once, as tables
  (`game/component_format.rs`, `game/dialog_format.rs`) for a small reader that works like
  vanilla's codecs (`game/codec.rs`): it gives the value as vanilla would store it, or what
  vanilla says is wrong with it. Commands, data typed into `/summon`, `/data` and `/setblock`,
  loot tables, trades and recipes all go through it. The components every item comes with are
  in `assets/item_components.z` (made by `tools/gen_item_components.py` from vanilla's
  reports), so item tests see them too (`game/component_tests.rs`).
  `tools/parity/item_values.py` types thousands of right and wrong values on vanilla and on
  Flint and compares every answer.
- Plugins bring data pack files too (`game/plugin_packs.rs`): each plugin's are a pack
  `plugin/<id>` right above the vanilla one, and may be merge patches that change a part of
  a file. They are collected before the packs are read, so world generation can come from a
  plugin. A patch for one of the world's own dimensions is applied to the saved entry as the
  world opens (`world/dimgen.rs`) and not saved. The packs stand in the order the plugins
  start, and `plugin_packs::clashes` finds the files and keys two of them set differently.
- Three keys of Flint's own in world files; vanilla passes over them. A jigsaw structure with
  `"flint:level_ground": {"radius": 40, "max_difference": 12, "max_step": 6}` starts only where
  the ground within that many blocks of its middle differs by no more than that many blocks in
  height, and by no more than `max_step` between places six blocks apart, so not at the edge of
  a cliff, and lies under no more than `max_water` blocks of water (the last two may be left
  out); its set then tries its other structures, as when the biome is wrong. It
  looks at the heightmap of `project_start_to_heightmap` (`WORLD_SURFACE_WG` without one).
  `/place` does not ask for it. Another key of a jigsaw structure, `"flint:even_ground": {"max_slope": 0.34, "max_change": 7,
  "stairs": "minecraft:cobblestone_stairs", "bridge": "minecraft:oak_planks", "posts":
  "minecraft:oak_log"}`, fits a village to hills (`structure/even.rs`): its `terrain_matching` pieces,
  the streets, get heights of their own that climb no more than `max_slope` blocks in one, with
  `stairs` where they climb; the ground is cut to streets and houses, and filled up by no more than two
  blocks; where the land falls away further, streets go over it on `bridge` and all stands on
  `posts`. Nothing is built where the land lies more than `max_change` blocks higher or lower. The
  last three may be left out. It takes the place of the beard of `terrain_adaptation`, which must not be
  `none`, and is passed over in land that a plugin makes. A structure set's placement takes `"flint:exclusion_zones"`, a list
  of more zones like vanilla's one `exclusion_zone`.
- Dimensions (`world/dim.rs`) are a list settled as the world opens, with 64 places behind
  it for worlds that plugins make while the server runs. Everything that differs
  between them (sky, weather, night, build heights, beds, portals, coordinate scale) goes by
  the dimension's type, and each has its own chunks, border, force-loaded chunks and saves.
  Bedrock clients are told of a pack's dimensions as they join (DimensionData), each with its
  own heights and clouds, and numbered from 1000 as Mojang's server does it. Such a dimension
  always has the overworld's sky, so one that looks like the Nether or the End is still shown
  as that one, and a player going between two that are one to the client passes through a
  third for a moment.
  `tools/packdim_bot.py` (Java, the same output on vanilla) and
  `tools/bedrock_tests/bpackdim.js` walk through a pack's dimensions.
- Structure blocks on Bedrock: the screen's Export button gets the box in Bedrock's own format
  (`bedrock/structure.rs`: blocks, the water they stand in, what lies in them, entities), laid
  out as Mojang's server does it, which loads the files. Its Detect button looks for corner
  blocks among the block actors the client has, so those come with the chunks.
  `tools/bedrock_tests/bstructblock.js` presses the buttons.
- Heights: a chunk has room for the lowest and the highest any dimension reaches
  (`world::min_y()` and `height()`, settled with the dimensions). The 24 sections of vanilla's
  overworld lie in the chunk itself and only what goes beyond them is stored elsewhere, so
  an ordinary world costs what it did with fixed heights. Game code asks the dimension
  (`Sim::in_height`, `Dim::min_y`, `Chunk::at`, `Chunk::top`), never the room. A chunk packet
  leaves out the light of open space far from any block where a Java client works it out by
  itself: a chunk of a world 4064 blocks tall takes 12 KB. A Bedrock client is sent the part
  that fits: its own three dimensions have fixed heights, and a pack's reach from -512 to 512
  at the most. `tools/tallworld_bot.py`
  builds at both ends of such worlds, with the same output on vanilla.
- World types (`level_type`): any world preset, vanilla's or a pack's, the debug world with
  every block state among them.
- The default game mode is survival, on easy difficulty, with PvP on.
- Plugins: WebAssembly plugins in Flint's own format ([`plugin-sdk/`](../plugin-sdk)). Drop a
  `.wasm` file into `plugins/` and it works for Java and Bedrock players alike, with nothing
  installed on their side: plugin commands appear in both editions' command lists, and
  messages, titles, items, mobs, blocks, sounds and particles reach each edition as its own
  packets. Plugins handle more than a hundred kinds of events, many of them cancellable: logins, chat,
  commands with tab completion, what players do (blocks, items, movement, sneaking, game
  modes, dimensions), mobs spawning, being hurt and dying, explosions, and blocks changing
  by themselves (growth, fire, fluids, redstone), which goes through one check at the
  single place every block change passes. They can read and change players, inventories,
  entities, blocks, containers, time, weather and game rules, keep data in a store of their
  own, schedule timers and send each other messages. A plugin can also add items of its own
  with a name and a picture: Flint builds a resource pack per edition from them, makes them
  real items on Bedrock (the pack travels over the game connection) and offers Java players
  a pack it serves on the Java game port itself, so no web host or second port is needed.
  Blocks of its own work the same way (cubes with their own textures, hardness, tool,
  light and drops, or blocks drawn with a model, half a block high or as thin as a rod).
  In the engine each is a block like any other, with its own rows in
  every block table, so digging, pistons, explosions, light, mobs and saving need no
  special cases. Bedrock players get them as real blocks. A Java game cannot learn new
  blocks, so each is sent as a note block state the game does not need (real note blocks
  are sent as 25 of the 1,350 states, which is all their look depends on), or, for a block
  light goes through, as a leaf state (28 per kind that all look alike, so real leaves of
  that kind are sent as one of them). A smaller block is sent as a state of a vanilla block
  with just that outline, since the player's game walks against the shape it knows: a
  waxed lightning rod's (which looks the same without the wax, so real ones are sent as
  bare ones) or a sculk sensor's (which looks the same whatever its power). A plugin's plant
  is sent as one of 72 states of vanilla plants that all look alike (a sugar cane's age, a
  sapling's stage, most of a tripwire's), which players walk through and break at a touch, as
  they do the plant; its item is a flat picture on both editions. Where plugins have more blocks
  of any shape than there are such states, those with the most looks are all sent as the first of
  them, of which the pack then draws nothing, and each has an item display that holds its look
  (`src/java/conn/apart.rs`): only Java players are told of it, only while other blocks do not shut
  the block in, and it stands beside a solid block, since the client draws an entity in the light
  at its feet. Moving structures' parts go the same way. A display can turn a model as a block state
  does, but not the pictures back on it, and a wall has 324 states: so stairs, fences, walls and
  panes are one item each, put together from all the pieces the shape can have, and the stack says
  which are there (`src/plugin/pieces.rs`). Stairs and slabs of a plugin
  have vanilla's states and go through vanilla's code for placing, corners, merging and water
  (they are read as a vanilla block of the same form, `Shape::kin`), and are sent as waxed cut
  copper, whose real blocks are sent without the wax, which looks the same: room for four kinds
  of each. Doors, trapdoors and fence
  gates go the same way: whether one has redstone power changes nothing in its look, so each
  is sent as the powered states of a vanilla door that opens by the same hand and with the same
  sound (eight kinds of wood, four of waxed copper with power and without, one of iron), and
  the real ones as the unpowered. Fences and walls are sent as states of vanilla walls that
  their own rules never give (joined to one side, round a corner or three ways without a post,
  straight on with one side low and the other tall), which the pack draws as the plugin's, and
  one that joins nothing as a waxed lightning rod that stands: room for 16 of both together. Panes
  are sent as waxed copper bars, of which there are four kinds. What lies flat (sheets, pressure
  plates, rails: `src/plugin/flats.rs`) is sent as something nobody bumps into that lies as low: a
  weighted pressure plate that gives 2 to 15 (real ones are sent as giving 1, which looks the
  same) or a tripwire tied to its hooks that is powered or disarmed, 76 looks in all, and in water
  one of the 25 later ages of a kelp. Such a game takes a tripwire for gone at the first tap; it
  is told better, digs nothing for as long as that takes, and then waits for the server's digging
  as with any other block (`slow_tap`). It works out how a cart leans only on rails it knows, so on
  a plugin's slope the server says it. On Bedrock they are all blocks
  with a box, a geometry and a list of collision boxes for each state. The pack gives
  that state the plugin's model, and the server does the digging for the player with the
  block's real hardness. A Java game also lights its world itself and knows no light for a
  note block, so the server sends the light of a glowing plugin block, and sends it
  again whenever a block changes close enough for the game to take it away (it looks at
  the palettes of the chunk sections around a change, so this costs next to nothing, and
  nothing at all when no plugin block glows). Java players may also install the optional
  companion mod ([`companion/`](../companion), one file for Fabric and NeoForge, mixins only): the server sends
  every Java player a table of its plugin blocks while they join (a plain game drops it
  unread), the mod answers, and from then on the player's game treats each carrier state
  as the plugin block (hardness, tool, sounds, light, and its own shape where the carrier has another), so it digs it itself and the server
  only checks the time, as for any block.
  A plugin can add files of its own to both packs (`src/plugin/pack_files.rs`): Flint checks their
  paths and that JSON and PNG are what they say, its own files win, and of two plugins the first
  one counts (without a word in the log when both bring the same file, as plugins that share a
  library do). The Bedrock pack declares `pbr`, without which players cannot turn Vibrant Visuals
  on while they are on the server. Look settings, names with numbers, go to Java players on
  `flint:look` before they join; the companion mod puts them into its own shaders.
  A plugin can lay fogs of the pack over the biome's for one Bedrock player (`set-fogs`). A client is
  told all its fogs at once, so those of all plugins go together (`Host::set_fogs`), and the border's red
  one along with them (`src/bedrock/conn/border.rs`).
  Neither client can be told of light alone, so a plugin's lights for one player (`show-lights`: the torch in a
  hand, a burning mob) are the game's own light block, in air and still water only, and the client
  works the light out (`src/game/mirage.rs`). The world knows nothing of them.
  Leaves move in the wind where a plugin wants it (`content.leaves-in-wind`, `src/plugin/leaves.rs`). Neither
  client can bend a block, so the packs give leaves pictures that move, made at the start from Mojang's own (which are
  neither in Flint nor in a plugin). A pack says once how fast that is, so for storms there are 14 more blocks
  (`src/data/leaves.rs`), which a player is shown in place of the leaves of some chunks (`show-storm-leaves`). On Java each
  is carried by the last spare state of its own kind of leaves, so that the biome colours it; blocks
  light goes through have 168 states of leaves for that reason, not 182.
  Grass, flowers and other small plants bend in it (`content.plants-in-wind`, `src/plugin/plants.rs`), the game's own
  (`src/data/plants.rs`) and plugins'. Here the rows of the picture are pushed aside, the further the higher they are over the
  root, and the leans of a round are in the picture once each, with a list of their order. On Java the models of
  the plants point at these pictures, so that items and flower pots keep the still ones. No blocks stand in
  for them in a storm: Java pushes each plant aside by its place and its kind of block, so one in place of
  another would jump, and the states to spare are what plants of plugins are made of.
  Pictures of the game's own blocks can be made to glow in Bedrock's Vibrant Visuals (`content.glowing-pictures`,
  `src/plugin/glowing.rs`), as Mojang's maps for lava say it does not. A pack's texture set can only name pictures of the
  same pack, so the picture goes in as well, made at the start from Mojang's own.
  Lines, boxes, circles and words that a plugin draws for one player (`draw`) are taken apart into straight
  lines of up to 32 blocks for both editions (`src/game/drawing.rs`). A Bedrock client has lines of its own
  (PrimitiveShapes). For Java each is a block display, stretched and turned, whose entity stands above the
  world: there the client draws it whether or not it has looked at that part of the ground
  (`src/java/conn/drawings.rs`).
  Where a plugin wants it, players see their own body when they look down
  (`src/plugin/own_body.rs`). Bedrock draws only a hand in first person, with a model that hangs
  on the camera, so the pack adds a body without head and arms to Mojang's file of the player and
  turns it back by as much as the player looks down. That model wears no armour and a pack cannot
  ask what is worn, so the server tells each client in variables of its player, by `AnimateEntity`
  (again every five seconds, as the game may make the player anew). Java's game draws the player
  itself: the companion mod only lets it, and hides head and arms.
  Where a plugin or data pack wants it, Java players walk into the Nether with no loading screen
  (`dimension_crossing` files; `src/java/stay.rs`, `src/java/conn/stay.rs`). Every respawn packet puts that
  screen up, so the plain game gets none: it stays in the Overworld as far as it knows, the Nether's chunks
  are fitted into the Overworld's height as they are sent (four empty sections below, four above), and
  biomes carry what the dimension type says about fog and light. The old land goes once the new land
  around the player is ready. A game with mods needs the right name of the dimension: it changes as ever,
  and the companion mod leaves the screen out. [`tools/stay_bot.py`](../tools/stay_bot.py) looks at every packet of it.
  For machines a plugin can follow a line to the first block or entity on it, put items
  into containers and take them out by the rules hoppers have, and show the cracks of a
  block it digs: a Java game is sent each of the ten steps, a Bedrock game moves the cracks
  on by itself and is told the pace that has them where the machine will be when its next
  step is due. A plugin block can hold items too: it then has a block entity whose type is
  the block's own id, saved with the chunk and never sent to clients, and goes through the
  same code as chests for screens, hoppers, comparators, commands and spilling. The plugin
  is told once a tick of the blocks whose items changed, in a fixed order. Text a plugin keeps
  on a block or an entity lies in the custom data vanilla's format has a place for in both
  (`flint:plugins`, one compound for each plugin), so saving, `/clone`, `/data` and moving
  structures take it along with no code of its own; a plugin block that only `keeps-data`
  has a block entity for it. Clients are sent none of it.
  What a player does on a screen is done on a copy first when a plugin wants to hear of it: what
  is different then is what the plugin is told, and only what it allows is done for real
  (`src/game/sim/plugin_screens.rs`). A screen works out what its grid or work block makes in
  the middle of a click, where nobody can be asked, so a result no plugin has judged yet stays
  away until the click is over, and is worked out again with the answer
  (`src/game/menu/judge.rs`). A Bedrock game works results out for itself: its request waits for
  the answer, and what it took for something else is sent anew.
  What goes on without a player's click is asked about where it happens
  (`src/game/sim/plugin_makes.rs`): a machine before the tick it is done in, a mob once the one it
  turns into is there (which gives everything back if it may not). What wears down while a player's
  own tick or a fight goes on is put aside, and worn down at their next tick by what plugins say.
  Enchantments of plugins' own become data pack files (`src/plugin/enchants.rs`), so that everything
  that knows a pack's enchantments knows them; only which of plugins' items they fit is kept beside
  that, as those share one item of the game's.
  A liquid of a plugin's own is a block with the states of vanilla's water (`Shape::Fluid` in
  `src/data/blocks.rs`), and each is a kind of fluid of its own to the code that has water and lava
  flow (`src/game/fluid.rs`, `src/game/sim/fluids.rs`). Clients draw no liquids but their own two, so
  it is a box with the picture on it (`src/plugin/liquids.rs`), with water inside where it is deep:
  players' games then swim by themselves, and the server takes it for water there too. A source has
  one level more than vanilla's, for when there is more of it on top and it has no surface.
  What hangs (`src/plugin/hung.rs`) borrows Java blocks one can climb, or that stick out of a wall:
  which blocks a player climbs on is a tag the server sends, so the block a rope is shown as is put
  into it (`data::java_blocks::tags_with_climbed`), and no real one is ever sent as that block.
  A moving structure is drawn as block displays, which no game stands on. One made solid
  (`game/sim/structure_solids.rs`) gives each Java player near it unseen shulkers in the places
  of the blocks close to them: their game takes those for ground and walls and walks on them by
  itself, with no answer from the server in between. The game does not take a player along with
  such ground, so the server does: sideways by pushes that make up for the friction the game
  takes off, up by dead shulkers round the player's legs that open by as much as the floor rises,
  down likewise. Each tick's news go in one bundle with a ping, whose answer says which tick the
  game had seen when the player took their next steps, so a slow connection does not blur where
  they stand. Bedrock's blocks are entities that can be stood on, and players there are taken along
  by their speed. Mobs and items see the structure's boxes among the world's when they move.
  A mob that looks for a way sees the structures' blocks among the world's, each where its middle is
  nearest to; one that stands on a structure looks for it over that one's own blocks with the world's put in
  around them, and that way goes along with it (`src/game/mob/ways.rs`).
  Clients draw entities only so far (Java's game is sent a structure within 160 blocks, and
  Bedrock's is said to draw entities up to 64 to 90 blocks), but blocks to the end of their view.
  So from further away a player is shown a structure as blocks, which only their game knows, where
  the world has air (`game/shade.rs`): standing the nearest way blocks can, and moved on once a
  second, or every two for more than 500 blocks. One that was put away with its chunk stays in
  sight where it was last; that is kept in `data/minecraft/flint_structures.dat`
  (`game/sim/structure_shades.rs`).
  A block can
  have properties of its own (`lit`, `age`) beside the way it is turned, with pictures, a
  model and light for each value: they are states like any other in the block tables, one for
  each way to combine the values (`blocks::Stand::value` numbers them), each
  with a carrier of its own on Java and a permutation of the block's definition on Bedrock.
  A block that can stand in water has each state twice, as vanilla's do: in water it borrows
  a carrier that is in water itself, so the Java game draws the water, while Bedrock gets the
  same block with water as the second block in its place.
  A plugin also says what it wants on a player's screen without knowing the edition. A
  form (a menu of buttons, a yes-or-no question, or fields to fill in: text, a switch, a
  choice, a slider) is sent as a Bedrock form or as a Java dialog built for that one
  form, and the answer is checked against the form it belongs to before the plugin
  hears it, the same answer from both editions. A player has one form at a time. What
  plugins put into the server's menu (`plugin/server_menu.rs`) a Java client has as a dialog in
  its registry, which it is told once, before it plays; the tags of dialogs, which can be told
  again, say whether the pause screen shows that one or a second one that asks the server for the
  menu as it is now (`java/conn/server_menu.rs`). A Bedrock client asks for the server's page when its
  settings are opened. The dialogs of data packs become forms for Bedrock players
  (`game/dialog.rs`: what a dialog says, its forms, what comes of an answer; `game/sim/dialogs.rs`: who has which
  open, and doing it), and those of Java's pause screen entries in that menu. Lines of the chat with words to click on
  become such forms too (`game/dialog/lines.rs`, `game/sim/chat_buttons.rs`), and so do Java's screens of advancements
  and statistics (`game/dialog/progress.rs`, `game/sim/progress_screens.rs`), which are in that menu as well. Boss
  bars, a sidebar (an objective of its own that takes the scoreboard's place for that
  player and gives it back) and the text around the player list are per player, and a
  change sends only the parts that changed. An item menu is a chest screen whose slots
  belong to the screen, not to a block: every slot is look-don't-touch in the same
  click rules all screens use, so a click moves nothing and is told to the plugin
  instead (a Java click by its button and mode, a Bedrock item stack request by what
  it reaches for). Slots the plugin opens go by a chest's rules, with the plugin's list of
  what goes in (`game/sim/plugin_slots.rs`). Before anything leaves a slot to take from, the
  click is tried on a copy of the screen; the plugin is asked about what would go, and only
  then is it done, if it still takes the same. What such slots hold can be a stash
  (`plugin/stash.rs`): items under a name, in memory while somebody looks at them, written on
  a thread of its own when players are saved (the autosave, somebody leaving), which leaves
  little for a crash to double or lose between the two. A Bedrock game opens a chest screen only on a chest it can see, so
  that one client is shown a chest above the player's head (two for six rows), the
  screen opens once the client has answered a latency probe sent after it, and the
  world's own block is shown again when the screen closes. A toast is a packet of its
  own on Bedrock; the Java game shows toasts only for its own events, so there it is an
  advancement that is added, completed and removed again in two packets (the toast
  keeps what it shows). A book is a written book the Java player's hand is shown for
  the length of the open-book packet. Bedrock opens books only from the player's own hand and on
  a lectern, so that client is shown a lectern the way it is shown a menu's chest, with the book in what it is told of
  the block; the page it turns to comes back to it the same way. An icon is a private-use character (from
  U+E300, the same on both editions) that the packs give a picture: a font provider on
  Java, a glyph sheet on Bedrock, so text with icons is the same text for everyone.
  Each plugin has a SQLite database of its own (built into the server), opened the first
  time it is used, in a file outside the plugin's folder: statements run on the game
  thread with an interrupt tied to the plugin's time limit, the file has a size cap,
  results a size cap, a transaction left open at the end of an event is rolled back, and
  an authorizer refuses whatever reaches past that one file (`ATTACH`, `VACUUM INTO`,
  temporary tables, extensions, the `PRAGMA`s that change how it is kept). What is written goes to a
  log, and a thread moves that into the file (`plugin/db_log.rs`), for this flushes both to the
  disk: the game waits for one flush of a few bytes in some megabytes written. A plugin that is new
  while the game runs gets its file from the thread that loads plugins. Web requests
  go only to the hosts the owner lists per plugin in flint.toml: a request is checked and
  numbered on the game thread, travels on a thread of its own, and its answer is handed
  to the plugin by the plugin clock, so the game never waits for the network. The name
  is looked up once and the connection goes to the addresses that passed the check, a
  host matched by a `*` pattern may only be an address out on the internet, and redirects
  are handed back instead of followed, so a wide pattern or a redirect cannot lead a
  plugin into the owner's own network. Web sockets go by the same rules (`plugin/sockets.rs`):
  one thread looks after all of them, what comes in waits in a channel for the plugin clock,
  and a full channel stops the reading, so a service that talks faster than the plugin
  listens is slowed down.
  Recipes: a plugin's recipes (shaped and shapeless crafting, the four cooking blocks,
  the stonecutter) are written as vanilla writes its own and read by the same code after
  vanilla's, so every crafting grid, furnace, campfire and stonecutter treats them alike;
  an ingredient that is a plugin item matches that plugin item only, not the carrier all
  plugin items share. Bedrock clients get them in CraftingData with the plugin items
  under their own ids; a Java client works nothing out but the stonecutter's list, which
  gets the plugin's cuts at the end of `update_recipes`. Java's recipe book has an entry
  for each (`game::recipe_net`), with plugin items shown as themselves. The client counts
  what can be made by vanilla items, so any plugin item may make an entry look possible;
  the server, which fills the grid, tells them apart and answers with a ghost recipe when
  something is missing. Plugin recipes have no advancements: a player learns one on first
  getting something that goes into it (one of its plugin items, if it takes any), or from
  a plugin (`learn_recipe`).
  Food, tools and armour: a plugin item that is one of these has item facts of its own
  (`plugin::item_uses`), made from the vanilla item it is modelled on (the iron pickaxe
  for an iron-tier pickaxe) with the plugin's numbers, and `ItemStack::info` hands them
  out for its stacks, so eating, digging, hitting, armour and wear run through the same
  code as for vanilla's items. The name and Bedrock ids stay the carrier's, so the item
  is never saved or matched as that vanilla item (a smithing table's trims go by
  `ItemStack::acts_as`, so they take armour that works like vanilla's). Java clients get the components
  vanilla's items carry for the same thing (`food`, `consumable`, `tool`, `weapon`,
  `equippable`, `attribute_modifiers`, `max_damage`, `enchantable`), made once per item
  and added to the stack as it is sent, not saved with it; Bedrock clients get the
  matching components in the item list and, for armour, an attachable in the pack.
  Armour with a look of its own (`worn-look`) brings its picture: Java gets an equipment
  asset of its own in the pack (`assets/<plugin>/equipment/<item>.json`, with a second
  picture for babies, whose model has another layout) and Bedrock an attachable that puts
  the picture on the armour geometry. Undead mobs wearing a head piece that does not shade
  (`shades: false`: masks, hair) burn in daylight as if bare-headed. Mobs wear what
  `set-equipment` gives them through the same slots as vanilla gear, so both editions
  see it, it wears down, and it drops by the slot's drop chance.
  Shields (`plugin::shields`) block through vanilla's own code (`game::sim::shield`) by the
  plugin's numbers. Java clients get vanilla's `blocks_attacks` and `equippable` with these
  numbers and an item model of the two boxes that the game's code draws a shield with, put
  into the hand by vanilla's own model files (`item/shield`, `item/shield_blocking`). (In the
  holder's own view a Java client tilts whatever blocks and is no shield to it, as it did
  blocking swords; the raised model's places undo that.) Bedrock
  clients raise nothing but vanilla's shield by themselves: an attachable puts the game's
  shield geometry with the plugin's picture on the arm, and the server has it up while they
  sneak. `on-shield-block` is asked once the blocked amount is known, before the shield wears.
  A player who is held still (`hold-still`) keeps telling the server which keys are down. A
  Java client walks, jumps and swims by its attributes, so those get modifiers that leave
  nothing (`flint:held_still`), and flies by the abilities, whose walking speed of 0 also
  keeps it from narrowing the view as for a slow player. A Bedrock client is sent input
  locks for the stick and the jump key (`UpdateClientInputLocks`, bits as Mojang's server
  sends them), and the stick is then read from the raw one at the end of its input.
  Items held in use (`held`) are to the engine like food that takes an hour and restores
  nothing: Java clients get a `consumable` with the pose and no sound, `use_effects` for the
  walking speed and an item definition that picks a picture by `use_duration`; Bedrock
  clients get `use_animation`, `use_modifiers` and one picture. `game::sim::plugin_items`
  tells the plugin when such an item is let go, and how long it was held. Every plugin item
  is a cooldown group of its own, by its id, on both editions, so one resting does not
  show on the others, which are the same carrier item to the client. What a plugin shoots
  is vanilla's own projectile, started where and as straight as a player's or mob's shot.
  Permissions: a plugin declares rights of its own (`gems.give`) with a default operator
  level, and its commands may name one instead of a level; the owner gives and takes
  them per player and per group with `/perm`, kept in `permissions.json` (groups inherit
  from groups, the most specific entry wins, a refusal beats a grant at the same place).
  Each player's command list, on both editions, shows exactly the plugin commands they
  may use: players whose permissions change nothing share one tree, and the others get a
  tree for the set of commands that differs, made once and kept for the next player in the
  same place. Vanilla's commands have nodes too (`minecraft.command.<name>`, an alias
  sharing its command's, the default being vanilla's level): a player whose permissions
  give or take one reads their commands with a copy of vanilla's tree whose top-level
  levels are changed (0 given, 5 taken), so `/execute run` and completion follow it,
  and their client is sent the same copy. `minecraft.command.selector` gives or takes `@a` and
  the like inside commands.
  A plugin can say how its commands are written (`src/plugin/typed.rs`): the forms become nodes of
  the same tree, so Java clients draw and complete them, Bedrock clients get them as overloads, and
  Flint's own parser reads them; the plugin gets players, places and items instead of words
  (`game/sim/plugin_commands.rs`). Data packs' functions are read before plugins start: one that
  misses a plugin's command waits and is read again once the plugins have added theirs. Functions and
  command blocks were written for the game's own commands, so there these go before a plugin's of the
  same name. `/plugins` and `/perm` have forms of the same kind, all but the list for level 4 only.
  Marks a plugin puts on a player's locator bar (`game/sim/plugin_marks.rs`) are waypoints like
  those of players, with ids of their own and always an exact block: the client works out the
  direction. A mark's icon is a waypoint style in the Java pack and a texture named to the client on
  Bedrock (`plugin/marks.rs`).
  Scenes (`game/scene.rs`, `game/sim/plugin_scenes.rs`): the server knows where a player's camera is
  at every tick. A Java client looks through an empty item display that only it was told of, moved
  every tick, and takes itself for a spectator meanwhile, which hides the hotbar and the hand
  (`java/conn/scene.rs`); a Bedrock client gets one `CameraInstruction` for each flight. What the
  player's body does in a scene is dropped as it comes in (`only_watches`). A colour over the screen is
  Bedrock's own camera fade, and on Java one enormous character of a font in the pack, as the title of
  a blank boss bar, sent again for each of its 32 strengths (`plugin/pictures.rs`).
  What a player sees brought nearer (`game/zoom.rs`, `game/sim/plugin_zoom.rs`) is a `CameraInstruction`
  with an angle on Bedrock. A Java client works its angle of view out from how fast the player is beside a
  usual speed that the server sends with the abilities, and uses that number for nothing else: with the
  right one the view is as narrow as wanted. Who looks through a spyglass sees ten times as near whatever
  the server says, so a weaker one is another item in that player's game, with the same look, name and pose,
  and a rim that shows while it is in use. The connection puts it in and takes it out again
  (`Play::spyglass_view`, `zoom::undisguised`); the game itself only ever has the spyglass.
  Pictures behind the items of a plugin's menu (`plugin/menu_pictures.rs`) are, on Java, characters
  of a font at the start of the title, and on Bedrock marks nobody sees there, which a
  `ui/chest_screen.json` of ours looks for: it lays the screen out as Java's, so that one picture
  fits both. A plugin's own file of that name becomes a part of it.
  Land put back as it was (`world/renew.rs`, `game/sim/plugin_renew.rs`) comes from a second
  generation pipeline that neither sees nor touches the world's own chunks. Its two threads give way
  to all others. Some chunks a tick go in as any change of blocks does: plain blocks a section at a
  time, the others one by one.
  A mob that is somewhere else at once (an enderman, a shulker, a dog after its owner) does so in its
  own turn, maybe on another core, where no plugin can be asked. If one listens, whatever others see
  and hear of it waits (`game/mob/teleport.rs`): after the turn the mob is put back, the plugin is
  asked, and then all of it happens or nothing. A villager's job goes the same way.
  What the game counts of a player and what comes and goes among their items is gathered while the
  tick runs and told once it is over (`game/sim/plugin_counts.rs`).
  Times of the day (`fri 20:00`) go by the clock on the wall (`wall.rs`), looked at once a second for plugins that
  gave some (`plugin/alarms.rs`), also while the empty game rests. What a machine slept through
  is left out. A played test has a wall clock of its own, which goes with the game's ticks.
  A furnace asks plugins for each piece of fuel, and one that may not burn it asks again after five seconds, not in
  every tick (`game/sim/plugin_yields.rs`).
  A picture that fills the screen may be a hundred kilobytes and change ten times a second, so none of
  them waits in line behind another. A Java client is asked for a word (a ping) after each and gets the
  newest when it has answered; on a long line as many are on their way as fit on it
  (`java/conn/full_picture.rs`). For Bedrock the connection knows what still waits in it
  (`room_for_picture`). When a plugin crashes, what it had on screens goes (`game/sim/plugin_fallen.rs`).
  A disguised player (`game/disguise.rs`, `game/sim/plugin_disguises.rs`) is a mob to every other
  client: one that is in no world, copied from the player once a tick and told by the same code as real
  mobs (`game/mob/track.rs`), under the player's own entity id. So clicks and blows on it reach the
  player by themselves, and clients pass over what they hear of a player's body that they do not have.
  A skin that a plugin gives a player (`game/sim/plugin_skins.rs`) takes the place of their own in what
  joining clients are told of them, and `PlayerSkin` tells those who are here. Lookups and signing run on
  other threads. A Java client reads its own player's skin once for each body, so it gets a respawn
  packet that keeps everything, and then all that is known of the player again. Unsigned skins are worn by
  such a stand-in, for Java clients alone.
  A mob of a plugin's own is one of the game's mobs with the plugin's id beside it
  (`game/mob/own.rs`). One with a shape of its own (`plugin/shapes.rs` reads what Blockbench
  exports) is an entity type of its own to Bedrock clients, which the pack Flint builds draws
  and moves; the server names the movement in two entity properties. A Java client is told of a
  mob nobody sees and of an item display riding it for each bone (`game/mob/body.rs`): the
  server works out how the bones stand, sends each the pose it will have in 2 to 20 ticks, as
  far ahead as a straight glide stays within 0.03 blocks of the real movement, and lets the
  client glide there. A bone that stands still costs nothing, nor does a mob no Java player
  sees.
  An event no plugin handles costs one bit test. Each runs sandboxed: memory cap, time limit per
  event, no network but what the owner allows it in `[plugins.network]`, no files outside its folder
  and its database. A plugin that crashes is
  disabled and the server carries on. `/plugins` lists them and `/plugins reload` reloads them.
  `/plugins reload changed` (also what switching, updating and watching the folder do) starts only the
  plugins whose file or switch changed, and those that need them (`src/plugin/runtime/renew.rs`). The others keep
  their instances, which move over into the new runtime with their memory, timers and lines. What a
  plugin did to players that ends with it is written down as it is done (`src/plugin/deeds.rs`: the last
  one to do a thing owns it), so that only this is undone (`src/game/sim/plugin_fallen.rs`), also when
  one crashes.
  A clock runs during each call (`src/plugin/times.rs`): `plugins times` on the console adds up the last
  1,200 ticks, and a plugin that waits for another one's answer is not charged for it. For a close look
  (`plugins times <plugin> <seconds>`, `src/plugin/runtime/closely.rs`) a second clock moves the engine's
  epoch on every millisecond; where the plugin can be stopped next, its stack is read. The time the server
  works for it is told apart by wasmtime's hook around such calls. A plugin nobody looks at has no hook.
  The number from 1 to 10 for how heavy a plugin is comes from its author, in a part of the file of
  its own outside the API (`src/plugin/impact.rs`).
  `/plugins find`, `get`, `updates` and `update` (`src/plugin/updates.rs`) ask GitHub or a web
  site on a thread of their own, and load, check and compile the file there; the game only moves
  files and keeps the version before. `find` asks GitHub for projects with the topic `flint-mc-plugin`.
  Packs are read by a second Flint before they are installed (`updates/starts.rs`), since land that cannot be read stops the next start. Addresses a plugin or a list names lead out into the internet
  by https and nowhere else.
  What a plugin may ask for beyond the game itself (commands, bans, operators, settings) is read from
  the calls its file imports, and `/plugins forbid` refuses it at the call (`src/plugin/powers.rs`). The builders
  for JavaScript and Python import only what the plugin's code names; of a script Flint reads it itself.
  What an owner can set about a plugin is named in its description of itself. Flint
  (`src/plugin/config.rs`) writes `plugins/<id>/config.toml`, checks it line by line, changes single values
  without touching the owner's remarks, and looks twice a second whether a file was saved.
  `/plugins settings` (`src/game/sim/plugin_config.rs`) shows the same as forms. `/plugins menu`
  (`src/game/sim/plugin_menu.rs`) does with buttons what the other words of `/plugins` do.
  Which plugins run together, and in which order, is worked out by Flint
  (`src/plugin/fit.rs`) from what each says about itself: the plugins it needs or can use
  with their versions, what it does not go with, what it offers, and whether it wants to be
  asked first (protection) or last (logs). A plugin whose needs are not met stays off with
  the reason and what to do about it, and the rest run. The plan is made from the files alone, so `/plugins check` can say what a changed
  folder would do. A plugin can make a world while the server runs (`world/made.rs`,
  `game/sim/plugin_worlds.rs`): it takes one of the spare places in the list of dimensions,
  what it is made of is written to `data/flint/plugin_worlds.json` in the form a data pack
  has it, and its generator is set up on a thread of its own, so nobody waits. The reader of
  a dimension's facts takes no lock: each place points at facts that are never changed or
  freed, and everything worked out from them once (`dim::PerDim`) carries the number of the
  world it was worked out for, so a place that is used again never shows what the last one
  had. A world a plugin removes goes between two ticks, when nothing of the game is in the
  middle of anything there; its files are first moved aside in one step, so nothing
  of it is ever in a new world of that name, wherever the server is stopped. Worlds are
  numbered as they are made, and a player's save has the number beside the name: whoever
  left in a world that is gone is not put into the next one of its name. A world can be a
  copy of another (`world/copy.rs`): the game writes down what it has of the first, and the
  new one's thread copies the region files one by one, each while nobody writes in it, so
  the first goes on meanwhile. The thread that keeps the entities copies theirs, after which
  each gets a UUID of its own. Until all of it is there the list says so, and a server that
  stopped in the middle throws the half away. Chunks a plugin holds are force-loaded chunks with the
  plugin's name beside them, and are not saved as such.
  Commands go by `/<plugin>:<name>` as well, so a name two plugins want is
  never lost. Blocks of a plugin that is not there are kept: a chunk holds them as bedrock
  beside a list of what they were (`src/world/missing.rs`), and saving writes them back
  under their own names.
  Turning a plugin's WebAssembly into code for the processor takes about 0.7 s, so the result
  is kept in `cache/plugins` (`src/plugin/compiled.rs`): a plugin that has not changed is
  ready in milliseconds, and its code is mapped from the file, so what it never runs takes no
  memory. A kept file's name holds a sum of what it was made from (the plugin, wasmtime's
  version and settings, the processor's features) and one of what is in it, and it is used
  only when both are right. It runs outside the sandbox, so the folder is not the one plugins
  are put into or can write to. A reload makes the plugins ready on a thread of its own
  while the game and the old ones go on; only the change from the old to the new ones
  happens between two ticks.
  Plugins built for an older version of the plugin API go on running (`src/plugin/older.rs`). To
  WebAssembly a record with one more field is another type, so before such a plugin is made into
  code, Flint puts two small components round it: one takes the plugin's calls and passes them to
  the server, the other takes the server's events and passes them to the plugin, and each turns the
  one version's types into the other's, field by field and case by case. They are made on the spot
  from the types the plugin's file names and those of `plugin-sdk/wit/flint.wit`, where a comment
  says what a new field is to older plugins if it is not simply off, none or empty. Functions that
  are the same in both versions, which most are, go past the two and cost nothing extra. The rest of
  the server, and the kept code, know only plugins of this version.
  Plugins in Java and Kotlin come from TeaVM, which makes no component but a module that expects a
  browser's JavaScript around it, with objects that the WebAssembly engine looks after. The SDK
  (`plugin-sdk/java`) makes the classes of the API and the code that takes them apart into numbers out of
  `flint.wit`, and puts the text of that file into the plugin's. As such a file is loaded, Flint makes a
  component of it (`src/plugin/java.rs`): the clock, `Math` and the like become calls of its own, and what
  really needs a browser is refused with its name. It also has the module count the bytes of its
  objects, and gives them more room as soon as those in use fill half of it. The engine by itself would
  wait until nearly nothing can be freed, and spend a plugin's whole time on looking for it.
  A single `.js` or `.ts` file runs without being built (`src/plugin/scripts.rs`): Flint has one component in it that holds the
  JavaScript engine and the SDK (`plugin-sdk/js/scripts`), whose machine code all scripts share. The first instance of a
  script asks for its text, rewrites what the engine does not have by itself (`import`, `await`, TypeScript's types) without moving a line, and
  hands the result back to be kept, so that the others and the next start of the server begin with that.
  A pack for Java's game in the plugins folder (`.zip`) is run by the same component, which only says what it is called
  (`plugin-sdk/js/scripts/pack.js`). Its files never pass through that: `src/plugin/packs.rs` unpacks them, and
  `src/plugin/java_pack.rs` makes those for Bedrock of them, with the table of names in `src/plugin/repaint.rs`. What the game
  itself has at such a place comes from Mojang's samples, one file by one, and stays in the cache (`vanilla::bedrock::file`). A data
  pack in the same file (`data/`) goes to the files that plugins bring (`src/game/plugin_packs.rs`), and the
  words of such a pack to `plugin::languages`, where `Text` finds them for whoever's game does not know them.
  Where a plugin names one of the game's own pictures, it is put in as soon as the plugin's content is there
  (`src/plugin/game_pictures.rs`), so nothing after that has to know. A picture that moves is cut to its first one at the same
  place, and that PNG carries the whole column along in a chunk of its own, which only what writes the packs looks for
  (`src/plugin/moving.rs`): colours, cracks, icons and forms all see an ordinary picture.
  Plugins in C# hold .NET's runtime (Mono), which interprets them. `plugin-sdk/csharp/runner` makes one WebAssembly module of it
  and of what is between it and the server, in Rust, before Flint is built. The SDK's tool (`plugin-sdk/csharp/tool`)
  copies that for each plugin and puts into it the plugin's code, what that uses of .NET's libraries, and only those of the
  API's functions it calls. Memory for what the server hands over is taken from room of its own, as .NET may tidy up in between.

## Not done yet

The [to-do list](../TODO.md) has everything that is left to do, by area, with what is
being worked on now.

## Running and configuration

Download the [latest release](https://github.com/SiderealEmu/FLINT-MC/releases/latest) or the [development build](https://github.com/SiderealEmu/FLINT-MC/releases/tag/dev-build)
(the newest commit of `main` that passed every CI check) for your platform, or build it yourself:

```sh
cargo build --release
./target/release/flint            # first run writes flint.toml with defaults
```

Flint does not ship Mojang's game files. On its first start it downloads Minecraft's official
26.4.1 server jar from Mojang (about 65 MB, once, SHA-1 checked) and keeps what it needs from it in
`cache/vanilla-26.4.1/` (about 6 MB): the structure templates, the vanilla data pack (loot
tables, recipes, world generation) and the English text. The jar is not kept. To use a jar you
already have, set `FLINT_SERVER_JAR=/path/to/server.jar`; `FLINT_VANILLA_DIR` moves the cache.
The skins Java clients have built in are not in the server jar: the first time a Bedrock
player is to see one, Flint reads that picture (about 1 KB) out of the client jar at Mojang,
after its table of contents (3.5 MB, once). `FLINT_CLIENT_JAR` names a jar to take them from.
Resource packs that make their items from the game's own models need those as well, to be drawn for
Bedrock players: all of them come in one go (0.9 MB, once, `client-models.jsonl` in the cache).
Tests read the same cache, so the first `cargo test` downloads the jar too.

Players then join the server in one of two ways:

- **Java:** connect to `your-host:25565`. On the same network Flint also appears in the
  multiplayer screen, where the game scans for LAN games: it announces itself there like a
  world opened to LAN (multicast to 224.0.2.60, UDP 4445, on every network the machine is
  on). A firewall on the player's computer has to let UDP 4445 in. Multicast does not leave
  a container or a virtual machine with a network of its own (NAT); connect by address there.
- **Bedrock:** add a server with `your-host` and port `19132`. Flint also appears under
  LAN games (it answers LAN discovery on UDP 7551; another Bedrock server or game on the
  same machine can hold that port, and Flint then logs that it is not LAN-visible).

For players outside your network, forward port 19132 for **both UDP and TCP**. Bedrock
1.26.60 and newer connect over NetherNet: the game first asks the server for a connection
over HTTP on TCP 19132, then plays over UDP 19132. On its first start Flint creates
`nethernet-key.pem`, the key Bedrock games remember the server by: they ask the player once
whether to trust a new server, and again only if the key changes, so keep the file when you
move the server. To skip that question, serve the join endpoint over HTTPS by setting
`tls_cert` and `tls_key` to a certificate for the domain players type. Consoles on other
networks need that too ([Joining from a console](consoles.md)). Flint looks at the two files
every minute, so a renewed certificate is used without a restart; one it cannot use is logged,
and the one before stays in use.

Type any vanilla command in the console (`op <name>`, `whitelist add <name>`, `list`,
`stop`, ...). Set `FLINT_LOG=debug` for verbose logs.

`op`, `whitelist`, `ban` and their opposites know players who have never been on the server:
Java players' accounts are looked up at Mojang, as vanilla does, but the game goes on meanwhile.
Nobody can be asked for Bedrock players' accounts, so a Bedrock player has to try to join once:
the log then shows the line that lets them in. Names with a blank stand in quotes or not
(`whitelist add "Two Words"`). When a Java and a Bedrock player have the same name, the command
asks which one is meant: `java:Name` or `bedrock:Name` (a UUID works, too). `op` always wants
`bedrock:Name` for a Bedrock player whose name a Java player could have.

In a terminal the line you type stays at the bottom while the log runs above it:

- Tab completes commands, players, items and the rest of what a line can go on with. Where there
  is more than one way it lists them; more of Tab (or Shift+Tab) goes through the list.
- The arrow keys bring back earlier lines, also those from before the last start. They are in
  `.console_history`, which only the server's own user can read. A line that begins with a blank
  is not kept, and neither is what `plugins settings` sets, since that may be a password.
- The keys of other command lines work: Home and End (or Ctrl+A and Ctrl+E), Ctrl and the arrow
  keys for whole words, Ctrl+W, Ctrl+U and Ctrl+K to cut, Ctrl+Y to put it back, Ctrl+L for an
  empty screen.
- Warnings are yellow and errors red, unless the environment has `NO_COLOR`.

A live update takes along what you have typed so far. Where there is no real terminal (a service,
a pipe, most hosting panels), lines are read as they come and the log is nothing but lines;
`console_editing = false` makes it so everywhere.

### Logs

Whatever Flint says in the terminal it also writes to `logs/latest.log`, in the folder it runs
in. A new file begins with each start, each day (UTC, like the times in it) and after 16 MB;
the one before becomes `logs/2026-12-24-1.log.gz`. All logs together take at most 100 MB, then
the oldest go (`[log]` in `flint.toml`; `enabled = false` writes none). A live update goes on in
the same file. The logs stay on your machine. They hold players' names, IP addresses and chat,
so look through one before you share it.

If a disk is full or slow, the game does not wait for it: lines are left out instead, and the
terminal says so.

### When a port is taken

If neither Java nor Bedrock players could join because Flint cannot open its ports, it says
why and what to do, and ends with exit code 1. If only one edition's port cannot be opened, it
runs for the other and says so at the end of the start.

### Configuration (`flint.toml`)

A setting Flint does not know (a slip of the pen, one under the wrong `[section]`, a name of
vanilla's `server.properties`) is told at the start, with the one that was probably meant. With a
misspelled `white_list = true` or `enforce_whitelist = true` the server does not start, because
everybody could join. `/whitelist on` and `off`, `/setidletimeout`, `/difficulty` and
`/defaultgamemode` (these two when somebody types them, not when a function does) change their
line in the file, and leave the rest as it is.

A start without a `flint.toml` in a folder with a `server.properties` takes its settings over
(`src/config/vanilla.rs`): the lines that differ from Flint's usual ones go into the new `flint.toml`, the console names
them, and what can't be taken over is told as a warning. Later starts don't look at `server.properties` any more.

### Options at the start

`flint --help` lists them. Besides Flint's own (`--check-plugins`, `--measure`, `--backup` and its kin, `--new-plugin`,
`--test-plugin`) it takes every option of Minecraft's own server, read as that one reads them (one dash or two, `=` or a blank before a
value, as few letters as tell it from the others), so scripts and hosting panels made for that server work
(`src/start.rs`):

- `--port`, `--world` and `--universe` go before what `flint.toml` says, for this start.
- `--forceUpgrade` brings every chunk of an older world up to date before the start, on all cores; without it each chunk is
  when somebody gets there. With `--eraseCache` heights and light are left out, to be worked out anew.
  `--recreateRegionFiles` does the same and writes each region file anew, without gaps, packed as
  `region_file_compression` says (`src/world/optimize.rs`).
- `--bonusChest` puts a chest near the spawn of a new world. `--demo` is vanilla's demo: its world, and five days to play
  (`src/game/sim/demo.rs`). Bedrock's game has no pictures for it: its players read the same in the chat.
- `--safeMode`, `--initSettings` (makes `flint.toml`, and ends), `--pidFile`, `--nogui`. `--serverId` and `--jfrProfile` have nothing to do here.

What it does not know ends the start with a sentence that says so. `tools/parity/start_options.py` tries all of them on both
servers, and compares the region files they make of an old world.

A chunk that was saved without its light (vanilla drops the light of older worlds, and Paper marks its chunks as unlit) gets it
when it is loaded, together with what shines in from the chunks around it (`src/world/relit.rs`).

These are Flint's own settings and the most used of vanilla's. The other ones of vanilla's
`server.properties` (`spawn_protection`, `resource_pack`, `hardcore`, `enable_query` and so on) are
in the file under the same names with `_`, with comments that explain them.

```toml
motd = "A Flint server"
max_players = 100
fit_to_machine = true     # measure the machine at the first start, and choose what is left open ("auto", 0) from that
view_distance = "auto"    # chunks: the longest view any player is sent; each gets what their game asks for
simulation_distance = 10  # chunks around each player in which the world runs (vanilla's simulation-distance)
gamemode = "survival"     # survival | creative | adventure | spectator
difficulty = "easy"       # peaceful | easy | normal | hard
pvp = true
world = "world"           # world folder in vanilla format; point it at an existing Java world
level_type = "normal"     # terrain for a new world: normal (vanilla's) or flat
seed = ""                 # seed for a new world; empty picks a random one
generation_threads = 0    # terrain threads; 0 = as many as fit the machine
multi_core_ticking = true # mobs, redstone, fluids, the dimensions and parts of a world far apart use several cores when there is much to do; the world does the same either way
tick_threads = 0          # threads a tick may use then; 0 = as many as fit the machine (at most 12)
online_mode = true        # verify Mojang / Xbox Live accounts and encrypt; false for LAN or a proxy
cross_save = true         # players may link their Java and Bedrock accounts to have one save (/link)
enforce_secure_profile = true   # Java players' chat must be signed with their account's key
compression_level = 4     # 1-9; chunks are precompressed once, harder than this, so it mainly affects other packets
plain_buried_rock = true  # rock with nothing but rock around it is sent as plain rock: chunks get a third smaller, and nobody sees a difference
worker_threads = 0        # threads for the network; 0 = as many as fit the machine
op_permission_level = 4   # level /op gives (1-4)
white_list = false        # only whitelisted players may join
enforce_whitelist = false # kick the rest when the whitelist changes
console_editing = true    # a line to type in at the bottom of a terminal, with Tab and the arrow keys
broadcast_console_to_ops = true
broadcast_rcon_to_ops = true

[java]
enabled = true
bind = "0.0.0.0:25565"
compression_threshold = 256   # -1 disables compression (good on a LAN)
lan_visibility = true         # announce the server to LAN games lists (multicast, UDP 4445)
oldest_version = "1.20"       # the oldest Java version that may join, see docs/older-java.md
quick_join = true             # do not wait for answers that are known while a player joins
plain_high_air = true         # biomes that meet high above the land are only told to players who get up there; nobody sees a difference

[bedrock]
enabled = true
bind = "0.0.0.0:19132"        # forward UDP and TCP: NetherNet signals over TCP, plays over UDP
compression_threshold = 256
nethernet = true              # NetherNet (WebRTC), how Bedrock 1.26.60+ joins; RakNet stays on
quick_join = true             # send the land around a player who joins before their game asks for it
lan_visibility = true         # answer LAN discovery (UDP 7551, local network only) to appear under LAN games
split_screen = true           # let a console's extra split-screen players join
display_entity = false        # item displays by an entity of Flint's own (not seen on a device yet)
hull_entity = false           # ships and the like in whole pieces, not block by block (not seen on a device yet)
client_cache = false          # send only the land that a player's game has not kept from before (not seen on a device yet)
public_address = ""           # IPs to offer NetherNet clients (comma-separated); empty = the
                              # address the client reached plus the local address
tls_cert = ""                 # PEM certificate chain for HTTPS signaling (no trust prompt)
tls_key = ""                  # its private key

[combat]                  # one set of fighting rules for both editions, see docs/combat.md
rules = "java"            # java | bedrock; single rules (attack_cooldown, sweep_attacks,
                          # weapon_damage, critical_hits, knockback) can be set on their own
entity_reach_buffer = 3.0 # blocks past a player's own reach a hit still counts (lag)
block_reach_buffer = 1.0  # the same for breaking, placing and using blocks
bedrock_cooldown_indicator = "actionbar"   # dots for Bedrock players without the look: actionbar | title | off

[anticheat]               # undoes what no honest game does, see docs/anti-cheat.md
enabled = true
movement = "correct"      # correct | watch (only log) | off
combat = "correct"
blocks = "correct"
bedrock = "watch"         # the most that happens to Bedrock players
tolerance = 1.0           # higher: players get away with more before anything happens
tell_operators = true
kick_after = 0            # kick after this many corrections within a minute; 0 = never

[looks]                   # a resource pack gives one edition's players the other's look
style = "rules"           # rules (follow [combat] rules) | java | bedrock | off
require_pack = true       # false: players may decline it
attack_indicator = "auto" # where Bedrock players see Java's: auto | crosshair | hotbar

[rcon]                    # remote console; stays off without a password
enabled = false
bind = "0.0.0.0:25575"
password = ""             # with one set, other accounts on the machine cannot read this file

[replays]                 # /replay and /watch, see replays.md
folder = "replays"
chunks = 8                # land kept around each recorded player, in chunks
automatic = false         # true: record by itself while anyone is online, an hour a file
keep_days = 7             # automatic recordings older than this are deleted (0: never)
max_size_mb = 10240       # and the oldest when all of them take more room (0: no limit)

[plugins]                 # WebAssembly plugins (*.wasm), see plugin-sdk/README.md
enabled = true
folder = "plugins"
max_memory_mb = 64        # per plugin
timeout_ms = 1000         # longest one event may run before the plugin is stopped (what the server does for it in between, such as commands, may take 20 times as long)
restarts = 3              # a plugin that crashed or took too long starts again by itself, so often in ten minutes (0: never)
job_threads = 0           # plugins' jobs that run at once beside the game (0: half as many as there are cores)
job_seconds = 60          # longest one of them may take
require_pack = false      # true: players must accept the pack built from plugin items and blocks
java_pack_url = ""        # where Java clients fetch that pack; empty = this server's Java port
database_max_mb = 256     # how big each plugin's own SQL database may grow
watch = false             # true: load the plugins again when a file in the folder changes (for whoever writes one)
downloads = "console"     # who installs plugins from the network (/plugins get): console | operators | nobody

[plugins.network]         # which hosts a plugin may reach, by plugin id (none by default)
# webhooks = ["discord.com", "api.example.org:8443"]

[plugins.web]             # where a plugin may show its web site, by plugin id (nowhere by default)
# maps = "0.0.0.0:8123"

[tuning]                  # device-aware tuning, see below
enabled = true
adaptive = true           # keep adjusting while a player plays (latency, chunk speed)
low_view_distance = 0     # a limit for weak devices (under 2 GB of memory); 0 = none
mid_view_distance = 0     # a limit for mid-range devices (most phones and tablets); 0 = none
min_view_distance = 4     # live adjustment never goes below this

[far_terrain]             # far terrain, see below (off by default)
enabled = false
real_distance = 8         # chunks around each player that are real: loaded, ticking, top to bottom
view_distance = 96        # the most a player sees, surface chunks included (replaces view_distance when on)

[idle_terrain]            # land made while there is little else to do, see below (off by default)
enabled = false
radius = 1000             # how far from the spawn, in blocks; 1000 is about 150 MB on the disk
cpu_percent = 20          # how much of one CPU core it may use

[upgrade]                 # live updates, see docs/live-updates.md
watch = false             # update by itself when the binary on disk changes
binary = ""               # the binary an update starts; empty = the one that is running
bedrock_rejoin = true     # when an update changes what a Bedrock game hears on joining, it joins again by itself

[log]                     # logs/latest.log and the older logs beside it, see "Logs" above
enabled = true
max_mb = 100              # the most room all logs together take; the oldest go first

[backup]                  # backups of the world, see docs/backups.md
every_minutes = 0         # take one by itself this often while somebody plays; 0 = only when asked
keep_last = 24            # of those taken by themselves: how many of the last stay,
keep_days = 7             # one of each of so many days,
keep_weeks = 4            # and one of each of so many weeks
folder = "backups"        # where they go (a folder in it for each world)

[history]                 # who changed what, and taking it back, see docs/rollbacks.md
enabled = false
keep_days = 30            # what is older goes; 0 = nothing ever does
folder = "history"        # where it is kept (a file in it for each world)

[skins]                   # skins across editions, see docs/skins.md
java_to_bedrock = true    # Bedrock players see Java skins and capes
bedrock_to_java = true    # Java players see Bedrock skins (needs a signing service)
mineskin_key = ""         # MineSkin API key for signing Bedrock skins; empty = no uploads
geyser_lookup = true      # fallback: ask Geyser's public API for a signed skin
offline_lookup = false    # offline mode: look Java skins up by player name
cache = "cache/skins"     # downloaded and signed skins
```

To update a running server without disconnecting anyone, put the new binary in place and
type `upgrade` in the console (or send SIGHUP, or set `watch`). [Live updates](live-updates.md)
explains what players notice and how the handoff works.

### Fitting the machine

The first time Flint starts on a machine, it looks at the processor and at how much memory it may
use (a container's limits count), and measures for a second or two how fast one core and then all
cores together make new land. From that it chooses the settings that `flint.toml` leaves open, and
says so on the console:

```
First start on this machine: Intel Xeon Processor @ 2.30GHz, 4 cores for Flint, 13 GB of memory
Measuring how fast it is, to choose settings that fit. This takes a few seconds, and is only done once
It makes the terrain of 229 chunks a second on one core and of 844 on 4 cores.
Settings for this machine: view distance 36, threads for new land 3, threads for each tick 4, threads for the network 4. ...
```

| setting | left open with | what is chosen |
|---|---|---|
| `view_distance` | `"auto"` | 36, or less where the view of somebody in new land would take longer than half a minute to appear, or where the views of eight players far apart would not fit in memory. Never under 10 |
| `generation_threads` | `0` | one fewer than the cores' worth of work the machine really does |
| `tick_threads` | `0` | that many, at most 12 |
| `worker_threads` | `0` | that many, at least 2 |

**Why measure, when the system says how many cores there are?** Because some hosts show a server more
cores than they let it use, and two threads that share one core do not do the work of two. Threads
beyond what is really there only take turns with the game. On a machine that showed 4 cores and
allowed the work of 2, with 4 players flying over new land, one tick in twenty took longer than
67 ms with the usual settings and longer than 13 ms with the ones chosen here (a tick has 50), while
players were sent a third fewer chunks. With 256 MB of memory and 8 such players the system ended a
server with the usual settings within seconds; with the view distance chosen here it stayed under
210 MB. On a machine that really has its 4 cores and enough memory, the choice is the same as the
usual settings.

**What it never does.** A value in `flint.toml` stays as it is (a file written by an older Flint
has `view_distance = 36`: write `"auto"` to leave it to Flint). The game itself is not touched:
how far the world runs (`simulation_distance`), how it is saved and all rules stay what they are.
Nothing that is measured leaves the machine.

- The result is in `cache/machine.toml`, and later starts only read it. A different processor,
  another number of cores or more or less memory is noticed, and measured again.
- `flint --measure` measures again and says what comes out. Do that when nothing else is running.
- If the cores together do less than half of what they should, something else may have been
  running. Then Flint does not go below half the cores yet, measures again at the next start, and
  believes it after the third time.
- The measuring runs in a process of its own. Should it fail or take too long, Flint starts with
  its usual settings: 36, and a thread for each core.
- A live update never measures: the new version goes by what is known.
- `fit_to_machine = false` turns all of this off.

This is a choice for the machine, made once. What each player is sent also follows their device
and connection, all the time:

### Device-aware tuning

Every player gets a view distance, a chunk pace, a movement update rate for far-away mobs, a
particle share and a compression level of their own (`src/net/tune.rs`, with the glue in
`src/bedrock/conn/tune.rs` and `src/java/conn/tune.rs`). Two things decide them.

**What the device is.** A Bedrock client says in its login what it runs on: the platform
(`DeviceOS`), the model, a memory tier, and the largest view distance the device supports.
Flint sorts devices into three classes:

| Class | Who | Limit of its own |
|---|---|---|
| low | memory tier 1 (under 2 GB), Fire tablets, Gear VR, Windows Phone | `low_view_distance` |
| mid | memory tier 2 (under 4 GB); phones, tablets and the Switch when no tier is sent | `mid_view_distance` |
| high | memory tier 3 and up; Xbox, PlayStation, Windows, macOS, Linux; every Java client | none |

By default no class has a limit of its own: every player gets the render distance their own
game asks for, up to `view_distance` (36; with [far terrain](#far-terrain) 96). That request is already fitted to the device,
because the game only lets a player set what their device can show: a Switch asks for far
less than an Xbox Series X, and a Java client for at most 32. A player who wants less
lowers the render distance in their video settings. A server that wants to spare weak
devices (or its own bandwidth) sets `low_view_distance` and `mid_view_distance`; Java
clients say nothing about their device and count as high. The player's name, device and
class are logged when they join, for example
`Alex plays on Xbox "Xbox Series X", game 1.26.71, memory tier 4, ... (high device): view distance 26, asked for 26`.
The device details are not signed, so they are only ever used to send a client less.

**A long view does not make the world run farther.** `view_distance` only decides which
chunks a player is sent. The world runs (mobs move and spawn, crops grow, redstone and
furnaces work, mob caps are counted) within `simulation_distance` of a player, 10 chunks
by default as in vanilla, so a player looking 36 chunks far costs chunk loading, memory
and bandwidth but no more game ticking than one looking 10. Java clients are told both
distances, as vanilla tells them.

**How the client copes.** For every player, on both editions, Flint measures the latency
(Java: keep-alive round trips; Bedrock: RakNet's own measure and a NetworkStackLatency probe
every 5 seconds) and how fast chunks are taken in (Java: the client confirms every batch;
Bedrock: how fast the transport drains). Every 2 seconds it looks at both. Chunks arriving
slower than a new row of the view (of 32 chunks at most) per second while more are waiting, or latency well above
the connection's own best (twice the best plus 150 ms) in two answers in a row, count as trouble.
(One late answer is none: a game stands still while it builds the world.) Four seconds of
trouble take detail down a step; 30 quiet seconds bring a step back, and the wait doubles
each time a returned step does not hold.

| Step | View distance | Far-away mobs | Particles |
|---|---|---|---|
| 0 | full | every update | all |
| 1 | 80 % (full for a client that only answers late) | beyond 32 blocks: every 6 ticks | 50 % |
| 2 | 60 % | beyond 24 blocks: every 9 ticks | 25 % |
| 3 | 45 % | beyond 16 blocks: every 12 ticks | 10 % |

A low-class device starts one step down for mobs and particles. Held-back movement is merged,
not dropped: the mob ends up exactly where it would have, in fewer packets. A changed view
distance is announced to the client (Java: Set Chunk Cache Radius and Set Simulation
Distance; Bedrock: ChunkRadiusUpdated), and the game is told, so mobs outside a player's own
view are not sent to them either.

What does not change with the device:

- **The client's own wishes are the ceiling.** A player never gets a longer view than their
  game asked for (Java's render distance, Bedrock's RequestChunkRadius and its maximum) or
  than the device says it supports. Java's particle setting is respected: a client set to
  "minimal" is not sent the ordinary particles it would not draw. Particles a command
  forces (`/particle ... force`) are always sent in full, and so is every movement of the
  mobs near the player.
- **The game itself.** Tuning only decides what one player is sent. The world ticks the same
  whoever is watching.

Chunk pacing: everything else a player is told waits behind the chunks that are on their way, so
there are never more of them than keep the line busy. For Java that is what the client takes in
during a quarter of a second and two round trips (measured from its confirmations, at least 16
chunks, 64 before anything is measured), in several batches so that the next one follows before
the last is confirmed; a client that never confirms gets everything after 10 seconds. A Bedrock
connection stops queueing chunks while the transport holds back more than the line carries in a
tenth of a second (32 to 256 KB, measured by how fast it drains; always 256 KB for RakNet).
While chunks go out and the client answers late, that room is halved, down to 16 KB, before
anything counts as trouble: a view of 96 chunks then takes longer to fill, instead of being cut
short. Players on the same machine or network get compression level 1 (bandwidth is free there,
CPU is not); a struggling connection gets two levels more than `compression_level`.
Split-screen players share the first player's device class and connection measurements.
A Java player is sent the chunks vanilla sends for a view distance (`world/view.rs`, vanilla's
`ChunkTrackingView`): one further than the distance, because the client only draws a chunk that
has its neighbours, with the corners rounded off. At view distance 10 that is 473 chunks, at 32 it
is 3,725 instead of the 4,225 of a square.

Over a [live update](live-updates.md) a player's device and the view distance their game
asked for come along; how they cope is measured afresh by the new process.

A long view does not mean more entities. As in vanilla, each player is sent an entity only
within its type's tracking range (dropped items and experience orbs 6 chunks, arrows and
other thrown things 4, falling blocks, lit TNT, armor stands and most mobs 10, players and
whatever a player rides 32), never past
that player's own view, and it is taken away again when the player walks off; Bedrock
players get the same rule. Everyone online is on the player list, but only players near
enough have a body, spectators are sent to nobody but other spectators, and behind a Java
player's death screen the world empties after a second
(`src/game/sim/player_tracking.rs`; `tools/range_bot.py` plays it through on Flint or on a
vanilla server). Mojang's Bedrock server has no ranges by type: it sends what is
in the chunks it runs (`tick-distance`, 4 by default), so an arrow 70 blocks away reaches a
Bedrock player there and not here.

`enabled = false` turns all of it off: everyone gets `view_distance` capped by their own
request, as before. `adaptive = false` keeps the device classes and the pacing but never
changes anything while a player plays.

Not built: resource pack variants per device. Every Bedrock player gets the same packs,
though a lighter one would suit weak devices. Java clients say nothing about their device.

### Far terrain

With `[far_terrain]` on, a player's view reaches past the chunks the server keeps real.
Within `real_distance` of a player chunks are the real ones, top to bottom, loaded and
ticking. From there to the far `view_distance` Flint sends **surface chunks**: the ground
and everything above it as the seed gives it (real heights, biomes, seas and rivers, trees
and plants, villages and the other structures that stand on the ground), with plain
stone below and no caves or ores. They are ordinary chunk packets,
so Java and Bedrock clients show them with no mod. When a player comes within
`real_distance` of one, a Java client is sent the real chunk in its place, and a Bedrock
client what is different in it (see "No flashing" below).

A surface chunk takes about a quarter of the time of a real one to make (2.5 ms against
10 ms on one core), is about half the size on the wire for Java and a fifth for Bedrock, is
never saved and never ticks. Measured with a Java client on 4 cores in a new world: a view
of 32 chunks (real distance 8) is complete in 8 s and 14 MB instead of 24 s and 39 MB. The
client is told the real distance as its simulation distance (or `simulation_distance`,
when that is shorter: the world runs no farther than both).

Limits: the ground is the same height as the real chunk's in over 99 % of columns; what
differs is cave mouths and ravines (they appear when the real chunk arrives). Trees are the
same kinds in the same biomes, but in some chunks they stand elsewhere than in the real
chunk. Only the overworld has surface chunks: in the Nether, the End and flat worlds the
view stays at `view_distance`.

**What was built is seen from afar.** Places someone visited before are shown as they were
left, without loading them. Of such a chunk only what can be seen from outside is sent
(`world/hollow.rs`): every block daylight reaches and those right behind it, with stone in the
place of the rest, so caves and ores cost far players nothing. Blocks that change while a
player looks on from afar change on their screen as they do near by. Structures of data packs
and plugins are in the surface chunks whatever generation step they are in, as that says
little about where a structure of theirs stands.

**How far.** Each player gets what their own game asks for: the slider in its video settings,
which every device has another end for (Bedrock on a PC 96, consoles 16 to 36, Java 32). No
server can make a game show more. A view of 96 chunks is 29,000 of them, eight times one of
36: a chunk is compressed in memory once its packet is made, a packet is dropped a minute
after it was last sent, and a player asks for 1,024 at a time, so that players who come to new
land at the same time take turns.

**Flying faster than land can be made.** What a player sees fills evenly on every side of them,
the nearest first: surface chunks still to be made are put in order anew five times a second as
players move, and those nobody sees any more are given up (`Pipeline::follow`). For a player who is
in the next chunk within a second and still waits for more than a row of their view, two more
things hold until they slow down (`Viewer::hurries`, `Far::behind`): a chunk near them is shown as
it looks from afar until the real one is there, and the real chunks only they are near wait, as
the player will be past them soon. Measured with `nethernet_bot farfly`, a view of 28 chunks and
70 blocks a second over new land, the server on 2 cores: 84% of what lies straight ahead is there
at any time, 81% of what lies aslant and 83% of what lies beside, where it was 19%, 24% and 41%
with everything made in the order it was asked for. At 22 blocks a second it was and is 99%.

**No flashing.** Bedrock seems to throw a chunk away and draw it anew when it is sent whole a
second time, which looks like a flash at the edge of the real chunks as one walks. So a Bedrock
player is only told of the blocks that differ (`world/reveal.rs` finds them,
`bedrock/conn/unveil.rs` sends them), about a thousand at a time:

- What can be seen from outside, usually a few leaves or a cave mouth, when the chunk comes within
  `real_distance`.
- Caves before they come into sight. Those within five sections that are open to where the player
  is are told of at once (each section knows through which of its sides one can see to which other,
  as the game's own hiding of caves does). In the dark the server also looks from the player's eyes
  in 1,000 directions ten times a second, as far as `real_distance`, and from where they will be in
  a second.
- What is in the rock (ores, other kinds of stone: five sixths of all that differs) is seen by
  nobody. It is told of within a section of the player, and within three once they stay for a
  second.

A chunk with more than 16,384 blocks to change in plain sight is sent
whole.

### Land made ahead

With `[idle_terrain]` on, the server makes the land around the world's spawn that nobody has been
to yet while it has little else to do, the nearest first, up to `radius` blocks away
(`world/ahead.rs`). Players then find it ready. One thread works on it at a low priority for
`cpu_percent` of the time. It stops within one step of a chunk (some milliseconds) when anybody waits
for land or the game's ticks take a quarter of their time, and goes on after three quiet seconds. It
also works with nobody online, when the game itself sleeps, and carries on after a restart or a live
update.

A chunk made this way goes straight to the world's files, so the game never
has it in memory and nothing happens in it. It is the chunk a player would have got (a test compares the two). Plugins are not told of it
until a player comes there or the game needs it: `changed_chunks` leaves it out and `read_chunk` gives
nothing, so the Maps plugin only shows what was explored. `saved_chunks` does name it, as it is in the
files. In the file it has the tag `flint:unseen` until then, which vanilla ignores.

Measured on 4 cores: the land within 1,000 blocks is 12,060 chunks and 147 MB. It takes a minute and a
half with a whole core, so about eight minutes at 20 %. With two players who fly over new land at 22
blocks a second the thread rests nearly all the time, and their ticks were as long as without it
(9.8 ms and 9.5 ms on average, half of them under 7.2 ms and 6.4 ms; one run each). An empty server
used about 75 MB of memory while it made land.

Limits: only the overworld, and only where land is made from a seed (superflat worlds need none).
At least 2 GB of the disk stay free. Land stays as it was made: turn it on after the plugins and
data packs that change the land are in place.

### Split screen

On a console, two to four people can play on one screen. The game keeps ONE connection for
all of them: the first player joins as usual, every further player (a "sub-client") logs in
on the same connection with a SubClientLogin packet, and from then on every packet's header
says which of the players it belongs to. A server that does not handle this loses the whole
connection as soon as the second controller joins.

In Flint each of those players is a player of their own, with an inventory, a chunk view and
game events like anyone else (`src/bedrock/conn/split.rs`). Only the transport is shared:
their packets go out in the first player's batches, addressed to them, and their incoming
packets are picked out by the header. A player who leaves, or is kicked, goes alone and can
join again; when the first player leaves, the console's connection ends and the others
leave with it. `split_screen = false` refuses the extra players and leaves the first one
playing.

No public library documents the wire format, so it was recorded from Mojang's Bedrock
Dedicated Server 1.26.71:

- The packet header is one varuint: the packet id in bits 0-9, the player the packet is
  FOR in bits 10-11, the player it is FROM in bits 12-13. Packets to sub-client N carry N
  in bits 10-11; that player's own packets carry N in bits 12-13. (Open-source libraries
  name the two fields the other way round; Mojang's server ignores a login tagged that way.)
- The answer to SubClientLogin is PlayStatus (login success) and then StartGame and the
  rest of a spawn, all addressed to that player, without a key exchange, the resource-pack
  exchange or the item registry, which belong to the connection.
- AddPlayer for a player who is a sub-client carries their number in bits 12-13 for every
  receiver, and their player-list entry has the sub-client flag.

Who the extra players are: in offline mode their names are taken on trust like everyone's.
In online mode a sub-client proves nothing with a key exchange of its own, so its login
must be signed by Minecraft's services and carry the `PrimaryPlayFabId` claim naming the
connection's first player (the game sends it since 1.26.60, and Mojang's server refuses a
mismatch with the same `SubClientLoginNotBound` reason). A player signed in to an account
of their own keeps their name and data. A guest ("sign in as guest" on the second
controller) plays as the first player's guest, "Name(2)", with saved data of their own that
is found again next time: an Xbox signs a guest's login with the first player's own Xbox
identity, so a login naming a player who is already on the console is taken as a guest's.

## How it was checked

- **Byte-exact chunks.** A unit test checks that Flint's Java flat chunk is byte-for-byte
  identical to the chunk a real vanilla 26.4.1 server sent (`tests/fixtures`).
- **Decoded by vanilla's own code.** Every packet Flint sent during a Java test session was
  decoded with the vanilla server's own packet codecs ([`tools/validator`](../tools/validator)).
  All 490 decoded with no bytes left over. The login packet needs the world registries to
  decode and was compared by hand instead. Vanilla's own login packet is in the same position.
- **Same chunks as vanilla.** Vanilla and Flint served the same vanilla-generated world and
  the chunk packets were compared field by field ([`tools/chunk_compare.py`](../tools/chunk_compare.py)):
  0 differences in 4.8 million block states, and none in biomes, heightmaps, block entities,
  sky light or block light. Vanilla's codecs decoded all 289 of Flint's chunks.
- **Vanilla can read what Flint writes.** A test edits a vanilla world in Flint, the world
  is opened and saved by vanilla 26.4.1 (no chunk errors logged), and Flint then finds every
  edit intact (`cargo test -- --ignored vanilla_roundtrip`).
- **Online mode.** [`tools/online_bot.py`](../tools/online_bot.py) does 26.4's Java key
  exchange against a local stand-in for Mojang's session server: it joins over the encrypted
  connection, a wrong signature is refused before the session server is asked, and a name
  the session server rejects gets "Failed to verify username!". The PrismarineJS client
  completed an encrypted Bedrock login and spawn. Unit tests cover the Java key derivation
  against the known answers Velocity and Gate test their ports with, AES-CFB8 against
  OpenSSL, the Bedrock key exchange, and token signatures (valid, wrong audience, unknown
  key, forged client data). `flint-bench` logs in to online mode servers with 26.4's key exchange,
  too. The test machine cannot reach the real Mojang and Xbox Live services. A real Xbox has
  joined Flint in online mode with Microsoft accounts; a login with a real Java account is still
  to be written down here.
- **Signed chat.** [`tools/signed_chat_bot.py`](../tools/signed_chat_bot.py) plays three
  accounts against [`tools/fake_services.py`](../tools/fake_services.py), a local stand-in for
  Mojang's session and key services that a vanilla server can be pointed at too. They send
  chat keys, sign what they say in chat and in commands, and break the rules in every way
  the server has an answer for (forged, expired and older keys, wrong, missing, repeated and
  reordered signatures, wrong claims about the messages they saw). Each checks what it gets
  like the real client: signatures, order, the signature cache. Vanilla 26.4.1 and Flint gave
  the same 322 lines with `enforce_secure_profile` on, the same 327 with it off, and the same
  log. With `upgrade` it chats across a live update.
- **Independent Bedrock client.** The PrismarineJS `bedrock-protocol` client for 1.26.70
  logged in, spawned, decoded all 317 chunks and the StartGame packet, and exchanged chat
  with a Java player. Two of these clients saw each other (player list with their 256×256
  skins, spawn, leave), and saw 100 walking Java bots, decoding all 37,722 movement packets
  each; a Java bot saw the Bedrock player spawn.
- **Split screen.** `nethernet_bot split` plays a console with two to four players on one
  connection (no library plays a sub-client, so the extra players are scripted: login,
  spawn, movement, chat, leaving and joining again) and decodes every packet sent to any of
  them with the strict decoders. It was first run against Mojang's Bedrock Dedicated Server
  1.26.71 to learn the format, then against Flint: 2, 3 and 4 players over NetherNet and
  over RakNet (also encrypted), two consoles at once, a kick of one split-screen player
  (only that one goes, and joins again), the same name used twice (the second player becomes
  "Name(2)"), and `split_screen = false`. Each run checks that every player gets a
  StartGame, an entity, chunks and a spawn of their own, that everyone lists and sees
  everyone, that the others see each one walk and hear each one's chat. Unit tests cover the
  header fields and the online-mode rules (signed login, bound to the first player, guests).
  On a real Xbox (1.26.71, online mode, joined from the LAN list) a second player signed in
  to a Microsoft account joined and played; that run also showed how the console signs a
  guest's login, which Flint first refused.
- **NetherNet.** [`tools/nethernet_bot`](../tools/nethernet_bot), a gophertunnel and
  go-nethernet client whose decoders reject packets with bytes left over, joined Flint by
  address (HTTP signaling, also from the same machine) and from the LAN games list (UDP 7551
  discovery and LAN signaling), spawned in about 0.24 s and decoded all 113 chunks and every
  other packet. Mojang's Bedrock Dedicated Server 1.26.71 served as the reference for the
  signaling, SDP answers and LAN packets. The RakNet survival checks still pass. Unit tests
  cover the identity assertions (Flint's verifies the way a client checks it) and the LAN
  packet encryption. An iPhone and an Xbox have joined with the official game since.
  `nethernet_bot same` joins two servers and compares every packet they send byte by byte
  ([`quick_join_bedrock.sh`](../.github/scripts/quick_join_bedrock.sh) does it with `quick_join` on and off, in CI).
- **Survival, Java.** [`tools/survival_bot.py`](../tools/survival_bot.py) runs two Java
  players through mining, pickup, placing, dropping, fall damage, PvP, void death and
  respawn (11 checks), and records every packet. Vanilla's codecs, loaded with the full
  data-pack registries, decoded all 421 recorded packets with nothing left over. Vanilla's own
  item codecs read a Flint player save (enchanted, damaged and stacked items, armour and
  shield) with no errors, and Flint keeps every unknown key of vanilla player files.
- **Survival, Bedrock.** The scripted clients in [`tools/bedrock_tests`](../tools/bedrock_tests)
  pass 23 survival checks (mining, drops, pickup, placing, item stack requests, refused
  creative picks, PvP, void death with the death screen, respawn) and the creative-inventory
  test. A Bedrock client watching the Java bots saw their items, pickups, block breaks, held
  items, hurt and death with no decode errors.
- **Crafting, storage, furnaces, brewing, hoppers and campfires.** [`tools/craft_bot.py`](../tools/craft_bot.py)
  (17 checks), [`tools/storage_bot.py`](../tools/storage_bot.py) (32 checks, including two
  players sharing a chest and contents surviving a restart) and
  [`tools/furnace_bot.py`](../tools/furnace_bot.py) (29 checks, plus 3 after a restart: a blast
  furnace still burning with its items), [`tools/hopper_bot.py`](../tools/hopper_bot.py) (21
  checks, plus 2 after a restart) and [`tools/campfire_bot.py`](../tools/campfire_bot.py) (15,
  plus 2 on a survival server: standing in a lit campfire hurts) drive Java players;
  `bcraft.js` (13), `bstore.js` (22), `bfurnace.js` (23), `bhopper.js` (4) and
  `bcampfire.js` (6) drive Bedrock ones. Vanilla's codecs decoded every
  recorded packet, and vanilla's codecs read the chests, furnaces, brewing stands and hoppers
  Flint saved.
- **Work blocks.** [`tools/work_bot.py`](../tools/work_bot.py) (46 checks: stonecutter,
  smithing table, grindstone, anvil, an enchanting table ringed by fifteen bookshelves, the
  loom and placed banners) drives a Java player and `bwork.js` (40 checks) a Bedrock one;
  vanilla's codecs decoded all 462 packets of the Java run and read the saved banner. [`tools/validator/EnchCheck.java`](../tools/validator/EnchCheck.java)
  prints vanilla's own enchanting offers for 120 item, seed and bookshelf combinations, and
  Flint's (`cargo test --release enchant_dump -- --ignored --nocapture`) are identical.
- **Mob effects.** [`tools/effect_bot.py`](../tools/effect_bot.py) (29 checks: potions, a golden
  apple, armour and Efficiency attributes, another player seeing the particles and
  invisibility, milk, an ominous bottle; then, with the save switched to survival, the effect
  coming back, poison, Harming II and a totem of undying) and `bfx.js` (11 checks, with a
  second Bedrock player watching). Vanilla's codecs decoded all 571 recorded Java packets and
  read the saved effects.
- **Beacons.** [`tools/beacon_bot.py`](../tools/beacon_bot.py) (36 checks: a level-1 and a
  level-4 pyramid, payments by shift-click and by hand, refused choices, effects reaching a
  second player, the choice surviving a restart, a block over the beam, breaking) and
  `bbeacon.js` (9 checks through Bedrock's beacon_payment request). Vanilla's codecs decoded
  all 1,539 recorded Java packets and read the saved beacon.
- **Crafters.** [`tools/crafter_bot.py`](../tools/crafter_bot.py) (32 checks: placement facing,
  the preview, switching slots, refused items, shift-clicks, a hopper feeding the grid, the
  grid and switches surviving a restart, breaking) and `bcrafter.js` (9 checks through
  Bedrock's toggle_crafter_slot_request). Vanilla's codecs decoded all 427 recorded Java
  packets and read the saved crafters.
- **Maps.** [`tools/map_bot.py`](../tools/map_bot.py) (33 checks: making a map, terrain and
  player marker, a banner marker, the cartography table's copy, lock and zoom and its refusals,
  paper around a map and copying in a crafting table, everything surviving a restart) and
  `bmap.js` (14 checks: map pixels, map_info_request, the cartography table through
  Bedrock's optional craft). Vanilla's codecs decoded all 454 recorded Java packets and
  read the saved maps and id counter (`Validate --maps`).
- **Signs.** [`tools/sign_bot.py`](../tools/sign_bot.py) (33 checks with two Java players,
  3 more after a restart) runs unchanged against Flint and against a real vanilla 26.4.1
  server and passes on both: the editor opening on the side faced, text reaching both
  players, dyes, glow ink and ink sacs with their sounds, one editor at a time, text from a
  player who is not editing ignored, the back side, wax, hanging signs chained under each
  other, click commands with and without the operator flag, a sign item that carries text
  and wax, and the saved text read back with `/data get` (the same output on both servers).
  `bsign.js` (17 checks) does the same from Bedrock: OpenSign, the text the editor sends
  back, sign actors with colour, glow and wax, Bedrock's sounds, and a second client that
  joins afterwards finding the text in its chunks. Run together, a Bedrock client is sent
  every edit a Java player makes, and signs written from Bedrock read back on Java.
- **Cake, composters, flower pots.** [`tools/cake_bot.py`](../tools/cake_bot.py) (40 checks
  with two Java players) runs unchanged against Flint and against a real vanilla 26.4.1
  server and passes on both: slices of cake, a full survival player placing a block against
  the cake instead, the candle put on, lit, pinched out and dropped, seven pies filling a
  composter with vanilla's fill events, ripening after a second, the bone meal, seeds adding
  a layer only now and then while each is used up, a hopper above feeding a composter and a
  hopper below emptying it, and plants going into pots and back into the inventory.
  `bcake.js` (25 checks) does the same from Bedrock with its block states, sounds and
  particles, the flower pot's block actor before a second block update, and a client that
  joins afterwards finding the potted plant in its chunks.
- **Jukeboxes.** [`tools/jukebox_bot.py`](../tools/jukebox_bot.py) (54 checks with two Java
  players) runs unchanged against Flint and against a real vanilla 26.4.1 server and passes
  on both: a disc going in and popping out with the song's start and stop events, the lamp
  next to the jukebox and the comparator reading each song's strength, a creative player
  keeping the disc, a stick made playable, `/item` and `/data`, breaking, a hopper that only
  takes the disc when the song has ended, and a chest on top: the first disc taken out of
  it, the playlist screen with the slot being played, the next disc when a song ends (the
  finished one put back in its place), and a jukebox placed below a chest. With
  `BOT_TRACE=2` the bot prints every block update and level event of each step, and the two
  servers were compared that way. `bjukebox.js` (13 checks) does it from Bedrock: record
  sounds, the "Now playing" popup, the disc popping out, and a disc put into a chest on the
  jukebox being taken and played.
- **Decorated pots, chiseled bookshelves and shelves.**
  [`tools/shelf_bot.py`](../tools/shelf_bot.py) (76 checks with two Java players, the
  first in survival) runs unchanged against Flint and against a real vanilla 26.4.1 server
  and passes on both. Pots: items going in with the nod and the rising sound, the refusal,
  a creative player keeping the item, `/item` (which vanilla's comparators do not notice),
  comparator readings, hoppers above and below, a pickaxe shattering a pot into sherds
  while the other player sees a cracked pot break, a bare hand taking it whole, and a pot
  placed from an item with its sides sent to both players. Bookshelves: the slot under the
  cursor, books in and out with their sounds, the comparator, clicks that do nothing or
  place a block, `/item`, a hopper shelving only books, and the books dropping. Shelves:
  swapping, taking and placing stacks in each slot, what the other player is sent, the
  comparator behind the shelf, hoppers, powered shelves joining into rows and falling
  apart, the hotbar swap of a row of three and back, and the drops. `bshelf.js` (21 checks)
  does it from Bedrock: the pot's block actor with its sides, item and wobble, the pot's
  sounds and their pitch, the bookshelf's block states and sounds, and the shelf's block
  actor and sounds as stacks are put down, swapped and taken. Not checked against a real
  Bedrock server yet: the names of the shelf's take and power sounds.
- **Books and lecterns.** [`tools/book_bot.py`](../tools/book_bot.py) (49 checks with two
  Java players) runs unchanged against Flint and against a real vanilla 26.4.1 server and
  passes on both: a book and quill written twice, slots the editor may not write to, the
  signing (title, author, plain-text pages, generation), a written book opening with its
  selectors filled in as the reader exactly once, the books that open nothing, a book
  going on a lectern with its sound, the saved book and page, two readers on one lectern
  seeing each other's page turns, the sound and the redstone pulse of a turn (a lamp under
  the block below lights up), the comparator at the first, middle and last page, the page
  buttons at both ends and the jump, an adventure player refused the book, the take
  button closing both screens, a reader walking away, a broken lectern dropping its book,
  a lectern replaced by a command dropping nothing, and a lectern item that carries a book.
  `bbook.js` (21 checks) does it from Bedrock: page edits one by one coming back in the
  item's pages, edits that must be ignored, the Lectern block actor (book, page, page
  count), a page turn with its pulse, the signing, and a survival punch popping the book
  off. Not checked against a real Bedrock server yet: that a creative punch breaks the
  lectern instead of taking the book. Not done: chat filtering of book text.
- **Bundles.** [`tools/bundle_bot.py`](../tools/bundle_bot.py) (30 checks with two Java
  players) runs unchanged against Flint and against a real vanilla 26.4.1 server and
  passes on both: items clicked into a bundle and what the saved component looks like, the
  stack that only partly fits, the refusal with its sound, taking the first and the
  scrolled-to stack out, a bundle on the cursor picking up and putting down, nesting,
  shulker boxes staying out, the sounds the other player hears, and holding use with its
  timing. For Bedrock the reference is Mojang's own Bedrock server: two scripts of
  [`tools/bedrock_diff`](../tools/bedrock_diff) (`bundle`, `bundlechest`) play the same
  session against it and against Flint (19 checks, all passing on both): the bundle's id
  and its empty container on arrival, two stacks going in, too much being refused,
  exactly what fits being taken, a stack and part of a stack coming out, the bundle moving
  to another slot, two uses throwing two stacks out with the sound a bystander hears, a
  bundle put into a chest and filled there, found again with its contents when the chest
  is opened anew, and fetched back. In the first script every inventory and sound packet
  is compared field by field and matches, apart from stack ids (each server's own
  counter) and the reason code of a refusal. Differences by design: Mojang's Bedrock
  server keeps gaps between a bundle's stacks and never reorders them, while Flint keeps
  Java's list and sends the slots that moved; it also keeps one id per bundle for as long
  as it runs, where Flint hands out a new one when a bundle is shown again. Not done:
  the bundle sounds are not checked by ear.
- **Brushing.** [`tools/brush_bot.py`](../tools/brush_bot.py) (35 checks with two Java
  players) runs unchanged against Flint and against a real vanilla 26.4.1 server and
  passes on both: the stages suspicious sand shows after the first, third and sixth
  stroke, the find and the brushed face in the block's data (the face as a byte), the
  bristles only the other player hears, the tenth stroke with its level event and plain
  sand left, the find lying in front of the brushed face, brush wear, one counted use per
  click, letting go and looking away ending the brushing, gravel covering itself up
  again, brushing from the top, the loot table rolled by the first stroke and saved as
  the find, plain stone, a player in the way, adventure and creative. For Bedrock two
  [`tools/bedrock_diff`](../tools/bedrock_diff) scripts (`brush`, `brushfast`) play the
  same taps against Mojang's Bedrock server and Flint (17 checks, passing on both, block,
  block actor, sound, level event and use-over packets compared field by field): one tap
  per stroke to the end, the bystander seeing the arm and hearing every stroke, plain
  stone, gravel covering itself up, the use running out after ten seconds, and a tap
  every tick giving a stroke every ten ticks. Learned there: Mojang's server keeps
  suspicious blocks "hanging" also when they rest on a block (the block ids now say so),
  does not send the tapped block again after a brush tap, and names the block in its
  plain state in the sound. Differences by design: a block that covered itself up still
  names its face on Mojang's server (not always), Flint forgets it as Java does. Not
  checked: the Bedrock item format inside the block actor and Bedrock's loot table names
  for a block that was never brushed (blocks made by command hold no loot there).
- **Conduits.** [`tools/conduit_bot.py`](../tools/conduit_bot.py) (17 checks) runs
  unchanged against Flint and against a real vanilla 26.4.1 server and passes on both: the
  empty block entity of a new conduit, waking up with a ring of sixteen, the short and long
  hums, no power for a player out of the water and the rain, the power in the rain
  (thirteen seconds, ambient, renewed every two seconds), the whole frame hunting a zombie
  (its UUID in the block entity, the attack sound, four health a hit, nothing sent while the
  target stays), a missing frame block letting it go and a missing water block putting the
  conduit to sleep. For Bedrock the [`tools/bedrock_diff`](../tools/bedrock_diff) script
  `conduit` places a conduit into water by hand and plays the same steps against Mojang's
  Bedrock server and Flint (block actors, sounds and effects compared): it showed that
  Mojang's server sends no conduit sounds but the attack (at the conduit's corner), sends
  the block actor only when the conduit is placed and when its target changes, and does
  not send it again after a tap. Differences by design: Mojang's server hits a new target
  from the next check on, Flint at once as Java does.
- **Redstone.** The block update engine was compared with a vanilla 26.4.1 server tick by
  tick: [`tools/parity/`](../tools/parity) builds the same contraptions in both (wire lines,
  repeaters, comparators, observers, torch burnout, clocks, powered blocks) and records every
  block state, scheduled block and fluid tick and container's items each game tick; all 21
  scenarios (including pistons, slime blocks, quasi-connectivity, a dropper chain, a
  crafter, rails, tripwire, water flow, lava channels and falls, waterlogging and bubble
  columns) matched exactly. Unit tests cover each component, and
  [`tools/redstone_bot.py`](../tools/redstone_bot.py) (50 checks: wire connecting, a lever
  lighting a lamp through a repeater, the lamp's turn-off delay, the repeater's delay, a note
  block, breaking the wire, a piston, a dispenser firing, tripwire hooks attaching and the
  player tripping the string, rails, a spawn egg hatching, pouring and picking up water)
  and `bredstone.js` (29 checks, with Bedrock's own sounds, note particles, piston arm,
  dispenser smoke, tripwire and buckets) drive it from real clients' packets.
- **Every mob at once.** [`tools/parity/mob_sweep.py`](../tools/parity/mob_sweep.py) goes over
  all 161 types `/summon` knows, on a vanilla server and on Flint over RCON, and compares the
  answers: what each saves (`data`, 6 seconds), what is left of its health after each of the
  51 kinds of damage (`damage`, half a minute) and what lightning and `/damage` do to things
  that are not alive (`lightning`, 2 seconds). Damage and lightning give the same for every
  type; the saved data differs only in timers and random values, and in one known detail: a
  mob that never moved does not burn from a bolt on vanilla, whose fire counter starts at -1.
- **A whole session.** [`tools/parity/java_diff.py`](../tools/parity/java_diff.py) plays the
  same script on a vanilla server and on Flint, about 180 actions by one Java client with a
  second one watching (commands, screens, clicks on blocks and mobs, items, fights, dying,
  other dimensions), and compares what both clients are sent, packet by packet. What is left
  differs by chance (drops, variants), in order or in how much is said; the session's own
  findings are held by `sim/session_tests.rs`. With `JAVA_DIFF_EARS=1` rows of shriekers under
  the ground listen as well and every game event is compared, what sculk hears of each action.
- **Piles of blocks.** [`tools/parity/block_fuzz.py`](../tools/parity/block_fuzz.py) builds random
  piles on both servers, 32 at a time, each in a bedrock box: fluids, falling blocks, redstone,
  pistons, rails, doors, plants, any block in any state. It changes them here and there and
  compares every block after 1, 2, 4, 7, 12, 25 and 50 ticks. `shrink` finds the fewest blocks of a
  pile that still differ. Of the first 256 piles 95 differed, of the last 640 none. The rules it
  taught are held by `sim/shape_tests.rs`.
  With `THINGS=1` it throws items, orbs, falling blocks, TNT, minecarts, boats, armour stands and
  arrows into the piles and compares where they are and how fast they go. Each pile stands there
  twice, so what vanilla rolls dice for is known and left out. It taught that a vanilla shape
  stops what is caught inside it at the next cell of the grid the shape is cut into, not only at
  its outside (`game/collide.rs`, `assets/shape_grids.bin` from
  `tools/extractor/ShapeGridDump.java`), and that bamboo and dripstone stand up to a quarter
  block beside the middle. With `BLASTS=1` an end crystal blows up among mobs, items,
  carts and boats in such a pile, and their health and speed are compared at once.
- **Sleeping machines.** [`tools/parity/sleep_fuzz.py`](../tools/parity/sleep_fuzz.py) lets
  clusters of hoppers, chests and furnaces come to rest and then disturbs them at random (items
  dropped, carts coming and going, blocks placed and broken, chests filled and emptied, redstone
  switched), and compares everything they hold, waits included, with vanilla after each step.
- **Dispensers.** [`tools/parity/dispense_fuzz.py`](../tools/parity/dispense_fuzz.py) builds a
  thousand closed boxes at a time with a dispenser or dropper in each, an item that does something
  of its own in it and any block in any state in front, and compares what became of the block, of
  what is in the dispenser and what came into being. A box that differs is played again a few
  times: what rolls dice comes out alike sooner or later.
- **Right clicks and broken blocks.** [`tools/parity/use_fuzz.py`](../tools/parity/use_fuzz.py)
  lets one player with a long arm click once in each of 756 closed boxes: any item on any block in
  any state, on any face and spot, looking anywhere, sneaking or not. It compares the blocks, both
  hands and what came into being. `STEPS=3` clicks three times in a box, `DIG=1` breaks the block
  with tools of all kinds. A round takes about 20 seconds.
- **What a click looks and sounds like.** [`tools/parity/hear_fuzz.py`](../tools/parity/hear_fuzz.py)
  plays the same clicks with a second player standing by and compares every packet either of them
  is sent: sounds, arm swings, screens, particles, entity data. `SHOW=1` prints all that was said.
- **Items held in use.** [`tools/parity/hold_fuzz.py`](../tools/parity/hold_fuzz.py) lets players
  eat, drink, draw, blow and throw at random, let go, drop or swap hands halfway, and compares
  health, hunger, effects and belongings tick by tick, and what the player and a watcher are sent.
- **Anvils, grindstones, smithing tables.**
  [`tools/parity/forge_fuzz.py`](../tools/parity/forge_fuzz.py) puts random items of every kind
  into them (enchanted beyond measure, worn, repaired before, named, with a repair material of
  their own) and compares what comes out, what it costs and what stays. 90 rounds, 1,440 tries,
  take a minute and find no difference.
- **A Bedrock player's hands.** With `BEDROCK=bedrock_diff,http://IP:PORT` the clicks of
  [`tools/parity/use_fuzz.py`](../tools/parity/use_fuzz.py) are done on Flint by a Bedrock player
  (`bedrock_diff hands`), and by a Java player on vanilla: the world has to end up the same. After
  each click the tool also asks what the player believes to be in the bag. `DIG=1` breaks blocks,
  `AIR=1` uses items by aiming (buckets, boats, bottles, throwables), on either edition.
- **What Bedrock hears and sees of a click.** `bedrock_diff run -only meddle` uses items on mobs of
  40 kinds, `-only tinker` on 70 kinds of blocks, next to Mojang's Bedrock server, and says what
  the player and a bystander are told of each; `-only records` listens to jukeboxes, `-only devices`
  to dispensers with 60 kinds of items and to what redstone sets going, `-only wield` to items
  thrown, shot, eaten and worn, and `-only events` to what falls, burns, explodes and dies by
  itself. `-only build` places every block of the creative inventory on both servers and compares
  what comes of it.
- **Do plugins hear the same of both editions?**
  [`tools/plugin_twins/twins.py`](../tools/plugin_twins/twins.py) has a Java player and a Bedrock player do the same
  88 things, each on a flat world of their own (digging, building, eating, trading, riding, screens), while a plugin
  that listens to every event writes down what it is told. What differs is printed;
  [`expected.txt`](../tools/plugin_twins/expected.txt) says what has to, such as the sneak key that gets a Java player
  off a horse. It takes under two minutes.
- **Enchanting tables.** [`tools/parity/enchant_fuzz.py`](../tools/parity/enchant_fuzz.py) gives a
  player the same enchantment seed on both servers, then compares costs and hints for 34 random
  items among 0 to 15 bookshelves, and what one offer makes of the last.
- **Does a newcomer see the same?** `bedrock_diff watch`
  ([README](../tools/bedrock_diff/README.md)) for Bedrock and
  [`tools/parity/watch.py`](../tools/parity/watch.py) for Java let a player watch any of these tests,
  or a crowd of every mob to which things happen
  ([`tools/parity/crowd.py`](../tools/parity/crowd.py)), and compares all it was told with what a
  second player is told who joins afterwards.
  [`tools/parity/roam_watch.py`](../tools/parity/roam_watch.py) has a Java player go to and fro over
  chunk borders while blocks and lamps change in and out of view, and works out with vanilla's own
  light engine whether both end up with the same blocks and light.
- **Does what is left unsaid show?** `src/game/sim/felt_tests.rs` throws mobs of 14 kinds about over
  pools, banks and springs, and plays a Java client's part twice, once told every motion of theirs and once
  told what Flint sends. Whenever a mob comes into water or drowns in the client's picture, both must
  have the same motion. 52 random courses with 94,000 splashes agree (`FLINT_FELT=SEED,TICKS` for more).
- **What is somebody told on arrival?** [`tools/parity/join_fuzz.py`](../tools/parity/join_fuzz.py)
  changes a player (effects, attributes, experience, recipes ...), and once they left the world
  (rules, difficulty, border, scores, teams, boss bars, the clock ...), at random on both servers,
  and compares every packet of the first second after they join again. `WAY=die` looks at a death
  and rebirth instead, `WAY=the_nether` at a journey.
- **Fights.** [`tools/parity/fight_fuzz.py`](../tools/parity/fight_fuzz.py) lets one player hit
  another with random weapons, enchantments, armour, shields, effects and attributes, sneaking,
  sprinting or falling, several times in a row. What both have, wear and feel is written down every
  tick, and compared together with all that the two were told.
- **Digging.** [`tools/parity/dig_fuzz.py`](../tools/parity/dig_fuzz.py) digs any block with any
  tool, enchanted, tired or in haste, under water or off the ground, let go too early, given up or
  with a second block in between: when it breaks, how the cracks grow, what it costs.
- **Beacons and conduits.** [`tools/parity/power_fuzz.py`](../tools/parity/power_fuzz.py) builds six
  random beacons or conduits at once on both servers, breaks and mends them while the game is
  frozen and stepped, and compares levels, effects, sounds and what clients are told. `CASES=3/2`
  plays one of them again, `ONLY=conduit` only that kind.
- **Spawners and vaults.** [`tools/parity/spawner_fuzz.py`](../tools/parity/spawner_fuzz.py) does the
  same with mob spawners, trial spawners and vaults: random settings, players who come, go, drink
  Bad Omen and turn keys. `ONLY=spawner`, `trial` or `vault` plays only that kind.
- **Sculk.** [`tools/parity/sculk_fuzz.py`](../tools/parity/sculk_fuzz.py) puts sensors, shriekers and
  catalysts among wool, wires, doors and amethyst, and has players, mobs, shots and blocks make noise
  around them: which vibration each picks, when it arrives, what it switches and grows.
- **Blocks people work with.** [`tools/parity/work_fuzz.py`](../tools/parity/work_fuzz.py) does it with
  campfires, bells, hives, lecterns, jukeboxes, shelves, pots, composters, cauldrons, cakes, candles
  and chests: clicks with anything, hoppers, shots, blasts and water. `ONLY=campfire` plays one kind.
- **What flies.** [`tools/parity/flight_fuzz.py`](../tools/parity/flight_fuzz.py) sends arrows, tridents,
  potions, pearls, charges, fireballs, fireworks, items and orbs into any blocks and at frames, boats,
  mobs and the player, and compares every value of whatever is there after each step.
- **Worlds back and forth.** [`tools/parity/world_swap.py`](../tools/parity/world_swap.py) has vanilla
  save a world full of everything, opens copies in vanilla and in Flint, and then what Flint saved in
  vanilla. What `/data` says of every entity and block and what every file holds are compared.
  `LIVED=1500` lets a village be raided and a dragon met first, `FIRST=flint` begins with Flint's world.
- **Old land beside new.** [`tools/parity/seam.py`](../tools/parity/seam.py) lets vanilla and Flint go on
  with a world an older server made, over its edge, and compares every block and biome.
- **Who lives where.** [`tools/parity/dwellers.py`](../tools/parity/dwellers.py) has vanilla and Flint make
  the land around each kind of structure from one seed and compares every chest, spawner, animal and guard.
- **A whole day.** [`tools/parity/days.py`](../tools/parity/days.py) lets vanilla and Flint go on with the same
  villages and wild land for a day and compares who lives there, what the land became and how villagers fared.
- **Goodbyes.** [`tools/parity/farewell.py`](../tools/parity/farewell.py) ends connections in some fifty ways on
  both servers (bans, a second login, broken packets, a server that stops) and compares what players are told.
- **Maps.** [`tools/parity/map_fuzz.py`](../tools/parity/map_fuzz.py) gives two players the same map over
  random land on both servers and compares every dot and marker each of them is shown.
- **Scores.** [`tools/parity/score_fuzz.py`](../tools/parity/score_fuzz.py) plays functions full of random
  score arithmetic on both servers, compares all scores, stores and answers, and names the first line
  that makes a difference.
- **Owners who are elsewhere.** [`tools/parity/far_deeds.py`](../tools/parity/far_deeds.py) plays nearly sixty
  scenes with somebody's arrows, TNT, potions, wolves and pearls on both servers while that player stands beside
  them, is far off, in the Nether, dead or gone from the server, or leaves while the shot is in the air, and
  once more with the land saved and read back in the middle, and compares who gets the kills, scores and advancements.
- **The Nether and the End.** [`tools/parity/odd_dims.py`](../tools/parity/odd_dims.py) gives a world two
  flat dimensions with their rules. With `DIM=fuzz:nether` or `DIM=fuzz:end` most of these random
  tests play there.
- **What clients ask for.** [`tools/parity/ask_sweep.py`](../tools/parity/ask_sweep.py) sends what
  the game sends from its own menus and debug keys, as an operator and as nobody: another game
  mode, difficulty or game rules, the data of every kind of mob and block entity, what a
  spectator looks through or travels to, middle clicks on every block and mob, stacks put into
  slots by a creative player, pages of books and lines of signs. The answers of both servers
  are compared (`src/game/sim/commands/client_asks.rs`, `pick.rs`).
- **The recipe book.** [`tools/parity/book_fuzz.py`](../tools/parity/book_fuzz.py) clicks random
  recipes in Java's recipe book with random things in the bag, the grid and the furnaces, once
  or for as many as there are, and compares all slots and hints after every click. What still
  differs is vanilla's own random choice among several things that would do.
- **Explosions.** [`tools/parity/blast_fuzz.py`](../tools/parity/blast_fuzz.py) lets TNT, creepers,
  crystals, fireballs, skulls, wind charges and fireworks go off next to two players with random
  cover, armour, shields, effects and attributes, under water too: harm, pushes, sounds.
- **How does one sleep?** [`tools/parity/bed_fuzz.py`](../tools/parity/bed_fuzz.py) puts a bed
  among random blocks and mobs, at any hour and in any weather. A player clicks it from somewhere
  near, sleeps a little or through the night (or the bed is broken or buried meanwhile), gets up,
  dies and is born again; the player's place, data and packets are compared after each step.
- **What is counted.** [`tools/parity/stats_diff.py`](../tools/parity/stats_diff.py) runs any of
  these random tests and compares how much every statistic of the players grew on both servers and
  which advancement criteria they met.
- **What is a player's game told?** A family of tests runs two vanilla servers and Flint side by
  side, lets two players and a watcher in another dimension do random things on all three, and
  compares every packet; what the two vanillas disagree about counts as chance.
  [`told_fuzz.py`](../tools/parity/told_fuzz.py) runs random commands,
  [`forms_fuzz.py`](../tools/parity/forms_fuzz.py) fills in editors, signs and books and clicks
  through menus, [`edges_fuzz.py`](../tools/parity/edges_fuzz.py) plays at the world border and at
  the top and bottom of the world, [`decor_fuzz.py`](../tools/parity/decor_fuzz.py) hangs up, clicks,
  hits and shoots at frames, paintings, armor stands, leads, boats and carts,
  [`rules_fuzz.py`](../tools/parity/rules_fuzz.py) lets players fight, die, dig, craft, sleep and blow
  things up while game rules change, [`states_fuzz.py`](../tools/parity/states_fuzz.py) does things
  to players who are dead, asleep, riding, spectating, blocking, eating or flying,
  and [`made_fuzz.py`](../tools/parity/made_fuzz.py) plays with items that data packs could make: any
  item with one to three of its components changed (`WIRE=1` compares how each value is sent).
  [`rush_fuzz.py`](../tools/parity/rush_fuzz.py) sends what games on slow connections send: several
  things in one go, and clicks in screens that have just closed or whose block is gone (`WITH=mobs`: the same with traders,
  donkeys, and carts and boats with chests).
  The lists of [`still`](../tools/parity/still) let `told_fuzz.py` play in a game that stands still but for single ticks:
  chance goes away, and thousands of commands about frames, items, carts, 60 kinds of mobs, mobs that turn into others or
  45 kinds of blocks can be compared to the last packet.
  [`brew_fuzz.py`](../tools/parity/brew_fuzz.py) puts effects on players and mobs in every way there is:
  commands, potions, arrows, clouds, food, milk, totems.
  [`herd_fuzz.py`](../tools/parity/herd_fuzz.py) lets two players feed, tame, dye, saddle, leash, ride and hit
  mobs that have anything written into them (`KIND=wolf,cat` picks kinds).
  [`guess_fuzz.py`](../tools/parity/guess_fuzz.py) clicks in screens as the real game does, which
  tells the server what it thinks each click has changed.
- **What does data do to what it is written into?** [`data_sweep.py`](../tools/parity/data_sweep.py) takes away every field
  of every kind of block, entity and item data and writes it wrongly in a dozen ways, and asks vanilla and Flint after
  each command for all there is: some 47,000 questions in five minutes.
  [`replace_sweep.py`](../tools/parity/replace_sweep.py) puts other blocks in the place of every block that holds something,
  in 18 ways (templates, `/setblock`, `/fill`, `/clone`), and compares what falls out and what is there after.
  [`saved_sweep.py`](../tools/parity/saved_sweep.py) sends every kind of entity, with much data and riders of its own, to
  the disk and back (`DYING=1`: while it is dying), and
  [`seat_sweep.py`](../tools/parity/seat_sweep.py) compares where riders sit on everything that can carry one, to the last digit.
  [`go_on.py`](../tools/parity/go_on.py) stops a world in the middle of 250 machines, creatures and timers, lets vanilla and
  Flint each go on with a copy for 200 ticks, and compares all that is saved then: 2.8 million values in a minute.
- **What rolls dice.** [`tools/parity/growth_stats.py`](../tools/parity/growth_stats.py) stands 118
  small scenes (crops, saplings, vines, copper, ice, dripstone, coral, bone meal, rain and snow)
  a few hundred times over on both servers, gives them their random ticks and compares how often
  each block came to be where. What is unlikely by chance twice in a row is told.
- **What is typed for items, names and data.**
  [`tools/parity/item_components.py`](../tools/parity/item_components.py) types thousands of
  values, right and wrong, on a vanilla server and on Flint and compares what is answered and
  what is stored: 13,500 values of the 120 item components, 14,900 item filters
  (`--filters`), 3,100 text components (`--texts`) and 2,550 pieces of data with characters
  missing or changed (`--snbt`). It takes a few seconds and finds two known differences, both
  because vanilla remembers how it last wrote an equal value.
- **Spawn eggs.** [`tools/parity/egg_sweep.py`](../tools/parity/egg_sweep.py) shoots 32 eggs with
  components out of a dispenser on both servers in half a minute: names, variants, colours,
  custom data, entity data of the egg's own type and of others (TNT, an armour stand, a cart),
  a peaceful world. What comes out carries the same.
- **What mobs do by themselves.**
  [`tools/parity/behave_sweep.py`](../tools/parity/behave_sweep.py) lets every mob loose many
  times over, six at once in far corners of the world and at sprint speed: four of a kind on an
  empty plain by day and by night, one against a player who stands still, four that are hurt and
  killed. It counts how far they walk, how often they rest, what they are heard and seen doing
  and what they do to the player. Mobs roll dice, so it compares averages and only names what
  differs by far more than the scatter from run to run.
- **Crowds.** All entities but players have their turns one after another, whatever they are
  (mobs, vehicles, shots, dropped items, falling blocks, lit TNT), in the order they joined the
  world (src/game/sim/turns.rs). What one does in its turn is done before the next one's: a shove,
  a hit, a blast, a block it breaks or sets, an item it picks up. So one that comes later moves on
  with it in the same tick, and sees the others where they are by then. A mob that a boat or a
  cart picks up has its turn as a rider right there. [`shoves.txt`](../tools/parity/entities/shoves.txt) and the end of
  [`tools/parity/search_order.py`](../tools/parity/search_order.py), 360 entities in each other for
  40 ticks, come out the same as in vanilla to the last digit.
- **Hits and blasts.** [`turns.txt`](../tools/parity/entities/turns.txt) sets 48 groups of
  things on each other, summoned in random order: TNT, creepers, fireballs, wind charges, arrows,
  tridents, potions, evoker fangs, falling anvils and clouds among mobs, vehicles, items and
  falling sand. Place, motion, health and hurt time are read each tick. Vanilla itself comes out
  differently from run to run in some groups (which way an item slips out of a block, the power
  of a TNT cart): Flint is the same as one of vanilla's runs up to the tick at which those part.
- **Shoves.** [`tools/parity/push_sweep.py`](../tools/parity/push_sweep.py) has a player and mobs
  without AI touch in 31 ways (on a ladder, over a sneaker's head, shulkers, bats, sleeping foxes,
  mounts, small and large players, teams with each collision rule) and reads what each mob is
  given in a tick: the same to the fourth decimal and further. Two of the cases, where a player
  is shoved out of reach and slides back again, can be one tick apart and are listed then.
- **Drops.** [`tools/parity/loot_sweep.py`](../tools/parity/loot_sweep.py) kills every kind of mob
  a few hundred times in eight ways (by hand, with Looting, with Fire Aspect, on fire, by
  lightning, by nobody, armed and armoured, as babies), counts what lies there and adds up the
  experience, on both servers in a frozen game, and names the averages that differ.
- **Items used on mobs.** [`tools/parity/interact_sweep.py`](../tools/parity/interact_sweep.py)
  puts one of each kind of mob around a player with a long arm in a frozen game and has him use
  each of the 1,690 items on all of them at once (three minutes): wild, babies, tame, nearly
  dead, and while sneaking. What changes in the saved data and what is heard at each mob is
  written down; then every pair that did anything is played again one at a time with a survival
  player, and compared with the stack he has left.
- **Mobs in blocks.** [`tools/parity/place_sweep.py`](../tools/parity/place_sweep.py) leaves one
  of each kind, without wits of its own, in 27 kinds of places (sun, rain, water, lava, both
  fires, magma, cactus, powder snow, cobwebs, cauldrons, wither roses, the void...) and compares
  everything it saves up to 340 ticks later, over several runs.
- **Who fights whom.** [`tools/parity/pair_sweep.py`](../tools/parity/pair_sweep.py) shuts every
  kind of mob in a dark room with every other kind (3,403 pairs, 144 rooms at a time) and compares
  who has lost how much after two, five and ten seconds, and how far apart they stand.
- **Items, effects and armour.** [`tools/parity/grid_sweep.py`](../tools/parity/grid_sweep.py)
  sets 400 pairs of a mob and a thing next to each other at a time, in a frozen game: 165 items at
  the feet of every mob in six states and shot at it by a dispenser in four, all 40 effects for
  three seconds, strong, and on one that is then killed, and one blow of each kind at 19 kinds of
  armour. 140,000 pairs take a few minutes. Of the items it says who takes what and drops what for
  it; the servers agree on all of them but for random drops.
- **Breeding.** [`tools/parity/breed_sweep.py`](../tools/parity/breed_sweep.py) shuts 188 couples in
  love in a room each (every animal, its variants, pets of two owners, sheep of every two colours,
  and those that may not) and compares when a young one is born, its looks, genes, owner, collar and
  attributes, how long the parents rest, the experience, eggs and spawn. A run takes half a minute;
  what is rolled needs dozens of runs, and shows as how often each value comes up.
- **Who comes by itself, and where.**
  [`tools/parity/structure_spawns.py`](../tools/parity/structure_spawns.py) counts the monsters that
  come in and around a fortress, a monument, an outpost, a swamp hut, an ancient city and trial
  chambers of the same world on both servers;
  [`tools/parity/custom_spawners.py`](../tools/parity/custom_spawners.py) those that come by rules
  of their own: phantoms, village cats and zombie sieges.
- **Appearing.** [`tools/parity/spawn_sweep.py`](../tools/parity/spawn_sweep.py) summons 200 of
  each kind with nothing said about them in 27 biomes and difficulties, in a frozen game, and
  compares how often each variant, size, piece of gear, enchantment, health, rider and left hand
  comes up. A scene takes about ten seconds on Flint and half a minute on vanilla.
- **Riding.** [`tools/parity/ride_sweep.py`](../tools/parity/ride_sweep.py) sits everything that
  lives, boats and carts on everything else (14,641 pairs), grown, young, small and large, and
  compares who may ride whom, where each of the two is and which way it looks. A scene takes a
  minute and a half.
- **Being shot at.** [`tools/parity/shot_sweep.py`](../tools/parity/shot_sweep.py) lets 38 kinds
  of arrows, potions, fireballs, wind charges, rockets, fangs, clouds and falling things go at
  everything that lives, boats and carts, shot by nobody, by another of their kind, by a zombie
  and by a pet of the same owner: 4,800 pairs a scene in half a minute. It reads health, speed,
  place, fire and effects of the target, the shooter and what is left of the shot.
- **Being hit by a player.** [`tools/parity/attack_sweep.py`](../tools/parity/attack_sweep.py)
  joins as a player and hits every kind of mob with 55 weapons (each material, spears, the mace,
  every enchantment that counts, strength, weakness, blindness and the like): standing,
  sprinting, falling and with a tired arm, and mobs that are young, burning or tame. It compares
  what each mob saves afterwards, its push, the sounds and what became of the player.
- **Hitting a player.** [`tools/parity/hurt_sweep.py`](../tools/parity/hurt_sweep.py) shuts
  every kind of mob in with a player who hit it once and then stands still: on easy, normal and
  hard, bare, in iron, with Protection, with Thorns, behind a shield, and with young mobs. It
  compares each blow's damage, the push, effects, fire and sounds the player is told of.
- **Left alone beside something.** [`tools/parity/beside_sweep.py`](../tools/parity/beside_sweep.py)
  gives every kind of mob half a minute in a room with one of 45 things it may care about: crops,
  berries, a chest, a bed, a hive, turtle eggs, soul fire, doors, water, lava... It compares what
  they break, eat or change, how near they stay, how high they stand and what they lose, by day,
  by night and as young ones. `pair_sweep.py kin=1` does the same for a calf with its cow.
- **What goes on in their heads.**
  [`tools/parity/mind_sweep.py`](../tools/parity/mind_sweep.py) asks both servers, as an
  operator's client with debug renderers would, what every mob is up to: which goals each kind
  has and at which priority, how often each goal starts and for what share of the time it runs,
  and for mobs with brains the same of their activities, tasks and memories. Nothing else shows
  as early that an animal strolls a little too often or that a villager forgets something.
- **The ways they find.** [`tools/parity/path_sweep.py`](../tools/parity/path_sweep.py) puts
  every kind of mob into places full of random blocks, out of all the game has, and has it look
  for a way to a player. Both servers tell the way and every spot the search looked at: what
  kind of ground it is, what it costs, in which order it is up next. Path finding rolls no
  dice, so all of it has to be the same.
- **What else clients with debug renderers show.**
  [`tools/parity/debug_sweep.py`](../tools/parity/debug_sweep.py) asks both servers for the rest
  of it: points of interest and who has claimed them, village sections, hives, bees, breezes, who
  hears game events and which, every update of a block, and the blocks things go through. The same
  commands are played on both, and all that is told in each step has to be equal, which also
  checks redstone, water and doors update by update.
- **Falling and swimming.** [`tools/parity/fall_sweep.py`](../tools/parity/fall_sweep.py) lets
  one of each kind go in 21 shafts (air, water, lava, bubble columns, honey, slime, hay, beds,
  dripstone, ladders, levitation...) and reads height, speed, health and fall tick by tick. Those
  that roll dice about it (swimmers paddle four ticks in five, flyers go where they like) are
  compared by how often each change of speed comes up.
- **Boats.** [`tools/parity/entity_run.py`](../tools/parity/entity_run.py) plays the same
  scenario on a vanilla 26.4.1 server and on Flint over RCON, stepping the game one tick at
  a time and reading every entity's position and velocity
  ([`entities/`](../tools/parity/entities)): boats falling into water and settling, sliding
  on grass and ice, sunk rafts, streams, bubble columns, waterfalls, mobs boarding and
  boats being broken and two boats shoving each other apart all match vanilla tick for
  tick, digit for digit.
  [`tools/boat_bot.py`](../tools/boat_bot.py) (29 checks: placing, steering, refused moves,
  paddles, seats, breaking, the chest, a dispenser) passes against Flint and against the
  vanilla server alike, and `bboat.js` (30 checks) covers what Bedrock is shown and both
  ways a Bedrock client steers.
- **Horses, llamas and camels.** [`tools/horse_bot.py`](../tools/horse_bot.py) (38 checks: taming,
  saddles and armour on and off, steering and refused moves, rearing up, the horse's screen
  and its shift-clicks, getting off, a donkey's chest, food, foals, dispensers, the skeleton
  trap, a llama's chest and carpet, caravans, spitting back) passes against Flint and against
  the vanilla server alike, and the `mount_horse`, `mount_donkey` and `mount_llama` scenarios
  of `tools/bedrock_diff` play the same against Mojang's Bedrock server: the screen, the gear
  moved in it, the speed and the jump. 18 unit tests hold the numbers.
  [`tools/mount_bot.py`](../tools/mount_bot.py) does the same for pigs and striders steered
  with something on a stick (`mount_pig`, `mount_strider`) and for camels and camel husks:
  sitting, both seats, the dash and its wait, calves (`mount_camel`).
  [`tools/ghast_bot.py`](../tools/ghast_bot.py) (24 checks) does it for happy ghasts: the
  harness, four seats, flying, holding still under a player, clouds, food, a hanging boat,
  ghastlings (`mount_happy_ghast`, where the scripted client stands on the solid ghast).
  [`tools/nautilus_bot.py`](../tools/nautilus_bot.py) (20 checks) does it for nautiluses:
  taming, gear, swimming, the dash, the breath they lend, feeding, drying out, charging back
  (`mount_nautilus`, in a tank of water).
  Java clients move their
  own mount; for Bedrock riders the server moves it by the stick and the jump key, as Mojang's
  server does (`mob/steer.rs`).
- **Minecarts.** The same tool runs three minecart scenarios (`carts.txt`, `carts2.txt`,
  `carts3.txt`, about 14,300 recorded values): flat, powered, sloped, curved and underwater
  rails, trains of carts, head-on crashes, furnace carts pushing, loaded chest carts, each
  kind over an activator rail, detector rails with comparators, falls, golems and pigs in
  the way, carts being broken, and hoppers, droppers, chests and barrels trading items
  with chest carts, hopper carts and chest boats. Flint matches vanilla tick for tick,
  digit for digit; what differs is the size of TNT blasts (random in both) and a comparator
  that omits a zero output signal from its saved data. 18 unit tests hold the numbers.
  [`tools/minecart_bot.py`](../tools/minecart_bot.py) (32 checks: placing, riding, the
  forward key, hits, both screens, furnace fuel, a detector rail, a dispenser, a command
  block cart's packet, a TNT cart's blast, a spawner cart's round of pigs) passes against Flint and against the vanilla
  server alike, and `bcart.js` (31 checks) covers how each kind looks on Bedrock, riding
  and the stick, both container screens, the command block screen and the fuse.
- **The minecart experiment.** `carts_new.txt` runs the lanes of `carts.txt` and more on
  two servers made with `minecart_improvements`, and `carts_new2.txt` runs carts at 40
  blocks a second over boosters, curves, slopes and cliffs, into walls and other carts, and
  has dispensers place carts on flat, sloped and curved rails (about 18,000 values
  together); `carts_new3.txt` has pistons, slime and honey push, lift, press and carry carts,
  into pigs, golems, boats and other carts (48 scenes made at random, 6,936 lines); `falls.txt` drops eleven mounts and vehicles with riders. Flint matches
  vanilla in all of them, digit for digit. 9 unit tests hold the numbers.
  [`tools/cart_track_bot.py`](../tools/cart_track_bot.py) (16 checks: the client being told
  of the experiment, the ways carts take, riding, placing on a slope) passes against Flint
  and against vanilla, and the ways both servers send for the same cart are identical.
- **Item frames and paintings.** One scenario (`frames.txt`: 31 frames and paintings, 68
  probes, 135 ticks, about 9,000 recorded values) covers every facing, walls being taken
  away, two frames in one place, a block put or pushed by a piston into a frame, hits,
  TNT on land and in water, `/tp`, `/data merge`, fixed frames, and comparators behind
  frames. Flint matches vanilla on every tick; the one difference is, again, a comparator
  that omits a zero output signal from its saved data. 12 unit tests hold the rules
  (arrows among them).
  [`tools/decor_bot.py`](../tools/decor_bot.py) (34 checks: hanging both kinds of frame
  and paintings from items, the spawn and data packets, putting in, turning, the sounds,
  knocking out, the drops, a comparator, and a map in a frame with its green marker and
  its updates) passes against Flint and against the vanilla server alike, and
  `bframe.js` (19 checks) covers the Bedrock side: the frame block for each facing, its
  item and turn, taps and punches, glow frames, a map's face, paintings by name and
  position, and frames in chunks that load later.
- **Armor stands.** One scenario (`stands.txt`: 28 stands, 84 probes, 230 ticks, about
  16,000 recorded values) covers falling, every saved setting, markers, stands without
  gravity, pools and flowing water, fire and campfires, one and two player hits, arrows,
  snowballs, blasts beside visible and invisible stands, `/kill`, pistons, pressure plates,
  `/data merge` and a stand shoving a minecart. Flint matches vanilla on every tick to the
  last digit (which took storing a mob's gravity as vanilla's double: a mob at rest falls
  at -0.0784000015258789 a tick, not the float's value). 12 unit tests hold the rules.
  [`tools/stand_bot.py`](../tools/stand_bot.py) (39 checks: placing from the item with its
  facing and sound, the data packets, dressing and stripping by click height, stacks,
  hands and arms, small stands, locked slots, markers, the wobble, breaking and the drops
  in each game mode, an arrow, and a dispenser placing and dressing a stand) passes against
  Flint and against the vanilla server alike, and `bstand.js` (27 checks) covers the
  Bedrock side: sizes, floating-text stands, armor shown, taps by height, the shake and
  sounds of a hit, breaking, and placing from the item.
- **Landings.** [`tools/landing_bot.py`](../tools/landing_bot.py) (18 checks) has one
  player fall from different heights onto different blocks while another watches: the dust,
  who hears which sound and how loud, dripstone and icicle tips, sneaking on slime, landing
  on a block's edge. It passes against Flint and against the vanilla server alike; the
  Bedrock side is the script `landing` of `tools/bedrock_diff`.
- **World border.** One scenario (`border.txt`: 26 scenes, 4,193 lines) runs items, mobs,
  boats, carts, projectiles, falling blocks, TNT, pistons, furnaces, hoppers and riders at
  an edge that lies inside a block, with a border that shrinks past some of them, on
  vanilla and on Flint: no line differs.
  [`tools/border_bot.py`](../tools/border_bot.py) (23 checks) has a Java player place,
  break, use, attack, sleep, throw and die at a border and get hurt outside it, with other
  sizes in the other dimensions; it passes against Flint and against the vanilla server
  alike. The Bedrock stand-in is the script `border` of `tools/bedrock_diff` (13 checks,
  Flint alone).
- **Players' motion.** [`tools/push_bot.py`](../tools/push_bot.py) (26 checks) looks at the
  speed the server sends a player after each kind of damage, a zombie's blow, an arrow, a fall,
  and another player's hit while it stands, jumps, has just landed, floats in water or climbs.
  [`tools/steps_bot.py`](../tools/steps_bot.py) (23 checks) has one player walk over ten kinds
  of floor, climb, wade, swim, fall into water and sneak while another listens: which sounds,
  how loud, and that the walker is sent none of its own. Both pass against Flint and against
  the vanilla server alike.
- **Leads.** One scenario (`leads.txt`: 26 boats and mobs, 59 probes, 200 ticks, about
  9,500 recorded values) covers boats pulled over grass, water and ice and hanging in the
  air, a mob that cannot move being turned, leads that snap, a lead to a standing mob, four
  leads under a happy ghast (a boat and a horse), chains of two boats in both orders of
  age, two on one knot, a fence that goes, a holder that dies, a leashed mob that dies or
  starts riding, `/tp` out of reach, a holder nobody finds, and the `entity_drops` rule.
  Flint matches vanilla on every tick to the last digit. That took two things: a holder
  that ticks before what hangs on it shows where it went (vanilla ticks entities one after
  another), and summoned mobs face south as vanilla's do (Flint turned them a random way).
  14 unit tests hold the rules. [`tools/lead_bot.py`](../tools/lead_bot.py) (27 checks:
  the link packets for a lead going on and off, to a fence knot, to another mob and for a
  client that joins later; the knot entity and its place; shears; snapping; the fence
  going; monsters; creative mode; every sound) passes against Flint and against the
  vanilla server alike, and `blead.js` (18 checks) covers the Bedrock side: the leashed
  flag and holder, the remove-leash event, the knot actor, the sounds, and a mob that is
  shown before its knot.
- **Display entities.** One scenario (`displays.txt`: text, block and item displays,
  interactions and markers, about 3,200 recorded values) covers every saved setting, both
  ways of giving a transformation (vanilla's matrix decomposition included), block states
  in each of the 26.x forms and the old one, text with selectors, scores and `nbt` parts,
  `/data merge`, interactions hit and clicked by players (`execute on attacker`) and where
  an interaction's eyes are before and after its size changes. Flint matches vanilla on
  every value to the last digit. 15 unit tests hold the rules (clicks, data updates, markers
  never sent, eye height, text filled in once, and the Bedrock text placement and line
  wrap). [`tools/display_bot.py`](../tools/display_bot.py) (20 checks: the spawn and data
  packets of each kind, with only the values that differ from the defaults, updates after
  `/data merge`, markers never sent, and clicks on an interaction) passes against Flint and
  against the vanilla server alike, and `bdisplay.js` (33 checks, for a client with Flint's packs and one without) covers the Bedrock side:
  the text shape with its text, colours, scale, place and holder, its update and removal,
  block displays as falling blocks with the right block and size or held up, item
  displays with their item, name and glide, and taps on an interaction.
- **Cushions.** One scenario (`cushions.txt`: 19 cushions on the ground, slabs, a fence and
  water, buried in stone, in lava and fire, pushed by a piston, by a blast, killed, changed
  with `/data merge`, a mob sitting on one and getting off, and their supports taken away,
  about 4,600 recorded values) matches vanilla on every value to the last digit, and so does
  `cushion_support.txt` (15 cushions on blocks whose outline and collision differ: soul
  sand, mud, honey, cactus, snow layers, grass, torches, fences, walls, powder snow, and two
  dandelions moved different ways, each at a height where it should or should not hold).
  [`tools/cushion_bot.py`](../tools/cushion_bot.py) (22 checks: placing with its facing,
  colour, sound and the item used up or kept, the faces and spots refused, slabs and
  cauldron rims, sitting and getting up with their sounds, a sneaking tap and an occupied
  cushion, breaking in survival with the named item dropped, adventure and creative hits,
  and a cushion popping off when its block goes) passes against Flint and against the
  vanilla server alike. On Bedrock the `cushion` script of
  [`tools/bedrock_diff`](../tools/bedrock_diff) plays the same steps against Mojang's
  Bedrock server and Flint and compares every packet about the cushion (its actor and data,
  the seat, the links, the sounds and the break burst): they match except for the reasoned
  lines in its `expected_diffs.txt`.
- **Mannequins.** One scenario (`mannequins.txt`: 17 mannequins with every saved setting,
  each kind of profile, poses and their sizes, falling, held still in the air, floating,
  hurt, killed and changed with `/data merge`, about 2,000 recorded values) matches vanilla
  on every value. [`tools/mannequin_bot.py`](../tools/mannequin_bot.py) (16 checks: the
  spawn packet and its data with only the values that differ from the client's defaults,
  each profile form as the client reads it, hand, layers, pose, description and a hidden
  one, the update after `/data merge`, equipment, a hit and a death) passes against Flint
  and against the vanilla server alike. On Bedrock `bmannequin.js` (20 checks: the player
  body at its feet with no name, its size and health, the skin entry after it and taken off
  the list, the custom name, the poses and sizes after `/data merge`, the skin sent again
  for a new profile and not for other changes, a name that cannot be looked up, equipment,
  a fall moved with a player's origin, a hit, a death and its removal) passes against Flint.
- **Items in fire.** Unit tests in `sim/entity_fire_tests.rs` (11, one for when the flames
  show, one for a cushion struck by lightning) and one scenario (`item_fire.txt`: items in
  fire, soul fire, a lava pit, a lava cauldron and on a cactus, netherite in fire and deep
  lava, an orb in fire, an item falling into fire, burning items in a water cauldron and on
  bare ground, invulnerable items and orbs, `invulnerable_time` running out in fire,
  `HasVisualFire`; about 3,400 values, tick by tick) match vanilla on every value.
- **Items moving.** Unit tests in `sim/item_motion_tests.rs` (9, with vanilla's numbers)
  and one scenario (`item_motion.txt`: a water channel, up and down bubble columns, one
  open at the top, soul sand, blue ice into a wall, a slime block, a bed, cobwebs, a deep
  pool, powder snow, honey's top and side, netherite in flowing lava, two orbs, stacks that
  merge and stacks that cannot, an item and an orb dropped on boats and an item slid into
  one; about 5,000 values, tick by tick) match vanilla on every value.
- **Stacks and falls of items, orbs, falling blocks and TNT.** Unit tests in
  `sim/stacks_tests.rs` (12) and three scenarios: `passengers.txt` (16 scenes: stacks of
  the four with each other, mobs, carts and boats, `/ride`, teleports, blasts, saving),
  `loose_falls.txt` (40 scenes: each of them falling onto and into every block that does
  something about it) and `gone_mounts.txt` (41 scenes: mounts that break, die, land or are
  killed under their riders in the open, in water, in portals, beside walls and under
  ceilings, and boats in water and lava). Together 86,500 lines, tick by tick, and no line
  differs from vanilla. [`tools/stack_bot.py`](../tools/stack_bot.py) (17 checks: what a Java
  client is told when a stack is made, comes into sight, moves and falls apart) passes
  against Flint and against the vanilla server alike.
- **Who a search finds first.** [`tools/parity/search_order.py`](../tools/parity/search_order.py)
  summons 360 entities of 16 kinds on both servers, sends them about by `/tp`, one by one and in
  groups, and asks 1,500 selectors with distances, boxes, types, tags, limits and sortings for
  names: the same ones in the same order. (Vanilla counts the ender dragon's eight parts as well;
  Flint names the dragon once.) Unit tests in `sim/sections.rs` (2).
- **Pistons and entities.** Unit tests in `sim/pistons_tests.rs` (9), and one scenario (`pistons.txt`, 101 scenes: items, orbs, TNT, falling
  blocks, pigs, armour stands, boats, carts, arrows, a shulker, a ravager and a cushion in front of an arm, on, under and beside
  pushed stone, slime and honey, lifted, pressed down, against walls, into cobwebs, powder
  snow, water, lava, fire and cactus, in stacks, and on a flying machine). 15,362 lines, tick
  by tick, and no line differs from vanilla.
- **Inside of shapes.** `inside.txt` starts 64 things (carts, boats, armour stands, TNT, falling
  sand, golems, chickens, arrows) inside of 64 odd blocks or right beside them, each with a push
  of its own: slabs, stairs, piston arms, fences, anvils, hoppers, bells, scaffolding, bamboo,
  dripstone and more. 4,739 lines, and no line differs from vanilla.
- **Mobs that change size.** Unit tests in `sim/growing_tests.rs` (3), and one scenario
  (`growing.txt`, 88 scenes: babies of many kinds that come of age against walls, in corners,
  in holes and under roofs, tadpoles, scaled mobs, puffers, salmon, phantoms, slimes and
  armour stands).
  1,872 lines, and no line differs from vanilla.
- **Fast flight.** [`tools/fly_bot.py`](../tools/fly_bot.py) flies Java players over new ground at any
  speed and render distance and reports who was put back and how long the game took to answer.
  `FLY_HITCH=0.6` makes their game stand still now and then and catch up with ten moves at
  once, as Minecraft does after a slow frame. Vanilla takes those for one jump ("moved too
  quickly!") and puts the player back; Flint looks at each by itself as long as there was time
  for it. Unit tests in `sim/player_moves_tests.rs`.
- **Blocks on the way.** Unit tests in `sim/way_tests.rs` (6), and two scenarios:
  `blocks_across.txt` (258 scenes: mobs, armour stands, items, orbs, TNT, falling blocks,
  arrows, tridents, snowballs, pearls, fireballs, shulker bullets, rockets and llama spit going
  slowly and fast through fire, soul fire, cobwebs, powder snow, berries, roses, campfires,
  cacti, water, lava and cauldrons, several in one tick, burning or not, and over plates and
  tripwires) and `blocks_down.txt` (251 scenes: the same falling into shafts with those,
  bubble columns, honey walls, dripleaves, magma and scaffolding). 89,000 lines, tick by tick,
  and no line differs from vanilla. For players: unit tests in `sim/player_blocks_tests.rs`
  (6) and `sim/player_moves_tests.rs` (8), and
  [`tools/through_bot.py`](../tools/through_bot.py), 16 clients that run, fall, hang, slide
  and are hit in 206 scenes, one move for each tick. Place, ground, fall distance, speed,
  health, fire, cold and the blocks around them are compared with vanilla's
  (`tools/parity/player_ways.txt`, 3,855 ticks): no number differs. On a fresh flat world:
  `python3 tools/through_bot.py <host> <port> <out-dir> <rcon-port> <password>`.
- **Vehicles moved by their riders' clients.** 192 more scenes of the same script (horses, pigs,
  striders, camels, boats, rafts, happy ghasts and nautiluses that fall, run through blocks,
  into walls and into water; the mount and its rider are both compared, tick by tick). What
  differs is chance (a hurt horse rears one time in three, which lifts its rider), and that
  Flint puts a rider thrown off under water where it belongs one tick sooner.
  [`tools/hover_bot.py`](../tools/hover_bot.py) (30 players who hang, sink, climb and ride in
  the air) counts after how many moves the server sends them away for flying: as on vanilla.
  Unit tests in `sim/steer_tests.rs` (3). How players and mobs that touch shove each other:
  [`tools/parity/push_sweep.py`](../tools/parity/push_sweep.py), 31 cases, none differs.
- **Redstone ore.** Unit tests in `sim/redstone_ore_tests.rs` (5), one scenario
  (`redstone_ore.txt`: an item, an orb, a pig, a boat, an armour stand, a minecart, falling
  sand, primed TNT and a cushion over ore, and one left alone; 464 values, tick by tick)
  matching vanilla on every value, and [`tools/ore_bot.py`](../tools/ore_bot.py) (10
  checks: a sneaking step and a plain one, starting to dig, clicks with flint and steel,
  with a block and with an empty hand), which passes against Flint and against the vanilla
  server alike.
- **Sculk.** Unit tests cover the vibration rules, each sculk block and every noise source.
  [`tools/sculk_bot.py`](../tools/sculk_bot.py) (25 checks: a sensor hearing steps with the
  right signal for the distance, its particle and sounds, sneaking and wool unheard, a
  calibrated sensor's filter, four shrieks with darkness bringing a warden, a catalyst
  blooming, taking the experience and growing sculk) runs with `bsculk.js` (15 checks)
  watching the same scene from a Bedrock client, which then walks past a sensor itself.
  The same Java bot passes all 25 checks against a real vanilla 26.4.1 server.
- **Monster spawners.** Unit tests cover the countdown, the player and game rule checks,
  light limits against mob rules, the six-of-a-kind limit, weighted potentials, spawn eggs,
  saving and passengers. [`tools/spawner_bot.py`](../tools/spawner_bot.py) (13 checks: the
  block entity a client is sent, six pigs and no more, the first one not before the delay,
  flames, the countdown restart and a puff for each, a spawn egg and `/data` changing the
  mob) runs with `bspawner.js` (9 checks) watching the same spawner from a Bedrock client,
  and passes all 13 checks against a real vanilla 26.4.1 server too.
  Vanilla's codecs decoded all 26,380 packets of the run.
- **Trial spawners and vaults.** Unit tests run a trial from the first player to the end
  of the cooldown, creative players and players out of sight, Bad Omen, the ominous
  cooldown, spawn eggs, rewritten block data, and a vault waking, paying out for a key and
  turning a rewarded player away. [`tools/trial_bot.py`](../tools/trial_bot.py) (47 checks
  with two players: detection, two mobs and no more, flames, the reward two seconds after
  the last mob died, the cooldown, Bad Omen and Trial Omen, an ominous item spawner
  eight seconds on and its drop, the calm spawner after the cooldown, a spawn egg, then
  the vault's states, update tag, wrong item, key, loot a second apart, second key and
  sleep) runs with `btrial.js` (19 checks) watching from a Bedrock client, and passes all
  47 checks against a real vanilla 26.4.1 server too. Vanilla's codecs decoded all 45,903
  packets of the two Java players.
- Item components: [`tools/item_bot.py`](../tools/item_bot.py) gives an operator one item per
  case with `/give` and records the bytes it arrives as; its `diff` holds Flint's against a
  real vanilla server's. The layouts are in `src/game/wire.rs`, one table for both ways.
- Every block and item: [`tools/sweep_bot.py`](../tools/sweep_bot.py) has sixteen robot
  players place every item and click, dig, power, wet, shoot at, cover and stack every block,
  bare-handed and with every tool, and records the blocks, sounds, level events and entities
  that come of it; its `diff` holds Flint's file against vanilla's. A full run is about 40,000
  cases. [`tools/data_bot.py`](../tools/data_bot.py) does the like for items that carry data
  (placed, picked, broken) and for loot: 70 loot tables with five seeds each fill a barrel
  with the same items in the same slots on both. `src/game/block_data.rs` holds what a block
  entity and its item share. Middle clicks (`src/game/sim/pick.rs`) are compared with BDS by
  the `pick` script of `tools/bedrock_diff`.
- **Statistics.** Unit tests cover the counters and their save file, the four clocks and
  what a death resets, each way of moving, scores following a statistic, the answer to a
  request, and clicks, kills and sleep counted by the game itself.
  [`tools/stats_bot.py`](../tools/stats_bot.py) plays in survival and asks for its
  statistics after each step (18 checks: the clocks, sneaking, 400 cm walked and 400
  sprinted, a jump, a five block fall and its damage, a stone mined with a pickaxe and
  picked up, a drop, a placed block, crafted planks, an opened chest, a snowball, a spawn
  egg, flint and steel and a bucket put to use, a killed pig, a death, two scoreboard
  objectives, and everything read back after joining again). It passes all 18 against a
  real vanilla 26.4.1 server too, and the statistics files the two
  servers saved for the run hold the same entries with the same values, apart from the
  clocks. [`bstats.js`](../tools/bedrock_tests/bstats.js) does the like from a Bedrock
  client and reads the saved file (16 checks). Vanilla's codecs decoded all 2,759 packets
  of the Java run.
- **Plugins.** Unit tests run the example plugins with a stand-in game: events,
  commands, command clashes, timers, saved files, plugins that need each other (and what
  happens without the one that is needed), and a plugin that misbehaves on purpose
  ([`misbehave`](../plugin-sdk/examples/misbehave/src/lib.rs): an endless loop, a 1 GiB
  allocation, a panic, a 10 second sleep, reading files outside its folder, opening a
  network connection). Each one is stopped or refused, and the other plugins keep working.
  Files that are not plugins, and plugins built for a newer API version, are refused.
  A plugin of every API version since 0.51, made in the test from what is kept of that version
  (`plugin-sdk/older`) and using all of it, is fitted to this server's (`src/plugin/older.rs`).
  [`tools/plugin_bot.py`](../tools/plugin_bot.py) (518 checks) and `bplugin.js` (225 checks)
  play the [`showcase`](../plugin-sdk/examples/showcase/src/lib.rs),
  [`warden`](../plugin-sdk/examples/warden/src/lib.rs),
  [`gems`](../plugin-sdk/examples/gems/src/lib.rs),
  [`menus`](../plugin-sdk/examples/menus/src/lib.rs),
  [`bank`](../plugin-sdk/examples/bank/src/lib.rs),
  [`bakery`](../plugin-sdk/examples/bakery/src/lib.rs),
  [`atlas`](../plugin-sdk/examples/atlas/src/lib.rs),
  [`staff`](../plugin-sdk/examples/staff/src/lib.rs),
  [`herald`](../plugin-sdk/examples/herald/src/lib.rs) and
  [`arena`](../plugin-sdk/examples/arena/src/lib.rs) plugins from a Java and a Bedrock
  client: welcome message and title, commands in each edition's command list and hidden
  below their operator level, tab completion, replies, the chat filter, kits, timers,
  protected gold blocks, no TNT, no fall damage, death events, saved data and
  `/plugins reload`; then refused logins, homes kept in the plugin's store across a
  reload, sounds under each edition's own names, pets that cannot be hurt, creepers that
  cannot spawn, bounties for kills, named and enchanted items, containers, lightning and
  particles, TNT that breaks nothing, water that will not flow over gold, items that
  cannot be dropped or picked up, and messages between plugins; then an emerald block a
  piston cannot push next to a stone block it can, a dispenser that keeps its TNT but
  fires an arrow whose hit reaches the plugin, a pet that takes no fall damage beside a
  pig that does, a sign whose words the plugin rewrites and a secret book it will not let
  be signed (both written from each edition), an item kept out of a nether portal and
  asked about once, and chunks coming into play and leaving it as a player travels. For the plugin's own
  items: the Java pack is offered while joining, downloads from the game port, matches its
  hash and holds each item's definition, model and picture, and a player who declines it
  still joins; the Bedrock pack arrives piece by piece over the game connection with the
  right hash, the items are in the item list and the creative inventory under their own
  ids; on both, `/gems` hands them out, they stack as declared and using the wand spends
  a ruby. gophertunnel's own client also downloads and reads the Bedrock pack. For the
  plugin's own blocks: the Java pack gives each its model on a spare note block state,
  placing one sends that state and the place sound, a real note block is still sent as a
  note block, pick block finds the item, a survival dig is stopped on the client and done
  by the server at the block's own speed with cracks, the wrong tool is slow, the drops
  are what the plugin said, and a glowing block comes with its light, which is sent again
  after a change close enough for the client to wipe it; every Java client gets the table
  of plugin blocks with the states, hardness, tools and light the server uses, and a bot
  that answers it as the companion mod does digs a plugin block by itself, gets no help
  and no stop from the server, sees no second break effect, and cannot finish a dig
  sooner than the block allows; a grate and a drive shaft that is not drawn are sent as leaf
  states the pack gives their models, real leaves never are, and a rod turns in the
  shaft's place until it is broken; a gem crusher opens as a chest with its name, crushes
  the ore put into it while its screen is open and glows meanwhile, is filled and emptied by hoppers and goes on
  with its work after a reload; logs picked up as one go up and tip over, as block displays
  riding one entity on Java and held by what glides on Bedrock, and are blocks again where they
  end, turned, or back where they were when something is in the way; a bow of the plugin's
  own is drawn, its arrow flies and is known by its mark where it hits, and the bow wears,
  rests, and shoots nothing when it is only tugged; a wind rose has another picture on each
  side, turns its arrow to the side that is clicked and is lit from above, each by itself;
  a ruby knight, a zombie underneath, is a person with the skin of the pack, comes when it is
  called, strikes down the pig it is set on and leaves rubies;
  a bakery takes its coins from the bank, stays off while the bank is switched off, with the
  reason in `/plugins`, and comes back with it; the server is stopped and started without the
  gems plugin, whose blocks then stand as bedrock, and once more with it, and they are what
  they were;
  on Bedrock the blocks are in StartGame's block list
  with their look, hardness and tool, their textures and sounds are in the pack, their
  items are block items, placing sends the block's own id and digging takes its own
  time; on both, `/setblock`, `/fill`, `/give` and `/clear` take the plugin's ids. For
  the screen: a menu, a question and a form with fields arrive as a Java dialog and as a
  Bedrock form with the plugin's texts, buttons and fields; the answers the games write
  reach the plugin as the same button, yes or no, or values; answers the form cannot
  have, and answers to a form that is no longer open, do nothing; a second form closes
  the first, whose plugin hears that; a boss bar and a sidebar appear, a timer moves
  them with only the changed parts sent, and they go away again (on Java with the text
  around the player list); an item menu opens as a chest screen with the plugin's
  title and items (on Bedrock on a chest only that player is shown, after the client's
  answer or a second without one), clicks and shift-clicks reach the plugin and move
  nothing, the plugin changes a slot and closes the menu, a second menu takes the
  place of the first, and closing shows the real block again; a backpack keeps what is put
  into it, a workbench of a plugin's own refuses what it is not for and makes its result at
  its price, and a donation box hands its items over, to be taken by whole stacks; a toast
  arrives as
  Bedrock's toast packet and as Java's advancement made and removed, a book as a
  written book in the hand that is opened and taken back (the player keeps what they
  held and gets no book) and on a lectern that only that player has on Bedrock, whose pages turn, and the gems plugin's
  icon is in the Java pack's fonts, in the Bedrock pack's glyph sheet and in the chat
  line the plugin sends. The bank plugin keeps accounts in its database for players of
  both editions, a payment that cannot happen changes nothing, and each payment is posted
  to a small web server the test runs, whose host the server's flint.toml allows, with
  the answer coming back to the plugin; pointed at another port of the same machine, the
  plugin is refused before anything leaves. With `/perm`, a player given the gems
  plugin's permission gets gems, a group's permission puts a command into a player's
  list and lets them use it, a refusal takes one from an operator's list and hands on
  both editions, only the owner may use `/perm`, and `permissions.json` keeps it all and
  is empty again after the changes are undone. `minecraft.command.time` gives a player of
  level 0 `/time` (in their list and in their hands, on both editions) and no other
  command, and a refusal of `minecraft.command.difficulty` takes it from an operator,
  also through `/execute`. The staff plugin lets a survival player fly at its speed
  through game mode changes, takes a player out of the world and the list of everyone
  without its permission (someone who joins later included) and gives them back, announces
  joins, quits and deaths in its own words, opens another player's inventory, where a move
  reaches its owner and a view-only screen moves nothing, opens all seven workstations
  without a block (on Bedrock on a block only that player is shown) and a chest that
  forgets, and gives one player a midnight and a storm while the other keeps their day. It
  gives players a rank to wear above their heads: a made-up team on Java, which the test
  follows as a client does (nobody is taken off a team they are not on, a real team's rules
  stay, whoever joins later sees it), the finished name on Bedrock, where a real team's
  colour and suffix show as well. Its call for help can be clicked on in Java and spells out
  the commands on Bedrock, and it has the server list of both say something else.
  With the herald plugin a player teleports, throws an ender pearl, changes the slot in the
  hand, gains levels and an advancement, crafts, enchants, trades, looks into a chest, sleeps,
  rides a boat, tames a wolf, breeds cows, starves, is hunted by a zombie and sees rain come:
  the plugin tells of each once, and what it forbids does not happen (on Bedrock: teleports,
  slots, a chest, a bed, a boat and crafting).
  The quarry plugin shakes a player's view, stands them at its edge and puts the ground back that
  they dug up; a compass points where it says, and the staff plugin gives a player a view distance
  of their own.
  With the quests plugin a player walks, strikes down a zombie and brings iron, and the bar at the top
  says how far they are.
  With the agenda plugin a player writes down what is to happen in the next minute, and it does.
  With the arena plugin players go into a world made on the spot, with the floor the plugin
  laid and all the chunks around them, meet there, are put out of it when it is thrown away,
  go into the next one of the same name and into one with land of another seed; whoever left
  the server in a world that is gone comes back at the world spawn, and after a restart of the
  server the arena, what was built in it and who stood in it are still there.
  The gems plugin's recipes craft a wand
  and nine rubies in the inventory grid (on Bedrock from the recipe in CraftingData, with
  an empty grid refused), a real recovery compass does not stand in for a ruby, a blast
  furnace smelts ruby ore, and Java's stonecutter lists the plugin's cut and the server
  makes it. The first ruby puts what rubies make into Java's recipe book, a click there
  lays out the wand in the grid or puts the ore into a furnace, and the plugin takes a
  recipe out of the book and puts it back. A log hit with the wand stays whole in creative
  and survival mode (the client, which breaks it by itself, gets it back) and the plugin
  says which side was hit, or for a click which side and where on it. Its items that do things arrive with the components (Java) and item list
  entries and attachable (Bedrock) of a pickaxe, a sword, a helmet and a food; the ruby
  pickaxe digs stone at an iron pickaxe's speed and loses a use while a ruby in the hand
  is slow, the sword breaks nothing in creative mode, shift-click puts the helmet on with
  its 3 armour points, and a full player eats the candied ruby on both editions and gets
  Speed. Unit tests compare each component Flint writes with the bytes vanilla's own
  codecs write for the same vanilla item. Vanilla's codecs decoded all 219,847 packets
  of the Java run, the dialogs, menu screens, toasts and books among them. None of this
  has been seen in the official games yet.
- **Device-aware tuning.** Unit tests cover the rules (device classes, the client's request
  as the ceiling, stepping down under trouble and back up, the merged movement of far-away
  mobs ending in the same place). [`tools/tune_bot.py`](../tools/tune_bot.py) plays Java
  clients: view distance capped by the request and the server, a settings change answered
  with the new radius and exactly the missing chunks, forced particles against a client set
  to minimal, a client that never confirms chunks still getting all of them, a slow client
  never more than one window of chunks ahead with its view distance shrinking, and a
  tuned-down client getting a far mob's movement in 5 packets instead of 11 with the same
  final position. `nethernet_bot tune` claims eight different Bedrock devices and checks
  the view distance and chunks each gets. With tuning on, 50 Java players walking cost the
  server the same CPU as before, and a Bedrock join takes as long as before (within 1 %).
  The memory tier and model strings real phones and consoles send have not been seen yet:
  the join log line shows them, so they can be checked on real devices.
- **Far terrain.** A unit test makes a view of surface chunks, checks nothing was loaded or
  saved, drops them, makes them again identical, and that a real or saved chunk is shown
  instead of a surface chunk; another finds a village from afar with the same paths as in
  the real chunks. [`tools/far_bot.py`](../tools/far_bot.py) (Java) and
  `nethernet_bot far` (Bedrock) join a server with a real distance of 4 and a view of 16:
  the whole view arrives, each chunk once, chunks past the real distance are surface
  chunks, and after a teleport of five chunks exactly the 45 chunks that came within the
  real distance are sent again as real chunks (Java) or none is, and the blocks that differ are
  told of (Bedrock). `nethernet_bot farwalk` walks through a wide view and then compares every
  block near it with those a player gets who has just joined there. `nethernet_bot cavefly` flies
  through the longest cave it finds and looks in 1,500 directions at every step: at most 1
  look in 2,000 may end at rock that is a cave on a second server without far terrain. `nethernet_bot farfly`
  flies fast over new land and shows how much of the view is there straight ahead, to the sides and
  behind. `nethernet_bot farview` (Bedrock) asks for 96
  chunks, times them, and has a tower built 72 chunks away, of which every block must arrive.
  Unit tests: a tower at the side of a chunk is there from afar and the packet is under half
  the size; a house with a window keeps its inside and a closed one does not
  (`world/hollow.rs`); a data pack's houses stand in the surface chunks as in the real ones.
- **Bad connections:** `tools/link_bench.py` puts a player (Java, NetherNet or RakNet) behind a
  simulated line (home, Wi-Fi with 1% loss, mobile, slow, far away) and measures how long the
  world takes to load and how late everything else comes meanwhile. The SCTP library's tests
  send 6 MB over such lines with a clock of their own (`vendor/sctp-proto/tests/bad_lines.rs`), and 2 MB to players who come back,
  also when their line is not what it was. `--visits 4` lets the player come back over the same line.
- **Live updates:** Java, Bedrock (RakNet, also encrypted) and NetherNet bots, and a
  split-screen console with three players, stay connected
  through two updates in a row and through one that is called off; the checks are listed in
  [live-updates.md](live-updates.md#how-it-is-checked).
- **Backups:** Java and Bedrock bots stay connected while the world goes back to a backup and
  forward again ([backups.md](backups.md#how-it-is-checked)).
- **Rollbacks:** a Java and a Bedrock player dig, build and steal beside another one who builds;
  what they did is taken back, what the other one did stays (`tools/history_bot.py`,
  `tools/bedrock_tests/bhistory.js`; [rollbacks.md](rollbacks.md)).
- **Bedrock, against Mojang's own server.** [`tools/bedrock_diff`](../tools/bedrock_diff)
  plays eleven scripted sessions (join, movement with a second player watching, digging and
  placing, fall damage, inventory moves, game modes, death and respawn, time and weather, 36
  items, 12 mobs) against Mojang's Bedrock Dedicated Server 1.26.71 and against Flint, with
  a client that predicts movement from what the server told it, as the game does. Every
  packet must decode strictly, the same behaviour checks must pass on both servers, and
  every field of every packet is compared; differences are either fixed or listed with their
  reason in [`expected_diffs.txt`](../tools/bedrock_diff/expected_diffs.txt), where the lines
  marked TODO are the known Bedrock gaps. It runs in CI on Linux. Mojang's server is
  downloaded at test time and never committed.
- **Combat, the same for both editions.** Two Java clients (`tools/combat_bot.py`) and two
  Bedrock clients play the same six fights and get the same damage and knockback, which
  are vanilla Java's numbers. With `rules = "bedrock"`, Flint was compared hit by hit with
  Mojang's Bedrock server over 120 measured hits ([Combat and reach](combat.md)).
- **Real game clients.** The official Java game (26.4.1) and Bedrock on an iPhone (1.26.71)
  have joined and played. Java showed no problems. The first Bedrock sessions found packet
  ids, player physics flags and block shapes the earlier bots had let through, which is why
  `bedrock_diff` exists: run against that build it reports each of them. An Xbox (1.26.71) has
  joined from the LAN list since, in split screen too. The real Java games from 1.20 on have been
  played with mouse and keys by a script (`tools/java_client`).

## Repository layout

```
src/
  main.rs, config.rs, logger.rs, rcon.rs
  command/           vanilla command tree, Brigadier parser, argument types, selectors, SNBT
  text.rs            text components and vanilla's English translations
  nbt.rs             NBT reader/writer (files and network)
  game.rs            game actor: players, chat, block edits, movement batching
  world/             chunks (packed palettes), region files, light engine, encoders
  net/               byte buffers, deflate splicing, thread-local compression, per-player tuning
  java/              TCP framing, login/config/play state machine
    older/           what is said to and by clients on older versions, turned from and into today's
  bedrock/           RakNet, NetherNet (WebRTC, signaling, LAN discovery), login/StartGame/play
  data/              generated ids and mappings (from tools/gen_assets.py)
  plugin/            WebAssembly plugin runtime (wasmtime): loading, sandbox, server calls
  replay/            recording the game and playing it back (docs/replays.md)
  backup/            backups of the running world, and going back to one (docs/backups.md)
  history/           who changed what, and taking it back (docs/rollbacks.md)
  upgrade/           live updates: handing a running server to a new process (docs/live-updates.md)
  management/        vanilla's management server (JSON-RPC over WebSocket)
  playtest/          tests of plugins without a game (flint --test-plugin)
  skin/, looks/      skins across editions, and each edition's look for the other's players
  machine/           measuring the machine at the first start
vendor/sctp-proto/   the SCTP library with Flint's own sender (see its FLINT.md)
plugin-sdk/          plugin format (wit/flint.wit), Rust SDK and example plugins
assets/              generated binary data embedded in the executable
tools/
  bench/             flint-bench: Java bot swarm used for the numbers above
  validator/         decodes captured packets with vanilla's own codecs
  gen_assets.py      regenerates assets/ and src/data/generated.rs
  java_capture.py    minimal Java client that records a server's packets
  chunk_compare.py   compares two servers' chunk packets for the same world
  extractor/         dumps per-state block properties (light, shapes, outlines, shape grids) from the vanilla jar
  gen_items.py       regenerates the item, loot and Bedrock item tables
  gen_voxel_shapes.py  regenerates the Bedrock block collision shapes (VoxelShapes)
  survival_bot.py    two scripted Java players for the survival checks
  *_bot.py, javabot.py  scripted Java players for the container, work block and command checks
  interactbot.py     javabot with block entity NBT, chat and sounds by id, so a bot runs on vanilla too
  older/             tables of the older Java versions (assets/older.z) and their checks
  java_client/       the real Java game of any version without a screen, played by a script
  gen_interact.py    regenerates the composter, flower pot and music disc tables (src/data/interact_gen.rs)
  gen_commands.py    regenerates the command tree and translations from the vanilla jar
  parity/            runs the same redstone and entity scenarios on vanilla and Flint and compares them
  bedrock_tests/     scripted Bedrock clients (bedrock-protocol) for the same checks
  nethernet_bot/     Go client (gophertunnel) that joins over NetherNet by address or LAN
  link_bench.py      how a join goes over slow, far and lossy lines (network namespaces, Linux and root)
  tune_bot.py        scripted Java players for the device-aware tuning checks
  far_bot.py         scripted Java player for the far terrain checks
  anticheat_bot.py   scripted cheats, and honest players on bad lines, against the anti-cheat
  crash/             kills the server at random moments, fills its disk, cuts its power
  fly_bot.py         fast flight at large render distances, with slow frames
  bedrock_diff/      compares Flint with Mojang's Bedrock server, packet by packet (see its README)
bench/run_bench.py   benchmark harness (Linux; reads /proc)
bench/compare.py     the weekly benchmark: sets up and measures Flint and the other servers,
                     writes docs/benchmarks.md
bench/minestom/      a small Minestom server for it
bench/stress.py      the weekly stress scenes: big machines, blasts, floods and crowds on the same
                     servers, writes docs/stress.md
```

### Regenerating data

`tools/gen_assets.py` reads the following inputs. Their paths can be changed with
environment variables:

- `VANILLA_REPORTS`: vanilla data-generator reports.
- `JAVA_CAPTURE`: the configuration packets of a vanilla server, recorded with
  `tools/java_capture.py`.
- `MINECRAFT_DATA`: a PrismarineJS/minecraft-data checkout, for the Java-to-Bedrock block map.
  `tools/bedrock_states.py` adds what those tables lack (blocks new in 26.4, connections, corners).
- `DRAGONFLY`: a df-mc/dragonfly checkout, for the Bedrock item table.

`tools/gen_items.py` regenerates the item data (`src/data/items_gen.rs` and item tags) from:

- `VANILLA_REPORTS` and `VANILLA_DATA`: the reports and the `data/` folder of the vanilla
  server jar.
- `VANILLA_LANG`: the `en_us.json` language file from the vanilla client assets, for item
  names (the anvil compares a new name against the item's own).
- `GEYSER_MAPPINGS`: a GeyserMC/mappings checkout, for Java-to-Bedrock item ids.
- `DRAGONFLY`: a df-mc/dragonfly checkout, for Bedrock's item tags and which items have a meta.

`tools/gen_interact.py` regenerates `src/data/interact_gen.rs` (what a composter takes and
with which chance, each potted plant as a Bedrock block state, and the song each music disc
plays) from `VANILLA_REPORTS`, `VANILLA_DATA` and `MINECRAFT_DATA`.

`tools/gen_voxel_shapes.py` regenerates `assets/bedrock_voxel_shapes.bin`, the block collision
shapes Bedrock games get before StartGame, from dragonfly's
`server/world/voxel_shapes.nbt` (vanilla's shapes, captured from Bedrock Dedicated Server).

`tools/gen_bedrock_creative.py` regenerates `assets/bedrock_creative.bin`, Bedrock's creative
inventory as Java items, from a `bedrock_diff` recording of Mojang's Bedrock server.

`tools/gen_item_looks.py` regenerates `assets/item_looks.txt`, how the Java client draws each
item in a display, from the client jar.

`tools/gen_bedrock_item_blocks.py` regenerates `assets/bedrock_item_blocks.txt`, the block
id each Bedrock block item carries, from a `bedrock_diff` recording of Mojang's Bedrock
Dedicated Server (the script's header has the two commands). The game hides a recipe whose
result carries another state's id, so these ids come from Mojang's server itself.

Two Bedrock tables are recorded from Mojang's Bedrock Dedicated Server with
[`tools/nethernet_bot`](../tools/nethernet_bot) (run the server with `online-mode=false`):

```sh
DUMP=bds.txt ./nethernet_bot join http://127.0.0.1:19132 3
./nethernet_bot blocks bds.txt assets/bedrock_block_definitions.bin     # StartGame's block list
./nethernet_bot payload bds.txt 122 assets/bedrock_biome_definitions.bin  # BiomeDefinitionList
```

The block list defines vanilla's data-driven blocks (calcite and snow bricks, wool and
concrete slabs and stairs, and others), which the game only knows from the server.

## Credits

- Protocol references: [gophertunnel](https://github.com/Sandertv/gophertunnel) (MIT) for
  Bedrock, and decompiled vanilla 26.4.1 classes for Java. Pumpkin was read as
  documentation only; no code was copied.
- Data: [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data)
  (MIT) for block mappings, [GeyserMC/mappings](https://github.com/GeyserMC/mappings) (MIT)
  for Java-to-Bedrock item ids, and [dragonfly](https://github.com/df-mc/dragonfly) (MIT) for
  the Bedrock item table, creative inventory layout and block collision shapes. Dragonfly was also the reference for
  Bedrock's server-side inventory and death flow. Registry, tag and block data comes from Mojang's own data
  generator.
- Flint itself is under the GNU AGPL, version 3; plugins can have any license: see
  [LICENSING.md](../LICENSING.md). `/source` tells players where the source code is.
- License texts of the third-party data are in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).
  Those of the Rust libraries are added to the copy published with the development build, by
  `.github/scripts/library_licenses.py`, which reads them from Cargo's data.
- Minecraft is a trademark of Mojang Studios. Flint is not affiliated with Mojang or
  Microsoft.
