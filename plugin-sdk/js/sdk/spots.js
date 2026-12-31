// What a place in the world is asked: `player.location.distance(spawn)`, `pos.offset(0, 1, 0)`. (Who reads a plugin's code
// before there is a server wants the names of this, too: scripts/reads.js.)

const isPlace = at => typeof at === 'object' && at !== null && [at.x, at.y, at.z].every(n => typeof n === 'number')
/**
 * What places inherit from, by their types: `{ ...pos }` and JSON find none of it.
 *
 * @param asPlace What makes a place of `[1, 64, 3]` or of a player.
 * @param dimensionId The id of a dimension.
 */
export function spotsWith(asPlace, dimensionId) {
  const same = (a, b) => a === b || (a.tag !== undefined && a.tag === b.tag && a.val === b.val) || dimensionId(a) === dimensionId(b)
  /** A place like this one, somewhere else. */
  const moved = (place, x, y, z, more) => Object.setPrototypeOf({ ...place, x, y, z, ...more }, Object.getPrototypeOf(place))

  const both = {
    distance(to) {
      const at = asPlace(to)
      if (!isPlace(at)) throw new TypeError('distance: it takes a place, such as `player.location`, `{ x: 1, y: 64, z: 3 }` or `[1, 64, 3]`')
      if (at.dimension !== undefined && !same(this.dimension, at.dimension)) return Infinity
      return Math.hypot(this.x - at.x, this.y - at.y, this.z - at.z)
    },
    offset(x = 0, y = 0, z = 0) {
      const by = typeof x === 'object' ? asPlace(x) : { x, y, z }
      if (!isPlace(by)) throw new TypeError('offset: it takes three numbers, `offset(0, 1, 0)`')
      return moved(this, this.x + by.x, this.y + by.y, this.z + by.z)
    },
  }
  const sides = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], west: [-1, 0, 0], east: [1, 0, 0] }

  const calls = {
    Location: {
      ...both,
      direction() {
        const [yaw, pitch] = [(this.yaw * Math.PI) / 180, (this.pitch * Math.PI) / 180]
        return { x: -Math.sin(yaw) * Math.cos(pitch), y: -Math.sin(pitch), z: Math.cos(yaw) * Math.cos(pitch) }
      },
      facing(to) {
        const at = asPlace(to)
        if (!isPlace(at)) throw new TypeError('facing: it takes a place, such as `player.location`, `{ x: 1, y: 64, z: 3 }` or `[1, 64, 3]`')
        const [dx, dy, dz] = [at.x - this.x, at.y - this.y, at.z - this.z]
        return moved(this, this.x, this.y, this.z, { yaw: (Math.atan2(-dx, dz) * 180) / Math.PI, pitch: (Math.atan2(-dy, Math.hypot(dx, dz)) * 180) / Math.PI })
      },
      block() {
        const { dimension, x, y, z } = this
        return Object.setPrototypeOf({ dimension, x: Math.floor(x), y: Math.floor(y), z: Math.floor(z) }, spots.BlockPos)
      },
    },
    BlockPos: {
      ...both,
      next(side, blocks = 1) {
        if (!Object.hasOwn(sides, side)) throw new TypeError(`next: "${side}" is none of ${Object.keys(sides).join(', ')}`)
        const [x, y, z] = sides[side]
        return moved(this, this.x + x * blocks, this.y + y * blocks, this.z + z * blocks)
      },
      center() {
        const { dimension, x, y, z } = this
        return Object.setPrototypeOf({ dimension, x: x + 0.5, y: y + 0.5, z: z + 0.5, yaw: 0, pitch: 0 }, spots.Location)
      },
    },
  }
  const own = value => ({ value, writable: true, configurable: true })
  const spots = Object.fromEntries(
    Object.entries(calls).map(([of, all]) => [of, Object.create(Object.prototype, Object.fromEntries(Object.entries(all).map(([name, value]) => [name, own(value)])))]),
  )
  return spots
}
/** What others call them, for who reads a plugin's code. */
export const otherwise = {
  add: 'offset(0, 1, 0)', plus: 'offset(0, 1, 0)', subtract: 'offset(0, -1, 0)', translate: 'offset(0, 1, 0)', relative: 'offset(0, 1, 0)', above: "next('up')", below: "next('down')",
  up: "next('up')", down: "next('down')", north: "next('north')", south: "next('south')", east: "next('east')", west: "next('west')", distanceto: 'distance(there)', distancesquared: 'distance(there)',
  getblock: 'block()', toblock: 'block()', toblocklocation: 'block()', blockpos: 'block()', floor: 'block()', getdirection: 'direction()', lookat: 'facing(to)', tocenterlocation: 'center()', middle: 'center()',
}
