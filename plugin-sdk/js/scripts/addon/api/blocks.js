// Blocks, and what they look like.
import { server } from '../../../sdk/server.js'
import { capital, cell, distance, full, list, own, plus, short, valid, validates } from './core.js'
import { blockId, blockOf, itemOf } from './ids.js'
import { Container, ItemStack, flintsItem } from './items.js'
import { dimensionAt } from './world.js'

export class BlockType {
  constructor(id) {
    this.id = id
  }
  get localizationKey() {
    return `tile.${short(this.id)}.name`
  }
}

const tagsOf = (name, java) => [...Object.keys(own.blocks.get(name)?.components ?? {}).filter(key => key.startsWith('tag:')).map(key => key.slice(4)), ...list(own.blocks.get(name)?.components?.['minecraft:tags']), ...server.tags('block').filter(tag => server.hasTag('block', java.replace(/\[.*/, ''), tag)).map(short)]
// What Bedrock calls some of Java's tags.
const same = { stone: 'base_stone_overworld', wood: 'logs', log: 'logs', plant: 'flowers', dirt: 'dirt', sand: 'sand', grass: 'dirt', metal: 'beacon_base_blocks', is_pickaxe_item_destructible: 'mineable/pickaxe', is_axe_item_destructible: 'mineable/axe', is_shovel_item_destructible: 'mineable/shovel', is_hoe_item_destructible: 'mineable/hoe', crop: 'crops', iron_tier_destructible: 'needs_iron_tool', stone_tier_destructible: 'needs_stone_tool', diamond_tier_destructible: 'needs_diamond_tool' }
function hasTag(name, java, tag) {
  const theirs = own.blocks.get(name)?.components
  if (theirs) return `tag:${tag}` in theirs || list(theirs['minecraft:tags']).includes(tag)
  const word = short(tag)
  return [word, same[word]].some(one => one && server.hasTag('block', java.replace(/\[.*/, ''), `minecraft:${one}`))
}

export class BlockPermutation {
  constructor(name, states) {
    this.name = name
    this.states = states
  }
  static resolve(name, states) {
    const id = full(name)
    // (What is left out is as it usually is, and what there is not is wrong.)
    const java = blockOf(id, states)
    if (java === undefined) throw new Error(`Invalid block identifier '${name}'.`)
    const usual = blockId(java)
    const all = { ...usual.states }
    for (const [state, value] of Object.entries(states ?? {})) if (state in all) all[state] = value
    return new BlockPermutation(usual.name, all)
  }
  static of(java) {
    const { name, states } = blockId(java)
    return new BlockPermutation(name, states)
  }
  /** The block as Flint says it. */
  get java() {
    return (this.said ??= blockOf(this.name, this.states))
  }
  get type() {
    return new BlockType(this.name)
  }
  get localizationKey() {
    return this.type.localizationKey
  }
  getAllStates() {
    return { ...this.states }
  }
  getState(name) {
    return this.states[name] ?? this.states[full(name)]
  }
  withState(name, value) {
    const state = name in this.states ? name : full(name)
    if (!(state in this.states)) throw new Error(`Failed to resolve block state '${name}' for '${this.name}'.`)
    return new BlockPermutation(this.name, { ...this.states, [state]: value })
  }
  matches(name, states = {}) {
    return this.name === full(name) && Object.entries(states).every(([state, value]) => this.getState(state) === value)
  }
  getTags() {
    return tagsOf(this.name, this.java)
  }
  hasTag(tag) {
    return hasTag(this.name, this.java, tag)
  }
  getItemStack(amount = 1) {
    return itemOf(this.name) && this.name !== 'minecraft:air' ? new ItemStack(this.name, amount) : undefined
  }
  canContainLiquid() {
    return /waterlogged=/.test(this.java)
  }
  canBeDestroyedByLiquidSpread() {
    return server.getBlockInfo(this.java)?.solid === false
  }
  isLiquidBlocking() {
    return !this.canBeDestroyedByLiquidSpread()
  }
  liquidSpreadCausesSpawn() {
    return false
  }
}

const sides = { above: [0, 1, 0], below: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], east: [1, 0, 0], west: [-1, 0, 0] }

const named = new Map()
const keyOf = ({ dimension, x, y, z }) => `${typeof dimension === 'string' ? dimension : dimension.val} ${x} ${y} ${z}`

export class Block {
  constructor(at) {
    this.at = at
  }
  get x() {
    return this.at.x
  }
  get y() {
    return this.at.y
  }
  get z() {
    return this.at.z
  }
  get location() {
    return { x: this.x, y: this.y, z: this.z }
  }
  get dimension() {
    return dimensionAt(this.at.dimension)
  }
  get isThere() {
    return server.isLoaded(this.at)
  }
  /** The block as Flint says it. */
  get java() {
    return server.getBlock(this.at)
  }
  get permutation() {
    return BlockPermutation.of(this.java)
  }

  // ----- what it is told of later: `onNamedTick` of a component of its own (see parts.js) -----
  scheduleNamedTick(name, ticks) {
    const all = named.get(keyOf(this.at)) ?? new Map()
    named.set(keyOf(this.at), all.set({}, { name, ticks }))
    const [key] = [...all].at(-1)
    own.system.runTimeout(() => {
      if (!all.delete(key)) return
      if (!all.size) named.delete(keyOf(this.at))
      own.uses.named?.(this, name)
    }, ticks)
  }
  getAllScheduledNamedTicks() {
    return [...(named.get(keyOf(this.at))?.values() ?? [])].map(({ name, ticks }) => ({ name, tickDelay: ticks }))
  }
  getScheduledNamedTickCount() {
    return named.get(keyOf(this.at))?.size ?? 0
  }
  hasScheduledNamedTick(name) {
    return this.getAllScheduledNamedTicks().some(one => one.name === name)
  }
  removeScheduledNamedTicks(name) {
    const all = named.get(keyOf(this.at))
    for (const [key, one] of all ?? []) if (one.name === name) all.delete(key)
  }
  get typeId() {
    return blockId(this.java).name
  }
  get type() {
    return new BlockType(this.typeId)
  }
  get localizationKey() {
    return this.type.localizationKey
  }
  get isAir() {
    return /^minecraft:(cave_|void_)?air$/.test(this.java)
  }
  get isLiquid() {
    return /^minecraft:(water|lava)\b/.test(this.java)
  }
  get isSolid() {
    return server.getBlockInfo(this.java)?.solid ?? false
  }
  get isWaterlogged() {
    return !this.isLiquid && server.getFluid(this.at) !== undefined
  }
  setWaterlogged(is) {
    if (/waterlogged=/.test(this.java)) server.setBlockProperty(this.at, 'waterlogged', String(is))
  }
  setPermutation(permutation) {
    server.setBlock(this.at, permutation.java)
  }
  setType(type) {
    this.setPermutation(BlockPermutation.resolve(typeof type === 'string' ? type : type.id))
  }
  /** Bedrock's scripts of version 1 could also be refused. */
  trySetPermutation(permutation) {
    this.setPermutation(permutation)
    return true
  }
  offset(by) {
    return dimensionAt(this.at.dimension).getBlock(plus(this.location, by))
  }
  center() {
    return { x: this.x + 0.5, y: this.y + 0.5, z: this.z + 0.5 }
  }
  bottomCenter() {
    return { x: this.x + 0.5, y: this.y, z: this.z + 0.5 }
  }
  matches(name, states) {
    return this.permutation.matches(name, states)
  }
  getTags() {
    return this.permutation.getTags()
  }
  hasTag(tag) {
    return this.permutation.hasTag(tag)
  }
  getItemStack(amount) {
    return this.permutation.getItemStack(amount)
  }
  getRedstonePower() {
    return server.redstonePower(this.at)
  }
  getLightLevel() {
    return server.light(this.at)?.now ?? 0
  }
  getSkyLightLevel() {
    return server.light(this.at)?.sky ?? 0
  }
  getParts() {
    const all = server.wholeBlock(this.at)
    return all.length > 1 ? all.map(at => new Block(at)) : undefined
  }
  canPlace() {
    return server.getBlockInfo(this.java)?.replaceable ?? false
  }
  canContainLiquid() {
    return this.permutation.canContainLiquid()
  }
  canBeDestroyedByLiquidSpread() {
    return this.permutation.canBeDestroyedByLiquidSpread()
  }
  isLiquidBlocking() {
    return this.permutation.isLiquidBlocking()
  }
  liquidCanFlowFromDirection() {
    return !this.isLiquidBlocking()
  }
  getComponent(name) {
    const make = components[full(name)]
    if (make) return make(this)
    const params = own.blocks.get(this.typeId)?.components?.[name]
    return params && { typeId: name, isValid: valid(), block: this, customComponentParameters: { params } }
  }
  hasComponent(name) {
    return this.getComponent(name) !== undefined
  }
  getComponents() {
    return Object.keys(components).flatMap(name => this.getComponent(name) ?? [])
  }
}
for (const [name, [x, y, z]] of Object.entries(sides)) {
  Block.prototype[name] = function (steps = 1) {
    return this.offset({ x: x * steps, y: y * steps, z: z * steps })
  }
}

const signLines = (at, side) => {
  const data = server.blockData(at) ?? ''
  const found = new RegExp(`${side}_text:\\{.*?messages:\\[(.*?)\\]`).exec(data)?.[1]
  return found ? [...found.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map(([, line]) => line) : []
}

const components = {
  'minecraft:inventory': block => {
    if (!server.container(block.at)) return undefined
    const all = () => server.container(block.at)
    const store = { size: all().length, all, get: slot => all()?.[slot], set: (slot, item) => server.setContainerSlot(block.at, slot, item) }
    return { typeId: 'minecraft:inventory', isValid: valid(), block, container: new Container(store) }
  },
  'minecraft:sign': block => {
    if (!/_sign\b/.test(block.java)) return undefined
    const side = of => (of === 'Back' ? 'back' : 'front')
    return {
      typeId: 'minecraft:sign', isValid: valid(), block, isWaxed: /is_waxed:1b/.test(server.blockData(block.at) ?? ''),
      getText: of => signLines(block.at, side(of)).join('\n').trimEnd(),
      getRawText: of => ({ rawtext: [{ text: signLines(block.at, side(of)).join('\n').trimEnd() }] }),
      setText(text, of) {
        const lines = String(typeof text === 'object' ? (text.text ?? text.rawtext?.map(one => one.text).join('') ?? '') : text).split('\n')
        const four = [0, 1, 2, 3].map(i => JSON.stringify(lines[i] ?? ''))
        server.mergeBlockData(block.at, `{${side(of)}_text:{messages:[${four}]}}`)
      },
      setWaxed: is => server.mergeBlockData(block.at, `{is_waxed:${is ? 1 : 0}b}`),
      getTextDyeColor(of) {
        const colour = new RegExp(`${side(of)}_text:\\{[^}]*?\\bcolor:"?(\\w+)`).exec(server.blockData(block.at) ?? '')?.[1]
        return colour === 'black' ? undefined : colour && (colour === 'light_gray' ? 'Silver' : colour.split('_').map(capital).join(''))
      },
      setTextDyeColor(colour, of) {
        const java = !colour ? 'black' : colour === 'Silver' ? 'light_gray' : colour.replace(/(?!^)[A-Z]/g, letter => `_${letter}`).toLowerCase()
        server.mergeBlockData(block.at, `{${side(of)}_text:{color:"${java}"}}`)
      },
    }
  },
  'minecraft:record_player': block => {
    if (!/jukebox\b/.test(block.java)) return undefined
    return {
      typeId: 'minecraft:record_player', isValid: valid(), block,
      getRecord: () => (server.container(block.at)?.[0] ? new Container({ size: 1, all: () => server.container(block.at) }).getItem(0) : undefined),
      setRecord: item => server.setContainerSlot(block.at, 0, item === undefined ? undefined : flintsItem(typeof item === 'string' ? new ItemStack(item) : item)),
      ejectRecord() {
        const item = server.container(block.at)?.[0]
        server.setContainerSlot(block.at, 0, undefined)
        if (item) server.dropItem(item, { ...block.at, x: block.x + 0.5, y: block.y + 1.1, z: block.z + 0.5, yaw: 0, pitch: 0 })
      },
      isPlaying: () => Boolean(server.container(block.at)?.[0]),
      playRecord() {},
      pauseRecord() {},
    }
  },
  'minecraft:fluid_container': block => {
    const level = /cauldron\[level=(\d)/.exec(block.java)?.[1] ?? (/lava_cauldron/.test(block.java) ? 3 : 0)
    if (!/cauldron\b/.test(block.java)) return undefined
    return {
      typeId: 'minecraft:fluid_container', isValid: valid(), block,
      get fillLevel() {
        return Number(level) * 2
      },
      set fillLevel(to) {
        const now = Math.round(to / 2)
        server.setBlock(block.at, now > 0 ? `minecraft:water_cauldron[level=${Math.min(3, now)}]` : 'minecraft:cauldron')
      },
      getFluidType: () => (/water/.test(block.java) ? 'Water' : /lava/.test(block.java) ? 'Lava' : /snow/.test(block.java) ? 'PowderSnow' : 'Water'),
      setFluidType: type => server.setBlock(block.at, type === 'Lava' ? 'minecraft:lava_cauldron' : `minecraft:${type === 'PowderSnow' ? 'powder_snow' : 'water'}_cauldron[level=3]`),
    }
  },
}
components['minecraft:fluidContainer'] = components['minecraft:fluid_container']

const byDistance = (all, from) => [...all].map(one => [distance(one, from), one]).sort(([a], [b]) => a - b).map(([, one]) => one)
/** What all volumes can say of the places in them. */
class Volume {
  getClosest(count, from) {
    return byDistance(this.getBlockLocationIterator(), from).slice(0, count)
  }
  getFarthest(count, from) {
    return byDistance(this.getBlockLocationIterator(), from).reverse().slice(0, count)
  }
  getSpan() {
    const [a, b] = [this.getMin(), this.getMax()]
    return { x: b.x - a.x + 1, y: b.y - a.y + 1, z: b.z - a.z + 1 }
  }
}

/** All places from one corner to the other. */
export class BlockVolume extends Volume {
  constructor(from, to) {
    super()
    this.from = { x: from.x, y: from.y, z: from.z }
    this.to = { x: to.x, y: to.y, z: to.z }
  }
  getMin() {
    return { x: Math.min(this.from.x, this.to.x), y: Math.min(this.from.y, this.to.y), z: Math.min(this.from.z, this.to.z) }
  }
  getMax() {
    return { x: Math.max(this.from.x, this.to.x), y: Math.max(this.from.y, this.to.y), z: Math.max(this.from.z, this.to.z) }
  }
  /** How far apart they are along each axis: 0 if they share something of it, 1 if they touch. */
  gaps(other) {
    const [a, b, c, d] = [this.getMin(), this.getMax(), other.getMin(), other.getMax()]
    return ['x', 'y', 'z'].map(axis => Math.max(0, c[axis] - b[axis], a[axis] - d[axis]))
  }
  doesVolumeTouchFaces(other) {
    return this.gaps(other).sort().join() === '0,0,1'
  }
  doesLocationTouchFaces(at) {
    return this.doesVolumeTouchFaces(new BlockVolume(at, at))
  }
  intersects(other) {
    if (this.gaps(other).some(gap => gap > 0)) return 0
    return this.isInside(other.getMin()) && this.isInside(other.getMax()) ? 1 : 2
  }
  getCapacity() {
    const { x, y, z } = this.getSpan()
    return x * y * z
  }
  isInside({ x, y, z }) {
    const [a, b] = [this.getMin(), this.getMax()]
    return x >= a.x && x <= b.x && y >= a.y && y <= b.y && z >= a.z && z <= b.z
  }
  translate(by) {
    this.from = plus(this.from, by)
    this.to = plus(this.to, by)
  }
  *getBlockLocationIterator() {
    const [a, b] = [this.getMin(), this.getMax()]
    for (let z = a.z; z <= b.z; z++) for (let y = a.y; y <= b.y; y++) for (let x = a.x; x <= b.x; x++) yield { x, y, z }
  }
}
export class ListBlockVolume extends Volume {
  constructor(all) {
    super()
    this.all = [...all]
  }
  add(all) {
    this.all.push(...all)
  }
  remove(all) {
    const gone = new Set([...all].map(({ x, y, z }) => `${x} ${y} ${z}`))
    this.all = this.all.filter(({ x, y, z }) => !gone.has(`${x} ${y} ${z}`))
  }
  translate(by) {
    this.all = this.all.map(one => plus(one, by))
  }
  getCapacity() {
    return this.all.length
  }
  isInside(at) {
    return this.all.some(one => one.x === at.x && one.y === at.y && one.z === at.z)
  }
  getMin() {
    return Object.fromEntries(['x', 'y', 'z'].map(axis => [axis, Math.min(...this.all.map(one => one[axis]))]))
  }
  getMax() {
    return Object.fromEntries(['x', 'y', 'z'].map(axis => [axis, Math.max(...this.all.map(one => one[axis]))]))
  }
  getBlockLocationIterator() {
    return this.all[Symbol.iterator]()
  }
}

/** Whether a block is what a filter (`{ includeTypes: ['stone'], excludeTags: ['wood'] }`) lets through. */
export function passes(permutation, { includeTypes, excludeTypes, includeTags, excludeTags, includePermutations, excludePermutations } = {}) {
  const [name, java] = [permutation.name, permutation.java]
  if (includeTypes && !includeTypes.some(type => full(type) === name)) return false
  if (excludeTypes?.some(type => full(type) === name)) return false
  if (includeTags && !includeTags.every(tag => hasTag(name, java, tag))) return false
  if (excludeTags?.some(tag => hasTag(name, java, tag))) return false
  if (includePermutations && !includePermutations.some(one => one.java === java)) return false
  return !excludePermutations?.some(one => one.java === java)
}

export const blockAt = (dimension, place) => new Block(cell(dimension, place))

validates(Block)
