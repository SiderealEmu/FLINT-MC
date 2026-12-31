// What a plugin imports: `import { server, after } from 'flint-plugin'`.
import { version } from 'flint:tables'
import { convert, dimensionId } from './convert.js'
import { things } from './names.js'
import { canKeep, server, tooEarly } from './server.js'
import { readAny, single, table } from './table.js'
import { landOf, waitFor } from './waiting.js'

export { Area } from './area.js'
export { ask } from './ask.js'
export { buildingParts } from './building.js'
export { dimensionId } from './convert.js'
export { itemData, snbt } from './data.js'
export { job } from './jobs.js'
export { Dice, Noise } from './land.js'
export { tcp } from './lines.js'
export { openMenu } from './menus.js'
export { server, ServerError } from './server.js'
export { settings } from './settings.js'
export { after, cancel, every, sleep } from './time.js'
export { text, utf8 } from './text.js'
export { fillIn } from './words.js'
export { gradient } from './parts.js'
export const apiVersion = version

/** Nothing but its argument: it is there for editors, which then know what belongs in it. */
export const plugin = is => is

/** Looks for the nearest biome or structure of a kind and waits for it. `undefined`: there is none. */
export const findPlace = (near, kind, what) => waitFor('place', server.findPlace(near, kind, what))

/** Brings the land from one corner to the other, and waits until it is there: its chunks, for `server.releaseChunks`. */
export function whenLoaded(from, to = from) {
  const [a, b] = [convert('BlockPos', from, 'whenLoaded: from'), convert('BlockPos', to, 'whenLoaded: to')]
  const [[x, toX], [z, toZ]] = [[a.x, b.x], [a.z, b.z]].map(both => both.map(at => Math.floor(at / 16)).sort((a, b) => a - b))
  const chunks = []
  // (One more than a plugin may hold is enough to be told so.)
  for (let i = x; i <= toX; i++) for (let k = z; k <= toZ && chunks.length <= 1024; k++) chunks.push({ dimension: a.dimension, x: i, z: k })
  server.holdChunks(chunks)
  return waitFor('land', landOf(chunks))
}

const kept = single()
const store = {
  get(key, otherwise) {
    kept.save()
    const text = server.storageGet(key)
    return text === undefined ? otherwise : readAny(text)
  },
  set(key, value) {
    const text = JSON.stringify(value)
    kept.forget(key)
    server.storageSet(key, text)
  },
  has: key => kept.known(key),
  delete(key) {
    kept.forget(key)
    server.storageDelete(key)
  },
  keys(prefix = '') {
    kept.save()
    return server.storageKeys(prefix)
  },
  table,
}
// `storage.wins ??= {}` at the top of a plugin that is built, where no server is: what was asked for there (and where), and
// what was put there. It becomes what is kept, or the other way round, as the plugin is enabled.
const [asked, looked, begun] = [new Map(), new Set(), new Map()]
const early = {
  get(name) {
    if (!begun.has(name) && !asked.has(name)) asked.set(name, tooEarly('storageGet'))
    return begun.get(name)
  },
  set(name, value) {
    // (`storage.starts = (storage.starts ?? 0) + 1`: nobody knows yet how many there were.)
    if (asked.has(name) && value && typeof value !== 'object') throw asked.get(name)
    begun.set(name, value)
  },
}
/** (Nobody can say at the top of a plugin that is built what was kept by a name.) */
export function askedInVain() {
  for (const [name, error] of asked) if (!begun.has(name)) throw error
}
// `db.run('CREATE TABLE ...')` at the top of such a plugin: done as it is enabled, each time.
const statements = []
const change = run => (canKeep() ? run() : void statements.push(run))
/** The plugin runs in a server now. */
export function nowKept() {
  for (const run of statements.splice(0)) run()
  const isObject = value => value !== null && typeof value === 'object'
  for (const [name, given] of begun) {
    const now = (asked.has(name) || looked.has(name)) && kept.known(name) ? store.get(name) : undefined
    if (now === undefined) storage[name] = given
    else if (isObject(now) && isObject(given) && Array.isArray(now) === Array.isArray(given)) {
      // (`const wins = (storage.wins ??= {})`: what somebody has of it is what is kept.)
      if (Array.isArray(given)) given.length = 0
      for (const key of Object.keys(given)) delete given[key]
      storage[name] = Object.assign(given, now)
    }
  }
  begun.clear()
}
/** Small things to keep, by name: numbers, texts, lists, objects, whatever JSON can say. `storage.wins ??= {}` is one of
 *  them, too, and keeps itself like the row of a table. */
export const storage = new Proxy(store, {
  get: (all, name) => (name in all || typeof name !== 'string' || ['then', 'toJSON'].includes(name) ? all[name] : canKeep() ? kept.rows[name] : early.get(name)),
  set(all, name, value) {
    if (name in all) throw new TypeError(`storage.${name} is a function: storage.set('${name}', ...) keeps something by that name`)
    if (canKeep()) kept.rows[name] = value
    else early.set(name, value)
    return true
  },
  deleteProperty: (all, name) => (name in all ? false : delete kept.rows[name]),
  // (What looks for mistakes asks as well, before there is a server.)
  has: (all, name) => name in all || (typeof name === 'string' && (canKeep() ? kept.known(name) : !!looked.add(name) && begun.has(name))),
})

const toDb = value => {
  if (value === null || value === undefined) return 'null'
  if (typeof value === 'boolean') return { integer: value ? 1 : 0 }
  if (typeof value === 'bigint' || Number.isSafeInteger(value)) return { integer: value }
  if (typeof value === 'number') return { real: value }
  if (typeof value === 'string') return { text: value }
  if (value instanceof Uint8Array) return { blob: value }
  throw new TypeError(`the database keeps texts, numbers, bytes and null, and none of ${Array.isArray(value) ? 'lists' : 'objects'}: \`JSON.stringify(...)\` makes a text of one, and \`JSON.parse(...)\` the other way`)
}
/** What belongs to the `?` of a statement. All of it can be one list, and one object for places with names (`:owner`). */
const placed = (sql, values) => {
  const [one] = values
  if (values.length !== 1 || one === null || typeof one !== 'object' || one instanceof Uint8Array) return values.map(toDb)
  if (Array.isArray(one)) return one.map(toDb)
  const names = [...sql.matchAll(/'[^']*'|"[^"]*"|--[^\n]*|\/\*[^]*?\*\/|[:@$]([A-Za-z_]\w*)/g)].map(([, name]) => name).filter(Boolean)
  if (!names.length) return [toDb(one)]
  return [...new Set(names)].map(name => {
    if (!Object.hasOwn(one, name)) throw new TypeError(`the statement asks for :${name}, and there is only ${Object.keys(one).join(', ') || 'nothing'}`)
    return toDb(one[name])
  })
}
const fromDb = ({ tag, val }) => (tag === 'null' ? null : tag === 'integer' && Number.isSafeInteger(Number(val)) ? Number(val) : val)

/** The plugin's own database (SQLite): `db.all('SELECT * FROM homes WHERE owner = ?', player.uuid)`. */
export const db = {
  /** Every row a query finds, as an object with its columns. */
  all(sql, ...values) {
    const { columns, rows } = server.dbQuery(sql, placed(sql, values))
    return rows.map(row => Object.fromEntries(row.map((value, i) => [columns[i], fromDb(value)])))
  },
  /** The first row, or `undefined`. */
  get: (sql, ...values) => db.all(sql, ...values)[0],
  /** Changes something; returns how many rows. */
  run(sql, ...values) {
    const given = placed(sql, values)
    return change(() => Number(server.dbExecute(sql, given)))
  },
  /** Several statements at once, such as those that make the tables. */
  batch: sql => change(() => server.dbBatch(sql)),
}
Object.assign(things, { storage, db })

