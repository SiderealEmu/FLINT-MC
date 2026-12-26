// The files that Bedrock's structure blocks save (`.mcstructure`): its tags, the lower byte of a number first. Only what names something
// of the add-on's own is looked at, and the rest stays as it is.
import { ownBlock, parts } from './api/ids.js'

/** How many bytes a tag of each kind takes; those that say it themselves have none here. */
const sizes = { 1: 1, 2: 2, 3: 4, 4: 8, 5: 4, 6: 8 }
const [STRING, LIST, COMPOUND] = [8, 9, 10]
const deepest = 64

class Tags {
  at = 0
  /** `[from, to, bytes]`: what is written in place of what. */
  told = []

  constructor(bytes) {
    this.bytes = bytes
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  }
  over(many) {
    this.at += many
    if (many < 0 || this.at > this.bytes.length) throw new Error('the file ends too early')
    return this.at - many
  }
  byte() {
    return this.view.getUint8(this.over(1))
  }
  int() {
    return this.view.getInt32(this.over(4), true)
  }
  text() {
    const long = this.view.getUint16(this.over(2), true)
    const from = this.over(long)
    return new TextDecoder().decode(this.bytes.subarray(from, this.at))
  }
  /** Goes past a tag; `see(name, value, inside)` may give another text for one, or for a compound of the list `inside`. */
  pass(kind, name, see, depth = 0) {
    if (depth > deepest) throw new Error('it is nested too deeply')
    if (sizes[kind]) return void this.over(sizes[kind])
    if (kind === STRING) {
      const from = this.at
      const other = see.text(name, this.text())
      if (other !== undefined) this.told.push([from, this.at, written(STRING, other)])
    } else if (kind === COMPOUND) {
      for (let next = this.byte(); next; next = this.byte()) this.pass(next, this.text(), see, depth + 1)
    } else if (kind === LIST) {
      const [of, many] = [this.byte(), this.int()]
      if (sizes[of]) return void this.over(sizes[of] * Math.max(0, many))
      for (let i = 0; i < many; i++) {
        const from = this.at
        if (of === COMPOUND && name === 'block_palette') {
          const other = see.block(this.compound())
          if (other) this.told.push([from, this.at, written(COMPOUND, other)])
        } else this.pass(of, name, see, depth + 1)
      }
    } else if (kind === 7 || kind === 11 || kind === 12) this.over(Math.max(0, this.int()) * { 7: 1, 11: 4, 12: 8 }[kind])
    else throw new Error(`there is no tag ${kind}`)
  }
  /** What a block of the palette is: `{ name, states }`, with numbers and texts in it. */
  compound(depth = 0) {
    const all = {}
    for (let next = this.byte(); next; next = this.byte()) {
      const name = this.text()
      if (next === 1) all[name] = this.view.getInt8(this.over(1))
      else if (next === 3) all[name] = this.int()
      else if (next === STRING) all[name] = this.text()
      else if (next === COMPOUND && depth < 4) all[name] = this.compound(depth + 1)
      else this.pass(next, name, { text() {}, block() {} }, depth + 1)
    }
    return all
  }
}

/** A text, or a compound of texts and compounds. */
function written(kind, value) {
  if (kind === STRING) {
    const text = new TextEncoder().encode(value)
    return [text.length & 255, text.length >> 8, ...text]
  }
  const each = ([name, one]) => {
    const of = typeof one === 'object' ? COMPOUND : STRING
    return [of, ...written(STRING, name), ...written(of, one)]
  }
  return [...Object.entries(value).flatMap(each), 0]
}

/**
 * A structure's file with the names in it changed: `text(name, value)` for every text in it, and `block({ name, states })` for each kind of
 * block, give what is written instead, or undefined.
 */
export function renamed(bytes, see) {
  const tags = new Tags(bytes)
  if (tags.byte() !== COMPOUND) throw new Error('it is no structure of Bedrock')
  tags.text()
  tags.pass(COMPOUND, '', see)
  if (!tags.told.length) return bytes
  const made = new Uint8Array(bytes.length + tags.told.reduce((sum, [from, to, by]) => sum + by.length - (to - from), 0))
  let [read, wrote] = [0, 0]
  const copy = part => {
    made.set(part, wrote)
    wrote += part.length
  }
  for (const [from, to, by] of tags.told) {
    copy(bytes.subarray(read, from))
    copy(by)
    read = to
  }
  copy(bytes.subarray(read))
  return made
}

const naming = new Set(['Name', 'identifier', 'EntityIdentifier'])

/**
 * A structure of an add-on with its own blocks, items, mobs, loot tables and pools called as Flint calls them (`table` says that of a
 * file, `pool` of a pool that a jigsaw block names).
 */
export const withOwn = (bytes, names, states, table, pool) =>
  renamed(bytes, {
    text(key, value) {
      const id = value.toLowerCase()
      if (key === 'target_pool') return pool(id)
      // (What a jigsaw block becomes: `cool:lamp`. States of a block of the add-on's own say nothing there, on Bedrock too.)
      if (key === 'final_state') return names.own.get(id.split('[')[0].trim())
      const flints = key === 'LootTable' ? table(id.endsWith('.json') ? id : `loot_tables/${id}.json`) : naming.has(key) ? (names.own.get(id) ?? names.mobs.get(id)) : undefined
      return flints === value ? undefined : flints
    },
    block({ name = '', states: given = {} }) {
      const flints = names.own.get(name.toLowerCase())
      if (!flints) return undefined
      const [id, has] = parts(ownBlock(flints, states.get(name.toLowerCase()), given))
      return { name: id, states: Object.fromEntries(Object.entries(has).map(([key, value]) => [`flint:${key}`, value])) }
    },
  })
