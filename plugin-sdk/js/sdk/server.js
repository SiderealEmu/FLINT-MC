// The server's calls, as `server.sendMessage(player, 'hi')`.
import * as host from 'flint:server'
import { before, changesThem, fails, functions, gives, instead, theirs, types, unnamed } from 'flint:tables'
import { dresser } from './asked.js'
import { asPlace, convert, converterOfAll, dimensionId, known } from './convert.js'
import { asParts, clickable } from './parts.js'
import { changed } from './people.js'
import { plain } from './shapes.js'
import { elsewhere, things } from './names.js'
import { spotsWith } from './spots.js'

const state = { running: false, early: false }

/** From here on the plugin runs in a server (and is no longer being built). */
export const nowRunning = () => void (state.running = true)
export const isRunning = () => state.running
/** Whether a script is read just now, at the top of whose file things can be kept already. */
export const early = is => void (state.early = is)
export const canKeep = () => state.running || state.early
export const tooEarly = name =>
  new Error(
    `${/^storage[A-Z]/.test(name) ? `storage.${name[7].toLowerCase()}${name.slice(8)}` : `server.${name}`} was called before the plugin runs. Nothing can be before \`enable\`: call it there or in an event${name === 'storageGet' ? ". (At the top can stand `storage.homes ??= {}` and `const homes = storage.table('homes')`)" : ''}`,
  )

export const server = (things.server = {})
elsewhere.calls = instead
const { sorts, dresses, askedByIds } = dresser({ types, theirs, functions, before }, server, {
  ...spotsWith(asPlace, dimensionId),
  // (`${pos.dimension}:${pos.x}`)
  Dimension: Object.create(Object.create(Object.prototype, { toString: { value() { return dimensionId(this) }, writable: true, configurable: true } })),
})
for (const sort of Object.values(sorts)) plain.add(sort)
export { askedByIds, dresses, sorts }
const changing = new Set(changesThem)
/** Why the server did not do something, with the `kind` it is of: `gone`, `not-loaded`, `not-allowed` or `other`. */
export class ServerError extends Error {
  constructor(message, kind) {
    super(message)
    this.kind = kind
  }
}
function whyNot(error) {
  const { kind, message } = error.payload ?? {}
  return typeof kind === 'string' ? new ServerError(message, kind) : error
}
/** A call that can fail. Nobody has to look first whether a player is still there: that is no error, but `false`. (Where a value is
 *  asked for, whoever goes on with it has to hear that there is none.) */
function orWhyNot(call, how, given) {
  const nothing = how === 'done' || given === 'bool' ? false : undefined
  return (...values) => {
    try {
      const answer = call(...values)
      return how === 'done' ? true : answer
    } catch (error) {
      const why = whyNot(error)
      if (why.kind !== 'gone' || how === 'gives') throw why
      return nothing
    }
  }
}
for (const name in functions) {
  const [call, convertAll, dress] = [fails[name] ? orWhyNot(host[name], fails[name], gives[name]) : host[name], converterOfAll(name, functions[name]), gives[name] && dresses(gives[name])]
  server[name] = (...values) => {
    const given = convertAll(values)
    if (!state.running && !(state.early && /^(storage|db)[A-Z]/.test(name))) throw tooEarly(name)
    if (changing.has(name)) return changed(values[0], call, given)
    if (!dress) return call(...given)
    const answer = call(...given)
    return answer === undefined ? answer : dress(answer)
  }
}
// (`server.setTimeOfDay('noon')`: as `/time set` has them.)
const times = { day: 1000, noon: 6000, sunset: 12000, night: 13000, midnight: 18000, sunrise: 23000 }
const { setTimeOfDay } = server
if (setTimeOfDay) server.setTimeOfDay = (...given) => setTimeOfDay(...given.map(time => (Object.hasOwn(times, time) ? times[time] : time)))
// (`player.sendMessage({ text: '[yes]', click_event: { ... } })`; and a list of texts is so many lines.)
for (const [say, inParts] of [['sendMessage', 'sendParts'], ['broadcast', 'broadcastParts']]) {
  const { [say]: plainly, [inParts]: parts } = server
  if (parts) server[inParts] = (...given) => parts(...given.slice(0, -1), asParts(given.at(-1)))
  if (!plainly) continue
  server[say] = (...given) => {
    if (say === 'broadcast' && given.length > 1) {
      const node = typeof given[1] === 'string' && given[1].includes('.') ? `'${given[1]}'` : 'node'
      throw new TypeError(`broadcast takes 1 value, the message, and everybody reads it. For some alone: for (const p of server.onlinePlayers()) if (p.hasPermission(${node})) p.sendMessage(message)`)
    }
    const [message, pieces] = [given.at(-1), clickable(given.at(-1))]
    if (pieces) return server[inParts](...given.slice(0, -1), pieces)
    if (Array.isArray(message) && message.length && message.every(line => typeof line === 'string')) {
      const done = message.map(line => plainly(...given.slice(0, -1), line))
      return say === 'broadcast' ? undefined : done.every(Boolean)
    }
    return plainly(...given)
  }
}
// (`server.getPlayer(uuid)`, `server.getPlayer('Steve')`)
const { getPlayer } = server
if (getPlayer) {
  server.getPlayer = of => {
    if (typeof of !== 'string') return getPlayer(of)
    return /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(of) ? server.playerByUuid(of) : (server.findPlayer(of) ?? (/^\d+$/.test(of) ? getPlayer(Number(of)) : undefined))
  }
}
// (`other.hidePlayer(player)`, as others have it, would hide the other one from everybody.)
const { hidePlayer } = server
if (hidePlayer) {
  server.hidePlayer = (player, ...seenBy) => {
    const [from] = seenBy
    if (typeof from === 'number' || from?.uuid !== undefined || /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(from)) {
      throw new TypeError('hidePlayer hides the player it is called on, `player.hidePlayer()`, from everybody but who has the permission `seenBy`, or but for some: `player.hidePlayer({ only: [friend] })`. From some alone they are hidden with `player.keepOutOfView([other.uuid])`')
    }
    // (`player.hidePlayer([friend, another])`)
    if (Array.isArray(from)) seenBy = [{ only: from }]
    return hidePlayer(player, ...seenBy)
  }
}
// `server.highestBlock(player)`: in the column where they stand.
const { highestBlock } = server
if (highestBlock) {
  server.highestBlock = (...given) => {
    // (`server.highestBlock(x, z)`: in the overworld, as any place without a dimension.)
    if (given.length === 2 && given.every(one => typeof one === 'number')) given = [[given[0], 0, given[1]]]
    if (given.length !== 1) return highestBlock(...given)
    const { dimension, x, z } = convert('BlockPos', given[0], 'highestBlock: pos')
    return highestBlock(dimension, x, z)
  }
}
// What was called otherwise before 0.157: `server.getBlock(pos)`. (Nobody is told of these names, but whoever has them keeps them.)
for (const [was, name] of Object.entries(before)) Object.defineProperty(server, was, { get: () => server[name], set: value => void (server[name] = value), configurable: true })
// What players wear is in their slots.
const slotOf = (player, slot) => ({ feet: 36, legs: 37, chest: 38, head: 39, 'off-hand': 40 })[slot] ?? server.heldSlot(player)
const isPlayer = of => typeof of === 'object' && of !== null && 'edition' in of
// `server.setEquipment(mob, { head: 'iron_helmet', hand: 'bow' })`: all of it at once.
const { equipment, setEquipment } = server
if (setEquipment) {
  const wear = (of, slot, item, ...more) => (isPlayer(of) ? server.setSlot(of, slotOf(of, convert('EquipmentSlot', slot, 'setEquipment: slot')), item) : setEquipment(of, slot, item, ...more))
  server.setEquipment = (of, slots, ...more) => {
    if (slots === null || typeof slots !== 'object' || Object.hasOwn(slots, 'slot')) return wear(of, slots, ...more)
    return Object.keys(slots).map(slot => wear(of, slot, slots[slot], ...more)).every(Boolean)
  }
}
if (equipment) {
  server.equipment = of => {
    if (!isPlayer(of)) return equipment(of)
    const all = server.inventory(of)
    return types.EquipmentSlot[1].map(slot => all[slotOf(of, slot)])
  }
}
known.dimensions = () => (state.running ? server.dimensions() : [])
// (What the file names is what the server's owner is told that the plugin may do: see lib/build.mjs.)
for (const name of unnamed) {
  server[name] = () => {
    throw new Error(`server.${name} was found nowhere in the plugin's code when it was built, so its file does not ask for it. Write the name out: server.${name}(...)`)
  }
}
