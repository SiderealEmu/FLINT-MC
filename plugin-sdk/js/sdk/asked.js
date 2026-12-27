// What players and entities are asked themselves: `player.sendMessage('hi')` is `server.sendMessage(player, 'hi')`.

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
/** `player.playSound('block.bell.use')` is heard where they are, and by them alone; that of a mob by everybody near. */
function there(one, values, at, only, params) {
  const [before, after] = [values.slice(0, at), values.slice(at)]
  const last = after.at(-1)
  const isNamed = last !== null && typeof last === 'object' && Object.keys(last).some(key => params.includes(key))
  if (!only) return [...before, one, ...after]
  if (isNamed) return [...before, one, ...after.slice(0, -1), { ...last, only: one }]
  return [...before, one, ...Array.from({ length: only - at - 1 }, (_, i) => after[i]), one]
}

/**
 * What puts the calls to the players and entities in a value of the server's: `dresses(type)` is a function for values
 * of this type, or undefined if there are none in them. The records stay what they are: the calls are in what they
 * inherit from, where neither `{ ...player }` nor JSON finds them.
 *
 * @param tables `flint:tables`
 * @param server What has the calls.
 */
export function dresser({ types, theirs, functions }, server) {
  const sorts = {}
  for (const [of, names] of Object.entries(theirs)) {
    const calls = {}
    const add = (name, call, value = { [name](...values) { return server[call](this, ...values) } }[name]) => {
      if (Object.hasOwn(types[of][1], name) || Object.hasOwn(calls, name)) return
      calls[name] = { value, writable: true, configurable: true }
    }
    for (const name of names) add(name, name)
    for (const name of names) add(briefly(name), name)
    for (const name in functions) {
      const params = functions[name].map(([param]) => param)
      const [at, only] = whereTheyAre(params)
      if (only) add(name, name, { [name](...values) { return server[name](...there(this, values, at, of === 'Player' && only, params)) } }[name])
    }
    sorts[of] = Object.create(Object.prototype, calls)
  }

  const known = new Map()
  const inside = parts => parts.filter(([, dress]) => dress)
  function dresses(type) {
    if (Array.isArray(type)) {
      const [is, ...of] = type
      if (is === 'tuple') {
        const parts = inside(of.map((one, i) => [i, dresses(one)]))
        return parts.length ? value => parts.forEach(([i, dress]) => dress(value[i])) : undefined
      }
      const dress = is === 'result' ? undefined : dresses(of[0])
      if (!dress) return undefined
      return is === 'list' ? values => values.forEach(value => dress(value)) : value => void (value !== undefined && value !== null && dress(value))
    }
    if (Object.hasOwn(sorts, type)) return value => void Object.setPrototypeOf(value, sorts[type])
    if (known.has(type)) return known.get(type)
    known.set(type, undefined)
    const [sort, members] = types[type] ?? []
    if (sort === 'record') {
      const parts = inside(Object.entries(members).map(([name, [of]]) => [name, dresses(of)]))
      if (parts.length) known.set(type, value => parts.forEach(([name, dress]) => dress(value[name])))
    } else if (sort === 'variant') {
      const cases = Object.fromEntries(inside(Object.entries(members).map(([name, of]) => [name, of && dresses(of)])))
      if (Object.keys(cases).length) known.set(type, value => cases[value.tag]?.(value.val))
    }
    return known.get(type)
  }
  return { sorts, dresses }
}
