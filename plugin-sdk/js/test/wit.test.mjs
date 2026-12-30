import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { namedIn, oddOf, unknownIn, writeTypes } from '../lib/build.mjs'
import { strayDefaults, tables, witPath } from '../lib/generate.mjs'
import { camel, readWit, witOf } from '../lib/wit.mjs'
import { scriptTypes } from '../scripts/types.mjs'
import { inPlaceOf, missing, nothingAt, things, undefinedName } from '../sdk/names.js'
import { api, root } from './run.mjs'

test('flint.wit is read whole', () => {
  const text = readFileSync(join(root, '..', 'wit', 'flint.wit'), 'utf8').replace(/\/\/.*/g, '')
  assert.equal(api.functions.length + api.events.length, text.match(/: func\(/g).length - 4, 'every call and event, but for the four of the world')
  assert.equal([...api.types.values()].filter(t => t.kind !== 'alias').length, text.match(/^\s*(record|variant|enum|flags) /gm).length)
  assert.match(api.version, /^\d+\.\d+\.\d+$/)
  const place = api.types.get('block-pos')
  assert.deepEqual(place.members.map(m => m.name), ['dimension', 'x', 'y', 'z'])
  assert.match(api.functions.find(f => f.name === 'set-block').doc.join(' '), /block/)
})

test('a plugin asks for what it names', () => {
  const folder = mkdtempSync(join(root, 'test', 'names-'))
  const sdk = readdirSync(join(root, 'sdk')).filter(file => file.endsWith('.js')).map(file => join(root, 'sdk', file))
  const asked = code => {
    writeFileSync(join(folder, 'plugin.js'), code)
    const named = namedIn([...sdk, join(folder, 'plugin.js')])
    const read = readWit(witOf(readFileSync(witPath, 'utf8'), name => named(camel(name))))
    assert.deepEqual([read.events, read.types], [api.events, api.types], 'nothing else goes')
    return read.functions.map(f => f.name)
  }
  try {
    const little = asked("server.addBan('Eve')")
    assert.ok(little.includes('add-ban') && little.includes('log') && !little.includes('http-send') && !little.includes('kick') && little.length < 80, String(little))
    // (What the SDK only speaks of is no call.)
    for (const name of ['set-operator', 'remove-entity', 'show-form']) assert.ok(!little.includes(name), name)
    assert.ok(asked('onJoin(player) { player.ask({}) }').includes('show-form'))
    assert.ok(asked('const { kick: out } = server').includes('kick'))
    assert.ok(asked("fetch('https://a.org')").includes('http-send'))
    assert.ok(asked("new WebSocket('wss://a.org')").includes('socket-open'))
    assert.ok(asked("import { tcp } from 'flint-plugin'").includes('tcp-listen'))
    for (const code of ['server[name]()', 'server?.[name]()', 'for (const name in server) name', 'Object.entries(server)', 'const mine = { ...server }'])
      assert.deepEqual(asked(code), api.functions.map(f => f.name), code)
  } finally {
    rmSync(folder, { recursive: true })
  }
})

test('calls that there are not are told as a plugin is built', () => {
  const folder = mkdtempSync(join(root, 'test', 'calls-'))
  const file = join(folder, 'plugin.js')
  const odd = code => {
    writeFileSync(file, `import { after, server } from 'flint-plugin'\n${code}`)
    return unknownIn([file, join(root, 'sdk', 'run.js')], api.functions.map(f => camel(f.name))).map(line => line.replace(`${file}:`, ''))
  }
  try {
    const [players, ...more] = odd("server.log('info', 'https://a.org')\n\nserver.players()")
    assert.match(players, /^4: there is no server.players: did you mean .*server.onlinePlayers/)
    assert.deepEqual(more, [])
    assert.match(odd('server.sendMesage(a, b)')[0], /^2: there is no server.sendMesage: did you mean server.sendMessage/)
    assert.match(odd('server.giveEffect(a, b)')[0], /did you mean .*server.addEffect/)
    // What other servers call it.
    assert.match(odd('server.banPlayer(a)')[0], /: did you mean server.addBan\?$/)
    assert.match(odd('server.kickPlayer(a)')[0], /: did you mean server.kick\?$/)
    assert.match(odd('server.getMaxHealth(a)')[0], /: a player has it, and so has an entity: `maxHealth`$/)
    assert.match(odd('server.clearInventory(a)')[0], /server.setSlot without an item empties a slot$/)
    assert.match(odd('/* one\n */ server.xyzzy()')[0], /^3: there is no server.xyzzy$/)
    for (const code of ['// server.players()', '/* server.players() */', 'if (server.newCall) server.newCall()', 'my.server.players()', 'server.onlinePlayers()']) assert.deepEqual(odd(code), [], code)
    assert.deepEqual(odd('player.health = 20\nif (player.health === 5) mob.health -= 2\np.food++'), [
      '2: player.health is only what the server said, and to set it changes nothing in the game: player.setHealth(...) does',
      '3: mob.health is only what the server said, and to set it changes nothing in the game: mob.setHealth(...) does',
      '4: p.food is only what the server said, and to set it changes nothing in the game: p.setFood(...) does',
    ])
    assert.deepEqual(odd('const player = { health: 5 }\nplayer.health = 20; boss.health = 3; (player.health) => 1'), [])
    writeFileSync(file, "import { server } from './mine.js'\nserver.players()")
    assert.deepEqual(unknownIn([file], []), [])
  } finally {
    rmSync(folder, { recursive: true })
  }
})

test('what looks wrong in a plugin of plain JavaScript is told as it is built', async () => {
  const known = await import(`data:text/javascript,${encodeURIComponent(tables(api))}`)
  const folder = mkdtempSync(join(root, 'test', 'odd-'))
  const odd = (code, name = 'plugin.js') => {
    writeFileSync(join(folder, name), code)
    return oddOf([join(folder, name)], known).map(line => line.replace(`${join(folder, name)}:`, ''))
  }
  try {
    assert.deepEqual(odd("import { server } from 'flint-plugin'\nserver.broadcast(process.env.HOME)\nstorage.a = server.onlinePlayers.length\nplayr.kick()\nexport default { onEntityDeath(mob, killer) { return mob === killer } }"), [
      '5: mob is an entity and killer is an id, which are never the same: did you mean mob.id === killer?',
      '2: there is no process here: plugins run in the server and not in Node.js: `settings` are what can be set, `storage` and `db` keep things',
      "3: there is no storage: `import { storage } from 'flint-plugin'` brings it",
      '3: server.onlinePlayers is a function, and what it answers is server.onlinePlayers()',
      '4: there is no playr',
    ])
    assert.deepEqual(odd("import { server, storage as kept } from 'flint-plugin'\nkept.a = new Set(server.onlinePlayers())\nexport const b = typeof process"), [])
    // (Told once, though two things are read.)
    assert.deepEqual(odd("export default {\n  onJoin(player) {\n    player.inventory.addItem('bread')\n    player.inventory.map(String)\n  },\n}"), [
      '3: there is no player.inventory.addItem: did you mean player.giveItem(...)?',
      '4: player.inventory is a function, and what it answers is player.inventory()',
    ])
    assert.deepEqual(odd('export default {\n  onInteract({ player, pos }) {\n    if (pos) throw refuse(player.name)\n  },\n}'), [
      '2: there is no event object: each value stands by itself, onInteract(player, hand, item, block) { ... }, and `return false` stops it',
      '3: there is no refuse here: a command is given it: `({ player, args, reply, refuse }) => ...`',
    ])
    for (const [code, name] of [['let a: B = c', 'plugin.ts'], ['let let', 'plugin.js']]) assert.deepEqual(odd(code, name), [])
  } finally {
    delete things.server
    rmSync(folder, { recursive: true })
  }
})

test('names that are only elsewhere are told with what belongs in their place', () => {
  things.server = { broadcast() {} }
  try {
    assert.equal(undefinedName('storge'), 'there is no storge: did you mean storage?')
    for (const name of ['broadcast', 'brodcast']) assert.equal(undefinedName(name), `there is no ${name}: did you mean server.broadcast?`)
    assert.match(undefinedName('module'), /there is no module here: .*`export default plugin/)
    assert.equal(undefinedName('xyzzy'), undefined)
    assert.match(undefinedName('Material'), /^there is no Material here: blocks, items, .* are their ids/)
    assert.match(undefinedName('CommandError'), /`refuse\('Not now'\)`/)
    assert.match(undefinedName('logger'), /`console.log\(\.\.\.\)` writes into the log/)
    assert.match(missing('server', 'on'), /there is no server.on: events are functions of the plugin/)
    for (const name of ['on', 'events', 'registerEvents', 'addEventListener']) assert.match(undefinedName(name), new RegExp(`^there is no ${name}: events are functions of the plugin, such as onJoin`))
    for (const name of ['command', 'registerCommand', 'Command']) assert.match(undefinedName(name), new RegExp(`^there is no ${name}: commands belong to the plugin, such as commands: {`))
    assert.equal(missing('server', 'broadcast'), undefined)
    assert.match(nothingAt('event', 'player'), /^there is no event.player: an event is told of everything by itself, such as onJoin/)
    assert.equal(nothingAt('shop', 'data'), undefined)
    for (const [module, why] of [['@minecraft/server', /`server` here/], ['@minecraft/server-ui', /ask\(player/], ['node:fs', /not in Node.js: `settings`/], ['axios', /await fetch/], ['better-sqlite3', /`db` is a database/], ['express', /from npm/]]) assert.match(inPlaceOf(module), why)
  } finally {
    delete things.server
  }
})

test('the defaults are of fields the API has', () => {
  assert.deepEqual(strayDefaults(api), [])
})

test('the types say what belongs where', { timeout: 120_000 }, () => {
  writeTypes()
  const folder = mkdtempSync(join(root, 'test', 'types-'))
  try {
    writeFileSync(
      join(folder, 'plugin.ts'),
      `import { after, ask, plugin, server, settings, sleep, type Player, type Location } from 'flint-plugin'
const at: Location = server.spawnLocation()
export default plugin({
  content: { items: [{ name: 'ruby', displayName: 'Ruby', texture: new Uint8Array() }], tags: [{ kind: 'item', tag: 'minecraft:planks', members: [] }] },
  commands: {
    one: ({ player, reply }) => { if (player) reply(player.name) },
    three: { forms: [['give', { to: 'players' }, { count: { whole: [1, 64] } }], [{ name: 'on', takes: 'yes-no' }]], run: ({ given }) => server.refuse(String(given.count)) },
    // @ts-expect-error nothing takes that
    four: { forms: [[{ to: 'everybody' }]], run: () => {} },
    // @ts-expect-error what a command does is a function
    two: { run: 5 },
    five: { description: 'Arenas', join({ player, args }, name = 'main') { return name + args.length + player?.name }, admin: { reset: ({ reply }) => reply('done'), set: { opLevel: 2, forms: '<name:text>', run: ({ given }, name) => given.name + name } } },
  },
  settings: {
    welcome: { toggle: true, about: 'Greet players who join.' },
    most: { whole: 3, least: 1, most: 20 },
    wait: { time: '30s' },
    price: 0.5,
    greeting: 'Hello',
    prices: { numbers: { dirt: 0.5 } },
    lobby: { x: 0, y: 70, z: 0 },
    servers: { lobby: 'a:1' },
    // @ts-expect-error a number, not a text
    rate: { number: 'much' },
    // @ts-expect-error it takes nothing
    odd: { about: 'x' },
  },
  onSettingsChange: names => console.log(names.join()),
  async onJoin(player: Player) {
    if (settings.welcome) settings.most = 5
    server.sendMessage(player, 'hi')
    server.sendMessage(player.id, 'hi')
    server.giveItem(player, 'minecraft:stone')
    server.giveItem(player, { id: 'minecraft:stone', count: 3 })
    server.giveItem(player, 'stone', { count: 3, enchantments: ['power'] })
    // @ts-expect-error no such field
    server.giveItem(player, 'stone', { cout: 3 })
    server.joinTeam(player, 'red')
    server.setBlock(at, 'minecraft:stone')
    server.setBlock({ x: 1, y: 2, z: 3, dimension: 'nether' }, 'minecraft:stone')
    server.setBlock([1, 2, 3, 'nether'], 'minecraft:stone')
    server.spawnEntity('minecraft:pig', player)
    server.sendTitle(player, 'Hi')
    server.sendTitle(player, 'Hi', '', 0, 20)
    server.spawnParticle('minecraft:flame', player)
    // @ts-expect-error a title needs a text
    server.sendTitle(player)
    // @ts-expect-error a place has three numbers
    server.setBlock([1, 2], 'minecraft:stone')
    if (player.location.dimension.tag === 'other') server.log('info', String(player.location.dimension.val))
    // @ts-expect-error no such level
    server.setWeather('sunny')
    // @ts-expect-error no such field
    server.giveItem(player, { id: 'minecraft:stone', cout: 3 })
    // @ts-expect-error a picture is needed
    const item: import('flint-plugin').CustomItem = { name: 'a', displayName: 'A' }
    const yes: boolean | undefined = await ask(player, { confirm: { title: 'Sure?' } })
    const which: number | undefined = await ask(player, { buttons: { title: 'Which?', buttons: ['a', 'b'] } })
    await sleep(20)
    after(20, name => server.broadcast(name), player.name)
    return void [item, yes, which]
  },
  onBlockBreak: (player, pos) => pos.y > 0,
  onChat: (_, message) => ({ rewrite: message.toUpperCase() }),
  onDamage: () => 'cancel',
  // @ts-expect-error there is no such answer
  onSleep: () => 'maybe',
})
`,
    )
    const options = { strict: true, noEmit: true, target: 'es2023', lib: ['es2023'], module: 'esnext', moduleResolution: 'bundler', types: [], paths: { 'flint-plugin': ['../../flint-plugin.d.ts'] } }
    // What scripts go by has everything without an `import`.
    const scripts = join(folder, 'plugins')
    cpSync(join(root, 'examples/visits'), join(scripts, 'visits'), { recursive: true })
    cpSync(join(root, 'examples/visits.js'), join(scripts, 'visits.js'))
    cpSync(join(root, 'scripts/starter.js'), join(scripts, 'starter.js'))
    cpSync(join(root, 'scripts/jsconfig.json'), join(scripts, 'jsconfig.json'))
    writeFileSync(join(scripts, 'flint-plugin.d.ts'), scriptTypes())
    writeFileSync(join(folder, 'tsconfig.json'), JSON.stringify({ compilerOptions: options, files: ['plugin.ts', '../../files.d.ts'] }))
    const tsc = join(root, 'node_modules', 'typescript', 'bin', 'tsc')
    for (const project of [folder, join(scripts, 'jsconfig.json'), ...['examples/fortune', 'test/ground-js'].map(name => join(root, name, 'jsconfig.json'))]) {
      try {
        execFileSync(process.execPath, [tsc, '-p', project], { encoding: 'utf8' })
      } catch (error) {
        assert.fail(error.stdout || error.message)
      }
    }
  } finally {
    rmSync(folder, { recursive: true, force: true })
  }
})
