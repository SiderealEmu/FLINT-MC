// Scripts are written another way before the engine gets them: `scripts/lower.js`, here in Node.
import assert from 'node:assert/strict'
import test from 'node:test'
import { api } from '../lib/build.mjs'
import { tables as tablesOf } from '../lib/generate.mjs'
import { lowered } from '../scripts/lower.js'
import { things, undefinedName } from '../sdk/names.js'
import { neverThere } from '../scripts/nowhere.js'
import { nothingThere } from '../scripts/reads.js'
import { neverTheSame } from '../scripts/same.js'
import { typeless } from '../scripts/typeless.js'

/** What a module exports, with `given` for what it imports. */
function run(source, given = {}) {
  const { needs, body } = lowered(source)
  // (Every line of the script stays where it is, one further down.)
  assert.equal(body.split('\n').length, source.split('\n').length + 1)
  const exports = {}
  const own = (all, ofAnother) => {
    const { default: main, ...more } = Object.getOwnPropertyDescriptors(all)
    Object.defineProperties(exports, main && !ofAnother ? { default: main, ...more } : more)
  }
  const asynchronous = async (self, args, body) => {
    const steps = body.apply(self, args)
    let next = steps.next()
    while (!next.done) {
      let value, error
      try {
        value = await next.value
      } catch (e) {
        error = [e]
      }
      next = error ? steps.throw(error[0]) : steps.next(value)
    }
    return next.value
  }
  const each = of => of[Symbol.asyncIterator]?.() ?? of[Symbol.iterator]()
  new Function('$own', '$import', '$async', '$each', `'use strict';${body}`)(own, name => given[name], asynchronous, each)
  return { needs, exports }
}

test('imports and exports', () => {
  const { needs, exports } = run(
    `#!/usr/bin/env node
import a, { b as c, 'd-e' as f } from 'x' // two
import * as all from 'y'; import 'z'
export { c, f as 'an f', g as default }
export * from 'y'
export * as y from 'y'
export { one as first } from 'y'
export const { h, i: [j = 4, ...k], ...l } = { h: a, i: [undefined, 1, 2], m: all.one }, n = 5
export function g() { return n }
export class O {}
export
  let p = 6
`,
    { x: { default: 1, b: 2, 'd-e': 3 }, y: { one: 1, default: 'not this' } },
  )
  assert.deepEqual(needs, ['x', 'y', 'z'])
  const { O, g, default: main, ...others } = exports
  assert.deepEqual({ ...others }, { c: 2, 'an f': 3, one: 1, y: { one: 1, default: 'not this' }, first: 1, h: 1, j: 4, k: [1, 2], l: { m: 1 }, n: 5, p: 6 })
  assert.deepEqual([g(), main, O.name], [5, g, 'O'])
})

test('every kind of async function', async () => {
  const { exports } = run(`
const later = x => new Promise(done => setTimeout(() => done(x), 1))
export class A {
  #n = 1
  static async of() { return new A() }
  async #own(x) { return await later(this.#n + x) }
  async 'a b'() { return await this.#own(1) }
  async ['c' + 1]() { return this }
}
export const o = { async: 1, async async(/* ( */) { return 2 }, async run({ a }, b = 3) { return a + b } }
export async function sum(list, wait = later) { // a comment (
  let all = 0
  for await (const x of list)
    all += x
  await later()
  await later() || all++
  ;(await later({ add: n => (all += n) })).add(await later(1))
  return all
}
export const short = async x => await later(x) + 1
export const object = async (x) => ({ x: await later(x) })
export const nested = async () => async y => async () => { return (await later(y)) + \`\${await later('!')}\` }
export const catches = async function () {
  try {
    await (async () => { throw new Error('no') })()
  } catch ({ message }) { return message } finally { await later() }
}
export const self = { async outer() { return [1].map(() => this)[0] === self && (await (async () => this)()) === self } }
export async function first(lists) {
  outer: for await (const list of lists) {
    let y
    for await (y of list) { if (y > 2) continue outer; if (y === 2) return 'two' }
  }
}
export default async () => {
  const yes = true
  return yes
}`)
  const { A, o, sum, short, object, nested, catches, self, first } = exports
  const a = await A.of()
  assert.deepEqual([await a['a b'](), await a.c1(), await o.async(), await o.run({ a: 1 })], [2, a, 2, 4])
  assert.deepEqual([await sum([1, 2]), await short(1), await object(4), await (await (await nested())(5))()], [5, 2, { x: 4 }, '5!'])
  assert.deepEqual([await catches(), await self.outer(), await first([[3, 2], [1, 2]]), await exports.default()], ['no', true, 'two', true])
})

test('what scripts cannot have is told with its place', () => {
  const wrong = [
    ['const a = 1\nawait a', 2, 0, /nothing to wait for/],
    ['for await (const a of []) {}', 1, 0, /nothing to wait for/],
    ['const a = () => import("b")', 1, 16, /at its top/],
    ['async function* a() {}', 1, 0, /async function\*/],
    ['class A extends B { async a() { super.a() } }', 1, 32, /super/],
    ['let a =\n  ]', 2, 2, /Unexpected token/],
  ]
  for (const [source, line, column, why] of wrong) {
    assert.throws(() => lowered(source), error => error instanceof SyntaxError && error.loc.line === line && error.loc.column === column && why.test(error.message))
  }
})

test('what a script calls of things it does not name itself', () => {
  const calls = source => lowered(source).calls.map(call => call.join(' '))
  assert.deepEqual(calls('server.a(1)\nconst b = () => [server.b().c(), db.all`x`]\nserver.x.y()'), ['1 server a', '2 server b'])
  assert.deepEqual(calls('if (server.a) server.a()\nserver.b?.()\nserver?.c()\nserver["d"]()\nserver.e(server.f)'), ['3 server c', '5 server e'])
  for (const own of ["import { server } from './a.js'", 'const { server } = a', 'class server {}', 'const f = ([server]) => 1', 'try {} catch (server) {}', 'function f(a, { b: server = 1 }) {}']) {
    assert.deepEqual(calls(`${own}\nserver.a(); db.b()`), ['2 db b'], own)
  }
  assert.deepEqual(calls("import { server } from 'flint-plugin'\nserver.a()"), ['2 server a'])
})

test('what a script sets of things it did not make', () => {
  const sets = source => lowered(source).sets.map(set => set.join(' '))
  assert.deepEqual(sets('player.health = 20\nif (p.food == 3) p.food += 2\nmob.health--\nplayer.bag.size = 3; player["food"] = 2; player.food'), ['1 player health', '2 p food', '3 mob health'])
  assert.deepEqual(sets('const player = { health: 3 }, mob = new Mob()\nplayer.health = 2; mob.health = 5'), [])
})

test('TypeScript without its types', async () => {
  const source = `import { type Player, Pos, there } from 'x'
import type { Shop } from 'y'
enum Kind { Small = 1, Big }
interface Offer<T extends object = {}> {
  what: T
}
abstract class Counter {
  declare name: string
  constructor(protected readonly n: number, public step = 2) {}
  abstract next(): number
}
class Up extends Counter {
  next(): number { return this.n! + this.step }
}
function first<T>(all: T[]): T | undefined
function first(all: any[]) { return <any>all[0] satisfies unknown }
export const later = async <T,>(what: Promise<T>, to?: Pos): Promise<T> => (await what) as T
export default { up: new Up(3).next(), big: Kind.Big, first: first<number>([4]), there } as const
export type { Shop, Offer }
export { type Player }`
  const made = typeless(source)
  assert.equal(made.split('\n').length, source.split('\n').length)
  const { needs, exports } = run(made, { x: { there: true } })
  // (What only names types is not needed.)
  assert.deepEqual([needs, Object.keys(exports).sort()], [['x'], ['default', 'later']])
  assert.deepEqual(exports.default, { up: 5, big: 2, first: 4, there: true })
  assert.equal(await exports.later(Promise.resolve(6)), 6)
  assert.throws(() => typeless('let a = 1\nlet b: = 2'), e => e.loc.line === 2 && e.loc.column === 7 && /Unexpected token/.test(e.message))
})

test('what the server would look for, and is not exported', () => {
  const idle = source => lowered(source).idle.map(one => one.join())
  assert.deepEqual(idle('function onJoin(player) {}\nconst onQuit = player => 1, onLoad = 5\nconst commands = {}\nfunction help() {}'), ['1,onJoin,false', '2,onQuit,false', '3,commands,false'])
  assert.deepEqual(idle('function onJoin(player) {}\nexport default { enable() {} }'), ['1,onJoin,true'])
  for (const own of ['export function onJoin(player) {}', 'function onJoin() {}\nexport default { onJoin }', 'const commands = {}\nexport { commands }', 'let { onJoin } = all, onQuit']) assert.deepEqual(idle(own), [], own)
})

test('what is taken for the same, and never is', async () => {
  const tables = await import(`data:text/javascript,${encodeURIComponent(tablesOf(api()))}`)
  const odd = code => neverTheSame(tables, lowered(code).same).map(([line, why]) => `${line} ${why}`)
  assert.deepEqual(
    odd(`let boss, first
    const mobs = new Set(), playing = new Set()
    export function onJoin(player) { first = player; playing.add(player); boss = server.spawnEntity('pig', player); mobs.add(boss) }
    export function onDamage(player, amount, cause, attacker) { if (attacker === first || player !== first) playing.delete(attacker) }
    export function onEntityDeath(mob, killer) {
      if (mob === boss || mob.id === boss) mobs.delete(mob)
      mobs.has(mob.id)
      for (const one of server.onlinePlayers()) if (killer == one || one === first || one.id === killer) playing.has(one)
      const by = server.onlinePlayers().find(p => p === killer)
    }
    export function onMount(rider, vehicle) { if (rider !== first || vehicle === boss?.id) return false }`),
    [
      '4 attacker is an id and first is a player, which are never the same: did you mean attacker === first.id?',
      '4 playing holds players, and attacker is an id: did you mean playing.delete(server.getPlayer(attacker))?',
      '6 mob is an entity and boss is an id, which are never the same: did you mean mob.id === boss?',
      '6 mobs holds ids, and mob is an entity: did you mean mobs.delete(mob.id)?',
      '8 killer is an id and one is a player, which are never the same: did you mean killer == one.id?',
      '9 p is a player and killer is an id, which are never the same: did you mean p.id === killer?',
      '11 rider is an entity and first is a player, which are never the same: did you mean rider.id !== first.id?',
      '11 vehicle is an entity and boss.id is an id, which are never the same: did you mean vehicle.id === boss.id?',
    ],
  )
  // Whatever may be something else is left alone.
  for (const code of [
    'let a = server.spawnEntity("pig", 1); a = 5; export function onEntityDeath(mob, killer) { mob === a; killer === 7; mob === undefined }',
    'const ids = [1, 2]; export function onEntityDeath(mob, killer) { ids.includes(killer); ids.includes(mob); killer === other(mob) }',
    'let a = b, b = a; a === b; export const x = { onDeath(player, message) { player === message; player === this } }',
    'const all = []; all.push(server.getEntity(5)); all.push(server.spawnEntity("pig", 1)); export function onEntityDeath(mob) { all.includes(mob) }',
  ])
    assert.deepEqual(odd(code), [], code)
})

test('what is read of players and entities that is nowhere', async () => {
  const tables = await import(`data:text/javascript,${encodeURIComponent(tablesOf(api()))}`)
  const odd = code => {
    const { reads } = lowered(`export default { ${code} }`)
    return reads.flatMap(([line, ...read]) => {
      const said = []
      const why = nothingThere(tables, code => (code.startsWith('player.heal(') ? 'there is player.setHealth' : code === 'entity.heal(' ? 'there is no entity.heal: did you mean entity.setHealth(...)?' : code === 'player.boom(' && 'there is no player.boom: did you mean server.explode?'), (of, block) => said.push(`${of}: ${block}`), ...read)
      return why ? [why] : said
    })
  }
  assert.deepEqual(odd("onJoin(player) { if (player.hp < 3 || player.location.world) player.heal('x', player.name.length, player.heldItem?.amount) }"), [
    'there is no player.hp: did you mean player.health?',
    'there is no player.location.world: did you mean player.location.dimension?',
    'there is player.setHealth',
    'there is no player.heldItem.amount: did you mean player.heldItem.count?',
  ])
  assert.deepEqual(odd("onEntityDeath: (e, killer) => { if (killer && e.type === 'a') e.kind.startsWith('b'); setTimeout(() => e.pos, 5) }"), ['there is no e.type: did you mean e.kind?', 'there is no e.pos: did you mean e.location?'])
  assert.deepEqual(odd("onDamage(player, amount, cause, attacker) { cause.type; attacker?.name; attacker.location.world; attacker.kind === 'pig'; attacker + 1; amount.toFixed(2) }").sort(), [
    "attacker.kind is never 'pig': it is the whole id, 'minecraft:pig'",
    'there is no attacker.location.world: did you mean attacker.location.dimension?',
    'there is no cause.type: cause is a text (onDamage is told player, amount, cause, attacker)',
  ])
  assert.deepEqual([...new Set(odd("onDamage(player, amount, cause, attacker) { attacker.heal(3); attacker?.itemInHand?.id; player.data.coins }, onJoin(player) { server.spawnEntity('pig', player).heal(3) }"))], [
    'there is no attacker.heal: did you mean attacker.setHealth(...)?',
    'there is no attacker.itemInHand: did you mean attacker.heldItem?',
    "player.data is a function, and keeps nothing: what a plugin keeps of each player is a table, storage.table('coins', 0)",
    'there is no server.spawnEntity(...).heal: did you mean server.spawnEntity(...).setHealth(...)?',
  ])
  assert.match(odd('commands: { a: ({ player }) => player.foo, b: { c: { run({ player: who }) { who.opLevel.x } } } }').join(), /^there is no player.foo: it has id, uuid, .*,there is no who.opLevel.x: who.opLevel is a number$/)
  assert.deepEqual(odd("commands: { a: call => call.player.hp + call.args.x, b(c) { const { player } = c, who = c.player; player.uid; who.heldItem.amount; c.player.heal('x') }, c(call) { call = {}; call.player.hp }, d(call) { call.name } }").map(why => why.split(': ')[0].split(' was')[0]), ['there is no call.player.hp', 'there is no player.uid', 'there is no who.heldItem.amount', 'there is no c.player.heal', 'a command is given its call first, which has no name'])
  assert.equal(odd('onJoin(player) { player.world.boom(player.location, 4) }')[0], 'there is no player.world: did you mean server.explode?')
  assert.deepEqual(odd("onInteract(player, hand, item, block) { if (block.type === 'stone') block.offset(0, 1, 0) }, onBlockBreak(player, pos, block) { pos.block }"), [
    'there is no block.type: server.getBlock(block) says what stands there',
    'there is no pos.block: server.getBlock(pos) says what stands there',
  ])
  const noEvent = 'there is no event object: each value stands by itself, onChat(player, message) { ... }, and `return false` stops it'
  for (const code of ['onChat(event) { event.message }', 'onChat(e) { e.message += 1 }', 'onChat: ev => { ev.cancelled = true }', 'onChat: evt => evt.preventDefault()']) assert.equal(odd(code)[0], noEvent)
  assert.deepEqual(odd('onQuit({ player }) {}'), ['there is no event object: each value stands by itself, onQuit(player) { ... }'])
  // Taken apart, and what has another name than it is.
  // (`link.js` tells it once.)
  assert.deepEqual(odd('onDeath(player, { killer }) {}, onChat({ player, message }) {}, onJoin: ({ name, uuid: who, hp, ...rest }) => name, onQuit({ location: { x } }) {}, onRespawn: ({ sendMessage }) => 1'), [
    'there is no message.killer: message is a text (onDeath is told player, message), and player.killer() says that',
    noEvent,
    noEvent,
    'there is no player.hp: did you mean player.health?',
    'player.sendMessage is a function, and what it answers is player.sendMessage(...)',
  ])
  assert.deepEqual(odd("onDeath(player, killer) { killer.giveItem('diamond') }"), ['there is no killer.giveItem: killer is a text (onDeath is told player, message), and player.killer() says that'])
  assert.deepEqual(odd("commands: { a: ({ player, sender }) => 1, b: { args: { to: 'player' }, run({ to, amount }) {} }, c: { forms, run({ who }) {} }, 'd <who>': ({ who, reply }) => 1, e: { forms: ['x <y>', ['z', { q: 'whole' }]], run: ({ x, y, q }) => 1 }, f: { ...more, run({ g }) {} } }").map(why => why.split(':')[0]), [
    "there is no sender in a command's call", "there is no amount in a command's call"])
  assert.deepEqual(odd('onClick({ player }) {}, onClose: ({ items }) => 1'), [])
  // Rows of a table, by who they belong to.
  const inTables = lowered(`const homes = storage.table('homes', {})
    export default { onJoin(player) { homes[player].a = homes[player.uuid]; homes.get(player.uuid) }, onQuit: () => { for (const player in homes) homes[player].b(); homes.forEach(print); homes.hasOwnProperty('a') },
      commands: { a: ({ player }) => homes[player], b: call => homes[call.player.uuid] } }`).reads
  const plainly = inTables.map(([, ...read]) => nothingThere(tables, () => undefined, () => {}, ...read)).filter(Boolean)
  assert.deepEqual(plainly, [
    'homes[player] goes by their name, which can change: did you mean homes[player.uuid]?',
    'there is no homes.get(...): a table is used like an object, homes[key]',
    'there is no homes.forEach(...): a table is used like an object, and Object.values(homes) are its rows',
    'homes[player] goes by their name, which can change: did you mean homes[player.uuid]?',
  ])
  // The other ways to say what a plugin has.
  const [first, second] = odd("commands: [{ name: 'a', run: ({ player }) => player.hp }, { name: 'b', run(call) { call.kick('') } }]")
  assert.match(`${first}, ${second}`, /^there is no player.hp: did you mean player.health\?, a command is given its call first/)
  const { reads } = lowered('export function onJoin(player) { player.hp }\nexport const commands = { a: ({ player }) => player.xp }')
  assert.deepEqual(reads.map(([line, what, , path]) => [line, [what].flat()[0], path[0]]), [[1, 'onJoin', 'hp'], [2, 'Player', 'xp']])
  // Players and entities are asked themselves.
  assert.deepEqual([...new Set(odd("onJoin(player) { player.sendMessage('hi'); player.inventory()[0]; server.onlinePlayers()[0]?.hide(player); player.inventory.length }, onEntityDeath(mob) { mob.remove(); mob.sendMessage }"))], [
    'player.inventory is a function, and what it answers is player.inventory()',
    'there is no mob.sendMessage: only players have it, and server.getPlayer(mob.id) is the player, if it is one',
  ])
  // What the words above a command name is typed as well.
  assert.deepEqual(odd("commands: { 'set <block:block>': { permission: 'a.b', run: ({ player, block }) => block + player.name } }"), [])
  // What somebody has is asked of them.
  assert.deepEqual(odd("onJoin(player) { player.inventory.addItem('bread'); player.inventory.clear(); player.inventory.contains('bread') }").filter(why => !why.includes('is a function')), [
    'there is no player.inventory.addItem: did you mean player.giveItem(...)?',
    'there is no player.inventory.clear: did you mean player.clearInventory()?',
    'there is no player.inventory.contains: did you mean player.countItems(...)?',
  ])
  // A command is given its call, or the player if it says so.
  assert.deepEqual(odd("commands: { a: player => player.sendMessage('x' + player.location.x), b(player) { player.hp; player.reply('x') }, c(sender, args) { sender.sendMessage(args[0]) } }").map(why => why.split(':')[0]), ['there is no player.hp', 'there is no player.reply'])
  assert.deepEqual(odd("commands: { 'a <name> [level:1..5]': call => call.name + call.level + call.uuid }").map(why => why.split(':')[0]), ['a command is given its call first, which has no uuid'])
  assert.deepEqual([...new Set(odd("commands: { a: call => call.sendTitle('x' + call.location.x), b(call) { call.reply(call.args.length); call.other }, c: { run(p, args) { p.ask({}) } }, d: { forms: '<args>', run(call, args) {} }, e: { args: { name: 'word' }, run(call) { call.name } }, f: { forms: 'a [name]', run(call) { call.name } } }"))], [
    'a command is given its call first, which has no sendTitle: `({ player }) => ...` takes the player out of it, and that has player.sendTitle',
    'a command is given its call first, which has no location: `({ player }) => ...` takes the player out of it, and that has player.location',
    'a command is given its call first, which has no ask: `({ player }) => ...` takes the player out of it, and that has player.ask',
  ])
  // What it is compared with.
  assert.deepEqual(odd("onBlockBreak(player, pos, block) { if (block === 'stone' || 'dirt' != block) return; switch (block) { case 'a': case 'b': } if (['c', 'd'].includes(block)) f(block === other, block.includes('ore')) }"), ['block: stone', 'block: dirt', 'block: a', 'block: b', 'block: c', 'block: d'])
  assert.deepEqual(odd("a() { if (server.getBlock(pos) === 'x') { const under = server.getBlock(pos); under == 'y'; const over = server.getBlock(pos); over == 'z' } let over = 'z' }"), ['server.getBlock(...): x', 'under: y', 'over: z'])
  // What the server gave.
  const given = code => odd(`onJoin(x) { ${code} }`)
  assert.deepEqual(given("const b = server.getBlock(x); b.type; server.getPlayer(1).hp; server.getPlayer(1)?.health; let p = server.findPlayer('a'); p?.gameMode === 'Creative'; p.name.size"), [
    "there is no b.type: a block is a text, 'minecraft:oak_stairs[facing=north,half=bottom]', so b.startsWith('minecraft:oak_stairs') or b.includes('half=bottom')",
    'there is no server.getPlayer(...).hp: did you mean server.getPlayer(...).health?',
    "p.gameMode is never 'Creative', but one of survival, creative, adventure, spectator",
    'there is no p.name.size: p.name is a text',
  ])
  assert.deepEqual(odd('onInteract(player, hand, item) { if (item?.data) return false }'), ['there is no item.data: did you mean itemData(item)?'])
  assert.deepEqual(given('for (const p of server.onlinePlayers()) p.hp; server.onlinePlayers().filter(q => q.xp).sort((a, b) => a.name.length - b.level.x).map(r => r.name)'), [
    'there is no p.hp: did you mean p.health?', 'there is no q.xp: did you mean q.level?', 'there is no b.level.x: b.level is a number'])
  assert.deepEqual(given('const all = [...server.onlinePlayers()]; all[0].hp; all.find(p => p.name).hp; all.size; all.length; all.at(0).name; all.forEach(p => { p.hp = 1; p.hp })'), [
    'there is no server.onlinePlayers(...)[0].hp: did you mean server.onlinePlayers(...)[0].health?', 'there is no server.onlinePlayers(...)[0].hp: did you mean server.onlinePlayers(...)[0].health?', 'there is no all.size: all is a list'])
  for (const code of ["let p = server.getPlayer(1); p = { hp: 1 }; p.hp", 'const p = server.getPlayer(1); all.map(p => p.hp)', 'const p = mine.getPlayer(1); p.hp', 'server.readBlocks(a, b).blocks.buffer', 'server.nothing(1).hp', 'const s = server.schedule(1); s.toFixed()'])
    assert.deepEqual(given(code), [], code)
  assert.deepEqual(odd("onEntityDeath(entity) { entity.kind === 'zombie'; entity.item?.id === 'minecraft:stone'; entity.name === 'zombie' } , onJoin(player) { player.gameMode === 'Survival'; player.gameMode === 'creative'; player.location.dimension !== 'nether' }"), [
    "entity.kind is never 'zombie': it is the whole id, 'minecraft:zombie'",
    "player.gameMode is never 'Survival', but one of survival, creative, adventure, spectator (onJoin is told player)",
    "player.location.dimension is no text, and never 'nether': dimensionId(player.location.dimension) is one, such as 'minecraft:overworld'",
  ])
  // What a plugin keeps: of one kind, wherever it is put there.
  const inFile = code => lowered(code).reads.map(([line, ...read]) => [line, nothingThere(tables, () => undefined, () => {}, ...read)]).filter(([, why]) => why).map(([line, why]) => `${line} ${why}`)
  const kept = `let boss, other = null, mixed, count = 0
    class Boss {
      mob = null
      constructor(at) { this.mob = server.spawnEntity('pig', at); this.phase = 1; this.phase.x; this.either = server.getBlock(at); this.either = 5 }
      tick() { if (this.mob.hp < 5 || this.mob.kind === 'pig') this.mob.health = 9; this.mob.addEffect('speed'); this.either.x }
    }
    export function onJoin(player) { boss = server.spawnEntity('pig', player); boss.health = 5; mixed = server.spawnEntity('pig', player); mixed = new Boss(); count += boss.health }
    export function onQuit() { boss?.hp; boss = null; other.hp; mixed.hp; count.x; [].map(count => count.hp) }`
  assert.deepEqual(inFile(kept), [
    '5 there is no this.mob.hp: did you mean this.mob.health?',
    "5 this.mob.kind is never 'pig': it is the whole id, 'minecraft:pig'",
    '5 this.mob.health is only what the server said, and to set it changes nothing in the game: this.mob.setHealth(...) does',
    '7 boss.health is only what the server said, and to set it changes nothing in the game: boss.setHealth(...) does',
    '8 there is no boss.hp: did you mean boss.health?',
  ])
  assert.deepEqual(inFile("let one\nfunction a() { one = server.getBlock(at) }\nfunction b(one) { one.x }\nfunction c() { one.type }"), [])
  // The plugin's own is wherever it was put, and nobody calls their own `hp`.
  assert.deepEqual(odd("onJoin(player) { player.mined ??= 0 }, onQuit(player) { player.mined.x; player.mind }, onChat(player) { player.gamemode = 1 }, onDeath(player) { player.gamemode }").map(why => why.split(/[:,]/)[0]), [
    'there is no player.mind',
    'there is no player.gamemode',
  ])
  // What may be something else.
  for (const code of ['onJoin(player) { player = {}; player.hp }', 'onJoin(player) { for (const player of all) player.hp }', 'onJoin(player) { player.hp = 5; return player.hp }', 'onJoin(player) { this.player.hp; player[hp] }', 'onOdd(player) { player.hp }', 'enable(player) { player.hp }', 'onJoin(player) { all.map(player => player.hp) }', 'onJoin({ name }) { name.x }'])
    assert.deepEqual(odd(code), [], code)
})

test('names that nobody made, and what is not asked for', async t => {
  things.server = { broadcast: 1, onlinePlayers: 1, scoreboard: 1 }
  t.after(() => delete things.server)
  const tables = await import(`data:text/javascript,${encodeURIComponent(tablesOf(api()))}`)
  const odd = code => neverThere(tables, name => ['server', 'reply', 'storage', 'every'].includes(name) || name in globalThis, undefinedName, lowered(code).nowhere).map(([line, why]) => `${line} ${why}`)
  assert.deepEqual(
    odd(`const players = server.onlinePlayers
    let score = 0
    export function onJoin(player) { playr.kick('no'); scoer += 1; count = 2; World.of(player) }
    export const commands = { top() { for (const one of server.onlinePlayers) reply(one.name); return new Set(server.onlinePlayers) } }
    const much = server.currentTick + 5, many = server.onlinePlayers.length, said = \`\${server.currentTick}\``),
    [
      '1 server.onlinePlayers is a function, and what it answers is server.onlinePlayers()',
      '3 there is no playr: did you mean player?',
      '3 there is no scoer: did you mean score?',
      '3 there is no count yet: `let count` makes it, there or at the top of the file',
      `3 ${undefinedName('World')}`,
      '4 server.onlinePlayers is a function, and what it answers is server.onlinePlayers()',
      '4 server.onlinePlayers is a function, and what it answers is server.onlinePlayers()',
      '5 server.currentTick is a function, and what it answers is server.currentTick()',
      '5 server.onlinePlayers is a function, and what it answers is server.onlinePlayers()',
      '5 server.currentTick is a function, and what it answers is server.currentTick()',
    ],
  )
  assert.equal(odd('import { server } from "flint-plugin"; server.onlinePlayers.length').length, 1)
  // Whatever is there, in whichever way it was made, and functions that are meant themselves.
  for (const code of [
    'import { a as b } from "./c.js"; import * as d from "./c.js"; import e from "./c.js"; b(d.x, e); export { b as f }; export * from "./c.js"',
    'const { a, b: { c = 5 }, ...d } = {}, [e, , ...f] = []; a + c + d + e + f; g(); function g({ h }, i = h, ...j) { return h + i + j.length + arguments.length }',
    'class A { b = 1; #c = 2; d() { return this.#c + this.b } static e = 5 }; new A(); const F = class G { h() { return G } }; F.e; ({ i: 5, j() {}, get k() { return 1 } }).i',
    'outer: for (const a of [1]) { for (let b = 0; b < 1; b++) continue outer; break outer } try { a() } catch (error) { console.log(error) } function a() {}',
    'typeof Material === "undefined" || Material.x; new Map([[NaN, undefined], [Infinity, null]]); globalThis.x; JSON.parse("1"); let y; y = 5; (z => z)(1)',
    'import { server as mc } from "flint-plugin"; mc.broadcast("x"); import { server } from "./mine.js"; server.onlinePlayers.length',
    'every(20, server.saveWorld); if (server.onlinePlayers) reply("x"); const all = server.onlinePlayers; all().length; const o = { all: server.onlinePlayers }; typeof server.onlinePlayers',
    'const f = server.onlinePlayers ?? (() => []); server.broadcast.name; server.onlinePlayers.call(server); function g(server) { return server.onlinePlayers.length }',
  ])
    assert.deepEqual(odd(code), [], code)
})
