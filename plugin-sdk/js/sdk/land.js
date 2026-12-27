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
    const kind = this.#kind(block)
    x = Math.floor(x)
    z = Math.floor(z)
    if (x >> 4 !== this.x || z >> 4 !== this.z) return
    const first = Math.max(Math.floor(Math.min(low, high)) - this.minY, 0)
    const last = Math.min(Math.floor(Math.max(low, high)) - this.minY, this.height - 1)
    if (!(first <= last)) return
    const [blocks, column] = [this.#blocks, (z & 15) * 16 + (x & 15)]
    for (let at = first * 256 + column, end = last * 256 + column; at <= end; at += 256) blocks[at] = kind
    if (kind && last >= this.#layers) this.#layers = last + 1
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

// The twelve directions from the middle of a cube to its edges, four of them twice.
const DIRECTIONS = Array.from({ length: 16 }, (_, h) => {
  const [one, other] = [h & 1 ? -1 : 1, h & 2 ? -1 : 1]
  if (h < 4) return [one, other, 0]
  if (h < 8) return [one, 0, other]
  return h === 12 || h === 14 ? [other, one, 0] : [0, one, other]
})
const ease = t => t * t * t * (t * (t * 6 - 15) + 10)

/** Numbers between -1 and 1 that change smoothly from place to place (Perlin's noise). */
export class Noise {
  #seeds
  // The cubes of the noise that were asked for last, sixteen for each octave: where their corners point. Land is asked for
  // block by block, and hundreds of them lie in the same cube.
  #cubes
  constructor(seed, octaves = 1) {
    const first = fold(seed)
    this.#seeds = Array.from({ length: Math.max(octaves, 1) }, (_, o) => mix((first + Math.imul(o, 0x9e3779b9)) | 0))
    this.#cubes = Array(this.#seeds.length * 16).fill(undefined)
  }
  // The x, y and z of what the corners point to: of the four below, or of all eight.
  #cube(octave, x, y, z, corners) {
    const at = octave * 16 + ((x + y * 2) & 3) + ((z + y) & 3) * 4
    const known = this.#cubes[at]
    if (known !== undefined && known.x === x && known.z === z && known.y === y && known.to.length >= corners * 3) return known.to
    const to = []
    for (let i = 0; i < corners; i++) to.push(...DIRECTIONS[hash(this.#seeds[octave], x + (i & 1), y + (i >> 2), z + ((i >> 1) & 1)) & 15])
    this.#cubes[at] = { x, y, z, to }
    return to
  }
  at(x, z) {
    const octaves = this.#seeds.length
    let sum = 0, most = 0, weight = 1, fine = 1
    for (let octave = 0; octave < octaves; octave++) {
      const px = x * fine, pz = z * fine
      const ix = Math.floor(px), iz = Math.floor(pz)
      const to = this.#cube(octave, ix, 0, iz, 4)
      const fx = px - ix, fz = pz - iz, gx = fx - 1, gz = fz - 1
      const u = ease(fx)
      let near = to[0] * fx + to[2] * fz, far = to[6] * fx + to[8] * gz
      near += (to[3] * gx + to[5] * fz - near) * u
      far += (to[9] * gx + to[11] * gz - far) * u
      sum += weight * (near + (far - near) * ease(fz))
      most += weight
      weight /= 2
      fine *= 2
    }
    return Math.min(Math.max(sum / most, -1), 1)
  }
  at3(x, y, z) {
    const octaves = this.#seeds.length
    let sum = 0, most = 0, weight = 1, fine = 1
    for (let octave = 0; octave < octaves; octave++) {
      const px = x * fine, py = y * fine, pz = z * fine
      const ix = Math.floor(px), iy = Math.floor(py), iz = Math.floor(pz)
      const fx = px - ix, fy = py - iy, fz = pz - iz, gx = fx - 1, gz = fz - 1
      const to = this.#cube(octave, ix, iy, iz, fy === 0 ? 4 : 8)
      const u = ease(fx), w = ease(fz)
      const floor = (c, y) => {
        let near = to[c] * fx + to[c + 1] * y + to[c + 2] * fz, far = to[c + 6] * fx + to[c + 7] * y + to[c + 8] * gz
        near += (to[c + 3] * gx + to[c + 4] * y + to[c + 5] * fz - near) * u
        far += (to[c + 9] * gx + to[c + 10] * y + to[c + 11] * gz - far) * u
        return near + (far - near) * w
      }
      let value = floor(0, fy)
      // (On a plane there is nothing above to go towards.)
      if (fy !== 0) value += (floor(12, fy - 1) - value) * ease(fy)
      sum += weight * value
      most += weight
      weight /= 2
      fine *= 2
    }
    return Math.min(Math.max(sum / most, -1), 1)
  }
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
