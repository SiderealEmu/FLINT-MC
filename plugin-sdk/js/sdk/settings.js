// What the server's owner can set about the plugin: named in `settings` of the plugin object, read
// and changed as fields of `settings` here.
import { isRunning, server } from './server.js'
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

// What such settings are called elsewhere.
const elsewhere = { min: 'least', max: 'most', minimum: 'least', maximum: 'most', description: 'about', comment: 'about', options: 'choice', choices: 'choice', values: 'choice', enum: 'choice' }
const itself = ['default', 'initial', 'value', 'type']

// What `type` says in one that is written as others write it.
const typed = {
  boolean: 'toggle', bool: 'toggle', checkbox: 'toggle', integer: 'whole', int: 'whole', float: 'number', double: 'number', slider: 'number', string: 'text',
  password: 'secret', enum: 'choice', select: 'choice', dropdown: 'choice', duration: 'time', list: 'texts', array: 'texts',
}
const lists = ['options', 'choices', 'values', 'enum']
/** `{ type: 'number', default: 0.05, min: 0, max: 1, description: '...' }` is `{ number: 0.05, least: 0, most: 1, about: '...' }`. */
function asOthers(spec) {
  const { type, default: own, initial = own, value: first = initial, ...more } = spec
  const list = lists.find(name => Array.isArray(more[name]))
  const word = String(type).toLowerCase()
  const isWhole = [first, more.min, more.max, more.least, more.most].every(one => one === undefined || Number.isInteger(one))
  const begins = Array.isArray(first) ? 'texts' : typeof first === 'number' ? (isWhole ? 'whole' : 'number') : plain[typeof first]?.(first)
  const kind = list ? 'choice' : Object.hasOwn(kinds, word) ? word : (typed[word] ?? begins)
  if (!kind || (first === undefined && !list && kind !== 'secret') || (kind === 'choice' && !list)) return spec
  const out = { [kind]: list ? more[list] : kind === 'secret' || first, ...(list && first !== undefined ? { initial: first } : {}) }
  for (const [name, value] of Object.entries(more)) if (name !== list) out[Object.hasOwn(elsewhere, name) ? elsewhere[name] : name] = value
  return out
}

/**
 * How a setting is written in full. Names with a number each (a place, prices) and names with a text
 * each say by themselves what they are, too.
 */
const inFull = spec => {
  if (Object.hasOwn(plain, typeof spec)) return { [plain[typeof spec](spec)]: spec }
  if (Array.isArray(spec)) return { texts: spec }
  if (spec === null || typeof spec !== 'object') return {}
  const [names, values] = [Object.keys(spec), Object.values(spec)]
  if (!names.some(name => Object.hasOwn(kinds, name)) && names.some(name => ['default', 'initial', 'value'].includes(name) || (lists.includes(name) && Array.isArray(spec[name])) || (name === 'type' && spec.type === 'password'))) return asOthers(spec)
  const own = names.some(name => name === 'about' || Object.hasOwn(kinds, name) || bounds.includes(name) || Object.hasOwn(elsewhere, name) || itself.includes(name))
  if (own || !names.length) return spec
  if (values.every(value => typeof value === 'number')) return { numbers: spec }
  return values.every(value => typeof value === 'string') ? { words: spec } : spec
}

/** What may have been meant with a setting that says no kind. */
const meant = (name, spec) => {
  const first = spec?.default ?? spec?.initial ?? spec?.value
  if (Object.hasOwn(plain, typeof first)) return `: did you mean { ${plain[typeof first](first)}: ${JSON.stringify(first)} }?`
  const [inner] = Object.keys(spec ?? {})
  return inner === undefined || inner === 'about' || Object.hasOwn(elsewhere, inner) || itself.includes(inner) ? '' : `. (Several settings under one name are written '${name}.${inner}': ...)`
}

/** `kitWait` stands as `kit-wait` in the owner's file, which has no capitals in names. */
const inFile = name => name.replace(/(?<=[a-z0-9])[A-Z]/g, letter => `-${letter.toLowerCase()}`)

/** The settings of a plugin object as the server takes them. */
export function settingsOf(named) {
  if (Array.isArray(named)) return named
  return Object.entries(named).map(([name, spec]) => {
    const where = `settings['${name}']`
    const { about = '', ...rest } = inFull(spec)
    const [kind, ...more] = Object.keys(rest).filter(key => Object.hasOwn(kinds, key))
    if (!kind || more.length) throw new TypeError(`${where} has to have one of ${Object.keys(kinds).join(', ')}${more.length ? '' : meant(name, spec)}`)
    const [also, takes] = kinds[kind]
    const odd = Object.keys(rest).find(key => key !== kind && !also.includes(key))
    if (odd) throw new TypeError(`${where} has "${odd}", which means nothing there: ${Object.hasOwn(elsewhere, odd) ? `did you mean ${elsewhere[odd]}? It` : 'it'} can have ${[kind, 'about', ...also].join(', ')}`)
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
  // (`const RADIUS = settings.radius` at the top of a file.)
  if (kind === undefined && !isRunning()) throw new TypeError(`settings.${asked} is not known before the plugin runs, and may change while it does: read it where it is needed, inside of a function`)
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
