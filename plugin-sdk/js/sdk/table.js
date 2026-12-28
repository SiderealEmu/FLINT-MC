// Tables that keep themselves: `const homes = storage.table('homes', {})`, and then `homes[player.uuid].cave = player.location`.
// Each row is in the storage by a name of its own (`homes/<its key>`), and goes there when whoever changed it is done.
import { Promise, later, whenDone } from './promise.js'
import { server, sorts } from './server.js'

/** A place that was kept can be asked what every other can: `home.distance(player.location)`. */
export function placed(value) {
  if ((typeof value.dimension === 'string' || value.dimension?.tag) && [value.x, value.y, value.z].every(n => typeof n === 'number')) {
    Object.setPrototypeOf(value, sorts[typeof value.yaw === 'number' ? 'Location' : 'BlockPos'])
    if (value.dimension.tag) Object.setPrototypeOf(value.dimension, sorts.Dimension)
  }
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
/** A copy with all that is there after a restart, and nothing else. `made`: told of what each part of it is made of. */
function copied(value, made) {
  if (typeof value === 'string' || value === null || Number.isFinite(value)) return value
  if (whyNot(value)) throw new TypeError(whyNot(value))
  if (typeof value !== 'object') return value
  if (typeof value.toJSON === 'function') return copied(value.toJSON())
  // (A player is kept as they are now, and not followed.)
  if (made && isSomebody(value)) return copied(value)
  const out = Array.isArray(value) ? Array.from(value, one => copied(one, made)) : {}
  if (!Array.isArray(value)) for (const key of Object.keys(value)) out[key] = copied(value[key], made)
  made?.(value, out)
  return Array.isArray(out) ? out : placed(out)
}
const isSomebody = one => [sorts.Player, sorts.Entity].includes(Object.getPrototypeOf(one))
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
function kept(value, where, made) {
  try {
    return copied(value, made)
  } catch (error) {
    if (!(error instanceof TypeError)) throw error
    throw new TypeError(`${where()}${pathTo(value, one => whyNot(one) !== undefined)} cannot be ${error.message}: a table keeps numbers, texts, true and false, lists and objects`)
  }
}

// ----- What somebody has who put it into a table -----
// `const row = { wins: 0 }; table[id] = row; row.wins = 1`, and `(storage.reports ??= []).push(report)`: what is changed there is what
// was given, and the table has a copy, which hears of its changes. So the two are the same for as long as somebody has the first
// one: the table looks whether it was changed, and changes it as well.

/** What a copy was made of, by the copy: `{ from: WeakRef, copy, row, isNew, kept, until }`. `kept`: the same as `from`, for a while: whoever has it
 *  may change it and be gone at once (`await sleep('1m'); row.wins = 1`), and then there would be nothing to look at any more. */
const origins = new WeakMap()
/** What `origins` has of what was given: one, or a list if there are more copies of it. */
const copies = new WeakMap()
/** Objects that a table gave out. */
const ours = new WeakSet()
// Those of now, and those that somebody still had later.
const [given, held] = [[], new Set()]
const madeOf = one => one?.kept ?? one?.from.deref()
const originOf = copy => madeOf(origins.get(copy))
const isObject = value => typeof value === 'object' && value !== null

/** `from` was given and `copy` is what the table has of it. `row`: `{ isIn(copy), placeOf(copy), changed(), made }`. */
function lend(from, copy, row) {
  // (`row.last = row.list[0]` is a copy, as it is after a restart.)
  if (ours.has(from)) return
  const one = { from: new WeakRef(from), copy, row, isNew: true, kept: from }
  origins.set(copy, one)
  // (Whoever puts the same into a new row again and again leaves none of the old ones here.)
  const others = copies.has(from) ? [copies.get(from)].flat().filter(other => other.isNew || other.row.isIn(other.copy) || (drop(other), false)) : []
  copies.set(from, others.length ? [...others, one] : one)
  given.push(one)
}
function drop(one) {
  held.delete(one)
  origins.delete(one.copy)
  letGo(one)
}
// How often somebody was done. Those that are `kept`, the oldest first: for so long, and so many at most.
let now = 0
const keeps = new Set()
const [long, most] = [5000, 200]
function letGo(one) {
  keeps.delete(one)
  one.kept = undefined
}
/** Whether two parts of what was given and of its copy are the same. */
const isAs = (one, copy) => one === copy || (isObject(one) && (isSomebody(one) ? one.uuid === copy?.uuid : originOf(copy) === one || (isObject(copy) && !origins.has(copy) && JSON.stringify(one) === JSON.stringify(copy))))

/** Takes over what was changed in what `one` was made of. How much there was to look at, or nothing once nobody has it any more. */
function follow(one) {
  const from = madeOf(one)
  if (!from || origins.get(one.copy) !== one) return void drop(one)
  const { copy, row } = one
  const names = Object.keys(from)
  const other = names.filter(name => !isAs(from[name], copy[name]) || !Object.hasOwn(copy, name))
  if (other.length || names.length !== Object.keys(copy).length || from.length !== copy.length) {
    if (!row.isIn(copy)) return void drop(one)
    try {
      for (const name of other) copy[name] = kept(from[name], () => `${row.placeOf(copy)}.${name}`, row.made)
    } catch (error) {
      drop(one)
      throw error
    }
    for (const name of Object.keys(copy)) if (!Object.hasOwn(from, name)) delete copy[name]
    if (Array.isArray(copy)) copy.length = from.length
    row.changed()
  }
  return names.length + 1
}
/** Before somebody looks at `copy`: at all of it, or at one thing in it. (That is quick, however much there is.) */
function meet(copy, name) {
  if (!given.length && !held.size) return
  const from = originOf(copy)
  if (from && (name === undefined || !isAs(from[name], copy[name]) || name in from !== name in copy)) follow(origins.get(copy))
}
/** `copy` and all that is in it. */
function meetAll(copy) {
  meet(copy)
  for (const name of Object.keys(copy)) if (isObject(copy[name])) meetAll(copy[name])
}

/** Looks at one, and says in the log what cannot be kept. */
function seen(one) {
  const { isNew } = one
  let looked
  try {
    // (Of several copies those that were replaced since are left alone.)
    if (!isNew || !Array.isArray(copies.get(one.kept)) || one.row.isIn(one.copy)) looked = follow(one)
  } catch (error) {
    Promise.reject(error)
  }
  one.isNew = false
  if (isNew && one.kept) {
    one.until = now + long
    keeps.add(one)
    const [oldest] = keeps
    if (keeps.size > most) letGo(oldest)
  } else if (now >= one.until) letGo(one)
  if (looked && madeOf(one)) held.add(one)
  else drop(one)
  return looked ?? 1
}
let debt = 0
/** When whoever ran is done: at all that was given since, and at some of what is still held. */
whenDone(() => {
  now++
  // (What it is in comes first: once that is gone, it may be, too.)
  while (given.length) seen(given.pop())
  debt = Math.max(debt - 16, 0)
  for (let left = held.size; left > 0 && debt < 16; left--) {
    const [one] = held
    held.delete(one)
    debt += seen(one)
  }
})
/** At all of it: nobody will look later. */
export function lookAtAll() {
  for (const one of [...given, ...held]) seen(one)
}
// What puts the rows that were changed into the storage, for each table.
const saves = []
/** Everything that is changed by now goes into the storage at once, and not when whoever runs is done. */
export function saveAll() {
  lookAtAll()
  for (const save of saves) save()
}

// ----- What a table gives out -----

// What is inside of a row. (That is quicker to read all of.)
const within = new WeakMap()

/**
 * An object or a list whose every change calls `changed`, however deep it is. (What is no object is itself.)
 *
 * @param make Makes it, and tells what it was made of.
 * @param isThere Whether it is still in its table.
 */
function watched(make, where, changed, isThere) {
  const all = new WeakMap()
  const first = inner => {
    const one = new Proxy(inner, traps)
    all.set(inner, one)
    ours.add(one)
    return one
  }
  const placeOf = part => `${where}${pathTo(value, one => one === part)}`
  // (Whoever still has a row that was deleted or replaced changes nothing, `changed` sees to that.)
  const isIn = part => isThere() && pathTo(value, one => one === part) !== undefined
  const made = (from, copy) => lend(from, copy, self)
  const self = { isIn, placeOf, changed, made }
  const value = make(made)
  if (!isObject(value)) return value
  const watch = inner => (typeof inner !== 'object' || inner === null ? inner : (all.get(inner) ?? first(inner)))
  const traps = {
    get(of, name) {
      meet(of, name)
      return watch(of[name])
    },
    set(of, name, given) {
      meet(of, name)
      // (`row.list = row.list` stays the one there is, and so does what was given once more.)
      if (isObject(given) && given === originOf(of[name])) meetAll(of[name])
      else if (given !== watch(of[name])) of[name] = kept(given, () => `${placeOf(of)}.${String(name)}`, made)
      const from = originOf(of)
      if (from) Reflect.set(from, name, (isObject(given) && originOf(of[name])) || given)
      changed()
      return true
    },
    deleteProperty(of, name) {
      meet(of, name)
      const from = originOf(of)
      if (from) Reflect.deleteProperty(from, name)
      changed()
      return delete of[name]
    },
    has(of, name) {
      meet(of, name)
      return name in of
    },
    ownKeys(of) {
      meet(of)
      return Reflect.ownKeys(of)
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
        // (What cannot be kept of it is told, and the rest of it is kept.)
        if (isObject(rows[key])) new Promise(done => done(meetAll(within.get(rows[key]))))
        if (key in rows) server.storageSet(inStorage(key), JSON.stringify(within.get(rows[key]) ?? rows[key]))
        else server.storageDelete(inStorage(key))
      } catch (error) {
        // (Nobody waits for this: it is told in the log.)
        Promise.reject(new Error(`${name}[${JSON.stringify(key)}] was not kept: ${error.message}`))
      }
    }
  }
  saves.push(save)
  const change = key => {
    if (!due.size) later(save)
    due.add(key)
  }
  const hold = (key, make) => {
    let row
    const changed = () => {
      // (Who still has one that was deleted or replaced changes nothing.)
      if (newly.get(key) === row) put(key, row)
      else if (rows[key] === row) change(key)
    }
    return (row = watched(make, `${name}[${JSON.stringify(key)}]`, changed, () => row !== undefined && rows[key] === row))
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
      if (text !== undefined) return (rows[key] = hold(key, () => (begins ? read(text) : readAny(text))))
      delete rows[key]
    }
    const row = hold(key, () => kept(typeof fresh === 'function' ? fresh(key) : fresh, () => `what a new row of storage.table('${name}', ...) is`))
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
      const there = isObject(value) && (rows[key] ?? newly.get(key))
      if (there && (value === there || value === originOf(within.get(there)))) {
        meetAll(within.get(there))
        put(key, there)
      } else put(key, hold(key, made => kept(value, () => `${name}[${JSON.stringify(key)}]`, made)))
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
