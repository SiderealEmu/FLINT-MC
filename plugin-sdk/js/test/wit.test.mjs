import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { writeTypes } from '../lib/build.mjs'
import { strayDefaults } from '../lib/generate.mjs'
import { scriptTypes } from '../scripts/types.mjs'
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
    // @ts-expect-error a command has to do something
    two: {},
  },
  settings: {
    welcome: { toggle: true, about: 'Greet players who join.' },
    most: { whole: 3, least: 1, most: 20 },
    wait: { time: '30s' },
    prices: { numbers: { dirt: 0.5 } },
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
    server.setBlock(at, 'minecraft:stone')
    server.setBlock({ x: 1, y: 2, z: 3, dimension: 'nether' }, 'minecraft:stone')
    if (player.location.dimension.tag === 'other') server.log('info', String(player.location.dimension.val))
    // @ts-expect-error no such level
    server.log('loud', 'x')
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
