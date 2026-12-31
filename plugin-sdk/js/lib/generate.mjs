// Makes two things from the plugin API: the tables the SDK goes by inside a plugin (what each
// call takes, what is filled in, what a wrong value is told), and its types for editors and
// TypeScript.
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { briefly, whereTheyAre } from '../sdk/asked.js'
import { short as shortly, whereIn } from '../sdk/own.js'
import { camel, pascal } from './wit.mjs'

/** The plugin API: next to this SDK in Flint's repository, or inside it once packed. */
const root = dirname(dirname(fileURLToPath(import.meta.url)))
const api = [root, dirname(root)].find(folder => existsSync(join(folder, 'wit', 'flint.wit')))
export const witPath = join(api, 'wit', 'flint.wit')

// What the fields of the API's types are when a plugin leaves them out: what the Rust SDK starts
// from too. A list, a flag and an optional field are not there: they are empty, false and none
// unless that file says otherwise. Whatever else is missing in it has to be given. (`calls`: the
// same of what calls take at their end.)
const { calls: ends, times, data, 'said-otherwise': otherwise, 'read-otherwise': reads, 'speaks-for': speaks, 'gives-ids': { 'of-entities': givesIds }, 'changes-them': { calls: changesThem }, 'gone-is-nothing': { calls: quiet }, 'not-asked-of': notAskedOf, elsewhere, instead, ...defaults } = JSON.parse(readFileSync(join(api, 'defaults.json'), 'utf8'))

/** The numbers of players and other entities: these take the player or the entity as well. */
const ENTITIES = new Set(['attacker', 'entity', 'id', 'ignore', 'only', 'owner', 'player', 'shooter', 'target', 'vehicle', 'viewer', 'who'])

/** What stands among an item's components, and can be said beside the rest. */
const BESIDE_AN_ITEM = `  /** This and what follows are among its \`components\`, where most of what an item can have is. */
  unbreakable?: boolean
  /** Of leather armour: \`'red'\`, \`'#ff0000'\`, \`0xff0000\`. */
  color?: number | ColorName | \`#\${string}\`
  /** It shimmers as if it were enchanted, or never does. */
  glow?: boolean
  rarity?: 'common' | 'uncommon' | 'rare' | 'epic'
  /** What is in a potion or on a tipped arrow: \`'strength'\`. */
  potion?: string
  maxStackSize?: number
  maxDamage?: number
  /** The item it looks like. */
  itemModel?: string
  customModelData?: number | GameData
  hideTooltip?: boolean
  /** Whose head it is: \`'Steve'\`. */
  profile?: string | GameData
  attributes?: GameData[]
  trim?: GameData
  /** Data of your own. */
  customData?: GameData
`

/** What else can be said in these, for what they have. */
const BESIDE = {
  'camera-shot': '  /** What it looks at from there: a place, a player or a mob. */\n  lookAt?: LocationLike | Somewhere\n',
  border: '  /** Its middle: `[0, 0]`, a place, a player. */\n  center?: LocationLike | Somewhere | [x: number, z: number]\n',
  // (What sdk/shapes.js puts where it belongs.)
  'custom-item': "  /** The same as `armour: { protection }`, or as `armour`. */\n  armor?: number | ArmourSpec\n  /** Where armour is worn: `armour: { piece }`. */\n  slot?: 'head' | 'chest' | 'legs' | 'feet' | ArmourPiece\n",
  'custom-block': `  /** Its pictures by its sides, in place of \`texture\`: \`{ top, side }\`, \`{ all, front }\`. */
  textures?: { [side in 'all' | 'side' | 'top' | 'bottom' | 'end' | 'front' | 'back' | 'left' | 'right']?: Bytes }
  /** The same as \`look: 'see-through'\`. */
  transparent?: boolean
  /** The same as \`hardness: -1\`. */
  unbreakable?: boolean
  /** The same as \`holds: { slots, opens: true }\`. */
  inventory?: number
`,
  'custom-mob': `  /** Its attribute \`max_health\`. */
  health?: number
  /** Its attribute \`attack_damage\`. */
  damage?: number
  /** Its attribute \`movement_speed\`. */
  speed?: number
  /** Its attribute \`scale\`. */
  scale?: number
  /** What it wears and holds, among its \`data\`: \`{ hand: 'iron_sword', helmet: 'golden_helmet' }\`. */
  equipment?: { [slot: string]: string | GameData }
`,
  'command-spec': '  /** The same as `opLevel: 2`: only for operators. */\n  op?: boolean\n',
  'block-drop': '  /** `min` and `max`: `2`, or `[1, 3]`. */\n  count?: number | [least: number, most: number]\n',
  'loot-entry': '  /** `minCount` and `maxCount`: `2`, or `[1, 3]`. */\n  count?: number | [least: number, most: number]\n',
  'loot-pool': '  /** The only thing among its `entries`: `{ item, chance: 0.1, count: [1, 2] }`. */\n  item?: string\n  count?: number | [least: number, most: number]\n',
}
/** What of a thing can stand under its name alone: `items: { ruby: 'item/emerald' }`. */
const SOLE = { 'custom-item': 'Bytes', 'custom-block': 'Bytes', 'custom-sound': 'Bytes' }
/** What stands for these as well. */
const ALSO = { 'button-picture': '  | (string & {})\n', dimension: '  | `${string}:${string}`\n', 'block-drops': '  | BlockDrop | Array<BlockDrop | string> | (string & {})\n', leftover: '  | (string & {})\n', 'npc-skin': '  | (string & {})\n', 'world-ground': "  | 'flat' | (string & {})\n" }
const PLACES = { location: 'Somewhere', 'block-pos': 'Somewhere', vec3: 'Point', flight: 'boolean', 'open-slot': 'number' }
/** What scripts may leave out though the API wants it, and what it is then. */
const titled = { 'display-name': "as its `name` says: 'Ruby Ore' for `ruby_ore`" }
const SPARED = { 'custom-item': titled, 'custom-block': { ...titled, texture: 'one of its `textures`' }, 'custom-mob': titled, 'custom-enchantment': titled, drawing: { dimension: 'where `at` is, or the overworld' }, 'item-menu': { rows: 'as many as its slots need' } }

const known = (api, type) => {
  const found = api.types.get(type.name)
  if (!found) throw new Error(`flint.wit has no type "${type.name}"`)
  return found
}
/** The type itself, where it is only another name for one. */
const real = (api, type) => {
  while (type?.is === 'named' && known(api, type).kind === 'alias') type = known(api, type).type
  return type
}

/** A picture, a file, pixels: nothing that is empty unless one says so. */
const isNumbers = (api, type) => /^[usf]\d/.test(real(api, type.of).is)

/** Whether a record needs nothing but one text, and can be given as that: `enchantments: 'sharpness'`. */
function isJustItsName(api, record) {
  const { kind, members } = api.types.get(record)
  const must = kind === 'record' ? members.filter(m => whenLeftOut(api, record, m) === undefined) : []
  return must.length === 1 && real(api, must[0].type).is === 'string'
}

/** What a field is when it is left out: `undefined` if it has to be given. */
function whenLeftOut(api, record, field) {
  const own = defaults[record]?.[field.name]
  if (own?.['same-as']) return { sameAs: camel(own['same-as']) }
  if (own !== undefined) return own
  const type = real(api, field.type)
  if (type.is === 'option') return null
  if (type.is === 'list') return isNumbers(api, type) ? undefined : []
  if (type.is === 'bool') return false
  if (type.is === 'named' && known(api, type).kind === 'flags') return []
  // A field that came later says what it is to plugins from before it.
  const older = field.doc.map(line => /@older: (\S+)$/.exec(line)?.[1]).find(Boolean)
  if (older === undefined) return undefined
  return /^-?[\d.]+$/.test(older) ? Number(older) : older
}

/** What the last values of a call are when they are left out, from the end: `[undefined, 1]`. */
function whenLeftOff(api, f) {
  const out = []
  for (const p of [...f.params].reverse()) {
    const [own, type] = [ends[f.name]?.[p.name], real(api, p.type)]
    const nothing = type.is === 'option' ? null : type.is === 'bool' ? false : type.is === 'list' && !isNumbers(api, type) ? [] : undefined
    if (own === undefined && nothing === undefined) break
    out.unshift(own ?? nothing)
  }
  return [...Array(f.params.length - out.length).fill(undefined), ...out]
}

// ----- the tables -----

/** The same of a field, a case or a value of a call: the ticks of a time can be said as `'10s'`, the game's data as objects. */
function compactIn(api, name, member) {
  const type = real(api, member.type)
  if (data[name]?.includes(member.name)) return type.is === 'option' ? ['option', 'snbt'] : 'snbt'
  if (!times[name]?.includes(member.name)) return compact(api, type)
  return type.is === 'option' ? ['option', ['time', compact(api, type.of)]] : ['time', compact(api, type)]
}

function compact(api, type) {
  type = real(api, type)
  if (!type) return null
  if (type.is === 'named') return pascal(type.name)
  if (type.is === 'list') return real(api, type.of).is === 'u8' ? 'bytes' : ['list', compact(api, type.of)]
  if (type.is === 'option') return ['option', compact(api, type.of)]
  if (type.is === 'tuple') return ['tuple', ...type.of.map(t => compact(api, t))]
  if (type.is === 'result') return ['result', compact(api, type.ok), compact(api, type.err)]
  return type.is
}

/**
 * What a player and what an entity is asked itself, by the calls' names in JavaScript: `player.sendMessage('hi')` is
 * `server.sendMessage(player, 'hi')`. These are the calls that take whom it is about first.
 */
export function askedOfThem(api) {
  const not = Object.fromEntries(Object.entries(notAskedOf).map(([of, names]) => [of, new Set(names.split(' '))]))
  const about = (f, names) => names.includes(f.params[0]?.name) && real(api, f.params[0].type).is === 's32' && !not.entity.has(f.name)
  const [ofPlayers, ofAll] = [['player', 'viewer'], ['id', 'entity', 'shooter']].map(names => api.functions.filter(f => about(f, names)))
  // (By their name or their UUID: `player.addScore('kills', 1)`.)
  const [holders, people] = [['holder'], ['who', 'uuid']].map(names => api.functions.filter(f => names.includes(f.params[0]?.name) && real(api, f.params[0].type).is === 'string'))
  return { Player: [...ofPlayers, ...[...ofAll, ...holders, ...people].filter(f => !not.player.has(f.name))], Entity: [...ofAll, ...holders] }
}

/** Whether a call can fail with an error of the API's own, which says of what kind it is. */
const canFail = f => f.result?.is === 'result' && f.result.err?.name === 'error'
/** What its answer is about: yes or no (`done`), or a value, which is not there or `false` if whom it was about is gone (`quiet`). */
const failsAs = f => (f.result.ok === null ? 'done' : quiet.includes(f.name) ? 'quiet' : 'gives')

/** The module `flint:tables`, which the SDK imports. `unnamed`: the calls that this plugin's file does not name. */
export function tables(api, unnamed = []) {
  const types = {}
  for (const type of api.types.values()) {
    const { kind, name, members } = type
    if (kind === 'alias') continue
    const read = {
      record: () => Object.fromEntries(members.map(m => {
        const left = whenLeftOut(api, name, m)
        return [camel(m.name), left === undefined ? [compactIn(api, name, m)] : [compactIn(api, name, m), left]]
      })),
      variant: () => Object.fromEntries(members.map(m => [m.name, compactIn(api, name, m)])),
      enum: () => members.map(m => m.name),
      flags: () => members.map(m => camel(m.name)),
    }[kind]
    types[pascal(name)] = [kind, read()]
  }
  const functions = Object.fromEntries(
    api.functions.map(f => {
      const left = whenLeftOff(api, f)
      return [camel(f.name), f.params.map((p, i) => [camel(p.name), compactIn(api, f.name, p), ...(left[i] === undefined ? [] : [left[i]])])]
    }),
  )
  const events = Object.fromEntries(api.events.map(e => [camel(e.name), compact(api, e.result)]))
  // What else plugins may call an event, as other servers do.
  const others = Object.fromEntries(Object.entries(elsewhere).map(([word, meant]) => [camel(word), meant.map(camel)]))
  // What each is told, by the names in flint.wit.
  const told = Object.fromEntries(api.events.map(e => [camel(e.name), e.params.map(p => camel(p.name))]))
  // Which of them can be stopped.
  const stops = api.events.filter(e => /can be (cancelled|denied)/i.test(e.doc.join(' '))).map(e => camel(e.name))
  const kinds = Object.fromEntries(api.events.map(e => [camel(e.name), e.params.map(p => compact(api, p.type))]))
  // What each call gives. (An error is thrown.)
  const gives = Object.fromEntries(
    api.functions.flatMap(({ name, result }) => {
      const type = result && real(api, result)
      const given = type?.is === 'result' ? type.ok : type
      return given ? [[camel(name), compact(api, given)]] : []
    }),
  )
  // What else people call what they read of a player, an item...
  const readAs = Object.fromEntries(Object.entries(reads).map(([of, own]) => [pascal(of), Object.fromEntries(Object.entries(own).flatMap(([names, is]) => names.replaceAll('-', '').split(' ').map(one => [one, camel(is)])))]))
  const theirs = Object.fromEntries(Object.entries(askedOfThem(api)).map(([of, all]) => [of, all.map(f => camel(f.name))]))
  const there = api.functions.filter(f => whereTheyAre(f.params.map(p => p.name)).length).map(f => camel(f.name))
  const fails = Object.fromEntries(api.functions.filter(canFail).map(f => [camel(f.name), failsAs(f)]))
  // What calls were called before.
  const before = Object.fromEntries(api.functions.flatMap(f => f.was.map(was => [camel(was), camel(f.name)])))
  const out = { version: api.version, fails, before, types, functions, events, told, stops, kinds, gives, theirs, there, givesIds: givesIds.map(camel), changesThem: changesThem.map(camel), reads: readAs, others, unnamed, instead: insteadOf(), otherwise: saidOtherwise(api), speaks: Object.fromEntries(Object.entries(speaks).map(([of, field]) => [pascal(of), camel(field)])) }
  return Object.entries(out).map(([name, value]) => `export const ${name} = ${JSON.stringify(value)}\n`).join('')
}

/** What people call the fields of a record, or the last values of a call, with what is right, or with components for an item. */
function saidOtherwise(api) {
  const name = of => (api.types.has(of) ? pascal(of) : camel(of))
  const words = own => Object.entries(own).flatMap(([names, is]) => names.replaceAll('-', '').split(' ').map(one => [one, typeof is === 'string' ? inOurNames(is) : is]))
  return Object.fromEntries(Object.entries(otherwise).map(([of, own]) => [name(of), Object.fromEntries(words(own))]))
}

/**
 * What does here what other servers' functions do: names of functions with spaces between them, or a sentence (which
 * names functions as `{set-slot}`, those of the SDKs as `{+target-block}`, fields as `{.op-level}` and events as `{!chat}`). With each the others' names for it,
 * in small letters.
 */
const inOurNames = text => (/^[a-z- ]+$/.test(text) ? text.split(' ').map(camel).join(' ') : text.replace(/\{([.!+]?)([a-z-]+)\}/g, (_, what, name) => (what === '.' || what === '+' ? camel(name) : what ? camel(`on-${name}`) : `server.${camel(name)}`)))
export function insteadOf() {
  return Object.fromEntries(Object.entries(instead).map(([meant, theirs]) => [inOurNames(meant), theirs.replaceAll('-', '')]))
}

// ----- the types -----

/** Which types plugins are told, and which they say. */
function uses(api) {
  const [told, said] = [new Set(), new Set()]
  const walk = (type, seen) => {
    type = real(api, type)
    if (!type) return
    if (type.is === 'named') {
      if (seen.has(type.name)) return
      seen.add(type.name)
      for (const m of known(api, type).members) walk(m.type, seen)
    } else if (type.is === 'result') {
      walk(type.ok, seen)
      walk(type.err, seen)
    } else {
      for (const of of [type.of ?? []].flat()) walk(of, seen)
    }
  }
  for (const f of api.functions) {
    walk(f.result, told)
    for (const p of f.params) walk(p.type, said)
  }
  for (const e of api.events) {
    walk(e.result, said)
    for (const p of e.params) walk(p.type, told)
  }
  for (const name of ['content', 'plugin-info']) walk({ is: 'named', name }, said)
  return { told, said }
}

const comment = (lines, indent = '') => {
  const text = lines.map(line => line.replaceAll('*/', '* /'))
  if (text.length === 0) return ''
  if (text.length === 1) return `${indent}/** ${text[0]} */\n`
  return `${indent}/**\n${text.map(line => `${indent} *${line && ' '}${line}\n`).join('')}${indent} */\n`
}
const quoted = text => `'${text}'`

/** The declarations of the API's own types, calls and events. */
export function declarations(api) {
  const { told, said } = uses(api)
  const looser = new Map()
  // Whether a plugin may say it in more ways than it is told.
  const isLooser = type => {
    type = real(api, type)
    if (!type) return false
    if (type.is !== 'named') return type.is === 'result' ? isLooser(type.ok) || isLooser(type.err) : ['u64', 's64'].includes(type.is) || [type.of ?? []].flat().some(isLooser) || (type.is === 'list' && real(api, type.of).is === 'u8')
    if (!looser.has(type.name)) {
      looser.set(type.name, false)
      const { kind, name, members } = known(api, type)
      looser.set(type.name, kind === 'variant' || kind === 'flags' || (kind === 'record' && members.some(m => whenLeftOut(api, name, m) !== undefined || isLooser(m.type))))
    }
    return looser.get(type.name)
  }
  const both = name => told.has(name) && said.has(name) && isLooser({ is: 'named', name })
  const nameOf = (name, saying) => pascal(name) + (saying && both(name) ? 'Like' : '')

  // How likely or how often something is can stand in it (`shareOf` in sdk/convert.js).
  const share = type => (type.is === 'tuple' && type.of.length === 2 && real(api, type.of[0]).is === 'named' && { f32: 'chance', u32: 'weight' }[real(api, type.of[1]).is]) || null

  function ts(type, saying) {
    type = real(api, type)
    if (!type) return 'void'
    const of = type.of
    switch (type.is) {
      case 'named':
        if (saying && type.name === 'item-stack') return 'ItemLike'
        return nameOf(type.name, saying) + (saying && isJustItsName(api, type.name) ? ' | string' : '') + (saying && Object.hasOwn(PLACES, type.name) ? ` | ${PLACES[type.name]}` : '')
      case 'string':
      case 'char':
        return 'string'
      case 'bool':
        return 'boolean'
      case 'u64':
      case 's64':
        return saying ? 'number | bigint' : 'bigint'
      case 'option':
        return `${ts(of, saying)}${saying ? ' | null' : ''} | undefined`
      case 'tuple':
        return `[${of.map(t => ts(t, saying)).join(', ')}]${share(type) && saying ? ` | (${ts(of[0], saying)} & { ${share(type)}?: number })` : ''}`
      case 'result':
        return `{ tag: 'ok', val: ${ts(type.ok, saying)} } | { tag: 'err', val: ${ts(type.err, saying)} }`
      case 'list': {
        const item = real(api, of)
        if (item.is === 'u8') return saying ? 'Bytes' : 'Uint8Array'
        const numbers = { u16: 'Uint16Array', u32: 'Uint32Array', s32: 'Int32Array', f32: 'Float32Array', f64: 'Float64Array' }[item.is]
        if (numbers) return saying ? `ArrayLike<number>` : numbers
        const inner = ts(of, saying)
        const list = /[|{]/.test(inner) ? `Array<${inner}>` : `${inner}[]`
        // What has a name or a number and one thing more can be written as an object, too.
        const [name, it, ...more] = (item.is === 'named' && api.types.get(item.name).kind === 'record' && api.types.get(item.name).members) || []
        // (Items of a menu that say no slot lie in a row.)
        if (saying && inner === 'MenuItemLike') return `(ItemLike | (ItemStackLike & { slot?: number }) | MenuItemLike)[] | MenuItemLike | Record<number, ItemLike>`
        if (saying && it && !more.length && ['string', 'u32'].includes(real(api, name.type).is)) return `${list} | ${inner} | Record<${real(api, name.type).is === 'u32' ? 'number' : 'string'}, ${ts(it.type, saying)}>`
        // What has a name and more to it can stand under its name.
        if (saying && name?.name === 'name' && real(api, name.type).is === 'string') {
          // (`{ id: 'ruby', name: 'Ruby' }`)
          const one = SPARED[item.name]?.['display-name'] ? `${inner} | WithId<${inner}>` : inner
          return `Array<${one}> | ${one} | Record<string, ${SOLE[item.name] ? `(Omit<${inner}, 'name'> & { name?: string }) | ${SOLE[item.name]}` : `Omit<${inner}, 'name'> & { name?: string }`}>`
        }
        // One alone will do.
        if (saying && (['string', 'named'].includes(item.is) || share(item))) return `${list} | ${inner}`
        if (saying && item.is === 'list' && real(api, item.of).is === 'u8') return `${list} | Bytes`
        // Some of many slots.
        if (saying && item.is === 'option') return `${list} | Record<number, ${inner}>`
        // Pairs can be written as an object.
        if (saying && item.is === 'tuple' && item.of.length === 2 && ['string', 'char'].includes(item.of[0].is)) return `${list} | Record<string, ${ts(item.of[1], saying)}>`
        return list
      }
      default:
        return 'number'
    }
  }

  const timed = (name, member, is, saying) => {
    if (saying && name === 'button-form' && member.name === 'buttons') return 'Array<string | { text: string, picture?: ButtonPicture }>'
    if (saying && name === 'content' && member.name === 'recipes') return 'Recipe[] | Recipe | Record<string, Recipe>'
    if (saying && member.name === 'spread' && real(api, member.type).name === 'vec3') return `number | ${is}`
    if (saying && member.name === 'color') return is.replace(/^number\b/, 'number | ColorName | `#${string}`')
    if (saying && name === 'template-placing' && member.name === 'turn') return `${is} | 0 | 90 | 180 | 270`
    // (`ofWords` in sdk/convert.js; what is called a name is mostly no words, but an id.)
    const words = /^(message|title|subtitle|lore|reason|header|footer|motd|hover)$/.test(member.name) || (member.name === 'name' && /^(item-stack|npc|set-list-name|set-entity-name)$/.test(name))
    if (saying && words && !name.startsWith('custom-') && name !== 'log') return is.replace(/\bstring\b(?!\[)/, 'Words').replace('string[]', 'Words[]')
    // (`uuidOf` in sdk/convert.js)
    const somebody = '{ uuid: string } | number'
    if (saying && ((name === 'follow-task' && member.name === 'whom') || (name === 'fighter' && member.name === 'defends') || (name === 'mob-task' && member.name === 'follow'))) return `${is} | ${somebody}`
    if (saying && data[name]?.includes(member.name)) return is.replace(/\bstring\b/, /^(custom-mob|disguise|spawn-entity|merge-entity-data)$/.test(name) ? 'string | EntityData' : 'string | GameData')
    return saying && times[name]?.includes(member.name) ? is.replace(/\bnumber\b/, 'Time') : is
  }

  function declare(type, saying) {
    const { kind, name, members, doc } = type
    // (Here they are asked for again whenever they are looked at later: sdk/people.js.)
    const head = comment(doc.map(line => line.replace(/, as (they were|it was) when the call was made/, '')))
    const as = nameOf(name, saying)
    if (kind === 'enum') return `${head}export type ${as} = ${members.map(m => quoted(m.name)).join(' | ')}\n`
    if (kind === 'flags') {
      const fields = members.map(m => `${comment(m.doc, '  ')}  ${camel(m.name)}${saying ? '?' : ''}: boolean\n`).join('')
      const words = members.map(m => quoted(camel(m.name))).join(' | ')
      return `${head}export ${saying ? 'type' : 'interface'} ${as} ${saying ? '= ' : ''}{\n${fields}}${saying ? ` | ${words} | Array<${words}>` : ''}\n`
    }
    if (kind === 'variant') {
      const cases = members.map(m => {
        const val = m.type && timed(name, m, ts(m.type, saying), saying)
        const keys = /-/.test(m.name) ? [camel(m.name), quoted(m.name)] : [m.name]
        const said = saying && (val ? keys.map(key => ` | { ${key}: ${val} }`).join('') : ` | ${quoted(m.name)}`)
        return `${comment(m.doc, '  ')}  | { tag: ${quoted(m.name)}${val ? `, val: ${val}` : ''} }${said || ''}\n`
      })
      // A record that only one case has speaks for it: `{ title, buttons }` is a form with buttons.
      const held = members.map(m => (m.type?.is === 'named' && known(api, m.type).kind === 'record' ? ts(m.type, true) : undefined)).filter(Boolean)
      const alone = saying ? held.filter(of => held.indexOf(of) === held.lastIndexOf(of) && !ALSO[name]?.includes(of)).map(of => `  | ${of.replace(/ \| string$/, '')}\n`) : []
      // (The rows of a form, as others say them: `byType` in sdk/convert.js.)
      const typed = name === 'form-field' ? members.map(m => `  | { type: ${quoted(m.name)}${real(api, m.type).is === 'string' ? ', text: string }' : `, default?: ${{ toggle: 'boolean', dropdown: 'string | number', slider: 'number' }[m.name] ?? 'string'} } & ${ts(m.type, false)}`}\n`) : []
      return `${head}export type ${as} =\n${cases.join('')}${alone.join('')}${typed.join('')}${(saying && ALSO[name]) || ''}`
    }
    const fields = members.map(m => {
      const left = saying ? whenLeftOut(api, name, m) : undefined
      const none = real(api, m.type).is === 'option'
      const doc = [...m.doc]
      const spared = saying ? SPARED[name]?.[m.name] : undefined
      if (spared) doc.push('', `@default ${spared}`)
      if (left !== undefined && left !== null && left !== false && !(Array.isArray(left) && !left.length)) {
        doc.push(...(doc.length ? [''] : []), `@default ${left.sameAs ? `the same as \`${left.sameAs}\`` : JSON.stringify(left).replaceAll('"', "'")}`)
      }
      const is = timed(name, m, none ? ts(real(api, m.type).of, saying) : ts(m.type, saying), saying) + (saying && name === 'item-menu' && m.name === 'open' ? ' | true' : '')
      return `${comment(doc, '  ')}  ${camel(m.name)}${left !== undefined || none || spared || (saying && speaks[name] === m.name) ? '?' : ''}: ${is}\n`
    })
    const colour = saying && members.find(m => m.name === 'colour')
    if (colour) fields.push(`  /** The same as \`colour\`. */\n  color?: ${ts(real(api, colour.type).of ?? colour.type, true)}\n`)
    // (`withComponents` in sdk/convert.js.)
    if (saying && name === 'item-stack') fields.push(BESIDE_AN_ITEM)
    if (saying && BESIDE[name]) fields.push(BESIDE[name])
    // `food: { ... }` of an item is its `behaviour: { food: { ... } }`.
    const short = saying && members.find(m => m.name === speaks[name])
    for (const one of short ? known(api, short.type).members.filter(one => one.type) : []) {
      fields.push(`${comment([`The same as \`${camel(short.name)}: { ${camel(one.name)} }\`.`], '  ')}  ${camel(one.name)}?: ${ts(one.type, true)}${name === 'custom-item' ? ({ tool: ' | ToolKind', armour: ' | ArmourPiece' }[one.name] ?? '') : ''}\n`)
    }
    // (What only one of those parts has can stand beside the name as well: `inParts` in sdk/shapes.js.)
    if (saying && name === 'custom-item') {
      const parts = known(api, short.type).members.filter(one => one.type?.is === 'named' && known(api, one.type).kind === 'record').map(one => [one, known(api, one.type).members])
      const taken = new Set([...members, ...known(api, { is: 'named', name: 'item-traits' }).members, ...known(api, short.type).members].map(one => one.name))
      const only = one => !taken.has(one.name) && parts.filter(([, own]) => own.some(({ name }) => name === one.name)).length === 1
      for (const [part, own] of parts) {
        for (const one of own.filter(only)) {
          const type = real(api, one.type).is === 'option' ? real(api, one.type).of : one.type
          fields.push(`${comment([`The same as \`${camel(part.name)}: { ${camel(one.name)} }\`.`], '  ')}  ${camel(one.name)}?: ${timed(part.type.name, one, ts(type, true), true)}\n`)
        }
      }
    }
    // (So do its traits: `asItem` in sdk/convert.js.)
    for (const one of saying && name === 'custom-item' ? known(api, { is: 'named', name: 'item-traits' }).members : []) {
      fields.push(`${comment([`The same as \`traits: { ${camel(one.name)} }\`.`], '  ')}  ${camel(one.name)}?: ${timed('item-traits', one, ts(one.type, true), true)}\n`)
    }
    // (What it hears of itself: sdk/own.js.)
    const sort = saying && { 'custom-item': 'items', 'custom-block': 'blocks', 'custom-mob': 'mobs' }[name]
    if (sort) {
      const how = e => whereIn(sort, e.params.map(p => compact(api, p.type)), e.params.map(p => camel(p.name)))?.[1]
      const those = api.events.filter(e => how(e) && (how(e) !== 'held' || /^on-(block-(break|hit|place)|interact-entity)$/.test(e.name))).map(e => camel(e.name))
      for (const own of [...Object.keys(shortly[sort]), ...those.filter(event => !Object.hasOwn(shortly[sort], event))]) {
        const event = shortly[sort][own] ?? own
        fields.push(`${comment([`${event === own ? 'The event' : `The event \`${event}\``}, told of this ${sort.slice(0, -1)} only.`], '  ')}  ${own}?: Events['${event}']\n`)
      }
    }
    return `${head}export interface ${as} {\n${fields.join('')}}\n`
  }

  const ofIds = is => is.replace(/\bnumber\b/, 'EntityId')

  // (`left`: what they are when they are left out, if plugins say them.)
  function params(list, left, call) {
    const saying = left !== undefined
    const out = []
    for (const [i, p] of list.entries()) {
      const type = real(api, p.type)
      const optional = saying && left[i] !== undefined
      const perhaps = saying && type.is === 'option' && real(api, type.of).is === 's32'
      const entity = saying && ((ENTITIES.has(p.name) && type.is === 's32') || (perhaps && (ENTITIES.has(p.name) || p.name === 'by')))
      let is = entity ? (type.is === 'option' ? 'HasId | undefined' : 'HasId') : ts(p.type, saying)
      if (optional) is = is.replace(/ \| undefined$/, '')
      // (Whoever has only the id of somebody asks the same: `askedByIds` in sdk/asked.js.)
      if (!saying && /^(attacker|by|entity|killer|shooter|source|thrower)$/.test(p.name)) is = ofIds(is)
      if (call === 'get-player') is = `${is} | string`
      else if (saying && p.name === 'only') is = 'HasId | HasId[] | null'
      else if (saying && p.name === 'seen-by') is = 'string | { only: Player | string | (Player | string)[] } | (Player | string)[] | null'
      else if (saying) is = p.name === 'holder' ? 'Player | Entity | string' : ['who', 'uuid'].includes(p.name) && type.is === 'string' && call !== 'ask' ? 'Player | string' : ['of', 'players'].includes(p.name) && is.includes('string') ? `Array<Player | string> | Player | string${optional || !is.endsWith('undefined') ? '' : ' | undefined'}` : timed(call, p, is, saying)
      out.push(`${camel(p.name).replace(/^(new|default)$/, '$1_')}${optional ? '?' : ''}: ${is}`)
    }
    return out.join(', ')
  }

  const parts = [`/** The version of the plugin API these types are of. */\nexport const apiVersion: string\n`]
  for (const type of api.types.values()) {
    // (An error is thrown, and is a `ServerError` then.)
    if (type.kind === 'alias' || type.name === 'error') continue
    const [out, into] = [told.has(type.name), said.has(type.name)]
    if (into && (!out || both(type.name))) parts.push(declare(type, true))
    if (out) parts.push(declare(type, false))
  }
  // (`asked`: as a player or an entity is asked, who then need not be said.)
  const callOf = (f, asked, without = [f.params[0]?.name]) => {
    const called = asked ? briefly(camel(f.name)) : camel(f.name)
    const isLeft = p => !asked || !without.includes(p.name)
    const those = f.params.filter(isLeft)
    const how = canFail(f) && failsAs(f)
    const result = f.result?.is === 'result' ? f.result.ok : f.result
    const isWhat = how === 'done' ? 'boolean' : ts(result, false)
    const orNothing = how === 'quiet' && !/boolean|undefined/.test(isWhat) ? ' | undefined' : ''
    const left = whenLeftOff(api, f).filter((_, i) => isLeft(f.params[i]))
    const own = those.filter(p => ends[f.name]?.[p.name] !== undefined).map(p => `\`${camel(p.name)}\`: ${JSON.stringify(ends[f.name][p.name]).replaceAll('"', "'")}`)
    const doc = [...f.doc, ...(f.name === 'get-player' ? ['Their UUID or their name will do as well.'] : []), ...(own.length ? ['', `Left out: ${own.join(', ')}.`] : []), ...(how === 'done' || how === 'quiet' ? ['', `@returns ${how === 'done' || isWhat === 'boolean' ? '`false`' : '`undefined`'} if whom or what it is about is gone.`] : []), ...(how === 'gives' ? [''] : []), ...(how ? ['@throws A `ServerError` that says why it cannot be done.'] : f.result?.is === 'result' ? ['', '@throws An `Error` that says why it cannot be done.'] : [])]
    const [head, back] = [`${comment(doc[0] === '' ? doc.slice(1) : doc, '  ')}  ${called}`, `: ${givesIds.includes(f.name) ? ofIds(isWhat) : isWhat}${orNothing}\n`]
    // (What may be left out can be named instead.)
    const first = left.findIndex(one => one !== undefined)
    const named = first >= 0 && first < left.length - 1 && !data[f.name] && real(api, those[first].type).is !== 'list'
    const besides = named ? params(those.slice(first), left.slice(first), f.name) : ''
    const more = named ? `  ${called}(${[params(those.slice(0, first), left, f.name), `more: { ${besides.replaceAll(/, (?=\w+\?: )/g, '; ')} }`].filter(Boolean).join(', ')})${back}` : ''
    // (What the last value begins with can stand before the rest of it: `asOneValue` in sdk/convert.js.)
    const last = those.length ? real(api, those.at(-1).type) : undefined
    const rest = last?.is === 'option' ? real(api, last.of) : last
    const [begins] = rest?.is === 'named' && known(api, rest).kind === 'record' ? known(api, rest).members : []
    const apart = begins && real(api, begins.type).is === 'string' ? `  ${called}(${[params(those.slice(0, -1), left, f.name).replaceAll('?: ', ': '), `${camel(those.some(p => p.name === begins.name) ? those.at(-1).name : begins.name)}: ${rest.name === 'item-stack' ? 'ItemLike' : 'string'}`, `more: Omit<${nameOf(rest.name, true)}, '${camel(begins.name)}'>${rest.name === 'item-stack' ? ' | number' : ''}`].filter(Boolean).join(', ')})${back}` : ''
    // (`server.log('Ready')`)
    const alone = { log: '  log(...what: unknown[]): void\n', 'set-sidebar': `  setSidebar(${asked ? '' : 'player: HasId, '}sidebar: { title: string; lines: string[] }): boolean\n`, 'send-title': `  sendTitle(${asked ? '' : 'player: HasId, '}all: { title: string; subtitle?: string; fadeIn?: Time; stay?: Time; fadeOut?: Time }): boolean\n`, 'add-effect': `  addEffect(${asked ? '' : 'entity: HasId, '}effect: string, duration: number | string, amplifier?: number): boolean\n`, 'set-time-of-day': "  setTimeOfDay(time: 'day' | 'noon' | 'sunset' | 'night' | 'midnight' | 'sunrise'): boolean\n", 'set-equipment': `  setEquipment(${asked ? '' : 'id: HasId, '}slots: { [slot in EquipmentSlot]?: ItemLike | null }, dropChance?: number): boolean\n`, 'highest-block': '  highestBlock(pos: BlockPosLike | Somewhere): number | undefined\n  highestBlock(x: number, z: number): number | undefined\n' }[f.name] ?? ''
    // (`setBlock(pos, 'oak_stairs', { facing: 'east' })`)
    const inState = those.length > 1 && those.at(-1).name === 'block' && last.is === 'string' ? `  ${called}(${params(those, left, f.name)}, state: Record<string, string | number | boolean>)${back}` : ''
    // (As it was called before 0.157.)
    const before = f.was.map(was => `  /** @deprecated It is \`${called}\` now. */\n  ${asked ? briefly(camel(was)) : camel(was)}(${params(those, left, f.name)})${back}`).join('')
    return `${head}(${params(those, left, f.name)})${back}${more}${apart}${inState}${alone}${before}`
  }
  const calls = api.functions.map(f => callOf(f, false))
  parts.push(`/** Everything a plugin can ask the server for. */\nexport interface Server {\n${calls.join('')}}\n`)
  // `player.sendMessage('hi')`: see sdk/asked.js.
  for (const [of, all] of Object.entries(askedOfThem(api))) {
    const fields = api.types.get(of.toLowerCase()).members.map(m => camel(m.name))
    const there = api.functions.filter(f => whereTheyAre(f.params.map(p => p.name)).length).flatMap(f => [callOf(f, true, ['at', 'only']), callOf(f, true, ['only'])])
    parts.push(`export interface ${of} {\n${[...all.filter(f => !fields.includes(briefly(camel(f.name)))).map(f => callOf(f, true)), ...there].join('')}}\n`)
  }
  const fieldsOf = of => api.types.get(of).members.map(m => camel(m.name))
  const toldOf = (of, but = []) => fieldsOf(of).filter(name => !but.includes(name)).map(quoted).join(' | ')
  parts.push(`/** The number of an entity, as \`server.spawnEntity(...)\` gives it. It is asked what the entity is asked: \`boss.addEffect('speed', '10s')\`.
 *  What it is like, \`boss.health\`, is asked for anew each time, and is \`undefined\` once it is gone. */
export type EntityId = number & { readonly id: number }
  & Readonly<Partial<Pick<Entity, ${toldOf('entity', ['id'])}>>> & Readonly<Partial<Pick<Player, ${toldOf('player', fieldsOf('entity'))}>>>
  & Omit<Entity, ${toldOf('entity')}> & Omit<Player, ${toldOf('player')}>\n`)
  const events = api.events.map(e => {
    // (Nothing comes of what it returns.)
    if (e.result?.name === 'heard') return `${comment(e.doc, '  ')}  ${camel(e.name)}?(${params(e.params)}): void | Promise<void>\n`
    const answer = ts(e.result, true)
    // (What a case takes says by itself that it is meant: `onDamage: () => 2`.)
    const [is, cases] = [real(api, e.result), []]
    if (is.is === 'named' && known(api, is).kind === 'variant') {
      const of = known(api, is).members.map(m => m.type).filter(Boolean)
      for (const sort of [/^[fsu]\d/, /^string$/, /^list$/]) cases.push(...of.filter(type => sort.test(real(api, type).is)).slice(0, 1))
    }
    const all = `${answer}${cases.map(type => ` | ${ts(type, true)}`).join('')}${is.is === 'named' ? ' | boolean' : ''} | void`
    return `${comment(e.doc, '  ')}  ${camel(e.name)}?(${params(e.params)}): ${all} | Promise<${all}>\n`
  })
  parts.push(`/** What a plugin can be told of. */\nexport interface Events {\n${events.join('')}}\n`)
  return parts.join('\n')
}

/** Names in `defaults.json` that the API does not have, for the tests. */
export function strayDefaults(api) {
  const all = new Map([...api.types.values()].filter(t => t.kind === 'record').map(t => [t.name, new Set(t.members.map(m => m.name))]))
  const has = (name, member) => (api.types.get(name)?.members ?? api.functions.find(f => f.name === name)?.params ?? []).some(m => m.name === member)
  const strayTimes = [...Object.entries(times), ...Object.entries(data)].flatMap(([name, own]) => own.filter(member => !has(name, member)).map(member => `${name}.${member}`))
  const told = new Set([...api.events.map(e => e.name), 'enable', 'disable', 'every'])
  const strayWords = Object.entries(elsewhere).flatMap(([word, meant]) => meant.filter(one => !told.has(one) || told.has(`on-${word}`)).map(one => `${word}: ${one}`))
  const calls = new Set(api.functions.map(f => f.name))
  const strayCalls = Object.entries(instead).flatMap(([meant, theirs]) => {
    const ours = /^[a-z- ]+$/.test(meant) ? meant.split(' ') : [...meant.matchAll(/\{([a-z-]+)\}/g)].map(([, name]) => name)
    const events = [...meant.matchAll(/\{!([a-z-]+)\}/g)].map(([, name]) => `on-${name}`)
    return [...ours.filter(name => !calls.has(name)), ...events.filter(name => !told.has(name)), ...theirs.split(' ').filter(name => calls.has(name))]
  })
  // (`armour` of an item is a case of its `behaviour`.)
  const caseOf = (of, name) => speaks[of] && known(api, api.types.get(of).members.find(m => m.name === speaks[of]).type).members.some(m => m.name === name)
  const strayFields = Object.entries(otherwise).flatMap(([of, own]) =>
    Object.entries(own).flatMap(([names, is]) => [...(typeof is === 'string' && !is.includes(' ') && !has(of, is) && !caseOf(of, is) ? [is] : []), ...names.split(' ').filter(one => has(of, one))]).map(one => `${of}.${one}`))
  const strayReads = Object.entries(reads).flatMap(([of, own]) => Object.entries(own).flatMap(([names, is]) => [...(has(of, is.split('.')[0]) || is.endsWith('()') ? [] : [is]), ...names.split(' ').filter(one => has(of, one))]).map(one => `${of}.${one}`))
  const strayAsked = Object.values(notAskedOf).flatMap(names => names.split(' ').filter(name => !calls.has(name)))
  const straySpeaks = Object.entries(speaks).filter(([of, field]) => !has(of, field)).map(([of, field]) => `${of}.${field}`)
  const stray = Object.entries(defaults).flatMap(([type, fields]) => Object.keys(fields).filter(field => !all.get(type)?.has(field)).map(field => `${type}.${field}`))
  // (Only the last values of a call can be left out.)
  const last = new Map(api.functions.map(f => [f.name, new Set(f.params.filter((_, i, left = whenLeftOff(api, f)) => left[i] !== undefined).map(p => p.name))]))
  return [...stray, ...[...givesIds, ...changesThem, ...quiet].filter(name => !calls.has(name)), ...strayAsked, ...strayFields, ...strayReads, ...straySpeaks, ...strayTimes, ...strayWords, ...strayCalls, ...Object.entries(ends).flatMap(([call, values]) => Object.keys(values).filter(value => !last.get(call)?.has(value)).map(value => `${call}(${value})`))]
}
