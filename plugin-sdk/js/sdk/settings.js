// What the server's owner can set about the plugin: named in `settings` of the plugin object, read
// and changed as fields of `settings` here.
import { server } from './server.js'

const long = { t: 1, s: 20, m: 1200, h: 72000, d: 1728000, w: 12096000 }

/** So many ticks: a number of them, or `'30s'`, `'10m'`, `'1h 30m'`. */
function ticks(time, where) {
  if (typeof time === 'number') return time
  const parts = /^\s*(\d+(\.\d+)?\s*[tsmhdw]\s*)+$/.test(time) ? time.match(/\d+(\.\d+)?\s*[tsmhdw]/g) : undefined
  if (!parts) throw new TypeError(`${where} is ${JSON.stringify(time)}, not a time such as '30s', '10m' or '1h 30m'`)
  return Math.round(parts.reduce((sum, part) => sum + parseFloat(part) * long[part.at(-1)], 0))
}

// How each kind is written, and what the server takes for it.
const bounds = ['least', 'most']
const kinds = {
  toggle: [[], initial => ({ toggle: initial })],
  whole: [bounds, (initial, { least, most }) => ({ whole: { initial, least, most } })],
  number: [bounds, (initial, { least, most }) => ({ number: { initial, least, most } })],
  text: [[], initial => ({ text: initial })],
  secret: [[], () => ({ text: '' })],
  choice: [['initial'], (options, { initial = options[0] }) => ({ choice: { initial, options } })],
  time: [[], (initial, _, where) => ({ time: ticks(initial, where) })],
  texts: [[], initial => ({ texts: initial })],
  numbers: [[], initial => ({ numbers: initial })],
  words: [[], initial => ({ words: initial })],
}

/** `true`, `5`, `0.5` and `'Hello'` say by themselves which kind of setting they begin. */
const plain = { boolean: () => 'toggle', number: value => (Number.isInteger(value) ? 'whole' : 'number'), string: () => 'text' }

/** The settings of a plugin object as the server takes them. */
export function settingsOf(named) {
  if (Array.isArray(named)) return named
  return Object.entries(named).map(([name, spec]) => {
    const where = `settings['${name}']`
    const { about = '', ...rest } = Object.hasOwn(plain, typeof spec) ? { [plain[typeof spec](spec)]: spec } : (spec ?? {})
    const [kind, ...more] = Object.keys(rest).filter(key => Object.hasOwn(kinds, key))
    if (!kind || more.length) throw new TypeError(`${where} has to have one of ${Object.keys(kinds).join(', ')}`)
    const [also, takes] = kinds[kind]
    const odd = Object.keys(rest).find(key => key !== kind && !also.includes(key))
    if (odd) throw new TypeError(`${where} has "${odd}", which means nothing there: it can have ${[kind, 'about', ...also].join(', ')}`)
    return { name, about, takes: takes(rest[kind], rest, where), secret: kind === 'secret' && rest.secret !== false }
  })
}

/** The settings by their names, and the kind of each (run.js puts them there). */
export const known = new Map()

const kindOf = name => {
  const kind = known.get(name)
  if (kind === undefined) throw new TypeError(`the plugin names no setting "${name}"${known.size ? `, only ${[...known.keys()].join(', ')}` : ''}`)
  return kind
}

const read = {
  whole: Number,
  numbers: Object.fromEntries,
  words: Object.fromEntries,
}

export const settings = new Proxy(Object.freeze({}), {
  get(_, name) {
    if (typeof name !== 'string' || name === 'toJSON' || name === 'then') return undefined
    kindOf(name)
    const { tag, val } = server.getSetting(name)
    return read[tag] ? read[tag](val) : val
  },
  set(_, name, value) {
    const kind = kindOf(name)
    server.setSetting(name, { [kind]: kind === 'time' ? ticks(value, `the setting ${name}`) : value })
    return true
  },
  has: (_, name) => known.has(name),
})
