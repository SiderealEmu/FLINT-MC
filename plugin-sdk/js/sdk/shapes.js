// Things of a plugin's own, as most people write them down: all that is to be said of an item beside each other,
// `{ texture, attackDamage: 8, durability: 900 }`, and not each in the part of it where the server looks for it.
import { otherwise, speaks, types } from 'flint:tables'

export const isObject = value => value !== null && typeof value === 'object'
/** What an object inherits from that is nothing but its fields: players and entities have calls there (server.js). */
export const plain = new Set([Object.prototype, null])
export const isPlain = value => isObject(value) && plain.has(Object.getPrototypeOf(value))

const wordOf = key => key.toLowerCase().replace(/[-_]/g, '')
/** What is right for somebody who says `key` about a `name`, a record or a call. */
export const calledHere = (name, key) => {
  const [own, word] = [otherwise[name] ?? {}, wordOf(key)]
  return Object.hasOwn(own, word) ? own[word] : undefined
}

/** Whether both are the same kind of value: a number for a number, a text for a text or for a list of them. */
const alike = (sample, value) => (Array.isArray(sample) && !Array.isArray(value) && alike(sample[0], value)) || (typeof sample === typeof value && isObject(sample) === isObject(value) && Array.isArray(sample) === Array.isArray(value))
/** Where in a sample the value that somebody called `word` belongs: the way there. */
function wayTo(sample, word, value) {
  const [ways, deeper] = [Object.entries(sample), []]
  // (`<picture>` is no sample of one.)
  if (ways.some(([, own]) => typeof own === 'string' && own.startsWith('<'))) return undefined
  for (const [key, own] of ways) {
    if (alike(own, value) && (!isObject(own) || Array.isArray(own) || wordOf(key) === word)) return [key]
    if (isPlain(own)) deeper.push([key, own])
  }
  for (const [key, own] of deeper) {
    const way = wayTo(own, word, value)
    if (way) return [key, ...way]
  }
  return undefined
}
/** `thing` with `value` there, on the way. */
function put(thing, [key, ...way], value) {
  if (thing !== undefined && !isPlain(thing)) return undefined
  if (!way.length) return { ...thing, [key]: value }
  const deeper = put(thing?.[key], way, value)
  return deeper && { ...thing, [key]: deeper }
}
/** `thing` with whatever the sample has and it has not. */
function filled(thing, sample) {
  if (thing === undefined) return sample
  if (!isPlain(thing) || !isPlain(sample)) return thing
  return { ...thing, ...Object.fromEntries(Object.entries(sample).map(([key, own]) => [key, filled(thing[key], own)])) }
}

/** `{ health: 40 }` of a mob is `{ attributes: { max_health: 40 } }`: the samples of what is said otherwise know where it belongs. */
export function placed(name, thing) {
  if (!isPlain(thing)) return thing
  let out = thing
  for (const [key, value] of Object.entries(thing)) {
    const sample = Object.hasOwn(types[name][1], key) || value === undefined ? undefined : calledHere(name, key)
    if (!isPlain(sample)) continue
    const { [key]: _, ...rest } = out
    // (`transparent: true` is the sample as it stands.)
    const way = wayTo(sample, wordOf(key), value)
    if (way) out = filled(put(rest, way, value), sample) ?? out
    else if (typeof value === 'boolean' && !JSON.stringify(sample).includes('<')) out = value ? filled(rest, sample) : rest
  }
  return out
}

// What a thing is called says what it is: a `ruby_pickaxe`.
const byName = {
  tool: { kind: { sword: 'sword', pickaxe: 'pickaxe', axe: 'axe', shovel: 'shovel', spade: 'shovel', hoe: 'hoe' }, tier: 'iron' },
  armour: { piece: { helmet: 'helmet', hat: 'helmet', cap: 'helmet', mask: 'helmet', crown: 'helmet', chestplate: 'chestplate', tunic: 'chestplate', leggings: 'leggings', boots: 'boots' }, look: 'iron' },
}
/** What of a thing belongs in one of its parts, as `attackDamage` in the `tool` of an item, goes there. */
export function inParts(name, thing) {
  if (!isPlain(thing)) return thing
  const [of, part] = [types[name][1], speaks[name]]
  if (thing[part] !== undefined) return thing
  const cases = Object.fromEntries(Object.entries(types[of[part][0]][1]).filter(([, type]) => types[type]?.[0] === 'record'))
  const loose = Object.keys(thing).filter(key => !Object.hasOwn(of, key) && !Object.hasOwn(cases, key) && thing[key] !== undefined)
  const has = tag => loose.filter(key => Object.hasOwn(types[cases[tag]][1], key))
  const word = String(thing.id ?? thing.name ?? '').split('_').at(-1)
  const [said, another] = Object.keys(cases).filter(tag => thing[tag] !== undefined)
  if (another) return thing
  const called = Object.entries(byName).find(([, own]) => Object.values(own).some(names => isObject(names) && Object.hasOwn(names, word)))?.[0]
  // (What has nothing but a `durability` can be anything.)
  const [[most, likely], [next]] = Object.keys(cases).map(tag => [has(tag).length, tag]).sort(([a], [b]) => b - a)
  const tag = said ?? (called && has(called).length ? called : most > next ? likely : undefined)
  if (tag === undefined) return thing
  const [must, second] = Object.keys(byName[tag] ?? {})
  // `tool: 'pickaxe'`
  const own = typeof thing[tag] === 'string' && must ? { [must]: thing[tag] } : thing[tag] === true ? {} : (thing[tag] ?? {})
  if (!isPlain(own)) return thing
  const { [tag]: _, ...rest } = thing
  const inside = { ...own }
  for (const key of has(tag)) {
    if (inside[key] === undefined) inside[key] = rest[key]
    delete rest[key]
  }
  if (must) {
    // (What only hits hard is a sword.)
    inside[must] ??= byName[tag][must][word] ?? (tag === 'tool' && (inside.attackDamage ?? inside.attackSpeed) !== undefined ? 'sword' : undefined)
    inside[second] ??= byName[tag][second]
  }
  return { ...rest, [tag]: inside }
}
