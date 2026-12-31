// What JavaScript has everywhere else and the engine plugins run on has not.
import { readable } from './places.js'
import { WebSocket } from './lines.js'
import { functions } from 'flint:tables'
import { briefly } from './asked.js'
import { known, ticks as inTicks } from './convert.js'
import { askedOf, close, elsewhere, hint, missing, nothingAt, ofInventory, things, undefinedName } from './names.js'
import { later, Promise } from './promise.js'
import { isRunning, server, sorts } from './server.js'
import { otherwise } from './spots.js'
import { text, utf8 } from './text.js'
import { after, cancel, every } from './time.js'
import { fetch } from './web.js'

function told(value, inside = false) {
  if (typeof value === 'string') return inside ? JSON.stringify(value) : value
  if (value instanceof Error) return trace(value)
  if (typeof value === 'bigint') return `${value}n`
  if (typeof value === 'function') return `[function ${value.name || 'without a name'}]`
  if (value === null || typeof value !== 'object') return String(value)
  if (value instanceof Map) return `Map ${told(Object.fromEntries(value), true)}`
  if (value instanceof Set) return `Set ${told([...value], true)}`
  const seen = []
  const plain = JSON.stringify(value, function (_, v) {
    if (typeof v === 'bigint') return Number(v)
    if (ArrayBuffer.isView(v)) return v.length > 32 ? `[${v.length} values]` : [...v]
    if (v !== null && typeof v === 'object') {
      while (seen.length && seen.at(-1) !== this) seen.pop()
      if (seen.includes(v)) return '[itself]'
      seen.push(v)
    }
    return v
  })
  return plain ?? String(value)
}

/** An error as the log shows it: what it says and where it was, by the plugin's own files. */
export function trace(error) {
  if (!(error instanceof Error)) return told(error)
  const stack = readable(error.stack ?? '', globalThis.__flint_lines ?? [], globalThis.__flint_script)
  const cause = error.cause === undefined ? '' : `\nbecause of ${trace(error.cause)}`
  const code = codeAt(stack[0])
  if (code) stack[0] += `  ${code.length > 120 ? `${code.slice(0, 120)}...` : code}`
  let said = error.message
  try {
    said = meant(error, code)
  } catch {
    // (What looks for what was meant can be wrong as well, and must not hide what happened.)
  }
  return [`${error.name}: ${said}`, ...stack].join('\n') + cause
}
/** What an error says, with what was meant if that can be known. */
function meant(error, code) {
  // (The engine does not say what it is that is no function.)
  const [, nothing] = (error instanceof ReferenceError && /^'?([\w$]+)'? is not defined$/.exec(error.message)) || []
  const why = (error.message === 'not a function' ? (notCalled(code) ?? asks(code) ?? ofPlace(code) ?? onlyOf(code)) : nothing && (undefinedName(nothing) ?? asks(code, nothing))) ?? error.message
  // (`for (const player of server.onlinePlayers)`)
  const unasked = /not iterable|not a function/.test(error.message) && [...(code ?? '').matchAll(/(?<![\w$.])server\.(\w+)(?!\w|\s*\()/g)].map(([, name]) => name).find(name => typeof things.server?.[name] === 'function')
  const lacks = unasked ? `server.${unasked} is a function, and what it answers is server.${unasked}()` : notKept(code, error.message) ?? unread(code, /^cannot read property '?([\w$]+)'? of (?:undefined|null)/.exec(error.message)?.[1])
  // (`player.inventory().map(item => item.id)`)
  const isEmpty = !lacks && /^cannot read property .* of undefined/.test(error.message) && /\b(inventory|enderChest|container|equipment)\s*\(/.test(code ?? '')
  return `${why}${lacks ? `: ${lacks}` : isEmpty ? ": an empty slot is undefined in that list, and any other is the item, such as { id: 'minecraft:bread', count: 3 }" : ''}`
}
/** What to write for `storage('homes')`. */
const how = {
  storage: "storage.homes is what is kept by that name, and storage.homes = ... keeps it",
  settings: 'settings.radius is the setting of that name',
  server: "it has functions, such as server.broadcast('hi')",
}
function notCalled(code = '') {
  const [, what] = /(?<![\w$.])(storage|settings|server)\s*\(/.exec(code) ?? []
  return what && `${what} is no function: ${how[what]}`
}
/** `player.location.block().add(1, 0, 1)`: what a place is asked by another name. */
function ofPlace(code = '') {
  const [, of = 'pos', word] = [...code.matchAll(/(?:(?<![\w$])(\w*(?:pos|loc|location|spot))|\.\s*(?:block|center|offset|next)\s*\([^()]*\))\s*(?=\.\s*(\w+)\s*\()/gi)].find(([, , word]) => Object.hasOwn(otherwise, word.toLowerCase())) ?? []
  return word && `there is no ${of}.${word}: did you mean ${of}.${otherwise[word.toLowerCase()]}?`
}
const own = one => Object.entries(Object.getOwnPropertyDescriptors(one.prototype)).flatMap(([name, { value }]) => (typeof value === 'function' && name !== 'constructor' ? name : []))
const kinds = { text: own(String), list: own(Array), Map: own(Map), Set: own(Set), Date: own(Date) }
/** `text.match(...)` of a number, the only call in its line: what has a `match`. */
function onlyOf(code = '') {
  const [call, another] = code.replace(/(['"`]).*?\1/g, '').matchAll(/([\w$.?]*[\w$\])])\s*\??\.\s*([\w$]+)\s*\(|(?<![\w$.])(?!(?:if|for|while|switch|return|catch|function)\b)[\w$]+\s*\(/g)
  if (!call?.[2] || another) return
  const [, of, name] = call
  const has = Object.keys(kinds).filter(kind => kinds[kind].includes(name) && !Object.hasOwn(Object.prototype, name))
  const named = /^[\w$.]+$/.test(of) && of
  if (has.length) return `${named || 'what stands before it'} has no ${name}(...) here: a ${has.join(' or a ')} has one${named && has[0] === 'text' ? `, and String(${of}) makes a text of it` : ''}`
}
/** The line of a script's own file that a line of a stack names. */
function codeAt(place = '') {
  const [, file, line] = /\((.+):(\d+)\)$/.exec(place) ?? []
  return file && globalThis.__flint_text?.(file)?.split('\n')[line - 1]?.trim()
}
/** Whether a call of `server` is about a player or a mob, which it takes first. */
const ofSomebody = name => ['player', 'entity', 'mob'].includes(functions[name]?.[0]?.[0])
/** Whether players or entities are asked this themselves. */
const isTheirs = name => Object.values(sorts).some(sort => Object.hasOwn(sort, name))
const isSomebody = of => /(^|\.)(p|pl)$|player|entity|mob|victim|target|killer|attacker/i.test(of)
/** How it is called for `of`: `player.ping()`, `server.sendMessage(id, ...)`. */
const calledFor = (of, called) => {
  // (Whoever sets a player's team does not make one.)
  const name = called === 'setTeam' && isSomebody(of) ? 'joinTeam' : called
  return isSomebody(of) && isTheirs(name)
    ? `${of}.${briefly(name)}(${functions[name].length > 1 ? '...' : ''})`
    : `server.${name}${ofSomebody(name) ? `(${of}${functions[name].length > 1 ? ', ...' : ''})` : ''}`
}
/** What is written like `of.name` among what players and entities are asked. */
function likeTheirs(of, name) {
  const all = Object.values(sorts).flatMap(sort => Object.getOwnPropertyNames(sort).filter(one => briefly(one) === one))
  const meant = close(name, [...new Set(all)])
  return meant.length ? `there is no ${of}.${name}: did you mean ${meant.map(one => `${of}.${one}`).join(', ')}?` : undefined
}
/** What a line of code asks of `server` and the like that they do not have, or of others that only the server has. `isRead`: what
 * is only read as well, if other servers call something so. */
export function asks(code = '', only, isRead = false) {
  // (`player.setData('coins', 5)`: only mobs and blocks can keep something. `player.raycast(5)`: it begins at their eyes.)
  const known = { setData: 'setMetadata', getData: 'setMetadata', dataKeys: 'setMetadata', raycast: 'targetBlock' }
  const meant = name => Object.hasOwn(known, name) && hint(known[name], [], elsewhere.calls)
  // (`call.player.teleport(...)`, where a command keeps all it is given in one name.)
  const calls = [...code.matchAll(/(?<![\w$.])((?:\w+\s*\.\s*)?player|\w+)\s*\.\s*(\w+)(\s*\()?/g)].filter(([, of]) => !only || of === only)
  const others = calls.filter(([, of]) => !Object.hasOwn(things, of))
  // (`player.inventory.addItem('bread')`, and `inv.addItem('bread')`.)
  const theirs = one => one === 'clearInventory' || (Object.hasOwn(functions, one) && isTheirs(one))
  const isTheirInventory = /(?<![\w$.])(?:((?:\w+\s*\.\s*)?\w+)\s*\.\s*)?(inv|(?:get)?equipment|\w*inventory)\s*(?:\(\s*\))?\s*\.\s*(\w+)/gi
  for (const [, of, had, word] of only ? [] : code.matchAll(isTheirInventory)) {
    if (Object.hasOwn(things, of ?? had)) continue
    const inside = ofInventory(of ? `${of}.${had}` : had, word, elsewhere.calls, theirs, one => (functions[one] ? calledFor(isSomebody(of ?? '') ? of : 'player', one) : `${of ?? 'player'}.${one}()`))
    if (inside) return inside
  }
  const [, of, name] = others.find(([, , name]) => Object.hasOwn(server, name) && !isTheirs(name)) ?? []
  // (Players have it, but an id has not.)
  const [, id, its, brackets] = others.find(([, , name]) => Object.hasOwn(server, name)) ?? []
  if (id && !brackets && isSomebody(id) && isTheirs(its)) return `${id}.${its} is a function, and what it answers is ${calledFor(id, its)}`
  return (
    // (`storage.wins` is whatever the plugin keeps by that name.)
    calls.map(([, of, name, called]) => (called || of !== 'storage') && missing(of, name)).find(Boolean) ??
    (of ? `there is no ${of}.${name}: ${meant(name) || `did you mean ${calledFor(of, name)}?`}` : others.map(([, of, name, called]) => (called || isRead) && !isTheirs(name) && askedOf(of, name, one => calledFor(of, one))).find(Boolean)) ??
    others.map(([, of, name, called]) => called && isSomebody(of) && !isTheirs(name) && likeTheirs(of, name)).find(Boolean) ??
    (id ? `there is no ${id}.${its}: did you mean server.${its}(${id}${functions[its].length > 1 ? ', ...' : ''})?` : undefined)
  )
}
/** `storage.wins[player.uuid] = 1`, before there is a `storage.wins`. */
function notKept(code = '', message) {
  if (!/^cannot (read|set) property .* of undefined/.test(message)) return undefined
  const name = [...code.matchAll(/(?<![\w$.])storage\s*\.\s*(\w+)\s*[.[]/g)].map(([, name]) => name).find(name => !(name in things.storage))
  return name && `nothing is kept yet as storage.${name}: \`storage.${name} ??= {}\` before it makes it (or \`??= []\`, for a list)`
}
/** Why nothing is there of which a line of code wants to know `property`: `player.data.kills`. */
function unread(code = '', property) {
  const [, of, name] = [...code.matchAll(/(?<![\w$.])((?:\w+\s*\.\s*)?player|\w+)\s*\??\.\s*(\w+)\s*\??\.\s*(\w+)/g)].find(([, , , asked]) => asked === property) ?? []
  if (!of) return undefined
  // (`player.world.createExplosion(...)`: a world is asked nothing, the server is.)
  const asked = /^(world|level)$/i.test(name) && isSomebody(of) && asks(`${of}.${property}(`)?.split(': did you mean ')[1]
  if (asked) return `there is no ${of}.${name}: did you mean ${asked}`
  return Object.hasOwn(server, name) && !Object.hasOwn(things, of) ? `there is no ${of}.${name}: did you mean ${calledFor(of, name)}?` : nothingAt(of, name, one => calledFor(of, one))
}
/** (A stack that a script puts into a text says where it was in the script's own files as well.) */
const placed = text => (text.includes('(<input>:') ? readable(text, [], globalThis.__flint_script).join('\n') : text)
const say = level =>
  (...values) => {
    const line = values.map(value => told(typeof value === 'string' ? placed(value) : value)).join(' ')
    if (isRunning()) server.log(level, line)
    else building.push(line)
  }
const building = []
/** What was logged while the plugin was being built. */
export const loggedBefore = () => building.splice(0)

// (`setInterval(greet, '5m')` works as well, as `every` has it.)
const ticks = (ms, name) => {
  const time = Number(ms ?? 0)
  if (Number.isNaN(time) && typeof ms !== 'string') throw new TypeError(`${name}: the time is ${ms}, not a number of milliseconds`)
  return Number.isNaN(time) ? inTicks(ms, `${name}: the time`) : Math.max(1, Math.ceil(time / 50))
}

// (The engine makes its numbers up when the plugin is built: they would be the same after every
// start.)
let seed = null
function random() {
  seed ??= [Date.now() >>> 0, Math.floor(Date.now() / 2 ** 32), Math.floor((performance?.now?.() ?? 0) * 1e6) >>> 0, 1]
  // sfc32
  let [a, b, c, d] = seed
  const t = (((a + b) | 0) + d) | 0
  d = (d + 1) | 0
  a = b ^ (b >>> 9)
  b = (c + (c << 3)) | 0
  c = (c << 21) | (c >>> 11)
  c = (c + t) | 0
  seed = [a, b, c, d]
  return (t >>> 0) / 2 ** 32
}
/** Starts the random numbers of a server's run. */
export function shuffle() {
  seed = null
  for (let i = 0; i < 12; i++) random()
}
Math.random = random

Object.assign(globalThis, {
  Promise,
  queueMicrotask: later,
  console: { log: say('info'), info: say('info'), debug: say('debug'), trace: say('trace'), warn: say('warn'), error: say('error') },
  setTimeout: (run, ms, ...args) => after(ticks(ms, 'setTimeout'), run, ...args),
  setInterval: (run, ms, ...args) => every(ticks(ms, 'setInterval'), run, ...args),
  clearTimeout: cancel,
  clearInterval: cancel,
  fetch,
  WebSocket,
  TextEncoder: class TextEncoder {
    encoding = 'utf-8'
    encode = (value = '') => utf8(value)
  },
  TextDecoder: class TextDecoder {
    encoding = 'utf-8'
    decode = (bytes = []) => text(ArrayBuffer.isView(bytes) ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength) : new Uint8Array(bytes))
  },
})
things.console = console
known.told = told
