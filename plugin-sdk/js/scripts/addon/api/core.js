// What the parts of the scripts' API share. (The names in this folder are Mojang's: `@minecraft/server`, as add-ons'
// scripts use it. What each does here is asked of Flint, so that it does the same for players of both editions.)
import { server } from '../../../sdk/server.js'

/** The add-on whose scripts run, once `begin` was called. */
export const own = {
  /** @type {import('../files.js').Addon} */
  addon: undefined,
  /** The API's version that the add-on asks for: 1 or 2. */
  version: 2,
  /** Its mobs by their ids: `{ families, properties, components }`. */
  mobs: new Map(),
  /** The predicates for what somebody has to have in a bag: their names by their JSON. */
  predicates: new Map(),
  /** Whether the plugin was started: before that, nothing can be asked of the server. */
  running: false,
  /** Things that fly, by the number Flint has for each: what the add-on calls them. */
  called: new Map(),
}

/** What `isValid` of something that is there says: a function in version 1. */
export const valid = () => own.version > 1 || (() => true)
/** Gives a class its `isValid`, by `isThere`. */
export const validates = type =>
  Object.defineProperty(type.prototype, 'isValid', {
    get() {
      return own.version > 1 ? this.isThere : () => this.isThere
    },
  })

const told = new Set()

/** Says once in the log what the scripts want that Flint does not do. */
export function lacks(what) {
  if (told.has(what)) return
  told.add(what)
  const text = `it uses ${what}: that does nothing here`
  if (own.running) server.log('warn', text)
  else own.addon.note(text)
}

/** Runs a script's function; what goes wrong in it is told and ends nothing else. */
export function safely(what, run) {
  try {
    const result = run()
    result?.then?.(undefined, error => broken(what, error))
    return result
  } catch (error) {
    broken(what, error)
    return undefined
  }
}
const broken = (what, error) => server.log('error', `${what}: ${own.trace?.(error) ?? error}`)

export const number = (value, otherwise = 0) => (Number.isFinite(value) ? value : otherwise)
export const list = value => (value === undefined || value === null ? [] : Array.isArray(value) ? value : [value])
export const full = id => (String(id).includes(':') ? String(id) : `minecraft:${id}`)
export const short = id => String(id).replace(/^minecraft:/, '')
export const capital = word => word[0].toUpperCase() + word.slice(1)

export const vector = ({ x, y, z }) => ({ x, y, z })
export const plus = (a, b) => ({ x: a.x + b.x, y: a.y + b.y, z: a.z + b.z })
export const times = (a, by) => ({ x: a.x * by, y: a.y * by, z: a.z * by })
export const length = ({ x, y, z }) => Math.hypot(x, y, z)
export const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z)
/** A place as Flint takes it. */
export const place = (dimension, { x, y, z }, { yaw = 0, pitch = 0 } = {}) => ({ dimension, x, y, z, yaw, pitch })
export const cell = (dimension, { x, y, z }) => ({ dimension, x: Math.floor(x), y: Math.floor(y), z: Math.floor(z) })
/** Where one looks, as an arrow of length 1. */
export function direction({ yaw, pitch }) {
  const [a, b] = [(yaw * Math.PI) / 180, (pitch * Math.PI) / 180]
  return { x: -Math.sin(a) * Math.cos(b), y: -Math.sin(b), z: Math.cos(a) * Math.cos(b) }
}
/** The turn of someone who looks from one place to another. */
export function towards(from, to) {
  const [x, y, z] = [to.x - from.x, to.y - from.y, to.z - from.z]
  return { yaw: (-Math.atan2(x, z) * 180) / Math.PI, pitch: (-Math.atan2(y, Math.hypot(x, z)) * 180) / Math.PI }
}

const dimensions = { overworld: 'overworld', nether: 'nether', 'the-end': 'the_end' }
/** `minecraft:the_end` for Flint's `the-end`. */
export const dimensionId = of => (typeof of === 'string' ? `minecraft:${dimensions[of]}` : (server.dimensions().find(one => one.dimension.val === of.val)?.id ?? 'minecraft:overworld'))
/** The same as Java's commands have it. */
export const javaDimension = of => dimensionId(of).replace(':nether', ':the_nether')
/** What Flint calls a structure or a pool of pieces (`template_pool`), of the add-on's or the game's. */
export const flintsOf = (folder, id) => own.jigsaws.own(folder, id) ?? full(id).toLowerCase()
export function dimensionOf(id) {
  const found = Object.entries(dimensions).find(([, name]) => name === short(id).replace('the_nether', 'nether'))?.[0]
  return found ?? server.dimensions().find(one => one.id === full(id))?.dimension
}
export const sameDimension = (a, b) => (typeof a === 'string' ? a === b : a?.val === b?.val && a?.tag === b?.tag)

/** A text of Bedrock's (`{ rawtext: [{ translate: 'cool.hello', with: ['Alex'] }] }`) as one with `§` codes, for this player. */
export function textOf(message, player) {
  if (message === undefined || message === null) return ''
  if (Array.isArray(message)) return message.map(one => textOf(one, player)).join('')
  if (typeof message !== 'object') return String(message)
  if (message.rawtext) return textOf(message.rawtext, player)
  if (message.text !== undefined) return String(message.text)
  if (message.translate !== undefined) {
    const given = Array.isArray(message.with) ? message.with.map(one => textOf(one, player)) : list(message.with?.rawtext).map(one => textOf(one, player))
    return translated(String(message.translate), given, player)
  }
  if (message.score) return String(server.score(message.score.name === '*' && player ? player.name : message.score.name, message.score.objective) ?? '')
  if (message.selector) {
    const by = player?.flint ?? player?.id
    const at = server.getEntity(by ?? -1)?.location ?? server.spawnLocation()
    return server.select(message.selector, at, by).map(one => one.name ?? short(one.kind)).join(', ')
  }
  return ''
}

/** `%%2` and `%cool.hello` in a text are what players read, as well as `%s` and `%1`. */
function translated(key, given, player) {
  const language = player ? server.playerLanguage(player.flint ?? player.id) : 'en_us'
  const found = said(key, language)
  if (found !== undefined) return filled(found, given)
  if (!key.includes('%%') && !/%[a-z]/i.test(key)) return server.translate(javaKey(key), given, language) ?? key
  return filled(key, given).replace(/%([a-z][\w.]*[a-z0-9])/gi, (whole, word) => said(word, language) ?? server.translate(javaKey(word), [], language) ?? whole)
}
/** Java's name for a text of the game's: `item.apple.name` is `item.minecraft.apple` there. */
function javaKey(key) {
  const [, kind, name] = /^(item|tile|entity)\.(.+)\.name$/.exec(key) ?? []
  if (!kind) return key
  const id = (kind === 'entity' ? own.entityNamed : own.itemNamed)(name)
  if (!id) return key
  const as = one => `${one}.${id.replace(':', '.')}`
  return kind === 'entity' ? as('entity') : (['item', 'block'].map(as).find(key => server.translate(key, [], 'en_us') !== undefined) ?? key)
}
/** A text of the add-on's own. */
const said = (key, language) => own.addon.textsIn(language)?.get(key) ?? own.addon.say(key)
/** Puts in what a text leaves out: `%s`, `%1`, `%1$s`, `%%s`. */
function filled(text, given) {
  let next = 0
  return text.replace(/%%?(?:(\d+)(?:\$[sdf])?|[sdf](?![\w.]))/g, (whole, which) => given[which ? Number(which) - 1 : next++] ?? '')
}

// ----- small things to keep: dynamic properties -----

const kept = value => {
  if (value === null || !(['boolean', 'number', 'string'].includes(typeof value) || Number.isFinite(value?.x))) throw new TypeError('a dynamic property is a boolean, a number, a text or a place')
  return JSON.stringify(typeof value === 'object' ? vector(value) : value)
}

/** Gives a class `getDynamicProperty` and its kin. `keep(self)`: `{ get(key), set(key, text or undefined), keys() }`. */
export function keeps(type, keep) {
  const own = {
    getDynamicProperty(name) {
      const text = keep(this).get(String(name))
      return text === undefined ? undefined : JSON.parse(text)
    },
    setDynamicProperty(name, value) {
      keep(this).set(String(name), value === undefined ? undefined : kept(value))
    },
    setDynamicProperties(values) {
      for (const [name, value] of Object.entries(values)) this.setDynamicProperty(name, value)
    },
    getDynamicPropertyIds() {
      return keep(this).keys()
    },
    getDynamicPropertyTotalByteCount() {
      const all = keep(this)
      return all.keys().reduce((sum, name) => sum + name.length + (all.get(name)?.length ?? 0), 0)
    },
    clearDynamicProperties() {
      for (const name of keep(this).keys()) keep(this).set(name, undefined)
    },
  }
  Object.defineProperties(type.prototype, Object.getOwnPropertyDescriptors(own))
}

/** What the server keeps for this add-on under names that begin so. */
export const shelf = begin => ({
  get: name => server.storageGet(begin + name),
  set: (name, text) => (text === undefined ? server.storageDelete(begin + name) : server.storageSet(begin + name, text)),
  keys: () => server.storageKeys(begin).map(name => name.slice(begin.length)),
})
