// How a command is written, as its help would say it: `give <to:player> [count:1..64]` is the word
// `give`, somebody who has to be named, and a number that may be left out.
import { types } from 'flint:tables'

const plain = Object.entries(types.CommandTakes[1]).flatMap(([takes, value]) => (value === null && takes !== 'word' ? [takes] : []))
const kinds = {
  ...Object.fromEntries(plain.map(takes => [takes, takes])),
  whole: { whole: [-(2 ** 31), 2 ** 31 - 1] },
  number: { number: [-Infinity, Infinity] },
}
// What others call them.
const others = { int: 'whole', integer: 'whole', float: 'number', double: 'number', decimal: 'number', bool: 'yes-no', boolean: 'yes-no', string: 'text', word: 'text', duration: 'time' }
const own = (of, name) => (Object.hasOwn(of, name) ? of[name] : undefined)
const kindOf = name => own(kinds, own(others, name) ?? name)

/** `to:player`, `count:1..64`, `mode:on|off`, `reason...`, or a name alone, which is one of a kind if it is called so. */
function partOf(said, where) {
  const [, name, dots, kind] = /^([^:.]*)(\.\.\.)?(?::(.*))?$/.exec(said.trim()) ?? []
  if (!name) throw new TypeError(`${where}: "${said}" needs a name, and what it takes behind a colon: <to:player>, <mode:on|off>`)
  if (dots) return { name, takes: 'rest' }
  if (kind === undefined) return { name, takes: kindOf(name) ?? 'text' }
  const takes = kindOf(kind.trim())
  if (takes) return { name, takes }
  const [, least, most] = /^(-?\d+(?:\.\d+)?)\.\.(-?\d+(?:\.\d+)?)$/.exec(kind) ?? []
  if (most) return { name, takes: { [/\./.test(least + most) ? 'number' : 'whole']: [Number(least), Number(most)] } }
  if (kind.includes('|')) return { name, takes: { choice: kind.split('|').map(word => word.trim()) } }
  throw new TypeError(`${where}: "${name}" takes "${kind}", which is none of ${Object.keys(kinds).join(', ')}, 1..64 or one|other`)
}

/**
 * The same said by the names of the parts, one behind the other: `{ to: 'player', amount: '1..1000', reason: 'text?' }`.
 * What ends in a `?` may be left out.
 */
export function formsOfArgs(args, where) {
  const [parts, ways] = [[], []]
  for (const [said, kind] of Object.entries(args)) {
    const name = said.replace(/\?$/, '')
    const left = name !== said || (typeof kind === 'string' && kind.endsWith('?'))
    if (left) ways.push([...parts])
    else if (ways.length) throw new TypeError(`${where}: "${name}" follows something that may be left out, so it may be as well`)
    parts.push(typeof kind === 'string' ? partOf(`${name}:${kind.replace(/\?$/, '')}`, where) : { name, takes: kind })
  }
  return [...ways, parts]
}

/** All ways to write what a text says: with everything, and without what may be left out at the end. */
export function formsOf(text, where) {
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
  return [...ways, parts]
}
