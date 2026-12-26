// Boxes of blocks that are read and put down all at once. The same as in the Rust SDK (src/area.rs).
import { server } from './server.js'

const bare = name => name.split('[')[0]
// 'stone' and 'minecraft:stone' are the same.
const full = name => (name === '' || name.includes(':') ? name : `minecraft:${name}`)

const placeIn = ({ width, height, depth }, x, y, z) => {
  const inside = x >= 0 && y >= 0 && z >= 0 && x < width && y < height && z < depth
  return inside ? x + (z + y * depth) * width : -1
}

/** Blocks to read from the world, to change and to put (back) into it, thousands at a time. */
export class Area {
  /** An area in which no block is said yet: put down like this it changes nothing. */
  constructor(width, height, depth) {
    Object.assign(this, { width, height, depth, palette: [''], blocks: new Uint16Array(width * height * depth), data: [] })
  }

  /** All the blocks from one corner to the other, with what is in the chests there. */
  static read(from, to) {
    return Object.assign(new Area(0, 0, 0), server.readBlocks(from, to))
  }

  /** The blocks of a building (`server.readBuilding(file).area`), to look at and to change. */
  static of({ width, height, depth, palette, blocks, data = [] }) {
    const as = { width, height, depth, palette: [...palette], blocks: Uint16Array.from(blocks), data: [...data] }
    return Object.assign(new Area(0, 0, 0), as)
  }

  /** A piece of it, by its corner with the smallest x, y and z and its size: `area.part([0, 0, 0], [16, 4, 16])`. */
  part([x, y, z], [width, height, depth]) {
    const part = Object.assign(new Area(width, height, depth), { palette: [...this.palette] })
    let to = 0
    for (let up = y; up < y + height; up++)
      for (let row = z; row < z + depth; row++, to += width) {
        const from = x + (row + up * this.depth) * this.width
        part.blocks.set(this.blocks.subarray(from, from + width), to)
      }
    for (const [at, snbt] of this.data) {
      const i = placeIn(part, (at % this.width) - x, Math.floor(at / (this.width * this.depth)) - y, (Math.floor(at / this.width) % this.depth) - z)
      if (i >= 0) part.data.push([i, snbt])
    }
    return part
  }

  /** The same once more, to change it and keep the first. */
  copy() {
    return Area.of(this)
  }

  /** The number a block has in it, for `fillWith`: looking up a name takes longer than putting down a number. */
  kind(block) {
    const known = this.palette.indexOf(full(block))
    return known >= 0 ? known : this.palette.push(full(block)) - 1
  }

  /** The block at a place; '' where none is said, and outside. */
  get(x, y, z) {
    return this.palette[this.blocks[placeIn(this, x, y, z)]] ?? ''
  }

  /** Puts a block at a place. '' leaves what the world has there. */
  set(x, y, z, block) {
    const i = placeIn(this, x, y, z)
    if (i < 0) return
    this.blocks[i] = this.kind(block)
    this.data = this.data.filter(([at]) => at !== i)
  }

  /** Says every block anew: `block(x, y, z, now)` gets the number of the one that is there and gives the new one's (`kind`). */
  fillWith(block) {
    const { width, height, depth, blocks } = this
    const changed = new Set()
    const holds = new Set(this.data.map(([at]) => at))
    let i = 0
    for (let y = 0; y < height; y++)
      for (let z = 0; z < depth; z++)
        for (let x = 0; x < width; x++, i++) {
          const now = blocks[i]
          const next = block(x, y, z, now)
          if (next === now) continue
          if (holds.has(i)) changed.add(i)
          blocks[i] = next
        }
    if (changed.size) this.data = this.data.filter(([at]) => !changed.has(at))
  }

  /** Makes one block of all. */
  fill(block) {
    const n = this.kind(block)
    this.data = this.data.filter(([at]) => this.blocks[at] === n)
    this.blocks.fill(n)
  }

  /** Puts another block in the place of some; `old` with properties means only those that are just so. How many there were. */
  replace(old, block) {
    const olds = this.palette.map(name => (old.includes('[') ? name : bare(name)) === full(old))
    if (!olds.includes(true)) return 0
    const n = this.kind(block)
    this.data = this.data.filter(([at]) => !olds[this.blocks[at]] || this.blocks[at] === n)
    // (A search of the engine's own takes a tenth of the time of steps in JavaScript.)
    let count = 0
    if (olds[n]) for (const b of this.blocks) if (b === n) count++
    olds.forEach((is, old) => {
      if (!is || old === n) return
      for (let i = this.blocks.indexOf(old); i >= 0; i = this.blocks.indexOf(old, i + 1)) {
        this.blocks[i] = n
        count++
      }
    })
    return count
  }

  /** How many there are of each block, by its name without its properties, the most first: `[['minecraft:stone', 512], ..]`. */
  count() {
    const each = new Array(this.palette.length).fill(0)
    for (const b of this.blocks) each[b]++
    const sums = new Map()
    this.palette.forEach((name, i) => name && each[i] && sums.set(bare(name), (sums.get(bare(name)) ?? 0) + each[i]))
    return [...sums].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
  }

  /** What a chest holds, a sign says and the like, as SNBT. */
  dataAt(x, y, z) {
    const i = placeIn(this, x, y, z)
    return this.data.find(([at]) => at === i)?.[1]
  }

  /** Says what is in the chest at a place: `{Items:[{Slot:0b,id:"minecraft:bread",count:3}]}`. */
  setData(x, y, z, data) {
    const i = placeIn(this, x, y, z)
    if (i >= 0) this.data = [...this.data.filter(([at]) => at !== i), [i, data]]
  }

  /**
   * Puts it into the world, its corner with the smallest x, y and z at `at`: `{ turn: 'right' }`,
   * `{ mirror: 'left-right' }`, `{ updates: true }`. How many blocks changed.
   */
  place(at, how = {}) {
    return server.setBlocks(at, this, how)
  }
}
