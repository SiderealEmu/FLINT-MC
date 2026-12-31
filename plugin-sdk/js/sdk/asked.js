// What players and entities are asked themselves: `player.sendMessage('hi')` is `server.sendMessage(player, 'hi')`.
import { Everybody } from './people.js'

/** Whom it is about need not be said again: `mob.remove()` is `server.removeEntity(mob)`. (`playerAddress` stays as it is:
 *  a script that may see those is known by that word.) */
export function briefly(name) {
  if (name === 'playerAddress') return name
  const brief = name.replace(/(?<=[a-z])(Player|Entity|As)(?=[A-Z]|$)|^(player|entity)(?=[A-Z])/, '')
  return brief[0].toLowerCase() + brief.slice(1)
}

/** Which values of a call are the place and who alone hears or sees it, if it has both: `[1, 4]` for `playSound`. */
export function whereTheyAre(params) {
  const [at, only] = ['at', 'only'].map(name => params.indexOf(name))
  return at >= 0 && only > at ? [at, only] : []
}
// (A number is asked nothing: `2` would be entity 2.)
const isSpot = value => (Array.isArray(value) ? value.length === 3 && value.every(one => typeof one === 'number') : typeof value === 'object' && typeof (value?.location ?? value)?.x === 'number')
/** `player.playSound('block.bell.use')` is heard where they are, and by them alone; that of a mob by everybody near. */
function there(one, values, at, only, params) {
  // (`player.playSound('block.chest.open', pos)`, or the place first: somewhere else, and by them alone as well.)
  const found = values.slice(0, at + 1).findIndex(isSpot)
  const place = found < 0 ? one : values[found]
  if (found >= 0) values = values.filter((_, i) => i !== found)
  const [before, after] = [values.slice(0, at), values.slice(at)]
  const last = after.at(-1)
  const isNamed = last !== null && typeof last === 'object' && Object.keys(last).some(key => params.includes(key))
  if (!only) return [...before, place, ...after]
  if (isNamed) return [...before, place, ...after.slice(0, -1), { ...last, only: one }]
  return [...before, place, ...Array.from({ length: only - at - 1 }, (_, i) => after[i]), one]
}

/** `${player} joined` */
const named = Object.create(Object.prototype, { toString: { value() { return this.name }, writable: true, configurable: true } })

/** What sets what the server said of somebody. */
export const changes = { health: 'setHealth', food: 'setFood', level: 'setExperience', gameMode: 'setGameMode', location: 'teleport', heldItem: 'setSlot' }
const onlySaid = name => `is only what the server said, and to set it changes nothing in the game${changes[name] ? `: ${changes[name]}(...) does` : ''}`

/**
 * What puts the calls to the players and entities in a value of the server's: `dresses(type)` is a function that gives
 * a value of this type with them, or undefined if there are none in them. The calls are in what the records inherit
 * from, where neither `{ ...player }` nor JSON finds them.
 *
 * @param tables `flint:tables`
 * @param server What has the calls.
 * @param places What places are asked (spots.js), by their types.
 */
export function dresser({ types, theirs, functions, before }, server, places) {
  const [sorts, byId] = [{ ...places }, new Set()]
  for (const [of, names] of Object.entries(theirs)) {
    const calls = {}
    const add = (name, call, value = { [name](...values) { return server[call](this, ...values) } }[name]) => {
      if (Object.hasOwn(types[of][1], name) || Object.hasOwn(calls, name)) return
      calls[name] = { value, writable: true, configurable: true }
      // (It takes the id of whom it is about, and not their name or where they are.)
      if (call && functions[call][0][1] === 's32') byId.add(value)
    }
    for (const name of names) add(name, name)
    for (const name of names) add(briefly(name), name)
    // (`player.getClient()`: as it was called before.)
    for (const [was, name] of Object.entries(before)) if (names.includes(name)) add(briefly(was), name)
    for (const name in functions) {
      const params = functions[name].map(([param]) => param)
      const [at, only] = whereTheyAre(params)
      if (only) add(name, undefined, { [name](...values) { return server[name](...there(this, values, at, of === 'Player' && only, params)) } }[name])
    }
    sorts[of] = Object.create(of === 'Player' ? named : Object.prototype, calls)
  }

  const known = new Map()
  const inside = parts => parts.filter(([, dress]) => dress)
  const within = (value, parts) => {
    for (const [name, dress] of parts) value[name] = dress(value[name])
    return value
  }
  const asks = { Player: id => server.getPlayer(id), Entity: id => server.getEntity(id) }
  const isSomebody = type => Object.hasOwn(asks, type)
  function dresses(type) {
    if (Array.isArray(type)) {
      const [is, ...of] = type
      if (is === 'tuple') {
        const parts = inside(of.map((one, i) => [i, dresses(one)]))
        return parts.length ? value => within(value, parts) : undefined
      }
      const dress = is === 'result' ? undefined : dresses(of[0])
      if (!dress) return undefined
      if (is !== 'list') return value => (value === undefined || value === null ? value : dress(value))
      return values => {
        for (let i = 0; i < values.length; i++) values[i] = dress(values[i])
        return values
      }
    }
    if (known.has(type)) return known.get(type)
    known.set(type, undefined)
    const [sort, members] = types[type] ?? []
    if (sort === 'record') {
      const parts = inside(Object.entries(members).map(([name, [of]]) => [name, dresses(of)]))
      const own = Object.hasOwn(sorts, type) ? sorts[type] : undefined
      if (own) {
        const everybody = isSomebody(type) && new Everybody({ sort: own, members: Object.keys(members), ask: asks[type], stays: type === 'Player', refuse: name => `${name} ${onlySaid(name)}` })
        known.set(type, value => {
          for (const [name, dress] of parts) if (value[name]) value[name] = dress(value[name])
          return everybody ? everybody.meet(value) : Object.setPrototypeOf(value, own)
        })
      } else if (parts.length) known.set(type, value => within(value, parts))
    } else if (sort === 'variant') {
      const cases = Object.fromEntries(inside(Object.entries(members).map(([name, of]) => [name, of && dresses(of)])))
      // (`${location.dimension}` is its id.)
      if (Object.hasOwn(sorts, type)) known.set(type, value => Object.setPrototypeOf(value, sorts[type]))
      else if (Object.keys(cases).length) {
        known.set(type, value => {
          if (cases[value.tag]) value.val = cases[value.tag](value.val)
          return value
        })
      }
    }
    return known.get(type)
  }
  /**
   * Whoever has only the id of somebody asks the same: `server.spawnEntity('zombie', at)` is a number, and so is the
   * `killer` of an event, and `zombie.addEffect('speed', '10s')` is `server.addEffect(zombie, 'speed', '10s')`.
   * `zombie.health` and all else that is known of them is asked for anew each time, and is undefined once they are gone.
   */
  function askedByIds() {
    const now = id => server.getPlayer(id) ?? server.getEntity(id)
    const who = (id, name) => {
      const found = now(id)
      if (!found) throw new Error(`${name}: nobody has the id ${id} (any more)`)
      return found
    }
    // (What both are asked is as an entity is asked.)
    for (const sort of [sorts.Player, sorts.Entity]) {
      for (const name of Object.getOwnPropertyNames(sort)) {
        const isById = byId.has(sort[name])
        const value = { [name](...values) { return isById ? sort[name].apply(Number(this), values) : who(Number(this), name)[name](...values) } }[name]
        Object.defineProperty(Number.prototype, name, { value, writable: true, configurable: true })
      }
    }
    for (const name in { ...types.Player[1], ...types.Entity[1] }) {
      Object.defineProperty(Number.prototype, name, {
        get() {
          return name === 'id' ? Number(this) : now(Number(this))?.[name]
        },
        set() {
          throw new Error(`${name} ${onlySaid(name)}`)
        },
        configurable: true,
      })
    }
  }
  return { sorts, dresses, askedByIds }
}
