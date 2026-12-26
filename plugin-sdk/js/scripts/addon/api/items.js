// Items and what holds them.
import { server } from '../../../sdk/server.js'
import { full, keeps, lacks, list, own, short, textOf, valid, validates } from './core.js'
import { effectId, enchantmentId, enchantmentOf, itemId, itemOf } from './ids.js'

// ----- what an item has besides (SNBT) -----

/** The parts of a compound (`{a:1b,"b:c":{}}`) by their names, each as it was written. */
export function partsOf(snbt) {
  const all = new Map()
  let [depth, quote, from, key] = [0, '', 1, undefined]
  const text = snbt?.trim() ?? '{}'
  for (let i = 0; i < text.length; i++) {
    const sign = text[i]
    if (quote) {
      if (sign === '\\') i++
      else if (sign === quote) quote = ''
    } else if (sign === '"' || sign === "'") quote = sign
    else if ('{['.includes(sign)) depth++
    else if (sign === ':' && depth === 1 && key === undefined) {
      key = text.slice(from, i).trim().replace(/^(["'])(.*)\1$/, '$2')
      from = i + 1
    } else if ((sign === ',' && depth === 1) || '}]'.includes(sign)) {
      if (sign !== ',') depth--
      if (depth > 1 || (depth === 1 && sign !== ',')) continue
      if (key !== undefined) all.set(key, text.slice(from, i).trim())
      ;[key, from] = [undefined, i + 1]
    }
  }
  return all
}
export const joined = parts => (parts.size ? `{${[...parts].map(([key, value]) => `${JSON.stringify(key)}:${value}`).join(',')}}` : undefined)
/** A text as SNBT has it, and back. */
const quoted = text => `"${text.replace(/[\\"]/g, '\\$&')}"`
const unquoted = text => text.slice(1, -1).replace(/\\(.)/g, '$1')

const PROPERTIES = 'flint:add-on'
const custom = 'minecraft:custom_data'

const uses = { wooden: 59, stone: 131, copper: 190, iron: 250, golden: 32, diamond: 1561, netherite: 2031 }
const guards = { leather: 5, copper: 11, chainmail: 15, iron: 15, golden: 7, diamond: 33, netherite: 37, turtle: 25 }
const pieces = { helmet: 11, chestplate: 16, leggings: 15, boots: 13 }
const single = { bow: 384, crossbow: 465, shield: 336, elytra: 432, trident: 250, fishing_rod: 64, flint_and_steel: 64, shears: 238, mace: 500, brush: 64, carrot_on_a_stick: 25, warped_fungus_on_a_stick: 100, wolf_armor: 64 }
/** How many uses an item lasts; 0: for ever. */
function lasts(id) {
  const theirs = own.items.get(itemId(id))?.['minecraft:durability']?.max_durability
  if (theirs !== undefined) return theirs
  const name = short(id)
  const [, kind, what] = /^([a-z]+)_([a-z]+)$/.exec(name) ?? []
  if (single[name]) return single[name]
  if (pieces[what]) return (guards[kind] ?? 0) * pieces[what]
  return /^(sword|pickaxe|axe|shovel|hoe|spear)$/.test(what) ? (uses[kind] ?? 0) : 0
}

let stacks
const mostOf = id => (stacks ??= new Map(server.items().map(item => [item.id, item.maxStack]))).get(id) ?? 64

export class ItemType {
  constructor(id) {
    this.id = id
  }
  get localizationKey() {
    return `item.${short(this.id)}.name`
  }
}

// ----- a stack -----

/** What Flint has of a stack, behind what scripts see of it. */
const inside = new WeakMap()

/** The same thing, however many. */
function alike(...both) {
  const [a, b] = both.map(one => JSON.stringify({ ...flintsItem(one), count: 1 }))
  return a === b
}

export class ItemStack {
  constructor(type, amount = 1) {
    const id = typeof type === 'string' ? type : type?.id
    const flints = typeof id === 'string' && (type.flint ?? itemOf(id))
    if (!flints) throw new Error(`Invalid item identifier '${id}'.`)
    inside.set(this, { id: flints, damage: 0, enchantments: [], lore: [], name: undefined, parts: new Map() })
    this.keepOnDeath = false
    this.lockMode = 'none'
    this.amount = amount
  }

  get amount() {
    return inside.get(this).count
  }
  set amount(amount) {
    if (!(amount >= 1 && amount <= 255)) throw new RangeError(`Invalid amount ${amount}: an item stack holds 1 to ${this.maxAmount}`)
    inside.get(this).count = Math.min(this.maxAmount, Math.trunc(amount))
  }
  get maxAmount() {
    return mostOf(inside.get(this).id)
  }
  get isStackable() {
    return this.maxAmount > 1
  }
  get typeId() {
    return itemId(inside.get(this).id)
  }
  get type() {
    return new ItemType(this.typeId)
  }
  get localizationKey() {
    return this.type.localizationKey
  }
  get weight() {
    return (64 / this.maxAmount) * this.amount
  }
  get nameTag() {
    return inside.get(this).name
  }
  set nameTag(name) {
    inside.get(this).name = name || undefined
  }
  getLore() {
    return [...inside.get(this).lore]
  }
  getRawLore() {
    return this.getLore().map(text => ({ text }))
  }
  setLore(lore) {
    inside.get(this).lore = list(lore).map(line => textOf(line))
  }
  getTags() {
    const id = inside.get(this).id
    return [...list(own.items.get(this.typeId)?.['minecraft:tags']?.tags), ...server.tags('item').filter(tag => server.hasTag('item', id, tag))]
  }
  hasTag(tag) {
    return list(own.items.get(this.typeId)?.['minecraft:tags']?.tags).includes(tag) || server.hasTag('item', inside.get(this).id, tag)
  }
  clone() {
    return stackOf(flintsItem(this))
  }
  isStackableWith(other) {
    return this.isStackable && alike(this, other)
  }
  matches(name) {
    return this.typeId === full(name)
  }
  getComponent(name) {
    const make = components[full(name)]
    if (make) return make(this)
    const own_ = own.items.get(this.typeId)?.[name]
    return own_ && { typeId: name, isValid: valid(), customComponentParameters: { params: own_ } }
  }
  hasComponent(name) {
    return this.getComponent(name) !== undefined
  }
  getComponents() {
    return Object.keys(components).flatMap(name => this.getComponent(name) ?? [])
  }
  getCanDestroy() {
    return [...(inside.get(this).destroys ?? [])]
  }
  setCanDestroy(blocks) {
    lacks('setCanDestroy')
    inside.get(this).destroys = list(blocks)
  }
  getCanPlaceOn() {
    return [...(inside.get(this).goesOn ?? [])]
  }
  setCanPlaceOn(blocks) {
    lacks('setCanPlaceOn')
    inside.get(this).goesOn = list(blocks)
  }
}

// What a script keeps on a stack goes along with it, in what Java has for that.
keeps(ItemStack, self => {
  const { parts } = inside.get(self)
  const data = partsOf(parts.get(custom))
  const all = data.has(PROPERTIES) ? JSON.parse(unquoted(data.get(PROPERTIES))) : {}
  return {
    get: name => all[name],
    keys: () => Object.keys(all),
    set(name, text) {
      if (self.isStackable) throw new Error('a dynamic property can only be on an item of which there is one in a stack')
      if (text === undefined) delete all[name]
      else all[name] = text
      if (Object.keys(all).length) data.set(PROPERTIES, quoted(JSON.stringify(all)))
      else data.delete(PROPERTIES)
      const written = joined(data)
      if (written) parts.set(custom, written)
      else parts.delete(custom)
    },
  }
})

/** A stack of Flint's as scripts have it. */
export function stackOf(item) {
  if (!item) return undefined
  const stack = new ItemStack({ id: item.id, flint: item.id })
  const { id, count, name, lore, enchantments, damage, components } = item
  inside.set(stack, { id, count, name, lore: [...lore], enchantments: [...enchantments], damage, parts: partsOf(components) })
  return stack
}
/** And the other way. */
export function flintsItem(stack) {
  if (stack === undefined || stack === null) return undefined
  if (stack instanceof ContainerSlot) return flintsItem(stack.getItem())
  const { id, count, name, lore, enchantments, damage, parts } = inside.get(stack)
  return { id, count, name, lore, enchantments, damage, components: joined(parts) }
}

// ----- its components -----

export class EnchantmentType {
  constructor(id) {
    const known = server.registry('enchantment').includes(enchantmentOf(id))
    if (!known) throw new Error(`there is no enchantment ${id}`)
    this.id = short(id)
  }
  get maxLevel() {
    return most[this.id] ?? 1
  }
}
const most = {
  protection: 4, fire_protection: 4, feather_falling: 4, blast_protection: 4, projectile_protection: 4, thorns: 3, respiration: 3, depth_strider: 3, sharpness: 5, smite: 5, bane_of_arthropods: 5, knockback: 2, fire_aspect: 2, looting: 3, efficiency: 5,
  unbreaking: 3, fortune: 3, power: 5, punch: 2, luck_of_the_sea: 3, lure: 3, frost_walker: 2, impaling: 5, riptide: 3, loyalty: 3, piercing: 4, quick_charge: 3, soul_speed: 3, swift_sneak: 3, wind_burst: 3, density: 5, breach: 4, lunge: 3,
}
const idOfEnchantment = type => enchantmentOf(typeof type === 'string' ? type : type.id)

const components = {
  'minecraft:durability': stack => {
    const it = inside.get(stack)
    const maxDurability = lasts(it.id)
    if (!maxDurability) return undefined
    return {
      typeId: 'minecraft:durability',
      isValid: valid(),
      maxDurability,
      get damage() {
        return it.damage
      },
      set damage(damage) {
        if (!(damage >= 0 && damage <= maxDurability)) throw new RangeError(`the damage has to be 0 to ${maxDurability}`)
        it.damage = Math.trunc(damage)
      },
      get unbreakable() {
        return it.parts.has('minecraft:unbreakable')
      },
      set unbreakable(is) {
        if (is) it.parts.set('minecraft:unbreakable', '{}')
        else it.parts.delete('minecraft:unbreakable')
      },
      getDamageChance: (level = 0) => 100 / (level + 1),
      getDamageChanceRange: () => ({ min: 100, max: 100 }),
    }
  },
  'minecraft:enchantable': stack => {
    const it = inside.get(stack)
    const id = it.id
    if (!lasts(id) && !it.enchantments.length && !/book$/.test(id)) return undefined
    const of = ({ id, level }) => ({ type: { id: enchantmentId(id), maxLevel: most[enchantmentId(id)] ?? 1 }, level })
    const without = type => it.enchantments.filter(one => one.id !== idOfEnchantment(type))
    return {
      typeId: 'minecraft:enchantable',
      isValid: valid(),
      slots: [],
      getEnchantments: () => it.enchantments.map(of),
      getEnchantment: type => it.enchantments.filter(one => one.id === idOfEnchantment(type)).map(of)[0],
      hasEnchantment: type => it.enchantments.some(one => one.id === idOfEnchantment(type)),
      canAddEnchantment: () => true,
      addEnchantment({ type, level = 1 }) {
        it.enchantments = [...without(type), { id: idOfEnchantment(type), level: Math.min(255, Math.max(1, level)) }]
      },
      addEnchantments(all) {
        for (const one of all) this.addEnchantment(one)
      },
      removeEnchantment: type => void (it.enchantments = without(type)),
      removeAllEnchantments: () => void (it.enchantments = []),
    }
  },
  'minecraft:food': stack => {
    const food = own.items.get(stack.typeId)?.['minecraft:food']
    return food && { typeId: 'minecraft:food', isValid: valid(), nutrition: food.nutrition ?? 0, saturationModifier: food.saturation_modifier ?? 0.6, canAlwaysEat: Boolean(food.can_always_eat), usingConvertsTo: food.using_converts_to?.item ?? food.using_converts_to ?? '' }
  },
  'minecraft:potion': stack => {
    const { id, parts } = inside.get(stack)
    const delivery = Object.entries(deliveries).find(([, item]) => item === id)?.[0]
    if (!delivery) return undefined
    const said = parts.get('minecraft:potion_contents') ?? ''
    const effect = /potion:"?([\w:]+)/.exec(said)?.[1] ?? /^"([\w:]+)"$/.exec(said)?.[1] ?? 'minecraft:water'
    return { typeId: 'minecraft:potion', isValid: valid(), potionEffectType: { id: effect, durationTicks: undefined }, potionDeliveryType: { id: delivery } }
  },
  'minecraft:cooldown': stack => {
    const { id } = inside.get(stack)
    const about = own.items.get(stack.typeId)?.['minecraft:cooldown']
    if (!about) return undefined
    const cooldownTicks = Math.round((about.duration ?? 0) * 20)
    return {
      typeId: 'minecraft:cooldown', isValid: valid(), cooldownCategory: about.category ?? '', cooldownTicks,
      getCooldownTicksRemaining: player => server.itemCooldown(player.flint, id),
      isCooldownCategory: category => category === about.category,
      startCooldown: player => server.setItemCooldown(player.flint, id, cooldownTicks),
    }
  },
}

const deliveries = { Consume: 'minecraft:potion', ThrownSplash: 'minecraft:splash_potion', ThrownLingering: 'minecraft:lingering_potion' }
const idIn = one => (typeof one === 'string' ? one : one.id)
const effects = () => server.registry('minecraft:potion').map(id => ({ id }))
const ways = Object.keys(deliveries).map(id => ({ id }))
export const Potions = {
  getAllEffectTypes: effects,
  getAllDeliveryTypes: () => ways,
  getEffectType: id => effects().find(one => one.id === full(id)),
  getDeliveryType: id => ways.find(one => one.id === id),
  resolve(effect, delivery = 'Consume') {
    const [potion, id] = [full(idIn(effect)), deliveries[idIn(delivery)]]
    if (!id || !effects().some(one => one.id === potion)) throw new Error(`there is no potion ${potion}, ${idIn(delivery)}`)
    return stackOf({ id, count: 1, lore: [], enchantments: [], damage: 0, components: `{"minecraft:potion_contents":{potion:"${potion}"}}` })
  },
}

// ----- places for items -----

/** A slot, which is what lies in it now. */
export class ContainerSlot {
  constructor(store, slot) {
    this.store = store
    this.slot = slot
  }
  getItem() {
    return stackOf(this.store.get(this.slot))
  }
  setItem(stack) {
    this.store.set(this.slot, flintsItem(stack))
  }
  hasItem() {
    return this.store.get(this.slot) !== undefined
  }
  get isThere() {
    return true
  }
  sure() {
    const item = this.getItem()
    if (!item) throw new Error('there is nothing in this slot')
    return item
  }
}
for (const name of ['amount', 'nameTag', 'keepOnDeath', 'lockMode', 'maxAmount', 'isStackable', 'typeId', 'type']) {
  Object.defineProperty(ContainerSlot.prototype, name, {
    get() {
      return this.sure()[name]
    },
    set(value) {
      const item = this.sure()
      item[name] = value
      this.setItem(item)
    },
  })
}
const changes = ['setLore', 'setCanDestroy', 'setCanPlaceOn', 'setDynamicProperty', 'setDynamicProperties', 'clearDynamicProperties']
for (const name of ['getLore', 'getRawLore', 'getTags', 'hasTag', 'isStackableWith', 'getCanDestroy', 'getCanPlaceOn', 'getDynamicProperty', 'getDynamicPropertyIds', 'getDynamicPropertyTotalByteCount', ...changes]) {
  ContainerSlot.prototype[name] = function (...given) {
    const item = this.sure()
    const result = item[name](...given)
    if (changes.includes(name)) this.setItem(item)
    return result
  }
}

/** Something with slots. `store`: `{ size, get(slot), set(slot, item), all() }` with Flint's stacks. */
export class Container {
  constructor(store) {
    this.store = store
  }
  get isThere() {
    return this.store.all() !== undefined
  }
  get size() {
    return this.store.size
  }
  get emptySlotsCount() {
    return this.items().filter(item => !item).length
  }
  get weight() {
    return this.items().reduce((sum, item) => sum + (item ? stackOf(item).weight : 0), 0)
  }
  items() {
    const all = this.store.all()
    if (!all) throw new Error('this container is gone')
    return all
  }
  check(slot) {
    if (!(Number.isInteger(slot) && slot >= 0 && slot < this.size)) throw new RangeError(`there is no slot ${slot}: this container has ${this.size}`)
    return slot
  }
  getItem(slot) {
    return stackOf(this.items()[this.check(slot)])
  }
  getSlot(slot) {
    return new ContainerSlot(this.store, this.check(slot))
  }
  setItem(slot, item) {
    this.store.set(this.check(slot), flintsItem(item))
  }
  /** Puts it where there is room; what does not fit is what this returns. */
  addItem(stack) {
    const item = flintsItem(stack)
    let left = item.count
    const like = one => JSON.stringify({ ...one, count: 1 })
    const most = mostOf(item.id)
    const all = this.items()
    for (const [slot, there] of all.entries()) {
      if (!left) break
      if (!there || there.id !== item.id || there.count >= most || like(there) !== like(item)) continue
      const more = Math.min(left, most - there.count)
      this.store.set(slot, { ...there, count: there.count + more })
      left -= more
    }
    for (const [slot, there] of all.entries()) {
      if (!left) break
      if (there) continue
      const more = Math.min(left, most)
      this.store.set(slot, { ...item, count: more })
      left -= more
    }
    return left ? stackOf({ ...item, count: left }) : undefined
  }
  clearAll() {
    for (const [slot, item] of this.items().entries()) if (item) this.store.set(slot, undefined)
  }
  moveItem(from, to, other) {
    const item = this.getItem(from)
    this.setItem(from)
    other.setItem(to, item)
  }
  swapItems(slot, theirs, other) {
    const [a, b] = [this.getItem(slot), other.getItem(theirs)]
    this.setItem(slot, b)
    other.setItem(theirs, a)
  }
  transferItem(from, other) {
    const item = this.getItem(from)
    if (!item) return undefined
    const left = other.addItem(item)
    this.setItem(from, left)
    return left
  }
  find(stack) {
    const at = this.items().findIndex(item => item && alike(stackOf(item), stack))
    return at < 0 ? undefined : at
  }
  findLast(stack) {
    const at = this.items().findLastIndex(item => item && alike(stackOf(item), stack))
    return at < 0 ? undefined : at
  }
  contains(stack) {
    return this.items().some(item => item && item.id === inside.get(stack).id)
  }
  firstEmptySlot() {
    const at = this.items().findIndex(item => !item)
    return at < 0 ? undefined : at
  }
  firstItem() {
    const at = this.items().findIndex(item => item)
    return at < 0 ? undefined : at
  }
}

/** The part of a list of slots that begins at one: a player's inventory is the first 36 of all their slots. */
export const slotsOf = (all, set, size, first = 0) => ({
  size,
  all: () => all()?.slice(first, first + size),
  get: slot => all()?.[first + slot],
  set: (slot, item) => set(first + slot, item),
})

export const effectOut = ({ id, amplifier, duration }) => ({ typeId: effectId(id), amplifier, duration: duration < 0 ? -1 : duration, displayName: effectId(id).replaceAll('_', ' '), isValid: valid() })

validates(ContainerSlot)
validates(Container)
