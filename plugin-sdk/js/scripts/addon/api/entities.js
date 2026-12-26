// Mobs, things and players: each is one object for as long as it is in the world.
import { server } from '../../../sdk/server.js'
import { blockAt, passes } from './blocks.js'
import { capital, dimensionOf, direction, distance, full, keeps, lacks, length, list, number, own, place, plus, sameDimension, shelf, short, textOf, times, towards, valid, validates } from './core.js'
import { runAs } from './commands.js'
import { familiesOf } from './families.js'
import { effectId, effectOf, entityId, entityOf } from './ids.js'
import { Container, ContainerSlot, effectOut, flintsItem, slotsOf, stackOf } from './items.js'
import { identityOf } from './scores.js'
import { tellSoon } from './signals.js'
import { componentsOf, trigger } from './triggers.js'
import { dimensionAt } from './world.js'

const known = new Map()
/** `Player` is made in players.js. */
export const kinds = {}

/** What scripts have for an entity or a player that Flint names. */
export function entityFrom(seen) {
  if (!seen) return undefined
  // (Players come without a kind in events of theirs.)
  const about = seen.kind ? seen : { ...seen, kind: 'minecraft:player' }
  let one = known.get(about.uuid)
  if (!one) {
    if (known.size >= 4096 && known.size % 1024 === 0) for (const [id, old] of known) if (!old.isThere) known.delete(id)
    one = new (about.kind === 'minecraft:player' ? kinds.Player : Entity)(about.uuid)
    known.set(about.uuid, one)
  }
  one.seen = about
  one.flint = about.id
  return one
}
export const entityById = id => (id === undefined ? undefined : entityFrom(server.getEntity(id)))
export const flintsOf = entity => {
  if (!(entity instanceof Entity)) throw new TypeError('an entity is wanted here')
  return entity.flint
}

const turned = degrees => ((((degrees + 180) % 360) + 360) % 360) - 180

export class Entity {
  constructor(id) {
    this.id = id
  }
  /** What Flint knows of it now, and of one that is gone what it was last. */
  get now() {
    const seen = server.getEntity(this.flint)
    if (seen?.uuid === this.id) this.seen = seen
    return this.seen
  }
  get isThere() {
    return server.getEntity(this.flint)?.uuid === this.id
  }
  get typeId() {
    return own.called.get(this.flint) ?? entityId(this.seen.kind)
  }
  get localizationKey() {
    return `entity.${short(this.typeId)}.name`
  }
  /** What the add-on's files say of a mob of its own. */
  get about() {
    return own.mobs.get(this.typeId)
  }
  get location() {
    const { x, y, z } = this.now.location
    return { x, y, z }
  }
  get dimension() {
    return dimensionAt(this.now.location.dimension)
  }
  get nameTag() {
    return this.now.name ?? ''
  }
  set nameTag(name) {
    server.setEntityName(this.flint, name ? String(name) : undefined)
  }
  get scoreboardIdentity() {
    return identityOf(this)
  }
  data() {
    return server.entityData(this.flint) ?? ''
  }
  /** Gives it something to carry. What does not fit comes back. */
  addItem(stack) {
    const container = this.getComponent('minecraft:inventory')?.container
    return container ? container.addItem(stack) : stack
  }

  // ----- how it is -----
  get isOnGround() {
    return server.onGround(this.flint)
  }
  get isFalling() {
    return !this.isOnGround && (server.velocity(this.flint)?.y ?? 0) < -0.1
  }
  get isInWater() {
    const { location } = this.now
    return server.getFluid({ dimension: location.dimension, x: Math.floor(location.x), y: Math.floor(location.y), z: Math.floor(location.z) })?.id === 'minecraft:water'
  }
  get isClimbing() {
    return /ladder|vine|scaffolding/.test(blockAt(this.now.location.dimension, this.location).java)
  }
  get isSleeping() {
    return /\bsleeping_pos\b/i.test(this.data())
  }
  get isSneaking() {
    return false
  }
  set isSneaking(is) {
    lacks('isSneaking of a mob')
  }
  get isSprinting() {
    return false
  }
  get isSwimming() {
    return false
  }

  // ----- where it is and goes -----
  getRotation() {
    const { yaw, pitch } = this.now.location
    return { x: pitch, y: turned(yaw) }
  }
  setRotation({ x, y }) {
    server.teleport(this.flint, { ...this.now.location, yaw: y, pitch: x })
  }
  getHeadLocation() {
    const { x, y, z } = server.eyeLocation(this.flint) ?? this.now.location
    return { x, y, z }
  }
  getViewDirection() {
    return direction(this.now.location)
  }
  lookAt(target) {
    this.setRotation(((turn) => ({ x: turn.pitch, y: turn.yaw }))(towards(this.getHeadLocation(), target)))
  }
  getAABB() {
    const [wide, high] = [server.attribute(this.flint, 'minecraft:scale') ?? 1, 0].map(scale => scale * 0.6)
    const eyes = this.getHeadLocation().y - this.location.y
    const half = Math.max(high, eyes / 0.85) / 2
    return { center: plus(this.location, { x: 0, y: half, z: 0 }), extent: { x: wide / 2, y: half, z: wide / 2 } }
  }
  teleport(to, { dimension, rotation, facingLocation, keepVelocity } = {}) {
    // (Version 1 also had `teleport(place, dimension, x, y)`.)
    const now = this.now.location
    const moves = keepVelocity && this.getVelocity()
    let turn = rotation ? { yaw: rotation.y, pitch: rotation.x } : now
    if (facingLocation) turn = towards(plus(to, { x: 0, y: this.getHeadLocation().y - now.y, z: 0 }), facingLocation)
    server.teleport(this.flint, place(dimension ? dimension.flint : now.dimension, to, turn))
    if (moves) server.setVelocity(this.flint, moves)
  }
  tryTeleport(to, options = {}) {
    if (options.checkForBlocks) {
      const dimension = options.dimension ? options.dimension.flint : this.now.location.dimension
      if ([0, 1].some(up => blockAt(dimension, plus(to, { x: 0, y: up, z: 0 })).isSolid)) return false
    }
    this.teleport(to, options)
    return true
  }
  getVelocity() {
    return server.velocity(this.flint) ?? { x: 0, y: 0, z: 0 }
  }
  clearVelocity() {
    server.setVelocity(this.flint, { x: 0, y: 0, z: 0 })
  }
  applyImpulse(by) {
    server.addVelocity(this.flint, { x: by.x, y: by.y, z: by.z })
  }
  applyKnockback(...given) {
    // (Version 1: a direction and how hard, version 2: both in one.)
    let [force, up] = given
    if (given.length > 2) {
      const size = Math.hypot(given[0], given[1]) || 1
      force = times({ x: given[0] / size, y: 0, z: given[1] / size }, given[2])
      up = given[3]
    }
    const now = this.getVelocity()
    server.setVelocity(this.flint, { x: now.x / 2 + number(force.x), y: number(up), z: now.z / 2 + number(force.z) })
  }

  // ----- what it sees and stands on -----
  getBlockFromViewDirection(options = {}) {
    const from = server.eyeLocation(this.flint)
    return from && blockInSight(from, direction(from), options)
  }
  getEntitiesFromViewDirection(options = {}) {
    const from = server.eyeLocation(this.flint)
    return from ? entitiesInSight(from, direction(from), options, this.flint) : []
  }
  getBlockStandingOn(options = {}) {
    return this.getAllBlocksStandingOn(options)[0]
  }
  getAllBlocksStandingOn(options = {}) {
    if (!this.isOnGround) return []
    const { location } = this.now
    const under = blockAt(location.dimension, { ...location, y: location.y - 0.01 })
    return !under.isAir && passes(under.permutation, options) ? [under] : []
  }

  // ----- harm and help -----
  applyDamage(amount, options = {}) {
    const by = options.damagingEntity
    const done = server.damage(this.flint, amount, by?.flint)
    if (done) {
      const source = { cause: options.cause ?? (by ? 'entityAttack' : options.damagingProjectile ? 'projectile' : 'none'), damagingEntity: by, damagingProjectile: options.damagingProjectile }
      tellSoon('entityHurt', () => ({ hurtEntity: this, damage: amount, damageSource: source }))
      if (!(this.now.health > 0)) tellSoon('entityDie', () => ({ deadEntity: this, damageSource: source }))
    }
    return done
  }
  kill() {
    if (!this.isThere) return false
    if (this.seen.maxHealth > 0) server.setHealth(this.flint, 0)
    else server.removeEntity(this.flint)
    tellSoon('entityDie', () => ({ deadEntity: this, damageSource: { cause: 'selfDestruct' } }))
    return true
  }
  remove() {
    const typeId = this.typeId
    if (server.removeEntity(this.flint)) tellSoon('entityRemove', () => ({ removedEntityId: this.id, typeId }))
  }
  setOnFire(seconds) {
    return server.setOnFire(this.flint, Math.round(seconds * 20))
  }
  extinguishFire() {
    const burns = server.fireTicks(this.flint) > 0
    if (burns) server.setOnFire(this.flint, 0)
    return burns
  }
  addEffect(type, duration, { amplifier = 0, showParticles = true } = {}) {
    const id = effectOf(typeof type === 'string' ? type : type.getName?.() ?? type.id)
    // (Once `duration` was `Infinity` or 20000000 for what lasts.)
    const lasts = duration >= 20000000 ? -1 : Math.max(1, Math.round(duration))
    server.addEffect(this.flint, { id, amplifier: Math.min(255, Math.max(0, Math.round(amplifier))), duration: lasts, particles: Boolean(showParticles) })
    return this.getEffect(id)
  }
  removeEffect(type) {
    return server.removeEffect(this.flint, effectOf(typeof type === 'string' ? type : type.getName?.() ?? type.id))
  }
  getEffect(type) {
    const id = effectId(effectOf(typeof type === 'string' ? type : type.getName?.() ?? type.id))
    return this.getEffects().find(effect => short(effect.typeId) === id)
  }
  getEffects() {
    return server.effects(this.flint).map(effectOut)
  }

  // ----- words on it -----
  getTags() {
    const written = /\bTags:\s*\[([^\]]*)\]/.exec(this.data())?.[1] ?? ''
    return [...written.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map(([, tag]) => tag.replace(/\\(.)/g, '$1'))
  }
  hasTag(tag) {
    return this.getTags().includes(tag)
  }
  addTag(tag) {
    if (this.hasTag(tag)) return false
    server.runQuietly(`tag ${this.id} add ${tag}`)
    return this.hasTag(tag)
  }
  removeTag(tag) {
    if (!this.hasTag(tag)) return false
    server.runQuietly(`tag ${this.id} remove ${tag}`)
    return true
  }

  // ----- what a mob of the add-on has besides -----
  properties() {
    return JSON.parse(server.getData({ entity: this.flint }, 'properties') ?? '{}')
  }
  getProperty(id) {
    const declared = this.about?.properties?.[id]
    return declared && (this.properties()[id] ?? usualOf(declared))
  }
  setProperty(id, value) {
    const declared = this.about?.properties?.[id]
    if (!declared) throw new Error(`${this.typeId} has no property ${id}`)
    if (!allowed(declared, value)) throw new RangeError(`${JSON.stringify(value)} is not what the property ${id} takes`)
    server.setData({ entity: this.flint }, 'properties', JSON.stringify({ ...this.properties(), [id]: value }))
  }
  resetProperty(id) {
    const usual = usualOf(this.about?.properties?.[id] ?? {})
    this.setProperty(id, usual)
    return usual
  }
  triggerEvent(name) {
    trigger(this, name)
  }
  playAnimation(name) {
    try {
      server.playAnimation(this.flint, String(name))
    } catch {
      lacks(`playAnimation('${name}') on ${this.typeId}`)
    }
  }

  getComponent(name) {
    const id = full(name)
    return components[id]?.(this) ?? plain(this, id)
  }
  hasComponent(name) {
    return this.getComponent(name) !== undefined
  }
  getComponents() {
    return Object.keys(components).flatMap(name => this.getComponent(name) ?? [])
  }

  runCommand(line) {
    return runAs(this, line)
  }
  async runCommandAsync(line) {
    return runAs(this, line)
  }
  matches(options) {
    return fits(this, options)
  }
  toString() {
    return `[object ${this.constructor.name}]`
  }
}

const usualOf = ({ type, range, values, default: usual }) => {
  if (['number', 'boolean'].includes(typeof usual)) return usual
  if (type === 'enum') return usual ?? values?.[0]
  if (type === 'bool') return usual === 'true'
  return Number.isFinite(Number(usual)) ? Number(usual) : (range?.[0] ?? 0)
}
const allowed = ({ type, range = [-Infinity, Infinity], values = [] }, value) => {
  if (type === 'bool') return typeof value === 'boolean'
  if (type === 'enum') return values.includes(value)
  return typeof value === 'number' && value >= range[0] && value <= range[1] && (type !== 'int' || Number.isInteger(value))
}

// (Flint keeps nothing on players for a plugin: theirs lies with what the plugin has.)
keeps(Entity, self => {
  if (self.seen.kind === 'minecraft:player') return shelf(`player ${self.id} `)
  const on = { entity: self.flint }
  return {
    get: name => server.getData(on, `script ${name}`),
    set: (name, text) => server.setData(on, `script ${name}`, text),
    keys: () => server.dataKeys(on).filter(key => key.startsWith('script ')).map(key => key.slice(7)),
  }
})

// ----- looking along a line -----

const far = 64
export function blockInSight(from, along, { maxDistance = far, includeLiquidBlocks = false, includePassableBlocks = true, ...filter } = {}) {
  const size = length(along) || 1
  const way = times(along, 1 / size)
  let [start, left] = [from, Math.min(maxDistance, 256)]
  for (let i = 0; i < 64 && left > 0; i++) {
    const hit = server.raycast({ yaw: 0, pitch: 0, ...start }, way, left, { blocks: true, fluids: includeLiquidBlocks }, undefined)
    if (!hit) return undefined
    const { pos, face } = hit.target.val
    const block = blockAt(pos.dimension, pos)
    if (passes(block.permutation, filter) && (includePassableBlocks || block.isSolid || (includeLiquidBlocks && block.isLiquid))) {
      return { block, face: capital(face), faceLocation: { x: hit.x - pos.x, y: hit.y - pos.y, z: hit.z - pos.z } }
    }
    // (On from behind it.)
    const more = hit.distance + 1
    start = { ...start, ...plus(start, times(way, more)) }
    left -= more
  }
  return undefined
}
export function entitiesInSight(from, along, { maxDistance = far, ignoreBlockCollision = false, ...filter } = {}, except) {
  const way = times(along, 1 / (length(along) || 1))
  let [start, left, ignore, gone] = [from, Math.min(maxDistance, 256), except, 0]
  const all = []
  while (all.length < 64 && left > 0) {
    const hit = server.raycast({ yaw: 0, pitch: 0, ...start }, way, left, { entities: true, blocks: !ignoreBlockCollision }, ignore)
    if (hit?.target.tag !== 'entity') break
    const entity = entityFrom(hit.target.val)
    if (entity.flint !== except && !all.some(one => one.entity === entity) && fits(entity, filter)) all.push({ entity, distance: gone + hit.distance })
    const more = hit.distance + 0.05
    ;[start, left, gone, ignore] = [{ ...start, ...plus(start, times(way, more)) }, left - more, gone + more, entity.flint]
  }
  return all
}

// ----- which ones -----

const compared = {
  equals: (a, b) => a === b, notEquals: (a, b) => a !== b, lessThan: (a, b) => a < b, lessThanOrEquals: (a, b) => a <= b,
  greaterThan: (a, b) => a > b, greaterThanOrEquals: (a, b) => a >= b,
}
const inRange = (value, least = -Infinity, most = Infinity) => value >= least && value <= most

/** Whether it is one that a script asked for: `{ type: 'cow', maxDistance: 5, location }`. */
export function fits(entity, options = {}) {
  const { type, excludeTypes, name, excludeNames, tags, excludeTags, families, excludeFamilies, gameMode, excludeGameModes, scoreOptions, propertyOptions, location, maxDistance, minDistance, volume } = options
  if (type && entity.typeId !== entityId(entityOf(type))) return false
  if (excludeTypes?.some(one => entity.typeId === entityId(entityOf(one)))) return false
  if (name !== undefined && entity.nameTag !== name && entity.name !== name) return false
  if (excludeNames?.some(one => entity.nameTag === one || entity.name === one)) return false
  if (families || excludeFamilies) {
    const all = familiesIn(entity)
    if (families && !families.every(one => all.includes(one))) return false
    if (excludeFamilies?.some(one => all.includes(one))) return false
  }
  if (location && (maxDistance !== undefined || minDistance !== undefined) && !inRange(distance(entity.location, location), minDistance, maxDistance)) return false
  if (location && volume) {
    const at = entity.location
    if (['x', 'y', 'z'].some(axis => !inRange(at[axis], Math.min(location[axis], location[axis] + volume[axis]), Math.max(location[axis], location[axis] + volume[axis]) + 1))) return false
  }
  if (tags || excludeTags) {
    const all = entity.getTags()
    if (tags && !tags.every(one => all.includes(one))) return false
    if (excludeTags?.some(one => all.includes(one))) return false
  }
  if (gameMode || excludeGameModes || options.minLevel !== undefined || options.maxLevel !== undefined) {
    if (!(entity instanceof kinds.Player)) return false
    const mode = entity.getGameMode().toLowerCase()
    if (gameMode && mode !== gameMode.toLowerCase()) return false
    if (excludeGameModes?.some(one => one.toLowerCase() === mode)) return false
    if (!inRange(entity.level, options.minLevel, options.maxLevel)) return false
  }
  const turn = ['minHorizontalRotation', 'maxHorizontalRotation', 'minVerticalRotation', 'maxVerticalRotation'].some(key => options[key] !== undefined) && entity.getRotation()
  if (turn && !(inRange(turn.y, options.minHorizontalRotation, options.maxHorizontalRotation) && inRange(turn.x, options.minVerticalRotation, options.maxVerticalRotation))) return false
  for (const { objective, minScore, maxScore, exclude = false } of scoreOptions ?? []) {
    const score = server.score(entity.name ?? entity.id, objective)
    if ((score !== undefined && inRange(score, minScore, maxScore)) === exclude) return false
  }
  for (const { propertyId, value, exclude = false } of propertyOptions ?? []) {
    const has = entity.getProperty(propertyId)
    const is = value === undefined ? has !== undefined : typeof value !== 'object' ? has === value : 'lowerBound' in value ? inRange(has, value.lowerBound, value.upperBound) : Object.entries(value).every(([how, to]) => compared[how]?.(has, to))
    if (is === exclude) return false
  }
  return true
}

/** Those of a dimension that a script asks for, the nearest first if it wants only some. */
export function entitiesIn(dimension, options = {}) {
  const { location, maxDistance, closest, farthest, volume } = options
  const reach = maxDistance ?? (volume && location && length(volume) + 2)
  // (`{ type: 'cow' }` alone is what most ask.)
  const kind = options.type && entityOf(options.type)
  const seen = location && reach !== undefined ? server.entitiesNear(place(dimension, location), reach) : server.entities(dimension)
  const all = seen.filter(one => !kind || one.kind === kind || entityId(one.kind) === entityId(kind)).map(entityFrom).filter(one => fits(one, options))
  if (!location && closest === undefined && farthest === undefined) return all
  const from = location ?? { x: 0, y: 0, z: 0 }
  if (closest === undefined && farthest === undefined) return all
  const near = all.map(one => [distance(one.location, from), one]).sort(([a], [b]) => a - b).map(([, one]) => one)
  return farthest !== undefined ? near.reverse().slice(0, farthest) : near.slice(0, closest)
}

function familiesIn(entity) {
  const theirs = entity.about && componentsOf(entity)['minecraft:type_family']?.family
  return theirs ? list(theirs) : familiesOf(short(entity.typeId))
}

// ----- components -----

const value = (entity, id, read, write) => ({
  typeId: id,
  isValid: valid(),
  entity,
  get value() {
    return read()
  },
  set value(to) {
    write?.(to)
  },
})
const attributeOf = (entity, id, name, usual) => ({
  typeId: id,
  isValid: valid(),
  entity,
  get currentValue() {
    return server.attribute(entity.flint, name) ?? usual ?? 0
  },
  get defaultValue() {
    return usual ?? this.currentValue
  },
  effectiveMin: 0,
  effectiveMax: 1024,
  setCurrentValue(to) {
    server.setAttribute(entity.flint, name, to)
    return true
  },
  resetToDefaultValue() {
    if (usual !== undefined) server.setAttribute(entity.flint, name, usual)
  },
  resetToMaxValue() {},
  resetToMinValue() {},
})

const slots = { head: 'head', chest: 'chest', legs: 'legs', feet: 'feet', mainhand: 'main-hand', offhand: 'off-hand' }
const ofPlayers = { head: 39, chest: 38, legs: 37, feet: 36, offhand: 40 }
const order = ['main-hand', 'off-hand', 'feet', 'legs', 'chest', 'head']
const slotOf = name => {
  const slot = String(name).toLowerCase()
  if (!(slot in slots)) throw new RangeError(`there is no slot ${name}`)
  return slot
}

/** What a mob or a player wears and holds, with Flint's stacks. */
const wears = entity => {
  const player = entity instanceof kinds.Player
  const at = slot => ofPlayers[slot] ?? server.heldSlot(entity.flint) ?? 0
  return {
    get: slot => (player ? server.inventory(entity.flint)[at(slot)] : server.equipment(entity.flint)[order.indexOf(slots[slot])]),
    set: (slot, item) => (player ? server.setSlot(entity.flint, at(slot), item) : server.setEquipment(entity.flint, slots[slot], item, undefined)),
  }
}

const has = (entity, text) => entity.data().includes(text)
const flag = test => (entity, id) => (test(entity) ? { typeId: id, isValid: valid(), entity } : undefined)
const mobOf = entity => (entity instanceof kinds.Player ? undefined : server.getMob(entity.flint))
const numberIn = (entity, name) => {
  const found = new RegExp(`(?:^|[{,\\s])${name}:\\s*(-?[\\d.]+)`).exec(entity.data())
  return found && Number(found[1])
}

const components = {
  'minecraft:health': entity => {
    const { maxHealth } = entity.now
    if (!(maxHealth > 0)) return undefined
    const set = to => {
      const now = Math.min(entity.now.maxHealth, to)
      server.setHealth(entity.flint, now)
      if (now <= 0) tellSoon('entityDie', () => ({ deadEntity: entity, damageSource: { cause: 'none' } }))
      return true
    }
    return {
      typeId: 'minecraft:health', isValid: valid(), entity,
      get currentValue() {
        return entity.now.health
      },
      get defaultValue() {
        return entity.now.maxHealth
      },
      get effectiveMax() {
        return entity.now.maxHealth
      },
      effectiveMin: 0,
      get value() {
        return entity.now.maxHealth
      },
      get current() {
        return entity.now.health
      },
      setCurrentValue: set,
      setCurrent: set,
      resetToMaxValue: () => void set(entity.now.maxHealth),
      resetToDefaultValue: () => void set(entity.now.maxHealth),
      resetToMinValue: () => void set(0),
    }
  },
  'minecraft:inventory': entity => {
    const make = container => ({ typeId: 'minecraft:inventory', isValid: valid(), entity, container, inventorySize: container.size, containerType: 'inventory', canBeSiphonedFrom: false, private: false, restrictToOwner: false, additionalSlotsPerStrength: 0 })
    if (entity instanceof kinds.Player) {
      return make(new Container(slotsOf(() => server.inventory(entity.flint), (slot, item) => server.setSlot(entity.flint, slot, item), 36)))
    }
    const size = entity.about?.components?.['minecraft:inventory']?.inventory_size ?? (entity.about?.components?.['minecraft:inventory'] ? 5 : 0)
    if (!size) return undefined
    // (A bag that only scripts reach into.)
    const bag = () => {
      const kept = JSON.parse(server.getData({ entity: entity.flint }, 'bag') ?? '[]')
      return Array.from({ length: size }, (_, slot) => kept[slot] ?? undefined)
    }
    return make(new Container(slotsOf(bag, (slot, item) => server.setData({ entity: entity.flint }, 'bag', JSON.stringify(bag().with(slot, item).map(one => one ?? null))), size)))
  },
  'minecraft:equippable': entity => {
    if (!(entity.now.maxHealth > 0)) return undefined
    const store = wears(entity)
    return {
      typeId: 'minecraft:equippable', isValid: valid(), entity,
      getEquipment: slot => stackOf(store.get(slotOf(slot))),
      setEquipment(slot, item) {
        store.set(slotOf(slot), flintsItem(item))
        return true
      },
      getEquipmentSlot: slot => new ContainerSlot(store, slotOf(slot)),
      get totalArmor() {
        return server.attribute(entity.flint, 'minecraft:armor') ?? 0
      },
      get totalToughness() {
        return server.attribute(entity.flint, 'minecraft:armor_toughness') ?? 0
      },
    }
  },
  'minecraft:item': entity => {
    if (entity.seen.kind !== 'minecraft:item') return undefined
    return {
      typeId: 'minecraft:item', isValid: valid(), entity,
      get itemStack() {
        return stackOf(entity.now.item)
      },
    }
  },
  'minecraft:projectile': entity => {
    if (!/arrow|snowball|egg$|pearl|trident|potion|fireball|wither_skull|charge|bottle|spit|bullet/.test(entity.seen.kind)) return undefined
    return {
      typeId: 'minecraft:projectile', isValid: valid(), entity,
      get owner() {
        return entity.thrower
      },
      // (Whoever sets it has made the thing: it is told whose it is.)
      set owner(who) {
        entity.thrower = who
      },
      airInertia: 0.99, gravity: 0.05, liquidInertia: 0.6, catchFireOnHurt: false, critParticlesOnProjectileHurt: false, destroyOnProjectileHurt: false, hitEntitySound: undefined, hitGroundSound: undefined, hitParticle: undefined, lightningStrikeOnHit: false,
      onFireTime: 0, shouldBounceOnHit: false, stopOnHit: false,
      shoot: velocity => server.setVelocity(entity.flint, { x: velocity.x, y: velocity.y, z: velocity.z }),
    }
  },
  'minecraft:onfire': entity => {
    const ticks = server.fireTicks(entity.flint)
    return ticks > 0 ? { typeId: 'minecraft:onfire', isValid: valid(), entity, onFireTicksRemaining: ticks } : undefined
  },
  'minecraft:breathable': entity => {
    if (!server.getBreath(entity.flint)) return undefined
    return {
      typeId: 'minecraft:breathable', isValid: valid(), entity, breathesAir: true, breathesWater: false, breathesLava: false, breathesSolids: false, generatesBubbles: true, inhaleTime: 0, suffocateTime: -20,
      get airSupply() {
        return server.getBreath(entity.flint).left
      },
      set airSupply(ticks) {
        server.setBreath(entity.flint, Math.max(0, Math.round(ticks)))
      },
      setAirSupply(ticks) {
        this.airSupply = ticks
      },
      get totalSupply() {
        return Math.round(server.getBreath(entity.flint).most / 20)
      },
      getBreatheBlocks: () => [],
      getNonBreatheBlocks: () => [],
    }
  },
  'minecraft:rideable': entity => {
    if (entity instanceof kinds.Player) return undefined
    const about = entity.about?.components?.['minecraft:rideable']
    if (entity.about && !about) return undefined
    return {
      typeId: 'minecraft:rideable', isValid: valid(), entity, seatCount: about?.seat_count ?? 1, controllingSeat: about?.controlling_seat ?? 0, interactText: about?.interact_text ?? '', crouchingSkipInteract: about?.crouching_skip_interact ?? true, passengerMaxWidth: 0,
      pullInEntities: false, riderCanInteract: false,
      getRiders: () => server.passengers(entity.flint).map(entityById).filter(Boolean),
      getSeats: () => list(about?.seats).map(({ position: [x, y, z] = [0, 0, 0] }) => ({ position: { x, y, z }, lockRiderRotation: 181, maxRiderCount: 1, minRiderCount: 0, seatRotation: 0 })),
      getFamilyTypes: () => list(about?.family_types),
      addRider(rider) {
        try {
          server.mount(flintsOf(rider), entity.flint)
          return true
        } catch {
          return false
        }
      },
      ejectRider: rider => void server.dismount(flintsOf(rider)),
      ejectRiders: () => server.passengers(entity.flint).forEach(rider => server.dismount(rider)),
    }
  },
  'minecraft:riding': entity => {
    const on = entityById(server.vehicle(entity.flint))
    return on && { typeId: 'minecraft:riding', isValid: valid(), entity, entityRidingOn: on }
  },
  'minecraft:type_family': entity => {
    const all = familiesIn(entity)
    return { typeId: 'minecraft:type_family', isValid: valid(), entity, getTypeFamilies: () => [...all], hasTypeFamily: one => all.includes(one) }
  },
  'minecraft:tameable': entity => {
    const mob = mobOf(entity)
    if (!mob || !(entity.about?.components?.['minecraft:tameable'] || /wolf|cat|parrot|horse|llama|donkey|mule|camel/.test(entity.seen.kind))) return undefined
    return {
      typeId: 'minecraft:tameable', isValid: valid(), entity, probability: 0.33, getTameItems: [],
      get isTamed() {
        return Boolean(mobOf(entity)?.tame)
      },
      get tamedToPlayerId() {
        return mobOf(entity)?.owner
      },
      get tamedToPlayer() {
        const owner = mobOf(entity)?.owner
        return owner && entityFrom(server.playerByUuid(owner))
      },
      tame(player) {
        server.setOwner(entity.flint, player.id)
        return true
      },
    }
  },
  'minecraft:is_tamed': flag(entity => mobOf(entity)?.tame),
  'minecraft:is_baby': flag(entity => mobOf(entity)?.baby),
  'minecraft:is_saddled': flag(entity => mobOf(entity)?.saddle),
  'minecraft:is_sheared': flag(entity => has(entity, 'Sheared:1b')),
  'minecraft:is_charged': flag(entity => has(entity, 'powered:1b')),
  'minecraft:is_ignited': flag(entity => has(entity, 'ignited:1b')),
  'minecraft:is_chested': flag(entity => has(entity, 'ChestedHorse:1b')),
  'minecraft:is_illager_captain': flag(entity => has(entity, 'PatrolLeader:1b')),
  'minecraft:ageable': entity => {
    const mob = mobOf(entity)
    if (!mob?.baby) return undefined
    return { typeId: 'minecraft:ageable', isValid: valid(), entity, duration: 1200, growUp: undefined, getDropItems: () => [], getFeedItems: () => [] }
  },
  'minecraft:leashable': entity => {
    const mob = mobOf(entity)
    if (!mob) return undefined
    const holder = () => {
      const lead = mobOf(entity)?.lead
      return lead?.tag === 'entity' ? entityById(lead.val) : undefined
    }
    return {
      typeId: 'minecraft:leashable', isValid: valid(), entity, softDistance: 4, hardDistance: 6, maxDistance: 12, canBeStolen: false,
      get isLeashed() {
        return Boolean(mobOf(entity)?.lead)
      },
      get leashHolder() {
        return holder()
      },
      get leashHolderEntityId() {
        return holder()?.id
      },
      leashTo: to => server.setLead(entity.flint, { entity: flintsOf(to) }),
      unleash: () => server.setLead(entity.flint, undefined),
    }
  },
  'minecraft:scale': (entity, id = 'minecraft:scale') => value(entity, id, () => server.attribute(entity.flint, 'minecraft:scale') ?? 1, to => server.setAttribute(entity.flint, 'minecraft:scale', to)),
  'minecraft:movement': entity => (entity.now.maxHealth > 0 ? attributeOf(entity, 'minecraft:movement', 'minecraft:movement_speed', entity.about?.components?.['minecraft:movement']?.value) : undefined),
  'minecraft:underwater_movement': entity => (entity.now.maxHealth > 0 ? attributeOf(entity, 'minecraft:underwater_movement', 'minecraft:movement_speed') : undefined),
  'minecraft:lava_movement': entity => (entity.now.maxHealth > 0 ? attributeOf(entity, 'minecraft:lava_movement', 'minecraft:movement_speed') : undefined),
  'minecraft:color': entity => {
    const color = numberIn(entity, 'Color')
    return color === undefined || color === null ? undefined : value(entity, 'minecraft:color', () => numberIn(entity, 'Color') ?? 0, to => server.mergeEntityData(entity.flint, `{Color:${Math.trunc(to)}b}`))
  },
  'minecraft:variant': entity => kept(entity, 'minecraft:variant'),
  'minecraft:mark_variant': entity => kept(entity, 'minecraft:mark_variant'),
  'minecraft:skin_id': entity => kept(entity, 'minecraft:skin_id'),
  'minecraft:strength': entity => {
    const strength = numberIn(entity, 'Strength')
    return strength ? { ...value(entity, 'minecraft:strength', () => strength), max: 5 } : undefined
  },
}
/** A number that Bedrock's files give a mob: Java's mobs have others, so only for the add-on's own. */
const kept = (entity, id) => {
  const about = entity.about && componentsOf(entity)[id]
  if (!about) return undefined
  const on = { entity: entity.flint }
  return value(entity, id, () => Number(server.getData(on, id) ?? about.value ?? 0), to => server.setData(on, id, String(to)))
}
/** The names that a component has without `minecraft:is_`, and those that only say that there is one. */
const plain = (entity, id) => {
  const about = entity.about?.components?.[id]
  return about && { typeId: id, isValid: valid(), entity, ...(typeof about === 'object' && !Array.isArray(about) ? about : {}) }
}
/** Players have some that mobs have not. */
export const adds = (name, make) => void (components[name] = make)

export const dimensionNamed = id => {
  const found = dimensionOf(id)
  if (found === undefined) throw new Error(`there is no dimension ${id}`)
  return dimensionAt(found)
}
export const hereToo = (entity, dimension) => sameDimension(entity.now.location.dimension, dimension)
export const said = (entity, message) => textOf(message, entity)

validates(Entity)
