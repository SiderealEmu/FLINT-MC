// What `world.afterEvents` and `world.beforeEvents` tell of, out of Flint's own events. Flint is only asked for those
// that a script listens to.
import { server } from '../../../sdk/server.js'
import { BlockPermutation, blockAt } from './blocks.js'
import { capital, distance, full, lacks, own, plus, sameDimension, vector } from './core.js'
import { Entity, entityById, entityFrom } from './entities.js'
import { blockId, entityId, entityOf, itemId } from './ids.js'
import { effectOut, stackOf } from './items.js'
import { Player } from './players.js'
import { Signal, afterwards, soon } from './signals.js'
import { system } from './system.js'
import { dimensionAt, ruleId, ruleValue, world } from './world.js'

/** Who hears an event of Flint's: first those who may stop it, then those who are told of it. */
const before = {}
const heard = {}
const nameOf = event => event.replace(/[A-Z]/g, letter => `-${letter.toLowerCase()}`)
function hear(where, event, run) {
  const first = !before[event] && !heard[event]
  ;(where[event] ??= []).push(run)
  if (!first) return
  try {
    server.hear(nameOf(event), true)
  } catch {
    // (Some come because the plugin asked for something, such as `followBlocks`.)
  }
}
export const asks = (event, run) => hear(before, event, run)
export const hears = (event, run) => hear(heard, event, run)
export const isWanted = event => Boolean(before[event] ?? heard[event])

/** What Flint tells. `does`: what the add-on's items and blocks do of themselves, unless a script stops it. */
export function told(event, given, does) {
  let answer
  for (const run of before[event] ?? []) answer = run(...given) ?? answer
  if (answer === false || answer === 'cancel') return false
  const done = does?.(...given)
  for (const run of heard[event] ?? []) run(...given)
  return done ?? answer
}

// ----- signals -----

/** Makes a signal of `world.afterEvents`; `wire(tell)` is done once somebody listens. */
function after(name, wire, passes) {
  const signal = new Signal(name, () => wire(event => soon(() => {
    const made = typeof event === 'function' ? event() : event
    if (made) signal.tell(made)
  })))
  signal.passes = passes
  afterwards[name] = signal
}
function ahead(name, wire, passes) {
  const signal = new Signal(name, () => wire(event => {
    event.cancel ??= false
    return signal.tell(event)
  }))
  signal.passes = passes
  world.beforeEvents[name] = signal
}

const ofEntity = pick => (event, about) => {
  const { entities, entityTypes, entityFilter } = about
  const one = pick(event)
  if (entities && !entities.some(({ id }) => id === one?.id)) return false
  if (entityTypes && !entityTypes.some(type => full(type) === one?.typeId)) return false
  return !entityFilter || Boolean(one?.matches(entityFilter))
}
const ofBlock = pick => (event, { blockTypes, permutations, itemTypes, blockFilter, itemFilter } = {}) => {
  const { block, item } = pick(event)
  if ((blockTypes ?? blockFilter?.includeTypes) && !(blockTypes ?? blockFilter.includeTypes).some(type => full(type) === block.name)) return false
  if (permutations && !permutations.some(one => one.java === block.java)) return false
  const items = itemTypes ?? itemFilter?.includeTypes
  return !items || items.some(type => full(type) === item?.typeId)
}

const playerOf = player => entityFrom(player)
const heldBy = player => stackOf(player.heldItem)
const facing = () => {
  const click = server.clicked()
  return click ? { blockFace: capital(click.face), face: capital(click.face), faceLocation: vector(click.at) } : { blockFace: 'Up', face: 'Up', faceLocation: { x: 0.5, y: 0.5, z: 0.5 } }
}
const blockOf = pos => blockAt(pos.dimension, pos)
const main = hand => hand === 'main-hand'

// ----- coming and going -----

const arrived = new Set()
after('playerJoin', tell => hears('onJoin', player => server.carriedOver(player) || tell({ playerId: player.uuid, playerName: player.name })))
after('playerSpawn', tell => {
  hears('onReady', player => {
    if (server.carriedOver(player) || arrived.has(player.uuid)) return
    arrived.add(player.uuid)
    tell(() => ({ player: playerOf(player), initialSpawn: true }))
  })
  hears('onRespawn', player => tell(() => ({ player: entityFrom(server.getPlayer(player)), initialSpawn: false })))
  hears('onQuit', player => void arrived.delete(player.uuid))
})
after('playerLeave', tell => hears('onQuit', player => tell({ playerId: player.uuid, playerName: player.name })))
ahead('playerLeave', tell => asks('onQuit', player => void tell({ player: playerOf(player) })))
after('worldLoad', tell => tell({}))
after('worldInitialize', tell => tell({}))
ahead('worldInitialize', () => {})

// ----- chat -----

ahead('chatSend', tell => asks('onChat', (player, message) => {
  const event = tell({ sender: playerOf(player), message, targets: undefined, sendToTargets: false, setTargets() {}, getTargets: () => [] })
  if (event.cancel) return false
  return event.message !== message ? { rewrite: event.message } : undefined
}))
after('chatSend', tell => hears('onChat', (player, message) => tell({ sender: playerOf(player), message, targets: undefined, sendToTargets: false, getTargets: () => [] })))

// ----- blocks -----

const broken = event => ({ block: event.brokenBlockPermutation ?? event.block.permutation, item: event.itemStackBeforeBreak ?? event.itemStack })
ahead('playerBreakBlock', tell => asks('onBlockBreak', (player, pos) => (tell({ player: playerOf(player), block: blockOf(pos), dimension: dimensionAt(pos.dimension), itemStack: heldBy(player) }).cancel ? false : undefined)), ofBlock(broken))
after('playerBreakBlock', tell => hears('onBlockBreak', (player, pos, java) => {
  const itemStackBeforeBreak = heldBy(player)
  tell(() => {
    // (Somebody else may have stopped it.)
    if (blockId(server.getBlock(pos)).name === blockId(java).name) return undefined
    const now = server.getPlayer(player)
    return { player: playerOf(player), block: blockOf(pos), dimension: dimensionAt(pos.dimension), brokenBlockPermutation: BlockPermutation.of(java), itemStackBeforeBreak, itemStackAfterBreak: now && heldBy(now), itemStack: now && heldBy(now) }
  })
}), ofBlock(broken))
const placed = event => ({ block: event.permutationToPlace ?? event.block.permutation })
ahead('playerPlaceBlock', tell => asks('onBlockPlace', (player, pos, java, face) => {
  const permutation = BlockPermutation.of(java)
  return tell({ player: playerOf(player), block: blockOf(pos), dimension: dimensionAt(pos.dimension), permutationToPlace: permutation, permutationBeingPlaced: permutation, itemStack: heldBy(player), face: capital(face), faceLocation: facing().faceLocation }).cancel ? false : undefined
}), ofBlock(placed))
after('playerPlaceBlock', tell => hears('onBlockPlace', (player, pos, java) => tell(() => (blockId(server.getBlock(pos)).name === blockId(java).name ? { player: playerOf(player), block: blockOf(pos), dimension: dimensionAt(pos.dimension) } : undefined))), ofBlock(placed))

// Whoever holds the button down clicks again and again.
const clicks = new Map()
function isFirst(player, what) {
  const [now, last] = [system.currentTick, clicks.get(player.id)]
  clicks.set(player.id, { what, now })
  return !last || last.what !== what || now - last.now > 8
}
let first = [undefined, false]
/** (Asked before and after it, about the same click.) */
const firstOf = (player, pos) => {
  const key = `${player.id} ${pos.x} ${pos.y} ${pos.z} ${system.currentTick}`
  if (first[0] !== key) first = [key, isFirst(player, `${pos.x} ${pos.y} ${pos.z}`)]
  return first[1]
}
const clickOn = (player, item, pos) => ({ player: playerOf(player), source: playerOf(player), block: blockOf(pos), itemStack: stackOf(item), isFirstEvent: firstOf(player, pos), ...facing() })
ahead('playerInteractWithBlock', tell => asks('onInteract', (player, hand, item, pos) => (main(hand) && pos && tell(clickOn(player, item, pos)).cancel ? false : undefined)))
after('playerInteractWithBlock', tell => hears('onInteract', (player, hand, item, pos) => {
  if (main(hand) && pos) tell({ ...clickOn(player, item, pos), beforeItemStack: stackOf(item) })
}))
ahead('itemUseOn', tell => asks('onInteract', (player, hand, item, pos) => (main(hand) && pos && item && tell(clickOn(player, item, pos)).cancel ? false : undefined)))
for (const name of ['itemUseOn', 'itemStartUseOn', 'itemStopUseOn']) {
  after(name, tell => hears('onInteract', (player, hand, item, pos) => {
    if (main(hand) && pos && item) tell(clickOn(player, item, pos))
  }))
}
ahead('itemUse', tell => asks('onInteract', (player, hand, item, pos) => (main(hand) && !pos && item && tell({ source: playerOf(player), itemStack: stackOf(item) }).cancel ? false : undefined)))
after('itemUse', tell => hears('onInteract', (player, hand, item, pos) => {
  if (main(hand) && !pos && item) tell({ source: playerOf(player), itemStack: stackOf(item) })
}))
const meets = (player, entity) => ({ player: playerOf(player), target: entityFrom(entity), itemStack: heldBy(player) })
ahead('playerInteractWithEntity', tell => asks('onInteractEntity', (player, entity, hand) => (main(hand) && tell(meets(player, entity)).cancel ? false : undefined)))
after('playerInteractWithEntity', tell => hears('onInteractEntity', (player, entity, hand) => {
  if (main(hand)) tell({ ...meets(player, entity), beforeItemStack: heldBy(player) })
}))

const pressed = test => tell => hears('onInteract', (player, hand, item, pos) => {
  if (!main(hand) || !pos || !test.test(server.getBlock(pos))) return
  const was = server.getBlock(pos)
  tell(() => {
    const now = server.getBlock(pos)
    const isPowered = /powered=true/.test(now)
    return now !== was ? { block: blockOf(pos), dimension: dimensionAt(pos.dimension), player: playerOf(player), source: playerOf(player), isPowered } : undefined
  })
})
after('buttonPush', pressed(/_button\b/))
after('leverAction', pressed(/^minecraft:lever\b/))
const plate = (goesUp, name) => after(name, tell => {
  hears('onPlatePress', (pos, java, by) => goesUp || tell({ block: blockOf(pos), dimension: dimensionAt(pos.dimension), source: entityFrom(by), redstonePower: 15, previousRedstonePower: 0 }))
  if (goesUp) hears('onRedstone', (pos, java, power, was) => /_pressure_plate\b/.test(java) && power === 0 && tell({ block: blockOf(pos), dimension: dimensionAt(pos.dimension), redstonePower: 0, previousRedstonePower: was }))
})
plate(false, 'pressurePlatePush')
plate(true, 'pressurePlatePop')
after('pistonActivate', tell => hears('onPiston', (pos, direction, extending, blocks) => {
  const block = blockOf(pos)
  tell({ block, dimension: block.dimension, isExpanding: extending, piston: { block, isMoving: true, getAttachedBlocks: () => blocks.map(blockOf), getAttachedBlocksLocations: () => blocks.map(vector) } })
}))
const blast = (at, power, source) => {
  let blocks
  // (Which blocks it takes is not known before: those near it that can break.)
  const near = () => {
    const reach = Math.ceil(power * 1.3)
    const found = dimensionAt(at.dimension).places({ from: plus(at, { x: -reach, y: -reach, z: -reach }), to: plus(at, { x: reach, y: reach, z: reach }) }, { excludeTypes: ['air', 'bedrock', 'water', 'lava', 'obsidian', 'barrier'] })
    return found.filter(one => distance(plus(one, { x: 0.5, y: 0.5, z: 0.5 }), at) <= reach).map(one => blockAt(at.dimension, one))
  }
  const picks = {}
  return { dimension: dimensionAt(at.dimension), source: entityFrom(source), getImpactedBlocks: () => picks.all ?? (blocks ??= near()), setImpactedBlocks: all => void (picks.all = all), picks }
}
ahead('explosion', tell => asks('onExplode', (at, power, source) => {
  const { cancel, picks } = tell(blast(at, power, source))
  if (cancel) return 'cancel'
  if (!picks.all) return undefined
  // (Those that it is to take are taken one by one.)
  soon(() => {
    for (const block of picks.all) server.breakBlock(block.at, true)
  })
  return 'keep-blocks'
}))
after('explosion', tell => hears('onExplode', (at, power, source) => tell(blast(at, power, source))))
after('blockExplode', tell => hears('onExplode', (at, power, source) => {
  const { dimension, source: by, getImpactedBlocks } = blast(at, power, source)
  const all = getImpactedBlocks().map(block => [block, block.permutation])
  for (const [block, was] of all) tell(() => (block.isAir ? { block, dimension, explodedBlockPermutation: was, source: by } : undefined))
}))
after('entityHitBlock', tell => hears('onBlockHit', (player, pos, java, face) => tell({ damagingEntity: playerOf(player), hitBlock: blockOf(pos), hitBlockPermutation: BlockPermutation.of(java), blockFace: capital(face) })))
after('playerStartBreakingBlock', tell => hears('onBlockHit', (player, pos, java, face) => tell({ player: playerOf(player), block: blockOf(pos), blockFace: capital(face) })))
const opened = (name, event, isBlock) => after(name, tell => hears(event, (player, screen, pos, entity) => {
  const source = { entity: playerOf(player) }
  if (isBlock && pos) tell({ block: blockOf(pos), dimension: dimensionAt(pos.dimension), openSource: source, closeSource: source, player: source.entity })
  if (!isBlock && entity !== undefined) tell({ entity: entityById(entity), openSource: source, closeSource: source })
}))
opened('blockContainerOpened', 'onOpenContainer', true)
opened('blockContainerClosed', 'onCloseContainer', true)
opened('entityContainerOpened', 'onOpenContainer', false)
opened('entityContainerClosed', 'onCloseContainer', false)

// ----- harm -----

const kinds = {
  mob_attack: 'entityAttack', player_attack: 'entityAttack', mob_attack_no_aggro: 'entityAttack', spear: 'entityAttack', mace_smash: 'maceSmash', arrow: 'projectile', trident: 'projectile', thrown: 'projectile', mob_projectile: 'projectile', fireball: 'projectile',
  unattributed_fireball: 'projectile', wither_skull: 'projectile', wind_charge: 'projectile', fall: 'fall', in_fire: 'fire', on_fire: 'fireTick', lava: 'lava', drown: 'drowning', starve: 'starve', in_wall: 'suffocation', cramming: 'suffocation', out_of_world: 'void', outside_border: 'void',
  explosion: 'blockExplosion', player_explosion: 'entityExplosion', bad_respawn_point: 'blockExplosion', magic: 'magic', indirect_magic: 'magic', wither: 'wither', cactus: 'contact', sweet_berry_bush: 'contact', lightning_bolt: 'lightning', hot_floor: 'magma', campfire: 'campfire',
  freeze: 'freezing', falling_anvil: 'anvil', falling_block: 'fallingBlock', falling_stalactite: 'stalactite', stalagmite: 'stalagmite', thorns: 'thorns', sonic_boom: 'sonicBoom', fly_into_wall: 'flyIntoWall', fireworks: 'fireworks', generic_kill: 'selfDestruct', ender_pearl: 'fall',
}
const causeOf = java => {
  const cause = kinds[java.replace('minecraft:', '')] ?? 'none'
  // (Version 1 had `entityAttack` too: these names never changed.)
  return cause
}
const harms = new Map()
let flies
const sourceOf = (cause, attacker) => {
  const by = entityById(attacker)
  return { cause: causeOf(cause), damagingEntity: by, damagingProjectile: causeOf(cause) === 'projectile' ? flies : undefined }
}
const remember = (entity, source) => {
  if (harms.size > 500) harms.clear()
  harms.set(entity.id, source)
}
function harmed(run) {
  return tell => {
    hears('onProjectileHit', projectile => void (flies = entityFrom(projectile)))
    run('onDamage', (player, amount, cause, attacker) => [playerOf(player), amount, sourceOf(cause, attacker)], tell)
    run('onEntityDamage', (entity, amount, cause, attacker) => [entityFrom(entity), amount, sourceOf(cause, attacker)], tell)
  }
}
const ofHurt = (event, { entities, entityTypes, entityFilter, allowedDamageCauses } = {}) =>
  ofEntity(one => one.hurtEntity ?? one.entity)(event, { entities, entityTypes, entityFilter }) && (!allowedDamageCauses || allowedDamageCauses.includes(event.damageSource?.cause))
ahead('entityHurt', harmed((event, read, tell) => asks(event, (...given) => {
  const [hurtEntity, damage, damageSource] = read(...given)
  const now = tell({ hurtEntity, damage, damageSource })
  return now.cancel ? 'cancel' : now.damage !== damage ? { change: Math.max(0, now.damage) } : undefined
})), ofHurt)
after('entityHurt', harmed((event, read, tell) => hears(event, (...given) => {
  const [hurtEntity, damage, damageSource] = read(...given)
  remember(hurtEntity, damageSource)
  tell({ hurtEntity, damage, damageSource })
})), ofHurt)
after('entityHealthChanged', tell => {
  const changed = entity => {
    const oldValue = entity.now.health
    tell(() => (entity.now.health !== oldValue ? { entity, oldValue, newValue: entity.now.health } : undefined))
  }
  hears('onDamage', player => changed(playerOf(player)))
  hears('onEntityDamage', entity => changed(entityFrom(entity)))
  hears('onHeal', player => changed(playerOf(player)))
}, ofEntity(event => event.entity))
const healed = (hear, player, amount, cause) => ({ healedEntity: playerOf(player), entity: playerOf(player), healing: amount, healSource: { cause: { food: 'Regeneration', regeneration: 'Regeneration', healing: 'Heal' }[cause] ?? 'SelfHeal' } })
ahead('entityHeal', tell => asks('onHeal', (player, amount, cause) => {
  const event = tell(healed('before', player, amount, cause))
  return event.cancel ? 'cancel' : undefined
}))
after('entityHeal', tell => hears('onHeal', (player, amount, cause) => tell(healed('after', player, amount, cause))))

/** (What killed somebody is told with the harm, not with the death.) */
const listensToHarm = () => {
  if (listensToHarm.done) return
  listensToHarm.done = true
  hears('onProjectileHit', projectile => void (flies = entityFrom(projectile)))
  hears('onDamage', (player, amount, cause, attacker) => remember(playerOf(player), sourceOf(cause, attacker)))
  hears('onEntityDamage', (entity, amount, cause, attacker) => remember(entityFrom(entity), sourceOf(cause, attacker)))
}
after('entityDie', tell => {
  listensToHarm()
  const died = (entity, killer) => tell({ deadEntity: entity, damageSource: harms.get(entity.id) ?? { cause: killer === undefined ? 'none' : 'entityAttack', damagingEntity: entityById(killer) } })
  hears('onDeath', player => died(playerOf(player)))
  hears('onEntityDeath', (entity, killer) => died(entityFrom(entity), killer))
}, ofEntity(event => event.deadEntity))
after('entityHitEntity', tell => {
  hears('onBlow', (player, { target }) => target && tell({ damagingEntity: playerOf(player), hitEntity: entityFrom(target) }))
  const struck = (hitEntity, cause, attacker) => /mob_attack/.test(cause) && attacker !== undefined && tell({ damagingEntity: entityById(attacker), hitEntity })
  hears('onDamage', (player, amount, cause, attacker) => struck(playerOf(player), cause, attacker))
  hears('onEntityDamage', (entity, amount, cause, attacker) => struck(entityFrom(entity), cause, attacker))
}, ofEntity(event => event.damagingEntity))

const flown = (projectile, shooter, hit) => {
  const at = projectile.location
  const thrown = entityFrom(projectile)
  const { x, y, z } = server.velocity(projectile) ?? { x: 0, y: 0, z: 0 }
  return { projectile: thrown, source: entityById(shooter) ?? thrown.thrower, dimension: dimensionAt(at.dimension), location: vector(at), hitVector: { x, y, z }, hit }
}
after('projectileHitBlock', tell => hears('onProjectileHit', (projectile, shooter, hit) => {
  if (hit.tag !== 'block') return
  const { hit: { val: pos }, ...event } = flown(projectile, shooter, hit)
  const block = blockOf(pos)
  const middle = plus(block.location, { x: 0.5, y: 0.5, z: 0.5 })
  const [way, much] = ['x', 'y', 'z'].map(axis => [axis, event.location[axis] - middle[axis]]).sort(([, a], [, b]) => Math.abs(b) - Math.abs(a))[0]
  const face = { x: ['West', 'East'], y: ['Down', 'Up'], z: ['North', 'South'] }[way][much > 0 ? 1 : 0]
  const faceLocation = { x: event.location.x - block.x, y: event.location.y - block.y, z: event.location.z - block.z }
  tell({ ...event, getBlockHit: () => ({ block, face, faceLocation }) })
}))
after('targetBlockHit', tell => hears('onProjectileHit', (projectile, shooter, hit) => {
  if (hit.tag !== 'block' || !/^minecraft:target\b/.test(server.getBlock(hit.val))) return
  const { source, dimension, hitVector } = flown(projectile, shooter, hit)
  const power = () => Number(/power=(\d+)/.exec(server.getBlock(hit.val))?.[1] ?? 0)
  const previousRedstonePower = power()
  tell(() => ({ block: blockOf(hit.val), dimension, source, hitVector, previousRedstonePower, redstonePower: power() }))
}))
after('tripWireTrip', tell => hears('onRedstone', (pos, java, power, was) => /^minecraft:tripwire\b/.test(java) && tell({ block: blockOf(pos), dimension: dimensionAt(pos.dimension), isPowered: power > 0, sources: dimensionAt(pos.dimension).getEntitiesAtBlockLocation(pos) })))
after('projectileHitEntity', tell => hears('onProjectileHit', (projectile, shooter, hit) => {
  if (hit.tag !== 'entity') return
  const entity = entityFrom(hit.val)
  tell({ ...flown(projectile, shooter, hit), getEntityHit: () => ({ entity }) })
}))

// ----- mobs and things -----

const spawned = { load: 'Loaded', breeding: 'Born', conversion: 'Transformed', event: 'Event' }
after('entitySpawn', tell => hears('onEntitySpawn', entity => tell(() => {
  const one = entityFrom(entity)
  return one.isThere ? { entity: one, cause: spawned[server.spawnReason(entity)] ?? 'Spawned' } : undefined
})))
after('entityLoad', tell => hears('onEntitySpawn', entity => server.spawnReason(entity) === 'load' && tell({ entity: entityFrom(entity) })))
const removed = tell => hears('onEntityDeath', entity => tell({ removedEntityId: entity.uuid, typeId: entityId(entity.kind), removedEntity: entityFrom(entity) }))
after('entityRemove', removed)
ahead('entityRemove', tell => asks('onEntityDeath', entity => void tell({ removedEntity: entityFrom(entity) })))
after('dataDrivenEntityTrigger', () => {})
const affected = effect => ({ ...effectOut(effect) })
ahead('effectAdd', tell => {
  const ask = (entity, effect) => {
    const event = tell({ entity, effectType: effectOut(effect).typeId, duration: effect.duration })
    return event.cancel ? false : undefined
  }
  asks('onEffect', (player, effect) => ask(playerOf(player), effect))
  asks('onMobEffect', (mob, effect) => ask(entityFrom(mob), effect))
}, ofEntity(event => event.entity))
after('effectAdd', tell => {
  hears('onEffect', (player, effect) => tell({ entity: playerOf(player), effect: affected(effect), effectState: 'added' }))
  hears('onMobEffect', (mob, effect) => tell({ entity: entityFrom(mob), effect: affected(effect), effectState: 'added' }))
}, ofEntity(event => event.entity))
after('entityTamed', tell => hears('onTame', (player, entity) => tell({ entity: entityFrom(entity), tamingEntity: playerOf(player) })))
ahead('entityTamed', tell => asks('onTame', (player, entity) => (tell({ entity: entityFrom(entity), tamingEntity: playerOf(player) }).cancel ? false : undefined)))
ahead('entityItemPickup', tell => asks('onPickupItem', (player, item, entity) => (tell({ entity: playerOf(player), item: entityById(entity) }).cancel ? false : undefined)))
after('entityItemPickup', tell => hears('onPickupItem', (player, item) => tell({ entity: playerOf(player), items: [stackOf(item)] })))
after('entityItemDrop', tell => hears('onDropItem', (player, item) => tell({ entity: playerOf(player), items: [stackOf(item)] })))

// ----- what players do -----

after('itemCompleteUse', tell => hears('onConsume', (player, item) => tell({ source: playerOf(player), itemStack: stackOf(item), useDuration: 0 })))
const uses = ({ id }) => /_spear\b|^minecraft:(bow|crossbow|trident|shield|spyglass|goat_horn|brush)$/.test(id) || ['use_modifiers', 'shooter'].some(part => own.items.get(itemId(id))?.[`minecraft:${part}`])
after('itemStartUse', tell => hears('onInteract', (player, hand, item, pos) => {
  if (main(hand) && !pos && item) tell(() => (server.itemInUse(player) || uses(item) ? { source: playerOf(player), itemStack: stackOf(item), useDuration: 72000 } : undefined))
}))
for (const name of ['itemReleaseUse', 'itemStopUse']) {
  after(name, tell => {
    hears('onItemRelease', (player, item, hand, ticks, finished) => (name === 'itemReleaseUse' && finished ? undefined : tell({ source: playerOf(player), itemStack: stackOf(item), useDuration: Math.max(0, 72000 - ticks) })))
    if (name === 'itemStopUse') hears('onConsume', (player, item) => tell({ source: playerOf(player), itemStack: stackOf(item), useDuration: 0 }))
  })
}
after('playerDimensionChange', tell => hears('onChangeDimension', (player, from) => {
  const fromLocation = vector(player.location)
  tell(() => {
    const one = entityFrom(server.getPlayer(player))
    return one && { player: one, fromDimension: dimensionAt(from), toDimension: one.dimension, fromLocation, toLocation: one.location }
  })
}))
const modes = (player, mode) => {
  const said = one => (own.version > 1 ? capital(one) : one)
  return { player: playerOf(player), fromGameMode: said(player.gameMode), toGameMode: said(mode) }
}
ahead('playerGameModeChange', tell => asks('onGameModeChange', (player, mode) => (tell(modes(player, mode)).cancel ? false : undefined)))
after('playerGameModeChange', tell => hears('onGameModeChange', (player, mode) => tell(modes(player, mode))))
after('playerEmote', tell => hears('onEmote', (player, emote) => tell({ player: playerOf(player), personaPieceId: emote })))
after('playerHotbarSelectedSlotChange', tell => hears('onHoldSlot', (player, slot, was) => tell({ player: playerOf(player), newSlotSelected: slot, previousSlotSelected: was, itemStack: stackOf(server.inventory(player)[slot]) })))
after('playerInventoryItemChange', tell => hears('onInventoryChange', (player, changes) => {
  for (const { slot, now, was } of changes) if (slot < 36) tell({ player: playerOf(player), slot, inventoryType: slot < 9 ? 'Hotbar' : 'Inventory', itemStack: stackOf(now), beforeItemStack: stackOf(was) })
}), (event, { ignoreQuantityChange, inventoryType, allowedSlots, itemFilter } = {}) =>
  !(ignoreQuantityChange && event.itemStack?.typeId === event.beforeItemStack?.typeId) && !(inventoryType && inventoryType !== event.inventoryType) && !(allowedSlots && !allowedSlots.includes(event.slot)) &&
  !(itemFilter?.includeTypes && ![event.itemStack, event.beforeItemStack].some(one => itemFilter.includeTypes.map(full).includes(one?.typeId))))
after('playerButtonInput', tell => {
  hears('onToggleSneak', (player, sneaking) => tell({ player: playerOf(player), button: 'Sneak', newButtonState: sneaking ? 'Pressed' : 'Released' }))
  hears('onJump', player => {
    tell({ player: playerOf(player), button: 'Jump', newButtonState: 'Pressed' })
    tell({ player: playerOf(player), button: 'Jump', newButtonState: 'Released' })
  })
}, ({ button, newButtonState }, { buttons, state }) => !(buttons && !buttons.includes(button)) && !(state && state !== newButtonState))
after('entityStartSneaking', tell => hears('onToggleSneak', (player, sneaking) => sneaking && tell({ entity: playerOf(player) })))
after('entityStopSneaking', tell => hears('onToggleSneak', (player, sneaking) => sneaking || tell({ entity: playerOf(player) })))
after('playerSwingStart', tell => hears('onSwing', (player, item) => tell({ player: playerOf(player), heldItemStack: stackOf(item), swingSource: 'Attack' })))
after('playerCraftRecipe', tell => hears('onCraft', (player, item, recipe) => tell({ player: playerOf(player), itemStacks: [stackOf(item)], recipeId: recipe })))

// ----- the world -----

const weathers = { clear: 'Clear', rain: 'Rain', thunder: 'Thunder' }
ahead('weatherChange', tell => asks('onWeatherChange', weather => (tell({ previousWeather: weathers[server.getWeather()], newWeather: weathers[weather], duration: 0 }).cancel ? false : undefined)))
after('weatherChange', tell => hears('onWeatherChange', weather => tell({ dimension: 'minecraft:overworld', previousWeather: weathers[server.getWeather()], newWeather: weathers[weather], raining: weather !== 'clear', lightning: weather === 'thunder' })))
after('gameRuleChange', tell => hears('onGameRule', (rule, value) => {
  const theirs = ruleId(rule)
  if (theirs) tell({ rule: theirs, value: ruleValue(rule, value) })
}))

// What there is besides, but nothing here tells of.
const never = () => void 0
for (const all of [afterwards, world.beforeEvents]) {
  Object.setPrototypeOf(all, new Proxy({}, {
    get(_, name) {
      if (typeof name !== 'string' || name === 'then') return undefined
      return { subscribe: run => (lacks(`the event ${name}`), run), unsubscribe: never }
    },
  }))
}
export { Entity, Player, entityOf, sameDimension }
