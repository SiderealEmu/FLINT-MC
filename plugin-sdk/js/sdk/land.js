// Land a plugin makes itself: a chunk to put blocks into, smooth random numbers for hills, and dice
// that fall the same way each time. (The Rust SDK has the same, in src/land.rs, and both make the
// same land of the same seed.)

const AIR = 'minecraft:air'

/** A chunk of a world whose land the plugin makes. Blocks go by their place in the world. */
export class LandChunk {
  #palette = [AIR]
  #places = new Map([[AIR, 0], ['air', 0]])
  #blocks
  #layers = 0
  #contents = []
  #biomes = []
  #dressed = false

  constructor(wanted) {
    Object.assign(this, wanted)
    this.#blocks = new Uint16Array(this.height * 256)
  }

  /** What Flint is told. */
  get made() {
    const [palette, contents, dressed] = [this.#palette, this.#contents, this.#dressed]
    return { palette, blocks: this.#blocks.subarray(0, this.#layers * 256), contents, biomes: Uint8Array.from(this.#biomes), dressed }
  }

  *columns() {
    const [x0, z0] = [this.x * 16, this.z * 16]
    for (let z = z0; z < z0 + 16; z++) for (let x = x0; x < x0 + 16; x++) yield [x, z]
  }
  dice(salt = 0) {
    return new Dice(this.seed, this.x, this.z, salt)
  }

  #kind(block) {
    let at = this.#places.get(block)
    if (at === undefined) {
      if (typeof block !== 'string') throw new TypeError(`a block is a text such as 'stone', not ${block}`)
      at = this.#palette.push(block) - 1
      this.#places.set(block, at)
    }
    return at
  }
  // The place of a block in the list, or -1: it is in another chunk.
  #place(x, y, z) {
    const layer = Math.floor(y) - this.minY
    if (x >> 4 !== this.x || z >> 4 !== this.z || !(layer >= 0 && layer < this.height)) return -1
    return layer * 256 + (z & 15) * 16 + (x & 15)
  }

  set(x, y, z, block) {
    const kind = this.#kind(block)
    const at = this.#place(x, y, z)
    if (at < 0) return
    this.#blocks[at] = kind
    if (kind) this.#layers = Math.max(this.#layers, (at >> 8) + 1)
  }
  fill(x, z, low, high, block) {
    this.fillBox([x, low, z], [x, high, z], block)
  }
  fillBox(from, to, block) {
    const kind = this.#kind(block)
    const span = (i, least, most) => [Math.max(Math.floor(Math.min(from[i], to[i])), least), Math.min(Math.floor(Math.max(from[i], to[i])), most)]
    const [cx, cz] = [this.x * 16, this.z * 16]
    const [[x0, x1], [y0, y1], [z0, z1]] = [span(0, cx, cx + 15), span(1, this.minY, this.minY + this.height - 1), span(2, cz, cz + 15)]
    if (x0 > x1 || y0 > y1 || z0 > z1) return
    for (let layer = y0 - this.minY; layer <= y1 - this.minY; layer++) {
      for (let z = z0 - cz; z <= z1 - cz; z++) {
        const row = layer * 256 + z * 16
        if (x0 === x1) this.#blocks[row + x0 - cx] = kind
        else this.#blocks.fill(kind, row + x0 - cx, row + x1 - cx + 1)
      }
    }
    if (kind) this.#layers = Math.max(this.#layers, y1 - this.minY + 1)
  }

  get(x, y, z) {
    const at = this.#place(x, y, z)
    return at < 0 ? undefined : this.#palette[this.#blocks[at]]
  }
  top(x, z) {
    const at = this.#place(x, this.minY, z)
    if (at < 0) return undefined
    for (let layer = this.#layers - 1; layer >= 0; layer--) if (this.#blocks[layer * 256 + at]) return this.minY + layer
    return undefined
  }
  contents(x, y, z, data) {
    const at = this.#place(x, y, z)
    if (at >= 0 && at < this.#layers * 256) this.#contents.push([at, typeof data === 'string' ? data : JSON.stringify(data)])
  }

  biome(x, z, biome) {
    if (this.#place(x, this.minY, z) < 0) return
    if (!this.#biomes.length) this.#biomes = Array(16).fill(0)
    for (let at = ((z & 15) >> 2) * 4 + ((x & 15) >> 2); at < this.#biomes.length; at += 16) this.#biomes[at] = biome
  }
  biomeAt(x, y, z, biome) {
    if (this.#place(x, y, z) < 0) return
    const floors = this.height / 4
    if (!this.#biomes.length) this.#biomes = Array(16).fill(0)
    if (this.#biomes.length === 16) this.#biomes = Array(floors).fill(this.#biomes).flat()
    this.#biomes[((Math.floor(y) - this.minY) >> 2) * 16 + ((z & 15) >> 2) * 4 + ((x & 15) >> 2)] = biome
  }
  dress() {
    this.#dressed = true
  }
}

/** Every bit of a number counts for all of what comes out. */
function mix(h) {
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b)
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35)
  return h ^ (h >>> 16)
}
const hash = (seed, x, y, z) => mix(seed ^ Math.imul(x, 0x8da6b343) ^ Math.imul(y, 0xd8163841) ^ Math.imul(z, 0xcb1ab31f))
function fold(seed) {
  const whole = BigInt.asUintN(64, BigInt(seed))
  return Number(whole & 0xffffffffn) ^ mix(Number(whole >> 32n))
}

/** Numbers between -1 and 1 that change smoothly from place to place (Perlin's noise). */
export class Noise {
  #seeds
  constructor(seed, octaves = 1) {
    const first = fold(seed)
    this.#seeds = Array.from({ length: Math.max(octaves, 1) }, (_, o) => mix((first + Math.imul(o, 0x9e3779b9)) | 0))
  }
  at(x, z) {
    return this.at3(x, 0, z)
  }
  at3(x, y, z) {
    let [sum, most, weight, fine] = [0, 0, 1, 1]
    for (const seed of this.#seeds) {
      sum += weight * perlin(seed, x * fine, y * fine, z * fine)
      most += weight
      weight /= 2
      fine *= 2
    }
    return Math.min(Math.max(sum / most, -1), 1)
  }
}

function corner(seed, ix, iy, iz, x, y, z) {
  // One of the twelve directions from the middle of a cube to its edges.
  const h = hash(seed, ix, iy, iz) & 15
  const u = h < 8 ? x : y
  const v = h < 4 ? y : h === 12 || h === 14 ? x : z
  return (h & 1 ? -u : u) + (h & 2 ? -v : v)
}
const ease = t => t * t * t * (t * (t * 6 - 15) + 10)
const mid = (a, b, t) => a + (b - a) * t
function perlin(seed, x, y, z) {
  const [ix, iy, iz] = [Math.floor(x), Math.floor(y), Math.floor(z)]
  const [fx, fy, fz] = [x - ix, y - iy, z - iz]
  const [u, w] = [ease(fx), ease(fz)]
  const floor = dy => {
    const at = (dx, dz) => corner(seed, ix + dx, iy + dy, iz + dz, fx - dx, fy - dy, fz - dz)
    return mid(mid(at(0, 0), at(1, 0), u), mid(at(0, 1), at(1, 1), u), w)
  }
  return fy === 0 ? floor(0) : mid(floor(0), floor(1), ease(fy))
}

/** Dice that fall the same way each time they are thrown in the same place of the same world. */
export class Dice {
  #state
  constructor(seed, x, z, salt = 0) {
    this.#state = hash(fold(seed), x, salt, z)
  }
  throw() {
    this.#state = (this.#state + 0x6d2b79f5) | 0
    let t = Math.imul(this.#state ^ (this.#state >>> 15), this.#state | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return (t ^ (t >>> 14)) >>> 0
  }
  below(n) {
    return Math.floor((this.throw() * n) / 0x100000000)
  }
  between(low, high) {
    return low + this.below(Math.max(high - low, 0) + 1)
  }
  chance(often) {
    return this.throw() < often * 0x100000000
  }
  pick(of) {
    return of[this.below(of.length)]
  }
}
