import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { build } from '../lib/build.mjs'
import { root, run } from './run.mjs'

const player = { id: 7, name: 'Steve', uuid: 'u', opLevel: 0, location: { dimension: { tag: 'nether' }, x: 1.5, y: 64, z: -0.5, yaw: 90, pitch: 0 } }
const plain = value => JSON.parse(JSON.stringify(value))

test('what is left out is filled in', async () => {
  const { plugin } = await run(`export default {
    content: {
      items: [{ name: 'ruby', displayName: 'Ruby', texture: new Uint8Array([1]), behaviour: { food: { nutrition: 2, saturation: 1 } }, traits: { burns: 100 } }],
      recipes: [{ name: 'ruby', input: { shaped: { pattern: ['##'], key: { '#': 'minecraft:stone' } } }, output: 'test:ruby' }],
      worldFiles: [{ path: 'a.json', contents: { a: [1] } }],
      tags: [{ kind: 'item', tag: '#minecraft:planks', members: ['a'] }, { kind: 'item', tag: 'planks', members: ['b'] }],
    },
    needs: [{ id: 'bank' }],
    updates: 'github:someone/test',
  }`)
  assert.deepEqual(plain(plugin.info()), { id: 'test', name: 'test', version: '1.0.0', description: '', authors: [], needs: [{ id: 'bank', versions: '*', optional: false }], clashes: [], offers: [], asked: 'normally', updates: 'github:someone/test', settings: [] })
  const { items, recipes, worldFiles, blocks } = plugin.content()
  assert.deepEqual([items[0].maxStack, items[0].glint, items[0].enchanting, blocks], [64, false, undefined, []])
  assert.deepEqual(items[0].behaviour, { tag: 'food', val: { nutrition: 2, saturation: 1, eatTicks: 32, alwaysEdible: false, drink: false, effects: [] } })
  assert.deepEqual(items[0].traits, { description: [], rarity: 'common', burns: 100, composts: 0, leaves: { tag: 'nothing' }, leavesEaten: undefined, fireproof: false })
  assert.deepEqual(recipes[0], { name: 'ruby', input: { tag: 'shaped', val: { pattern: ['##'], key: [['#', 'minecraft:stone']] } }, output: 'test:ruby', count: 1 })
  const short = await run(`export default {
    content: {
      items: [{ name: 'ruby_soup', texture: 'x', traits: { leaves: 'bowl', description: 'Hot' } }],
      blocks: [
        { name: 'a', texture: 'x', drops: 'ruby' },
        { name: 'b', displayName: 'Bee', texture: 'x', drops: ['ruby', { item: 'stick', chance: 0.5 }] },
        { name: 'c', texture: 'x', drops: { item: 'ruby', max: 2 } },
        { name: 'd', texture: 'x', drops: 'nothing' },
        { name: 'e', texture: 'x', drops: { items: ['ruby'] } },
      ],
      loot: [{ table: 'chests/a', edits: [{ addPool: { entries: 'ruby' } }] }],
      enchantments: { name: 'zap', fits: 'bow', excludes: ['power'] },
    },
  }`)
  const made = short.plugin.content()
  const ruby = { item: 'ruby', min: 1, max: 1 }
  assert.deepEqual([made.items[0].displayName, made.items[0].traits.leaves], ['Ruby Soup', { tag: 'item', val: 'bowl' }])
  assert.deepEqual([made.items[0].traits.description, made.enchantments[0].fits], [['Hot'], ['bow']])
  assert.deepEqual(plain(made.blocks.map(b => [b.displayName, b.drops])), [
    ['A', { tag: 'items', val: ruby }],
    ['Bee', { tag: 'several', val: [ruby, { ...ruby, item: 'stick', chance: 0.5 }] }],
    ['C', { tag: 'items', val: { ...ruby, max: 2 } }],
    ['D', { tag: 'nothing' }],
    ['E', { tag: 'several', val: [ruby] }],
  ])
  const { displayName, maxLevel, found, weight } = made.enchantments[0]
  assert.deepEqual([displayName, maxLevel, found, weight], ['Zap', 1, { table: true, loot: true, trades: true, gear: true }, 5])
  assert.deepEqual(made.loot[0].edits[0].val.entries, [{ item: 'ruby', weight: 1, minCount: 1, maxCount: 1 }])
  // Under their names, as commands are, and with an id beside the name that players see.
  const under = await run(`export default { content: {
    items: { ruby: { texture: 'x', lore: 'Red', rarity: 'rare', traits: { burns: 5 } }, wand: { name: 'Fire Wand', texture: 'x', food: { nutrition: 1, saturation: 1 } } },
    blocks: [{ id: 'ruby_ore', name: 'Ore', texture: 'x' }, { id: 'b', texture: 'x' }],
    recipes: { ruby: { shapeless: ['a'], output: 'ruby' } },
    enchantments: { name: 'zap', fits: 'bow' },
  } }`)
  const named = under.plugin.content()
  assert.deepEqual([...named.items, ...named.blocks].map(one => [one.name, one.displayName]), [['ruby', 'Ruby'], ['wand', 'Fire Wand'], ['ruby_ore', 'Ore'], ['b', 'B']])
  assert.deepEqual([named.items[0].traits.description, named.items[0].traits.rarity, named.items[0].traits.burns], [['Red'], 'rare', 5])
  assert.deepEqual([named.items[1].behaviour.tag, named.recipes[0].name, named.enchantments[0].name], ['food', 'ruby', 'zap'])
  const logged = await run("import { server } from 'flint-plugin'\nexport default { enable() { server.log('Players:', 5, { a: [1] }); server.log('Warning', 'x'); server.log('warn'); server.log('error', new Error('no').message, 2) } }")
  logged.plugin.enable()
  assert.deepEqual(plain(logged.take()), [['log', 'info', 'Players: 5 {"a":[1]}'], ['log', 'warn', 'x'], ['log', 'info', 'warn'], ['log', 'error', 'no 2']])
  const grounds = await run(`import { server } from 'flint-plugin'
  export default { enable() { for (const ground of ['flat', 'void', 'normal', 'minecraft:the_nether', 'empty', { like: 'the_end' }]) server.createWorld('a', { ground }) } }`)
  grounds.plugin.enable()
  assert.deepEqual(plain(grounds.take()).map(([, world]) => world.ground), [
    { tag: 'flat', val: [{ block: 'bedrock', height: 1 }, { block: 'dirt', height: 2 }, { block: 'grass_block', height: 1 }] }, { tag: 'empty' },
    { tag: 'like', val: { tag: 'overworld' } }, { tag: 'like', val: { tag: 'nether' } }, { tag: 'empty' }, { tag: 'like', val: { tag: 'the-end' } },
  ])
  // Players and entities are asked themselves, wherever they come from. They stay records of what they are.
  const asked = await run(`import { server } from 'flint-plugin'
  export default {
    enable() {},
    onJoin(player) {
      player.sendMessage('hi')
      player.teleport({ x: 1, y: 2, z: 3 })
      player.runCommand('spawn')
      const [other] = server.onlinePlayers()
      other.kick('bye')
      player.playSound('a')
      player.playSound('b', 2)
      player.playSound('c', { pitch: 2 })
      player.spawnParticle('d', 5, { x: 1, y: 0, z: 1 })
      player.playSound('e', { ...player.location, x: 9 }, 3)
      player.playSound([8, 0, 0], 'f')
      player.spawnParticle('g', { id: 5, location: { ...player.location, x: 7 } }, { count: 4 })
      player.playSoundAs('music', 'h', { x: 6, y: 0, z: 0 })
      player.sendMessage(['name', 'kick'].map(key => key in { ...player }) + ' ' + JSON.stringify(player).includes('sendMessage'))
    },
    onEntityDeath(mob, cause, attacker) { mob.remove(); mob.removeEntity(); server.killer(mob)?.setName('x'); mob.playSound('a', 2) },
    commands: { hp: ({ player }) => player.setHealth(player.maxHealth) },
  }`, { onlinePlayers: () => [{ ...player, id: 9, uuid: 'n' }], getEntity: () => undefined })
  asked.plugin.enable()
  asked.take()
  asked.plugin.events.onJoin({ ...player })
  const all = plain(asked.take()).filter(([name]) => name !== 'getPlayer')
  const [calls, heard] = [false, true].map(is => all.filter(([name]) => /^(play|spawn)/.test(name) === is))
  assert.deepEqual(heard.map(([, what, at, ...rest]) => [what, at.x, ...rest]), [['a', 1.5, 1, 1, [7]], ['b', 1.5, 2, 1, [7]], ['c', 1.5, 1, 2, [7]], ['d', 1.5, 5, { x: 1, y: 0, z: 1 }, 0, [7]],
    ['e', 9, 3, 1, [7]], ['f', 8, 1, 1, [7]], ['g', 7, 4, { x: 0, y: 0, z: 0 }, 0, [7]], ['music', undefined, { x: 6, y: 0, z: 0, yaw: 0, pitch: 0, dimension: { tag: 'overworld' } }, 1, 1, [7]]])
  assert.deepEqual(calls.map(([name, id]) => [name, id]), [['sendMessage', 7], ['teleport', 7], ['runCommandAs', 7], ['onlinePlayers', undefined], ['kick', 9], ['sendMessage', 7]])
  assert.deepEqual([calls[1][2].y, calls[2][2], calls[4][2], calls[5][2]], [2, 'spawn', 'bye', 'true,false false'])
  asked.plugin.events.onEntityDeath({ id: 4, uuid: 'm', kind: 'minecraft:pig', location: player.location }, undefined)
  assert.deepEqual(plain(asked.take().filter(([name]) => name !== 'getEntity')), [['removeEntity', 4], ['removeEntity', 4], ['killer', 4], ['playSound', 'a', player.location, 2, 1, null]])
  const said = command => (asked.plugin.events.onCommand({ tag: 'player', val: { ...player, maxHealth: 20 } }, command, []), plain(asked.take()).map(call => call.join(' '))[0])
  assert.equal(said('hp'), 'setHealth 7 20')
  // Whoever has only the id of somebody asks the same.
  const ids = await run(`import { server } from 'flint-plugin'
  export default {
    onEntityDeath(entity, killer) {
      const boss = server.spawnEntity('zombie', [1, 2, 3])
      boss.addEffect('speed', '10s')
      boss.remove()
      boss.playSound('block.bell.use')
      killer?.giveItem('bread')
      killer?.playSound('block.bell.use')
      killer?.addScore('kills', 1)
      killer?.clearInventory()
      server.sendMessage(killer, typeof boss)
      server.sendMessage(killer, [boss.id, boss.health, boss.kind, boss.location.x, killer.name, killer.edition, String((99).health), JSON.stringify({ boss })].join())
      server.explode(boss.location, 4)
      try { boss.health = 5 } catch (why) { server.sendMessage(killer, why.message) }
      ;(99).playSound('x')
    },
  }`, { spawnEntity: () => 12, getPlayer: id => (id === 7 ? { ...player, edition: 'java' } : undefined), getEntity: id => (id === 12 ? { id, uuid: 'z', kind: 'minecraft:zombie', location: { ...player.location, x: 5 } } : undefined) })
  ids.plugin.enable()
  ids.take()
  ids.plugin.events.onEntityDeath({ id: 3 }, 7)
  const every = plain(ids.take()).filter(([call]) => !/^get|^spawn/.test(call))
  const known = every.splice(every.findLastIndex(([call]) => call === 'sendMessage') - 2, 3)
  assert.deepEqual([known[0][2], known[1][1].x, known[2][2]], ['12,,minecraft:zombie,5,Steve,java,undefined,{"boss":12}', 5, 'health is only what the server said, and to set it changes nothing in the game: setHealth(...) does'])
  const sounds = every
  assert.deepEqual(sounds.map(([call, who, at]) => [call, call === 'playSound' ? at.x : who]), [['addEffect', 12], ['removeEntity', 12], ['playSound', 5], ['giveItem', 7], ['playSound', 1.5], ['addScore', 'Steve'], ['setInventory', 7], ['sendMessage', 7], ['log', 'error']])
  assert.deepEqual([sounds[2].at(-1), sounds[4].at(-1), sounds[7][2]], [null, [7], 'number'])
  assert.match(sounds.at(-1)[2], /playSound: nobody has the id 99 \(any more\)/)
  // What the SDK does for a player, without an import too. A command is given its call, and not the player.
  const asks = await run(`export default {
    enable() {},
    async onJoin(player) {
      player.clearInventory()
      player.openMenu({ title: 'Shop', items: ['bread'] })
      if ((await player.ask({ title: 'Go?', buttons: ['Yes'] })) === 0) player.kick('gone')
    },
    commands: { heal(call) { call.setHealth(20) }, who(call) { call.name = 'x'; return call.name + call.location } },
  }`, { showForm: () => 1, showMenu: () => 1 })
  asks.plugin.enable()
  asks.take()
  asks.plugin.events.onJoin({ ...player })
  assert.deepEqual(plain(asks.take()).map(([name, id]) => [name, id]), [['setInventory', 7], ['showMenu', 7], ['showForm', 7]])
  asks.plugin.events.onFormResponse({ ...player }, 1, { tag: 'button', val: 0 })
  await new Promise(resolve => setTimeout(resolve))
  assert.deepEqual(plain(asks.take()), [['kick', 7, 'gone']])
  for (const [command, name] of [['heal', 'setHealth'], ['who', 'location']]) {
    asks.plugin.events.onCommand({ tag: 'player', val: { ...player } }, command, [])
    assert.match(plain(asks.take())[0].join(), new RegExp(`a command is given its call first, which has no ${name}: .* that has player.${name}`))
  }
  // Said to be the player, it is given the player, and nobody else can run it.
  const theirs = await run(`export default {
    enable() {},
    commands: {
      heal(player) { player.setHealth(20) },
      a: (player, args) => player.name + args.length,
      b: { forms: '<what> [count:1..64]', run: async (player, what, count = 1) => [player.uuid, what, count].join() },
      c: { run: player => player.name, complete: (player, args) => [player.name, ...args] },
      async d(sender, args) { return sender.sendMessage(sender.isPlayer + args.join('+')) },
      e: { run({ player }, first) { return first }, f: function (player) { return player.name } },
    },
  }`)
  theirs.plugin.enable()
  theirs.take()
  const runs = async (command, args = [], sender = { tag: 'player', val: { ...player } }) => {
    theirs.plugin.events.onCommand(sender, command, args)
    await new Promise(resolve => setTimeout(resolve))
    return plain(theirs.take()).filter(([call]) => call !== 'commandValues').map(([, ...args]) => args.join())
  }
  assert.deepEqual([await runs('heal'), await runs('a', ['x', 'y']), await runs('c'), await runs('d', ['x', 'y']), await runs('e', ['x', 'y']), await runs('e', ['f'])], [['7,20'], ['Steve2'], ['Steve'], ['truex+y'], ['x'], ['Steve']])
  for (const command of ['heal', 'a', 'c']) assert.deepEqual(await runs(command, [], { tag: 'console' }), ['A player is required to run this command here'])
  assert.deepEqual(await runs('d', ['x'], { tag: 'console' }), ['falsex'])
  assert.deepEqual([{ tag: 'player', val: { ...player } }, { tag: 'console' }].map(sender => theirs.plugin.events.onComplete(sender, 'c', ['s'])), [['Steve', 's'], []])
  // A command written as it is typed.
  const spelled = await run(`export default {
    enable() {},
    commands: {
      home(player) { return 'home' },
      'home set <name>': (player, name) => 'set ' + name,
      '/home delete': () => 'deleted',
      'trust <friend:player> [days:1..9]': { description: 'May build here', run: (player, friend, days = 1) => friend.name + days },
      clan: { 'invite <who>': (call, who) => who, list: () => 'nobody' },
    },
  }`)
  spelled.plugin.enable()
  assert.deepEqual(plain(spelled.take()).filter(([call]) => call === 'registerCommand').map(([, { name, description, forms }]) => [name, description, forms.map(form => form.map(part => part.name).join(' '))]), [
    ['home', '', ['', 'args', 'set name', 'delete', 'delete args']],
    ['trust', 'May build here', ['friend', 'friend days']],
    ['clan', '', ['', 'invite who', 'list', 'list args']],
  ])
  spelled.plugin.events.onCommand({ tag: 'player', val: { ...player } }, 'home', ['delete'])
  assert.deepEqual(plain(spelled.take()), [['reply', 'deleted']])
  await assert.rejects(run("export default { enable() {}, commands: { 'tp <who>': () => {}, 'tp <x> <y>': () => {} } }"), /commands.tp is there twice: several ways to write a command are a list/)
  // What players wear is in their slots, somebody is known by name or UUID, and a number and a text answer as well.
  const wears = await run(`import { server } from 'flint-plugin'
  export default {
    enable() {},
    onJoin(player) {
      player.setEquipment({ helmet: 'iron_helmet', hand: 'bow' })
      player.setEquipment('off-hand', null)
      console.log(player.equipment())
      player.addScore('kills')
      player.setOperator(4)
      server.setValue(player, 'coins', '5')
      server.addBan('Eve')
    },
    onDamage: (player, amount) => amount / 2,
    onChat: (player, message) => (message === 'x' ? 'cancel' : message.toLowerCase()),
    onLogin: () => 'Closed today',
    onSignChange: (player, pos, front) => (front ? ['a'] : 'b'),
  }`, { heldSlot: () => 3, inventory: () => Array.from({ length: 41 }, (_, i) => i) })
  wears.plugin.enable()
  wears.take()
  wears.plugin.events.onJoin({ ...player, edition: 'java' })
  assert.deepEqual(plain(wears.take()).filter(([name]) => !/^(heldSlot|inventory)$/.test(name)).map(([name, who, what, item]) => [name, who, what, item?.id ?? item]), [
    ['setSlot', 7, 39, 'iron_helmet'], ['setSlot', 7, 3, 'bow'], ['setSlot', 7, 40, null], ['log', 'info', '[3,40,36,37,38,39]', undefined],
    ['addScore', player.name, 'kills', 1], ['setOperator', player.uuid, 4, undefined], ['setValue', player.uuid, 'coins', '5'], ['addBan', 'Eve', null, null],
  ])
  const { onDamage, onChat, onLogin, onSignChange } = wears.plugin.events
  assert.deepEqual(plain([onDamage(player, 4, 'fall'), onChat(player, 'HI'), onChat(player, 'x'), onLogin('Steve', 'u', 'java'), onSignChange(player, [0, 0, 0], true, []), onSignChange(player, [0, 0, 0], false, [])]), [
    { tag: 'change', val: 2 }, { tag: 'rewrite', val: 'hi' }, { tag: 'cancel' }, { tag: 'deny', val: 'Closed today' }, { tag: 'rewrite', val: ['a'] }, { tag: 'rewrite', val: ['b'] },
  ])
  // All that a mob wears at once, and events where nobody calls them.
  const dressed = await run(`import { server } from 'flint-plugin'
  export default { enable() { server.setEquipment(5, { helmet: 'iron_helmet', hand: 'bow' }, 0); server.setEquipment(5, 'boots', null) }, onJoin(player) { server.spawnNpc(player, { name: 'Bob', onClick() {} }) } }`)
  dressed.plugin.enable()
  assert.deepEqual(plain(dressed.take()).map(([, id, slot, item, chance]) => [id, slot, item?.id, chance]), [[5, 'head', 'iron_helmet', 0], [5, 'main-hand', 'bow', 0], [5, 'feet', undefined, null]])
  dressed.plugin.events.onJoin(player)
  assert.match(plain(dressed.take())[0][2], /npc has a function "onClick", and nobody calls it there: .* such as onInteractEntity\(player, entity, hand\)/)
  // What they hear of themselves.
  const alive = await run(`import { server } from 'flint-plugin'
  export default {
    content: {
      items: { wand: { texture: 'x', onUse(player, hand, item) { server.log('wand ' + item.id + this.mark); return false }, onHit: player => server.log('hit'), onBlockBreak: () => false } },
      blocks: [{ name: 'ore', texture: 'x', onBreak: async (player, pos, block) => { server.log(block) }, onUse: () => 'cancel' }],
      mobs: { king: { madeLike: 'zombie', onDeath: (entity, killer) => { server.log('dead by ' + killer) }, onSpawn(mob) { server.log('here ' + mob.id + this.mark) } } },
    },
    mark: '!',
    onInteract: () => server.log('all'),
    onQuit() { server.log('is ' + server.spawnEntity('king', [1, 2, 3])); server.spawnEntity('pig', [1, 2, 3]) },
  }`, { block: () => 'test:ore[lit=true]', spawnEntity: kind => (kind === 'pig' ? 4 : 3), getEntity: id => ({ id, kind: id === 3 ? 'test:king' : 'minecraft:pig' }) })
  const [ask, told] = [alive.plugin.events, () => plain(alive.take()).map(([call, ...more]) => (call === 'log' ? more[1] : call))]
  const holder = { ...player, heldItem: { id: 'test:wand' } }
  alive.plugin.enable()
  assert.deepEqual([ask.onInteract(player, 'main-hand', { id: 'test:wand' }, undefined), told()], ['cancel', ['wand test:wand!']])
  assert.deepEqual([ask.onQuit(player), told()], ['heard', ['spawnEntity', 'getEntity', 'here 3!', 'is 3', 'spawnEntity', 'getEntity']])
  assert.deepEqual([ask.onEntitySpawn({ id: 5, kind: 'test:king' }), told()], ['allow', ['here 5!']])
  assert.deepEqual([ask.onInteract(player, 'main-hand', undefined, undefined), told()], ['allow', ['all']])
  assert.deepEqual([ask.onInteract(player, 'main-hand', undefined, { x: 1, y: 2, z: 3 }), ask.onInteract(player, 'off-hand', undefined, { x: 1, y: 2, z: 3 })], ['cancel', 'allow'])
  told()
  assert.deepEqual([ask.onBlow(holder, {}), ask.onBlow(player, {}), told()], ['heard', 'heard', ['hit']])
  assert.deepEqual([ask.onBlockBreak(holder, {}, 'stone'), ask.onBlockBreak(player, {}, 'test:ore'), ask.onBlockBreak(player, {}, 'test:ore2'), told()], ['cancel', 'allow', 'allow', ['test:ore']])
  assert.deepEqual([ask.onEntityDeath({ kind: 'test:king' }, 5), ask.onEntityDeath({ kind: 'minecraft:zombie' }, 5), told()], ['heard', 'heard', ['dead by 5']])
  await assert.rejects(run("export default { content: { blocks: { a: { texture: 'x', onJoin() {} } } } }"), /content.blocks: there is no onJoin of a: a block can have onUse, onHit, onBreak, onPlace and the events that name one/)
  // Recipes as the game's files have them.
  const unnamed = await run("export default { content: { recipes: [{ result: 'my:ruby', cooking: { ingredient: 'dirt' } }, { ingredients: ['dirt'], result: { id: 'ruby', count: 2 } }, { name: 'ruby_3', shapeless: ['a'], output: 'b' }, { shapeless: ['b'], output: 'ruby' }] } }")
  assert.deepEqual(unnamed.plugin.content().recipes.map(({ name, output }) => [name, output]), [['ruby', 'my:ruby'], ['ruby_2', 'ruby'], ['ruby_3', 'b'], ['ruby_4', 'ruby']])
  const typed = await run(`export default { content: { recipes: [
    { type: 'minecraft:crafting_shaped', shape: ['#'], key: { '#': { item: 'stick' } }, result: { item: 'a', count: 2 }, group: 'x' },
    { type: 'shapeless', ingredients: [{ tag: 'planks' }, 'stick'], result: 'a' },
    { shaped: ['#'], key: { '#': 'stick' }, output: 'a' },
    { type: 'blasting', ingredient: 'a', result: 'b', cookingtime: 100, experience: 0.5 },
    { type: 'campfire_cooking', input: 'a', result: 'b', time: '30s' },
    { smelting: 'a', output: 'c' },
    { type: 'smithing_transform', base: 'b', addition: 'a', result: 'd' },
    { type: 'stonecutting', ingredient: 'stone', result: 'e' },
  ] } }`)
  const cooks = (ingredient, station, cookTicks, experience = 0.1) => ({ ingredient, stations: [station], cookTicks, experience })
  assert.deepEqual(typed.plugin.content().recipes.map(({ name, input, count }) => [name, count, plain(input.val)]), [
    ['a', 2, { pattern: ['#'], key: [['#', 'stick']] }], ['a_2', 1, ['#planks', 'stick']], ['a_3', 1, { pattern: ['#'], key: [['#', 'stick']] }],
    ['b', 1, cooks('a', 'blast-furnace', 200, 0.5)], ['b_2', 1, cooks('a', 'campfire', 200)], ['c', 1, cooks('a', 'furnace', 200)],
    ['d', 1, { base: 'b', addition: 'a' }], ['e', 1, 'stone'],
  ])
  await assert.rejects(run("export default { content: { recipes: [{ type: 'crafting_special_x', result: 'b' }] } }"), /"crafting_special_x" is none of shaped, shapeless/)
  const cooked = await run(`export default { content: { recipes: [
    { name: 'a', shape: ['R', 'S'], key: { R: 'ruby', S: 'stick' }, output: 'wand' },
    { name: 'b', ingredients: ['redstone', 'diamond'], result: { id: 'ruby', count: 2 } },
    { name: 'c', shapeless: ['a'], output: 'b', count: 3 },
  ] } }`)
  assert.deepEqual(plain(cooked.plugin.content().recipes), [
    { name: 'a', input: { tag: 'shaped', val: { pattern: ['R', 'S'], key: [['R', 'ruby'], ['S', 'stick']] } }, output: 'wand', count: 1 },
    { name: 'b', input: { tag: 'shapeless', val: ['redstone', 'diamond'] }, output: 'ruby', count: 2 },
    { name: 'c', input: { tag: 'shapeless', val: ['a'] }, output: 'b', count: 3 },
  ])
  await assert.rejects(run('export default { content: { items: { ruby: { texture: "x", glows: true } } } }').then(({ plugin }) => plugin.content()), /content\.items\.ruby has "glows"/)
  const text = file => Buffer.from(file.contents).toString()
  assert.deepEqual(worldFiles.map(f => [f.path, text(f), f.mode]), [
    ['a.json', '{"a":[1]}', 'replace'],
    ['minecraft/tags/item/planks.json', '{"values":["a","b"]}', 'replace'],
  ])
})

test('shorter ways to say it, and mistakes told in words', async () => {
  const { plugin, asked, take } = await run(
    `import { server } from 'flint-plugin'
    export default { onJoin: player => { did(player, server) }, enable() {} }`,
    { block: 'minecraft:stone' },
  )
  plugin.enable()
  take()
  const errors = []
  const say = (what, f) => {
    globalThis.did = (player, server) => f(server, player)
    plugin.events.onJoin(player)
    const calls = take()
    errors.push(...calls.filter(c => c[0] === 'log').map(c => c[2].split('\n')[0]))
    return calls.filter(c => c[0] !== 'log')
  }
  assert.deepEqual(say('a player is a number', (s, p) => s.sendMessage(p, 5)), [['sendMessage', 7, '5']])
  assert.deepEqual(say('a place is in a block', (s, p) => s.getBlock(p.location)), [['block', { dimension: { tag: 'nether' }, x: 1, y: 64, z: -1 }]])
  assert.deepEqual(say('one of an item', (s, p) => s.giveItem(p, 'minecraft:stone'))[0][2].count, 1)
  assert.deepEqual(say('the end of a call', (s, p) => s.raycast(p.location, { x: 0, y: 1, z: 0 }, 5, ['blocks']))[0].slice(4), [{ blocks: true, fluids: false, entities: false }, undefined])
  assert.deepEqual(say('whole numbers of any size', s => s.changedChunks('overworld', 3)), [['changedChunks', { tag: 'overworld' }, 3n]])
  assert.deepEqual(errors, [])
  say('', s => s.sendMessage(7))
  say('', s => s.getBlock({ x: 1, y: 2 }))
  say('', (s, p) => s.giveItem(p, { id: 'a', cout: 1 }))
  say('', (s, p) => s.giveItem(p, { id: 'a', trim: 'gold' }))
  say('', (s, p) => s.giveItem(p, { id: 'a', amount: 3 }))
  say('', s => s.setWeather('sunny'))
  say('', s => s.broadcast('a', 'b'))
  say('', s => s.schedule(-1, 0))
  assert.deepEqual(errors, [
    'onJoin failed: TypeError: sendMessage: message is missing: a text belongs there (sendMessage takes player, message)',
    'onJoin failed: TypeError: block: pos.z is missing: a whole number from -2147483648 to 2147483647 belongs there',
    'onJoin failed: TypeError: giveItem: item has "cout", which means nothing there: did you mean count? It can have id, count, name, lore, enchantments, damage, components',
    'onJoin failed: TypeError: giveItem: item has "trim", which means nothing there: did you mean components: {"trim":{"material":"gold","pattern":"coast"}}?',
    'onJoin failed: TypeError: giveItem: item has "amount", which means nothing there: did you mean count? It can have id, count, name, lore, enchantments, damage, components',
    'onJoin failed: TypeError: setWeather: weather is "sunny", not one of clear, rain, thunder (setWeather takes weather, duration, dimension)',
    'onJoin failed: TypeError: broadcast takes 1 value, the message, and everybody reads it. For some alone: for (const p of server.onlinePlayers()) if (p.hasPermission(node)) p.sendMessage(message)',
    'onJoin failed: TypeError: schedule: delay is -1, not a whole number from 0 to 4294967295 (schedule takes delay, period)',
  ])
  assert.equal(asked.length, 0)
  errors.length = 0
  const nether = { tag: 'nether' }
  assert.deepEqual(say('whoever is there', (s, p) => s.getBlock(p)), [['block', { dimension: nether, x: 1, y: 64, z: -1 }]])
  assert.deepEqual(say('a list', s => (s.getBlock([1.5, 2, 3]), s.getBlock([1, 2, 3, 'nether']))).map(c => c[1]), [
    { dimension: { tag: 'overworld' }, x: 1, y: 2, z: 3 },
    { dimension: nether, x: 1, y: 2, z: 3 },
  ])
  assert.deepEqual(say('what is usual', (s, p) => s.sendTitle(p, 'Hi')), [['sendTitle', 7, 'Hi', '', 10, 70, 20]])
  assert.deepEqual(say('some of it', (s, p) => s.sendTitle(p, 'Hi', undefined, 0)), [['sendTitle', 7, 'Hi', '', 0, 70, 20]])
  assert.deepEqual(say('one particle', (s, p) => s.spawnParticle('flame', p))[0].slice(3), [1, { x: 0, y: 0, z: 0 }, 0, undefined])
  assert.deepEqual(say('levels', (s, p) => s.giveItem(p, { id: 'sword', enchantments: { sharpness: 5 } }))[0][2].enchantments, [{ id: 'sharpness', level: 5 }])
  // What has a slot and an item, the same way.
  assert.deepEqual(say('levels', (s, p) => s.giveItem(p, { id: 'sword', enchantments: { sharpness: { level: 5 } } }))[0][2].enchantments, [{ id: 'sharpness', level: 5 }])
  const shop = say('menu', (s, p) => s.showMenu(p, { title: 'Shop', rows: 1, items: { 0: 'diamond', 8: 'bread' } }))[0][2]
  assert.deepEqual(shop, say('menu', (s, p) => s.showMenu(p, { title: 'Shop', rows: 1, items: [[0, 'diamond'], [8, 'bread']] }))[0][2])
  assert.deepEqual(shop.items.map(({ slot, item }) => [slot, item.id]), [[0, 'diamond'], [8, 'bread']])
  assert.deepEqual(say('a time', (s, p) => s.sendTitle(p, 'Hi', '', '0.5s', '1m')), [['sendTitle', 7, 'Hi', '', 10, 1200, 20]])
  assert.deepEqual(say('a time inside', (s, p) => s.addEffect(p, { id: 'speed', duration: '10s' }))[0][2].duration, 200)
  const bob = skin => say('a place and what is there', s => s.spawnNpc({ name: 'Bob', skin, location: [2, 64, 2] })).map(([call, at, npc]) => [call, at.x, npc.name, npc.skin])
  assert.deepEqual(bob('Steve'), [['spawnNpc', 2, 'Bob', { tag: 'player', val: 'Steve' }]])
  assert.deepEqual(say('what is there beside where', s => s.spawnNpc({ at: [2, 64, 2], name: 'Bob' })).map(([call, at, npc]) => [call, at.x, npc.name]), [['spawnNpc', 2, 'Bob']])
  assert.deepEqual([bob('a:keeper')[0][3], bob('default')[0][3]], [{ tag: 'custom', val: 'a:keeper' }, { tag: 'default' }])
  assert.deepEqual(say('times of day', s => (s.setTimeOfDay('noon'), s.setTimeOfDay(5))), [['setTimeOfDay', 6000, undefined], ['setTimeOfDay', 5, undefined]])
  assert.deepEqual(say('an effect', (s, p) => s.addEffect(p, 'speed', '10s', 1))[0][2], { id: 'speed', amplifier: 1, duration: 200, particles: true })
  for (const time of ['infinite', Infinity, -1]) assert.equal(say('an effect for ever', (s, p) => s.addEffect(p, 'speed', time))[0][2].duration, -1)
  assert.deepEqual(say('other spellings', (s, p) => (s.setGameMode(p, 'Creative'), s.swingArm(p, 'MAIN_HAND'))).map(c => c[2]), ['creative', 'main-hand'])
  assert.deepEqual(say('a form', (s, p) => s.showForm(p, { title: 'Hi', buttons: ['a'] }))[0][2], { tag: 'buttons', val: { title: 'Hi', body: '', buttons: ['a'], pictures: [], drawn: undefined } })
  const rows = `[{ type: 'label', text: 'Hi' }, { type: 'text', label: 'Who?' }, { type: 'select', label: 'Why?', options: ['Lag', 'Spam'], default: 'Spam' }, { type: 'checkbox', label: 'Alone', default: true }, { type: 'slider', label: 'How?', min: 1, max: 9 }]`
  assert.deepEqual(plain(say('rows of a form', eval(`(s, p) => s.showForm(p, { title: 'Hi', fields: ${rows} })`))[0][2].val.fields), [
    { tag: 'label', val: 'Hi' },
    { tag: 'text', val: { label: 'Who?', placeholder: '', initial: '', maxLength: 64 } },
    { tag: 'dropdown', val: { label: 'Why?', options: ['Lag', 'Spam'], initial: 1 } },
    { tag: 'toggle', val: { label: 'Alone', initial: true } },
    { tag: 'slider', val: { label: 'How?', min: 1, max: 9, step: 1, initial: 1 } },
  ])
  assert.deepEqual(say('a question', (s, p) => s.showForm(p, { type: 'confirm', title: 'Sure?', body: '' }))[0][2].tag, 'confirm')
  assert.deepEqual(say('a colour', (s, p) => s.setTeam({ name: 'red', color: 'red' }))[0][1].colour, 'red')
  assert.deepEqual(say('a colour', (s, p) => s.setBossBar(p, 'a', { title: 'a', colour: 'red' }))[0][3].color, 'red')
  assert.deepEqual(say('a colour', (s, p) => s.fadeScreen(p, '#ff8800', 1, 2, 3))[0][2], 0xff8800)
  const uuid = '63e21151-f282-3ed8-b57c-75da3ac886a3'
  assert.deepEqual(say('a player by anything', (s, p) => (s.getPlayer(p), s.getPlayer('63e21151-f282-3ed8-b57c-75da3ac886a3'), s.getPlayer('Steve'))), [['getPlayer', 7], ['playerByUuid', uuid], ['findPlayer', 'Steve']])
  assert.deepEqual(say('a statistic', (s, p) => (p.statistic('play_time'), s.statistic(p, 'mined', 'stone'), s.statisticOf({ uuid, name: 'Al' }, 'mined'), s.topStatistic(3, 'deaths'))), [
    ['statistic', 7, 'play_time', ''],
    ['statistic', 7, 'mined', 'stone'],
    ['statisticOf', uuid, 'mined', ''],
    ['topStatistic', 3, 'deaths', ''],
  ])
  assert.deepEqual(errors, [])
  say('', s => s.statistic(uuid, 'mined'))
  assert.match(errors.pop(), /not a player or its id: server\.statisticOf\(uuid, \.\.\.\) says it/)
  say('', (s, p) => s.showForm(p, { title: 'Hi', fields: [{ type: 'colour', label: 'x' }] }))
  say('', (s, p) => s.showForm(p, { title: 'Hi', fields: [{ type: 'toggle', label: 'x', value: true }] }))
  assert.deepEqual(errors.splice(0).map(line => line.slice('onJoin failed: TypeError: '.length)), [
    'showForm: form.input.fields[0].type is "colour", not one of label, text, toggle, dropdown, slider',
    'showForm: form.input.fields[0].toggle has "value", which means nothing there: did you mean initial? It can have label, initial',
  ])
  say('', (s, p) => s.teleport(p, 0, 64))
  say('', (s, p) => s.giveItem(p, 'diamond', 5, 0))
  say('', (s, p) => s.addEffect(p, { id: 'speed', duration: 'long' }))
  say('', (s, p) => s.showForm(p, { title: 'Hi' }))
  assert.deepEqual(errors.splice(0).map(line => line.slice('onJoin failed: TypeError: '.length)), [
    'teleport takes 2 values (entity, to), not 3: a place is one value, such as [0, 64, 0]',
    "giveItem takes 2 values (player, item), not 4: { id: 'diamond', count: 5 } is one value",
    "addEffect: effect.duration is \"long\", not a number of ticks or a time such as '30s', '10m' or '1h 30m', or 'infinite'",
    'showForm: form is { title }, not one of buttons, confirm, input (showForm takes player, form)',
  ])
  say('', (s, p) => s.addEffect(p, { id: 'speed', ticks: 100 }))
  say('', (s, p) => s.setBossBar(p, 'a', 'Hello', 0.5, 'red'))
  say('', s => s.giveItem('Holder', 'stone'))
  say('', s => s.removeEntity('63e21151-f282-3ed8-b57c-75da3ac886a3'))
  say('', (s, p) => s.playSound('chime', p, 'loud'))
  say('', (s, p) => s.sendMessage([p], 'x'))
  say('', (s, p) => s.teleport(p, { x: 1, y: 2, z: 3, world: 'nether' }))
  assert.deepEqual(errors.map(line => line.slice('onJoin failed: TypeError: '.length)), [
    'addEffect: effect has "ticks", which means nothing there: did you mean duration? It can have id, amplifier, duration, particles',
    'setBossBar takes 3 values (player, id, bar), not 5: bar is one value: { title: ..., progress: ..., color: ..., style: ... }',
    'giveItem: player is "Holder", not a player or its id: ask server.findPlayer(...) for it. And giveItem is for one of them: for (const player of server.onlinePlayers()) ... goes through all (giveItem takes player, item)',
    'removeEntity: id is "63e21151-f282-3ed8-b57c-75da3ac886a3", not an entity or its id: ask server.entityByUuid(...) for it',
    'playSound: volume is "loud", not a number (playSound takes sound, at, volume, pitch, only)',
    'sendMessage: player is a list, not a player or its id, and one at a time: for (const one of those) ... (sendMessage takes player, message)',
    'teleport: to has "world", which means nothing there: it can have dimension, x, y, z, yaw, pitch (teleport takes entity, to)',
  ])
  // Whom a command would name: all of them, or whoever a selector means.
  errors.length = 0
  say('', s => s.sendMessage('@a', 'x'))
  say('', s => s.addEffect('all', 'speed'))
  say('', s => s.sendMessage('@p[distance=..5]', 'x'))
  assert.deepEqual(errors.splice(0).map(line => line.slice('onJoin failed: TypeError: '.length)), [
    'sendMessage: player is "@a", not a player or its id: for (const player of server.onlinePlayers()) ... goes through all of them (sendMessage takes player, message)',
    'addEffect: entity is "all", not an entity or its id: for (const player of server.onlinePlayers()) ... goes through all of them (addEffect takes entity, effect)',
    'sendMessage: player is "@p[distance=..5]", not a player or its id: server.select("@p[distance=..5]", at) says whom it means (sendMessage takes player, message)',
  ])
  // Who may see something: players, their UUIDs, one of them alone.
  const seers = [s => s.setSeenBy(3, [{ id: 7, uuid: 'u-7' }, 'u-8']), s => s.setSeenBy(3, { id: 7, uuid: 'u-7' }), s => s.setSeenBy(3), s => s.keepOutOfView(3, [{ id: 7, uuid: 'u-7' }]), s => s.keepOutOfView(3)]
  assert.deepEqual(seers.map(f => say('', f)[0]?.at(-1)), [['u-7', 'u-8'], ['u-7'], undefined, ['u-7'], []])
  assert.deepEqual(errors, [])
  // A block's state beside its name.
  const placed = [
    say('', s => s.setBlock([1, 2, 3], 'oak_stairs', { facing: 'east', waterlogged: true })),
    say('', s => s.setBlock([1, 2, 3], 'oak_stairs[half=top]', { facing: 'east' })),
    say('', s => s.fillBlocks([1, 2, 3], [4, 5, 6], 'stone', {})),
  ]
  assert.deepEqual(placed.map(([call]) => call.at(-1)), ['oak_stairs[facing=east,waterlogged=true]', 'oak_stairs[half=top,facing=east]', 'stone'])
  assert.deepEqual(errors, [])
  delete globalThis.did
})

test('a dimension is its id as well', async () => {
  const dimensions = [
    { dimension: { tag: 'overworld' }, id: 'minecraft:overworld' },
    { dimension: { tag: 'other', val: 3 }, id: 'mypack:moon' },
  ]
  const { plugin, take } = await run(
    `import { dimensionId, server } from 'flint-plugin'
    export default {
      onChat(player, dimension) { server.getBlock({ dimension, x: 1, y: 2, z: 3 }) },
      onQuit({ location: { dimension }, location }) { console.log(dimension + ':' + location.block().dimension + ':' + Object.keys({ [dimension]: 1 })) },
      onJoin(player) { console.log(['nether', player.location.dimension, { other: 3 }, 'mypack:moon'].map(dimensionId).join()) },
      enable() {},
    }`,
    { block: 'minecraft:stone', dimensions },
  )
  plugin.enable()
  const placed = name => {
    take()
    plugin.events.onChat(player, name)
    return take().filter(([call]) => call !== 'dimensions').map(([, at, text]) => at.dimension ?? text.split('\n')[0])
  }
  assert.deepEqual(['minecraft:the_nether', 'the_end', 'minecraft:overworld'].map(placed), [[{ tag: 'nether' }], [{ tag: 'the-end' }], [{ tag: 'overworld' }]])
  assert.deepEqual(['mypack:moon', 'mypack:sun'].map(placed), [
    [{ tag: 'other', val: 3 }],
    ['onChat failed: TypeError: block: pos.dimension is "mypack:sun", not one of overworld, nether, the-end, other or the id of a dimension there is'],
  ])
  plugin.events.onJoin(player)
  assert.equal(take().find(([call]) => call === 'log')[2], 'minecraft:the_nether,minecraft:the_nether,mypack:moon,mypack:moon')
  plugin.events.onQuit(player)
  assert.equal(take().find(([call]) => call === 'log')[2], 'minecraft:the_nether:minecraft:the_nether:minecraft:the_nether')
})

test('menus have the rows they need, and items in a row', async () => {
  const { plugin, take } = await run(`import { openMenu, server } from 'flint-plugin'
  export default { onJoin(player) {
    for (const items of [['bread', { id: 'apple', count: 2 }, , { slot: 12, id: 'stick', name: 'S' }, { slot: 20, item: 'stone' }, { item: 'dirt' }], { 53: 'bread' }, undefined]) server.showMenu(player, { title: 'a', items })
    server.showMenu(player, { title: 'a', rows: 2, items: ['bread'], open: [{ slot: 9, what: 'take' }] })
    server.showMenu(player, { title: 'a', open: [{ slot: 9, what: 'take' }] })
    openMenu(player, { title: 'b', items: ['stone', { id: 'bread', onClick: () => console.log('bread') }, { slot: 10, item: 'apple', count: 4, name: 'Sour', onClick: () => console.log('apple') }] })
    server.giveItem(player, 'bread', 3)
  } }`, { showMenu: 5 })
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = plain(take())
  assert.deepEqual(calls.map(([call, , menu]) => (call === 'showMenu' ? [menu.rows, menu.items.map(({ slot, item }) => [slot, item.id, item.count])] : [call, menu.id, menu.count])), [
    [3, [[0, 'bread', 1], [1, 'apple', 2], [12, 'stick', 1], [20, 'stone', 1], [5, 'dirt', 1]]],
    [6, [[53, 'bread', 1]]],
    [1, []],
    [2, [[0, 'bread', 1]]],
    [2, []],
    [2, [[0, 'stone', 1], [1, 'bread', 1], [10, 'apple', 4]]],
    ['giveItem', 'bread', 3],
  ])
  for (const slot of [1, 10]) plugin.events.onMenuClick(player, 5, slot, 'primary')
  assert.deepEqual(plain(take()), [['log', 'info', 'bread'], ['log', 'info', 'apple']])
})

test('a menu hears of its clicks itself', async () => {
  const { plugin, take } = await run(`import { openMenu } from 'flint-plugin'
  export default {
    content: { items: { ruby: { texture: 'ruby' } } },
    onJoin(player) {
      player.openMenu({
        title: 'Shop',
        items: [{ id: 'bread', count: 2, name: 'Fresh', onClick: ({ item }) => console.log('one', item.id) }, 'ruby'],
        onClick: ({ player, slot, item, click, menu }) => { console.log(player.name, slot, item?.id, item?.count, click, menu.number); menu.close() },
        onClose: ({ player, items }) => console.log(player.name, items.length),
      })
    },
    onWake(player) { player.openMenu({ title: 'a', onClick: (player, count) => {} }) },
    onQuit(player) { player.openMenu({ title: 'a', onClick: (slot, player) => player.kick('') }) },
    onRespawn(player) {
      player.openMenu({ title: 'b', rows: 2, items: { 4: { id: 'bread', onClick: player => player.kick('no') } }, open: true, stash: player.uuid, onClick: (player, slot, item) => console.log(player.name, slot, item), onClose(player, items) { console.log(items.length) } })
    },
  }`, { showMenu: 5 })
  plugin.enable()
  plugin.events.onJoin(player)
  const [[call, , menu]] = plain(take())
  assert.deepEqual([call, menu.rows, menu.items.map(({ slot, item }) => [slot, item.id, item.count])], ['showMenu', 1, [[0, 'bread', 2], [1, 'ruby', 1]]])
  assert.equal(menu.items[0].item.name, 'Fresh')
  for (const slot of [0, 1, 7]) plugin.events.onMenuClick(player, 5, slot, 'primary')
  assert.equal(plugin.events.onMenuClose(player, 5, []), 'heard')
  assert.deepEqual(plain(take()).filter(([call]) => call === 'log').map(([, , line]) => line), ['one minecraft:bread', 'Steve 1 test:ruby 1 primary 5', 'Steve 7 undefined undefined primary 5', 'Steve 0'])
  // What each function calls the things it is given, if the player comes first.
  plugin.events.onRespawn(player)
  const [[, , vault]] = plain(take())
  assert.deepEqual([vault.open.map(({ slot }) => slot).join(), vault.open[0], vault.keeping], ['0,1,2,3,5,6,7,8,9,10,11,12,13,14,15,16,17', { slot: 0, what: 'put-and-take', only: [], most: 0 }, { tag: 'stash', val: 'u' }])
  for (const slot of [4, 7]) plugin.events.onMenuClick(player, 5, slot, 'primary')
  plugin.events.onMenuClose(player, 5, [])
  assert.deepEqual(plain(take()).filter(([call]) => call !== 'menuItems').map(all => all.slice(1).join()), ['7,no', 'info,Steve 7 undefined', 'info,0'])
  for (const event of ['onWake', 'onQuit']) {
    plugin.events[event](player)
    const all = take()
    assert.match(all[0]?.[2] ?? event, /openMenu: onClick is given one thing with all that it may want: onClick: \(\{ player, slot, item, click, menu \}\) => /)
  }
})

test('land that nobody is near', async () => {
  const { plugin, take } = await run(`import { server, whenLoaded } from 'flint-plugin'
  export default { async enable() {
    const arena = whenLoaded([20, 64, -1], { x: -1, y: 0, z: 3, dimension: 'the_nether' })
    const [mine] = await Promise.all([whenLoaded({ x: -1, y: 0, z: 3 }, [20, 1, -1]), arena])
    console.log(mine.length)
    server.releaseChunks(mine)
  }, onChunksReady(chunks) { console.log('own', chunks.length) } }`)
  plugin.enable()
  const chunks = [[-1, -1], [-1, 0], [0, -1], [0, 0], [1, -1], [1, 0]].map(([x, z]) => ({ dimension: { tag: 'overworld' }, x, z }))
  assert.deepEqual(plain(take()), [['holdChunks', chunks], ['holdChunks', chunks]])
  assert.equal(plugin.events.onChunksReady(chunks), 'heard')
  assert.deepEqual(plain(take()), [['log', 'info', '6'], ['releaseChunks', chunks]])
  plugin.events.onChunksReady(chunks.slice(1))
  assert.deepEqual(plain(take()), [['log', 'info', 'own 5']])
})

test('words behind a command are commands of their own', async () => {
  let given = []
  const { plugin, take } = await run(`export default { commands: {
    arena: {
      description: 'Arenas', opLevel: 0,
      run: ({ args }, ...words) => ['arena', args, words].join('|'),
      join: ({ player, args }, name = 'main') => [player.name, args, name].join('|'),
      delete: { aliases: ['remove'], opLevel: 2, forms: '<name:text> [count:1..9]', run: ({ given, args }, name, count) => [given.name, args, name, count].join('|'), complete: ({ args }) => ['x' + args] },
      admin: { reset() { return this.name }, info: { permission: 'test.info', run: () => 'told' } },
    },
    plain: { set() {} },
  }, name: 'Test' }`, { hasPermission: false, commandValues: () => given })
  plugin.enable()
  const calls = plain(take())
  assert.deepEqual(calls[0], ['registerPermission', { node: 'test.info', description: '/arena admin info', defaultLevel: 0 }])
  const forms = ([, spec]) => spec.forms.map(form => form.map(({ name, takes }) => (takes.tag === 'word' ? name : `<${name}:${takes.tag}>`)).join(' '))
  assert.deepEqual(forms(calls[1]), ['', '<args:rest>', 'join', 'join <args:rest>', 'delete <name:text>', 'delete <name:text> <count:whole>', 'remove <name:text>', 'remove <name:text> <count:whole>',
    'admin', 'admin reset', 'admin reset <args:rest>', 'admin info', 'admin info <args:rest>'])
  assert.deepEqual([calls[1][1].usage, calls[1][1].description, calls[2][1].usage, forms(calls[2])], ['', 'Arenas', '', ['', 'set', 'set <args:rest>']])
  const said = (line, who = player, values = []) => {
    given = values.map(([name, tag, val]) => ({ name, value: { tag, val } }))
    const [name, ...args] = line.split(' ')
    return [plugin.events.onCommand({ tag: 'player', val: who }, name, args), ...plain(take()).filter(([call]) => ['reply', 'refuse'].includes(call)).flat()]
  }
  assert.deepEqual(said('arena'), ['allow', 'reply', 'arena||'])
  assert.deepEqual(said('arena x y'), ['allow', 'reply', 'arena|x,y|x,y'])
  assert.deepEqual(said('arena join'), ['allow', 'reply', 'Steve||main'])
  assert.deepEqual(said('arena join a b'), ['allow', 'reply', 'Steve|a,b|a'])
  assert.deepEqual(said('arena remove a 2'), ['allow', 'refuse', 'You may not use /arena remove'])
  assert.deepEqual(said('arena remove a 2', { ...player, opLevel: 2 }, [['remove', 'text', 'remove'], ['name', 'text', 'a'], ['count', 'whole', 2]]), ['allow', 'reply', 'a|a,2|a|2'])
  assert.deepEqual(said('arena admin'), ['cancel'])
  assert.deepEqual(said('arena admin reset'), ['allow', 'reply', 'Test'])
  assert.deepEqual(said('arena admin info'), ['allow', 'refuse', 'You may not use /arena admin info'])
  assert.deepEqual(said('plain'), ['cancel'])
  assert.deepEqual(plugin.events.onComplete({ tag: 'console' }, 'arena', ['remove', 'x']), ['xx'])
  assert.equal(plugin.events.onComplete({ tag: 'console' }, 'arena', ['remove']), undefined)
  for (const [wrong, why] of [
    ["{ execute() {} }", /^commands.a has "execute", which means nothing there: did you mean run\?/],
    ["{ run() {}, tabComplete() {} }", /did you mean complete\?/],
    ["{ set: { run() {}, desc: 5 } }", /^commands.a.set has "desc", which means nothing there: did you mean description\?/],
    ["{ description: 'x' }", /^commands.a has no `run`/],
    ["{ set: 'x' }", /^commands.a has no `run`/],
  ])
    await assert.rejects(run(`export default { commands: { a: ${wrong} } }`), error => why.test(error.message))
})

test('how a command is written, as its help says it', async () => {
  const forms = async said => {
    const { plugin, take } = await run(`export default { commands: { pay: { forms: ${JSON.stringify(said)}, run({ given }, ...all) { console.log(JSON.stringify([given, all])) } } } }`)
    plugin.enable()
    return plain(take())[0][1].forms.map(form => form.map(({ name, takes }) => [name, takes.tag, ...(takes.val ? [takes.val] : [])]))
  }
  assert.deepEqual(await forms('/pay <to:player> <amount:1..1000> [reason...]'), [
    [['to', 'player'], ['amount', 'whole', [1, 1000]]],
    [['to', 'player'], ['amount', 'whole', [1, 1000]], ['reason', 'rest']],
  ])
  assert.deepEqual(await forms(['list all', 'set <mode: on | off> <by:-0.5..2> [player] [many:int]', ['at', { where: 'position' }]]), [
    [['list', 'word'], ['all', 'word']],
    [['set', 'word'], ['mode', 'choice', ['on', 'off']], ['by', 'number', [-0.5, 2]]],
    [['set', 'word'], ['mode', 'choice', ['on', 'off']], ['by', 'number', [-0.5, 2]], ['player', 'player']],
    [['set', 'word'], ['mode', 'choice', ['on', 'off']], ['by', 'number', [-0.5, 2]], ['player', 'player'], ['many', 'whole', [-2147483648, 2147483647]]],
    [['at', 'word'], ['where', 'position']],
  ])
  const { plugin, take } = await run(`import { sleep } from 'flint-plugin'
  export default { commands: { rules: 'Be nice.', top: () => ['One', 'Two'], buy: async ({ refuse }) => { refuse('too poor'); await sleep(1); refuse('still') } } }`)
  plugin.enable()
  take()
  plugin.events.onCommand({ tag: 'player', val: player }, 'buy', [])
  assert.deepEqual(plain(take())[0], ['refuse', 'too poor'])
  plugin.events.onTimer(1)
  assert.deepEqual(plain(take()), [['sendMessage', 7, '§cstill']])
  plugin.events.onCommand({ tag: 'player', val: player }, 'rules', [])
  assert.deepEqual(plain(take())[0], ['reply', 'Be nice.'])
  plugin.events.onCommand({ tag: 'player', val: player }, 'top', [])
  assert.deepEqual(plain(take()).slice(-2), [['reply', 'One'], ['reply', 'Two']])
  assert.deepEqual(await forms('<name> <until:yes-no>'), [[['name', 'text'], ['until', 'yes-no']]])
  // The same by the names of the parts.
  const { plugin: named, take: taken } = await run(`export default { commands: {
    pay: { args: { to: 'player', amount: '1..1000', note: 'text?' }, run({ given, args }, to, amount, note) { return [args.length, amount, note, given.amount].join() } },
    mode: { args: { how: 'on|off', 'at?': 'position', many: { whole: [1, 9] }, }, run() {} },
  } }`).catch(e => ({ plugin: e.message }))
  assert.match(named, /commands.mode.args: "many" follows something that may be left out/)
  const pays = await run(`export default { commands: {
    pay: { args: { to: 'player', amount: '1..1000', 'note?': 'text' }, run: ({ given, args }, to, amount, note) => [args.length, to.name, amount, note, given.amount].join() },
    mode: { args: { how: 'on|off', many: { whole: [1, 9] } }, run() {} },
    jail: { args: '<who:player> [time:time]', run() {} },
  } }`)
  pays.plugin.enable()
  assert.deepEqual(plain(pays.take()).map(([, spec]) => spec.forms.map(form => form.map(({ name, takes }) => `${name}:${takes.tag}`).join(' '))), [
    ['to:player amount:whole', 'to:player amount:whole note:rest'],
    ['how:choice many:whole'],
    ['who:player', 'who:player time:time'],
  ])
  // As others say them, and what was typed by its name.
  let given = []
  const more = await run(`export default { commands: {
    pay: {
      args: { to: { type: 'player' }, amount: { type: 'integer', min: 1, default: 5 }, reason: { type: 'string', optional: true } },
      run: ({ player, to, amount, reason }, ...told) => [player.name, to.name, amount, reason, told.length].join(),
    },
    tell: { permission: 'op', args: ['<who:player>', '<text>'], run: ({ text, given }) => text + (given.text === text) },
    set: { args: [{ name: 'how', choices: ['on', 'off'] }, { name: 'name', type: 'word', optional: true }], run: ({ how, name = 'none' }) => how + name },
    under: { op: true, subcommands: { a: () => 'A', b: { args: '<n:1..9>', run: ({ n }) => n } }, aliases: ['u'] },
    listed: { run: () => 'all', subcommands: [{ name: 'a', run: () => 'A' }] },
    flag: { forms: ['<name> flag <flag:pvp|build>', 'flag'], run: ({ name, flag, given }, ...told) => [name, flag, given.flag, told].join() },
    mute: { default: 'op', args: '<who:player> <time> [reason]', run: ({ time }) => time },
  } }`, { commandValues: () => given })
  more.plugin.enable()
  const specs = plain(more.take())
  assert.deepEqual(specs.map(([, { opLevel, permission }]) => [opLevel, permission]), [[0, undefined], [2, undefined], [0, undefined], [2, undefined], [0, undefined], [0, undefined], [2, undefined]])
  const ways = specs.map(([, spec]) => spec.forms.map(form => form.map(({ name, takes }) => `${name}:${takes.tag}`).join(' ')))
  assert.deepEqual(ways, [['to:player', 'to:player amount:whole', 'to:player amount:whole reason:rest'], ['who:player text:rest'], ['how:choice', 'how:choice name:text'], ['', 'a:word', 'a:word args:rest', 'b:word n:whole'], ['', 'args:rest', 'a:word', 'a:word args:rest'], ['name:text flag:word flag:choice', 'flag:word'], ['who:player time:text', 'who:player time:text reason:rest']])
  const typed = (name, ...values) => {
    given = values.map(([name, tag, val]) => ({ name, value: { tag, val } }))
    more.plugin.events.onCommand({ tag: 'player', val: player }, name, [])
    return plain(more.take())[1]
  }
  const to = ['to', 'player', { ...player, uuid: 'b', name: 'Bo' }]
  assert.deepEqual(typed('pay', to), ['reply', 'Steve,Bo,5,,2'])
  assert.deepEqual(typed('pay', to, ['amount', 'whole', 7], ['reason', 'text', 'for you']), ['reply', 'Steve,Bo,7,for you,3'])
  assert.deepEqual(typed('tell', to, ['text', 'text', '"a b"']), ['reply', 'a btrue'])
  assert.deepEqual(typed('set', ['how', 'choice', 'on'], ['name', 'text', 'b']), ['reply', 'onb'])
  assert.deepEqual(typed('set', ['how', 'choice', 'on']), ['reply', 'onnone'])
  assert.deepEqual(typed('flag', ['name', 'text', 'home'], ['flag', 'text', 'flag'], ['flag', 'text', 'pvp']), ['reply', 'home,pvp,pvp,home,pvp'])
  await assert.rejects(run(`export default { commands: { a: { args: { b: { type: 'whole', least: 1 } }, run() {} } } }`), /commands.a.args.b has "least", which means nothing there: it can have type, optional/)
  const wrongs = {
    '<a:hole>': /forms: "a" takes "hole", which is none of yes-no, .*, 1..64 or one\|other/, '[a] <b>': /<b> follows something that may be left out/, '<a': /a < stands alone in "<a"/,
    '<:player>': /needs a name/, 'on|off': /a name: <what:on\|off>/,
  }
  for (const [said, why] of Object.entries(wrongs)) await assert.rejects(forms(said), why)
})

test('buttons with their pictures, and fields under other names', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    onJoin(player) {
      server.showForm(player, { title: 'Shop', buttons: ['Bread', { text: 'Sword', picture: 'iron_sword' }, { text: 'Gem', picture: { icon: 'gem' } }] })
      server.showForm(player, { buttons: { title: 'Shop', buttons: ['Bread'], pictures: ['bread'] } })
      const wrongs = [
        () => server.showForm(player, { title: 'Shop', content: 'Buy!', buttons: ['Bread'] }), () => server.showForm(player, { title: 'Shop', buttons: [{ text: 'Bread', image: 'bread' }] }),
        () => server.showForm(player, { title: 'Sure?' }), () => server.showForm(player, { title: 'Sure?', message: 'Really', yes: 'Y', no: 'N' }), () => server.setBossBar(player, 'x', { title: 'x', percent: 0.5 }),
      ]
      for (const wrong of wrongs) try { wrong(); console.log('no') } catch (error) { console.log(error.message) }
    },
  }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = plain(take())
  const form = { title: 'Shop', body: '', buttons: ['Bread', 'Sword', 'Gem'], pictures: [null, { tag: 'item', val: 'iron_sword' }, { tag: 'icon', val: 'gem' }] }
  assert.deepEqual(calls[0], ['showForm', 7, { tag: 'buttons', val: form }])
  assert.deepEqual(calls[1][2].val.pictures, [{ tag: 'item', val: 'bread' }])
  assert.deepEqual(calls.slice(2).map(call => call[2]), [
    'showForm: form.buttons has "content", which means nothing there: did you mean body? It can have title, body, buttons, pictures, drawn',
    'showForm: form.buttons.buttons[0] has "image", which means nothing there: did you mean picture? It can have text, picture',
    'showForm: form is { title }, not one of buttons, confirm, input (showForm takes player, form)',
    'showForm: form.confirm has "message", which means nothing there: did you mean body? It can have title, body, yes, no',
    'setBossBar: bar has "percent", which means nothing there: did you mean progress? It can have title, progress, color, style',
  ])
})

test('what an item does can stand beside its name', async () => {
  const of = async content => (await run(`export default { content: ${JSON.stringify(content)} }`)).plugin.content()
  const { items, recipes, land } = await of({
    items: [{ name: 'bread', texture: 'x', food: { nutrition: 2, saturation: 1, effects: [{ id: 'speed', duration: '1s', chance: 0.5 }, [{ id: 'haste', duration: 5 }, 0.25]] } }, { name: 'stone', texture: 'x' }, { name: 'pie', texture: 'x', food: { nutrition: 2, saturation: 1, effects: { id: 'luck', duration: 9 } } }],
    recipes: [{ name: 'a', shapeless: ['bread', 'stick'], output: 'bread' }, { name: 'b', shaped: { pattern: ['R'], key: { R: 'bread' } }, output: 'bread' }],
    land: [{ name: 'ore', ore: { targets: [{ replaces: 'stone', block: 'a' }], size: 4, veins: 6, lowest: -60, highest: 20 } }],
  })
  assert.deepEqual([items[0].behaviour.tag, items[0].behaviour.val.nutrition, items[1].behaviour.tag], ['food', 2, 'plain'])
  assert.deepEqual([items[0], items[2]].map(({ behaviour }) => behaviour.val.effects.map(([{ id, duration }, chance]) => [id, duration, chance])), [[['speed', 20, 0.5], ['haste', 5, 0.25]], [['luck', 9, 1]]])
  assert.deepEqual(plain(recipes.map(({ input }) => input)), [{ tag: 'shapeless', val: ['bread', 'stick'] }, { tag: 'shaped', val: { pattern: ['R'], key: [['R', 'bread']] } }])
  assert.deepEqual([land[0].part.tag, land[0].part.val.veins], ['ore', 6])
  const wrongs = [
    [{ items: [{ name: 'a', texture: 'x', durability: 'much' }] }, 'content.items[0] has "durability", which means nothing there: it can have name'],
    [{ items: [{ name: 'a', texture: 'x', tooltip: 5 }] }, 'content.items[0] has "tooltip", which means nothing there: did you mean traits: {"description":["Very old"]}?'],
    [{ items: [{ name: 'a', texture: 'x', rarity: 'odd' }] }, 'content.items[0].traits.rarity is "odd", not one of common, uncommon, rare, epic'],
    [{ items: [{ name: 'a', texture: 'x', food: { nutrition: 2, saturation: 1 }, held: {} }] }, 'content.items[0] has "food" and "held": only one of them can be its behaviour'],
    [{ items: [{ name: 'a', texture: 'art/a.png' }] }, 'content.items[0].texture is "art/a.png", the name of a file: what is in it comes with `import name from \'./art/a.png\'`'],
    [{ items: [{ name: 'a', texture: 'x', food: { nutrition: 1, saturation: 1, effects: ['speed'] } }] }, 'content.items[0].behaviour.food.effects[0] is "speed", not an object with id, amplifier, duration, particles'],
    [{ recipes: [{ name: 'a', from: ['stick'], output: 'stick' }] }, 'content.recipes[0] has "from", which means nothing there: did you mean shapeless: ["ruby","stick"]?'],
  ]
  for (const [content, why] of wrongs) await assert.rejects(of(content), error => error.message.startsWith(why) || assert.equal(error.message, why))
})

test('things of a plugin as most people write them down', async () => {
  const of = async content => plain((await run(`export default { content: ${JSON.stringify(content)} }`)).plugin.content())
  const items = await of({
    items: {
      ruby_sword: { texture: 'a', attackDamage: 8, durability: 900 },
      ruby_pickaxe: { texture: 'a', tool: 'pickaxe', tier: 'diamond', maxDurability: 1800, damage: 4 },
      claws: { texture: 'a', damage: 5 },
      ruby_helmet: { texture: 'a', armor: 3, toughness: 2 },
      ring: { texture: 'a', slot: 'chest', armor: { protection: 1, look: 'gold' } },
      burger: { texture: 'a', nutrition: 8 },
      lens: { texture: 'a', durability: 60 },
      coke: { texture: 'a', burnTime: 3200, tooltip: 'Hot' },
      ruby: 'emerald',
    },
  })
  assert.deepEqual(items.items.map(({ name, behaviour, traits }) => [name, behaviour.val ?? behaviour.tag, ...(traits ? [traits.burns, traits.description] : [])]), [
    ['ruby_sword', { kind: 'sword', tier: 'iron', durability: 900, attackDamage: 8 }],
    ['ruby_pickaxe', { kind: 'pickaxe', tier: 'diamond', durability: 1800, attackDamage: 4 }],
    ['claws', { kind: 'sword', tier: 'iron', attackDamage: 5 }],
    ['ruby_helmet', { piece: 'helmet', look: 'iron', protection: 3, toughness: 2, shades: true, glides: false }],
    ['ring', { piece: 'chestplate', look: 'gold', protection: 1, shades: true, glides: false }],
    ['burger', { nutrition: 8, saturation: 8, eatTicks: 32, alwaysEdible: false, drink: false, effects: [] }],
    ['lens', { pose: 'still', speed: 1, stages: [], durability: 60 }],
    ['coke', 'plain', 3200, ['Hot']],
    ['ruby', 'plain'],
  ])
  const more = await of({
    blocks: {
      lamp: { textures: { top: 'a', side: 'b' }, transparent: true, unbreakable: true, facing: false },
      crate: { texture: 'a', inventory: 18, drops: { item: 'stick', count: [1, 3] } },
      stone_too: { texture: 'a', drops: [{ item: 'stick', count: 2 }, 'bread'] },
    },
    mobs: { knight: { madeLike: 'zombie', health: 100, damage: 12, attributes: { scale: 2 }, equipment: { hand: 'iron_sword' } } },
    loot: { 'chests/simple_dungeon': [{ item: 'diamond', chance: 0.1, count: [1, 2] }] },
    tags: { item: { gems: ['diamond'] } },
    recipes: {
      a: { shape: ['R', 'S'], ingredients: { R: 'ruby', S: 'stick' }, output: 'stick' },
      b: { type: 'smelting', input: 'stone', output: 'dirt', xp: 0.7, time: 100 },
      c: { smithing: ['a', 'b', 'c'], output: 'd' },
      d: { brewing: 'awkward_potion', reagent: 'ruby', output: 'tonic' },
      e: { type: 'brewing', input: 'splash_potion', ingredient: 'ruby', output: 'tonic' },
    },
  })
  const text = bytes => String.fromCharCode(...Object.values(bytes))
  const [lamp, crate, stone] = more.blocks
  assert.deepEqual([text(lamp.texture), text(lamp.top), lamp.bottom ?? null, lamp.look, lamp.hardness, lamp.turns], ['b', 'a', null, 'see-through', -1, 'fixed'])
  assert.deepEqual([crate.holds, crate.drops, stone.drops.val.map(({ min, max }) => [min, max])], [{ slots: 18, opens: true }, { tag: 'items', val: { item: 'stick', min: 1, max: 3 } }, [[2, 2], [1, 1]]])
  assert.deepEqual([new Map(more.mobs[0].attributes), more.mobs[0].data], [new Map([['scale', 2], ['max_health', 100], ['attack_damage', 12]]), '{"equipment":{"hand":"iron_sword"}}'])
  assert.deepEqual(more.loot[0].edits, [{ tag: 'add-pool', val: { minRolls: 1, maxRolls: 1, entries: [{ item: 'diamond', weight: 1, minCount: 1, maxCount: 2 }], chance: 0.1, killedByPlayer: false } }])
  assert.equal(more.worldFiles[0].path, 'minecraft/tags/item/gems.json')
  assert.deepEqual(more.recipes.map(one => one.input.val), [
    { pattern: ['R', 'S'], key: [['R', 'ruby'], ['S', 'stick']] },
    { ingredient: 'stone', stations: ['furnace'], cookTicks: 100, experience: 0.7 },
    { template: 'a', base: 'b', addition: 'c' },
    { bottle: 'potion', potion: 'awkward', reagent: 'ruby' },
    { bottle: 'splash_potion', reagent: 'ruby' },
  ])
  // All that is wrong is told at once.
  const wrong = run(`export default { npcs: { bob: {} }, content: {
    items: { a: { icon: 'x', cooldown: 5 }, b: { texture: 'x', onRightClick() {} } },
    blocks: { c: { texture: 'x', odd: 1, strange: 2, hardness: 'much' } },
    advancements: {},
  } }`)
  await assert.rejects(wrong, error => {
    assert.deepEqual(error.message.split('\n').map(line => line.replace(/name, displayName.*/, '...')), [
      'content.items: there is no onRightClick of b: did you mean onUse?',
      'content has "advancements", which means nothing there: a data pack\'s files among the `worldFiles` bring them, and server.showToast shows what looks like one',
      'content.items.a has "icon", which means nothing there: did you mean texture?',
      'content.items.a has "cooldown", which means nothing there: server.setItemCooldown, said where it is used, has it wait',
      'content.blocks.c has "odd", "strange", which mean nothing there: it can have ...',
      'content.blocks.c.hardness is "much", not a number',
      'npcs.bob has no `at`, the place where it stands: { at: [0, 64, 0], ... }',
    ])
    return true
  })
})

test('numbers that were typed, and records that are one yes', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  const calls = [() => server.setSlot(1, 'mainhand'), () => server.setHealth(1, '7.5'), () => server.giveExperience(1, ' 5 '), () => server.getBlock({ x: '1.5', y: '-2', z: 3 }), () => server.setFlight(1, true), () => server.setHealth(1, 'all'), () => server.setHealth('1', 5), () => server.setHealth(1, '')]
  export default { onJoin() { for (const call of calls) try { call() } catch (error) { console.log(error.message) } } }`)
  plugin.enable()
  take()
  plugin.events.onJoin(player)
  const [[, , slot], health, points, at, flight, ...wrong] = plain(take())
  assert.match(slot, /^setSlot: slot is "mainhand", not a whole number from 0 to 255: 0 to 8 are the hotbar/)
  assert.deepEqual([health, points, at], [['setHealth', 1, 7.5], ['giveExperience', 1, 5], ['block', { x: 1, y: -2, z: 3, dimension: { tag: 'overworld' } }]])
  assert.deepEqual(flight, ['setFlight', 1, { allowed: true, flying: false, speed: 1 }])
  assert.deepEqual(wrong.map(([call, , line]) => [call, /^setHealth: (\w+) is/.exec(line)?.[1]]), [['log', 'health'], ['log', 'entity'], ['log', 'health']])
})

test('what belongs to the places of a statement', async () => {
  const { plugin, take } = await run(`import { db } from 'flint-plugin'
  const calls = [() => db.run('? ?', 'a', 1), () => db.run('? ?', ['a', 1]), () => db.run("SELECT ':c' WHERE a = :b AND b = :a OR c = :b -- :d", { a: 1, b: null }), () => db.run(':a', { b: 1 }), () => db.run('? ?', { x: 1 }, 2)]
  export default { onJoin() { for (const call of calls) try { call() } catch (error) { console.log(error.message) } } }`)
  plugin.enable()
  take()
  plugin.events.onJoin(player)
  const [first, second, third, fourth, fifth] = take()
  const kinds = ([, , values]) => values.map(({ tag }) => tag)
  assert.deepEqual([first, second, third].map(kinds), [['text', 'integer'], ['text', 'integer'], ['null', 'integer']])
  assert.deepEqual([fourth[2], fifth[2].slice(0, 45)], ['the statement asks for :a, and there is only b', 'the database keeps texts, numbers, bytes and '])
})

test('an answer that need not wait is in time', async () => {
  const { plugin, take } = await run(`import { sleep } from 'flint-plugin'
  export default { async onChat(player, message) { if (message === 'bad') return false; await sleep(1); return message === 'late' ? false : 7 } }`)
  plugin.enable()
  const say = message => plugin.events.onChat(player, message).tag
  assert.deepEqual(['bad', '7', 'late', 'late'].map(say), ['cancel', 'allow', 'allow', 'allow'])
  take()
  for (const task of [1, 2, 3]) plugin.events.onTimer(task)
  assert.deepEqual(plain(take()).map(([call, level, line]) => [call, level, line.slice(0, 40)]), [['log', 'warn', 'what onChat returned came too late: it h']])
})

test('events that are told something else than the plugin thinks', async () => {
  const warned = async code => {
    const { plugin, take } = await run(`export default { ${code} }`)
    plugin.enable()
    return plain(take()).filter(([call]) => call === 'log').map(([, , line]) => line)
  }
  assert.deepEqual(await warned('onInteract(player, item, block) {}, onJoin(someone) {}, onChat: (player, message) => {}'), [
    'onInteract(player, item, block) is told other things, or in another order: onInteract(player, hand, item, block)',
  ])
  assert.deepEqual(await warned('onInteract: async (player, hand, held) => {}, onChat({ name }, message) {}, onJoin: function (p) {}, onQuit: () => {}'), [])
  assert.equal((await warned('onChat: async (message, player) => {}')).length, 1)
  assert.match((await warned('onCommand(player, command) {}, commands: { hi: () => "Hi" }'))[0], /`onPlayerCommand\(player, line\)` hears of every command/)
  assert.deepEqual(await warned("depend: ['bank'], join() {}, start() {}, stop() {}, onQuit() { this.stop() }, helper() {}"), [
    "`depend` beside `enable` is the plugin's own and nothing to the server: did you mean needs?",
    "`join` beside `enable` is the plugin's own and nothing to the server: did you mean onJoin?",
    "`start` beside `enable` is the plugin's own and nothing to the server: did you mean enable() { ... }?",
  ])
  assert.deepEqual(await warned("info: { name: 'Shop', depends: ['bank'], colour: 5 }, meta: 7, priority: 'high'"), [
    "`info` beside `enable` is the plugin's own and nothing to the server: did you mean name, needs, each by itself?",
    "`priority` beside `enable` is the plugin's own and nothing to the server: did you mean asked: 'first', for a plugin that forbids things? There are no priorities",
  ])
})

test('what needs only its name can be just that', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    content: { recipes: { name: 'a', cooking: 'beef', output: 'bone' }, sounds: { name: 'ding', files: new Uint8Array([1, 2]) } },
    onJoin(player) {
      server.giveItem(player, { id: 'bow', enchantments: ['power', { id: 'flame', level: 2 }] })
      server.giveItem(player, 'bow', { count: 2, lore: 'Old' })
      server.addEffect(player, 'speed', { duration: '1s' })
      try { server.giveItem(player, 'bow', { cuont: 2 }) } catch (error) { console.log(error.message) }
      try { server.giveItem(player, 'bow', 2, 3) } catch (error) { console.log(error.message) }
      try { server.setNameTag(player, '[VIP] ') } catch (error) { console.log(error.message) }
      try { server.dropItem(player.location, player.location) } catch (error) { console.log(error.message) }
      try { server.giveItem(player, { id: 'bow', enchantments: [5] }) } catch (error) { console.log(error.message) }
      server.dropItem(player.location, 'bow')
      server.dropItem(player, { id: 'bow', count: 2 })
      server.spawnEntity([1, 2, 3], 'pig', { NoAI: true })
      server.setBlock('stone', [1, 2, 3])
      player.teleport(1, 2.5, 3)
      server.setBlock(1, 2, 3, 'stone')
      server.dropItem(1, 2, 3, 'bow')
      server.spawnParticle('flame', 1, 2, 3, 5)
      player.giveItem({ id: 'bread', count: 2, lore: ['Old'] }, { name: 'Fresh', color: '#ff0000' })
      player.giveItem({ id: 'bread', count: 2, lore: ['Old'] }, 5)
      server.joinTeam('red', player)
      server.sendMessage('Hi', player)
      server.setScore('kills', player, 3)
      server.giveItem({ id: 'bread' }, player)
      try { server.sendMessage('Hi', 'you') } catch (error) { console.log(error.message) }
    },
  }`)
  assert.equal(plugin.content().recipes[0].input.val.ingredient, 'beef')
  assert.deepEqual(plain(plugin.content().sounds[0].files).length, 1)
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = plain(take()).filter(([call]) => call !== 'getPlayer')
  assert.deepEqual(calls[0][2].enchantments, [{ id: 'power', level: 1 }, { id: 'flame', level: 2 }])
  assert.deepEqual([calls[1][2].id, calls[1][2].count, calls[1][2].lore, calls[2][2].id, calls[2][2].duration], ['bow', 2, ['Old'], 'speed', 20])
  assert.match(calls[3][2], /^giveItem: item has "cuont", which means nothing there: did you mean count\?/)
  assert.equal(calls[4][2], "giveItem takes 2 values (player, item), not 4: { id: 'diamond', count: 5 } is one value")
  assert.equal(calls[5][2], 'setNameTag: tag is "[VIP] ", not an object with prefix, suffix, colour, hidden: did you mean { prefix: "[VIP] " }? (setNameTag takes player, tag)')
  assert.match(calls[6][2], /^dropItem: item has "\w+".*, which mean nothing there: .* \(dropItem takes item, /)
  assert.equal(calls[7][2], 'giveItem: item.enchantments[0] is 5, not an object with id, level')
  // The other way round, as elsewhere.
  assert.deepEqual(calls.slice(8, 10).map(([, item, at]) => [item.id, item.count, at.x]), [['bow', 1, player.location.x], ['bow', 2, player.location.x]])
  assert.deepEqual([calls[10][1], calls[10][2].y, calls[11][1].z, calls[11][2]], ['pig', 2, 3, 'stone'])
  // Three numbers are a place.
  const xyz = ({ x, y, z }) => [x, y, z]
  assert.deepEqual([calls[12][1], xyz(calls[12][2]), calls[13][0], xyz(calls[13][1]), calls[13][2], calls[14][1].id, xyz(calls[14][2])], [7, [1, 2.5, 3], 'setBlock', [1, 2, 3], 'stone', 'bow', [1, 2, 3]])
  const [particle] = calls.splice(15, 1)
  assert.deepEqual([particle[0], xyz(particle[2]), particle[3]], ['spawnParticle', [1, 2, 3], 5])
  // What more there is to say of an item stands beside it.
  assert.deepEqual(calls.slice(15, 17).map(([, , item]) => [item.count, item.name, item.lore]), [[2, 'Fresh', ['Old']], [5, undefined, ['Old']]])
  assert.match(calls[15][2].components, /dyed_color/)
  assert.deepEqual(calls.slice(17, 21).map(one => one.slice(0, 3)).map(([call, who, what]) => [call, who, what.id ?? what]), [['joinTeam', 'u', 'red'], ['sendMessage', 7, 'Hi'], ['setScore', 'u', 'kills'], ['giveItem', 7, 'bread']])
  assert.match(calls[21][2], /^sendMessage: player is "Hi", not a player or its id/)
})

test('some slots of many', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    onJoin(player) {
      server.setInventory(player, { 1: 'bread', 3: { id: 'iron_helmet', damage: 5 } })
      const kit = ['bread']
      kit[2] = 'bow'
      server.setInventory(player, kit)
      server.setInventory(player, [null, 'bow'])
      server.setInventory(player)
      for (const wrong of ['bow', { id: 'bow' }, { 5000: 'bow' }]) try { server.setInventory(player, wrong); console.log('no') } catch (error) { console.log(error.message) }
    },
  }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = plain(take())
  const ids = calls.slice(0, 4).map(([, , items]) => items.map(item => item?.id ?? null))
  assert.deepEqual(ids, [[null, 'bread', null, 'iron_helmet'], ['bread', null, 'bow'], [null, 'bow'], []])
  assert.equal(calls[0][2][3].damage, 5)
  assert.deepEqual(calls.slice(4).map(call => call[2].split(',')[0]), ['setInventory: items is "bow"', 'setInventory: items is { id }', 'setInventory: items is { 5000 }'])
})

test('what a call takes besides can be named', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    onJoin(player) {
      server.sendTitle(player, 'Go!', { stay: '2s' })
      server.spawnParticle('crit', player.location, { count: 5, spread: 1 })
      server.spawnParticle('crit', player, 5, 0.5)
      server.setEquipment(player, 'head', { item: { id: 'diamond', count: 2 }, dropChance: 1 })
      server.explode({ at: player, power: 2 })
      const wrongs = [
        () => server.sendTitle(player, 'Go!', { stay: '2s', fadein: 1 }), () => server.spawnParticle('crit', player, { amount: 5 }), () => server.setVelocity(player, 1),
        () => server.setEquipment(player, 'head', { item: 'diamond', count: 2 }), () => server.spawnNpc(player, { name: 'Bo', skin: { name: 'Steve' } }),
        () => server.spawnEntity({ type: 'pig', at: player }),
      ]
      for (const wrong of wrongs) try { wrong(); console.log('no') } catch (error) { console.log(error.message) }
    },
  }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = plain(take()).filter(([call]) => call !== 'getPlayer')
  const [at, wide] = [{ ...player.location }, w => ({ x: w, y: w, z: w })]
  assert.deepEqual(calls.slice(0, 5), [
    ['sendTitle', 7, 'Go!', '', 10, 40, 20],
    ['spawnParticle', 'crit', at, 5, wide(1), 0, null],
    ['spawnParticle', 'crit', at, 5, wide(0.5), 0, null],
    ['setEquipment', 7, 'head', { id: 'diamond', count: 2, lore: [], enchantments: [], damage: 0 }, 1],
    ['explode', at, 2, false, false, null],
  ])
  assert.deepEqual(calls.slice(5).map(call => call[2]), [
    'sendTitle takes no "fadein": did you mean fadeIn? What can be named there is subtitle, fadeIn, stay, fadeOut',
    'spawnParticle takes no "amount": did you mean count? What can be named there is count, spread, speed, only',
    'setVelocity: velocity is 1, not an object with x, y, z (setVelocity takes id, velocity)',
    'setEquipment: item has "item", which means nothing there: did you mean id? It can have id, count, name, lore, enchantments, damage, components',
    'spawnNpc: npc.skin is { name }, not one of default, player, custom, textures',
    'spawnEntity takes no "type": did you mean kind? What can be named there is kind, at, data',
  ])
})

test("the game's data", async () => {
  const { plugin, take } = await run(`import { itemData, server, snbt } from 'flint-plugin'
  export default {
    onJoin(player) {
      server.giveItem(player, { id: 'key', components: { custom_data: { door: 3, seen: true, none: null, big: 3e9, at: [1, 2.5], name: 'a "b"\\n' }, unbreakable: {} } })
      server.spawnEntity('pig', player.location, { NoAI: true })
      server.mergeEntityData(3, '{Silent:1b}')
    },
    onRespawn(player) {
      const data = snbt('{NoAI:1b,Pos:[1.5d,-60.0d],"od d":\\'say "x"\\',Items:[{Slot:0b,id:"minecraft:stone"}],u:[I;1,-2],long:9223372036854775807L,e:1.0E7f, w : word , }')
      console.log(JSON.stringify([data.NoAI, data.Pos, data['od d'], data.Items, data.u, String(data.long), data.e, data.w]))
      console.log(JSON.stringify([itemData({ id: 'key', components: '{"minecraft:custom_data":{door:3}}' }), itemData(undefined), itemData({ id: 'stick' })]))
      for (const wrong of ['{a:1', '{a}', '[1 2]', '"a', '{a:1}x', '']) try { console.log(snbt(wrong)) } catch (error) { console.log(error.message) }
    },
  }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const calls = take().filter(([call]) => call !== 'getPlayer')
  assert.equal(calls[0][2].components, '{"custom_data":{"door":3,"seen":true,"big":3000000000L,"at":[1,2.5],"name":"a \\"b\\"\\n"},"unbreakable":{}}')
  assert.deepEqual([calls[1][3], calls[2][2]], ['{"NoAI":true}', '{Silent:1b}'])
  plugin.events.onRespawn(player)
  assert.deepEqual(take().map(c => c[2]), [
    '[1,[1.5,-60],"say \\"x\\"",[{"Slot":0,"id":"minecraft:stone"}],[1,-2],"9223372036854775807",10000000,"word"]',
    '[{"door":3},{},{}]',
    'snbt: a , or } belongs at 4: {a:1>>>',
    'snbt: a : belongs at 2: {a>>>}',
    'snbt: a , or ] belongs at 3: [1 >>>2]',
    'snbt: a " belongs at 3: "a>>>',
    'snbt: nothing more belongs at 5: {a:1}>>>x',
    'snbt: a value belongs at 0: >>>',
  ])
})

test('settings', async () => {
  const kept = { 'homes.most': { tag: 'whole', val: 3n }, wait: { tag: 'time', val: 60 }, prices: { tag: 'numbers', val: [['dirt', 0.5]] }, 'kit-wait': { tag: 'time', val: 5 } }
  const { plugin, asked } = await run(
    `import { settings } from 'flint-plugin'
    export default {
      settings: {
        welcome: { toggle: true, about: 'Greet players who join.' },
        'homes.most': { whole: 3, least: 1, most: 20 },
        rate: { number: 1.5 },
        mode: { choice: ['easy', 'hard'] },
        token: { secret: true },
        wait: { time: '1m 1.5s' },
        rewards: ['say hi'],
        prices: { numbers: { dirt: 0.5 } },
        servers: { words: {} },
        lobby: { x: 0, y: 70.5, z: 0 },
        homes: { a: 'b' },
        kitWait: { time: 5 },
      },
      enable() { did(settings) },
      onSettingsChange(names) { did(names) },
    }`,
    { getSetting: name => kept[name] },
  )
  const named = plugin.info().settings
  assert.deepEqual(named[1], { name: 'homes.most', about: '', takes: { tag: 'whole', val: { initial: 3n, least: 1n, most: 20n } }, secret: false })
  assert.deepEqual(plain(named.filter((_, i) => i !== 1).map(s => [s.name, s.takes.val, s.secret])), [
    ['welcome', true, false],
    ['rate', { initial: 1.5 }, false],
    ['mode', { initial: 'easy', options: ['easy', 'hard'] }, false],
    ['token', '', true],
    ['wait', 1230, false],
    ['rewards', ['say hi'], false],
    ['prices', [['dirt', 0.5]], false],
    ['servers', [], false],
    ['lobby', [['x', 0], ['y', 70.5], ['z', 0]], false],
    ['homes', [['a', 'b']], false],
    ['kit-wait', 5, false],
  ])
  assert.equal(named[0].about, 'Greet players who join.')
  globalThis.did = settings => {
    assert.deepEqual([settings['homes.most'], settings.wait, settings.prices, settings.kitWait, 'kitWait' in settings], [3, 60, { dirt: 0.5 }, 5, true])
    assert.throws(() => settings.welcom, /names no setting "welcom", only welcome, homes.most/)
    asked.length = 0
    settings['homes.most'] = 5
    settings.mode = 'hard'
    settings.wait = '2s'
    settings.servers = { lobby: 'a:1' }
    settings.kitWait = 7
    assert.throws(() => (settings.welcome = 'yes'), /setSetting: value.toggle is "yes", not true or false/)
  }
  plugin.enable()
  globalThis.did = names => assert.deepEqual(names, ['wait', 'kitWait'])
  plugin.events.onSettingsChange(['wait', 'kit-wait'])
  delete globalThis.did
  assert.deepEqual(asked.map(a => a.slice(1)), [
    ['homes.most', { tag: 'whole', val: 5n }],
    ['mode', { tag: 'text', val: 'hard' }],
    ['wait', { tag: 'time', val: 40 }],
    ['servers', { tag: 'words', val: [['lobby', 'a:1']] }],
    ['kit-wait', { tag: 'time', val: 7 }],
  ])
  for (const [spec, said] of [
    [`{ whole: 3, last: 1 }`, /settings\['a'\] has "last", which means nothing there: it can have whole, about, least, most/],
    [`{ about: 'x' }`, /settings\['a'\] has to have one of toggle, whole.*words$/],
    [`{ type: 'number', min: 1 }`, /has to have one of toggle, whole.*words$/],
    [`{ default: 5, step: 1 }`, /has "step", which means nothing there: it can have whole, about, least, most$/],
    [`{ whole: 5, min: 1 }`, /has "min", which means nothing there: did you mean least\? It can have whole, about/],
    [`{ time: '5s', to: { x: 1, y: 2 } }`, /has "to", which means nothing there: it can have time, about$/],
    [`{ length: 5, title: 'x' }`, /\(Several settings under one name are written 'a.length': ...\)$/],
    [`{ time: 'soon' }`, /settings\['a'\] is "soon", not a time such as '30s'/],
  ]) await assert.rejects(run(`export default { settings: { a: ${spec} } }`), said)
})

test('settings as others write them', async () => {
  const { plugin } = await run(`export default { settings: {
    tax: { default: 0.05, min: 0, max: 1, description: 'Lost on the way' }, homes: { type: 'integer', default: 3, minimum: 1 }, share: { default: 1, max: 2.5 }, rate: { type: 'number', default: 2 },
    on: { type: 'boolean', default: true }, hi: { value: 'Hello' }, mode: { type: 'enum', values: ['a', 'b'], default: 'b' }, side: { options: ['x', 'y'] }, wait: { type: 'duration', default: '5s' },
    key: { type: 'password' }, worlds: { default: ['a'] }, prices: { bread: 5, ruby: 20 },
  } }`)
  const plain = value => JSON.parse(JSON.stringify(value, (_, one) => (typeof one === 'bigint' ? Number(one) : one)))
  const given = (tag, initial, least, most) => ({ tag, val: { initial, least, most } })
  assert.deepEqual(plugin.info().settings.map(({ name, about, takes, secret }) => [name, plain(takes), ...(about || secret ? [about || secret] : [])]), plain([
    ['tax', given('number', 0.05, 0, 1), 'Lost on the way'], ['homes', given('whole', 3, 1)], ['share', given('number', 1, undefined, 2.5)], ['rate', given('number', 2)],
    ['on', { tag: 'toggle', val: true }], ['hi', { tag: 'text', val: 'Hello' }], ['mode', { tag: 'choice', val: { initial: 'b', options: ['a', 'b'] } }], ['side', { tag: 'choice', val: { initial: 'x', options: ['x', 'y'] } }],
    ['wait', { tag: 'time', val: 100 }], ['key', { tag: 'text', val: '' }, true], ['worlds', { tag: 'texts', val: ['a'] }], ['prices', { tag: 'numbers', val: [['bread', 5], ['ruby', 20]] }],
  ]))
})

test('what places are asked', async () => {
  const { plugin, take } = await run(`import { dimensionId, server } from 'flint-plugin'
  const tell = (...what) => server.sendMessage(1, JSON.stringify(what))
  export default {
    onBlockBreak(player, pos) {
      const { location } = player
      tell(location.distance([1, 2, 5]), location.distance(pos), String(location.distance({ x: 1, y: 2, z: 7, dimension: 'nether' })), pos.distance(player))
      tell(location.offset(1, 0, 0), location.facing([1, 2, 9]), Math.round(location.direction().x))
      tell(pos.offset({ x: 0, y: 1, z: 0 }).next('up').next('west', 3), pos.center().offset(0, 1).block(), dimensionId(pos.next('up').dimension))
      server.setBlock(pos.next('up'), 'stone')
      for (const wrong of [() => location.distance('home'), () => pos.next('left')]) try { wrong() } catch (error) { tell(error.message) }
    },
  }`)
  plugin.enable()
  take()
  const [dimension, x, z] = [{ tag: 'overworld' }, 1, 3]
  const player = { id: 1, name: 'Steve', edition: 'java', location: { dimension, x, y: 2, z, yaw: 90, pitch: 0 } }
  plugin.events.onBlockBreak(player, { dimension, x, y: 2, z }, 'minecraft:stone')
  const asked = take()
  assert.deepEqual(asked.splice(3, 1), [['setBlock', { dimension, x, y: 3, z }, 'stone']])
  assert.deepEqual(asked.map(([, , text]) => JSON.parse(text)), [
    [2, 0, 'Infinity', 0],
    [{ dimension, x: 2, y: 2, z, yaw: 90, pitch: 0 }, { dimension, x, y: 2, z, yaw: 0, pitch: 0 }, -1],
    [{ dimension, x: -2, y: 4, z }, { dimension, x, y: 3, z }, 'minecraft:overworld'],
    ['distance: it takes a place, such as `player.location`, `{ x: 1, y: 64, z: 3 }` or `[1, 64, 3]`'],
    ['next: "left" is none of up, down, north, south, west, east'],
  ])
})

test('answers to events', async () => {
  const { plugin, take } = await run(`export default {
    onJoin() {},
    onBlockBreak: () => false,
    onBlockPlace: () => { throw new Error('oh') },
    onChat: (p, text) => ({ rewrite: text + '!' }),
    onQuit: () => 'nonsense',
    onEntityDeath: () => [].push('who'),
    onPickupItem: () => null,
    onDropItem: () => new Map(),
    onInteract: () => ({ cancel: true }),
    async onDeath() { return false },
  }`)
  const { events } = plugin
  plugin.enable()
  take()
  assert.equal(events.onJoin(player), 'heard')
  assert.equal(events.onBlockBreak(player), 'cancel')
  assert.equal(events.onBlockPlace(player), 'allow', 'a mistake stops nothing')
  assert.match(take()[0][2], /^onBlockPlace failed: Error: oh/)
  assert.deepEqual(events.onChat(player, 'a'), { tag: 'rewrite', val: 'a!' })
  // Who is named in it says the whole line.
  assert.deepEqual(events.onChat(player, player.name), { tag: 'rewrite', val: `${player.name}!` })
  const { plugin: line } = await run('export default { onChat: (player, text) => `[VIP] ${player.name}: ${text}` }')
  assert.deepEqual(line.events.onChat({ ...player }, 'hi'), { tag: 'format', val: `[VIP] ${player.name}: hi` })
  assert.equal(events.onQuit(player), 'heard')
  assert.match(take()[0][2], /what onQuit returns is a text, and nobody reads it: `onAnnounce/)
  // What comes out of `player => list.push(player)` was not meant as an answer.
  assert.deepEqual([events.onEntityDeath(), events.onPickupItem(), events.onDropItem(), take()], ['heard', 'allow', 'allow', []])
  assert.equal(events.onInteract(player), 'allow')
  assert.match(take()[0][2], /what onInteract returns/)
  assert.equal(events.onDeath(player, ''), 'heard', 'it was there at once')
  assert.equal(events.onSleep(player), 'unhandled', 'so that it is sent no more')
  assert.deepEqual([events.onLogin('a'), events.onComplete()], [{ tag: 'unhandled' }, undefined])
  await assert.rejects(run('export default { onJion() {} }'), /there is no event `onJion`: did you mean onJoin/)
  await assert.rejects(run('export default { onjoin() {} }'), /there is no event `onjoin`: did you mean onJoin\?/)
  await assert.rejects(run('export default { onPlayerJoin() {} }'), /there is no event `onPlayerJoin`: did you mean onJoin\?/)
  // As other servers call them, and all of them at once.
  await assert.rejects(run('export default { onPlayerLeave() {}, onTick() {} }'), /`onPlayerLeave`: did you mean onQuit\?\n.*`onTick`: did you mean every\(1, /)
  const { plugin: beside, take: told } = await run("export default { items: [{ name: 'ruby' }], enable() {} }")
  beside.enable()
  assert.match(told().find(([call]) => call === 'log')[2], /^nothing comes of `items` beside `enable`: what a plugin adds belongs in `content: \{ items: \[/)
  const { plugin: under, take: heard } = await run('import { server } from "flint-plugin"\nexport default { blocks: { ruby: {} }, items: { a: { price: 5 } }, enable() { server.log(this.items.a.price + "") } }')
  under.enable()
  assert.deepEqual(plain(heard()), [['log', 'warn', 'nothing comes of `blocks` beside `enable`: what a plugin adds belongs in `content: { blocks: { ... } }`'], ['log', 'info', '5']])
  await assert.rejects(run("import { server } from 'flint-plugin'\nexport default { enable() { server.registerCommand('a', () => {}) } }").then(({ plugin }) => plugin.enable()), /takes 1 value \(spec\), not 2: a command can stand beside/)
})

test('words that texts hold in braces', async () => {
  const { plugin, take } = await run(`import { fillIn } from 'flint-plugin'
    export default {
      words: {
        balance: { description: 'their coins', say: player => player && 30 },
        richest: (player, detail) => detail === '1' ? '{player}' : undefined,
        broken: () => { throw new Error('oh') },
      },
      onChat: (player, text) => ({ rewrite: fillIn(text, player) }),
      onWord: (word, detail) => word === 'test.other' ? word + detail : null,
    }`, { fillIn: text => text.replaceAll('{player}', 'Steve') })
  const { events } = plugin
  plugin.enable()
  assert.deepEqual(take().filter(c => c[0] === 'registerWord'), [
    ['registerWord', { name: 'test.balance', description: 'their coins' }],
    ['registerWord', { name: 'test.richest', description: '' }],
    ['registerWord', { name: 'test.broken', description: '' }],
  ])
  assert.deepEqual([events.onWord('test.balance', '', player), events.onWord('test.balance', '', undefined)], ['30', undefined])
  assert.deepEqual([events.onWord('test.other', '1'), events.onWord('test.none', '')], ['test.other1', undefined])
  const filled = text => events.onChat(player, text).val
  assert.equal(filled('{player}: {test.balance}, {{test.balance}} {test.other} {'), 'Steve: 30, {30} {test.other} {')
  assert.equal(filled('{test.richest:1} {test.richest:2|nobody} {test.richest}.'), '{player} nobody .', 'no words come out of words')
  take()
  assert.equal(filled('{test.broken|?}'), '?')
  assert.match(take()[0][2], /^the word test.broken failed: Error: oh/)
  await assert.rejects(run('export default { words: { a: {} } }'), /words.a has no `say`/)
})

test('jobs for other cores', async () => {
  const source = `import { job, sleep } from 'flint-plugin'
    const told = part => console.log('told', part)
    export default {
      jobs: {
        sum({ upto }, { progress }) {
          let sum = 0
          for (let i = 1; i <= upto; i++) sum += i
          progress(['ä', sum])
          return { sum }
        },
        turned: bytes => bytes.reverse(),
        async later(input) { return [await input] },
        never: () => sleep(5),
        fails() { throw new TypeError('no luck') },
      },
      async onJoin() { console.log(await job('sum', { upto: 4 }, told)) },
      async onQuit() { console.log(await job('turned', new Uint8Array([1, 2, 3])), await job('later')) },
      async onSleep() { await job('fails') },
      async onWake() { const work = job('never'); work.stop(); work.stop(); console.log('stopped', await work) },
    }`
  let number = 0
  const { plugin, take } = await run(source, { startJob: () => ++number, cancelJob: true })
  const { events } = plugin
  plugin.enable()
  const logged = () => take().filter(c => c[0] === 'log').map(c => c[2])
  // Does what was asked for as Flint would: in another copy of the plugin.
  const work = async () => {
    const [, name, input] = take().find(c => c[0] === 'startJob')
    const copy = await run(source, { jobProgress: part => events.onJobProgress(number, name, part) })
    const end = copy.plugin.events.runJob(name, input)
    assert.equal(events.onJobDone(number, name, end.tag === 'done' ? { tag: 'ok', val: end.val } : { tag: 'err', val: end.val }), 'heard')
  }
  events.onJoin(player)
  await work()
  assert.deepEqual(logged(), ['told ["ä",10]', '{"sum":10}'])
  events.onQuit(player)
  await work()
  await work()
  assert.deepEqual(logged(), ['[3,2,1] [null]'])
  events.onSleep(player)
  await work()
  assert.match(logged()[0], /^onSleep failed: Error: the job fails: TypeError: no luck/)
  events.onWake(player)
  assert.deepEqual(take().map(c => [c[0], c[1]]), [['startJob', 'never'], ['cancelJob', number], ['log', 'info']])
  assert.match(events.runJob('never', new Uint8Array()).val, /does not come in a job/)
  assert.deepEqual([events.runJob('other', new Uint8Array()), events.onJobDone(99, 'other', { tag: 'err', val: '' })], [{ tag: 'unhandled' }, 'heard'])
  await assert.rejects(run('export default { jobs: { a: 1 } }'), /jobs.a has to be a function/)
})

test('land of a plugin of its own', async () => {
  const wanted = { world: 'a:b', land: 'hills', seed: 7n, x: -1, z: 2, minY: -64, height: 384 }
  const { plugin } = await run(`import { Dice, Noise } from 'flint-plugin'
    export default {
      land: {
        hills(chunk) {
          for (const [x, z] of chunk.columns()) chunk.fill(x, z, -Infinity, -60, 'stone')
          chunk.fillBox([-3, 10, 60], [30.5, 8, 46], 'bricks')
          chunk.set(-16, 20, 32, 'gold_block')
          chunk.set(16, 20, 32, 'gold_block')
          chunk.set(-16, 20, 32, 'air')
          chunk.contents(-3, 9, 46, { LootTable: 'x' })
          chunk.biome(-1, 47, 1)
          chunk.biomeAt(-16, -64, 32, 2)
          chunk.dress()
          console.log(chunk.top(-3, 46), chunk.top(-16, 32), chunk.get(-1, -60, 40), chunk.get(0, 0, 0))
        },
        numbers(chunk) {
          chunk.set(0, 0, 0, new Noise((1n << 40n) | 99n, 3).at3(1.25, -7.5, 1000.125).toFixed(12))
          const dice = new Dice(-1n, 3, -4, 9)
          chunk.set(0, 0, 0, [dice.throw(), dice.throw(), dice.throw()].join())
        },
        remembered(chunk) {
          // Places near and far, on a plane and off it, in no order: what the noise remembers of others makes no difference.
          const kept = new Noise(7n, 3)
          for (let i = 0; i < 3000; i++) {
            const [x, y, z] = [((i * 37) % 101) / 7 - 5, i % 3 ? (i % 29) / 5 - 2 : 0, ((i * 53) % 97) / 9]
            const [a, b] = [kept.at3(x, y, z), new Noise(7n, 3).at3(x, y, z)]
            if (a !== b || (y === 0 && a !== kept.at(x, z))) throw new Error('other noise at ' + [x, y, z])
          }
          // A column is a box one block wide.
          chunk.fill(-9, 40, 80.5, -70, 'dirt')
          for (let y = -64; y <= 80; y++) if (chunk.get(-9, y, 40) !== 'dirt') throw new Error('no dirt at ' + y)
          chunk.fill(-9, 40, 500, 70, 'air')
          chunk.fill(-8, 40, 400, 500, 'dirt')
          chunk.fill(0, 40, 0, 5, 'dirt')
          chunk.fill(-0.5, 40, 0, 5, 'dirt')
        },
        async later() {},
        wrong(chunk) { chunk.set(0, 0, 0, 7) },
      },
    }`)
  const make = land => plugin.events.makeChunk({ ...wanted, land })
  const { tag, val } = make('hills')
  assert.deepEqual([tag, val.palette, val.dressed, val.contents], ['made', ['minecraft:air', 'stone', 'bricks', 'gold_block'], true, [[(9 + 64) * 256 + 14 * 16 + 13, '{"LootTable":"x"}']]])
  assert.deepEqual([val.blocks.length, val.blocks[4 * 256 + 255], val.blocks[5 * 256], val.blocks[74 * 256 + 14 * 16 + 13]], [85 * 256, 1, 0, 2])
  assert.deepEqual([val.biomes.length, val.biomes[0], val.biomes[15], val.biomes[16], val.biomes[31]], [96 * 16, 2, 1, 0, 1])
  // The Rust SDK's tests have the same numbers.
  assert.deepEqual(make('numbers').val.palette.slice(1), ['-0.156054760729', '3256867271,1349137909,1475694183'])
  const kept = make('remembered').val
  assert.deepEqual([kept.palette, kept.blocks.length, kept.blocks.filter(b => b).length], [['minecraft:air', 'dirt'], 145 * 256, 134 + 6])
  assert.match(make('later').val, /cannot be `async`/)
  assert.match(make('wrong').val, /a block is a text such as 'stone', not 7/)
  assert.match(make('sea').val, /there is no land.sea, only hills, numbers, remembered, later, wrong/)
  assert.deepEqual((await run('export default {}')).plugin.events.makeChunk(wanted), { tag: 'unhandled' })
  assert.equal((await run('export default { land: chunk => chunk.set(-1, 0, 32, chunk.land) }')).plugin.events.makeChunk(wanted).val.palette[1], 'hills')
  await assert.rejects(run('export default { land: { a: 1 } }'), /land.a has to be a function/)
})

test('areas of blocks', async () => {
  const placed = []
  const { plugin, take } = await run(`import { Area } from 'flint-plugin'
    export default { enable() {
    const a = new Area(3, 2, 4)
    a.set(2, 1, 3, 'stone'); a.set(3, 0, 0, 'dirt')
    console.log(a.blocks.length, a.blocks[23], a.get(2, 1, 3), a.get(9, 0, 0) === '', a.palette.length)
    a.setData(1, 0, 0, '{a:1}'); a.setData(1, 0, 0, '{a:2}')
    const air = a.kind('air')
    a.fillWith((x, y, z, now) => (x === 1 ? now : air))
    console.log(a.dataAt(1, 0, 0), a.data.length, a.get(0, 0, 0))
    const b = a.copy()
    b.fill('minecraft:stone')
    console.log(b.data.length, a.data.length, JSON.stringify(b.count()))
    b.set(0, 0, 0, 'minecraft:oak_stairs[facing=east]'); b.set(1, 0, 0, 'minecraft:oak_stairs[facing=west]')
    console.log(b.copy().replace('oak_stairs', 'glass'), b.replace('oak_stairs[facing=west]', 'glass'), b.get(1, 0, 0), b.replace('dirt', 'glass'), b.replace('glass', 'dirt'))
    console.log(Area.read({ x: 0, y: 0, z: 0 }, { x: 1, y: 0, z: 0 }).get(1, 0, 0), b.place({ x: 1, y: 2, z: 3 }, { turn: 'right' }))
    } }`, {
    readBlocks: () => ({ width: 2, height: 1, depth: 1, palette: ['a', 'b'], blocks: new Uint16Array([0, 1]), data: [] }),
    setBlocks: (at, area, how) => (placed.push([at, area.width, how, area.blocks.constructor.name]), 5),
  })
  plugin.enable()
  const said = take().filter(c => c[0] === 'log').map(c => c[2])
  assert.deepEqual(said, ['24 1 minecraft:stone true 2', '{a:2} 1 minecraft:air', '0 1 [["minecraft:stone",24]]', '2 1 minecraft:glass 0 1', 'b 5'])
  assert.deepEqual(placed, [[{ dimension: { tag: 'overworld' }, x: 1, y: 2, z: 3 }, 3, { turn: 'right', mirror: 'none', updates: false }, 'Uint16Array']])
})

test('web sockets and TCP lines', async () => {
  let line = 0
  const { plugin, take } = await run(
    `import { tcp } from 'flint-plugin'
    export default {
      enable() {
        const socket = new WebSocket('wss://chat/', { headers: { a: 'b' } })
        socket.onopen = () => socket.send('hello')
        socket.onmessage = ({ data }) => console.log('said', data, socket.readyState)
        socket.addEventListener('error', ({ message }) => console.log('broken', message))
        socket.onclose = ({ code, reason, wasClean }) => console.log('closed', code, reason, wasClean, socket.readyState)
        tcp.listen(8192, async line => {
          line.send('who is there?\\n')
          const name = await line.readLine()
          const [length] = await line.read(1)
          const rest = await line.read(length)
          console.log(name, rest, line.address, line.port, await line.read(), await line.readLine(), line.closed)
        })
      },
      async onJoin() {
        const line = await tcp.connect('db', 3306, { tls: true })
        line.send(new Uint8Array([1, 2]))
        line.close()
        await tcp.connect('nowhere', 1)
      },
      onTcp: (line, event) => console.log('not one of the SDK', line, event.tag),
    }`,
    { socketOpen: () => 5, tcpConnect: () => ++line },
  )
  const { events } = plugin
  const logged = () => take().filter(c => c[0] === 'log').map(c => c.slice(1).join(' '))
  const bytes = (...all) => ({ tag: 'data', val: new Uint8Array(all) })
  plugin.enable()
  assert.deepEqual(take(), [['socketOpen', 'wss://chat/', [['a', 'b']]], ['tcpListen', 8192]])
  assert.equal(events.onSocket(5, { tag: 'open' }), 'heard')
  assert.deepEqual(take(), [['socketSend', 5, { tag: 'text', val: 'hello' }]])
  events.onSocket(5, { tag: 'message', val: { tag: 'text', val: 'good day' } })
  events.onSocket(5, { tag: 'message', val: { tag: 'data', val: new Uint8Array([7]) } })
  events.onSocket(5, { tag: 'closed', val: { code: 1006, reason: 'gone' } })
  assert.deepEqual(logged(), ['info said good day 1', 'info said [7] 1', 'info broken gone', 'info closed 1006 gone false 3'])

  assert.equal(events.onTcp(70, { tag: 'caller', val: { port: 8192, address: '203.0.113.7' } }), 'heard')
  assert.deepEqual(take().map(c => [c[0], c[1], Buffer.from(c[2]).toString()]), [['tcpSend', 70, 'who is there?\n']])
  // In pieces of any size.
  events.onTcp(70, bytes(66, 111))
  events.onTcp(70, bytes(98, 13, 10, 3, 1))
  events.onTcp(70, bytes(2, 3, 9))
  assert.deepEqual(logged(), [])
  events.onTcp(70, { tag: 'closed', val: 'broken off' })
  assert.deepEqual(logged(), ['info Bob [1,2,3] 203.0.113.7 8192 [9] undefined broken off'])

  events.onJoin(player)
  assert.deepEqual(take(), [['tcpConnect', 'db', 3306, true]])
  events.onTcp(1, { tag: 'open' })
  assert.deepEqual(take(), [['tcpSend', 1, new Uint8Array([1, 2])], ['tcpClose', 1], ['tcpConnect', 'nowhere', 1, false]])
  events.onTcp(1, { tag: 'closed', val: '' })
  events.onTcp(2, { tag: 'closed', val: 'nobody answers' })
  assert.match(logged().join(), /nowhere:1: nobody answers/)
  events.onTcp(9, { tag: 'open' })
  assert.deepEqual(logged(), ['info not one of the SDK 9 open'])
})

test('what is to be done later may be said before the plugin runs', async () => {
  const { plugin, asked, take } = await run(
    `import { after, cancel, every, storage } from 'flint-plugin'
    const clock = every('1s', () => { console.log('tick'); cancel(clock) })
    const never = after(5, () => console.log('never'))
    cancel(never)
    setTimeout(word => console.log(word), 100, 'boom')
    export default {
      settings: { radius: 5 },
      enable() { console.log(this.settings.radius) },
      onJoin() { cancel(clock) },
      onQuit() { storage.set('a', 1) },
    }`,
    { getSetting: () => ({ tag: 'whole', val: 7n }) },
  )
  assert.deepEqual(asked, [])
  plugin.enable()
  assert.deepEqual(take(), [['schedule', 20, 20], ['schedule', 2, 0], ['getSetting', 'radius'], ['log', 'info', '7']])
  plugin.events.onTimer(2)
  plugin.events.onTimer(1)
  plugin.events.onJoin({ id: 1 })
  assert.deepEqual(take(), [['log', 'info', 'boom'], ['log', 'info', 'tick'], ['cancelTask', 1]])
  await assert.rejects(run("import { storage } from 'flint-plugin'\nconst all = storage.get('homes')\nexport default { enable() {} }"), /storage.get was called before the plugin runs.*At the top can stand `storage.homes/)
})

test('the tables of a database can be made at the top of a file', async () => {
  const { plugin, asked, take } = await run(
    `import { db } from 'flint-plugin'
    db.batch('CREATE TABLE a (b)')
    db.run('INSERT INTO a VALUES (?)', 'x')
    export function enable() { console.log(db.run('DELETE FROM a')) }`,
    { dbExecute: () => 3n },
  )
  assert.deepEqual(asked, [])
  plugin.enable()
  assert.deepEqual(plain(take().map(([call, said, more]) => [call, said, call === 'dbExecute' ? more.length : more])), [
    ['dbBatch', 'CREATE TABLE a (b)', undefined],
    ['dbExecute', 'INSERT INTO a VALUES (?)', 1],
    ['dbExecute', 'DELETE FROM a', 0],
    ['log', 'info', '3'],
  ].map(one => plain(one)))
  await assert.rejects(run("import { db } from 'flint-plugin'\nconst all = db.all('SELECT 1')\nexport function enable() {}"), /server.dbQuery was called before the plugin runs/)
})

test('settings that the file calls by its own name for them', async () => {
  const { plugin, take } = await run(
    `import { after } from 'flint-plugin'
    const later = after(5, () => {})
    later.cancel()
    export const settings = { radius: 5, headStart: { type: 'number', default: 30 } }
    export function enable() {
      console.log(settings.radius, settings.headStart * 2)
      settings.radius = 9
    }
    export function onDamage(player, amount) { amount.cancel() }`,
    { getSetting: name => (name === 'radius' ? { tag: 'whole', val: 7n } : { tag: 'number', val: 1.5 }) },
  )
  assert.deepEqual(plain(plugin.info().settings.map(({ name, takes }) => [name, takes.tag])), [['radius', 'whole'], ['head-start', 'number']])
  plugin.enable()
  const [said, [call, name, { val }]] = take().slice(-2)
  assert.deepEqual([said[2], call, name, Number(val)], ['7 3', 'setSetting', 'radius', 9])
  plugin.events.onDamage(player, 2.5, 'fall', undefined)
  assert.match(plain(take()).at(-1)[2], /2.5.cancel\(\): only what `after` and `every` gave can be cancelled like that/)
})

test('waiting for ticks, forms and the web', async () => {
  let form = 0
  const { plugin, take } = await run(
    `import { after, ask, cancel, every, server, sleep } from 'flint-plugin'
    export default {
      async enable() {
        console.log('a')
        await sleep(20)
        console.log('b')
        const task = every('0.25s', () => { console.log('again'); task.cancel() })
      },
      async onJoin(player) {
        console.log('form', await ask(player, { input: { title: 'T', fields: [{ text: { label: 'L' } }, { toggle: { label: 'S' } }] } }))
      },
      async onRespawn() {
        const all = await Promise.allSettled([fetch('https://a/'), fetch('https://b/', { method: 'post', body: { x: 1 } }).then(r => r.json())])
        console.log(all.map(one => one.value?.status ?? one.value ?? one.reason.message))
      },
      onWake() { Promise.reject(new Error('nobody listens')) },
    }`,
    { showForm: () => ++form, httpSend: ({ url }) => (url === 'https://a/' ? 1 : 2) },
  )
  const { events } = plugin
  const logged = () => take().filter(c => c[0] === 'log').map(c => c[2])
  plugin.enable()
  assert.deepEqual(logged(), ['a'])
  assert.equal(events.onTimer(1), 'heard')
  assert.deepEqual(logged(), ['b'])
  events.onTimer(2)
  assert.deepEqual(take().map(c => c.slice(0, 3)), [['log', 'info', 'again'], ['cancelTask', 2]])
  events.onTimer(2)
  assert.deepEqual(logged(), [])

  events.onJoin(player)
  assert.deepEqual(take()[0][2].val.fields[0], { tag: 'text', val: { label: 'L', placeholder: '', initial: '', maxLength: 64 } })
  events.onFormResponse(player, 1, { tag: 'values', val: [{ tag: 'text', val: 'x' }, { tag: 'toggle', val: true }, { tag: 'empty' }, { tag: 'choice', val: 2 }, { tag: 'number', val: 0.5 }] })
  assert.deepEqual(logged(), ['form ["x",true,null,2,0.5]'])
  events.onJoin(player)
  events.onQuit(player)
  assert.deepEqual(logged(), ['form undefined'], 'whoever leaves answers nothing')

  events.onRespawn(player)
  const sent = take().filter(c => c[0] === 'httpSend').map(c => c[1])
  assert.deepEqual([sent[1].method, sent[0].headers, Buffer.from(sent[1].body).toString()], ['POST', [], '{"x":1}'])
  events.onHttpResponse(2, { tag: 'ok', val: { status: 200, headers: [['A', 'b']], body: new TextEncoder().encode('{"y":"é"}') } })
  assert.deepEqual(logged(), [])
  events.onHttpResponse(1, { tag: 'err', val: 'no such host' })
  assert.deepEqual(logged(), ['["https://a/: no such host",{"y":"é"}]'])
  events.onWake(player)
  assert.match(logged()[0], /^onWake failed: Error: nobody listens/)
})

test('what an item can have stands beside its name', async () => {
  const { plugin, take } = await run(`export default {
    onJoin(player) {
      const gives = item => { try { player.giveItem(item) } catch (error) { console.log(error.message) } }
      gives({ id: 'leather_boots', color: '#ff0000', unbreakable: true, glow: false, count: 2 })
      gives({ id: 'potion', potion: 'strength', 'max-stack-size': 16, customModelData: 7, hideTooltip: true, unbreakable: false })
      gives({ id: 'stone', customData: { a: 1 }, components: { rarity: 'epic' } })
      gives({ id: 'stone', color: 5, components: ' {"minecraft:lore":[]} ' })
      gives({ id: 'stone', color: 5, components: '{}' })
      gives({ id: 'player_head', owner: 'Steve', attributes: [{ type: 'armor' }], rarity: 'rare' })
      for (const odd of [{ color: 'rouge' }, { flags: ['HIDE_ENCHANTS'] }, { data: 5 }, { texture: 'ruby.png' }, { attributes: { armor: 5 } }, { colours: 1 }]) gives({ id: 'stone', ...odd })
    },
  }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const all = plain(take())
  assert.deepEqual(all.filter(([call]) => call === 'giveItem').map(([, , { count, components }]) => [count, components]), [
    [2, '{"minecraft:dyed_color":16711680,"minecraft:unbreakable":{},"minecraft:enchantment_glint_override":false}'],
    [1, '{"minecraft:potion_contents":{"potion":"strength"},"minecraft:max_stack_size":16,"minecraft:custom_model_data":{"floats":[7]},"minecraft:tooltip_display":{"hide_tooltip":true}}'],
    [1, '{"rarity":"epic","minecraft:custom_data":{"a":1}}'],
    [1, '{"minecraft:lore":[],"minecraft:dyed_color":5}'],
    [1, '{"minecraft:dyed_color":5}'],
    [1, '{"minecraft:profile":"Steve","minecraft:attribute_modifiers":[{"type":"armor"}],"minecraft:rarity":"rare"}'],
  ])
  const said = all.filter(([call]) => call === 'log').map(([, , line]) => line)
  const hints = ['components: {"dyed_color"', 'components: {"tooltip_display"', 'components: {"custom_data"', 'components: {"item_model"', 'components: {"attribute_modifiers"', '"colours", which means nothing']
  assert.equal(said.length, hints.length)
  hints.forEach((hint, i) => assert.ok(said[i].includes(hint), said[i]))
})

test('colours by their names, what a camera looks at, the middle of a border', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    onJoin(player) {
      const says = call => { try { call() } catch (error) { console.log(error.message) } }
      player.fadeScreen('black', 1, 2, 3)
      player.fadeScreen('Light Blue', 1, 2, 3)
      player.fadeScreen('#ff8800', 1, 2, 3)
      says(() => player.fadeScreen('rouge', 1, 2, 3))
      player.giveItem({ id: 'leather_boots', color: 'red' })
      player.giveItem({ id: 'leather_boots', color: 'dark_red' })
      player.moveCamera([{ at: [0, 64, 0], lookAt: [0, 64, 10] }, { at: { x: 1, y: 80, z: 2 }, lookAt: player, ticks: '1s' }])
      says(() => player.moveCamera([{ position: [0, 64, 0] }]))
      server.setBorder('overworld', { center: [10, -20], size: 100 })
      server.setBorder('overworld', { center: player, size: 100 })
      says(() => server.placeTemplate('house', [0, 64, 0], { rotation: 90 }))
      for (const turn of [90, -90, '180', 360, 'left']) server.placeTemplate('house', [0, 64, 0], { turn })
      says(() => server.placeTemplate('house', [0, 64, 0], { turn: 45 }))
    },
  }`)
  plugin.enable()
  plugin.events.onJoin({ ...player, location: { dimension: { tag: 'nether' }, x: 1, y: 70, z: 2, yaw: 0, pitch: 0 } })
  const all = plain(take())
  const of = wanted => all.filter(([call]) => call === wanted).map(([, ...values]) => values)
  assert.deepEqual(of('fadeScreen').map(([, color]) => color), [0, 0x3ab3da, 0xff8800])
  assert.deepEqual(of('giveItem').map(([, { components }]) => components), ['{"minecraft:dyed_color":11546150}', '{"minecraft:dyed_color":11141120}'])
  const [[, [first, second]]] = of('moveCamera')
  assert.deepEqual([first.at.yaw, first.at.pitch], [0, 0])
  assert.deepEqual([second.at.dimension, second.at.pitch, second.ticks], [{ tag: 'nether' }, 90, 20])
  assert.deepEqual(of('setBorder').map(([, { centerX, centerZ, size }]) => [centerX, centerZ, size]), [[10, -20, 100], [1, 2, 100]])
  assert.deepEqual(of('placeTemplate').map(values => values.at(-1).turn), ['right', 'left', 'around', 'none', 'left'])
  const said = of('log').map(([, line]) => line)
  const hints = [`fadeScreen: color is "rouge", not a colour: 'red', '#ff8800' or 0xff8800`, 'did you mean at?', 'did you mean turn?', 'one of none, right, around, left']
  assert.equal(said.length, hints.length, said.join('\n'))
  hints.forEach((hint, i) => assert.ok(said[i].includes(hint), said[i]))
})

test('people and texts that a plugin has standing around', async () => {
  const at = { dimension: { tag: 'overworld' }, x: 10, y: 64, z: -3, yaw: 90, pitch: 0 }
  const [inPlay, there] = [new Set(['nether']), new Map()]
  let ids = 20
  const timers = []
  const spawn = (...values) => (there.set(++ids, values), ids)
  const { plugin, take } = await run(`let kills = 0
  export default {
    npcs: {
      keeper: { at: { x: 10, y: 64, z: -3, yaw: 90 }, name: 'Otto', skin: { player: 'Steve' }, watches: 8, holds: 'bread', onClick(player, npc) { player.sendMessage('Hi from ' + npc.id); return player } },
      guard: { at: [10.5, 64, 3], equipment: { head: 'iron_helmet' }, onHit: ({ player, npc }) => player.sendMessage('Ouch ' + npc.id), onSpawn: npc => console.log('here', npc.id) },
      devil: { at: [0, 64, 0, 'nether'] },
    },
    holograms: {
      welcome: { at: [0, 66, 0, 'nether'], text: ['Welcome', 'here'], scale: 2 },
      best: { at: [0, 65, 0, 'nether'], text: () => ['Best', kills], every: '1s' },
    },
    onWake() { kills++ },
  }`, {
    isInPlay: pos => inPlay.has(pos.dimension.tag),
    getEntity: id => (there.has(id) ? { id, kind: 'minecraft:mannequin' } : undefined),
    spawnNpc: spawn, spawnEntity: spawn, schedule: each => (timers.push(each), 70 + timers.length),
  })
  plugin.enable()
  const asked = () => plain(take()).filter(([call]) => !['isInPlay', 'getEntity'].includes(call))
  // (Who stands where nobody is comes later.)
  assert.deepEqual(asked().map(([call, ...values]) => [call, call === 'spawnEntity' ? values.at(-1) : call === 'spawnNpc' ? values[0].dimension.tag : values[0]]), [
    ['spawnNpc', 'nether'], ['setSaved', 21],
    ['spawnEntity', '{"billboard":"center","scale":2,"text":"Welcome\\nhere"}'], ['setSaved', 22],
    ['spawnEntity', '{"billboard":"center","text":"Best\\n0"}'], ['setSaved', 23], ['schedule', 20], ['schedule', 20],
  ])
  // Their place comes into play. (Whole numbers are the middle of that block.)
  inPlay.add('overworld')
  const check = () => plugin.events.onTimer(70 + timers.length)
  assert.equal(timers.at(-1), 20)
  check()
  assert.deepEqual(asked().map(([call, ...values]) => [call, ...(call === 'spawnNpc' ? [values[0].x, values[0].z, values[0].yaw, values[1].name] : values)].slice(0, 5)), [
    ['spawnNpc', 10.5, -2.5, 90, 'Otto'], ['setEquipment', 24, 'main-hand', { id: 'bread', count: 1, damage: 0, enchantments: [], lore: [] }, null], ['setSaved', 24, false],
    ['spawnNpc', 10.5, 3.5, 0, undefined], ['setEquipment', 25, 'head', { id: 'iron_helmet', count: 1, damage: 0, enchantments: [], lore: [] }, null], ['setSaved', 25, false], ['log', 'info', 'here 25'],
  ])
  check()
  assert.deepEqual(asked(), [])
  // A click is told once and with whom it was, and what comes of it answers nothing.
  for (const [entity, hand] of [[24, 'main-hand'], [24, 'off-hand'], [25, 'main-hand']]) assert.notEqual(plugin.events.onInteractEntity(player, { id: entity }, hand), 'cancel')
  for (const target of [{ id: 24 }, { id: 25 }, undefined]) plugin.events.onBlow(player, { target, charge: 1 })
  assert.deepEqual(asked(), [['sendMessage', 7, 'Hi from 24'], ['sendMessage', 7, 'Ouch 25']])
  // A text is asked for again, and changed if it is another one.
  plugin.events.onTimer(71)
  plugin.events.onWake(player)
  plugin.events.onTimer(71)
  assert.deepEqual(asked(), [['mergeEntityData', 23, '{"text":"Best\\n1"}']])
  // Who is gone, with their chunk or by somebody's hand, comes back.
  there.clear()
  check()
  assert.equal(asked().filter(([call]) => /^spawn/.test(call)).length, 5)
  const wrong = async (what, said) => assert.rejects(run(`export default { ${what} }`), error => (assert.ok(error.message.includes(said), error.message), true))
  await wrong("npcs: { a: { name: 'A' } }", 'npcs.a has no `at`')
  await wrong("npcs: { a: { at: [0, 0, 0], colour: 1 } }", 'npcs.a has "colour"')
  await wrong("npcs: { a: { at: [0, 0, 0], onEat() {} } }", 'npcs.a has a function "onEat", and nobody calls it there: it can have onClick, onHit, onSpawn')
  await wrong("holograms: { a: { at: [0, 0, 0] } }", 'holograms.a has no `text`')
})

test('a question and a menu with no more than a title and what is in them', async () => {
  const { plugin, take } = await run(`import { ask, openMenu } from 'flint-plugin'
  export default {
    onJoin(player) {
      player.ask('Sure?')
      player.ask('Sure?', { yes: 'Join', no: 'No' })
      ask(player, 'Where to?', ['Home', 'Spawn'])
      player.ask('Sure?', { body: 'It costs 5' })
      player.openMenu('Shop', ['bread', 'apple'])
      player.openMenu('Shop', { 13: 'bread' }, () => {})
      openMenu(player, 'Shop', 2, ['bread'])
      openMenu(player, 'Shop', { rows: 3, items: ['bread'] })
    },
  }`, { showForm: () => 1, showMenu: () => 1 })
  plugin.enable()
  plugin.events.onJoin(player)
  const all = plain(take())
  assert.deepEqual(all.filter(([call]) => call === 'showForm').map(([, , { tag, val }]) => [tag, val.title, val.body, val.yes ?? val.buttons, val.no]), [
    ['confirm', 'Sure?', '', 'Yes', 'No'], ['confirm', 'Sure?', '', 'Join', 'No'], ['buttons', 'Where to?', '', ['Home', 'Spawn'], undefined], ['confirm', 'Sure?', 'It costs 5', 'Yes', 'No'],
  ])
  assert.deepEqual(all.filter(([call]) => call === 'showMenu').map(([, , { title, rows, items }]) => [title, rows, items.map(({ slot, item }) => [slot, item.id])]), [
    ['Shop', 1, [[0, 'bread'], [1, 'apple']]], ['Shop', 2, [[13, 'bread']]], ['Shop', 2, [[0, 'bread']]], ['Shop', 3, [[0, 'bread']]],
  ])
})

test('words as the game has them', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  const yes = { text: '[yes]', color: 'green', bold: true, click_event: { action: 'run_command', command: '/yes' }, hover_event: { action: 'show_text', value: { text: 'Go', color: 'gold' } } }
  export default {
    onJoin(player) {
      player.sendMessage({ text: 'Hi ', color: '#eb7010', extra: ['there ', { text: 'you', color: 'aqua', italic: true }] })
      player.sendMessage({ text: 'Will you? ', extra: [yes] })
      player.sendMessage(['Will you? ', { text: '[rules]', clickEvent: { action: 'open_url', value: 'https://example.org' } }])
      player.sendMessage([{ text: '[no]', color: 'red', click: '/no' }, ' or'])
      server.sendParts(player, ['Well? ', yes, { text: '[write]', click: { suggestCommand: '/msg' } }])
      server.broadcast(['one', 'two'])
      server.broadcast({ text: 'all', color: 'dark_red' })
      player.sendTitle({ text: 'Boss', color: 'darkPurple' }, 'here')
      player.giveItem({ id: 'stick', name: { text: 'Wand', color: 'gold' }, lore: [{ text: 'old', italic: true }, 'thing'] })
      player.sendMessage({ text: 5, x: 1 })
    },
    commands: {
      ask: () => yes,
      say: () => ({ text: 'said', color: 'red' }),
      wrong: ({ player }) => player.sendMessage({ text: 'x', click_event: { action: 'change_page', value: '2' } }),
      colour: ({ player }) => player.sendMessage({ text: 'x', color: 'greenish' }),
    },
  }`)
  plugin.enable()
  plugin.events.onJoin({ ...player })
  const own = call => (call === 'giveItem' ? 1 : 0)
  const said = () => plain(take()).filter(([call]) => /^(send|broadcast|reply|give|log)/.test(call)).map(([call, ...values]) => [call, ...values.slice(call.startsWith('broadcast') || call === 'reply' ? 0 : 1)].slice(0, 2 + own(call)))
  const yes = { text: '§a§l[yes]', hover: '§6Go', click: { tag: 'run-command', val: '/yes' } }
  assert.deepEqual(plain(said()), plain([
    ['sendMessage', '§#eb7010Hi there §r§b§oyou'],
    ['sendParts', [{ text: 'Will you? ' }, yes]],
    ['sendParts', [{ text: 'Will you? ' }, { text: '[rules]', click: { tag: 'open-url', val: 'https://example.org' } }]],
    ['sendParts', [{ text: '§c[no]', click: { tag: 'run-command', val: '/no' } }, { text: '§c or', click: { tag: 'run-command', val: '/no' } }]],
    ['sendParts', [{ text: 'Well? ' }, yes, { text: '[write]', click: { tag: 'suggest-command', val: '/msg' } }]],
    ['broadcast', 'one'], ['broadcast', 'two'], ['broadcast', '§4all'],
    ['sendTitle', '§5Boss'],
    ['giveItem', { id: 'stick', count: 1, name: '§6Wand', lore: ['§oold', 'thing'], damage: 0, enchantments: [] }],
    ['sendMessage', '{"text":5,"x":1}'],
  ]))
  const answer = name => (plugin.events.onCommand({ tag: 'player', val: { ...player } }, name, []), JSON.stringify(said()).replaceAll('\\"', '"'))
  assert.match(answer('ask'), /sendParts.*\[yes\]/)
  assert.match(answer('say'), /reply","§csaid/)
  assert.match(answer('wrong'), /a click has the action "change_page", and here one can run_command, suggest_command/)
  assert.match(answer('colour'), /color is "greenish", and texts have black, /)
})

test('permissions beside the commands, and enabling as other events are called', async () => {
  const { plugin, take } = await run(`let on = 0
  export default {
    name: 'Gems',
    permissions: { 'gems.give': 'Give gems away', 'gems.fly': { description: 'Fly', default: true }, 'gems.all': 'op', 'gems.top': { default: 4 }, 'gems.none': false },
    onEnable() { console.log('on', this.name) },
    onDisable() { console.log('off') },
    commands: { give: { permission: 'gems.give', run() {}, all: { permission: 'gems.all', run() {} } } },
  }`)
  plugin.enable()
  plugin.disable()
  const said = plain(take())
  assert.deepEqual(said.filter(([call]) => call === 'registerPermission').map(([, { node, description, defaultLevel }]) => [node, description, defaultLevel]), [
    ['gems.give', 'Give gems away', 2], ['gems.fly', 'Fly', 0], ['gems.all', '', 2], ['gems.top', '', 4], ['gems.none', '', 4],
  ])
  assert.deepEqual(said.filter(([call]) => call === 'log').map(([, , line]) => line), ['on Gems', 'off'])
  await assert.rejects(run(`export default { permissions: { 'gems.x': { default: 'vip' } } }`), /permissions\["gems.x"\]\.default is "vip", not 'everyone', 'op' or/)
  const refused = await run(`export default { permissions: ['a.x', 'b.y'], commands: { c: { permission: 'c.z', run() {} } } }`, { registerPermission: ({ node }) => { throw new Error(`${node} is not yours`) }, registerCommand: ({ permission }) => { throw new Error(`${permission} is not yours`) } })
  assert.throws(() => refused.plugin.enable(), error => (assert.match(String(error), /a\.x is not yours\n {2}b\.y is not yours\n {2}c\.z is not yours/), true))
})

test('a part of a command that is called as who runs it', async () => {
  const { plugin, take } = await run(`export default { commands: {
    mute: { args: '<player> <time>', async run({ player, time }) { await null } },
    see: { args: ['player'], run: ({ player, given }) => given.player.name },
    kill: { args: '<player>', run: (player, who) => who.name },
    heal: { args: '<target:player>', run: ({ player, target }) => target.name },
    feed: async (player, [much = '1']) => { await null; console.log(player.name + much) },
  } }`)
  plugin.enable()
  plugin.events.onCommand({ tag: 'player', val: { ...player } }, 'feed', ['5'])
  assert.deepEqual(plain(take()).filter(([call]) => call === 'log').map(([, , line]) => line), [
    'commands.mute: `player` in `run({ player })` is who runs the command, and not the <player> they name: call that another way, as in <target:player>',
    `${player.name}5`,
  ])
})

test('who is hidden from whom', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { onJoin(player) { player.hidePlayer(); player.hidePlayer('gems.see'); server.hidePlayer(player, { ...player }) }, onQuit(player) { player.hidePlayer(player.uuid) } }`)
  plugin.enable()
  plugin.events.onJoin({ ...player, uuid: '069a79f4-44e9-4726-a5be-fca90e38aaf5' })
  plugin.events.onQuit({ ...player, uuid: '069a79f4-44e9-4726-a5be-fca90e38aaf5' })
  const said = plain(take())
  assert.equal(said.filter(([call]) => call === 'hidePlayer').length, 2)
  assert.equal(said.filter(([call, , line]) => call === 'log' && line.includes('hidePlayer hides the player it is called on')).length, 2)
})

test('a broadcast is for everybody', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { onJoin() { server.broadcast('hi'); server.broadcast('hi', 'staff.chat') } }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const said = plain(take())
  assert.deepEqual(said.filter(([call]) => call === 'broadcast'), [['broadcast', 'hi']])
  assert.match(said.at(-1).at(-1), /if \(p\.hasPermission\('staff\.chat'\)\) p\.sendMessage/)
})

test('the highest block where somebody stands', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { onJoin(player) { server.highestBlock(player); server.highestBlock({ ...player.location, x: -3.5 }); server.highestBlock('overworld', 4, 5) } }`)
  plugin.enable()
  plugin.events.onJoin(player)
  const { x, z } = player.location
  const at = [Math.floor(x), Math.floor(z)]
  assert.deepEqual(plain(take()).filter(([call]) => call === 'highestBlock').map(([, , ...column]) => column), [at, [-4, at[1]], [4, 5]])
})

test('a button of a question says what it does', async () => {
  let form = 0
  const { plugin, take } = await run(`import { ask, server } from 'flint-plugin'
  export default {
    commands: {
      async asks({ player }) {
        const told = []
        const which = await player.ask({ title: 'Go', buttons: ['No', { text: 'Home', onClick: async ({ player, button }) => { await null; told.push(player.name + button) } }, { text: 'Spawn', onClick: player => told.push(player.name) }] })
        console.log(which, told)
      },
      image: ({ player }) => player.ask({ title: 'Go', buttons: [{ text: 'Sword', image: 'iron_sword' }] }),
      shows: ({ player }) => server.showForm(player, { title: 'Go', buttons: [{ text: 'Home', onClick() {} }] }),
      words: ({ player }) => player.ask('Go', [{ text: 'Home', onClick: 'home' }]),
    },
  }`, { showForm: () => ++form })
  plugin.enable()
  const answered = (call, button) => {
    plugin.events.onCommand({ tag: 'player', val: { ...player } }, 'asks', [])
    const shown = plain(take()).find(([name]) => name === 'showForm')[2]
    assert.deepEqual(shown.val.buttons, ['No', 'Home', 'Spawn'])
    plugin.events.onFormResponse(player, form, { tag: 'button', val: button })
    return take().filter(([name]) => name === 'log').map(([, , said]) => said)
  }
  assert.deepEqual([0, 1, 2].map(button => answered('asks', button)), [['0 []'], [`1 ["${player.name}1"]`], [`2 ["${player.name}"]`]])
  for (const [name, said] of [['image', 'buttons[0] has "image", which means nothing there: did you mean picture?'], ['shows', 'calls a button\'s onClick'], ['words', 'ask: onClick is what to do then']]) {
    plugin.events.onCommand({ tag: 'player', val: { ...player } }, name, [])
    assert.ok(JSON.stringify(take()).replaceAll('\\"', '"').includes(said), name)
  }
})

test('what a player looks at', async () => {
  const eyes = { dimension: { tag: 'overworld' }, x: 0, y: 65.62, z: 0, yaw: 0, pitch: 0 }
  const hit = target => ({ target, x: 0, y: 65, z: 3, distance: 3 })
  const stone = { tag: 'block', val: { pos: { dimension: { tag: 'overworld' }, x: 0, y: 65, z: 3 }, block: 'minecraft:stone', face: 'north' } }
  const cow = { tag: 'entity', val: { id: 9, kind: 'minecraft:cow' } }
  const { plugin, take } = await run(`export default {
    onJoin(player) {
      console.log(player.targetBlock()?.block, player.targetBlock(20).pos.z, player.targetEntity(20)?.kind, player.lookingAt(3).distance)
    },
    onWake(player) { console.log(player.targetBlock(), player.targetEntity(), player.lookingAt()) },
  }`, { eyeLocation: () => eyes, raycast: (start, way, far, stops) => (far === 5 && stops.entities ? undefined : hit(stops.entities ? cow : stone)) })
  plugin.enable()
  plugin.events.onJoin(player)
  const all = plain(take())
  assert.deepEqual(all.filter(([call]) => call === 'raycast').map(([, , way, far, , who]) => [Math.round(way.z), far, who]), [[1, 5, 7], [1, 20, 7], [1, 20, 7], [1, 3, 7]])
  assert.deepEqual(all.at(-1), ['log', 'info', 'minecraft:stone 3 minecraft:cow 3'])
  // (Five blocks away there is nobody.)
  plugin.events.onWake(player)
  assert.match(plain(take()).at(-1)[2], /minecraft:stone.* undefined undefined$/)
})

test('the tags of a player', async () => {
  const { plugin, take } = await run(`export default {
    onJoin(player) { console.log(player.addTag('red'), player.hasTag('red'), player.tags().length, player.removeTag('red')) },
  }`, { addEntityTag: true, hasEntityTag: true, entityTags: ['red'], removeEntityTag: false })
  plugin.enable()
  plugin.events.onJoin(player)
  assert.deepEqual(plain(take()).map(one => one.slice(0, 3)), [['addEntityTag', 7, 'red'], ['hasEntityTag', 7, 'red'], ['entityTags', 7], ['removeEntityTag', 7, 'red'], ['log', 'info', 'true true 1 false']])
})

test('an open menu shows something else', async () => {
  let menus = 0
  const { plugin, take } = await run(
    `import { openMenu } from 'flint-plugin'
    let first
    export default {
      onJoin(player) {
        first = player.openMenu({ title: 'One', items: { 4: { id: 'bread', onClick: () => console.log('old') }, 5: 'stick' }, onClick: ({ slot, item, menu }) => { console.log(slot, item?.id); menu.setTitle('Two') } })
      },
      onWake() {
        first.setItem(4, 'apple')
        first.setItem(5)
        first.setItem(6, { id: 'stone' }, { count: 3, onClick: ({ item, menu }) => { console.log('new', item.count); menu.setItem(6, undefined) } })
      },
      onQuit() { first.setItem(1, { item: 'bread' }) },
    }`,
    { showMenu: () => ++menus },
  )
  const { events } = plugin
  plugin.enable()
  events.onJoin(player)
  take()
  events.onWake(player)
  assert.deepEqual(plain(take()).map(([call, who, slot, item]) => [call, who, slot, item ? [item.id, item.count] : 'empty']), [['setMenuItem', 7, 4, ['apple', 1]], ['setMenuItem', 7, 5, 'empty'], ['setMenuItem', 7, 6, ['stone', 3]]])
  for (const slot of [4, 5, 6, 6]) events.onMenuClick(player, 1, slot, 'primary')
  assert.deepEqual(plain(take()).map(([call, , what]) => (call === 'log' ? what : call)), ['4 minecraft:apple', 'setMenuTitle', '5 undefined', 'setMenuTitle', 'new 3', 'setMenuItem', '6 undefined', 'setMenuTitle'])
  events.onQuit(player)
  assert.match(plain(take())[0][2], /setItem: item/)
  // Once another one is there, or it is closed, nothing is changed.
  plugin.events.onMenuClose(player, 1, [])
  events.onWake(player)
  assert.deepEqual(plain(take()), [])
})

test('menus and their clicks', async () => {
  let menus = 0
  const { plugin, take } = await run(
    `import { openMenu } from 'flint-plugin'
    export default {
      async onJoin(player) {
        const items = { 0: { id: 'bread', onClick: ({ slot, click, menu }) => console.log(slot, click, menu.number) }, 1: 'stone', 2: { id: 'stick', async onClick() { throw new Error('sold out') } } }
        for await (const { slot, click } of openMenu(player, { title: 'Shop', rows: 1, items })) console.log(slot, click, 'waited for')
        console.log('gone')
        openMenu(player, { title: 'Shop', rows: 1, items: { slot: 3, item: { id: 'bread', onClick: () => console.log('one') } } })
      },
    }`,
    { showMenu: () => ++menus },
  )
  const { events } = plugin
  const calls = () => take().map(c => (c[0] === 'log' ? c[2].split('\n')[0] : c[0] === 'showMenu' ? c[2].items.map(i => [i.slot, i.item.id]) : c[0]))
  plugin.enable()
  events.onJoin(player)
  assert.deepEqual(calls(), [[[0, 'bread'], [1, 'stone'], [2, 'stick']]])
  for (const slot of [0, 1, 2, 1]) assert.equal(events.onMenuClick(player, 1, slot, 'primary'), 'heard')
  assert.deepEqual(calls(), ['0 primary 1', '1 primary waited for', "the click on slot 2 failed: Error: sold out", '1 primary waited for'])
  assert.equal(events.onMenuClose(player, 1, []), 'heard')
  assert.deepEqual(calls(), ['gone', [[3, 'bread']]])
  events.onMenuClick(player, 2, 3, 'shift')
  assert.deepEqual(calls(), ['one'])
})

test('commands of the plugin object', async () => {
  const { plugin, take } = await run(`export default {
    commands: {
      home: { opLevel: 2, run: ({ player, args, reply }) => { if (!args.length) return false; reply(player ? player.name : 'console') }, complete: () => ['set', 'Go', 'delete'] },
      later: async ({ reply }) => { await null; reply('now') },
      Shop: { aliases: ['Home', 'Buy'], run: ({ command }) => command },
      soon: async () => (await null, 'soon'),
      go: ({ player }, place = 'home', ...more) => \`\${player.name} to \${place} \${more.length}\`,
      late: async ({ player }) => (await null, player.name),
    },
  }`)
  plugin.enable()
  assert.deepEqual(take(), [
    ['registerCommand', { name: 'home', description: '', usage: '/home', aliases: [], opLevel: 2, permission: undefined, forms: [] }],
    ['registerCommand', { name: 'later', description: '', usage: '/later', aliases: [], opLevel: 0, permission: undefined, forms: [] }],
    ['registerCommand', { name: 'Shop', description: '', usage: '/Shop', aliases: ['Home', 'Buy'], opLevel: 0, permission: undefined, forms: [] }],
    ['registerCommand', { name: 'soon', description: '', usage: '/soon', aliases: [], opLevel: 0, permission: undefined, forms: [] }],
    ['registerCommand', { name: 'go', description: '', usage: '/go', aliases: [], opLevel: 0, permission: undefined, forms: [] }],
    ['registerCommand', { name: 'late', description: '', usage: '/late', aliases: [], opLevel: 0, permission: undefined, forms: [] }],
  ])
  const { events } = plugin
  const steve = { tag: 'player', val: player }
  assert.equal(events.onCommand(steve, 'home', []), 'cancel')
  assert.equal(events.onCommand({ tag: 'console' }, 'home', ['x']), 'allow')
  assert.equal(events.onCommand(steve, 'later', []), 'allow')
  assert.deepEqual(take(), [['reply', 'console'], ['reply', 'now']])
  assert.deepEqual(events.onComplete(steve, 'home', ['g']), ['Go'])
  assert.equal(events.onComplete(steve, 'later', ['g']), undefined)
  // By its name and its alias, as the server writes them. The other alias is a command's own name.
  for (const name of ['shop', 'buy']) assert.equal(events.onCommand(steve, name, []), 'allow')
  assert.deepEqual(take(), [['reply', 'shop'], ['reply', 'buy']])
  assert.equal(events.onCommand(steve, 'soon', []), 'allow')
  assert.deepEqual(take(), [['reply', 'soon']])
  for (const words of [[], ['mine', 'now']]) events.onCommand(steve, 'go', words)
  assert.deepEqual(take(), [['reply', 'Steve to home 0'], ['reply', 'Steve to mine 1']])
  for (const name of ['go', 'late']) {
    assert.equal(events.onCommand({ tag: 'console' }, name, []), 'allow')
    assert.match(take()[0][2], new RegExp(`^/${name} failed: TypeError: .*no player ran /${name}`))
  }
})

test('a list of commands', async () => {
  const { plugin, asked, take } = await run("export default { commands: [{ name: 'start', description: 'S', run: ({ player }) => 'go ' + player.name }, { name: '/stop', opLevel: 2, now: { run: () => 'at once' } }] }")
  plugin.enable()
  assert.deepEqual(plain(asked).map(([call, { name, description, opLevel }]) => [call, name, description, opLevel]), [['registerCommand', 'start', 'S', 0], ['registerCommand', 'stop', '', 2]])
  take()
  for (const [name, ...words] of [['start'], ['stop', 'now']]) plugin.events.onCommand({ tag: 'player', val: player }, name, words)
  assert.deepEqual(take(), [['reply', 'go Steve'], ['reply', 'at once']])
  await assert.rejects(run('export default { commands: [{ run() {} }] }'), /commands\[0\] has to have a name: \{ name: 'home'/)
})

test('items of a menu that go by their slots, and what was typed by its name', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    enable() {},
    onJoin(player) {
      player.openMenu({ title: 'Pets', rows: 1, items: { 1: { item: 'cod', name: 'Cat', onClick: () => player.kick('cat') }, 2: { id: 'bone' }, 3: 'egg' } })
    },
    commands: { pet: { args: { kind: { choices: ['cat', 'dog'], optional: true } }, run: ({ args }) => [args.kind, args.length, JSON.stringify(args)].join() } },
  }`, { showMenu: () => 5, commandValues: () => [{ name: 'kind', value: { tag: 'text', val: 'cat' } }] })
  plugin.enable()
  plugin.events.onJoin(player)
  const [[, , { items }]] = plain(take()).filter(([call]) => call === 'showMenu')
  assert.deepEqual(items.map(({ slot, item }) => [slot, item.id, item.name ?? null]), [[1, 'cod', 'Cat'], [2, 'bone', null], [3, 'egg', null]])
  plugin.events.onMenuClick(player, 5, 1, 'primary')
  assert.deepEqual(plain(take()).map(([call]) => call), ['kick'])
  plugin.events.onCommand({ tag: 'player', val: player }, 'pet', ['cat'])
  assert.deepEqual(plain(take()).at(-1).at(-1), 'cat,1,["cat"]')
})

test('whom a mob follows or defends can be said by themselves', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default {
    enable() {},
    onJoin(player) {
      for (const task of [{ follow: player }, { follow: 'u' }, { follow: { whom: player, near: 2 } }, { follow: 4 }]) (5).setTask(task)
      server.setFighter(5, { foes: ['zombie'], defends: player, way: 'own-way' })
    },
  }`, { getPlayer: () => undefined, getEntity: id => ({ id, uuid: 'z' + id }) })
  plugin.enable()
  plugin.events.onJoin({ ...player, uuid: 'p' })
  const told = plain(take())
  assert.deepEqual(told.filter(([call]) => call === 'setTask').map(([, , { val }]) => [val.whom, val.near]), [['p', 3], ['u', 3], ['p', 2], ['z4', 3]])
  assert.equal(told.at(-1)[2].defends, 'p')
})

test('single things keep themselves, too', async () => {
  const kept = new Map([['word', 'plain'], ['wins', '{"a":[1]}'], ['homes/x', '1']])
  const { plugin, take } = await run(`import { server, storage } from 'flint-plugin'
  const say = (...all) => server.broadcast(JSON.stringify(all))
  export default { enable() {}, onJoin() {
    storage.round = (storage.round ?? 0) + 1
    storage.wins ??= {}
    storage.wins.a.push(2)
    storage.wins.b = 1
    storage.names ??= []
    storage.names.push('x')
    say(storage.round, storage.get('wins'), storage.word, storage.nobody, 'wins' in storage, 'nobody' in storage, storage.keys())
    const copy = storage.get('wins')
    copy.c = 1
    delete storage.word
    say(storage.word, storage.has('word'), storage.wins)
    storage.set('wins', { d: 1 })
    storage.wins.e = 2
    say(storage.wins, storage.get('wins'))
    storage.delete('names')
    say(storage.names)
    try { storage.get = 5 } catch (error) { say(error.message) }
    try { storage.best = new Map() } catch (error) { say(error.message) }
  } }`, { storageGet: key => kept.get(key), storageSet: (key, value) => void kept.set(key, value), storageDelete: key => void kept.delete(key), storageKeys: begins => [...kept.keys()].filter(key => key.startsWith(begins)) })
  plugin.enable()
  plugin.events.onJoin(player)
  assert.deepEqual(plain(take()).filter(([call]) => call === 'broadcast').map(([, text]) => JSON.parse(text)), [
    [1, { a: [1, 2], b: 1 }, 'plain', null, true, false, ['word', 'wins', 'homes/x', 'round', 'names']],
    [null, false, { a: [1, 2], b: 1 }],
    [{ d: 1, e: 2 }, { d: 1, e: 2 }],
    [null],
    ["storage.get is a function: storage.set('get', ...) keeps something by that name"],
    ['storage["best"] cannot be a Map (`Object.fromEntries(map)` makes an object of it): a table keeps numbers, texts, true and false, lists and objects'],
  ])
  assert.deepEqual([...kept], [['wins', '{"d":1,"e":2}'], ['homes/x', '1'], ['round', '1']])
})

test('single things at the top of a plugin that is built', async () => {
  const kept = new Map([['wins', '{"a":1}'], ['log', '["old"]'], ['round', '4'], ['mode', '"hard"'], ['now', '{"b":1}']])
  const host = { storageGet: key => kept.get(key), storageSet: (key, value) => void kept.set(key, value), storageDelete: key => void kept.delete(key), storageKeys: () => [...kept.keys()] }
  const make = code => run(`import { server, storage } from 'flint-plugin'\n${code}`, host)
  const { plugin, take } = await make(`const wins = (storage.wins ??= { z: 1 }), log = (storage.log = storage.log || [])
  storage.round ??= 0
  const homes = (storage.homes ??= { first: 1 })
  homes.second = 2
  if (!('mode' in storage)) storage.mode = ''
  storage.now = {}
  storage.best = storage.best ?? []
  export default { enable() {
    wins.b = 2
    log.push('new')
    storage.round++
    homes.third = 3
    storage.best.push(1)
  }, onJoin() { wins.c = 3; server.broadcast(JSON.stringify([storage.wins, storage.log, storage.homes])) } }`)
  plugin.enable()
  plugin.events.onJoin(player)
  assert.deepEqual(JSON.parse(plain(take()).find(([call]) => call === 'broadcast')[1]), [{ a: 1, b: 2, c: 3 }, ['old', 'new'], { first: 1, second: 2, third: 3 }])
  assert.deepEqual(Object.fromEntries(kept), { wins: '{"a":1,"b":2,"c":3}', log: '["old","new"]', round: '5', mode: '"hard"', now: '{}', homes: '{"first":1,"second":2,"third":3}', best: '[1]' })
  // Nobody knows there yet what was kept.
  for (const code of ['const spawn = storage.spawn', 'storage.starts = (storage.starts ?? 0) + 1', "const all = storage.homes ?? {}"])
    await assert.rejects(make(`${code}\nexport default { enable() {} }`), /storage.get was called before the plugin runs.*`storage.homes \?\?= {}`/, code)
})

test('what is in the storage at first', async () => {
  const kept = new Map([['wins', '{"a":2}']])
  const server = { storageGet: key => kept.get(key), storageSet: (key, value) => void kept.set(key, value), storageDelete: key => void kept.delete(key), storageKeys: () => [...kept.keys()] }
  const { plugin } = await run(
    `import { plugin, storage } from 'flint-plugin'
    export default plugin({
      storage: { wins: {}, round: 1, spawn: undefined },
      onJoin(player) { this.storage.wins[player.uuid] = (this.storage.wins.a ?? 0) + storage.round++ },
    })`, server)
  plugin.enable()
  plugin.events.onJoin({ ...player, uuid: 'b' })
  assert.deepEqual([...kept], [['wins', '{"a":2,"b":3}'], ['round', '2']])
  // Whoever has something else of that name keeps it.
  const own = await run(`export default { storage: new Map([['a', 1]]), onJoin(player) { console.log(this.storage.get('a')) } }`)
  own.plugin.enable()
  own.plugin.events.onJoin({ ...player })
  assert.deepEqual(plain(own.take()).at(-1), ['log', 'info', '1'])
})

test('what was put into the storage and is changed later', async () => {
  const kept = new Map()
  const server = { storageGet: key => kept.get(key), storageSet: (key, value) => void kept.set(key, value), storageDelete: key => void kept.delete(key), storageKeys: prefix => [...kept.keys()].filter(key => key.startsWith(prefix)).sort() }
  const text = `import { storage } from 'flint-plugin'
  const wins = storage.table('wins')
  const held = {}
  const steps = {
    report() { (storage.reports ??= []).push('dirt house'); return storage.reports.length },
    row() { const row = { won: 0, days: [] }; wins.a = row; row.won++; row.days.push(3); return [wins.a.won, Object.keys(wins.a.days).length] },
    inside() { const days = (wins.a.byWeek ??= {}); days.one = 1; const list = [1]; wins.a.list = list; list.push(2, { n: 3 }); list[2].n = 4; return wins.a.list[2].n },
    hold() { held.state = storage.state = { round: 1, teams: { red: [] } }; held.red = held.state.teams.red },
    later() { held.state.round++; held.red.push('Ann'); return storage.state.teams.red[0] },
    both() { storage.state.round = 10; held.state.round++; delete storage.state.teams.blue; return storage.state.round },
    twice() { const one = { n: 1 }; wins.b = { one, two: one }; one.n = 2; return [wins.b.one.n, wins.b.two.n] },
    again() { held.state.round = 20; storage.state = held.state; held.state.round = 21 },
    gone() { delete storage.state; held.state.round = 30; return 'state' in storage },
    odd() { const row = {}; wins.c = row; row.seen = new Set() },
    many() { held.all = []; for (let i = 0; i < 300; i++) { const one = { n: 0 }; wins['m' + i] = one; held.all.push(one) } },
    all() { for (const one of held.all) one.n = 7 },
  }
  export default { commands: { t: { run: ({ args }) => JSON.stringify(steps[args[0]]() ?? null) } } }`
  const { plugin, take } = await run(text, server)
  plugin.enable()
  const does = step => {
    take()
    plugin.events.onCommand({ tag: 'player', val: player }, 't', [step])
    return plain(take()).flatMap(([call, one, two]) => (call === 'reply' ? [JSON.parse(one)] : call === 'log' ? [two] : []))
  }
  const now = key => JSON.parse(kept.get(key) ?? 'null')
  assert.deepEqual([does('report'), does('report'), now('reports')], [[1], [2], ['dirt house', 'dirt house']])
  assert.deepEqual([does('row'), now('wins/a')], [[[1, 1]], { won: 1, days: [3] }])
  assert.deepEqual([does('inside'), now('wins/a')], [[4], { won: 1, days: [3], byWeek: { one: 1 }, list: [1, 2, { n: 4 }] }])
  // (Somebody still has it when the next event comes.)
  assert.deepEqual([does('hold'), does('later'), now('state')], [[null], ['Ann'], { round: 2, teams: { red: ['Ann'] } }])
  assert.deepEqual([does('both'), now('state').round], [[11], 11])
  assert.deepEqual([does('twice'), now('wins/b')], [[[2, 2]], { one: { n: 2 }, two: { n: 2 } }])
  assert.deepEqual([does('again'), now('state').round], [[null], 21])
  assert.deepEqual([does('gone'), now('state')], [[false], null])
  assert.match(does('odd').join(), /wins\["c"\]\.seen cannot be a Set/)
  assert.deepEqual([does('report'), now('wins/c')], [[3], {}])
  // What many hold is looked at bit by bit, and all of it at the end.
  does('many')
  does('all')
  assert.ok(now('wins/m299').n === 0 || now('wins/m0').n === 0)
  plugin.disable()
  assert.ok(Array.from({ length: 300 }, (_, i) => now(`wins/m${i}`)).every(({ n }) => n === 7))
})

test('tables that keep themselves', async () => {
  const kept = new Map()
  const server = {
    storageGet: key => kept.get(key),
    storageSet(key, value) {
      if (value.length > 400) throw new Error('the storage is full')
      kept.set(key, value)
    },
    storageDelete: key => kept.delete(key),
    storageKeys: prefix => [...kept.keys()].filter(key => key.startsWith(prefix)).sort(),
  }
  const text = `import { every, server, sleep, storage } from 'flint-plugin'
  const coins = storage.table('coins', 0)
  const homes = storage.table('homes', { list: [], made: 1 })
  const regions = storage.table('regions')
  const since = storage.table('since', key => ({ key }))
  let old
  const steps = {
    pay(player) { coins[player.uuid] += 5; return coins[player.uuid] },
    first: () => [regions.spawn, 'spawn' in regions, 'u' in homes, homes.u.made, Object.keys(homes).length, since.a.key],
    home(player) { homes.u.list.push({ name: 'cave', at: player.location }); homes.u.last = homes.u.list[0]; homes.u.list[0].name = 'mine'; return homes.u.list[0] === homes.u.list[0] },
    far: player => [homes.u.list[0].at.distance(player.location), homes.u.list[0].at.offset(0, 1, 0).y, homes.u.list[0].name, homes.u.last.name, storage.get('homes/u').list[0].at.block().y],
    region(player) { regions['the spawn'] = { min: player.location.block(), flags: {}, gone: undefined }; old = regions['the spawn']; old.flags.pvp = true; regions['the spawn'] = old; old.flags.build = false },
    all: () => [Object.entries(regions).map(([name, { flags }]) => [name, flags]), JSON.stringify(regions), 'the spawn' in regions, Object.values(coins)],
    filter() { homes.u.list = homes.u.list.filter(one => one.name !== 'mine'); delete homes.u.last; delete regions['the spawn']; old.flags.pvp = false; return ['the spawn' in regions, regions['the spawn'], Object.keys(regions)] },
    named: player => { regions.toString = 1; regions.get = 2; return [regions.toString, regions.get, String(coins), \`\${player} left\`, coins.hasOwnProperty('u'), Object.keys(regions)] },
    async later() { await sleep(1); coins.late = 3 },
    nan(player) { coins.x += player.wallet },
    map: () => void (homes.u.list = new Map()),
    call: () => void (homes.u.f = { go() {} }),
    much: () => void (regions.big = 'x'.repeat(400)),
  }
  export default { commands: { t: { run: ({ player, args }) => JSON.stringify(steps[args[0]](player)) } }, onTimer() {} }`
  const start = async () => {
    const { plugin, take } = await run(text, server)
    plugin.enable()
    take()
    return step => {
      plugin.events.onCommand({ tag: 'player', val: player }, 't', [step])
      const calls = plain(take())
      return { said: calls.filter(([call]) => ['reply', 'refuse', 'log'].includes(call)).map(([call, one, two]) => (call === 'reply' ? JSON.parse(one) : (two ?? one))), kept: calls.filter(([call]) => call === 'storageSet').map(([, key]) => key), plugin }
    }
  }
  let does = await start()
  assert.deepEqual(does('first').said, [[null, false, false, 1, 0, 'a']])
  assert.equal(kept.size, 0)
  assert.deepEqual([does('pay').said, does('pay').said, does('pay').kept, kept.get('coins/u')], [[5], [10], ['coins/u'], '15'])
  // (However much was changed, it is kept once.)
  assert.deepEqual([does('home').kept, does('region').kept], [['homes/u'], ['regions/the spawn']])
  does = await start()
  assert.deepEqual(does('far').said, [[0, 65, 'mine', 'cave', 64]])
  assert.deepEqual(does('all').said, [[[['the spawn', { pvp: true, build: false }]], '{"the spawn":{"min":{"dimension":{"tag":"nether"},"x":1,"y":64,"z":-1},"flags":{"pvp":true,"build":false}}}', true, [15]]])
  assert.deepEqual([does('region').kept, does('filter').said, kept.get('homes/u')], [['regions/the spawn'], [[false, null, []]], '{"list":[],"made":1}'])
  assert.deepEqual(does('named').said, [[1, 2, '[object Object]', 'Steve left', true, ['toString', 'get']]])
  assert.match(does('nan').said[0], /coins\["x"\] cannot be NaN, which is no number/)
  assert.match(does('map').said[0], /homes\["u"\].list cannot be a Map/)
  assert.match(does('call').said[0], /homes\["u"\].f.go cannot be a function/)
  assert.match(does('much').said[0], /regions\["big"\] was not kept: the storage is full/)
})

test('commands that make players wait', async () => {
  const kept = new Map()
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { commands: {
    kit: { cooldown: '1h 30m', aliases: ['k'], run: ({ args, refuse }) => (args[0] === 'no' ? false : args[0] === 'full' ? refuse('No room') : args[0] === 'oh' ? oh() : 'Here'),
      vip: { cooldown: 100, aliases: 'v', run: async ({ args }) => args[0] !== 'no' && 'More' } },
  } }`, { storageGet: key => kept.get(key), storageSet: (key, value) => void kept.set(key, value), storageDelete: key => kept.delete(key) })
  const { events } = plugin
  plugin.enable()
  take()
  const [player, console] = [{ tag: 'player', val: { id: 1, name: 'Steve', uuid: 'u', opLevel: 0 } }, { tag: 'console' }]
  const says = async (args, sender = player) => {
    events.onCommand(sender, 'kit', args)
    await new Promise(setImmediate)
    return take().flatMap(([call, one, two]) => (call.startsWith('storage') ? [] : [two ?? one]))
  }
  // Nothing came of it: no waiting.
  assert.deepEqual(await says(['no']), [])
  assert.deepEqual(await says(['full']), ['No room'])
  assert.match((await says(['oh']))[0], /kit failed: /)
  assert.deepEqual([await says([]), await says([])], [['Here'], ['You can use /kit again in 1 h 30 min']])
  assert.deepEqual([await says(['vip', 'no']), await says(['vip']), await says(['v'])], [[], ['More'], ['You can use /kit vip again in 5 s']])
  assert.deepEqual([...kept.keys()], ['cooldown:kit:u', 'cooldown:kit vip:u'])
  assert.deepEqual([await says([], console), await says([], console)], [['Here'], ['Here']])
  for (const [left, said] of [[86_400_000 * 2, '1 h 30 min'], [3_600_000, '1 h'], [300_500, '5 min 1 s'], [41_100, '42 s']]) {
    kept.set('cooldown:kit:u', String(Date.now() + left))
    assert.deepEqual(await says([]), [`You can use /kit again in ${said}`])
  }
  kept.set('cooldown:kit:u', String(Date.now() - 1))
  assert.deepEqual(await says([]), ['Here'])
})

test('a command with a length of time and a text at its end', async () => {
  let given = []
  const { plugin, take } = await run(`export default { commands: {
    mute: { forms: ['<who:player> <time:duration> [reason:text]', 'all'], cooldown: '1m', run: ({ who, time, reason = 'none' }, ...told) => [who?.name, time, reason, told.length].join() },
    jail: { args: { who: 'player', long: { type: 'duration', default: '10m' } }, run: ({ long }) => String(long) },
    wait: { forms: [[{ at: 'position' }, { long: 'duration' }]], run() {} },
    say: { args: 'to <words:string>', run: ({ words }) => words, complete: () => ['own'] },
    warp: { args: { who: 'player', place: { complete: (text, args) => ['spawn', 'shop', args.length, 'x' + text] }, why: { type: 'rest', suggestions: ['bored', 'lost'] } }, run() {} },
    home: { args: { name: { type: 'text', default: 'home', complete: player => new Set([player.name, 'Bed']) } }, run() {} },
  } }`, { commandValues: () => given })
  plugin.enable()
  assert.deepEqual(plain(take()).map(([, spec]) => spec.forms.map(form => form.map(({ name, takes }) => `${name}:${takes.tag}`).join(' '))), [
    ['who:player time:text', 'who:player time:text reason:rest', 'all:word'],
    ['who:player', 'who:player long:text'],
    ['at:position long:text'],
    ['to:word words:rest'],
    ['who:player place:text why:rest'],
    ['', 'name:rest'],
  ])
  const typed = (name, ...values) => {
    given = values.map(([name, tag, val]) => ({ name, value: { tag, val } }))
    plugin.events.onCommand({ tag: 'console' }, name, [])
    return plain(take()).filter(([call]) => call !== 'commandValues')
  }
  const who = ['who', 'player', { ...player, name: 'Bo' }]
  assert.deepEqual(typed('mute', who, ['time', 'text', '1h30m'], ['reason', 'text', 'too loud, "again"']), [['reply', 'Bo,108000,too loud, "again",3']])
  assert.deepEqual(typed('mute', who, ['time', 'text', '7d']), [['reply', 'Bo,12096000,none,2']])
  assert.deepEqual(typed('mute', who, ['time', 'text', 'soon']), [['refuse', 'time: "soon" is not a time such as 30s, 10m, 1h30m or 7d']])
  assert.deepEqual([typed('jail', who), typed('jail', who, ['long', 'text', '1s'])], [[['reply', '12000']], [['reply', '20']]])
  assert.deepEqual(typed('say', ['to', 'text', 'to'], ['words', 'text', '"a b"']), [['reply', 'a b']])
  const complete = (name, ...args) => plugin.events.onComplete({ tag: 'console' }, name, args)
  assert.deepEqual(complete('mute', 'Bo', ''), ['30s', '10m', '1h', '1d', '7d'])
  assert.deepEqual([complete('mute', 'Bo', '1'), complete('mute', 'Bo', '1h')], [['1s', '1m', '1h', '1d'], ['1h']])
  assert.deepEqual([complete('mute', 'B'), complete('mute', 'Bo', '1h', 'x'), complete('wait', '1', '2'), complete('say', 'to', 'o')], [undefined, undefined, undefined, ['own']])
  assert.deepEqual([complete('warp', 'B'), complete('warp', 'Bo', 's'), complete('warp', 'Bo', 'spawn', 'too', 'l')], [undefined, ['spawn', 'shop'], ['lost']])
  assert.deepEqual([complete('warp', 'Bo', '')], [['spawn', 'shop', '2', 'x']])
  assert.deepEqual([complete('home', ''), plugin.events.onComplete({ tag: 'player', val: { ...player, name: 'Bo' } }, 'home', ['b'])], [[], ['Bo', 'Bed']])
})

test('commands with parts', async () => {
  const commandValues = () => [
    { name: 'give', value: { tag: 'text', val: 'give' } },
    { name: 'to', value: { tag: 'players', val: [{ name: 'Steve' }] } },
    { name: 'count', value: { tag: 'whole', val: 3 } },
  ]
  const { plugin, take } = await run(`export default {
    commands: {
      gems: {
        forms: [
          ['give', { to: 'players' }, { count: { whole: [1, 64] } }],
          ['give', { to: 'players' }],
          ['warp', { name: 'place', takes: { name: 'places' } }, { how: { choice: ['fast', 'slow'] } }],
          [],
        ],
        run: ({ given, reply }, to, count) => reply(JSON.stringify([given, to, count])),
      },
    },
  }`, { commandValues })
  plugin.enable()
  const word = name => ({ name, takes: { tag: 'word' } })
  const to = { name: 'to', takes: { tag: 'players' } }
  assert.deepEqual(take(), [
    [
      'registerCommand',
      {
        name: 'gems', description: '', usage: '', aliases: [], opLevel: 0, permission: undefined,
        forms: [
          [word('give'), to, { name: 'count', takes: { tag: 'whole', val: [1, 64] } }],
          [word('give'), to],
          [word('warp'), { name: 'place', takes: { tag: 'name', val: 'places' } }, { name: 'how', takes: { tag: 'choice', val: ['fast', 'slow'] } }],
          [],
        ],
      },
    ],
  ])
  assert.equal(plugin.events.onCommand({ tag: 'console' }, 'gems', ['give', '@a', '3']), 'allow')
  assert.deepEqual(take().filter(([what]) => what !== 'commandValues'), [['reply', '[{"give":"give","to":[{"name":"Steve"}],"count":3},[{"name":"Steve"}],3]']])
})

test('a plugin becomes a component, and its mistakes name its own lines', { timeout: 120_000 }, async () => {
  const { wasm, id, version } = await build(join(root, 'examples', 'fortune'))
  assert.deepEqual([...wasm.subarray(0, 8)], [0, 0x61, 0x73, 0x6d, 0x0d, 0, 1, 0], 'a WebAssembly component')
  assert.deepEqual([id, `flint:plugin@${version}`], ['fortune', /package (flint:plugin@[\d.]+);/.exec(readFileSync(join(root, '..', 'wit', 'flint.wit'), 'utf8'))[1]])
  await assert.rejects(build(join(root, 'test', 'broken.js')), error => {
    assert.match(error.message, /^content\.items\[0\]\.texture is missing: a file, as bytes or text belongs there/)
    return true
  })
  await assert.rejects(build(join(root, 'test', 'throws.js')), error => /^no luck\n.*\(throws\.js:3\)/.test(error.message))
  assert.equal(Buffer.from(wasm.subarray(-16)).toString('latin1'), '\0\x0e\x0cflint:impact' + '1', 'how heavy it says it is')
})

test('a plugin that exports nothing is told so', async () => {
  await assert.rejects(run(`import { plugin } from 'flint-plugin'\nplugin({ onJoin() {} })`), /the plugin exports nothing: it has to `export default plugin/)
  // (Something that is run again and again needs nothing else.)
  const only = await run(`import { every, server } from 'flint-plugin'\nevery(20, () => server.broadcast('Vote for us!'))`)
  only.plugin.enable()
  assert.equal(only.take()[0][0], 'schedule')
  // What stands beside the plugin belongs to it as well.
  const { plugin, take } = await run(`import { server } from 'flint-plugin'\nexport const commands = { hi: () => 'hello' }\nexport function onQuit(player) { server.broadcast(player.name + this.left) }\nexport function onJoin() { server.broadcast('never') }\nexport default { left: ' left', onJoin() { server.broadcast('joined') } }`)
  plugin.enable()
  plugin.events.onJoin(player)
  plugin.events.onQuit(player)
  assert.deepEqual(plain(take()).map(([, what]) => what.name ?? what), ['hi', 'joined', 'Steve left'])
  // (Things to add, and two lists that are only the plugin's own.)
  const adds = `{ ruby: { name: 'Ruby', texture: 'a.png' } }`
  for (const [code, says] of [
    [`export const items = ${adds}\nexport default { enable() {} }`, ['nothing comes of `items` beside `enable`: what a plugin adds belongs in `content: { items: { ... } }`']],
    [`export const items = ${adds}\nexport default { enable() { for (const one of Object.values(items)); } }`, []],
    [`export const items = [{ name: 'Bread', price: 5 }]\nexport default { enable() {} }`, []],
  ]) {
    const { plugin, take } = await run(code)
    plugin.enable()
    assert.deepEqual(plain(take()).map(([, , text]) => text), says, code)
  }
})

test('a player is one thing, and tells how they are now', async () => {
  const here = new Map()
  const at = (id, uuid, x, more) => ({ ...player, id, uuid, name: uuid, location: { ...player.location, x }, health: 20, maxHealth: 20, gameMode: 'survival', food: 20, level: 0, heldItem: undefined, sneaking: false, ...more })
  const pig = (id, health) => ({ id, uuid: 'pig' + id, kind: 'minecraft:pig', location: player.location, health, maxHealth: 10, name: undefined, item: undefined })
  const { plugin, take } = await run(
    `import { server } from 'flint-plugin'
    const playing = new Set(), wins = new Map(), mobs = []
    let first
    const tell = (...all) => console.log(all.join())
    export default {
      enable() {},
      onJoin(player) {
        first ??= player
        playing.add(player)
        wins.set(player, (wins.get(player) ?? 0) + 1)
        player.mined = player.mined ?? 0
      },
      onChat(player) { tell(player === first, playing.has(player), wins.get(player), [first].includes(player), player === server.getPlayer(player.id), playing.size) },
      onBlockBreak(player) { tell(++player.mined) },
      onRespawn() { tell(...[...playing].flatMap(p => [p.name, p.location.x, p.health])) },
      onDeath(player) { player.setHealth(5); tell(player.health); server.runCommand('tp a 9 9 9'); tell(player.location.x, first.location.x) },
      onQuit(player) { tell(Object.keys(player).join(), JSON.parse(JSON.stringify(first)).health, { ...first }.location.x, 'health' in first, first.edition) },
      onEntityDeath(mob) { mobs.push(mob) },
      onEntitySpawn(mob) { tell(mobs.map(mob => mob.health), mobs.includes(mob), mobs[0].id) },
      onToggleSneak() { first.health = 3 },
    }`,
    {
      getPlayer: id => here.get(id),
      getEntity: id => here.get(id),
      setHealth: (id, health) => void (here.get(id).health = health),
      runCommand: () => ((here.get(7).location = { ...player.location, x: 9 }), []),
    },
  )
  const told = (event, one, ...more) => {
    if (one) here.set(one.id, one)
    plugin.events[event](one, ...more)
    return take().filter(([call]) => call === 'log').map(call => call[2])
  }
  plugin.enable()
  told('onJoin', at(7, 'a', 1))
  told('onJoin', at(8, 'b', 2))
  assert.deepEqual(told('onChat', at(7, 'a', 3), 'hi'), ['true,true,1,true,true,2'])
  assert.deepEqual(told('onChat', at(8, 'b', 3), 'hi'), ['false,true,1,false,true,2'])
  assert.deepEqual([told('onBlockBreak', at(8, 'b', 3)), told('onBlockBreak', at(8, 'b', 3)), told('onBlockBreak', at(7, 'a', 3))].flat(), ['1', '2', '1'])
  // Whoever is kept is asked for again, once a turn and only if somebody wants to know.
  here.set(7, at(7, 'a', 50, { health: 1 }))
  here.set(8, at(8, 'b', 60))
  plugin.events.onRespawn(at(8, 'b', 61))
  assert.deepEqual(take(), [['getPlayer', 7], ['log', 'info', 'a,50,1,b,61,20']])
  // What the plugin does to them counts at once.
  assert.deepEqual(told('onDeath', at(8, 'b', 5)), ['5', '5,9'])
  assert.deepEqual(told('onQuit', at(8, 'b', 5)), [`${Object.keys(at(8, 'b', 5))},mined,1,9,true,`])
  // Who is gone stays as they were last, and whoever comes back is the same with another id.
  here.clear()
  assert.deepEqual(told('onRespawn'), ['a,9,1,b,5,20'])
  told('onJoin', at(12, 'b', 70))
  assert.deepEqual(told('onChat', at(12, 'b', 71), 'hi'), ['false,true,2,false,true,2'])
  assert.deepEqual(told('onBlockBreak', at(12, 'b', 71)), ['3'])
  // Mobs as well.
  told('onEntityDeath', pig(3, 4))
  told('onEntityDeath', pig(4, 5))
  here.set(3, pig(3, 2))
  here.delete(4)
  assert.deepEqual(told('onEntitySpawn', pig(4, 7)), ['2,7,true,3'])
  assert.match(told('onToggleSneak')[0], /health is only what the server said, and to set it changes nothing in the game: setHealth\(\.\.\.\) does/)
})

test('what the engine says of a line of a script is said in the words of the plugin', async () => {
  const lines = [
    ['const m = text.match(/^(\\d+)$/)', 'text has no match(...) here: a text has one, and String(text) makes a text of it'],
    ["who.inventory().addItem('bread')", 'there is no who.inventory.addItem: did you mean player.giveItem(...)?'],
    ['const inv = player.inventory(); inv.clear()', 'there is no inv.clear: did you mean player.clearInventory()?'],
    ['p.inventory.filter(Boolean)', 'p.inventory is a function, and what it answers is p.inventory()'],
    ['list.push(first(1))', 'not a function'],
    ['String(harvest(player, player.location.block().add(1, 0, 1)))', 'there is no pos.add: did you mean pos.offset(0, 1, 0)?'],
    ['go(player.location.distanceTo(home))', 'there is no location.distanceTo: did you mean location.distance(there)?'],
    ['player.inventory().map(s => s.id)', "cannot read property 'id' of undefined: an empty slot is undefined in that list, and any other is the item, such as { id: 'minecraft:bread', count: 3 }"],
  ]
  const { plugin, take } = await run(`
  const lines = ${JSON.stringify(lines.map(([code]) => code))}
  let at = 0
  export default {
    onJoin() {
      const code = lines[at++]
      Object.assign(globalThis, { __flint_text: () => code, __flint_script: [[1, 'a.js', 1]] })
      const error = new TypeError(code.includes('=> s.id') ? "cannot read property 'id' of undefined" : 'not a function')
      error.stack = '    at x (<input>:1:5)'
      throw error
    },
  }`)
  plugin.enable()
  for (const [code, said] of lines) {
    plugin.events.onJoin(player)
    assert.deepEqual(take().at(-1)[2].split('\n'), [`onJoin failed: TypeError: ${said}`, `    at x (a.js:1)  ${code}`])
  }
})

test('what the server could not do', async () => {
  // (As the engine makes an error of it.)
  const fails = (kind, message) => () => {
    throw Object.assign(new Error('[object Object] (see error.payload)'), { payload: { kind, message } })
  }
  const answers = { kick: fails('gone', 'that player is not online'), setHealth: undefined, teleport: fails('gone', 'they left'), damage: fails('gone', 'they left'), spawnEntity: fails('gone', 'there is no such world'), fillBlocks: fails('not-loaded', 'nobody is near'), addBan: fails('not-allowed', 'not that one') }
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  const why = does => { try { return does() } catch (error) { return [error.message, error.kind, error instanceof Error] } }
  export default { onJoin(player) {
    console.log(player.setHealth(3), player.kick('out'), String(player.teleport([0, 64, 0])), player.damage(3))
    console.log(why(() => server.spawnEntity('pig', player)), why(() => server.fillBlocks(player, player, 'stone')), why(() => server.addBan('Eve')))
  } }`, answers)
  plugin.enable()
  take()
  plugin.events.onJoin(player)
  assert.deepEqual(plain(take().filter(([name]) => name === 'log')).map(([, , said]) => said), ['true false undefined false', '["there is no such world","gone",true] ["nobody is near","not-loaded",true] ["not that one","not-allowed",true]'])
})

test('one hears it, or several, and who sees whom', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { onJoin(player) {
    const at = [0, 64, 0]
    server.playSound('a', at, 1, 1, player)
    server.playSound('b', at, 1, 1, [player, 9])
    server.playSound('c', at, { only: [player] })
    server.playSound('d', at)
    player.hidePlayer()
    player.hidePlayer('staff.vanish')
    player.hidePlayer({ only: player })
    player.hidePlayer([player, 'v'])
    player.damage(2, undefined, 'lava')
    server.explode(at, 3, false, true, player)
    server.setTimeOfDay('noon', 'nether')
    server.setGameRule('pvp', 'false', { dimension: 'nether' })
    for (const wrong of [() => server.playSound('a', at, 1, 1, 'Steve'), () => player.hidePlayer(player)]) try { wrong() } catch (error) { console.log(error.message) }
  } }`)
  plugin.enable()
  take()
  plugin.events.onJoin(player)
  const asked = plain(take()).filter(([name]) => name !== 'getPlayer')
  const by = name => asked.filter(([call]) => call === name).map(call => call.slice(name === 'playSound' ? 5 : 2))
  assert.deepEqual(by('playSound'), [[[7]], [[7, 9]], [[7]], [null]])
  assert.deepEqual(by('hidePlayer'), [[null], [{ tag: 'with-permission', val: 'staff.vanish' }], [{ tag: 'only', val: ['u'] }], [{ tag: 'only', val: ['u', 'v'] }]])
  assert.deepEqual([by('damage'), by('explode')], [[[2, null, 'lava']], [[3, false, true, 7]]])
  assert.deepEqual([by('setTimeOfDay'), by('setGameRule')], [[[{ tag: 'nether' }]], [['false', { tag: 'nether' }]]])
  const [who, whom] = by('log').flat()
  assert.match(who, /^playSound: only is "Steve", not a player or its id: ask server.findPlayer\(...\) for it \(/)
  assert.match(whom, /hidePlayer hides the player it is called on/)
})

test('calls by the names they had before 0.157', async () => {
  const { plugin, take } = await run(`import { server } from 'flint-plugin'
  export default { onJoin(player) {
    console.log(server.getBlock(player), server.block === server.getBlock, player.getClient().brand, player.client().brand, Object.keys(server).includes('getBlock'))
  } }`, { block: 'minecraft:stone', client: { brand: 'vanilla' } })
  plugin.enable()
  take()
  plugin.events.onJoin(player)
  const [first] = plain(take()).filter(([name]) => name === 'log')
  assert.equal(first[2], 'minecraft:stone true vanilla vanilla false')
})

test('what only tells cannot be stopped', async () => {
  const { plugin, take } = await run(`export default { onJoin: () => false, onDeath: () => 'cancel', onQuit: () => 5, onBlockBreak: () => false }`)
  plugin.enable()
  take()
  assert.deepEqual([plugin.events.onJoin(player), plugin.events.onJoin(player), plugin.events.onDeath(player, 'x'), plugin.events.onQuit(player)], ['heard', 'heard', 'heard', 'heard'])
  assert.equal(plugin.events.onBlockBreak(player, {}, 'minecraft:stone'), 'cancel')
  assert.deepEqual(plain(take()), [['log', 'warn', 'onJoin only tells, and what it returns stops nothing: `onLogin` can keep somebody out'], ['log', 'warn', 'onDeath only tells, and what it returns stops nothing: `onDying` can save them']])
})
