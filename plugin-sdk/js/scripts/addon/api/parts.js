// What an add-on's scripts give its own blocks and items to do: `registerCustomComponent('my:lamp', { onPlayerInteract() {} })`.
import { every } from '../../../sdk/time.js'
import { server } from '../../../sdk/server.js'
import { BlockPermutation, blockAt } from './blocks.js'
import { capital, full, lacks, list, own, safely, vector } from './core.js'
import { entityFrom } from './entities.js'
import { blockId, itemId, itemOf } from './ids.js'
import { asks, hears, told } from './events.js'
import { flintsItem, stackOf } from './items.js'
import { soon } from './signals.js'
import { dimensionAt } from './world.js'

const registered = { blocks: new Map(), items: new Map() }
const register = kind => ({
  registerCustomComponent(name, does) {
    if (registered[kind].has(name)) throw new Error(`the component ${name} is registered already`)
    registered[kind].set(name, does)
  },
})
export const [blockComponentRegistry, itemComponentRegistry] = [register('blocks'), register('items')]

/** The components of its own that a block or an item has: `[[does, params]]`. */
function partsIn(kind, all) {
  const before = list(all['minecraft:custom_components']).map(name => [name, {}])
  const now = Object.entries(all).filter(([name]) => registered[kind].has(name))
  return [...before, ...now].flatMap(([name, params]) => {
    const does = registered[kind].get(name)
    return does ? [[does, { params }]] : []
  })
}

/** Which block (by its id) does what: `{ onTick: Map(id → [run]) }`. */
function doersOf(kind, things) {
  const all = {}
  for (const [id, components] of things) {
    for (const [does, params] of partsIn(kind, components)) {
      // (Whoever listens may be a class: its functions are not its own.)
      const names = new Set()
      for (let of = does; of && of !== Object.prototype; of = Object.getPrototypeOf(of)) for (const name of Object.getOwnPropertyNames(of)) names.add(name)
      for (const name of names) {
        if (!/^(on|before)[A-Z]/.test(name) || typeof does[name] !== 'function') continue
        const by = (all[name] ??= new Map())
        by.set(id, [...(by.get(id) ?? []), event => safely(`${name} of ${id}`, () => does[name](event, params))])
      }
    }
  }
  return all
}

const nameIn = java => blockId(java).name
const at = pos => ({ block: blockAt(pos.dimension, pos), dimension: dimensionAt(pos.dimension) })
const run = (doers, id, event) => {
  for (const one of doers?.get(id) ?? []) one(event)
}
const main = hand => hand === 'main-hand'

/** Once the scripts have said what they do: hears of what that needs. */
export function startParts() {
  blocks(doersOf('blocks', [...own.blocks].map(([id, { components, permutations }]) => [id, Object.assign({}, ...permutations.map(one => one.components), components)])))
  items(doersOf('items', own.items))
}

function blocks(does) {
  const flints = id => own.addon.names.own.get(id)
  const { onNamedTick, onPlayerInteract, onPlace, onBreak, onBlockStateChange, onRedstoneUpdate, beforeOnPlayerPlace, onTick, onRandomTick, onStepOn, onStepOff, onEntityFallOn } = does
  const onPlayerBreak = does.onPlayerBreak ?? does.onPlayerDestroy
  if (onPlayerInteract) {
    own.uses.interact = (player, hand, item, pos) => {
      const id = pos && nameIn(server.getBlock(pos))
      if (!onPlayerInteract.has(id)) return undefined
      if (!main(hand)) return false
      const click = server.clicked()
      server.swingArm(player, hand)
      run(onPlayerInteract, id, { ...at(pos), player: entityFrom(player), face: capital(click?.face ?? 'up'), faceLocation: click && vector(click.at) })
      return false
    }
    hears('onInteract', () => {})
  }
  if (beforeOnPlayerPlace) {
    asks('onBlockPlace', (player, pos, java, face) => {
      const id = nameIn(java)
      if (!beforeOnPlayerPlace.has(id)) return undefined
      const event = { ...at(pos), player: entityFrom(player), face: capital(face), permutationToPlace: BlockPermutation.of(java), cancel: false }
      const before = event.permutationToPlace
      run(beforeOnPlayerPlace, id, event)
      if (event.cancel) return false
      if (event.permutationToPlace.java !== before.java) soon(() => nameIn(server.getBlock(pos)) === id && server.setBlock(pos, event.permutationToPlace.java))
      return undefined
    })
  }
  if (onPlayerBreak) {
    hears('onBlockBreak', (player, pos, java) => {
      const id = nameIn(java)
      if (!onPlayerBreak.has(id)) return
      const was = BlockPermutation.of(java)
      soon(() => nameIn(server.getBlock(pos)) !== id && run(onPlayerBreak, id, { ...at(pos), player: entityFrom(player), brokenBlockPermutation: was, destroyedBlockPermutation: was }))
    })
  }
  // (One list of rules is all that a plugin can have.)
  const rules = []
  const rule = (before, after, turns) => rules.push({ before, after, causes: [], within: [], turns, afterwards: true })
  if (onPlace) rule([], [...onPlace.keys()].map(flints), false)
  if (onBreak) rule([...onBreak.keys()].map(flints), [], false)
  if (onBlockStateChange) rule([...onBlockStateChange.keys()].map(flints), [...onBlockStateChange.keys()].map(flints), true)
  if (rules.length) {
    server.hearChanges(rules)
    hears('onBlockChange', (pos, old, now) => {
      const [was, is] = [BlockPermutation.of(old), BlockPermutation.of(now)]
      if (was.name !== is.name) {
        run(onPlace, is.name, { ...at(pos), previousBlock: was })
        run(onBreak, was.name, { ...at(pos), brokenBlockPermutation: was, blockDestructionSource: undefined, entitySource: undefined })
      } else run(onBlockStateChange, is.name, { ...at(pos), previousBlock: was, previousPermutation: was })
    })
  }
  if (onRedstoneUpdate) {
    hears('onRedstone', (pos, java, power, was) => run(onRedstoneUpdate, nameIn(java), { ...at(pos), powerLevel: power, previousPowerLevel: was }))
  }
  if (onNamedTick) own.uses.named = (block, name) => run(onNamedTick, block.typeId, { block, dimension: block.dimension, name, isMine: () => true })
  if (does.onEntity) lacks('onEntity of a block')

  // What a block does in its own time needs to know where they all are.
  const timed = [onTick, onRandomTick, onStepOn, onStepOff, onEntityFallOn].filter(Boolean)
  if (!timed.length) return
  const places = new Map()
  const keyOf = pos => `${typeof pos.dimension === 'string' ? pos.dimension : pos.dimension.val} ${pos.x} ${pos.y} ${pos.z}`
  /** How long it is until a block does something again. */
  const wait = id => {
    const { interval_range: [least, most = least] = [10, 10], looping = true } = own.blocks.get(id)?.components['minecraft:tick'] ?? {}
    return { next: Math.max(1, Math.round(least + Math.random() * (most - least))), looping }
  }
  let now = 0
  // (By the tick in which they are due, so that thousands cost nothing while they wait.)
  const due = new Map()
  const plan = (key, one) => {
    const { next, looping } = wait(one.id)
    if (one.done) return
    one.done = !looping
    if (!due.has(now + next)) due.set(now + next, [])
    due.get(now + next).push([key, one])
  }
  server.followBlocks([...new Set(timed.flatMap(one => [...one.keys()]))].map(flints), false)
  hears('onFollowedBlocks', all => {
    for (const { pos, block, news } of all) {
      const key = keyOf(pos)
      if (news === 'gone' || news === 'away') places.delete(key)
      else if (!places.has(key)) {
        const one = { pos, id: nameIn(block) }
        places.set(key, one)
        if (onTick?.has(one.id) && own.blocks.get(one.id)?.components['minecraft:tick']) plan(key, one)
      }
    }
  })
  const steps = onStepOn || onStepOff || onEntityFallOn
  const standing = new Map()
  const highest = new Map()
  const under = ({ dimension, x, y, z }) => places.get(keyOf({ dimension, x: Math.floor(x), y: Math.floor(y - 0.05), z: Math.floor(z) }))
  /** Who came onto such a block since last time, and who left one. */
  function lookAt(who) {
    const { location } = who
    const on = server.onGround(who.id) ? under(location) : undefined
    const was = standing.get(who.uuid)
    const top = Math.max(highest.get(who.uuid) ?? location.y, location.y)
    if (on !== was) {
      if (was) run(onStepOff, was.id, { ...at(was.pos), entity: entityFrom(who) })
      if (on) {
        if (onEntityFallOn && top - location.y > 0.5) run(onEntityFallOn, on.id, { ...at(on.pos), entity: entityFrom(who), fallDistance: top - location.y })
        run(onStepOn, on.id, { ...at(on.pos), entity: entityFrom(who) })
        standing.set(who.uuid, on)
      } else standing.delete(who.uuid)
    }
    if (onEntityFallOn) highest.set(who.uuid, server.onGround(who.id) ? location.y : top)
  }
  let turn = 0
  every(1, () => {
    now++
    const all = due.get(now)
    due.delete(now)
    for (const [key, one] of all ?? []) {
      if (places.get(key) !== one) continue
      run(onTick, one.id, at(one.pos))
      plan(key, one)
    }
    if (onRandomTick && places.size) {
      // (Each block has a chance of three in 4096 in every tick, or as the game rule has it.)
      const chance = Number(server.gameRule('random_tick_speed') ?? 3) / 4096
      const everyOne = [...places.values()]
      for (let i = Math.floor(Math.log(1 - Math.random()) / Math.log(1 - chance)); chance > 0 && i < everyOne.length; i += 1 + Math.floor(Math.log(1 - Math.random()) / Math.log(1 - chance))) {
        const one = everyOne[i]
        if (onRandomTick.has(one.id)) run(onRandomTick, one.id, at(one.pos))
      }
    }
    if (!steps || !places.size) return
    const looked = new Set()
    for (const player of server.onlinePlayers()) {
      looked.add(player.uuid)
      lookAt(player)
    }
    // Mobs are looked for at some of the blocks each time.
    const some = [...places.values()]
    for (let i = 0; i < Math.min(32, some.length); i++) {
      const { pos } = some[turn++ % some.length]
      for (const one of server.entitiesNear({ ...pos, x: pos.x + 0.5, y: pos.y + 1, z: pos.z + 0.5, yaw: 0, pitch: 0 }, 1.2)) {
        if (looked.has(one.uuid) || one.maxHealth <= 0) continue
        looked.add(one.uuid)
        lookAt(one)
      }
    }
    for (const [uuid] of standing) if (!looked.has(uuid) && now % 20 === 0) standing.delete(uuid)
  })
}

function items(does) {
  const { onUse, onUseOn, onMineBlock, onHitEntity, onBeforeDurabilityDamage, onConsume, onCompleteUse } = does
  const idOf = item => item && itemId(item.id)
  if (onUse || onUseOn) {
    hears('onInteract', (player, hand, item, pos) => {
      const id = idOf(item)
      if (!main(hand) || !id) return
      const source = entityFrom(player)
      if (pos) {
        const click = server.clicked()
        const block = blockAt(pos.dimension, pos)
        run(onUseOn, id, { source, itemStack: stackOf(item), block, blockFace: capital(click?.face ?? 'up'), faceLocation: vector(click?.at ?? { x: 0.5, y: 0.5, z: 0.5 }), usedOnBlockPermutation: block.permutation })
      } else if (onUse?.has(id) && server.itemCooldown(player, item.id) === 0) {
        run(onUse, id, { source, itemStack: stackOf(item) })
        const rest = own.items.get(id)?.['minecraft:cooldown']?.duration ?? 0
        if (rest > 0 && server.itemCooldown(player, item.id) === 0) server.setItemCooldown(player, item.id, Math.round(rest * 20))
      }
    })
  }
  if (onMineBlock) {
    hears('onBlockBreak', (player, pos, java) => {
      const id = idOf(player.heldItem)
      if (!onMineBlock.has(id)) return
      const [source, itemStack, was] = [entityFrom(player), stackOf(player.heldItem), BlockPermutation.of(java)]
      soon(() => server.getBlock(pos) !== java && run(onMineBlock, id, { source, itemStack, block: blockAt(pos.dimension, pos), minedBlockPermutation: was }))
    })
  }
  if (onHitEntity || onBeforeDurabilityDamage) {
    hears('onBlow', (player, { target }) => {
      const id = idOf(player.heldItem)
      if (!target || !id) return
      const event = { attackingEntity: entityFrom(player), hitEntity: entityFrom(target), itemStack: stackOf(player.heldItem) }
      run(onHitEntity, id, { ...event, hadEffect: true })
      if (onBeforeDurabilityDamage?.has(id)) run(onBeforeDurabilityDamage, id, { ...event, durabilityDamage: 1 })
    })
  }
  if (onConsume || onCompleteUse) {
    hears('onConsume', (player, item) => {
      const [id, event] = [idOf(item), { source: entityFrom(player), itemStack: stackOf(item), useDuration: 0 }]
      run(onConsume, id, event)
      run(onCompleteUse, id, event)
    })
  }
}
export { flintsItem, full, itemOf, told }
