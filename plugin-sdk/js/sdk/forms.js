// How a command is written, as its help would say it: `give <to:player> [count:1..64]` is the word
// `give`, somebody who has to be named, and a number that may be left out.
import { types } from 'flint:tables'

const plain = Object.entries(types.CommandTakes[1]).flatMap(([takes, value]) => (value === null && takes !== 'word' ? [takes] : []))
const kinds = {
  ...Object.fromEntries(plain.map(takes => [takes, takes])),
  whole: { whole: [-(2 ** 31), 2 ** 31 - 1] },
  number: { number: [-Infinity, Infinity] },
  // (The server reads a `time` as the game does, whose days are 20 minutes long. This is a word to it.)
  duration: 'duration',
}
// What others call them.
const others = { int: 'whole', integer: 'whole', float: 'number', double: 'number', decimal: 'number', bool: 'yes-no', boolean: 'yes-no', string: 'text', word: 'text' }
const own = (of, name) => (Object.hasOwn(of, name) ? of[name] : undefined)
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value)
const kindOf = name => own(kinds, own(others, name) ?? name)

/** `to:player`, `count:1..64`, `mode:on|off`, `reason...`, or a name alone, which is one of a kind if it is called so. */
function partOf(said, where) {
  const [, name, dots, kind] = /^([^:.]*)(\.\.\.)?(?::(.*))?$/.exec(said.trim()) ?? []
  if (!name) throw new TypeError(`${where}: "${said}" needs a name, and what it takes behind a colon: <to:player>, <mode:on|off>`)
  if (dots) return { name, takes: 'rest' }
  // (`/mute <player> <time>`: nobody means days of 20 minutes there.)
  if (kind === undefined) return { name, takes: name === 'time' ? 'duration' : (kindOf(name) ?? 'text') }
  const takes = kindOf(kind.trim())
  if (takes) return { name, takes }
  const [, least, most] = /^(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)$/.exec(kind) ?? []
  if (most) return { name, takes: { [/\./.test(least + most) ? 'number' : 'whole']: [Number(least), Number(most)] } }
  if (kind.includes('|')) return { name, takes: { choice: kind.split('|').map(word => word.trim()) } }
  throw new TypeError(`${where}: "${name}" takes "${kind}", which is none of ${Object.keys(kinds).join(', ')}, 1..64 or one|other`)
}

/** `{ type: 'whole', min: 1, max: 64 }`, as others say it, in a text: `whole` or `1..64`; `{ choices: ['on', 'off'] }`: `on|off`. */
function kindIn(name, { type, optional, required, default: left, min, max, choices, complete, ...more }, where) {
  const [odd] = Object.keys(more).filter(key => !['name', 'description'].includes(key))
  if (odd) throw new TypeError(`${where}.${name} has "${odd}", which means nothing there: it can have type, optional, default, min, max, choices, complete`)
  if (choices) return choices.join('|')
  const kind = kindOf(type ?? (min === undefined && max === undefined ? 'text' : 'whole'))
  if (min === undefined && max === undefined) return kind === 'text' ? type ?? 'text' : typeof kind === 'string' ? kind : type
  const own = Object.values(typeof kind === 'object' ? kind : {})[0]
  if (!own) throw new TypeError(`${where}.${name}: a ${type} has no min and max`)
  return { [Object.keys(kind)[0]]: [min ?? own[0], max ?? own[1]] }
}

// What `complete` is called elsewhere.
const completing = ['suggestions', 'suggest', 'suggests', 'autocomplete', 'autoComplete', 'tabComplete', 'completions', 'completer']

/**
 * The same said by the names of the parts, one behind the other: `{ to: 'player', amount: '1..1000', reason: 'text?' }`.
 * What ends in a `?` may be left out. `{ amount: { type: 'whole', default: 1 } }` and `[{ name: 'to', type: 'player' }]` work as well.
 * `left`: what the parts are that were left out. `last`: the name of the text at the end, which takes all that is typed there.
 * `completes`: what gives the words that could stand for a part, `{ home: { complete: ({ player }) => homesOf(player) } }`.
 */
export function formsOfArgs(args, where) {
  const [parts, ways, left, completes] = [[], [], {}, {}]
  let last = []
  // (`['to:player', 'reason']`, and `['<to:player>', '[reason]']`)
  const bare = one => (typeof one === 'string' ? one.replace(/^<([^<>]*)>$/, '$1').replace(/^\[([^:]*)(:?)(.*)\]$/, '$1?$2$3') : one)
  const said = one => (typeof one === 'string' ? [one.split(':')[0], one.includes(':') ? one.slice(one.indexOf(':') + 1) : undefined] : [one?.name, one])
  for (const [called, given] of Array.isArray(args) ? args.map(bare).map(said) : Object.entries(args)) {
    if (typeof called !== 'string') throw new TypeError(`${where}: each needs a name, such as { name: 'to', type: 'player' }`)
    const name = called.replace(/\?$/, '')
    const inWords = isObject(given) && ['type', 'min', 'max', 'choices', 'default', 'optional', 'required', 'complete', ...completing, 'name'].some(key => Object.hasOwn(given, key) && !(key === 'name' && Object.keys(given).length === 1 && !Array.isArray(args)))
    const other = inWords && completing.find(one => Object.hasOwn(given, one))
    const own = other ? (({ [other]: complete, ...more }) => ({ complete, ...more }))(given) : given
    const kind = Array.isArray(given) ? given.join('|') : inWords ? kindIn(name, own, where) : given
    if (inWords && own.complete) completes[name] = typeof own.complete === 'function' ? own.complete : () => own.complete
    if (inWords && given.default !== undefined) left[name] = given.default
    if (name !== called || (typeof kind === 'string' && kind.endsWith('?')) || (inWords && (given.optional || given.required === false || given.default !== undefined))) ways.push([...parts])
    else if (ways.length) throw new TypeError(`${where}: "${name}" follows something that may be left out, so it may be as well`)
    const plain = typeof kind === 'string' ? kind.replace(/\?$/, '').trim() : kind
    parts.push(typeof plain === 'string' ? partOf(`${name}:${plain}`, where) : plain === undefined ? partOf(name, where) : { name, takes: plain })
    last = parts.at(-1).takes === 'text' && plain !== 'word' ? [name] : []
  }
  if (last.length) parts.at(-1).takes = 'rest'
  return { forms: [...ways, parts], left, last, completes }
}

/**
 * All ways to write what a text says: with everything, and without what may be left out at the end. `<reason:text>` or `<reason>` at the
 * end takes all that is typed there: into `last` goes its name.
 */
export function formsOf(text, where, last) {
  const [parts, ways] = [[], []]
  for (const [all, needed, left] of text.matchAll(/<([^<>]*)>|\[([^[\]]*)\]|[^\s<>[\]]+|\S/g)) {
    // (`/give <to:player>` begins with the command itself.)
    if (!parts.length && all.startsWith('/')) continue
    if (/^[<>[\]]$/.test(all)) throw new TypeError(`${where}: a ${all} stands alone in "${text}"`)
    if (left !== undefined) ways.push([...parts])
    else if (ways.length) throw new TypeError(`${where}: ${all} follows something that may be left out: say it as another form`)
    if (needed === undefined && left === undefined && all.includes('|')) throw new TypeError(`${where}: what is chosen needs a name: <what:${all}>`)
    parts.push(needed === undefined && left === undefined ? { name: all } : partOf(needed ?? left, where))
  }
  // (`/kick <player> [reason]`: nobody means one word.)
  if (/:\s*(text|string)\s*[>\]]\s*$|[<[]\s*(reason|message|msg|text)\s*[>\]]\s*$/i.test(text) && parts.at(-1).takes === 'text') {
    parts.at(-1).takes = 'rest'
    last.push(parts.at(-1).name)
  }
  return [...ways, parts]
}
