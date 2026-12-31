# Flint plugins in JavaScript or TypeScript

A plugin written in JavaScript is a `.wasm` file like any other: it runs on every system Flint
runs on, for Java and Bedrock players, and nobody installs anything but that file. The engine it
runs on ([QuickJS](https://github.com/quickjs-ng/quickjs)) is inside it, which makes it about 3 MB.

Everything in the [plugin guide](../README.md) goes for these plugins too: what there is to
know about items, blocks, events, menus and so on is written there once, with examples in Rust.
This page says how the same things look in JavaScript.

There are two ways to write one. A [script](#scripts) is a file that the server runs as it is, with nothing to install
or build. A [plugin that is built](#a-first-plugin) can also use packages from npm, and is one `.wasm` file with everything
in it. Both can be in TypeScript.

## Scripts

Put this into the server's folder `plugins`, as `welcome.js`, and type `/plugins reload changed`:

```js
export default {
  commands: {
    hello: ({ player, reply }) => reply(`§aHello, ${player?.name ?? 'console'}!`),
  },
  async onJoin(player) {
    await sleep(20)
    player.sendMessage(`§eWelcome, ${player.name}`)
  },
}
```

That is a whole plugin: `/plugins` lists it, and it can do all that others can. Its id is the file's name, so that is
lowercase letters, digits, `-` and `_`; `version`, `description`, `needs` and the like can stand in the object. Its parts can
be exported one by one as well: `export const commands = { ... }`, `export function onJoin(player) { ... }`. While you
work on it, let the server take every change at once: `watch = true` under `[plugins]` in `flint.toml`. A mistake in it is told
in the log, with its file, its line and the code there, and until it is mended the plugin does not run. A call that there
is not is told as soon as the script is read: `welcome.js:4: there is no server.players: did you mean server.onlinePlayers?`
So is what events and commands are told and is nowhere (`player.hp`) or never so (`block === 'stone'`: a block is its whole
id, `minecraft:stone`, and its state, `minecraft:oak_log[axis=y]`), a name that nobody made (`playr`, or `Material` and `World`
from other servers, with what does it here), and a call without its brackets: `for (const player of server.onlinePlayers)`.

- Everything on this page that comes from `flint-plugin` (`server`, `sleep`, `ask`, `storage`, `db`, `settings`, ...) is there
  without an `import`, and with one too: the same file can become a plugin that is built.
- A script can be in TypeScript as well: `welcome.ts` instead of `welcome.js`. Flint leaves the types out and does not check
  them, your editor does. The types, such as `Player`, are there without an `import`, too. Decorators,
  `import x = require()` and `export =` are not understood.
- Pictures, sounds and more code go into a folder with the script's name, where the plugin's own files are as well:
  `import hat from './welcome/hat.png'`, `import { count } from './welcome/counting.js'`. Besides `.js` and `.ts` these can be `.json`,
  `.txt`, `.html`, `.css`, `.svg`, `.sql` and `.mcfunction` for a text, `.png`, `.ogg`, `.nbt` and `.bin` for bytes. [The game's own
  pictures](../guide/items.md#the-games-own-pictures) need no file: `texture: 'minecraft:item/amethyst_shard'`.
- `flint --new-plugin welcome.js` (or `welcome.ts`) begins a script, with a test for it and with what an editor such as VS Code needs to
  complete names and to tell of mistakes (`flint-plugin.d.ts` and `jsconfig.json`). For a script that is there already it adds
  only those two; with a newer Flint, use it again.
- `flint --test-plugin welcome.js` plays the tests in `welcome/tests`.
- Flint reads a script once, which takes a second or two for thousands of lines, and keeps what it made of it beside its other
  prepared code. After that it starts as fast as any plugin.
- There is no `import` of packages or in the middle of the code, no `async function*`, and no `super` in `async`
  functions. For these, build it.

To hand a script on, give away the file, and its folder if it has one. One without a folder can also be got from the web, as
all plugins: `/plugins get https://example.org/welcome.js`. It runs on servers with this version of Flint or a newer one. [`examples/visits.js`](examples/visits.js) greets players, counts their visits and has an item, a setting and a form.
[`examples/museum.js`](examples/museum.js) shows everything that the plugins of your server bring, in a world of its own, and
[`examples/dragon.js`](examples/dragon.js) brings the dragon of the End back an hour after it was beaten.
[`examples/lamps.js`](examples/lamps.js) has blocks of its own in a single file: their pictures are the game's.
[`examples/signs.js`](examples/signs.js) has shops on signs.
[`examples/quests.ts`](examples/quests.ts), in TypeScript, gives everybody three quests a day and rewards for them.

## A first plugin

You need [Node.js](https://nodejs.org) 20 or newer and the server's program, which makes a folder to
write a plugin in:

```sh
flint --new-plugin my-plugin js      # or ts, for TypeScript
cd my-plugin
npm install
npm run build
```

The folder has a copy of this SDK in `flint-plugin`. `flint --new-plugin my-plugin` with a newer Flint renews it, for what
the new version can do, and touches nothing else. A plugin that is built goes on running on newer servers without that.

That makes `my-plugin.wasm`. Put it into the server's `plugins/` folder and type
`/plugins reload changed`. While you work on it, let every change go straight there:

```sh
npx flint-plugin build --watch --out /path/to/server/plugins/my-plugin.wasm
```

(`/plugins reload changed` puts the new file to use, and leaves the server's other plugins alone.)

`flint --test-plugin` in the plugin's folder plays its tests, without a game: files in `tests` that
say in plain words what players do and see
([Testing a plugin](../README.md#testing-a-plugin)).

This is what `plugin.js` can look like:

```js
import { ask, plugin, server, sleep, storage } from 'flint-plugin'
import ruby from './ruby.png'

// What is in a table is still there after a restart.
const visits = storage.table('visits', 0)

export default plugin({
  content: {
    items: [{ name: 'ruby', displayName: 'Ruby', texture: ruby, traits: { rarity: 'rare' } }],
  },
  commands: {
    ruby: {
      description: 'A ruby for whoever dares',
      async run({ player, reply }) {
        if (!player) return reply('Only for players.')
        if (!(await player.ask({ confirm: { title: 'Do you dare?' } }))) return reply('No ruby, then.')
        await sleep(40)
        server.giveItem(player, 'my-plugin:ruby')
      },
    },
  },
  onJoin(player) {
    visits[player.uuid]++
    player.sendMessage(`§eWelcome, ${player.name}! Visit number ${visits[player.uuid]}.`)
  },
  onBlockBreak: (player, pos, block) => block !== 'minecraft:gold_block',
})
```

The plugin's id, version, description and author come from `package.json`; `id`, `name` (what
players see), `needs`, `clashes`, `offers` and `asked` can stand in the object itself, see
[Plugins that go together](../README.md#plugins-that-go-together), and so can `updates`, where
[newer versions](../README.md#newer-versions-of-your-plugin) are. [How heavy it is](../README.md#how-heavy-your-plugin-is)
stands in `package.json`, as `"flint": { "impact": 4 }`.

[`examples/fortune`](examples/fortune/plugin.js) is a whole plugin: fortune cookies with a recipe,
a command, a form to fill in, settings and a database.

## How things are named and written

Names are those of [`flint.wit`](../wit/flint.wit) and of the guide, the way JavaScript writes
them: `server::send_message` is `server.sendMessage`, `on_join` is `onJoin`, `max_stack` is `maxStack`.

| In the guide | In JavaScript |
| --- | --- |
| `Item { name, max_stack, .. }`, `CustomItem::new(..).max_stack(16)` | an object: `{ name: 'ruby', texture: ruby, maxStack: 16 }`. What you leave out is what the Rust SDK starts from, and without a `displayName` the `name` is it: `ruby_ore` is called "Ruby Ore". |
| `Direction::North`, `Rarity::Epic` | a text: `'north'`, `'epic'`, `'main-hand'` (names of several words have a `-`) |
| `ItemBehaviour::Food(FoodSpec::new(2, 0.4))` | an object with one key: `{ food: { nutrition: 2, saturation: 0.4 } }`; a case without anything inside is a text: `'plain'` |
| the same, told *to* the plugin | `{ tag: 'player', val: ... }`: look at `tag`, then `val` |
| `Option<String>`: `None` | `undefined`, or left out |
| `Vec<u8>`, `include_bytes!` | a `Uint8Array`, `import ruby from './ruby.png'`, a text, or an object, which becomes JSON |
| a list of pairs, `&[("a", 1)]` | an object, `{ a: 1 }`, a `Map` or a list of pairs |
| `Result<T, Error>` | the `T`; what cannot be done throws a `ServerError` that says why, with a [`kind`](../guide/events.md#when-a-call-fails): `error.kind === 'not-loaded'`. For somebody who has left, calls that answer nothing else answer `false` and throw nothing |
| `i64`, `u64` | told to you as a `bigint` (`20n`); you may give a plain number |

- Where a player or an entity is asked for, give the object or its `id`.
- What the server does with a player or an entity, they can be asked themselves: `player.sendMessage('Hi')` is
  `server.sendMessage(player, 'Hi')`, and `mob.setHealth(5)` is `server.setHealth(mob, 5)`. Whom it is about need not be said again:
  `mob.remove()` is `server.removeEntity(mob)`, `player.runCommand('spawn')` is `server.runCommandAs(player, 'spawn')`.
  `player.playSound('block.bell.use')` and `player.spawnParticle('heart', { count: 5 })` are for them alone, where they stand or at the place
  that comes second (`player.playSound('block.chest.open', pos)`); those of a mob for everybody near. `await player.ask(form)` and `player.openMenu(menu)` are `ask` and `openMenu`, `player.clearInventory()` takes everything they have,
  and `player.targetBlock(20)?.pos` and `player.targetEntity(20)` are what they look at. What stands without brackets, such as `player.health`, is what they are like:
  whom you keep for later, or have when an `await` is over, is asked for again as soon as you look. `{ ...player }` is how they were.
- A player is one object as long as your plugin runs, and a mob as long as you keep it: `player === last`, `playing.has(player)` in a
  `Set` and `wins.get(player)` in a `Map` say what you expect, also of a player who left and came back. What you write on them,
  `player.streak = 3`, is there the next time, until the server stops (`storage` keeps things for longer). Who is gone stays as they were last.
- What is spawned is given back as a number, its `id`, and so is the `killer` or the `attacker` of an event. Those can be asked the same:
  `const boss = server.spawnEntity('zombie', at)`, `boss.addEffect('strength', '5m')`, `killer?.giveItem('diamond')`. What they are
  like is asked for each time, `boss.health`, `killer?.name`, `boss.location`, and is `undefined` once they are gone.
  A number is never the player or the mob itself: `killer === player.id`, `mobs.has(mob.id)`. A script that forgets it is told.
- Where somebody's name or UUID is asked for, the player will do: `server.setOperator(player, 4)`, `player.addScore('kills')`.
- Where an item stack is asked for, `'minecraft:diamond'` is one diamond.
- Where ticks are asked for, a time will do: `server.addEffect(player, { id: 'speed', duration: '10s' })` (or `'infinite'`),
  `server.sendTitle(player, 'Go!', '', '0.5s', '1m')`.
- What a call takes last can be named, and in any order: `server.sendTitle(player, 'Go!', { stay: '1m' })`,
  `server.spawnParticle('crit', player, { count: 50, spread: 1 })`.
- What the last value begins with can stand before the rest of it: `server.giveItem(player, 'bow', { lore: 'Old' })`,
  `server.createWorld('arena', { ground: 'empty' })`. (`ground` can be `'flat'` or a dimension whose land it is to be like, too:
  `'overworld'`.)
- What can only be one thing need not be named: `{ title: 'Shop', buttons: ['Buy', 'Sell'] }` is a form with buttons, as
  `{ buttons: { title: 'Shop', buttons: ['Buy', 'Sell'] } }` is. A button can have its picture beside it:
  `buttons: ['Bread', { text: 'Sword', picture: 'iron_sword' }]`, and with `ask` what it does: `{ text: 'Home', onClick: ({ player }) => goHome(player) }`. With no more than a title it is shorter still: `await player.ask('Sure?')`,
  `await player.ask('Where to?', ['Home', 'Spawn'])`, `player.openMenu('Shop', ['bread', 'apple'], ({ slot }) => sell(slot))`.
- Words can be as the game's `/tellraw` has them, wherever players read them: `player.sendMessage({ text: 'Hi ', color: 'gold', extra: ['there'] })`, the name
  of an item, a title, what a command answers. In a message a click can do something, too: `[yes, ' or ', no]` with
  `{ text: '[yes]', color: 'green', click: '/yes', hover: 'Off we go' }`, or with the game's own `click_event`. A list of plain texts is so many lines.
- A colour is a name of the chat's or a dye's, `'#ff8800'` or `0xff8800`: `player.fadeScreen('black', 10, 20, 10)`, `{ id: 'leather_boots', color: 'red' }`.
  In a text `§#ff8800` stands before what has it, and `gradient('Welcome', '#ff0000', '#ffff00')` goes from one to the other.
- What an item does, what a recipe takes and what lies in the land can stand beside the name:
  `{ name: 'bun', texture, food: { nutrition: 2, saturation: 0.4 } }`, `{ name: 'bun', shapeless: ['wheat', 'egg'], output: 'bun' }`.
  So can its traits, `{ name: 'bun', texture, lore: 'Still warm', rarity: 'rare' }`, and a recipe can look as in the game's files:
  `{ name: 'bun', pattern: ['WEW'], key: { W: 'wheat', E: 'egg' }, result: { id: 'bun', count: 2 } }`, `{ type: 'smelting', ingredient: 'dough', result: 'bun' }`.
- How likely an effect of a food is, or how often a sapling's tree is taken, can stand in it:
  `effects: [{ id: 'speed', duration: '10s', chance: 0.5 }]`, `trees: [{ feature: 'cherry', weight: 3 }]`. Left out, it is 1.
- One thing alone will do for a list of one, and just its name for what needs no more than that: `lore: 'Very old'`,
  `needs: 'bank'`, `enchantments: ['power', 'flame']`, `cooking: 'beef'`.
- What a plugin adds can stand under its name, as commands do: `items: { ruby: { texture: ruby } }`,
  `recipes: { bun: { shapeless: ['wheat', 'egg'], output: 'bun' } }`. A `name` in it is what players see then, as it is
  beside an `id`: `{ id: 'ruby', name: 'Big Ruby', texture: ruby }`. The plugin calls it by that name wherever it asks
  for something, `player.giveItem('ruby', 3)`, and is told its whole id: `item.id === 'gems:ruby'`.
- What has a name or a number and one thing more can be an object: `enchantments: { sharpness: 5 }`,
  `openMenu(player, { title: 'Shop', rows: 1, items: { 0: 'diamond', 8: 'bread' } })`,
  `server.setInventory(player, { 0: 'iron_sword', 39: 'iron_helmet' })`.
- [What else an item has](../guide/items.md#what-else-an-item-has) stands beside its name:
  `{ id: 'leather_boots', color: '#ff0000', unbreakable: true, customData: { door: 3 } }`.
- The game's data (an item's `components`, a mob's or a chest's) is an object when
  you say it, `components: { tool: { ... } }`, `server.spawnEntity('pig', at, { NoAI: true })`, and a text when you are told it:
  `snbt(server.entityData(mob)).Health` reads one, and `itemData(item).door` what you keep on an item.
- An entity's data can be said in [plain words](../guide/mobs.md#an-entitys-data-in-plain-words), too: `server.spawnEntity('zombie', at, { name: '§cBoss', health: 200, scale: 2, baby: false,
  equipment: { hand: 'iron_sword' } })`, or `{ block_state: 'stone' }` for a `block_display`.
- What a block drops, or a chest holds, can be just named: `drops: 'ruby'`, `drops: ['ruby', { item: 'stick', chance: 0.5 }]`.
- Where a place is asked for, any place will do: `server.block(player.location)`, `server.block([1, 64, 3])` or
  `[1, 64, 3, 'nether']`, and whoever is there: `server.spawnEntity('minecraft:pig', player)`. Without a `dimension` it is
  the overworld.
- The places you are told can be asked themselves: `player.location.distance(spawn)` is how many blocks it is to there (`Infinity` in
  another dimension), `pos.offset(0, 1, 0)` and `pos.next('up')` the block above, `location.block()` the block it is in, `pos.center()`
  its middle, `location.direction()` the way somebody looks, and `location.facing(place)` the same place, turned to look there.
- What is as usual can be left out at the end of a call: `server.sendTitle(player, 'Go!')`, `server.playSound('minecraft:block.bell.use', player)`.
  The types say what it is then.
- Where a dimension is asked for, its id will do: `{ dimension: 'mypack:moon', x: 1, y: 64, z: 3 }`. To write one down
  or to compare it, `dimensionId(player.location.dimension)` gives the id back, and so does a text it is put into, `${pos.dimension}:${pos.x}`.
- Write the names of calls out, as in `server.addBan(...)`: the plugin's file then asks for these calls only, and
  [the owner sees](../README.md#what-a-plugin-may-do) that it cannot do more. With `server[name]` it asks for all.
- A name the API does not have, or a value it cannot take, is an error in the log that says
  what is wrong, what the call takes and in which line of your file. Nothing else stops because of it. `flint-plugin build` and
  `/plugins check` name calls of `server` that there are not beforehand.

## Events

Give the object a function with the event's name. What it returns decides:

- nothing: it happens, as if the plugin were not there;
- `false`: it does not, where the event can be cancelled;
- for those that take more, what they take: `onChat: (player, text) => ({ rewrite: text.toUpperCase() })`,
  `onLogin: () => ({ deny: 'Closed today' })`, `onDamage: (player, amount) => ({ change: amount / 2 })`. The value alone will do
  where it can mean only that: `onDamage: (player, amount) => amount / 2`, `onChat: (player, text) => text.trim()`.
  A text for `onChat` that names the player is the whole line: ``onChat: (player, text) => `[VIP] ${player.name}: ${text}` ``.

If the function throws, the error is logged and the event goes on.

What has to do with one item, block or mob of yours can stand in it. It is told what the event is told, and only of that
one:

```js
import { plugin, server } from 'flint-plugin'
import wand from './wand.png'
import altar from './altar.png'

export default plugin({
  content: {
    items: {
      wand: {
        texture: wand,
        onUse(player) { server.playSound('minecraft:entity.blaze.shoot', player) },
        onHit: (player, blow) => { if (blow.target) server.setOnFire(blow.target, '3s') },
      },
    },
    blocks: { altar: { texture: altar, onUse(player, hand, item, pos) { server.sendMessage(player, 'It hums.') } } },
    mobs: { king: { madeLike: 'zombie', onDeath: () => server.broadcast('The king is dead!') } },
  },
})
```

- An item has `onUse`, `onHit`, `onEat`, `onDrink`, `onDrop`, `onPickup`, `onRelease` and `onBreak`; a block `onUse`, `onHit`,
  `onBreak` and `onPlace`; a mob `onUse`, `onSpawn` (also when the plugin spawns it), `onDamage` and `onDeath`.
- Every other event that names an item, a block or a mob can stand there by its own name (`onCraft`, `onRedstone`,
  `onTarget`), and so can what is done with the item in the hand: `onBlockBreak`, `onInteractEntity`.
- It is asked before the plugin's own function for that event, which is not asked if this one returns something.

An event cannot wait. An `async` function may do whatever it likes for as long as it likes, but what it returns
after an `await` that had to wait comes too late (the log says so): decide before the first one.

## Waiting

`async` and `await` work, and the game goes on meanwhile:

| | |
| --- | --- |
| `await sleep(20)`, `await sleep('10m')` | goes on a second later (20 ticks), or ten minutes |
| `await ask(player, form)` | asks with a [form](../guide/screens.md#menus-and-the-screen): the number of the button, `true` or `false`, or a list with what each field holds (`{ title: 'Report', fields: [{ type: 'text', label: 'Who?' }, { type: 'dropdown', label: 'Why?', options: ['Cheating', 'Spam'] }] }`; `toggle`, `slider` and `label` are the others); `undefined` when they closed it or left |
| `await shop.click()` | the next click in an [item menu](../guide/screens.md#menus-and-the-screen), which `const shop = openMenu(player, menu)` shows: its `slot` and `click`; `undefined` when it is closed. `shop.setItem(4, 'bread')` puts something else there, `shop.setItem(4, stack, { lore: 'Sold', onClick })` with more that is said of it, `shop.setTitle('Page 2')` and `shop.close()` do what they say. All of them: `for await (const { slot } of shop)`; one item's: `items: { 4: { id: 'bread', onClick: () => sell(player) } }`. `onClick: ({ player, slot, item }) => ...` beside the menu's `title` hears all others, and `onClose` the end |
| `await fetch(url, { method, headers, body })` | a [web request](../guide/data.md#web-requests), as in a browser, to the hosts the owner allows |
| `await tcp.connect(host, port)` | [calls a service](#lines-that-stay-open) that speaks a protocol of its own |
| `await findPlace(near, 'biome', 'minecraft:desert')` | the nearest [biome, structure or point of interest](../guide/players.md#records-borders-and-finding-places) |
| `await whenLoaded(from, to)` | brings the land from one corner to the other where nobody is near, so that something can be built there, also in `enable`. It [stays loaded](../guide/land.md#chunks-that-stay-loaded) until the plugin stops |
| `await job('count', input)` | has [work done on another core](#work-on-other-cores) |

After a wait the world has moved on: a player may have left, and `server.getPlayer(player.id)` is `undefined` then.
It finds players by their `uuid` and by their name as well.

`after(20, f)` and `every('10m', f)` run something later or again and again, and `cancel(task)` or `task.cancel()` ends it. A script can be no more
than that: `every('10m', () => server.broadcast('Vote for us!'))` is a whole one.
`setTimeout` and `setInterval` are there too, in milliseconds or as `'5m'`, but nothing runs between two ticks.

## Lines that stay open

[Web sockets](../guide/data.md#web-sockets) are as in a browser. Bytes come as a `Uint8Array`, and headers can be sent along:

<!-- code: function open() {} -->
```js
const socket = new WebSocket('wss://chat.example.org/room', { headers: { Authorization: 'Bearer ...' } })
socket.onopen = () => socket.send('hello')
socket.onmessage = ({ data }) => { if (typeof data === 'string') server.broadcast(data) }   // or bytes
socket.onclose = ({ code, reason }) => after(200, open)     // try again in ten seconds
```

[TCP lines](../guide/data.md#tcp-lines) are read with `await`. `line.readLine()` is the next line of text, `line.read(4)` the next
four bytes and `line.read()` whatever has come. They are `undefined` when the line is over, and `line.closed` says why:

```js
import { plugin, tcp } from 'flint-plugin'

export default plugin({
  enable() {
    tcp.listen(9000, async line => {
      line.send('who is there?\n')
      for (let words; (words = await line.readLine()) !== undefined; ) line.send(`you said ${words}\n`)
      console.log(`${line.address} hung up`)
    })
  },
  commands: {
    async players({ reply }) {
      const other = await tcp.connect('lobby.example.org', 9000, { tls: true })
      other.send('players\n')
      reply(await other.readLine())
      other.close()
    },
  },
})
```

The server's owner has to allow each host and each port. A line is hung up on when more than 4 MiB came
that the plugin did not read.

## Work on other cores

A plugin runs between two ticks, and the game waits for it. What takes longer than a moment (drawing a map, searching
the land, counting) goes into `jobs`, and `job` has it done [on another core](../guide/events.md#work-on-other-cores):

```js
export default plugin({
  jobs: {
    ores({ dimension, x, z }, { progress }) {
      const chunk = server.readChunk({ dimension, x, z })   // what a job can ask is in the guide
      // ... count what is in chunk.blocks ...
      progress('half of it')                                // if you like
      return { iron: 12, gold: 3 }
    },
  },
  commands: {
    async ores({ player, reply }) {
      const found = await job('ores', { dimension: 'overworld', x: 3, z: -2 }, part => reply(part))
      reply(`${found.iron} iron`)
    },
  },
})
```

- A job gets and gives back whatever JSON can say, or bytes (a `Uint8Array`).
- It runs in a fresh copy of the plugin, as it was built: `enable` was not called there, and nothing the plugin has
  put into its variables since is there. Give it what it has to know.
- Nothing comes later in a job: no ticks, forms or web requests. It is over when the function returns.
- If it fails or takes too long, `job` throws. `const work = job(...)`, then `work.stop()`, ends one; whoever waits for
  it gets `undefined`.

## Land of your own

`server.createWorld({ name: 'hills', ground: { own: { land: 'gentle', biomes: ['meadow', 'cherry_grove'], features: true } } })`
makes a world whose [chunks the plugin makes itself](../guide/land.md#land-you-make-yourself), with the function of that name
in `land`. (`caves: true` beside `features` has the game dig its caves through it, and `structures: true` beside `ground`
build its villages.)

```js
import { plugin, Noise } from 'flint-plugin'

let hills
export default plugin({
  land: {
    gentle(chunk) {
      hills ??= new Noise(chunk.seed, 4)
      for (const [x, z] of chunk.columns()) {
        const top = Math.floor(70 + hills.at(x / 200, z / 200) * 40)
        chunk.fill(x, z, -Infinity, top, 'stone')
        chunk.biome(x, z, top > 80 ? 1 : 0)
      }
      chunk.dress()            // grass, earth, deepslate and bedrock
    },
  },
})
```

- Copies of the plugin do this on other cores, as they do jobs: nothing the running plugin has put into its variables is
  there, and a chunk has to be the same whenever it is made.
- `chunk.set`, `fill`, `fillBox`, `contents`, `biome`, `biomeAt` and `dress` make it; `chunk.dice()`, `Noise` and `Dice`
  give the same numbers for the same seed as those of the Rust SDK.
- JavaScript takes several times as long as Rust for this (about 15 ms for a chunk of hills like these). Fill columns and boxes rather than single blocks.

## Many blocks at once

An `Area` is a box of blocks with what is in its chests: read one, change it, and put it down there or elsewhere. It is
many times as fast as block after block ([what to know](../guide/events.md#many-blocks-at-once)).

<!-- code: let elsewhere: BlockPos -->
```js
import { Area } from 'flint-plugin'

const before = Area.read(corner, otherCorner)            // up to 1,048,576 blocks
const after = before.copy()
after.replace('oak_planks', 'birch_planks')
after.set(0, 0, 0, 'lantern')                            // counted from its lowest corner
after.place(corner)                                      // how many blocks changed
before.place(corner)                                     // as if nothing had been
before.place(elsewhere, { turn: 'right' })
```

`fillWith` goes through every block with a function, which takes JavaScript 30 to 50 ms for 100,000 of them; `fill`,
`replace` and `place` are nearly as fast as Rust's.

`server.readBuilding(file)` reads a `.schem`, `.litematic`, `.nbt` or `.mcstructure` file
([buildings from other programs](../guide/land.md#buildings-from-other-programs)), and `Area.of(building.area)` is what it is built of.
A large one goes down in parts, so that nobody notices:

<!-- code: let castle: Building -->
```js
import { buildingParts, server, sleep } from 'flint-plugin'

for (const { at, what } of buildingParts(corner, castle, { turn: 'right' })) {
  server.placeBuilding(at, what, { turn: 'right' })
  await sleep(1)
}
```

## Commands

Each has its name, a `run` and, if you like, `description`, `usage`, `aliases`, `opLevel`, `permission`,
`cooldown` and `complete`. `cooldown: '1d'` is how long each player waits until they can use it again: they are told how long that
still is. It outlasts a restart, and does not begin when `run` returns `false`, says `refuse('No room')` or fails.
`op: true` is the same as `opLevel: 2`: for operators.

<!-- code: function homesOf(who: Player): string[] { return [] } function known(name: string): boolean { return true }
  function goHome(who: Player, name: string) {} -->
```js
commands: {
  home: {
    description: 'Goes home',
    usage: '/home [name]',
    complete: ({ player }) => homesOf(player),        // the SDK leaves out what does not fit
    run({ player, reply }, name = 'home') {           // the words typed, which `args` has, too
      if (!player) return reply('Only for players.')  // the console, a command block
      if (!known(name)) return false                  // shows how it is used
      goHome(player, name)
    },
  },
}
```

With `args` (below), each part can say what could stand there by itself: `args: { name: { type: 'text', complete: ({ player }) => homesOf(player) } }`.

`reply` answers whoever ran it, also after an `await`. A text that `run` returns is an answer as well: `ping: () => 'pong'`
(a list of texts are its lines), and a command that always says the same can be just that: `rules: '§eBe nice.'`.
`refuse('Not enough coins')` beside `reply` says it in red, and the command has failed.

A command that is only for players can be given the player instead of the call: `heal(player) { player.setHealth(20) }`, with what
was typed behind it, `give(player, item)`. The name says it: it has to be `player`. All others are told then that only players can run it.

With `forms` a command says how it is written. Both editions then show and complete its parts, only what fits
gets to `run`, and what was typed comes behind the call, worked out: `to` is a player here, `amount` a number.

```js
commands: {
  pay: {
    forms: '<to:player> <amount:1..1000> [reason...]',
    run({ player, reply }, to, amount, reason = 'no reason') {
      server.sendMessage(to, `${player.name} gave you ${amount} coins: ${reason}`)
      reply(`${to.name} has your ${amount} coins`)
    },
  },
}
```

What stands in `[ ]` may be left out, and words without any brackets are typed as they are. Behind the colon stands one of [the
kinds of parts](../guide/texts.md#commands-with-parts) (`player`, `players`, `whole`, `number`, `time`, `item`, `block`,
`position`, `yes-no`...), the least and the most (`1..64`), or words to choose from (`<mode:on|off>`). A name alone is a word, or
one of a kind that is called so (`<player>`), and `<reason...>`, `<reason:text>` or `<reason>` at the end is the rest of the line. The same by names:
`args: { to: 'player', amount: '1..1000', reason: 'text?' }`, where a `?` says what may be left out and a text at the end takes all that is
typed there. A `duration` is typed as `30s`, `10m`, `1h30m` or `7d`, and is in ticks here: `Date.now() + duration * 50` is when it is over. (A `<time>`
with nothing behind it is one, too; `<when:time>` is the game's, whose `d` is a day of the game, 20 minutes.) In more words it is `args: { amount: { type: 'whole', min: 1, max: 1000, default: 1 } }`. What was typed has these names in the call
as well: `run({ player, to, amount })`.

Shorter still, all of that is the command's name: `'trust <friend:player>': (player, friend) => { ... }`, `'home set [name]': ...`.

Several ways to write it are a list. Each can be a list of parts, too, and `given` has them all by name:

```js
commands: {
  gems: {
    description: 'Hands out gems',
    opLevel: 2,
    forms: [
      'give <to:players> [count:1..64]',        // /gems give @a, /gems give Steve 5
      ['warp', { place: { name: 'places' } }],  // completed from a list of yours
    ],
    run({ given: { to, count = 1, place }, reply, refuse }) {
      if (place) return refuse(`There is no ${place}`)       // in red, and the command has failed
      for (const player of to) server.giveItem(player, { id: 'gems:ruby', count })
      reply(`${to.length} players have ${count} gems`)
    },
  },
}
server.setCommandNames('places', ['mine', 'shop'])   // in enable, and whenever there are others
```

A command whose words do different things has a function for each, beside `run` or without one:

<!-- code: const arenas = new Map<string, any>() -->
```js
commands: {
  arena: {
    description: 'Goes to arenas',
    run: () => `There are ${arenas.size}`,                    // /arena
    go: ({ player }, name = 'main') => { server.teleport(player, arenas.get(name)) },   // /arena go, /arena go desert
    set: {                                                    // /arena set desert
      opLevel: 2,
      forms: '<name:text>',
      run({ player }, name) { arenas.set(name, player.location) },
    },
  },
}
```

Each is a command of its own, with all that one can have, and words behind it again. `args` begins after its words. Who may not
use the whole command gets to none of them, and `opLevel` and `permission` of one say who may use that one.

## People and floating texts

A shopkeeper and a sign in the air need no more than to be said. They are there as long as the plugin runs:

```js
import { plugin } from 'flint-plugin'

let best = ['Steve 12', 'Alex 9']

export default plugin({
  name: 'Market',
  version: '1.0.0',
  npcs: {
    keeper: {
      at: { x: 10, y: 64, z: 3, yaw: 90 }, // or [10, 64, 3], or [10, 64, 3, 'nether']
      name: '§6Otto',
      skin: 'Notch',
      watches: 8, // looks at the nearest player in 8 blocks
      holds: 'diamond_sword',
      onClick(player, npc) {
        npc.swingArm()
        player.sendMessage('Welcome!')
      },
    },
  },
  holograms: {
    welcome: { at: [0, 66, 0], text: ['§6Welcome', 'to my server'] },
    best: { at: [5, 66, 0], text: () => ['§eBest players', ...best], every: '10s' }, // asked again and again
  },
})
```

- Whole numbers for `x` and `z` are the middle of that block.
- A person can have all that [`Npc`](../guide/mobs.md#people-who-are-no-players) has, `equipment: { head: 'golden_helmet' }`, and
  `onHit` and `onSpawn` beside `onClick`. A text can have all that is said of a `text_display`: `scale: 2`, `see_through: true`,
  `background: 0`.
- The world does not keep them. If somebody does away with one, or its chunk goes and comes back, the plugin puts it there
  again within a few seconds. So none stands there twice, and none is left behind when the plugin is gone.
- For those whose places are found out only while the plugin runs, there are `server.spawnNpc` and
  `server.spawnEntity('text_display', at, { text: 'Hi', billboard: 'center' })`.

## Settings for the server's owner

What an owner can set stands under `settings`. Flint writes `plugins/<id>/config.toml` with it, checks what is put there, and
shows operators forms for it in the game ([the guide](../guide/server.md#settings-for-the-servers-owner) has the rest):

```js
import { plugin, server, settings } from 'flint-plugin'

export default plugin({
  settings: {
    welcome: { toggle: true, about: 'Greet players who join.' },
    'homes.most': { whole: 3, least: 1, most: 20, about: 'How many homes a player may have.' },
    'homes.wait': { time: '3s', about: 'How long to stand still before going home.' },
    greeting: 'Welcome!',       // short for { text: 'Welcome!' }, as `true`, `5`, `0.5` and `['a', 'b']` are for theirs
  },
  onJoin(player) {
    if (settings.welcome) server.sendMessage(player, `${settings.greeting} You may have ${settings['homes.most']} homes.`)
  },
  onSettingsChange(names) {},   // only if something has to be done about it
})
```

| | What it is as `settings.name` |
| --- | --- |
| `{ toggle: true }` | true or false |
| `{ whole: 3 }`, `{ number: 1.5 }`, with `least` and `most` | a number |
| `{ text: 'Hello' }`, `{ secret: true }` (a password or a token, which nobody is shown) | a text |
| `{ choice: ['easy', 'hard'] }` | one of them; the first, unless `initial` says another |
| `{ time: '30s' }`, also `'1h 30m'` | ticks, for `sleep` and `after` |
| `{ texts: ['give @s diamond'] }` | a list |
| `{ numbers: { 'minecraft:dirt': 0.5 } }`, `{ words: { lobby: 'play.example.org' } }` | an object: `settings.prices['minecraft:dirt']` |
| `{ x: 0, y: 70, z: 0 }`, or any other names that all have a number, or all a text | the same, for `server.teleport(player, settings.lobby)` |

`settings.welcome = false` changes one, in the owner's file, too. One that you call `kitWait` is `kit-wait` in that file.

## Words in texts

An owner writes `Hello {player}, you have {bank.balance|no} coins` in your plugin's settings, and
whoever knows it, the game or another plugin, fills it in ([the guide](../guide/texts.md#words-that-stand-for-something)
has the rules). Words of your own stand under `words`, by what comes behind the plugin's id and a dot:

<!-- code: function coins(who: Player): number { return 0 } function richest(place: number): string { return '' } -->
```js
import { fillIn, plugin, server } from 'flint-plugin'

export default plugin({
  id: 'bank',
  words: {
    // {bank.balance}, in any plugin's texts
    balance: { description: 'how many coins they have', say: player => player && coins(player) },
    // {bank.richest:3}: `place` is '3'
    richest: (player, place) => richest(Number(place || 1)),
  },
  onJoin(player) {
    server.sendMessage(player, fillIn('Hello {player}, you have {bank.balance} coins', player))
  },
})
```

## Keeping things

A table keeps itself: what you change in it is still there after a restart, and nothing has to be loaded or saved.

```js
const coins = storage.table('coins', 0)
const homes = storage.table('homes', {})

export default plugin({
  commands: {
    sethome: {
      args: '[name]',
      run({ player, name = 'home' }) {
        homes[player.uuid][name] = player.location
        coins[player.uuid] -= 5
      },
    },
    home: {
      args: '[name]',
      run({ player, name = 'home' }) {
        const mine = homes[player.uuid]
        if (!mine[name]) return `You have ${Object.keys(mine).join(', ') || 'no homes'}`
        player.teleport(mine[name])
      },
    },
  },
})
```

It is used like any object (`delete homes[uuid]`, `uuid in homes`, `Object.entries(homes)`), and its rows go by any name you like. For
players take `player.uuid`: names change. What stands behind the table's own name is what a row is that is not there yet: `0`,
`{ coins: 0, friends: [] }`, or a function that makes it of its key; without it that is `undefined`. What you can put in:
numbers, texts, `true` and `false`, lists, objects, places and items. An object that you still have is the one in the table,
as with any object: after `homes[uuid] = mine`, `mine.cave = player.location` is kept as well.

A single thing is kept by its name, `storage.round = (storage.round ?? 0) + 1`, and what is changed in it is kept as in a table:
`storage.wins ??= {}`, and then `storage.wins[player.uuid] = 1`. That can stand at the top of the file as well,
`const wins = (storage.wins ??= {})`. (A script can look at all that it kept there, and set up its database. The file of a plugin that is
built is read as it is built, where nobody knows yet what was kept: what looks at it belongs in `enable`. `db.run` and `db.batch` can stand
at its top, too: they are done each time it starts.) `storage: { wins: {} }`
beside the plugin's name says once for all what is there to begin with. There are `storage.get(name, otherwise)`,
`storage.set(name, value)`, `has`, `delete` and `keys(beginning)` as well; `get` gives a copy, which has to be set again to be kept, once you changed it. All of it
together can be 8 MiB. For more, and to look for things, there is the [database](../guide/data.md#a-database):

<!-- code: function reply(line: string) {} -->
```js
db.batch('CREATE TABLE IF NOT EXISTS homes (owner TEXT, name TEXT, x REAL, y REAL, z REAL, PRIMARY KEY (owner, name))')
db.run('INSERT OR REPLACE INTO homes VALUES (?, ?, ?, ?, ?)', player.uuid, 'home', at.x, at.y, at.z)
for (const { name, x } of db.all('SELECT * FROM homes WHERE owner = ?', player.uuid)) reply(`${name}: ${x}`)
const home = db.get('SELECT * FROM homes WHERE owner = ? AND name = ?', player.uuid, 'home')   // or undefined
```

The values can be one list as well (`[player.uuid, 'home']`), or have names: `WHERE owner = :owner`, `{ owner: player.uuid }`.

What the game counts itself needs no keeping: `player.statistic('deaths')`, `player.statistic('mined')` for all blocks, and
`server.topStatistic(10, 'play_time')` for a list of who has the most, online or not (`name`, `uuid`, `value`; a time is in ticks).

## What the plugin adds

`content` holds lists, by the names of [`Content`](../guide/items.md#items-of-your-own): `items`, `blocks`, `recipes`,
`loot`, `sounds`, `mobs`, `land`, `worldFiles` and so on. `tags` is there for ease:
`tags: { block: { logs: ['ruby_log'] } }`. [Short names](../guide/items.md#items-of-your-own) will do.

All that is to be said of a thing can stand beside its name, and need not be in the part of it where the server looks for it:

```js
import { plugin } from 'flint-plugin'
import ruby from './ruby.png'
import crate from './crate.png'
import crateTop from './crate_top.png'

export default plugin({
  content: {
    items: {
      ruby,
      ruby_sword: { texture: ruby, attackDamage: 8, durability: 900, lore: 'Very sharp' },
      ruby_pickaxe: { texture: ruby, tool: 'pickaxe', tier: 'diamond', durability: 1800 },
      ruby_helmet: { texture: ruby, armor: 3 },
      pie: { texture: ruby, nutrition: 8, eatTicks: '1s' },
    },
    blocks: { crate: { textures: { top: crateTop, side: crate }, hardness: 2, inventory: 27, drops: { item: 'ruby', count: [1, 3] } } },
    mobs: { knight: { madeLike: 'zombie', health: 100, damage: 12, equipment: { hand: 'iron_sword' } } },
    loot: { 'chests/simple_dungeon': [{ item: 'ruby', chance: 0.1, count: [1, 2] }] },
    recipes: { ruby_sword: { shape: ['R', 'R', 'S'], ingredients: { R: 'ruby', S: 'stick' }, output: 'ruby_sword' } },
  },
})
```

Whatever of it cannot be meant is told all at once when the plugin is read, with what is meant most likely.

Pictures, sounds, texts and JSON files can be imported (`.png`, `.ogg`, `.nbt`, `.bin` as bytes; `.txt`, `.sql`, `.html`,
`.css`, `.svg`, `.mcfunction` as text; `.json` as what it holds).

**Your file runs once, when the plugin is built**, up to the point where it exports the plugin, and what it
made is kept in the `.wasm`: big tables and pictures cost the server no time at the start. The server
is not there yet then: ask it things from `enable` on. `content` is put together at that time too.

## TypeScript and editors

Editors know every call, event and field, with their descriptions: `flint-plugin.d.ts` is made
from `flint.wit` with `npm install`. In JavaScript wrap the object in `plugin({ ... })`, as above. For TypeScript name the
file `plugin.ts` (and in `package.json`, if `main` is there); types are left out of what is built, so run
`npx tsc --noEmit` to have them checked. (For scripts that is `npx tsc -p jsconfig.json` in the plugins folder.)

Packages from npm work as long as they need neither Node.js nor a browser.

## What it costs

JavaScript is interpreted here, so it is a good deal slower than Rust. On the machine this was
written on, a call such as `server.block` takes about 10 microseconds and a loop of a million
steps some 80 milliseconds. That is plenty for commands, menus, shops, claims and most games. For work on
every block of a chunk, use the calls that do many at once (`Area`, `server.fillBlocks`, `server.readChunk`), or Rust.

A plugin in JavaScript cannot read and write files in its folder: use `settings`, `storage` or the database.
