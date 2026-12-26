// Large buildings, cut into parts. The same as in the Rust SDK (src/building.rs).
import { Area } from './area.js'

// How wide, high and deep a part is at most: chunks and their sections are 16 wide, so no part cuts one in two.
const PART = 32

/** Where the parts of something begin, from where it does, and how long each is. */
function* pieces(from, long) {
  for (let start = from; start < from + long; ) {
    const end = Math.min((Math.floor(start / PART) + 1) * PART, from + long)
    yield [start - from, end - start]
    start = end
  }
}

/** Where each part of an area goes that is put down at `at`, its lowest corner in the area and its size there. */
function* cuts({ width, height, depth }, at, { turn = 'none', mirror = 'none' }) {
  const [wide, deep] = turn === 'right' || turn === 'left' ? [depth, width] : [width, depth]
  for (const [y, h] of pieces(at.y, height))
    for (const [z, d] of pieces(at.z, deep))
      for (const [x, w] of pieces(at.x, wide)) {
        // Back to how it lies in the area: turned first, then mirrored.
        let [fx, fz, fw, fd] = {
          none: [x, z, w, d],
          right: [z, depth - x - w, d, w],
          around: [width - x - w, depth - z - d, w, d],
          left: [width - z - d, x, d, w],
        }[turn]
        if (mirror === 'left-right') fz = depth - fz - fd
        if (mirror === 'front-back') fx = width - fx - fw
        yield [{ ...at, x: at.x + x, y: at.y + y, z: at.z + z }, [fx, y, fz], [fw, h, fd]]
      }
}

/**
 * A large building in parts to put down over several ticks, so that the game goes on smoothly:
 * `[{ at, what }, ..]`, for `server.placeBuilding(at, what, how)` with the same `how`, in this order. The
 * last ones hold what lives in it, which needs its walls.
 */
export function buildingParts(at, what, how = {}) {
  at = { dimension: at.dimension, x: Math.floor(at.x), y: Math.floor(at.y), z: Math.floor(at.z) }
  const [area, entities] = [Area.of(what.area), what.entities ?? []]
  const [blocks, living] = [[], []]
  for (const [to, from, size] of cuts(area, at, how)) {
    blocks.push({ at: to, what: { area: area.part(from, size), entities: [] } })
    if (from[1] > 0) continue
    // What lives above this piece of its floor. (What hangs over the edge is of the edge.)
    const lies = (v, k, whole) => {
      const cell = Math.min(Math.max(Math.floor(v), 0), whole - 1)
      return cell >= from[k] && cell < from[k] + size[k]
    }
    const here = entities.filter(e => lies(e.x, 0, area.width) && lies(e.z, 2, area.depth))
    if (!here.length) continue
    const moved = here.map(e => ({ ...e, x: e.x - from[0], z: e.z - from[2] }))
    living.push({ at: { ...to, y: at.y }, what: { area: new Area(size[0], 1, size[2]), entities: moved } })
  }
  return [...blocks, ...living]
}
