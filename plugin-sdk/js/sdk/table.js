// Tables that keep themselves: `const homes = storage.table('homes', {})`, and then `homes[player.uuid].cave = player.location`.
// Each row is in the storage by a name of its own (`homes/<its key>`), and goes there when whoever changed it is done.
import { Promise, later } from './promise.js'
import { server, sorts } from './server.js'

/** A place that was kept can be asked what every other can: `home.distance(player.location)`. */
export function placed(value) {
  if ((typeof value.dimension === 'string' || value.dimension?.tag) && [value.x, value.y, value.z].every(n => typeof n === 'number')) Object.setPrototypeOf(value, sorts[typeof value.yaw === 'number' ? 'Location' : 'BlockPos'])
  return value
}
/** What JSON says, with its places. */
export const read = text => JSON.parse(text, text.includes('"dimension"') ? (_, value) => (value === null || typeof value !== 'object' ? value : placed(value)) : undefined)

/** (What `server.storageSet` put there need not be JSON.) */
export function readAny(text) {
  try {
    return read(text)
  } catch {
    return text
  }
}

/** Why a value cannot be kept, if so. */
function whyNot(value) {
  if (typeof value === 'number') return Number.isFinite(value) ? undefined : `${value}, which is no number (was something undefined?)`
  if (value === null || ['string', 'boolean', 'undefined'].includes(typeof value)) return undefined
  if (typeof value !== 'object') return `a ${typeof value}`
  if (value instanceof Map) return 'a Map (`Object.fromEntries(map)` makes an object of it)'
  if (value instanceof Set) return 'a Set (`[...set]` makes a list of it)'
  return ArrayBuffer.isView(value) ? 'bytes (`[...bytes]` makes a list of them)' : undefined
}
/** A copy with all that is there after a restart, and nothing else. */
function copied(value) {
  if (typeof value === 'string' || value === null || Number.isFinite(value)) return value
  if (whyNot(value)) throw new TypeError(whyNot(value))
  if (typeof value !== 'object') return value
  if (typeof value.toJSON === 'function') return copied(value.toJSON())
  if (Array.isArray(value)) return Array.from(value, one => copied(one))
  const out = {}
  for (const key of Object.keys(value)) out[key] = copied(value[key])
  return placed(out)
}
/** Where in `value` something is: `.list[0]`. */
function pathTo(value, isIt, path = '') {
  if (isIt(value)) return path
  if (typeof value !== 'object' || value === null) return undefined
  for (const key of Object.keys(value)) {
    const found = pathTo(value[key], isIt, Array.isArray(value) ? `${path}[${key}]` : `${path}.${key}`)
    if (found !== undefined) return found
  }
}
/** What is put into a table, which hears at once what it cannot keep. `where`: says where that was to go. */
function kept(value, where) {
  try {
    return copied(value)
  } catch (error) {
    if (!(error instanceof TypeError)) throw error
    throw new TypeError(`${where()}${pathTo(value, one => whyNot(one) !== undefined)} cannot be ${error.message}: a table keeps numbers, texts, true and false, lists and objects`)
  }
}

// What is inside of a row. (That is quicker to read all of.)
const within = new WeakMap()

/** An object or a list whose every change calls `changed`, however deep it is. */
function watched(value, where, changed) {
  const all = new WeakMap()
  const first = inner => {
    const one = new Proxy(inner, traps)
    all.set(inner, one)
    return one
  }
  const watch = inner => (typeof inner !== 'object' || inner === null ? inner : (all.get(inner) ?? first(inner)))
  const traps = {
    get: (of, name) => watch(of[name]),
    set(of, name, given) {
      // (`row.list = row.list` stays the one there is.)
      if (given !== watch(of[name])) of[name] = kept(given, () => `${where}${pathTo(value, one => one === of)}.${String(name)}`)
      changed()
      return true
    },
    deleteProperty(of, name) {
      changed()
      return delete of[name]
    },
  }
  const row = watch(value)
  within.set(row, value)
  return row
}

// (What every object has. A row can be called so all the same.)
const everywhere = ['hasOwnProperty', 'isPrototypeOf', 'propertyIsEnumerable', 'toLocaleString', 'toString', 'valueOf']
// A row that nobody has looked at yet.
const unread = Symbol('unread')
const tables = new Map()

/**
 * @param name What it is called in the storage.
 * @param fresh What a row is that is not there yet: `0`, `{ coins: 0 }`, or a function that makes it of its key.
 */
export function table(name, fresh) {
  if (typeof name !== 'string' || !name) throw new TypeError("storage.table: it takes a name, `const homes = storage.table('homes')`")
  if (!tables.has(name)) tables.set(name, rowsOf(name, `${name}/`, fresh).made)
  return tables.get(name)
}

/** What stands in the storage by a name of its own, as rows: `storage.wins ??= {}`, and then `storage.wins[player.uuid] = 1`. */
export function single() {
  const { made, save, due, rows, newly } = rowsOf('storage', '')
  // (Nobody asks what all of it is called: that would be every row of every table, too.)
  const known = key => rows[key] !== undefined || (!due.has(key) && server.storageGet(key) !== undefined)
  /** Whoever goes past the rows puts something else there. */
  const forget = key => {
    due.delete(key)
    newly.delete(key)
    delete rows[key]
  }
  return { rows: made, save, known, forget }
}

/** `begins`: how the names of its rows begin in the storage; without anything, they are what stands there by itself. */
function rowsOf(name, begins, fresh) {
  // There is one of each row that was looked at, or what one part of the plugin does to it would be lost to the others.
  const rows = Object.create(null)
  // Those that were made for who looked, and are not in the table before something is changed in them.
  const newly = new Map()
  const due = new Set()
  const inStorage = key => begins + key

  function save() {
    for (const key of due) {
      due.delete(key)
      try {
        if (key in rows) server.storageSet(inStorage(key), JSON.stringify(within.get(rows[key]) ?? rows[key]))
        else server.storageDelete(inStorage(key))
      } catch (error) {
        // (Nobody waits for this: it is told in the log.)
        Promise.reject(new Error(`${name}[${JSON.stringify(key)}] was not kept: ${error.message}`))
      }
    }
  }
  const change = key => {
    if (!due.size) later(save)
    due.add(key)
  }
  const hold = (key, value) => {
    if (typeof value !== 'object' || value === null) return value
    const row = watched(value, `${name}[${JSON.stringify(key)}]`, () => {
      // (Who still has one that was deleted or replaced changes nothing.)
      if (newly.get(key) === row) put(key, row)
      else if (rows[key] === row) change(key)
    })
    return row
  }
  /** Finds out what all rows are called: from then on `rows` is asked for that itself, which is a good deal faster. */
  function find() {
    for (const kept of server.storageKeys(begins)) rows[kept.slice(begins.length)] ??= unread
    for (const trap of ['has', 'ownKeys', 'getOwnPropertyDescriptor']) delete traps[trap]
  }
  const put = (key, row) => {
    if (traps.has && begins) find()
    newly.delete(key)
    if (row === undefined) delete rows[key]
    else rows[key] = row
    change(key)
  }
  const get = key => {
    if (newly.has(key)) return newly.get(key)
    // (One that was just deleted is still there until that is saved.)
    if (key in rows || (traps.has && !due.has(key))) {
      const text = server.storageGet(inStorage(key))
      if (text !== undefined) return (rows[key] = hold(key, begins ? read(text) : readAny(text)))
      delete rows[key]
    }
    const row = hold(key, kept(typeof fresh === 'function' ? fresh(key) : fresh, () => `what a new row of storage.table('${name}', ...) is`))
    if (typeof row === 'object' && row !== null) newly.set(key, row)
    return row
  }
  const first = (trap, from = Reflect[trap]) => (...given) => {
    find()
    return from(...given)
  }
  const traps = {
    get(_, key) {
      const row = rows[key]
      if (row !== undefined && row !== unread) return row
      return typeof key === 'string' && !(['then', 'toJSON', ...everywhere].includes(key) && !(key in made)) ? get(key) : Object.prototype[key]
    },
    set(_, key, value) {
      // (`homes[key] = mine`, by somebody who has it from here and thinks of saving.)
      const same = typeof value === 'object' && value !== null && (value === rows[key] || value === newly.get(key))
      put(key, same ? value : hold(key, kept(value, () => `${name}[${JSON.stringify(key)}]`)))
      return true
    },
    deleteProperty(_, key) {
      put(key, undefined)
      return true
    },
    defineProperty() {
      throw new TypeError(`${name}: write \`${name}[key] = value\``)
    },
    has: first('has'),
    ownKeys: first('ownKeys'),
    getOwnPropertyDescriptor: first('getOwnPropertyDescriptor'),
  }
  const made = new Proxy(rows, traps)
  return { made, save, due, rows, newly }
}
