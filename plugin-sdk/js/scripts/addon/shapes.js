// Bedrock's geometry as the boxes of a Java block model, which plugins draw blocks with. Both are seen as they
// stand: x to the east, y up, z to the south, the front to the north, in sixteenths of a block.

const radians = degrees => (degrees * Math.PI) / 180
const near = (a, b) => Math.abs(a - b) < 1e-4
const round = value => Math.round(value * 1e4) / 1e4

// Turns are 3x3 tables, row by row.
const still = [1, 0, 0, 0, 1, 0, 0, 0, 1]
const times = (a, b) => still.map((_, i) => [0, 1, 2].reduce((sum, k) => sum + a[3 * Math.floor(i / 3) + k] * b[3 * k + (i % 3)], 0))
const turned = (m, [x, y, z]) => [0, 3, 6].map(row => m[row] * x + m[row + 1] * y + m[row + 2] * z)
const backwards = m => [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]
const plus = (a, b) => a.map((value, i) => value + b[i])
const minus = (a, b) => a.map((value, i) => value - b[i])

/** A turn round one axis (0 is x), as a right hand turns whose thumb points along it. */
export function turn(axis, degrees) {
  const [sin, cos] = [Math.sin(radians(degrees)), Math.cos(radians(degrees))]
  if (axis === 0) return [1, 0, 0, 0, cos, -sin, 0, sin, cos]
  if (axis === 1) return [cos, 0, sin, 0, 1, 0, -sin, 0, cos]
  return [cos, -sin, 0, sin, cos, 0, 0, 0, 1]
}
/** First round x, then y, then z. */
export const turns = ([x = 0, y = 0, z = 0]) => times(turn(2, z), times(turn(1, y), turn(0, x)))

/** All ways to put a box down on one of its sides. */
const quarters = []
for (const x of [0, 90, 180, 270])
  for (const y of [0, 90, 180, 270])
    for (const z of [0, 90]) {
      const m = turns([x, y, z]).map(Math.round)
      if (!quarters.some(known => known.every((value, i) => value === m[i]))) quarters.push(m)
    }

/** A turn as a quarter one and what is left round one axis, at most 45 degrees: `[quarter, axis, degrees, how wrong that is]`. */
function apart(m) {
  let best
  for (const quarter of quarters) {
    const rest = times(m, backwards(quarter))
    for (const axis of [0, 1, 2]) {
      const [a, b] = [(axis + 1) % 3, (axis + 2) % 3]
      const degrees = (Math.atan2(rest[3 * b + a] - rest[3 * a + b], rest[4 * a] + rest[4 * b]) * 180) / Math.PI
      if (Math.abs(degrees) > 45.001) continue
      const wrong = turn(axis, degrees).reduce((sum, value, i) => sum + Math.abs(value - rest[i]), 0)
      if (!best || wrong < best[3] - 1e-6) best = [quarter, axis, Math.min(45, Math.max(-45, round(degrees))), wrong]
    }
  }
  return best
}

// The corners of each side in the order Java draws them: 0 is the smaller end of the box, 1 the larger one. The picture's
// upper left corner lies on the first, then it goes down, to the right and up.
const corners = {
  up: [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
  down: [[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]],
  north: [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]],
  south: [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]],
  west: [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
  east: [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]],
}
const sides = Object.keys(corners)
const middle = corner => corner.map(value => value * 2 - 1)
const cornerOf = place => place.map(value => (value > 0 ? 1 : 0))
const sideAt = corner4 => sides.find(side => corners[side].every(corner => corner4.some(other => other.every((value, i) => value === corner[i]))))

/** What becomes of a side when its box is put down another way: which one it is then, and how far its picture is turned there. */
export function sideAfter(quarter, side, rotation = 0) {
  const moved = corners[side].map(corner => cornerOf(turned(quarter, middle(corner))))
  const now = sideAt(moved)
  const first = moved.findIndex(corner => corner.every((value, i) => value === corners[now][0][i]))
  return [now, ((first + rotation / 90) % 4) * 90]
}

/** The part of the picture each side of a box shows whose sides lie in it unfolded, in pixels. */
function unfolded([u, v], [w, h, d], mirrored) {
  const all = {
    east: [u, v + d, u + d, v + d + h],
    north: [u + d, v + d, u + d + w, v + d + h],
    west: [u + d + w, v + d, u + 2 * d + w, v + d + h],
    south: [u + 2 * d + w, v + d, u + 2 * (d + w), v + d + h],
    up: [u + d + w, v + d, u + d, v],
    down: [u + d + 2 * w, v, u + d + w, v + d],
  }
  if (!mirrored) return all
  const flipped = Object.fromEntries(Object.entries(all).map(([side, [a, b, c, e]]) => [side, [c, b, a, e]]))
  return { ...flipped, east: flipped.west, west: flipped.east }
}

function picturesOf(cube, size, mirrored) {
  if (Array.isArray(cube.uv)) return unfolded(cube.uv, size.map(Math.floor), cube.mirror ?? mirrored)
  const all = {}
  for (const side of sides) {
    const face = cube.uv?.[side]
    if (!face) continue
    const [u, v] = face.uv
    const [a, b] = side === 'east' || side === 'west' ? [2, 1] : side === 'up' || side === 'down' ? [0, 2] : [0, 1]
    const [w, h] = face.uv_size ?? [size[a], size[b]]
    // (Seen from above and below they lie the other way round in these files.)
    all[side] = side === 'up' || side === 'down' ? [u + w, v + h, u, v] : [u, v, u + w, v + h]
    all[side].instance = face.material_instance
    all[side].rotation = face.uv_rotation ?? 0
  }
  return all
}

/** In the old files a bone's boxes may be turned (`bind_pose_rotation`) and what hangs on it not: these get a bone of their own. */
function lying({ bind_pose_rotation: rotation, ...bone }) {
  if (!rotation?.some(Boolean) || !bone.cubes?.length) return [bone]
  const { cubes, ...rest } = bone
  return [rest, { name: `${bone.name}_lying`, parent: bone.name, pivot: bone.pivot, rotation, mirror: bone.mirror, inflate: bone.inflate, neverRender: bone.neverRender, cubes }]
}

/** All geometry in the files of an add-on, by its name (`geometry.table`). */
export const geometries = addon => shapesOf(addon.all(addon.resources, 'models').map(([, file]) => file), name => addon.game.shape(name))

/** The geometry in these files. `known`: what is not in them, for those that add to it. */
export function shapesOf(files, known = () => undefined) {
  const all = new Map()
  for (const file of files) {
    for (const one of file['minecraft:geometry'] ?? []) {
      const { identifier, ...about } = one.description ?? {}
      if (identifier) all.set(identifier, { ...one, description: about })
    }
    // As it was written before 1.12: `"geometry.table": { ... }`, or `"geometry.table:geometry.box"` for one that adds to another.
    for (const [name, one] of Object.entries(file)) {
      if (!name.startsWith('geometry.') || !one || typeof one !== 'object') continue
      const [own, like] = name.split(':')
      const { texturewidth, textureheight, visible_bounds_width, visible_bounds_height, visible_bounds_offset, bones = [] } = one
      const description = { texture_width: texturewidth, texture_height: textureheight, visible_bounds_width, visible_bounds_height, visible_bounds_offset }
      for (const about of Object.keys(description)) if (description[about] === undefined) delete description[about]
      all.set(own, { description, bones, like })
    }
  }
  for (const [name, one] of all) {
    const like = one.like && (all.get(one.like) ?? known(one.like))
    if (!like) continue
    const own = new Map(one.bones.map(bone => [bone.name, bone]))
    const bones = like.bones.map(bone => ({ ...bone, ...own.get(bone.name) }))
    all.set(name, { ...one, description: { ...like.description, ...one.description }, bones: [...bones, ...one.bones.filter(bone => !like.bones.some(other => other.name === bone.name))] })
  }
  for (const one of all.values()) {
    one.bones = (one.bones ?? []).flatMap(lying)
    // (How high the picture is taken to be, if the file does not say so, is told by the picture: 64 by 64 for a person, 64 by 32 for their armour.)
    if ('like' in one) one.description.texture_width ??= 64
  }
  return all
}

/** Whether a bone is drawn, by the `bone_visibility` of a block. */
function hiddenBones(bones, visible) {
  const hidden = new Set(Object.entries(visible).filter(([, is]) => is === false).map(([name]) => name))
  for (const bone of bones) if (hidden.has(bone.parent)) hidden.add(bone.name)
  return hidden
}

/**
 * The boxes of a geometry, as the `elements` of a Java block model.
 *
 * `picture(instance)`: the name of the picture for a side (`*`, `up`, or what the side asks for), undefined for none.
 * `placed`: the block's own `minecraft:transformation`, `{ rotation, scale, translation }`. `visible` its `bone_visibility`.
 * Also how many boxes are turned in a way that Java cannot show, and so stand a little straighter.
 */
export function elementsOf(geometry, picture, placed = {}, visible = {}) {
  const { texture_width: width = 16, texture_height: height = width } = geometry.description ?? {}
  const bones = new Map((geometry.bones ?? []).map(bone => [bone.name, bone]))
  const hidden = hiddenBones(bones.values(), visible)
  const [elements, uneven] = [[], []]
  // (In the files x is mirrored, and a block's middle is at 0.)
  const place = ([x = 0, y = 0, z = 0]) => [8 - x, y, 8 + z]
  const turnOf = ([x = 0, y = 0, z = 0]) => turns([-x, -y, z])
  const { rotation: whole = [0, 0, 0], scale = [1, 1, 1], translation = [0, 0, 0], rotation_pivot: pivot = [0, 0, 0], scale_pivot: scaled = [0, 0, 0] } = placed

  for (const bone of bones.values()) {
    if (hidden.has(bone.name)) continue
    for (const cube of bone.cubes ?? []) {
      const [ox, oy, oz] = cube.origin ?? [0, 0, 0]
      const size = cube.size ?? [0, 0, 0]
      const inflate = cube.inflate ?? bone.inflate ?? 0
      let from = [8 - ox - size[0], oy, 8 + oz]
      let to = plus(from, size)
      const faces = picturesOf(cube, size, bone.mirror)
      ;[from, to] = [from.map(value => value - inflate), to.map(value => value + inflate)]

      // Where a point of it comes to: `m * point + t`.
      let [m, t] = [still, [0, 0, 0]]
      const round90 = (by, about) => {
        t = plus(turned(by, t), minus(about, turned(by, about)))
        m = times(by, m)
      }
      if (cube.rotation?.some(Boolean)) round90(turnOf(cube.rotation), cube.pivot ? place(cube.pivot) : from.map((value, i) => (value + to[i]) / 2))
      for (let at = bone, steps = 0; at && steps < 64; at = bones.get(at.parent), steps++) if (at.rotation?.some(Boolean)) round90(turnOf(at.rotation), place(at.pivot ?? []))

      if (scale.some(value => value !== 1)) {
        // (Boxes grow along their own sides: it is right for those that stand straight.)
        const about = plus([8, 8, 8], scaled.map(value => value * 16))
        const grown = turned(backwards(m), scale).map(Math.abs)
        const centre = from.map((value, i) => (value + to[i]) / 2)
        const now = plus(turned(m, centre), t)
        const wanted = now.map((value, i) => about[i] + (value - about[i]) * scale[i])
        const half = to.map((value, i) => ((value - from[i]) / 2) * grown[i])
        ;[from, to] = [minus(centre, half), plus(centre, half)]
        t = plus(t, minus(wanted, now))
      }
      if (whole.some(Boolean)) round90(turns(whole).map(value => (near(value, Math.round(value)) ? Math.round(value) : value)), plus([8, 8, 8], pivot.map(value => value * 16)))
      t = plus(t, translation.map(value => value * 16))

      const [quarter, axis, degrees, wrong] = apart(m)
      if (wrong > 0.02) uneven.push(cube)
      // Put down by quarters around its middle, moved there, and then turned by the rest around the same.
      const centre = from.map((value, i) => (value + to[i]) / 2)
      const now = plus(turned(m, centre), t)
      const half = turned(quarter, to.map((value, i) => (value - from[i]) / 2)).map(Math.abs)
      const element = { from: minus(now, half).map(round), to: plus(now, half).map(round) }
      if (Math.abs(degrees) > 0.01) element.rotation = { axis: 'xyz'[axis], angle: degrees, origin: now.map(round) }
      element.faces = {}
      for (const [side, uv] of Object.entries(faces)) {
        const texture = picture(uv.instance ?? side)
        if (texture === undefined) continue
        const [name, rotation] = sideAfter(quarter, side, uv.rotation)
        const limited = [uv[0] / width, uv[1] / height, uv[2] / width, uv[3] / height].map(value => round(Math.min(1, Math.max(0, value)) * 16))
        element.faces[name] = { uv: limited, texture: `#${texture}`, ...(rotation && { rotation }) }
      }
      if (Object.keys(element.faces).length) elements.push(element)
    }
  }
  return { elements, uneven: uneven.length }
}

/** Two sheets across one another, as a flower has them (`minecraft:geometry.cross`). */
export const cross = texture =>
  [45, -45].map(angle => {
    const face = { uv: [0, 0, 16, 16], texture: `#${texture}` }
    return { from: [0.8, 0, 8], to: [15.2, 16, 8], rotation: { axis: 'y', angle, origin: [8, 8, 8] }, faces: { north: face, south: face } }
  })

/** Whether they cover all of the ground the block stands on. */
export function coversGround(elements) {
  const feet = elements.filter(({ from, rotation }) => !rotation && from[1] <= 0)
  const middles = Array.from({ length: 16 }, (_, i) => i + 0.5)
  return middles.every(x => middles.every(z => feet.some(({ from, to }) => from[0] <= x && x < to[0] && from[2] <= z && z < to[2])))
}

/** Why a block cannot be drawn with these boxes, or undefined: they are too large, or outside its own place. */
export function tooLarge(elements) {
  const [low, high] = [[99, 99, 99], [-99, -99, -99]]
  for (const { from, to, rotation } of elements) {
    for (let n = 0; n < 8; n++) {
      let corner = from.map((value, i) => ((n >> i) & 1 ? to[i] : value))
      if (rotation) corner = plus(turned(turn('xyz'.indexOf(rotation.axis), rotation.angle), minus(corner, rotation.origin)), rotation.origin)
      corner.forEach((value, i) => ([low[i], high[i]] = [Math.min(low[i], value), Math.max(high[i], value)]))
    }
  }
  const size = Math.max(...minus(high, low))
  if (size > 30) return `it is ${Math.round(size)} sixteenths of a block long, and 30 is the most`
  if (low.some((value, i) => value < [8, 0, 8][i] - 30) || high.some((value, i) => value > [8, 0, 8][i] + 30)) return 'it reaches too far out of its place'
  if (high.some(value => value < 1) || low.some(value => value > 15)) return 'it lies outside its own place'
  return undefined
}
