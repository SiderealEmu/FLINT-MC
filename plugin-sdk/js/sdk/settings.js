// What the server's owner can set about the plugin: named in `settings` of the plugin object, read
// and changed as fields of `settings` here.
import { server } from './server.js'
import { ticks } from './convert.js'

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

/** `kitWait` stands as `kit-wait` in the owner's file, which has no capitals in names. */
const inFile = name => name.replace(/(?<=[a-z0-9])[A-Z]/g, letter => `-${letter.toLowerCase()}`)

/** The settings of a plugin object as the server takes them. */
export function settingsOf(named) {
  if (Array.isArray(named)) return named
  return Object.entries(named).map(([name, spec]) => {
    const where = `settings['${name}']`
    const { about = '', ...rest } = Object.hasOwn(plain, typeof spec) ? { [plain[typeof spec](spec)]: spec } : Array.isArray(spec) ? { texts: spec } : (spec ?? {})
    const [kind, ...more] = Object.keys(rest).filter(key => Object.hasOwn(kinds, key))
    if (!kind || more.length) throw new TypeError(`${where} has to have one of ${Object.keys(kinds).join(', ')}`)
    const [also, takes] = kinds[kind]
    const odd = Object.keys(rest).find(key => key !== kind && !also.includes(key))
    if (odd) throw new TypeError(`${where} has "${odd}", which means nothing there: it can have ${[kind, 'about', ...also].join(', ')}`)
    written.set(inFile(name), name)
    return { name: inFile(name), about, takes: takes(rest[kind], rest, where), secret: kind === 'secret' && rest.secret !== false }
  })
}

/** The settings by their names in the file, and the kind of each (run.js puts them there). */
export const known = new Map()
const written = new Map()
/** A setting's name in the file as the plugin writes it. */
export const asWritten = name => written.get(name) ?? name

/** The name in the file of a setting, and its kind. */
const settingOf = asked => {
  const name = known.has(asked) ? asked : inFile(asked)
  const kind = known.get(name)
  if (kind === undefined) throw new TypeError(`the plugin names no setting "${asked}"${known.size ? `, only ${[...known.keys()].map(asWritten).join(', ')}` : ''}`)
  return [name, kind]
}

const read = {
  whole: Number,
  numbers: Object.fromEntries,
  words: Object.fromEntries,
}

export const settings = new Proxy(Object.freeze({}), {
  get(_, asked) {
    if (typeof asked !== 'string' || asked === 'toJSON' || asked === 'then') return undefined
    const [name] = settingOf(asked)
    const { tag, val } = server.getSetting(name)
    return read[tag] ? read[tag](val) : val
  },
  set(_, asked, value) {
    const [name, kind] = settingOf(asked)
    server.setSetting(name, { [kind]: kind === 'time' ? ticks(value, `the setting ${name}`) : value })
    return true
  },
  has: (_, name) => known.has(name) || (typeof name === 'string' && known.has(inFile(name))),
})
