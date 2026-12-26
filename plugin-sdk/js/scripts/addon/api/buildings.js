// Structures: pieces of the world with a name, saved by scripts or that came with the add-on.
import * as host from 'flint:script/source'
import { server } from '../../../sdk/server.js'
import { BlockPermutation } from './blocks.js'
import { cell, flintsOf, full, javaDimension, lacks, own, validates } from './core.js'

const turns = { None: 'none', Rotate90: 'right', Rotate180: 'around', Rotate270: 'left' }
// (Bedrock names the axis along which it is turned round.)
const mirrors = { None: 'none', X: 'left-right', Z: 'front-back', XZ: 'none' }
const nameOf = id => `script/${id.toLowerCase().replace(/[^a-z0-9_./-]/g, '/')}`
const kept = 'structure '

/** What of an add-on's `structures` folder has this id: `mystructure:house`, `my:house`. */
const inPack = id => own.structuresInPacks.get(id.includes(':') ? id : `mystructure:${id}`)

function building(id) {
  const file = inPack(id)
  if (file) return server.readBuilding(own.structure(file))
  return server.templateBuilding(`${own.addon.names.id}:${nameOf(id)}`)
}
const isKept = id => server.storageGet(kept + id) !== undefined

export class Structure {
  constructor(id) {
    this.id = id
  }
  get isThere() {
    return isKept(this.id) || inPack(this.id) !== undefined
  }
  get all() {
    return (this.read ??= building(this.id))
  }
  get size() {
    const { width, height, depth } = this.all.area
    return { x: width, y: height, z: depth }
  }
  at({ x, y, z }) {
    const { width, depth } = this.all.area
    return x + z * width + y * width * depth
  }
  getBlockPermutation(at) {
    const java = this.all.area.palette[this.all.area.blocks[this.at(at)]]
    return java ? BlockPermutation.of(java) : undefined
  }
  getIsWaterlogged(at) {
    return /waterlogged=true/.test(this.getBlockPermutation(at)?.java ?? '')
  }
  setBlockPermutation(at, permutation) {
    const { area } = this.all
    const java = permutation?.java ?? ''
    let index = area.palette.indexOf(java)
    if (index < 0) index = area.palette.push(java) - 1
    const blocks = [...area.blocks]
    blocks[this.at(at)] = index
    area.blocks = blocks
  }
  saveAs(id) {
    save(id, this.all)
    return new Structure(id)
  }
  saveToWorld() {
    save(this.id, this.all)
  }
}

function save(id, what) {
  server.saveBuilding(nameOf(id), what)
  server.storageSet(kept + id, '1')
}
const idOf = one => (typeof one === 'string' ? one : one.id)

export const structures = {
  createEmpty(id, { x, y, z }) {
    const made = new Structure(id)
    made.read = { area: { width: x, height: y, depth: z, palette: [''], blocks: new Array(x * y * z).fill(0), data: [] }, entities: [], offset: [0, 0, 0], name: id, author: '', unknown: [] }
    save(id, made.read)
    return made
  },
  createFromWorld(id, dimension, from, to, { includeEntities = true, includeBlocks = true } = {}) {
    if (!includeBlocks) lacks('structures without blocks')
    const [low, high] = [Math.min, Math.max].map(pick => cell(dimension.flint, { x: pick(from.x, to.x), y: pick(from.y, to.y), z: pick(from.z, to.z) }))
    save(id, server.copyBuilding(low, high, includeEntities))
    return new Structure(id)
  },
  get: id => (isKept(id) || inPack(id) ? new Structure(id) : undefined),
  delete(one) {
    const id = idOf(one)
    if (!isKept(id)) return false
    server.storageDelete(kept + id)
    server.removeTemplate(nameOf(id))
    return true
  },
  getWorldStructureIds: () => server.storageKeys(kept).map(key => key.slice(kept.length)),
  getPackStructureIds: () => [...own.structuresInPacks.keys()],
  place(one, dimension, at, { rotation = 'None', mirror = 'None', includeEntities = true } = {}) {
    const what = one instanceof Structure ? one.all : building(idOf(one))
    server.placeBuilding(cell(dimension.flint, at), includeEntities ? what : { ...what, entities: [] }, { turn: turns[rotation] ?? 'none', mirror: mirrors[mirror] ?? 'none', updates: false })
  },
  /** Pieces from a pool, one after the other, from the jigsaw block of the first that has this name. */
  placeJigsaw: (pool, target, depth, dimension, at) => grown(dimension, at, `jigsaw ${flintsOf('template_pool', pool)} ${full(target)} ${depth}`),
  placeJigsawStructure: (id, dimension, at) => grown(dimension, at, `structure ${flintsOf('structure', id)}`),
}

function grown(dimension, at, what) {
  const { x, y, z } = cell(dimension.flint, at)
  server.runQuietly(`execute in ${javaDimension(dimension.flint)} run place ${what} ${x} ${y} ${z}`)
  // (How far it goes nobody says here: this is where it begins.)
  return { min: { x, y, z }, max: { x, y, z } }
}

validates(Structure)
