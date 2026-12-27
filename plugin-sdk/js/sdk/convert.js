// What a plugin says, made into exactly what the server takes: what was left out is filled in,
// shorter ways to say a thing are spelled out, and whatever cannot be meant is told in words. (A
// wrong value that got past here would stop the plugin.)
import { types } from 'flint:tables'
import { utf8 } from './text.js'

const whole = {
  u8: [0, 0xff],
  u16: [0, 0xffff],
  u32: [0, 0xffffffff],
  s8: [-0x80, 0x7f],
  s16: [-0x8000, 0x7fff],
  s32: [-0x80000000, 0x7fffffff],
}

// Where a value belongs is worked out only when something is wrong with it: the first time round
// `where` is null.
const again = {}
const inside = (where, name) => (where === null ? null : where ? `${where}.${name}` : name)
const nth = (where, i) => (where === null ? null : `${where}[${i}]`)

/** A value as an error message shows it. */
function shown(value) {
  if (typeof value === 'string') return `"${value.length > 40 ? `${value.slice(0, 40)}...` : value}"`
  if (Array.isArray(value)) return 'a list'
  if (typeof value === 'function') return 'a function'
  if (value && typeof value === 'object') return `{ ${Object.keys(value).slice(0, 6).join(', ')} }`
  return String(value)
}
const wrong = (where, wanted, value) => {
  if (where === null) throw again
  throw new TypeError(value === undefined ? `${where} is missing: ${wanted} belongs there` : `${where} is ${shown(value)}, not ${wanted}`)
}
const notThere = (where, key, fields) => {
  if (where === null) throw again
  throw new TypeError(`${where} has "${key}", which means nothing there: it can have ${Object.keys(fields).join(', ')}`)
}
const isObject = value => value !== null && typeof value === 'object'
const isPlain = value => isObject(value) && [Object.prototype, null].includes(Object.getPrototypeOf(value))
const some = names => (names.length > 12 ? `${names.slice(0, 12).join(', ')}...` : names.join(', '))

// Types that take more than their own fields: `'minecraft:diamond'` is one diamond, and a place in
// the world is in some block. (Those of `loose` may have fields that mean nothing for them.)
const itself = value => value
const alsoTakes = { ItemStack: value => (typeof value === 'string' ? { id: value } : value) }
const loose = new Set(['BlockPos', 'Location', 'Vec3'])

// A dimension can be given by its id, with `minecraft:` left out or not. (server.js says which there are.)
const vanilla = { 'minecraft:overworld': 'overworld', 'minecraft:the_nether': 'nether', 'minecraft:the_end': 'the-end' }
export const known = { dimensions: () => [] }
const byId = {
  Dimension: name => {
    const id = name.includes(':') ? name : `minecraft:${name}`
    return vanilla[id] ?? known.dimensions().find(d => d.id === id)?.dimension
  },
}
/** The id of a dimension: `minecraft:the_nether`. */
export function dimensionId(of) {
  const { tag, val } = convert('Dimension', of, 'dimensionId: dimension')
  const own = Object.keys(vanilla).find(id => vanilla[id] === tag)
  return own ?? known.dimensions().find(d => d.dimension.val === val)?.id ?? 'minecraft:overworld'
}
const floor = value => (typeof value === 'number' ? Math.floor(value) : value)

const kinds = {
  record(name, of) {
    const fields = Object.entries(of).map(([field, [type, left]]) => {
      const to = converter(type)
      return { field, left, to: name === 'BlockPos' && type === 's32' ? (value, where) => to(floor(value), where) : to }
    })
    const [first, strict] = [alsoTakes[name] ?? itself, !loose.has(name)]
    return (given, where) => {
      const value = first(given)
      if (!isObject(value) || Array.isArray(value)) wrong(where, `an object with ${some(Object.keys(of))}`, value)
      const out = {}
      for (const { field, left, to } of fields) {
        let own = value[field]
        if (own === undefined && left !== undefined) own = left?.sameAs ? value[left.sameAs] : left
        out[field] = to(own, where === null ? null : inside(where, field))
      }
      if (strict) for (const key in value) if (!(key in out) && value[key] !== undefined) notThere(where, key, of)
      return out
    }
  },
  variant(name, cases) {
    const all = new Map(Object.entries(cases).map(([tag, type]) => [tag, type === null ? null : converter(type)]))
    const wanted = `one of ${some(Object.keys(cases))}${byId[name] ? ' or the id of a dimension there is' : ''}`
    return (given, where) => {
      const value = typeof given === 'string' && !all.has(given) ? (byId[name]?.(given) ?? given) : given
      let [tag, val] = [value, undefined]
      if (isObject(value)) {
        ;({ tag, val } = value)
        if (tag === undefined) {
          const [key, ...more] = Object.keys(value)
          if (key === undefined || more.length) wrong(where, wanted, value)
          ;[tag, val] = [key.replace(/[A-Z]/g, c => `-${c.toLowerCase()}`), value[key]]
        }
      }
      const to = all.get(tag)
      if (to === undefined) wrong(where, wanted, value)
      return to === null ? { tag } : { tag, val: to(val, inside(where, tag)) }
    }
  },
  enum(name, cases) {
    return (value, where) => {
      if (!cases.includes(value)) wrong(where, `one of ${cases.join(', ')}`, value)
      return value
    }
  },
  flags(name, flags) {
    return (value, where) => {
      const set = Array.isArray(value) ? Object.fromEntries(value.map(flag => [flag, true])) : value
      if (!isObject(set)) wrong(where, `a list of ${flags.join(', ')}`, value)
      for (const key in set) if (!flags.includes(key)) wrong(where, `one of ${flags.join(', ')}`, key)
      return Object.fromEntries(flags.map(flag => [flag, Boolean(set[flag])]))
    }
  },
}

// Arrays of numbers that can only hold what the list takes: they go over as they are.
const arrays = { u16: Uint16Array, s16: Int16Array, u32: Uint32Array, s32: Int32Array, u64: BigUint64Array, s64: BigInt64Array }

const lists = {
  list([, of]) {
    const to = converter(of)
    const fits = Object.hasOwn(arrays, of) ? arrays[of] : null
    // Pairs of a name and something can be an object or a map.
    const pairs = of[0] === 'tuple' && of.length === 3
    return (value, where) => {
      if (fits && value instanceof fits) return value
      if (pairs && !Array.isArray(value)) value = value instanceof Map ? [...value] : isPlain(value) ? Object.entries(value) : value
      if (ArrayBuffer.isView(value) || value instanceof Set) value = [...value]
      if (!Array.isArray(value)) wrong(where, 'a list', value)
      return value.map((item, i) => to(item, nth(where, i)))
    }
  },
  option([, of]) {
    const to = converter(of)
    return (value, where) => (value === undefined || value === null ? undefined : to(value, where))
  },
  tuple([, ...of]) {
    const all = of.map(converter)
    return (value, where) => {
      if (!Array.isArray(value) || value.length !== all.length) wrong(where, `a list of ${all.length}`, value)
      return all.map((to, i) => to(value[i], nth(where, i)))
    }
  },
  result([, ok, err]) {
    const to = { ok: ok && converter(ok), err: err && converter(err) }
    return (value, where) => {
      if (!isObject(value) || !Object.hasOwn(to, value.tag)) wrong(where, `{ tag: 'ok', val } or { tag: 'err', val }`, value)
      return { tag: value.tag, val: to[value.tag]?.(value.val, inside(where, 'val')) }
    }
  },
}

const float = (value, where) => {
  if (typeof value === 'bigint') return Number(value)
  if (typeof value !== 'number' || Number.isNaN(value)) wrong(where, 'a number', value)
  return value
}
const long = fits => (value, where) => {
  if (typeof value === 'number' && Number.isInteger(value)) value = BigInt(value)
  if (typeof value !== 'bigint' || fits(64, value) !== value) wrong(where, 'a whole number', value)
  return value
}
const simple = {
  ...Object.fromEntries(
    Object.entries(whole).map(([type, [least, most]]) => [
      type,
      (value, where) => {
        if (typeof value !== 'number') {
          // A player or an entity stands for its number.
          if (type === 's32' && isObject(value) && typeof value.id === 'number') value = value.id
          if (typeof value === 'bigint') value = Number(value)
        }
        if (!Number.isInteger(value) || value < least || value > most) wrong(where, `a whole number from ${least} to ${most}`, value)
        return value
      },
    ]),
  ),
  f32: float,
  f64: float,
  u64: long(BigInt.asUintN),
  s64: long(BigInt.asIntN),
  bool(value, where) {
    if (typeof value !== 'boolean') wrong(where, 'true or false', value)
    return value
  },
  string(value, where) {
    if (typeof value === 'string') return value
    if (['number', 'bigint', 'boolean'].includes(typeof value)) return String(value)
    // Files of JSON are read as what they hold.
    if (isPlain(value) || Array.isArray(value)) return JSON.stringify(value)
    return wrong(where, 'a text', value)
  },
  char(value, where) {
    if (typeof value !== 'string' || [...value].length !== 1) wrong(where, 'one character', value)
    return value
  },
  bytes(value, where) {
    if (value instanceof Uint8Array) return value
    if (value instanceof ArrayBuffer) return new Uint8Array(value)
    if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
    if (typeof value === 'string') return utf8(value)
    if (Array.isArray(value) && value.every(byte => Number.isInteger(byte))) return Uint8Array.from(value)
    if (isPlain(value) || Array.isArray(value)) return utf8(JSON.stringify(value))
    return wrong(where, 'a file, as bytes or text', value)
  },
}

const made = new Map()
/** What makes a value into one of this type of `flint:tables`: `(value, where) => value`. */
function converter(type) {
  if (Array.isArray(type)) return lists[type[0]](type)
  if (Object.hasOwn(simple, type)) return simple[type]
  if (!made.has(type)) {
    if (!Object.hasOwn(types, type)) throw new Error(`the API has a type "${type}" that is not known here`)
    // (Types can hold themselves.)
    let to
    made.set(type, (value, where) => to(value, where))
    const [kind, of] = types[type]
    to = kinds[kind](type, of)
    made.set(type, to)
  }
  return made.get(type)
}

/**
 * @param type what the server takes, as `flint:tables` has it
 * @param value what the plugin gave
 * @param {string} where what the plugin would call it: `showForm: form.title`
 */
export const convert = (type, value, where) => converter(type)(value, where)

// What stands for "nothing" at the end of a call.
const nothing = type => (type[0] === 'list' ? [] : type === 'bool' ? false : undefined)

/** Makes all values of a call into what the call is said to take. */
export function converterOfAll(name, params) {
  const all = params.map(([param, type]) => ({ param, to: converter(type), left: nothing(type) }))
  const names = params.map(p => p[0]).join(', ')
  return values => {
    if (values.length > all.length) throw new TypeError(`${name} takes ${all.length} values (${names}), not ${values.length}`)
    return all.map(({ param, to, left }, i) => {
      const value = values[i] === undefined ? left : values[i]
      try {
        return to(value, null)
      } catch (error) {
        if (error !== again) throw error
        return to(value, `${name}: ${param}`)
      }
    })
  }
}
