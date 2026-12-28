# Multi-core world ticking

Status: **built, and part of 0.9.** Mobs, redstone, water and lava think ahead on every core, the
overworld, the Nether and the End tick side by side, and so do areas of one world that are far apart
([what is built](#what-is-built)). The rest of this page is the plan it came from, with what may
still follow: worlds over several machines. More cores for a crowd in one place were
[tried and measured](#a-crowd-in-one-place). The
[coding rules](#coding-rules-for-every-thread-starting-now) at the end apply to all code.

It is on by default. `multi_core_ticking = false` in flint.toml turns it off, and
`tick_threads` limits how many threads it uses. The world does exactly the same either way.

## Summary

The plan is to use every core while
giving **exactly the result the one-core tick gives**: the same blocks, the same redstone
timing, the same farm output, the same packets in the same order.

Other servers that use many cores (Folia and its relatives) cut the world into regions that
run on their own and only talk to each other a tick later. That is fast, but it changes
what the game does. Flint takes a different road with four ideas of its own:

1. **Order first, space second.** Every piece of work in a tick gets a numbered *ticket* in
   the order the one-core tick would run it, and declares its *footprint*: the chunks it
   can touch. A piece of work runs as soon as every earlier ticket that touches the same
   chunks has finished. Work that is far apart never waits. Work that is close runs in
   exactly the usual order. There are no fixed regions to merge, split or fall out of sync.
2. **Think ahead, then check.** Mobs look at a frozen copy of the world, decide what to do, and
   in their turn, in order, each decision stands if nothing it was based on has changed since;
   if something has, that mob thinks again then and there. The thinking (pathfinding,
   targeting, movement) is most of the cost, and it can use every core **even inside one
   farm**, which a region design can never do.
3. **Circuits stay whole.** Flint keeps a live map of which chunks hold redstone parts and
   which of those touch. A redstone contraption is always handled as one unit in its exact
   vanilla order, however it sprawls. Two separate contraptions run side by side.
4. **Nothing is trusted.** Every world access is checked against the footprint. If work
   ever reaches outside what it declared, Flint undoes that part of the tick, runs it again
   in plain order, remembers the link, and logs it. The result is still exact.

The same machinery (ordered work, footprints, a record of every change) is what later lets
several machines run one world together.

## Goals

- **G1. Exact.** A tick on N cores produces the same world state and the same per-player
  packet stream as the tick on one core. The one-core tick is what the vanilla parity tests
  check, so N cores match vanilla by the same tests.
- **G2. Scales** with cores on real servers: many players spread out, big mob farms, many
  separate machines.
- **G3. Free when small.** One core, or a handful of players: no slower than today. The game
  loop still sleeps when nothing happens.
- **G4. Extends to machines.** The design must grow into elastic scaling (several machines,
  one world) without a second rewrite.
- **G5. Plugins keep working** with the same API and the same event order.

Not goals:

- Making one single connected redstone machine faster than one core for its block updates
  (its mobs still think on every core).
- Letting areas run at different tick rates. Exactness needs every area to finish tick N
  before tick N+1 starts, so lag is shared, as in vanilla. Folia's per-region tick rate is
  the very thing that breaks global timing.

### What "identical to vanilla" means here

- Everything vanilla orders exactly keeps that order: scheduled ticks (time, priority,
  sub-tick order), block events (first in, first out), entities (insertion order), block
  entities (list order), neighbour and shape updates.
- Where vanilla has **no** defined order, any fixed order is a valid vanilla run, and Flint
  picks one that parallelises well. In 26.4.1 that covers: the order chunks get their
  random ticks (`ChunkMap.forEachBlockTickingChunk`, hash order), the order chunks try mob
  spawning (`ServerChunkCache` shuffles the list every tick), and the order light work is
  done (queued and run off the game thread by `ThreadedLevelLightEngine`).
- Random outcomes keep vanilla's probabilities. Vanilla seeds its level and entity random
  sources from nothing (`RandomSource.create()`), so no particular sequence exists to copy.
  Randomness that vanilla seeds from data (world generation, slime chunks, enchanting,
  loot seeds) keeps vanilla's exact algorithms.
- Loot tables, villager trades and `/random` draw from the world's random sequences
  (`game/sequences.rs`): one per table for the whole world, as in vanilla. Two rolls of the
  same table must therefore keep their order, wherever they happen. A ticket that rolls loot
  has to be known before it runs, or its roll is put off to the ordered commit.

## What others do

| | How it splits | Cross-region work | Vanilla-exact |
|---|---|---|---|
| Folia | Long-lived regions built from grids of chunks, kept apart by a merge radius; regions merge and split as chunks load | Scheduled as tasks on the other region, which runs them on its next tick; each region has its own tick counter and redstone time; no global tick | No |
| ShreddedPaper | One thread per ticking chunk, locks every chunk within a radius | Locking | Not claimed |
| MultiPaper | Several servers, a master hands out chunk ownership first come first served, servers sync chunks they both have loaded | Chunk sync between servers | No |
| **Flint (this design)** | No fixed regions: work is ordered, and footprints decide what can run together | Same tick, in vanilla order, through the ticket scheduler | Yes, checked every tick in tests |

Folia's region rules and why its timing differs from vanilla are in its own docs
([region logic](https://docs.papermc.io/folia/reference/region-logic),
[overview](https://docs.papermc.io/folia/reference/overview)).

Ideas borrowed from outside Minecraft, because the problem "run an ordered list of
operations in parallel and get the serial answer" has been solved elsewhere:

- **Deterministic databases** (Calvin): grant locks strictly in transaction order and the
  parallel run equals the serial one. This is the ticket scheduler.
- **Ordered speculative execution** (Block-STM): run optimistically, detect a wrong guess,
  redo. This is the safety net, kept for the rare case instead of the common one.
- **Physics engines**: bodies that touch form a "simulation island" solved together. This
  is the circuit map.
- **Deterministic parallel algorithms** (Blelloch and others): fix a priority order and
  let anything whose earlier neighbours are done go ahead. This is the colour order for
  random ticks.

## The tick today

`Sim::run_tick` (src/game/sim.rs) runs on one thread, in vanilla's order:

1. Between ticks: player packets and console lines, handled as they arrive (`Sim::handle`).
2. Global: time and weather, functions, connection timers, world border.
3. Per level (overworld, Nether, End), `tick_one_level`:
   scheduled block ticks, scheduled fluid ticks, random ticks and weather per chunk, block
   events, what a player does while its level ticks (digging, the count of invulnerable
   ticks), the dragon fight, the advancements that are asked every tick or about what is new in an
   inventory and what players are told of theirs (`players_are_asked`: a player who just joined is one tick
   old by then, not none; where levels tick side by side it only waits for the others when there is something
   to award or to tell; whoever has something to be asked comes after the entities that were in the level
   before them, or right after what they ride: `Asks` in sim/turns.rs), item and
   falling entities, mobs, projectiles, moving pistons, block entities (hoppers, furnaces), then flush.
4. When all levels are done, the players' own turns, level by level
   (`players_have_their_turns`): effects, food, the server's own copy of their motion, the
   blocks they are in, shoving and touching others, what they pick up, statistics, portals, and
   whether they have hovered for too long. Vanilla does this where it ticks its connections.
   What ends a turn (`turn_ends`): the scores that follow a player's health, food, air, armour and levels, then
   the advancements that ask for the end of a fall or for the place. If a data pack can run functions meanwhile
   (`turns_are_noticed`), each player's turn is over with all of it before the next one's begins, in the order
   in which they joined, whatever level they are in; else what is picked up and what ends a turn comes after
   all turns, which is quicker and which nobody can tell apart.
5. Per connection: the limits on chat and items, and the kick for being idle; then GameTests.

What already helps:

- Mobs **already think against a picture**: `mob::tick::tick` reads a `Scene` (entities)
  and a `Region` (blocks) and writes only its own mob plus a list of `Action`s, which
  `run_mob_actions` applies at the end of that mob's turn. The picture is put right after
  every turn, so on one core each mob sees the world as those before it left it, as in vanilla
  (sim/turns.rs). Each mob has its own `rng`. Mobs live in a `BTreeMap` by id, so their order
  is fixed.
- Levels are already separate bundles of state that `Sim::enter` swaps in and out
  (`Level` in sim/levels.rs).
- Block changes are batched and sent together; chunk locks are sharded.
- The vanilla parity harness (tools/parity) compares block states, scheduled ticks and
  container items against a real vanilla server tick by tick.

What stands in the way (measured Dec 20):

- One `Sim` struct behind `&mut self`, and about 95,000 lines of game code (src/game)
  that reach its fields directly.
- 238 calls to the global `fastrand::` generator in src/game. Its state is per thread, so
  on many threads the results would depend on which thread ran what.
- Order that comes from hash maps: `Sim.entities`, the `Players` map, the world's ticker
  list that decides block entity order, and `World::loaded_positions` for random ticks.
- Packets are sent the moment game code produces them, so their order is the run order.
- One entity id counter and one sub-tick counter for scheduled ticks, both order-sensitive.
- Light reaches into neighbour chunks. (Since Dec 23 `World::set_block` only notes what is to
  be lit, `src/world/due.rs`; all of it is lit in one pass, on one core, at the end of the
  tick or when light near it is asked for.)

## The design

### 1. One canonical order

A **work item** is one thing vanilla runs as a unit: one scheduled tick, one block event,
one chunk's random ticks, one block entity's tick, one entity's turn, one player packet,
one command. A **ticket** is the item's place in the order the one-core tick runs it:
(phase, round, sequence).

The parallel tick must be impossible to tell apart from running the items one at a time in
ticket order. Everything below serves that rule. It also means the one-core path is not a
second code path: it is the same items, run in ticket order without the scheduler.

### 2. Think, then apply

Work that mostly **reads** is split in two:

- **Think**: every item reads a world that is frozen for the whole phase and writes only
  its own state and a private list of actions. No two items can affect each other, so all
  of them run at once, on any thread, in any order. No footprints, no locks.
- **Apply**: the action lists are joined in ticket order and applied.

That is enough where nothing in the phase can see what another item of it did: entity tracking
per player, chunk and packet encoding, natural spawning (below).

Entities do see each other within the tick: vanilla gives them their turns one after another,
and a mob that was hit, shoved or robbed of its target a moment ago acts on that. For them
thinking is a **guess to be checked**. Before the turns begin every core thinks mobs through
against the picture as it is, and notes what each of them read: which cubes of 16 blocks it
searched for others, whom it looked at, which chunks' blocks. Then the turns come in order. If
nothing a mob read was touched since (the lists of entities log who was, and the blocks who was
set), its new state and its actions are taken as they are, which costs next to nothing. If
something was, the mob is put back as it was, its random numbers too, and thinks again in its
turn, as it does today on one core. So the result is vanilla's in every case, and only the
speed depends on how often mobs meet: a field of animals is nearly all guesses that hold, a
packed pen thinks twice. What is worth splitting off first is pathfinding, which reads blocks
only and is the dearest part.

Natural spawning is "propose, then admit": every chunk works out in parallel what it would
spawn, as a pure function of the frozen world and its own random stream. Then proposals
are admitted one by one in the tick's chunk order while the mob caps allow, exactly as the
serial loop counts them. Counts only rise during the phase, so proposing for every chunk
that was under the cap at the start can never miss one.

### 3. Footprints and the ticket scheduler

Work that **reads and writes in strict order** (redstone, fluids, hoppers, applying
actions) uses footprints.

A **footprint** is the set of resources an item may touch, split into what it may write and
what it may only read. Resources are:

- chunk columns, per level (the unit can later shrink to 16-block sections for tall bases);
- single players or entities that can be reached from far away (an ender pearl's owner, a
  leashed mob, a rider);
- shared tables: the scoreboard, mob caps, a plugin instance, a whole level.

Footprints come from a **reach table**: for each kind of item, how many blocks from its
position it can read and write in one go, including the neighbour updates it sets off.
Roughly: a fluid tick reaches 6 blocks, a hopper 2, a piston 13, a TNT blast twice its
power plus one. The footprint is every chunk within that distance, so most items claim one
chunk and items near a border claim two to four.

The **scheduler**:

1. Plan, on one thread: walk the phase's items in ticket order and append each to the
   queue of every resource in its footprint. This costs a few queue pushes per item.
2. An item is ready when, on each of its resources, every earlier ticket that conflicts
   has finished. Writers conflict with everyone; readers only with writers.
3. Workers take ready items in any order. Finishing an item releases its resources and
   may make later items ready.
4. Items created while the phase runs (a block event raised by a block event) wait for the
   next **round** of the same phase, where they are ordered by their creator's ticket and
   then by creation order. That reproduces vanilla's first-in-first-out queue exactly.

Why this is exact: for any two items where one writes something the other reads or
writes, the earlier ticket always runs first. Items that share nothing give the same
result in either order. So the outcome equals the serial run, whatever the thread timing.

### 4. Islands form by themselves

Nobody draws regions. Items whose footprints overlap, directly or through a chain of other
items, form an **island** and run in ticket order among themselves. Different islands never
wait for each other. Islands exist only for one phase of one tick, cost nothing to
"merge" or "split", and are as small as the actual work allows:

- Two players in bases 100 blocks apart: separate islands in most phases.
- A village and a farm that share a chunk border: only the items at the border are tied
  together; the rest of each side still runs freely, because the scheduler works item by
  item, not region by region.
- One huge base: one island for block updates, but its mobs still think in parallel.

### 5. Wired chunks: circuits stay whole

Reach is easy for most blocks and hard for redstone, because one update can run down a
wire, through a piston, into the next wire, all inside one tick.

Flint keeps, per chunk, a count of **carrier** blocks: blocks whose update can change
another block in the same tick. In the code these are the blocks that
`sim/update.rs` routes to the redstone handlers (every `Kind` other than `Air`, `Other`,
`Liquid` and `BubbleColumn`), including moving piston blocks. The list starts there and
the reach conformance test corrects it. The count is kept up to date
by `set_block`, the same way `Section.ticking` is today. A chunk with carriers is
**wired**. Wired chunks that touch (including diagonally) form a **circuit**, tracked with
a union-find that is rebuilt only when a chunk gains its first carrier or loses its last.

Rule: **any footprint that writes into a wired chunk grows to that chunk's whole circuit
plus one chunk around it.** So a contraption is always claimed as one unit, and an
explosion, a flowing fluid or a player's click next to it is ordered against it correctly.

Why one chunk around is enough: in one tick a cascade can cross non-carrier blocks only
as far as one block's own reach (15 for dust, which only continues through more dust; 13
for a piston with its load). That is less than the 16 blocks of an unwired chunk. If a
piston pushes a carrier into the gap, the gap chunk becomes wired and next tick's plan
sees one bigger circuit. This lemma is checked by tests (see "Reach conformance") and
backed by the safety net.

### 6. Colour order where vanilla has no order

Random ticks touch every loaded chunk near players, and a random tick can reach into the
next chunk (a tree growing over the border). Vanilla visits those chunks in hash-map
order, so Flint is free to choose. The canonical order is **nine colours**: chunks are
coloured by (x mod 3, z mod 3) and ticked colour by colour, sorted by position inside a
colour. Two chunks of one colour are at least three apart, so their footprints (the chunk
and its eight neighbours) never overlap: a whole colour runs in parallel with no waiting,
and the result is one fixed, legal order. A chunk that sits on a circuit takes the
circuit's footprint and is ordered by the scheduler like any other item. The same trick
orders the per-chunk weather (lightning, snow, ice).

### 7. Far reach and global work

Some work can touch anything: commands, command blocks and functions, `/tp`, portal
travel, ender pearls, a `/summon`ed blast of any power, the dragon fight. These are
handled in three ways, cheapest first:

- **Known target**: the footprint simply lists the far resource. An ender pearl claims its
  owner; a wolf teleporting to its owner claims the owner's chunk; a blast claims every
  chunk in its radius.
- **Shared table**: work that reads or writes a global table claims it, so only those
  items are ordered against each other.
- **Everything**: an item that can do anything (a command) claims the whole level. It
  waits for every earlier ticket and blocks every later one until it is done. A tick full
  of commands simply runs like today.

The [far-reach inventory](#far-reach-inventory) lists these. Whoever adds a far-reaching
feature adds a line.

### 8. What happens at the edges

| Interaction | How it stays exact |
|---|---|
| Mob walks, attacks or is pushed across a chunk border | Thinking ahead uses the frozen world, so borders do not exist there. Its actions are applied in its turn; an action's footprint is where it lands. |
| Mob targets or paths to something far away | Noted as read. If that was touched before its turn, it thinks again. |
| Redstone line, piston, rail crossing chunks | The circuit is one unit (section 5), run in vanilla's update order. |
| Two contraptions near each other, not connected | Their one-chunk rims may overlap; then only the overlapping items are ordered, by ticket. |
| Water or lava flowing over a border | Each fluid tick claims the chunks within its reach; neighbours at the border take turns in sub-tick order. |
| Explosion | Footprint from its power, plus any circuit it touches. TNT it lights becomes new entities at the merge, in order. |
| Projectile | A turn among the mobs' in id order. Its flight is thought ahead like a mob's; the hit is an ordered action at the point of impact. A pearl or loyalty trident claims its owner. |
| Hopper line across chunks | Each hopper claims the chunks within 2 blocks; the line runs in block entity order where hoppers meet. |
| Light | Moves out of `set_block` into a pass after each phase: collect changed columns, relight them in parallel, freeze light while items run. Vanilla also queues light and runs it off the game thread, so vanilla code cannot rely on light changing in the same handler either. This also stops every lamp flicker from claiming nine chunks. To be confirmed against vanilla with crop and spawn tests. |
| Mob caps | Propose in parallel, admit in order (section 2). |
| Travel between dimensions | Levels tick in parallel unless something is about to travel (a portal timer about to fire, known at tick start). Then the destination level waits for the source, as today. Arrivals are added at the merge in order. |
| Player packets | Stay serial at first. Later each packet is an item whose ticket is its arrival number and whose footprint is the player's reach. |

### 9. The merge

After each round and phase, one thread joins what the items produced, in ticket order:

- **New entity ids.** An item that spawns something uses a provisional id inside the item.
  Final ids are handed out at the merge in ticket order, so the numbers equal the serial
  tick's. This matters: vanilla's mob AI uses `tickCount + id` to decide which ticks run
  the full goal selector (`Mob.serverAiStep`), so ids change behaviour. Entities announce
  themselves to clients from the tracking pass, after ids are final.
- **Sub-tick order** of newly scheduled ticks: numbered at the merge in ticket order.
  Vanilla never runs a tick scheduled this tick in the same tick, so this is safe.
- **Packets.** Each item writes events to its own buffer. Buffers are joined in ticket
  order and then sent, so every client sees the serial order. Players do not move during
  the block phases, so "everyone within 64 blocks" picks the same players at the merge.
- **Global effects**: scoreboard changes, statistics, advancement triggers, death
  messages. Items emit them; the merge applies them in order.
- **Light, saves, dirty marks** for the columns that changed.

### 10. Randomness

All game randomness comes from **keyed streams** instead of one shared generator:

    stream = hash(level salt, game time, phase, key)

where the key is the block position, chunk or entity. An item's draws depend only on what
the item is, never on which thread ran it or what ran before. Entities keep their own
generator, seeded from a keyed stream when they are created. The distributions are the
ones vanilla uses. As a bonus the whole server becomes reproducible: the same world plus
the same inputs gives the same result, which is what tests, replays and several machines
all need.

### 11. The safety net

The reach table and the circuit lemma are claims about 1,100 blocks. Claims can be wrong,
so nothing rests on them alone:

1. **Guard.** Every item sees the world through a view that knows its footprint. Any read
   or write outside it is caught before it happens. Nothing slips through silently.
2. **Undo and replay.** While a scheduled phase runs, Flint records the old value of
   whatever is written (see the ledger). On a guard hit it stops the workers, restores the
   phase's starting state, and runs that phase once more in plain ticket order on one
   thread. The tick's result is exact; it just cost up to twice the time for that phase.
3. **Learned links.** The two places involved are linked as if they were one circuit for
   the next few minutes, so the same contraption does not trip again, and the event is
   logged with the tick, item and positions so the reach table gets fixed.
4. **Audit.** A setting re-runs sampled ticks (or sampled islands) serially on a spare
   core and compares hashes. On in CI, optional on live servers.

Think phases need none of this: the world is frozen and items write only themselves. (Mobs
thought ahead are checked against what they read, section 2.)

A cheaper net was considered and rejected: on a guard hit, let the item wait until
everything else finishes and then continue. It is deterministic and costs nothing in the
normal case, but in that rare tick the order could differ from vanilla. That is the
trade Folia makes, and it is the one this project exists to avoid.

### 12. The ledger

One thin layer through which game code reaches level state: blocks, block entities and
containers, entities, scheduled ticks. It does three jobs at the same spot:

- checks the footprint (the guard);
- records old values on first write in a phase (blocks: old state; containers and
  entities: a copy on first touch; scheduled ticks and event queues: a log);
- marks what changed.

That record is not only an undo log. The same data drives saving only what changed,
sending changes to other machines (elastic scaling), built-in rollback of an area or a
player, and replays. One mechanism pays for four planned features.

Migration follows a pattern this codebase already used once: `Players` in sim/levels.rs
replaced a plain map with a wrapper that kept the map's method names and changed what
they mean. `Sim.entities`, `Sim.containers`, `Sim.mobs.list` and the `World` handle
become wrappers the same way, so most of the game code compiles unchanged. Each worker
gets its own light `Sim` shell (a "lane") whose level fields are views of the item's
footprint, the same trick `Sim::enter` uses to switch dimension.

### 13. Plugins

A plugin instance is single-threaded state, so it is a shared resource. Items that can
raise an event a plugin subscribed to claim that plugin, which orders exactly those items
and nothing else. Most plugin events come from player packets, which are ordered anyway.
Since plugin API 0.2, block changes (the check at the top of `set_block_limit`), mob
spawns, damage and deaths, and explosions raise events too; `Plugins::wants(event)` says
whether any plugin subscribed, and every call goes through `Sim::with_plugins`. The block
change cause and the two other transient fields on `Plugins` (`cause`, `approved`,
`exploding`) belong to the item being run and move with it when items run in parallel.
With no subscriber, nothing is claimed and nothing slows down.

The items and blocks plugins add (API 0.3 and 0.4) are read once at start-up, before the
world opens, into a table that never changes afterwards (`plugin::content::get`): any
thread may read it, and `/plugins reload` leaves it alone. Plugin blocks are handed to the
block registry before it is first built (`data::blocks::install_custom`), so they are
ordinary rows of the block tables, which never change either. What a Java client is shown
for them is another fixed table (`data::java_blocks`), and the digging the server does
for a Java player lives in that player's connection and its own dig state.

### 14. Small servers pay nothing

Planning has a cost per item, so a phase with few items (a set threshold, to be measured)
runs inline in ticket order with no scheduler, no workers woken and no undo record. With
nobody online the loop sleeps as today. One core gives the same code path as today plus a
few branches.

### Later ideas this makes possible

- **Sleeping islands.** The ledger knows what an island read. If nothing it read changed,
  and its next tick would do nothing (idle hopper line, lit furnace with a known burn
  time), skip it and wake it on the first change or at the known time. Exact, and often a
  bigger win than more cores.
- **Running ahead.** An island no player can reach (a farm in force-loaded chunks) is
  fully predictable. Idle cores can compute its next ticks early and release the results on
  time, which smooths lag spikes. If something does reach it, the undo record discards the
  early work.

## Phase by phase

| Phase | Order comes from | Mechanism |
|---|---|---|
| Player packets, console | Arrival | Serial first; tickets later |
| Time, weather, functions, world border, sleep | Vanilla | Serial (global) |
| Scheduled block ticks, then fluid ticks | Vanilla: priority, sub-tick order | Tickets, circuits |
| Mob spawning | Vanilla shuffles: keyed shuffle | Propose in parallel, admit in order |
| Lightning, snow and ice, random ticks | None in vanilla: nine colours | Colour by colour, fully parallel |
| Block events | Vanilla: first in, first out | Tickets in rounds, circuits |
| Players' own tick | Fixed player order | Think/apply |
| Entities: mobs, vehicles, shots, dropped items, falling blocks, TNT | Vanilla: insertion (id) order, all kinds in one | Think ahead in parallel, check and apply in order (tickets later) |
| Moving pistons, block entities | Vanilla: list order | Tickets |
| Light, tracking, encoding, send | Any | Parallel per column or per player |

## Elastic scaling across machines

Multi-core ticking is the one-machine case of the same design. Three properties carry over:

- **Determinism.** A tick is a pure function of the state at its start and the ordered
  inputs. Two machines given the same inputs compute the same thing, so they can agree by
  exchanging inputs and comparing hashes, not by shipping whole chunks.
- **Footprints** say, before any work runs, what each item needs.
- **The ledger** says exactly what changed, in small deltas.

How it would work:

- Each machine ("shard") owns a set of chunks. Around its area it keeps a read-only
  **ghost rim** of its neighbours' chunks and entities, refreshed from ledger deltas at
  merge points. Thinking needs nothing more: mobs near a border see across it.
- **The border moves, not the work.** At tick start the planner looks at footprints. If an
  island would straddle two shards, ownership of the smaller side's few chunks moves to
  the other shard before the phase runs (a few kilobytes each). Interacting things always
  end up on one machine, in vanilla order. MultiPaper keeps ownership fixed and syncs
  chunks between servers afterwards; that is where it stops being exact.
- **Lockstep ticks.** All shards run tick N together and meet at the merge points. Only
  shards with cross-border traffic exchange anything. This needs a fast local network (the
  same data centre), not machines spread around the world.
- **Global state** (scoreboard, time, weather, rules, chat, player list) is kept identical
  everywhere by applying the same ordered operations on each shard.
- **Players connect to a front tier.** Connection tasks already receive game `Event`s over
  a channel and do the encoding, compression and encryption. That channel becomes a network
  stream, so the machine holding a player's socket need not be the one simulating them.
  Moving between shards is invisible to the client.
- **A balancer** moves chunk ownership between shards at tick boundaries to even out load,
  and adds or drains machines.
- **One machine is one shard**: no proxy, no extra process, in-memory channels. Nothing is
  paid until a second machine is added.

Open for that later design: what happens when a machine dies mid-tick (replay from the
last save plus the input log is the natural answer), and how saves are stored when no
single machine owns the world.

## Testing parity

1. **Determinism.** The same world and the same recorded inputs, run twice on one core,
   give the same state hash every tick. This catches stray randomness, hash-map order and
   wall-clock use. It comes first and is useful on its own.
2. **Serial equivalence** (the main test). Run the same world and inputs on one core and
   on N cores, with the scheduler made hostile: random worker counts, random delays, ready
   items taken in random order. The state hash and every client's event stream must match
   on every tick. The state hash is built from per-chunk hashes (blocks, block entities,
   scheduled ticks) plus entities, players and global tables, so a mismatch points at a
   chunk.
3. **Vanilla parity.** The existing harness (tools/parity) runs with N cores. New
   scenarios sit on purpose across chunk borders and island edges: pistons pushing over a
   border, instant wire across several chunks, a TNT cannon firing between two builds,
   hopper lines and water crossing borders, a crowded mob farm, two contraptions one chunk
   apart, a contraption growing into its neighbour.
4. **Reach conformance.** A generated test puts every block kind in random surroundings,
   runs each of its handlers under a tight guard and records the furthest read and write.
   It fails if any exceeds the reach table, and it keeps the carrier flag honest.
5. **Safety net.** Tests shrink a footprint on purpose and check that undo-and-replay
   still gives the serial result.
6. **Stress.** Thread sanitizer runs and long bot soaks with the audit on.
7. **Scaling benchmarks.** Tick time on 1, 2, 4, 8, 16 cores for: players spread out, one
   giant mob farm, many separate redstone machines, one giant redstone machine (expected:
   no gain for its block phases), and an empty server (expected: no cost). Later against
   Paper and Folia.

## What is built

**Mobs think ahead** (src/game/sim/ahead.rs, December 2026). Before the mobs' turns every core
takes some mobs, copies each, and has the copy take its turn on the picture of all the others.
What the copy looks at is noted (src/game/mob/notes.rs). Then the turns go on in vanilla's order
on one thread. If nothing in a mob's notes has changed, the copy takes its place, and what it did
is done. If something has, the mob has its turn as ever.

- The notes are taken by the scene, the view of the blocks and the points of interest. Mob code
  does not know of them. So mob code must read others only through `Cx`, and a new kind of
  reading needs a note of its own.
- A search by place that can only mean some types says so (`Scene::search` with `Kinds`, or
  `.only(..)` on a target goal). A zombie that looks for villagers does not mind then that
  another zombie moved. Before this a quarter of the zombies' thoughts were in vain, now none.
  Tests check that `Kinds` leaves out nobody a goal would take.
- A mob that rolls dice which are not its own cannot be thought ahead: the dice are put back,
  and it has its turn as ever.
- A copy is written over an old one of the same type (`clone_fields!`). Allocating a copy with
  its fifteen goals anew took longer than the mob's turn.
- Every core looks after the same mobs tick after tick, so that it has them in its cache. What
  the ordered part needs of them is asked for a few mobs early (`crew::fetch`).
- With few mobs one core is as quick, and all together would only burn more power. Now and then
  the two ways take turns for 24 ticks, and the clock decides which way the next ones go. That is
  the one place where the clock has a say, and it only chooses who does the work. The two are
  tried side by side because 30 players who join at once keep all cores busy: tried one after the
  other, all cores could look slower than one. If they do, they are tried again two seconds later,
  then four, and so on.
- All mobs of a level are thought ahead in one go (up to 8,192). In groups of 1,024 the same
  number of thoughts were of use (99 of 100), but every group had to look up the land anew:
  36 ms for the turns of 4,500 mobs, now 31.
- In tests every thought that is taken is also had again in the mob's turn and compared, and a
  world with 24 kinds of mobs has to come out the same with one thread and with many.

**Mobs think while blocks have their turns** (src/game/sim/meanwhile.rs, December 2026). A level's
tick begins with its blocks, growth and new mobs, one after another on one thread. The other cores
begin with the mobs right then.

- For that they get the mobs, the picture of the scene and the points of interest on loan. As long
  as these are out they are only read, by everybody. Whoever wants to change one of them has it back
  first: `MobList` and `Lent` see to that, so no other code has to know. The wait is for a single
  mob's thought at most. After the change they go on (`Sim::think_on`).
- What a mob looked at is noted from the start of the tick. When the mobs' turns come, those whose
  notes do not hold any more are thought again. Of the early thoughts 99.5 in 100 hold.
- In tests the blocks may be made to wait until every mob has thought, while sand falls on them. The
  world has to come out the same.

**Mobs that look the same after their turn** are three out of four: they stand and look, or only
count down. Nobody else can see a difference, so such a thought is taken over without a look at the
mob itself, by swapping the two (`Taken::Same`).

**Dropped items that lie still** (src/game/sim/item_rest.rs) only count on. An item that did not move
in its turn keeps what it rests on. Until something changes around it, its turn is to grow older.
Every fortieth turn is a whole one. Something new that a lying item should feel has to be known in
`item_rests`; in tests random things happen to resting items, and every one is
compared with one that has all its turns.

With these three, 30 players on natural land with 3,000 mobs take 26 ms a tick where it was 32 before
(four cores that also serve the players, measured in turns).

**Looking for spawn places and for blocks that tick** (src/game/sim/mobs/spawner.rs, plants.rs).
Around 30 players who are apart that is a search in 10,000 chunks a tick, and nearly every one
of them finds nothing. From 1,024 chunks on all cores search first, reading only. Then the
chunks where one of them found something have their turn in the same order as ever.

- A chunk's dice are its own: for spawning they are made of the tick's, the chunk and the kind of
  mob (`Rng::of`), for random ticks each chunk's draws begin at a number of its own. So a chunk
  that finds nothing can be left out, and nobody after it throws anything else.
- A chunk that was changed since the search (a plant grew over its border) is searched again in
  its turn. In all others the blocks that tick are known from the search.
- Most blocks that tick at random do nothing with it. The search rules those out that can be told
  from their chunk alone (`Turn::rests`): grass whose neighbours are grass or covered dirt, leaves on
  a tree, lava with nothing to burn around it, and vines, kelp and crystals whose first throw fails.
  For that their dice are made of the place and the tick, and thrown again in the turn. Whoever gives
  such a block something new to do has to look there; tests let every block that rests have its turn
  too, and it must change nothing.
- Which layers of a chunk can have such blocks at all is kept in 48 bytes beside it. Most draws
  end there, without a look at the chunk's sections.
- In tests every chunk that was left out is searched again, and must find nothing.

**Redstone, water and lava think ahead** (src/game/sim/blocks_ahead.rs, src/world/over.rs,
December 2026). The scheduled ticks that are due in a tick (repeaters, torches, comparators,
observers, lamps, dust that follows them, water and lava) are put into groups by the chunks around
them. Every core takes groups and runs their ticks with the game's usual code, but on a *sheet* laid
over the world: what is written stays on the sheet, what is read under it is noted by cubes of
8x8x8 blocks, and what would be told to players, scheduled or put out by a comparator is a list.
Then the ticks go on in vanilla's order on one thread. Where nothing in the noted cubes has been
changed since by somebody else, the list is carried out. If something has, the tick runs as ever.

- There is no second version of redstone or water for this. The same functions run, and
  `World::get_block`, `set_block` and `schedule_tick` go to the sheet while a thought is on.
- Whatever a sheet cannot hold spoils the thought (`Sim::beyond_thought`): block entities, items
  that drop, game events, pistons that start to move, dice. Such a tick runs in its turn as ever.
  A new block needs nothing for this: only kinds in the table `Known` are thought about at all.
- Groups that got in each other's way are one group for the next minute, so a machine that spans
  many chunks stays whole after its first clash.
- Below 12 ticks at once, and wherever the clock says that one core is as quick, nothing is
  thought ahead.
- In tests every other thought that is taken is also run for real, and blocks, schedules,
  comparators, dice and messages have to be the same. Another test builds random heaps of machines
  and water twice and runs them with one thread and with many (320 such worlds while it was
  written; two thirds of the ticks came from thoughts).

30 players, each beside a redstone base with clocks, pistons, lamps and water, four cores that also
serve the players, milliseconds a tick measured in turns: 32 and 34 before, 23 and 22 after. With
one thread it is the same as before.

**Blocks that tick at random** no longer look up their 9,000 chunks each tick: the list and the
chunks are kept until a player crosses into another chunk or land comes or goes.

**Work for the next tick is done while others wait** (`Crew::later` in src/game/crew.rs, December
2026). About half of a busy tick has to be done one thing after another, and the other cores had
nothing to do then. Now they look at what the next tick's random ticks will meet, and where its new
mobs may find a place, among some 9,000 chunks around 30 players. It holds for every chunk that does
not change until then (`World::listen` tells which do), and only the few chunks where something was
found have a turn at all.

- The dice of these two are thrown one tick ahead, with one core as well, and each chunk's are made
  of them. That is why the look can come early, and why it finds the same with any number of cores.
- The look for mobs goes by the land alone. Where it matters whether a player goes four blocks, it
  says "perhaps", and the chunk is looked at again in its turn.
- Grass between grass and leaves on a tree do nothing with their turn. That is seen in the same
  look, so they have none.
- Most searches for mobs begin inside solid rock and end there. Which sections of a chunk are
  solid throughout is kept beside it, so those end without a look at a block. One core gains by
  that as well.
- In tests every chunk that was passed over is looked at again and must have nothing, and random
  wild worlds come out the same with one thread and with many (120 while it was written).

30 players on natural land with 3,000 mobs, four cores that also serve the players: 42 ms a tick
before, 36 after.

**The overworld, the Nether and the End tick side by side** (src/game/sim/apart.rs, December
2026). Each level that ticks gets a simulation of its own for that time, with the level, its
players and its tickets, and all of them go at once, each on a core. What they share goes from one
to the next in vanilla's order:

- What a level only seldom needs (scores, advancements, maps, gateways, plugins, the cooldowns of items) is
  fetched when it is first asked for (`Baton`). That waits until the levels before are through. So
  each level finds it as in vanilla, and the code that asks does not have to know. The world's
  random sequences (loot) wait in the same way.
- A level that has to do with another one after all takes the whole server for itself
  (`Sim::reach`; `Sim::enter` does it by itself). The levels before are through by then. If it is
  about a later one, those go first. An example is a wolf that dies while its owner is in another
  dimension, or something that a plugin wants to hear of. The time they wait for each other is
  counted (`Spells`). When it comes to more than a fifth of what the cores could have done lately, the
  levels go one after another for four seconds, and for longer each time it happens again: at most
  half a minute. So a server with a plugin that listens to every block loses nothing.
- What is read all the time but changes only by commands (teams, a few settings, whether a player
  in another level lives) is known to each level from before the tick (`Seen`, `Away`).
- Ids of entities are given out in turns, and each level has dice of its own.
- What everybody is to be told goes to the players of other levels once all are through, in order.
- With one core the same is done, only that one thread goes from level to level. So the outcome
  never depends on the number of cores.
- When something is likely to travel or a command to run, the levels tick one after another as
  before (`Sim::keeps_apart`): something stands in a portal or is about to fly into one, a command
  block or a scheduled function is due, somebody sleeps. What goes into the next level then still
  has its turn there in the same tick, as in vanilla.
- In tests a level that looks for a player who is elsewhere fails at once. Random levels with mobs,
  lava, TNT, portals, pearls and command blocks come out the same with one thread and with many, and
  every player is told the same in the same order (60 such worlds while it was written, some of them
  with teams, some with up to five plugins).
- The helpers take part in several jobs at once (src/game/crew.rs), so the mobs of each level are
  still thought ahead on every core that is free.

10 players in each of the three, four cores that also serve the players: 29 ms a tick before, 19
after. The busiest level alone takes 17.

**One world in areas** (src/game/sim/areas.rs, src/world/areas.rs, December 2026). Players who are
far apart have nothing to do with each other: what one of them sets off never gets to the other within
a tick. So a level with many players over a wide land is taken apart, and each part has its turn on a
core of its own, with the machinery that has the dimensions tick side by side. This came instead of the
ledger and the tickets of stage 3, for entities, machines, random ticks and the players' own turns alike.

- What makes an area is where players are and which chunks tickets keep going, **never how many cores
  there are**. With one core the same areas have their turns one after another. So the outcome is the
  same with any number of cores.
- Around each player goes the land that ticks there, and as much more as anything can reach within a
  tick. Land that touches is one area. Players who can see each other's mobs are always in the same.
  Between two areas there is always land in which nothing ticks. That is why it cannot be told from
  the game which of them went first.
- An area is a `Level` like any other, over the same chunks: its mobs and items, machines, scheduled
  ticks and dice are its own. It ticks, has its players' turns and ends its tick on one core. Areas stay
  apart between ticks. They become one before the next tick when players come near each other.
- With fewer than 200 mobs, or with all players in one place, the level stays whole, and nothing is
  different from before.
- `Sim::enter` still means **all** of a level, and puts it together when it is in areas: that is what
  commands do. `enter_player` is the area of one player, `in_each_area` goes through all of them.
- **Nothing that happens in most ticks may read what areas fetch from each other** (`Baton`). The area
  then waits for all before it, and the cores have nothing to do. In the first version that cost all
  that was won: which score follows a statistic, whether somebody has a border of their own, what
  advancements listen for, whether a gateway is open. These are known from before the tick now (`Seen`,
  `Away`).
- Loot follows the world's random sequences. Each area draws from a fork of them, and what they drew is
  brought together in a fixed order when the tick is over (sequences.rs).
- **Plugins** find all of a level when they look at what is in it: the areas come together at that
  moment, and stay so until the blocks that are ticking, or the blast, are through
  (`Sim::plugins_may_look`). A plugin that only reads blocks, talks to players or looks at its own notes
  needs none of that, and most questions about one player, one entity or one place are answered by
  the area it is in (`about_to_touch`, `about_to_move`, `about_to_look_around` and the like, set by
  `State` in plugin/runtime.rs). When plugins look at whole levels in too many ticks they stay whole for a while.
- A plugin is one thing for the whole server. So a call into one waits for the areas before. Therefore:
  - what comes by itself in a tick (mobs that spawn, dropped items and orbs, chunks) is kept in lists of the
    area and plugins hear of it when all levels are through (`Sim::ask_of_new`). Until then nobody is shown a
    new mob or item, and nobody can take it.
  - a plugin says which changes of blocks it wants to be asked about, and which it only wants to know of
    afterwards (`hear-changes`, plugin/changes.rs). The rules are known to every area, so a change that
    concerns no plugin costs a look at two bit sets. A plugin that does not say so is asked about every
    block, and keeps the gain away.
- Tests build random places with mobs, lava, TNT, sculk, portals and redstone far apart in one level, and
  compare all blocks, entities, dice and all that every player is told: with one thread and with many,
  put together in every tick and never. Another does so with example plugins (some 300 worlds while it
  was written, 113 of them with plugins in twelve sets). Plugins with timers can only be compared if the
  timers do not matter: those go by the clock on the wall.

Measured in turns against the version before, natural land, hard, at night, four cores that also serve
the players, milliseconds a tick:

| Scene | Before | In areas |
|---|---:|---:|
| 100 players spread out | 69.6 | 51.0 |
| The same with four plugins | 81 | 50 |
| The same, and one that hears of every block change | 82 | 78 |
| Five players far apart | 9.7 | 8.6 |
| Five far apart, two cores | 14.6 | 13.6 |
| Five far apart, one core | 26.1 | 26.6 |
| Five players together | 5.4 | 4.3 |
| Five together, one core | 11.7 | 12.0 |
| One player | 2.9 | 3.0 |
| Nobody | 0.2 | 0.2 |

With 25 published plugins and 30 players far apart (measured on another day, 17 ms without plugins): 33 ms
before plugins heard of new mobs at the end of the tick and four of them had rules for block changes, 21.5 with
both, 33 with the first alone. With 28, among them maps drawn by jobs: 52 as long as
starting a job and moving a mob a few steps put the areas together, 34 since they do not.

The numbers of small servers differ by less than they vary from run to run; in pairs run at the same
time, five players together on a single core cost 3 to 5 in 100 more. With 100 players all four
cores are busy to the end of a tick, so this machine cannot tell how far it goes with more
([another one can](#how-far-it-goes-with-more-cores)). All of this was measured with bots. A crowd in one
place is one area: there the thinking ahead above is all there is.

**What clients are told of mobs** (`track_mobs`) is worked out on every core too, and the picture
of all entities is kept from one tick to the next.

Measured with `python3 tools/bench_mobs.py`, one player, four virtual cores, milliseconds a tick
(the quickest of several sprints; this machine's numbers vary by a third):

| Scene | Before | Now, one core | Now, four cores |
|---|---:|---:|---:|
| 2,500 pigs | 9.8 | 8.5 | 6.1 |
| 1,500 animals of ten kinds | 6.5 | 5.8 | 5.4 |
| 1,000 zombies | 5.5 | 4.6 | 3.4 |

With 30 players spread over natural land and 4,000 natural mobs (hard, at night) a tick took 81 to
98 ms before the searches were shared and 55 to 65 ms after, both on four cores that also had to
serve the players. The next stage (all mobs in one go, a fair trial of both ways, less looked up
twice) took another quarter off, measured in turns at normal speed: 76 and 86 ms before, 62 and
71 after the first half of it, and about 8 in 100 less again after the second.

Where it stands (December 2026): 30 players on natural land with 3,000 mobs take 54 ms a tick on one
core and 22 on four. The four are busy for 80 in 100 of that time, with the players' connections on
the same cores. About 15 ms are left that go one after another. That is what more cores cannot make
shorter where players are close together. Areas (above) take care of those who are not.

Light on all cores (stage 2) was measured and left out: it is about 1 in 100 of a tick, also in bases
full of lamps.

### How far it goes with more cores

One build (4c90d058, no plugins) with one to twelve threads for the tick, on a desktop with 6 cores and
12 threads (AMD Ryzen 5 5500, Linux), December 26, 2026. Milliseconds a tick, the middle of three runs:

| Threads | 100 players spread out | 30 players far apart | 5 players together |
|---:|---:|---:|---:|
| 1 | 84 | 23.2 | 1.6 |
| 2 | 61 | 12.8 | |
| 4 | 44 | 8.9 | 1.6 |
| 6 | 36 | 7.7 | 1.5 |
| 8 | 37 | 7.0 | |
| 12 | 33 | 6.8 | 1.6 |

A tick has to stay under 50 ms for the game to run at full speed: one thread cannot keep up with those
100 players, four can. Most of the gain is there with 6 threads, one for each real core. The runs with 100
players differed by up to about 15 in 100, so 6 and 8 threads are as good as equal there. Five players
together gain nothing and lose nothing. An empty cell was not measured. The players were bots on the same
machine, and took very little of its processor. This table compares numbers of threads with one version of
Flint. The tables above compare versions, on another machine, so the two do not go together.

### A crowd in one place

Folia and its relatives give a crowd in one place one core. Here its thinking is shared out: what stays on one core are the mobs
whose thoughts were in vain, because somebody shoved them or moved where they looked, and the bookkeeping. In December 2026 it was
measured what sharing out these mobs too would bring, with one player in the middle of a farm: 156 pens with 50 animals each,
7,800 in all, four virtual cores.

**How much is left to one core.** In pens that have settled 10 to 13 of 100 turns, in the first minute, while all still shove
their way apart, 35 to 40.

**What was tried: second thoughts.** After the first thoughts it is known who will shove whom and who moves where. Whoever is
touched by that thinks again, on all cores, on a picture in which those before it have had their turns already, and waits for
those before it that are thinking again themselves. (Block-STM and Calvin run transactions in a given order like this.) Mobs shoved
a moment ago skip the first thought. In their turns the thoughts are checked as ever, so the world stays the same: the first version
passed the test with 24 kinds of mobs, every thought compared with the turn itself. Later ones were only timed.

**What it brought.** 1 to 3 of 100 turns were left to one core. But the tick was as long as before in settled pens and in a horde of
1,200 zombies, and only about 8 to 10 in 100 shorter in restless pens. A thought costs a core about twice as much as the turn itself
(the copy, the notes, memory that another core wrote last), so four cores gain little on what one does in place, and finding out who
waits for whom takes time too. By the times measured it might be 15 to 20 in 100 with eight cores or more; that was not tried. It would have
been some 800 lines at the heart of the mobs' tick, so it was left out.

**What was built instead** helps with one core as well. Every mob asks in every tick who touches it, and looked at everybody in
the 16 x 16 blocks around it for that. Their boxes now lie side by side in single precision, a hair too large, and eight are
compared at once (src/game/mob/boxes.rs); only who is left is looked at exactly. Each column also knows which types it has, so a
zombie that looks for villagers passes over columns with zombies only.

Milliseconds a tick, the middle of three to seven runs in turns, one player in each scene, four virtual cores. Runs differ by
some hundredths:

| Scene | One core before | Now | Four cores before | Now |
|---|---:|---:|---:|---:|
| 156 pens of 50 animals | 40.0 | 33.5 | 31.2 | 27.3 |
| 1,200 zombies pushing at 40 villagers behind fences | 7.0 | 6.0 | 6.4 | 5.5 |
| 900 cows in one pen | 4.8 | 3.7 | 4.8 | 3.8 |
| 1,890 packed farm animals | 8.8 | 8.1 | 7.1 | 6.4 |
| 30 redstone machines | 2.3 | 2.3 | 2.4 | 2.4 |
| Natural land, nothing built | 1.1 | 1.1 | 1.1 | 1.1 |

So several cores do help a single player too, but only beside many mobs. Where one core is enough, one core does the work, and
machines alone gain nothing from more of them.

## Build stages

Each stage ships on its own, keeps the one-core result, and is checked by the tests above.

| Stage | What | Risk |
|---|---|---|
| 0. Determinism | Keyed random streams, fixed orders everywhere, buffered output joined in order, the state hash, tests 1 and 2 as CI | Low: mechanical |
| 1. Think in parallel | Mob thinking, what clients are told of mobs, spawning, which blocks have a random tick (all **built**); who sees which mob, encoding on all cores | Low: no shared writes |
| 2. Light pass and levels | Light in one pass after the tick and the three levels side by side when nothing travels (both **built**); light on all cores | Medium |
| 3 and 4. Areas | Areas of one world side by side, with their entities, machines, random ticks and players' turns (**built**, instead of the ledger and tickets planned above: simpler, and as exact) | High: the core of the work |
| Not planned ([why](#a-crowd-in-one-place)) | Ledger and tickets: wrappers, guard, undo record, a scheduler within one area | High |
| 5. Machines | Shards, ghost rims, moving borders, front tier | Its own project |

Targets to accept a stage (to be measured, not promised): with one worker, no more than a
few percent slower than before; entity-heavy worlds speed up near-linearly through
stage 1; spread-out servers do the same after stage 3.

## Limits and open questions

- One connected contraption is one island for block updates. Shrinking the unit from
  chunks to 16-block sections helps tall bases; it does not split a single machine.
- Shared lag is a consequence of exactness.
- Command-heavy data packs stay serial in the ticks where they run.
- The undo record costs something on every scheduled phase. Stage 3 must measure it;
  whole-object copies for containers may need to become per-slot logs.
- The deferred light pass must be compared with vanilla where light matters the same tick.
- The threshold below which a phase runs inline needs measuring.

## Coding rules for every thread, starting now

These keep new code ready and cost nothing today.

1. **Randomness.** In mob code use the mob's own `rng`. Elsewhere call `fastrand::` only
   directly inside `impl Sim` methods, where one sweep can swap it later. Helper functions
   outside `Sim` take the random values, or a `&mut mob::Rng`, as a parameter. Never use
   randomness from another thread or to pick an iteration order.
2. **Order.** Never let `HashMap` or `HashSet` iteration decide a result: who acts first,
   which block changes first, which packet goes first, which entity gets the lower id. If
   the loop body does more than read, sort first (by id or position) or use a `BTreeMap`.
   Lookups, counts and `any`/`all` are fine.
3. **Time.** Game logic counts ticks (`self.tick`, the world's game time). No
   `Instant::now()` or `SystemTime` in anything that changes the world. Profiling,
   connection timeouts and choosing which core does something are fine.
4. **Use the front doors.** Change blocks through `Sim::set_block`, `set_block_flags` and
   their relatives, never by writing a chunk from game logic. Spawn through `spawn_entity`,
   `spawn_mob`, `summon`. Take ids from `alloc_id`. Schedule ticks with `schedule_block`
   and `schedule_fluid`. Send through `broadcast`, `broadcast_near`, `broadcast_to` and
   `Player::send`; do not add new direct `tx.send` calls.
5. **Mobs think, the sim applies.** Code under src/game/mob reads through `Cx` (`view`,
   `scene`) and pushes an `Action`. Do not give mob code a way to write the world or
   another entity directly. New goals, tasks and sensors must be `Clone`; a new field of
   `Mob` also goes into its `clone_fields!` list (it does not compile without). Those that
   own vectors or boxes use `clone_fields!` too, so that a copy takes no new memory.
6. **Stay local, or say so.** A handler (block tick, neighbour update, block entity tick,
   action) touches only what is near its own position. If a feature must reach far, put the
   far part in one clearly named function and add a line to the far-reach inventory below.
7. **No new global game state.** No `static` or `thread_local!` that holds anything a tick
   can change. Caches of data that never changes are fine. State that belongs to a
   dimension goes in `Level` (sim/levels.rs).
8. **Global tables through their owner.** When a block or mob handler must change
   something global (scoreboard, statistics, advancements, time, weather, game rules),
   call a function of the module that owns it instead of editing its fields in place, so
   there is one spot to hook later.

9. **A level may be on its own.** While the levels tick side by side, a level's code only has its
   own players: `self.players.all()` is for code that runs between the levels' ticks or for all of
   them (tests fail where it is not). To reach another level, call `enter` or `reach` first. A new
   field of `Sim` belongs to a level (`Level`), or all levels share it (then make it a `Baton`, or
   have `keep_up_with` copy it if no level changes it). What is read every tick from something
   behind a `Baton` goes into `Seen`, or the levels wait for each other all the time.

Known spots that break rules 1 and 2 today and will be fixed in stage 0 (no need to touch
them now): the 238 `fastrand::` calls; `Sim.entities` and `Players` iteration order;
`World::tickers` and `World::loaded_positions` order.

## Far-reach inventory

Features that touch things far from where they start. Add a line when you add one.

| Feature | Reaches | Where |
|---|---|---|
| Commands, functions, command blocks | Anything | sim/commands |
| Portal travel, `/tp`, respawn, the search for a spot around the world spawn | Another level or any position | sim/portal.rs, sim/levels.rs, sim/commands/respawn.rs |
| End gateways | Up to the outer End | sim/gateway.rs |
| Ender pearls, loyalty tridents, fishing bobbers | Their owner | sim/projectile.rs, mob/projectile.rs |
| Chorus fruit and endermen teleporting | 8 to 64 blocks | mob/teleport.rs |
| Wolves, cats, parrots teleporting to the owner | The owner's position | mob goals |
| A dolphin fed a fish looking for a shipwreck or ocean ruin | Structure placement within 50 chunks (seed only, no blocks) | sim/water_mobs.rs |
| An elder guardian's curse | Players within 50 blocks | sim/water_mobs.rs |
| Explosions | Twice the power plus one; any power by command | sim/explosion.rs |
| Lightning and lightning rods | Rod search up to 128 blocks | sim/lightning.rs |
| Beacons (later conduits, bells, raids) | 50 blocks and more, onto players and mobs | sim/beacon.rs |
| Dragon fight, end crystals | The whole central End island | sim/dragon_fight.rs, mob/dragon.rs |
| Sleeping, night skip | Every player in the level, time, weather | sim/bed.rs |
| Maps, locator bar | Large read-only areas. Whoever has a copy of a map hears of all others who have one, wherever they are: so maps have their turn after all levels and players had theirs | sim/maps.rs `tick_all_maps` |
| Mob caps | Level-wide counts | sim/mobs/spawner.rs, mob/spawn.rs |
| Riding | The other entity | sim/riding.rs |
| Leads | The holder, up to 12 blocks away (16 for ghasts): the leashed entity reads it from the picture while it ticks, which shows a holder that had its turn already where it went (vanilla's order). Tying, cutting and knots happen on clicks and after the turns, where "everything tied to X" is a walk over the level's mobs within 16 blocks of X | mob/leash.rs `tick`; sim/picture.rs; sim/leash.rs `leash_note`, `leashed_to`, `knot_on`, `bind_player_mobs`, `dispenser_cuts_leads` |
| Plugins | Anything, in any loaded level. Raised by player packets, and by block changes, mob spawns, damage, deaths and explosions when a plugin subscribed | sim/plugins.rs (`with_plugins`, the one door for every plugin call) |
| Light of glowing plugin blocks for plain Java clients | Reads the blocks up to 14 blocks around every changed block (palettes first, so nearly always nothing more), and only when a plugin block glows; changes nothing, sends the light of the chunks in the glow's reach | sim/plugins.rs `plugin_glow_keep`, called from `send_block_changes` |
| Game events (vibrations) | Listeners up to 16 blocks away (searched up to 32); a vibration lands up to 16 ticks later | sim/gameevent.rs `game_event`, `tick_listeners` |
| Sculk shriekers | Players within 16 blocks (warnings), 40 blocks (darkness); a warden up to 5 blocks away | sim/sculk.rs `shrieker_respond`, `darkness_around` |
| Sculk catalysts | Sculk charges walking up to 32 blocks from where a mob died | sim/sculk.rs `catalyst_tick` |
| Minecarts | Each other and the mobs they touch: in id order among the mobs, each cart seeing those before it where they now are (trains and crashes need vanilla's order). A cart reaches at most its own box plus 0.2 blocks, the block under it (rails), and for hopper carts the block above; TNT carts explode and command block carts run commands through those features' own doors | sim/minecarts.rs `tick_cart`, `cart_blasts`, `cart_command`, `hopper_cart_suck` |
| Shoving, colliding, boarding | Whom a mob, boat or cart touches in its turn: it runs into them where they are by then and shoves them at once, one after another in id order (vanilla's). Turns of those too far apart to touch need no order, a crowd is one island | mob/scene.rs `bumped`, `had_turn`; sim/shoves.rs; sim/turns.rs; sim/riding.rs `rider_turn` |
| Hoppers, droppers, crafters and vehicle chests | A chest cart, hopper cart or chest boat standing in the block the hopper faces or the one above it | sim/hopper.rs `vehicle_inv` |
| Monster spawners | Players within 16 blocks (wake up), mobs counted within 4 blocks and made up to 4 blocks away | sim/spawners.rs `tick_mob_spawner`, `spawner_spawn` |
| Item frames | A comparator reads the frame on the far side of the block it faces (two blocks away at most), through a table of frames keyed by block. A frame or painting that finds something in its space asks the level which of the two joined first | sim/decor.rs `item_frame_signal`, `decor_note` |
| Maps in item frames | Every player in the level, every tenth tick, in id order: the map's marker for the frame and the map's updates. The map store itself is global: each area only notes which frames there are, the rest is done after all levels (`tick_all_maps`) | sim/decor.rs `note_framed_maps`, `tick_framed_maps`, `map_left_frame` |
| Armor stands | A stand shoves a minecart to ride within half a block of it, and is shoved back: asked for while the stand ticks, done after the turns (the cart is another entity). Dispensers stand one up in the block they face, or put armor on a stand standing there | sim/decor.rs `decor_note` (`Note::CartShove`), `dispense_armor_stand`, `dispense_onto_stand` |
| Debug views | An operator's client that asks is told each tick how long the last one took, after `track_mobs` which goals, brain contents and paths changed in the mobs it sees, and at the end of the level's tick what changed about hives, points of interest, villages, raids, structures and listeners in the chunks it is sent. Reads the level only. Block updates, game events and the blocks things go through are told as they happen (mobs hand in an `Action::Passed`); with nobody asking each of these is one test of a bit | sim/debug_views.rs |
| Bees | A bee looks for hives in the points of interest within 20 blocks and flies to one up to 48 blocks away; entering takes effect after the mob pass (`Action::EnterHive`, in action order, so a hive with one place left takes the first bee). Which hives are full is a sorted list in the scene (`full_hives`). A robbed or broken hive angers the bees within 8 blocks at players within 8 blocks | kinds/bee.rs; sim/hives.rs `bee_enters_hive`, `anger_nearby_bees`; mob/scene.rs |
| Copper golems | A golem looks through the chests of the loaded chunks within 32 blocks (8 up and down) for the next one to visit, the nearest first and then by position; it opens, empties and fills one within a block or two of itself. Both after the mob pass, in action order, so of two golems the first takes the items. An iron golem's flower reaches a copper golem 6 blocks away | sim/copper_golem.rs `golem_seeks_chest`, `golem_at_chest`, mob `Action::GolemGift` |
| Trial spawners | Players within the required range (14 blocks by default) and in sight, their effects; mobs made up to 4 blocks away and followed up to 47; item spawners above a player or mob | sim/trial.rs `trial_detect`, `trial_spawn_mob`, `trial_item_spawner` |
| Vaults | Players within 4.5 blocks | sim/vault.rs `vault_connect`, `vault_update_connected` |
| Brain mobs telling each other (hoglins, piglins, piglin brutes) | Mobs of their kind within follow range (12 to 16 blocks): one changes another's memories. Applied once every mob has ticked, in action order | mob `Action::Remember`, `Action::Tell`, handled in sim/mobs.rs `run_mob_actions` |
| Mobs and doors | A door within 3 blocks of the mob; shutting it looks at mobs of its type within 2 blocks of the door | mob `Action::Door`, sim/redstone.rs `mob_door` |
| Structure blocks and the jigsaw block's Generate button | Triggered by a redstone signal or an operator's editor packet. Saving reads a box of up to 48 blocks a side that starts up to 48 blocks away, with the entities in it; Detect reads the block entities of loaded chunks within 80 blocks; loading writes such a box (blocks, block entities, entities) through the generation region; Generate grows pieces up to 128 blocks from the jigsaw. The template store is global | sim/commands/structblock.rs `template_from_world`, `sb_detect_size`; sim/commands/place.rs `place_template_at`, `jigsaw_generate_at` |
| Piglins minding their gold | A player who breaks a block of `#guarded_by_piglins` or opens a chest, barrel, shulker box, ender chest, playlist chest or chest vehicle angers the piglins (not brutes) whose box meets the player's box grown by 16 blocks, lowest id first; opening only angers those that see the player | sim/mobs.rs `anger_nearby_piglins` (called from sim.rs `destroy_block`, `open_screen` and sim/vehicles.rs) |
| Points of interest and villagers | Job blocks, beds and bells are found in the level's POI store (mob/poi.rs, per level, read-only while mobs think): searches reach 48 blocks, village checks 6 sections. Claims are asked for (`Action::TakePoi`, `Action::ReleasePoi`) and applied in action order once every mob has ticked; a claim given back on death can be in another dimension. Villagers read each other's job sites through the scene and change each other's through `Action::Remember`. Two villagers that meet swap gossip through `Action::Gossip` (both change, applied after the mob pass); a villager that dies tells every villager it could see with `Action::Tell` (`villager::witnessed_murder`). A couple's baby (`Action::VillagerBirth`) claims its bed, changes both parents and spawns the child in one step (sim/villagers.rs `villager_birth`). A bell that rings tells every mob within 32 blocks (`bell_heard`, from block code). Villagers that slept call up an iron golem after gossip or every 100 ticks while panicking (`Action::SummonGolem`); the sim counts the villagers within 10 blocks that want one, spawns the golem and marks them all (`spawn_golem_if_needed`). Iron golems read the villagers' hated players and golem wishes from the scene (`VillagerEnt.hated`, `wants_golem`) | mob/brain/village.rs; kinds/villager.rs `gossip`, `on_death`; kinds/iron_golem.rs; sim/villagers.rs `villager_birth`, `bell_heard`, `spawn_golem_if_needed`; sim/mobs.rs `run_mob_actions`; sim/levels.rs `poi_of` |
| Wandering traders | Once a day or so the overworld's trader spawner (`tick_trader_spawner`, after natural spawning) picks a random player and spawns a trader near a meeting bell within 48 blocks of it or near the player, with two trader llamas leashed to it (`wandering_trader_near`); its chance and countdown are saved world data. A trader llama leaves when the trader holding its lead does: it reads the trader's countdown from the scene (`scene.traders`, refreshed right after a lead holder ticks, so the llama sees this tick's value as in vanilla) | sim/mobs/traders.rs; kinds/trader_llama.rs `maybe_despawn`; mob/scene.rs `trader_despawn_delay`; sim/mobs.rs `mob_scene` |
| Golems built from blocks | A carved pumpkin or jack o'lantern placed in the world (by a player, a piston, an enderman or a dispenser) looks up to 3 blocks away in every direction for the rest of a snow or iron golem; a match clears all the pattern's blocks, spawns the golem and updates the neighbours of every cleared block (`try_spawn_golem`, from the block's onPlace). A dispenser places the pumpkin only where it finishes one (`can_spawn_golem`). Withers are built the same way by a skull that a player or a dispenser puts down (`wither_skull_placed`, `can_spawn_wither`). Snow golems leave snow through `Action::PlaceSnow` (checked and placed after the mob pass) | sim/golems.rs; sim/update.rs `on_place`; sim/dispenser.rs; kinds/snow_golem.rs; sim/mobs.rs `run_mob_actions` |
| Illager patrols | About every ten minutes of daylight the overworld's patrol spawner (`tick_patrol_spawner`, after the wandering trader spawner) picks a random player and spawns a patrol 24 to 47 blocks away (chunks within 10 blocks loaded) of 2 to 8 mobs by local difficulty; ids are given out after the members are made, in order. While walking, a patrol leader sets the next stop of every patrolling monster within 16 blocks (`Action::PatrolTarget`), and a member holding its ground sets the target of every raider within 8 blocks (`Action::SetTarget`, `Action::Aggressive`); both are applied after the mob pass in action order | sim/mobs/patrols.rs `tick_patrol_spawner`, `patrol_at`; kinds/raider.rs `LongDistancePatrol`, `HoldGroundAttack`; sim/mobs.rs `run_mob_actions` |
| Evoker spells | Fangs: up to 16 entities placed in a row or two rings, each found by reading blocks down a column (`cast_fangs`), and when they bite, `Action::Hurt` for every living thing in their box but the evoker's allies. Vex summoning: three mobs made, finalised and spawned (`Action::SpawnInTeam` puts them on the evoker's team). Wololo: `Action::Wololo` turns a sheep up to 16 blocks away red. All applied after the mob pass in action order | kinds/evoker.rs `cast_fangs`, `summon_vexes`, `wololo`; mob/fangs.rs; sim/mobs/spells.rs |
| Vexes | Read their owner's target by UUID (`CopyOwnerTarget`); the owner's ally flag rides on the scene entry (`Ent::ILLAGER_OWNED`) | kinds/vex.rs |
| Ravagers | A roar hurts and throws back every living thing within 4 blocks (`Action::Hurt`, `Action::Push`, after the mob pass); a ravager whose bite a shield stops reaches back into the shield code (`ravager::blocked_by_shield`, from `block_using_item`) | kinds/ravager.rs; sim/shield.rs |
| A wither's boss bar | After the mobs' tracking (`track_boss_bars`, end of `track_mobs`) each wither's bar is sent to the players who are shown the wither, and taken from those who no longer are; the end of its charge is heard by every player of the server (`global_level_event`) | sim/mobs/withers.rs; sim/dragon_fight.rs |
| Raids | A level's raids tick once a game tick (`tick_raids`, after block ticks, before entities): each reads every player of the level (boss bar viewers, the horn), the points of interest round its centre, and the chunks round each spawn spot it tries; a wave's raiders are made, given ids and added in vanilla's order (`raid_spawn_group`), riders mounted after their ravagers. Raid Omen running out starts or grows the raid nearest the player (`create_or_extend_raid`, from the player's effect tick). Mobs read the raids from the scene (`scene.raids`) and change them only with actions applied after the mob pass: joining one within 96 blocks (`Action::JoinRaid`), dying in one (`RaiderDied`, the killer becomes a hero), being hurt (`RaiderHurt`, the bar), taking up a lost banner (`TakeRaidBanner`); a raider coming into the world rejoins its wave (`raider_entered`, from `add_mob`). Villagers read the raid the same way and ring the bell with `Action::RingBell`. A bell that rang keeps the mobs within 48 blocks (`bell_rang`), and `tick_bells` (with the block entities) makes the raiders among them glow | sim/mobs/raids.rs; mob/raid.rs; kinds/raider.rs `pre_ai_step`, `die`, `hurt`, `ObtainRaidLeaderBanner`, `PathfindToRaid`; sim/effects.rs `tick_effects` |
| Zombies in villages, turtle eggs | At night a zombie within 6 sections of a village picks a spot up to 15 blocks away, looks for a claimed job block, bed or bell within 10 blocks of it in the level's POI store and walks there (`MoveThroughVillage`, reads only); every kind of zombie looks for a turtle egg within 24 blocks, asking the section palettes first (`BlockView::may_have`), and stamps on it (`AttackTurtleEgg`, `Action::RemoveBlock`). Doors are opened and broken from right beside them (`Action::Door`, `Action::CrackBlock`, `Action::RemoveBlock`) | goals/zombie.rs; goals/door.rs |

## Vanilla facts this design relies on

Checked in the 26.4.1 server source on Dec 20, 2026:

- `ServerLevel.tick`: world border, weather, sleep, time, block ticks, fluid ticks, raids,
  chunk source (spawning, then chunk ticks), block events, dragon fight, entities, block
  entities.
- `ScheduledTick.DRAIN_ORDER`: trigger time, then priority, then sub-tick order.
- `ServerLevel.runBlockEvents`: a linked set drained from the front; new events go to the
  back.
- `ServerChunkCache.tickChunks`: spawning chunks are shuffled with the level's random
  source every tick; block ticking goes through `ChunkMap.forEachBlockTickingChunk`.
- `Level.random` and `Entity.random` are `RandomSource.create()` (unseeded); the random
  tick position generator `randValue` starts from a random number.
- `EntityTickList` is an insertion-ordered map.
- `Mob.serverAiStep` uses `tickCount + getId()` to pick full or light goal ticks.
- `ThreadedLevelLightEngine` queues light work and runs it on another executor.

## References

- Folia: [region logic](https://docs.papermc.io/folia/reference/region-logic),
  [overview](https://docs.papermc.io/folia/reference/overview)
- [ShreddedPaper](https://github.com/MultiPaper/ShreddedPaper),
  [MultiPaper](https://github.com/PureGero/MultiPaper)
- Thomson et al., [Calvin: Fast Distributed Transactions for Partitioned Database
  Systems](https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/calvin.pdf)
- Gelashvili et al., [Block-STM](https://arxiv.org/abs/2203.06871)
- Blelloch et al., [Internally Deterministic Parallel Algorithms Can Be
  Fast](https://jshun.csail.mit.edu/determ.pdf)
