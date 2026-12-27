// What a plugin imports: `import { server, after } from 'flint-plugin'`.
import { version } from 'flint:tables'
import { convert, dimensionId } from './convert.js'
import { things } from './names.js'
import { server } from './server.js'
import { landOf, waitFor } from './waiting.js'

export { Area } from './area.js'
export { buildingParts } from './building.js'
export { dimensionId } from './convert.js'
export { itemData, snbt } from './data.js'
export { job } from './jobs.js'
export { Dice, Noise } from './land.js'
export { tcp } from './lines.js'
export { openMenu } from './menus.js'
export { server } from './server.js'
export { settings } from './settings.js'
export { after, cancel, every, sleep } from './time.js'
export { text, utf8 } from './text.js'
export { fillIn } from './words.js'
export const apiVersion = version

/** Nothing but its argument: it is there for editors, which then know what belongs in it. */
export const plugin = is => is

/**
 * Asks a player something and waits for the answer: `await ask(player, { confirm: { title: 'Sure?' } })`.
 * It is `undefined` when they closed the form or left; the number of the button; true or false;
 * or a list with what each field holds.
 */
export const ask = (player, form) =>
  waitFor('form', server.showForm(player, form), typeof player === 'number' ? player : player.id)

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

const store = {
  get(key, otherwise) {
    const kept = server.storageGet(key)
    if (kept === undefined) return otherwise
    try {
      return JSON.parse(kept)
    } catch {
      return kept
    }
  },
  set: (key, value) => server.storageSet(key, JSON.stringify(value)),
  has: key => server.storageGet(key) !== undefined,
  delete: key => server.storageDelete(key),
  keys: (prefix = '') => server.storageKeys(prefix),
}
/** Small things to keep, by name: numbers, texts, lists, objects, whatever JSON can say. */
export const storage = new Proxy(store, {
  get(all, name) {
    if (name in all || typeof name !== 'string' || ['then', 'toJSON'].includes(name)) return all[name]
    throw new TypeError(`there is no storage.${name}: storage.get('${name}') reads what is kept by that name`)
  },
  // (It would be gone with the next start.)
  set(_, name) {
    throw new TypeError(`storage.${name} = ... keeps nothing: storage.set('${name}', ...) does`)
  },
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
  run: (sql, ...values) => Number(server.dbExecute(sql, placed(sql, values))),
  /** Several statements at once, such as those that make the tables. */
  batch: sql => server.dbBatch(sql),
}
Object.assign(things, { storage, db })

