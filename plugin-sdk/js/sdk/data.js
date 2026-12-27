// Data as the game writes it (SNBT): `{NoAI:1b,Items:[{id:"minecraft:bread",count:3}]}`.

const word = /[^\s{}[\],:;"']+/y
const plain = /[^"'\\]+/y
const signs = { b: '\b', s: ' ', t: '\t', n: '\n', f: '\f', r: '\r' }

/**
 * What data of the game says, as values of JavaScript: a number is a number whatever its kind, `true` is 1. (A whole
 * number that is too large for one becomes a bigint.)
 */
export function snbt(text) {
  let at = 0
  const wrong = wanted => {
    throw new TypeError(`snbt: ${wanted} belongs at ${at}: ${text.slice(Math.max(0, at - 20), at)}>>>${text.slice(at, at + 20)}`)
  }
  const next = () => {
    while (at < text.length && text.charCodeAt(at) <= 32) at++
    return text[at]
  }
  const match = what => {
    what.lastIndex = at
    const [found] = what.exec(text) ?? []
    at += found?.length ?? 0
    return found
  }
  const quoted = () => {
    const quote = text[at++]
    for (let out = ''; ; ) {
      out += match(plain) ?? ''
      const char = text[at++]
      if (char === quote) return out
      if (char === undefined) wrong(`a ${quote}`)
      if (char !== '\\') out += char
      else {
        const sign = text[at++]
        const length = { x: 2, u: 4, U: 8 }[sign]
        if (length) out += String.fromCodePoint(parseInt(text.slice(at, (at += length)), 16) || 0xfffd)
        else out += signs[sign] ?? sign ?? ''
      }
    }
  }
  const name = () => (['"', "'"].includes(next()) ? quoted() : (match(word) ?? wrong('a name')))
  const members = (end, one) => {
    for (at++; next() !== end; ) {
      one()
      if (next() === ',') at++
      else if (text[at] !== end) wrong(`a , or ${end}`)
    }
    at++
  }
  const value = () => {
    const first = next()
    if (first === '{') {
      const out = {}
      members('}', () => {
        const key = name()
        if (next() !== ':') wrong('a :')
        at++
        // (`__proto__` is a name like any other.)
        Object.defineProperty(out, key, { value: value(), enumerable: true, configurable: true, writable: true })
      })
      return out
    }
    if (first === '[') {
      // `[I;1,2]`: numbers of one kind.
      if (/^\[\s*[BIL]\s*;/.test(text.slice(at, at + 8))) at = text.indexOf(';', at)
      const out = []
      members(']', () => out.push(value()))
      return out
    }
    if (first === '"' || first === "'") return quoted()
    const said = match(word) ?? wrong('a value')
    if (said === 'true' || said === 'false') return Number(said === 'true')
    const [, whole, part] = /^([-+]?\d+)(\.\d*)?(?:e[-+]?\d+)?[bslfd]?$/i.exec(said) ?? []
    if (whole === undefined) return /^[-+]?\.\d+(e[-+]?\d+)?[fd]?$/i.test(said) ? parseFloat(said) : said
    const number = parseFloat(said)
    return part === undefined && !Number.isSafeInteger(number) && /\d[lbs]?$/i.test(said) && !/e/i.test(said) ? BigInt(whole) : number
  }
  if (typeof text !== 'string') throw new TypeError('snbt takes a text, such as what server.entityData(...) says')
  const all = value()
  if (next() !== undefined) wrong('nothing more')
  return all
}

/** What a plugin keeps on an item: what stands under `custom_data` in its `components`, or an empty object. */
export function itemData(item) {
  const own = item?.components ? snbt(item.components)['minecraft:custom_data'] : undefined
  return own && typeof own === 'object' ? own : {}
}
