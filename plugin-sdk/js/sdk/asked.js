// What players and entities are asked themselves: `player.sendMessage('hi')` is `server.sendMessage(player, 'hi')`.

/** Whom it is about need not be said again: `mob.remove()` is `server.removeEntity(mob)`. (`playerAddress` stays as it is:
 *  a script that may see those is known by that word.) */
export function briefly(name) {
  if (name === 'playerAddress') return name
  const brief = name.replace(/(?<=[a-z])(Player|Entity|As)(?=[A-Z]|$)|^(player|entity)(?=[A-Z])/, '')
  return brief[0].toLowerCase() + brief.slice(1)
}

/**
 * What puts the calls to the players and entities in a value of the server's: `dresses(type)` is a function for values
 * of this type, or undefined if there are none in them. The records stay what they are: the calls are in what they
 * inherit from, where neither `{ ...player }` nor JSON finds them.
 *
 * @param tables `flint:tables`
 * @param server What has the calls.
 */
export function dresser({ types, theirs }, server) {
  const sorts = {}
  for (const [of, names] of Object.entries(theirs)) {
    const calls = {}
    const add = (name, call) => {
      if (Object.hasOwn(types[of][1], name) || Object.hasOwn(calls, name)) return
      const value = { [name](...values) { return server[call](this, ...values) } }[name]
      calls[name] = { value, writable: true, configurable: true }
    }
    for (const name of names) add(name, name)
    for (const name of names) add(briefly(name), name)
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
