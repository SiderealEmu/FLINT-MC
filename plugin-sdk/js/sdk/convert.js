// What a plugin says, made into exactly what the server takes: what was left out is filled in,
// shorter ways to say a thing are spelled out, and whatever cannot be meant is told in words. (A
// wrong value that got past here would stop the plugin.)
import { speaks, types } from 'flint:tables'
import { close } from './names.js'
import { asRecipe } from './recipes.js'
import { areWords, inCodes } from './parts.js'
import { calledHere, inParts, isObject, isPlain, placed } from './shapes.js'
import { utf8 } from './text.js'

const whole = {
  u8: [0, 0xff],
  u16: [0, 0xffff],
  u32: [0, 0xffffffff],
  s8: [-0x80, 0x7f],
  s16: [-0x8000, 0x7fff],
  s32: [-0x80000000, 0x7fffffff],
}

// Where a value belongs is worked out only when something is wrong with it: the first time round
// `where` is null.
const again = {}
const inside = (where, name) => (where === null ? null : where ? `${where}.${name}` : name)
const nth = (where, i) => (where === null ? null : `${where}[${i}]`)

/** A value as an error message shows it. */
function shown(value) {
  if (typeof value === 'string') return `"${value.length > 40 ? `${value.slice(0, 40)}...` : value}"`
  if (Array.isArray(value)) return 'a list'
  if (typeof value === 'function') return 'a function'
  if (value && typeof value === 'object') return `{ ${Object.keys(value).slice(0, 6).join(', ')} }`
  return String(value)
}
const wrong = (where, wanted, value) => {
  if (where === null) throw again
  throw new TypeError(value === undefined ? `${where} is missing: ${wanted} belongs there` : `${where} is ${shown(value)}, not ${wanted}`)
}
/** Does something of which more may be wrong than one thing: that is all told at once, and not each only when the one before is mended. */
export function together(does) {
  const all = []
  does(run => {
    try {
      run()
    } catch (error) {
      if (error === again || !(error instanceof TypeError)) throw error
      all.push(...(error.all ?? [error]))
    }
  }, all)
  if (!all.length) return
  if (all.length === 1) throw all[0]
  const said = []
  for (const error of all) {
    const line = error.message.replace(/(: did you mean .*\?) It can have .*$/, '$1')
    // (`a has "b", "c", which mean nothing there: it can have ...`)
    const [, who, key, rest] = /^(.*? has )(".*"), which means nothing there: (it can have .*)$/.exec(line) ?? []
    const at = said.findIndex(one => who !== undefined && one.startsWith(who) && one.endsWith(rest))
    if (at >= 0) said[at] = said[at].replace(/, which means? nothing there: it can have /, `, ${key}, which mean nothing there: it can have `)
    else if (!said.includes(line)) said.push(line)
  }
  throw Object.assign(new TypeError([...said.slice(0, 12), ...(said.length > 12 ? [`(and ${said.length - 12} more)`] : [])].join('\n')), { all })
}
export const aTime = "a time such as '30s', '10m' or '1h 30m'"
const long = { t: 1, s: 20, m: 1200, h: 72000, d: 1728000, w: 12096000 }
/** The ticks in `'1h 30m'`; undefined for what is no time. */
export const inTicks = time => {
  const parts = /^\s*(\d+(\.\d+)?\s*[tsmhdw]\s*)+$/.test(time) ? time.match(/\d+(\.\d+)?\s*[tsmhdw]/g) : undefined
  return parts && Math.round(parts.reduce((sum, part) => sum + parseFloat(part) * long[part.at(-1)], 0))
}
/** So many ticks: a number of them, or `'30s'`, `'10m'`, `'1h 30m'`. */
export const ticks = (time, where) => (typeof time === 'string' ? (inTicks(time) ?? wrong(where, aTime, time)) : time)

const notThere = (where, key, fields, name, value) => {
  if (where === null) throw again
  if (typeof value === 'function' && ['ItemMenu', 'MenuItem', 'ItemStack'].includes(name) && /^on(Click|Close)$/.test(key)) {
    throw new TypeError(`${where} has a function "${key}", and nobody calls it there: a menu that player.openMenu(...) shows calls what an item's onClick, its own onClick and its onClose do`)
  }
  if (typeof value === 'function' && name === 'Button') {
    throw new TypeError(`${where} has a function "${key}", and nobody calls it there: \`await player.ask({ title, buttons })\` calls a button's onClick, and gives the number of the button`)
  }
  // (`spawnNpc(at, { name: 'Bob', onClick() { ... } })`)
  const besides = name === 'Npc' ? 'onInteractEntity(player, entity, hand) { ... }, and who always stands there can have it: npcs: { bob: { at: [0, 64, 0], onClick(player) { ... } } }' : 'onJoin(player) { ... }'
  if (typeof value === 'function') throw new TypeError(`${where} has a function "${key}", and nobody calls it there: events stand beside the plugin's name, such as ${besides}`)
  const own = name === 'Button' ? (/^(image|icon|img|texture|item)/i.test(key) ? 'picture' : 'text') : calledHere(name, key)
  // (Most of what an item can have is in its components.)
  if (isObject(own)) {
    const [[field, value]] = name === 'ItemStack' ? [['components', own]] : Object.entries(own)
    throw new TypeError(`${where} has "${key}", which means nothing there: did you mean ${field}: ${JSON.stringify(value)}?`)
  }
  if (own?.includes(' ')) throw new TypeError(`${where} has "${key}", which means nothing there: ${own}`)
  const [meant] = own ? [own] : close(key, Object.keys(fields))
  throw new TypeError(`${where} has "${key}", which means nothing there: ${meant ? `did you mean ${meant}? It` : 'it'} can have ${Object.keys(fields).join(', ')}`)
}
// Where words can stand that have colours: a message, a title, the name of an item, a line under it.
const ofWords = /\b(message|title|subtitle|name|displayName|lore|text|label|description|body|prefix|suffix|motd|lines|reason|header|footer|hover|pages|placeholder)(\[\d+\])?$/
// Colours by their names: those of the chat, and the dyes' for what the chat does not have.
const colours = {
  black: 0x000000, darkblue: 0x0000aa, darkgreen: 0x00aa00, darkaqua: 0x00aaaa, darkred: 0xaa0000, darkpurple: 0xaa00aa, gold: 0xffaa00, gray: 0xaaaaaa, darkgray: 0x555555,
  blue: 0x5555ff, green: 0x55ff55, aqua: 0x55ffff, red: 0xff5555, lightpurple: 0xff55ff, yellow: 0xffff55, white: 0xffffff,
  orange: 0xf9801d, magenta: 0xc74ebd, lightblue: 0x3ab3da, lime: 0x80c71f, pink: 0xf38baa, lightgray: 0x9d9d97, cyan: 0x169c9c, purple: 0x8932b8, brown: 0x835432,
}
// What is dyed is as red as that dye.
const dyes = { black: 0x1d1d21, blue: 0x3c44aa, green: 0x5e7c16, red: 0xb02e26, yellow: 0xfed83d, white: 0xf9fffe, gray: 0x474f52 }
/** `'#ff8800'`, `'gold'` and `'light blue'` as the number of that colour. Undefined: it is none. */
function colourOf(value, first = {}) {
  if (typeof value !== 'string') return undefined
  if (/^#[0-9a-f]{6}$/i.test(value)) return parseInt(value.slice(1), 16)
  const name = value.toLowerCase().replace(/[-_ ]/g, '').replace('grey', 'gray')
  return [first, colours].find(all => Object.hasOwn(all, name))?.[name]
}
/** `value` where an item's component is written like `sample`: `0xff0000`, `{ potion: 'strength' }`. Undefined: it is something else. */
function asSample(sample, value) {
  if (Array.isArray(sample)) return Array.isArray(value) ? value : isObject(value) || isObject(sample[0]) ? undefined : [value]
  if (!isObject(sample)) return typeof sample === 'number' && /^#[0-9a-f]{6}$/i.test(value) ? colourOf(value) : typeof value === typeof sample ? value : undefined
  if (isPlain(value)) return value
  const [[only, inner] = [], ...more] = Object.entries(sample)
  if (only === undefined) return value === true ? {} : undefined
  const own = more.length || (Array.isArray(inner) && typeof inner[0] !== typeof value) ? undefined : asSample(inner, value)
  return own === undefined ? undefined : { [only]: own }
}
/** `{ id: 'leather_boots', color: '#ff0000', unbreakable: true }`: most of what an item can have is in its components, and can stand beside the rest. */
function withComponents(item, of) {
  let [out, own] = [item, {}]
  for (const [key, value] of Object.entries(item)) {
    const sample = Object.hasOwn(of, key) || value === undefined ? undefined : calledHere('ItemStack', key)
    if (!isObject(sample)) continue
    const [[component, like]] = Object.entries(sample)
    // (Data of its own has names. What other servers call flags and textures is something else here.)
    const other = component === 'custom_data' ? !isPlain(value) : (isObject(like) && 'hidden_components' in like) || key === 'texture'
    const is = other ? undefined : asSample(like, component === 'dyed_color' ? (colourOf(value, dyes) ?? value) : value)
    if (is === undefined && !(component === 'unbreakable' && value === false)) continue
    if (out === item) out = { ...item }
    delete out[key]
    if (is !== undefined) own[`minecraft:${component}`] = is
  }
  if (out === item || !Object.keys(own).length) return out
  const has = out.components
  out.components = typeof has === 'string' ? `{${[has.trim().slice(1, -1), inData(own).slice(1, -1)].filter(Boolean).join()}}` : { ...has, ...own }
  return out
}
// A number that stands for a player or another entity, as the names of these say.
const people = { player: 'findPlayer', viewer: 'findPlayer', only: 'findPlayer' }
const entities = ['attacker', 'entity', 'id', 'ignore', 'owner', 'shooter', 'target', 'vehicle', 'who']
const slots = ': 0 to 8 are the hotbar (server.heldSlot(player) is in the hand), 9 to 35 the rest, 36 to 39 the armor from the feet to the head, 40 the other hand'
const lastOf = where => where?.slice(where.lastIndexOf(' ') + 1).replace(/\[\d+\]$/, '')
const isWho = (where, name = lastOf(where) ?? '') => Object.hasOwn(people, name) || entities.includes(name)
/** Who writes `'@a'` as in a command, or `'all'`. */
const toAll = value =>
  /^(@a|all|everyone|everybody|\*)$/i.test(value) ? 'for (const player of server.onlinePlayers()) ... goes through all of them' : /^@[a-z]/.test(value) ? `server.select(${shown(value)}, at) says whom it means` : undefined
/** What belongs where a number does: `giveItem: player` is a player. */
function numbered(where, value, least, most) {
  const name = lastOf(where)
  const player = Object.hasOwn(people, name ?? '') || where?.startsWith('getPlayer: id')
  if (typeof value === 'number' || (!player && !entities.includes(name))) return `a whole number from ${least} to ${most}`
  const wanted = player ? 'a player or its id' : 'an entity or its id'
  if (Array.isArray(value)) return `${wanted}, and one at a time: for (const one of those) ...`
  if (typeof value !== 'string') return wanted
  if (toAll(value)) return `${wanted}: ${toAll(value)}`
  const uuid = /^[0-9a-f]{8}-[0-9a-f-]{27}$/i.test(value)
  if (uuid && where.startsWith('statistic:')) return `${wanted}: server.statisticOf(uuid, ...) says it of anybody by their UUID`
  const each = player && !uuid && name !== 'only' && !where.startsWith('getPlayer') ? `. And ${where.split(':')[0]} is for one of them: for (const player of server.onlinePlayers()) ... goes through all` : ''
  return `${wanted}: ask server.${uuid ? (player ? 'playerByUuid' : 'entityByUuid') : 'findPlayer'}(...) for it${each}`
}
const some = names => (names.length > 12 ? `${names.slice(0, 12).join(', ')}...` : names.join(', '))

// Types that take more than their own fields: `'minecraft:diamond'` is one diamond, a place in the
// world is in some block, a player or an entity is where it was seen, and `[1, 64, 3]` is a place.
// (Those of `loose` may have fields that mean nothing for them.)
const itself = value => value
export const asPlace = value => {
  if (Array.isArray(value)) return value.length === 3 || value.length === 4 ? { x: value[0], y: value[1], z: value[2], dimension: value[3] } : value
  return isObject(value) && value.x === undefined && isObject(value.location) && !Array.isArray(value.location) ? value.location : value
}
// What has no `displayName` is called as its `name` says: `ruby_ore` is a Ruby Ore.
const titled = value => {
  // `{ id: 'ruby', name: 'Ruby' }`: the name is what players see then.
  if (isPlain(value) && typeof value.id === 'string') {
    const { id, name, ...rest } = value
    value = { displayName: name, ...rest, name: id }
  }
  if (!isObject(value) || typeof value.name !== 'string' || value.displayName !== undefined) return value
  return { ...value, displayName: value.name.replaceAll('_', ' ').replace(/(^| )[a-z]/g, c => c.toUpperCase()) }
}
// All that is to be said of an item can stand beside each other. (`rarity: 'rare'` and `lore` are some of its `traits`.)
const asItem = value => {
  let item = titled(value)
  if (isPlain(item)) {
    if (isPlain(item.armor) && item.armour === undefined) {
      const { armor, ...rest } = item
      item = { ...rest, armour: armor }
    }
    // `tool: 'pickaxe'`
    for (const [part, must] of [['tool', 'kind'], ['armour', 'piece']]) if (typeof item[part] === 'string') item = { ...item, [part]: { [must]: item[part] } }
    // (What wears down is a tool as soon as anything else of it is one.)
    const wears = ['maxDurability', 'maxDamage', 'uses'].find(key => item[key] !== undefined && item.durability === undefined)
    if (wears) {
      const { [wears]: durability, ...rest } = item
      item = { ...rest, durability }
    }
    item = inParts('CustomItem', placed('CustomItem', item))
    if (typeof item.durability === 'number' && !['tool', 'armour', 'held', 'shield', 'food', 'behaviour'].some(part => item[part] !== undefined)) {
      const { durability, ...rest } = item
      item = { ...rest, held: { durability, speed: 1 } }
    }
  }
  const beside = isPlain(item) ? Object.keys(item).filter(key => key === 'lore' || Object.hasOwn(types.ItemTraits[1], key)) : []
  if (!beside.length) return item
  const rest = { ...item, traits: { ...item.traits } }
  for (const key of beside) {
    rest.traits[key === 'lore' ? 'description' : key] = item[key]
    delete rest[key]
  }
  return rest
}
// `textures: { top: 'a', side: 'b' }` of a block, and `texture: { ... }`: each side has a name of its own.
const asBlock = value => {
  let block = titled(value)
  if (!isPlain(block)) return block
  const sides = [block.textures, block.texture].find(one => isPlain(one) && !(one instanceof Uint8Array))
  if (sides && Object.keys(sides).every(side => ['all', 'side', 'sides', 'top', 'bottom', 'front', 'back', 'left', 'right', 'north', 'south', 'east', 'west', 'up', 'down', 'end'].includes(side))) {
    const { textures, texture, ...rest } = block
    const { all, end, side = all, sides: around = side, up = all ?? end, down = all ?? end, top = up, bottom = down, front, north = front, back, south = back, left, west = left, right, east = right } = sides
    const [first] = [around, north, south, west, east, top, bottom].filter(one => one !== undefined)
    block = { texture: first, top, bottom, front: north, back: south, left: west, right: east, ...rest }
  }
  return placed('CustomBlock', block)
}
/** `count: 2` or `count: [1, 3]` of what drops is its least and its most. */
const amounts = (least, most) => value => {
  if (!isPlain(value)) return value
  const { count, amount = count, ...rest } = value
  if (amount === undefined || Object.hasOwn(value, least)) return value
  const [from, to = from] = isPlain(amount) ? [amount.min, amount.max] : [amount].flat()
  return { ...rest, [least]: from, [most]: to }
}
const inEntry = amounts('minCount', 'maxCount')
// A button can have its picture beside it: `{ text: 'Sword', picture: 'iron_sword' }`.
const withPictures = (form, where) => {
  if (!Array.isArray(form?.buttons) || !form.buttons.some(isPlain)) return form
  const buttons = form.buttons.map((button, i) => {
    if (!isPlain(button)) return { text: button }
    const odd = Object.keys(button).find(key => key !== 'text' && key !== 'picture')
    if (odd !== undefined) notThere(where === null ? null : nth(inside(where, 'buttons'), i), odd, { text: 1, picture: 1 }, 'Button', button[odd])
    return button
  })
  return { ...form, buttons: buttons.map(({ text }) => text), pictures: buttons.map(({ picture }, i) => picture ?? form.pictures?.[i]) }
}
/** `{ slot: 4, item: 'bread', count: 3, name: 'Lunch' }`: what more there is to say of the item can stand beside it. */
const besideItem = ({ slot, item, onClick, ...more }) => (Object.keys(more).length ? { item: withMore(item, more) } : {})
/** An item with what else is said of it beside it: `giveItem(player, stack, { lore: 'Mine' })`, `giveItem(player, stack, 3)`. */
export const withMore = (item, more) => {
  if (typeof item !== 'string' && !isPlain(item)) return item
  return { ...(typeof item === 'string' ? { id: item } : item), ...(typeof more === 'number' ? { count: more } : more) }
}
/** The items of a menu with their slots: those without a `slot` lie in a row, each where it stands in the list. */
export const inSlots = items =>
  items.flatMap((one, i) => {
    if (one === undefined || one === null) return []
    if (typeof one === 'string') return { slot: i, item: one }
    if (Array.isArray(one)) return { slot: one[0], item: one[1] }
    if (!isPlain(one)) return one
    if (one.item !== undefined) return { slot: one.slot ?? i, item: one.item, ...(one.onClick === undefined ? {} : { onClick: one.onClick }), ...besideItem(one) }
    const { slot = i, ...item } = one
    return { slot, item }
  })
/** Those that go by their slots: `{ 4: { item: 'bread', name: 'Lunch', onClick } }` is `{ 4: { id: 'bread', ... } }`. */
export const bySlots = items => {
  if (!isPlain(items) || items.item !== undefined) return items
  const stack = one => {
    if (!isPlain(one) || !(typeof one.item === 'string' || isPlain(one.item)) || one.id !== undefined) return one
    const { item, ...more } = one
    return withMore(item, more)
  }
  return Object.fromEntries(Object.entries(items).map(([slot, one]) => [slot, stack(one)]))
}
// (A menu has as many rows as it needs.)
const withSlots = menu => {
  if (!isObject(menu)) return menu
  const items = Array.isArray(menu.items) ? inSlots(menu.items) : bySlots(menu.items)
  if (menu.rows !== undefined && menu.open !== true) return items === menu.items ? menu : { ...menu, items }
  const named = isObject(items) && !Array.isArray(items) && items.item === undefined ? (items instanceof Map ? [...items.keys()] : Object.keys(items)) : []
  const slots = [items, menu.open].flat().map(one => (typeof one === 'number' ? one : one?.slot)).concat(named).map(Number).filter(slot => slot >= 0)
  const { rows = Math.floor(slots.reduce((a, b) => Math.max(a, b), 0) / 9) + 1 } = menu
  // (`open: true`: all that hold none of its items.)
  const open = menu.open === true ? { open: Array.from({ length: rows > 0 && rows <= 6 ? rows * 9 : 0 }, (_, i) => i).filter(i => !slots.includes(i)) } : {}
  return { ...menu, items, rows, ...open }
}
/** Where a camera at `at` looks if it looks at `to`: `{ at: [0, 80, 0], lookAt: player }`. */
function towards(at, to) {
  const [from, there] = [asPlace(at), asPlace(to)]
  if (![from?.x, from?.y, from?.z, there?.x, there?.y, there?.z].every(n => typeof n === 'number')) return at
  const [dx, dy, dz] = [there.x - from.x, there.y - from.y, there.z - from.z]
  return { ...from, dimension: from.dimension ?? there.dimension, yaw: (Math.atan2(-dx, dz) * 180) / Math.PI, pitch: (Math.atan2(-dy, Math.hypot(dx, dz)) * 180) / Math.PI }
}
/** Whom a mob follows or defends goes by their UUID, and whoever has them has that. */
const uuidOf = one => ((isObject(one) || typeof one === 'number') && one.uuid) || one
const alsoTakes = {
  // (`{ follow: player }` is `{ follow: { whom: player.uuid } }`.)
  FollowTask: value => (uuidOf(value) !== value ? { whom: uuidOf(value) } : isPlain(value) && value.whom ? { ...value, whom: uuidOf(value.whom) } : value),
  Fighter: value => (isPlain(value) && value.defends ? { ...value, defends: uuidOf(value.defends) } : value),
  ItemMenu: withSlots,
  OpenSlot: value => (typeof value === 'number' ? { slot: value } : value),
  ButtonForm: withPictures,
  CustomItem: asItem, CustomBlock: asBlock, CustomMob: value => placed('CustomMob', titled(value)), CustomEnchantment: titled,
  BlockDrop: amounts('min', 'max'), LootEntry: inEntry,
  // `{ item: 'diamond', chance: 0.1, count: [1, 2] }` is all of a pool.
  LootPool: value => {
    if (!isPlain(value) || value.item === undefined) return value
    const { item, weight, minCount, maxCount, count, amount, ...pool } = value
    const entry = inEntry(Object.fromEntries(Object.entries({ item, weight, minCount, maxCount, count: count ?? amount }).filter(([, own]) => own !== undefined)))
    return { ...pool, entries: [entry] }
  },
  CustomRecipe: asRecipe,
  BlockPos: asPlace, Location: asPlace, Vec3: asPlace,
  // (`setFlight(player, true)`)
  Flight: value => (typeof value === 'boolean' ? { allowed: value } : value),
  CameraShot: value => {
    if (!isPlain(value) || value.lookAt === undefined) return value
    const { lookAt, ...shot } = value
    return { ...shot, at: towards(shot.at, lookAt) }
  },
  // `center: [0, 0]`, or a place.
  Border: value => {
    if (!isPlain(value) || value.center === undefined) return value
    const { center, ...border } = value
    const { x, z } = Array.isArray(center) ? { x: center[0], z: center.at(-1) } : (asPlace(center) ?? {})
    return typeof x === 'number' && typeof z === 'number' ? { centerX: x, centerZ: z, ...border } : value
  },
  // (It is drawn in the dimension its place is in.)
  Drawing: value => (isObject(value) && value.dimension === undefined ? { ...value, dimension: asPlace(value.at)?.dimension ?? 'overworld' } : value),
}
const loose = new Set(['BlockPos', 'Location', 'Vec3'])

// A dimension can be given by its id, with `minecraft:` left out or not. (server.js says which there are.)
const vanilla = { 'minecraft:overworld': 'overworld', 'minecraft:the_nether': 'nether', 'minecraft:the_end': 'the-end' }
export const known = { dimensions: () => [], things: new Map(), skins: undefined }
/** An item with its whole id, as the server tells of it: `minecraft:bread`. (run.js puts the plugin's own things there.) */
export const inFull = item => item && (item.id.includes(':') ? item : { ...item, id: known.things.get(item.id) ?? `minecraft:${item.id}` })
const byId = {
  Dimension: name => {
    const id = name.includes(':') ? name : `minecraft:${name}`
    if (vanilla[id]) return vanilla[id]
    const all = known.dimensions()
    // `'arena'` is `mygame:arena`, if no other is called so.
    const [own, ...more] = all.filter(d => d.id.endsWith(`:${name}`))
    return (all.find(d => d.id === id) ?? (more.length ? undefined : own))?.dimension
  },
}
// What a block drops, and what is left of an item, can be named as it is: `drops: 'ruby'`, `leaves: 'bowl'`.
const asNamed = {
  BlockDrops: value => {
    if (Array.isArray(value) || Array.isArray(value?.items)) return { several: value.items ?? value }
    return typeof value === 'string' ? { items: value } : value
  },
  ButtonPicture: value => (typeof value === 'string' ? { item: value } : value),
  // `player.hidePlayer('staff.vanish')`, `player.hidePlayer({ only: [friend] })`
  Viewers: value => (typeof value === 'string' ? { 'with-permission': value } : value.only === undefined ? value : { only: [value.only].flat().map(one => (isObject(one) && one.uuid) || one) }),
  Leftover: value => (typeof value === 'string' ? { item: value } : value),
  // `skin: 'Steve'` is a player's, unless the plugin has one of that name.
  NpcSkin: value => (typeof value === 'string' && known.skins ? { [value.includes(':') || known.skins.has(value) ? 'custom' : 'player']: value } : value),
  // `ground: 'flat'` is a superflat world, `ground: 'overworld'` land like there.
  WorldGround: value => {
    if (value === 'flat') return { flat: [{ block: 'bedrock', height: 1 }, { block: 'dirt', height: 2 }, { block: 'grass_block', height: 1 }] }
    if (typeof value !== 'string') return value
    return /^(void|nothing)$/.test(value) ? 'empty' : { like: value === 'normal' ? 'overworld' : value }
  },
}
/** The id of a dimension: `minecraft:the_nether`. */
export function dimensionId(of) {
  const { tag, val } = convert('Dimension', of, 'dimensionId: dimension')
  const own = Object.keys(vanilla).find(id => vanilla[id] === tag)
  return own ?? known.dimensions().find(d => d.dimension.val === val)?.id ?? 'minecraft:overworld'
}
// What others call the rows of a form.
const rows = {
  FormField: { input: 'text', 'text-input': 'text', 'text-field': 'text', string: 'text', checkbox: 'toggle', switch: 'toggle', boolean: 'toggle', select: 'dropdown', choice: 'dropdown', number: 'slider', range: 'slider', paragraph: 'label', header: 'label' },
}
// (`default: 'Spam'` is one of the `options`.)
const inRow = ({ default: initial, ...row }) => {
  const at = Array.isArray(row.options) ? row.options.indexOf(initial) : -1
  return initial === undefined ? row : { initial: at < 0 ? initial : at, ...row }
}
// (`spread: 1` is as wide each way.)
const isSpread = (type, where) => type === 'Vec3' && where !== null && /\bspread$/.test(where)
// A number that was typed somewhere is a text (`heal({ player }, amount)`). Before anybody says so, it may be another thing.
const isColour = where => /color$/i.test(where ?? '')
const typed = (value, where) => {
  if (where === null || typeof value !== 'string') return value
  // (`color: '#ff8800'`, `color: 'gold'`)
  if (isColour(where)) return colourOf(value) ?? value
  return /^\s*[-+]?(\d+\.?\d*|\.\d+)\s*$/.test(value) ? Number(value) : value
}
const floor = (value, where) => ((value = typed(value, where)), typeof value === 'number' ? Math.floor(value) : value)

/** `Creative` is `creative`, `mainHand` and `MAIN_HAND` are `main-hand`. */
const spelled = word => word.replace(/([a-z])([A-Z])/g, '$1-$2').replace(/[_ ]/g, '-').toLowerCase()

const kinds = {
  record(name, of) {
    const fields = Object.entries(of).map(([field, [type, left]]) => {
      const to = converter(type)
      return { field, left, to: name === 'BlockPos' && type === 's32' ? (value, where) => to(floor(value, where), where) : to }
    })
    const [first, strict] = [alsoTakes[name] ?? itself, !loose.has(name)]
    // What needs nothing but a name or a text can be just that: `'diamond'` is one diamond, `'sharpness'` its level I.
    const must = fields.filter(({ field, left }) => left === undefined && of[field][0][0] !== 'option')
    const only = must.length === 1 && of[must[0].field][0] === 'string' ? must[0].field : null
    // `food: { ... }` of an item is its `behaviour: { food: { ... } }`.
    const short = speaks[name]
    const cases = short ? types[of[short][0]][1] : {}
    // `color` and `colour` are the same, whichever it is here.
    const dyed = [['color', 'colour'], ['colour', 'color']].find(([own]) => Object.hasOwn(of, own))
    const inFull = (value, where) => {
      const [key, more] = Object.keys(value).filter(key => !Object.hasOwn(of, key) && Object.hasOwn(cases, key) && cases[key] !== null)
      if (key === undefined) return value
      if (more !== undefined) throw where === null ? again : new TypeError(`${where} has "${key}" and "${more}": only one of them can be its ${short}`)
      const { [key]: own, ...rest } = value
      return { ...rest, [short]: { [key]: own } }
    }
    return (given, where) => {
      let value = typeof given === 'number' && isSpread(name, where) ? { x: given, y: given, z: given } : only && typeof given === 'string' ? { [only]: given } : first(given, where)
      if (!isObject(value) || Array.isArray(value)) {
        // (`setNameTag(player, '[VIP] ')`)
        const [one, [ofOne] = []] = Object.entries(of)[0] ?? []
        const meant = typeof value === 'string' && (ofOne === 'string' || (types[ofOne]?.[0] === 'enum' && types[ofOne][1].includes(spelled(value)))) ? `: did you mean { ${one}: ${shown(value)} }?` : ''
        // (`server.explode(server.highestBlock(at), 4)`)
        const isHeight = typeof value === 'number' && ['BlockPos', 'Location'].includes(name)
        wrong(where, isHeight ? `a place: that would be { ...at, y: ${value} }` : `an object with ${some(Object.keys(of))}${meant}`, value)
      }
      if (short && value[short] === undefined) value = inFull(value, where)
      if (name === 'ItemStack') value = withComponents(value, of)
      if (dyed && value[dyed[0]] === undefined && value[dyed[1]] !== undefined) {
        const { [dyed[1]]: color, ...rest } = value
        value = { ...rest, [dyed[0]]: color }
      }
      // (Who wrote `ticks` for `duration` is told of that, and not that `duration` is missing.)
      const out = {}
      const filled = (field, left) => (value[field] !== undefined || left === undefined ? value[field] : left?.sameAs ? value[left.sameAs] : left)
      if (where === null) for (const { field, left, to } of fields) out[field] = to(filled(field, left), null)
      else
        together((tell, wrong) => {
          if (strict) for (const key in value) if (!Object.hasOwn(of, key) && value[key] !== undefined) tell(() => notThere(where, key, of, name, value[key]))
          const odd = wrong.length > 0
          for (const { field, left, to } of fields) {
            const own = filled(field, left)
            if (own !== undefined || !odd) tell(() => void (out[field] = to(own, inside(where, field))))
          }
        })
      if (strict) for (const key in value) if (!(key in out) && value[key] !== undefined) notThere(where, key, of, name)
      // (Somewhere else than meant would be worse than nothing.)
      if (!strict && 'dimension' in out && value.world !== undefined) notThere(where, 'world', of)
      return out
    }
  },
  variant(name, cases) {
    // `{ type: 'dropdown', label: 'Why?', options: ['Spam'] }`: which of them it is stands beside what it has.
    const byType = ({ type, ...rest }) => {
      if (typeof type !== 'string') return undefined
      const tag = all.has(spelled(type)) ? spelled(type) : rows[name]?.[spelled(type)]
      if (tag === undefined) return undefined
      if (types[cases[tag]]?.[0] === 'record') return { tag, val: name === 'FormField' ? inRow(rest) : rest }
      const [only, ...more] = Object.values(rest)
      return { tag, val: more.length ? rest : only }
    }
    const all = new Map(Object.entries(cases).map(([tag, type]) => [tag, type === null ? null : converter(type)]))
    const wanted = `one of ${some(Object.keys(cases))}${byId[name] ? ' or the id of a dimension there is' : ''}`
    // `skin: 'Steve'` may be a player's or one of the plugin's own. (Where those are not known here.)
    const ofText = Object.keys(cases).filter(tag => cases[tag] === 'string')
    const hint = value => (typeof value === 'string' && ofText.length ? `${wanted}: did you mean ${ofText.map(tag => `{ ${tag}: ${shown(value)} }`).join(' or ')}?` : wanted)
    // `{ title, buttons }` can only be a form with buttons.
    const records = Object.entries(cases).flatMap(([tag, type]) => (types[type]?.[0] === 'record' ? [[tag, types[type][1]]] : []))
    const speaksFor = value => {
      const said = Object.keys(value).filter(key => value[key] !== undefined)
      const fits = records.filter(([, of]) => said.length && said.every(key => Object.hasOwn(of, key)))
      return fits.length === 1 ? { tag: fits[0][0], val: value } : undefined
    }
    // (What is most like `{ title, content, buttons }` is told what is wrong with it.)
    const mostLike = value => {
      const shared = ([tag, of]) => [Object.keys(value).filter(key => Object.hasOwn(of, key)).length, tag]
      const [[most, tag] = [0], [next] = [0]] = records.map(shared).sort(([a], [b]) => b - a)
      return most > next ? { tag, val: value } : undefined
    }
    return (given, where) => {
      let value = given
      if (typeof given === 'string' && all.get(given) !== null) value = all.get(spelled(given)) === null ? spelled(given) : ((byId[name] ?? asNamed[name])?.(given) ?? given)
      else if (isObject(given) && given.tag === undefined) value = asNamed[name]?.(given) ?? byType(given) ?? given
      let [tag, val] = [value, undefined]
      if (isObject(value)) {
        ;({ tag, val } = value)
        if (tag === undefined) {
          const [key, ...more] = Object.keys(value)
          if (key !== undefined && !more.length && all.has(spelled(key))) [tag, val] = [spelled(key), value[key]]
          else ({ tag, val } = speaksFor(value) ?? mostLike(value) ?? (typeof value.type === 'string' ? wrong(inside(where, 'type'), wanted, value.type) : wrong(where, wanted, value)))
        }
      }
      const to = all.get(tag)
      if (to === undefined) wrong(where, hint(value), value)
      return to === null ? { tag } : { tag, val: to(val, inside(where, tag)) }
    }
  },
  enum(name, cases) {
    // (What the slots of armour and the hands are called elsewhere.)
    if (name === 'ArmourPiece') return (value, where) => (cases.includes(value) ? value : ({ head: 'helmet', chest: 'chestplate', legs: 'leggings', feet: 'boots' }[value] ?? wrong(where, `one of ${cases.join(', ')}`, value)))
    const worn = { hand: 'main-hand', mainhand: 'main-hand', offhand: 'off-hand', helmet: 'head', chestplate: 'chest', leggings: 'legs', boots: 'feet' }
    // (`turn: 90`: so many degrees clockwise.)
    const turned = name === 'TemplateTurn' ? value => (/^-?\d+$/.test(value) ? ['none', 'right', 'around', 'left'][(((value / 90) % 4) + 4) % 4] : undefined) : () => undefined
    return (value, where) => {
      if (cases.includes(value)) return value
      if (turned(value)) return turned(value)
      const meant = typeof value === 'string' ? spelled(value) : undefined
      // (`notched_10` is `notched10`.)
      const also = Object.hasOwn(worn, meant ?? '') ? worn[meant] : cases.find(name => name === meant?.replaceAll('-', ''))
      return cases.includes(meant) ? meant : cases.includes(also) ? also : wrong(where, `one of ${cases.join(', ')}`, value)
    }
  },
  flags(name, flags) {
    return (value, where) => {
      const set = Array.isArray(value) || typeof value === 'string' ? Object.fromEntries([value].flat().map(flag => [flag, true])) : value
      if (!isObject(set)) wrong(where, `a list of ${flags.join(', ')}`, value)
      for (const key in set) if (!flags.includes(key)) wrong(where, `one of ${flags.join(', ')}`, key)
      return Object.fromEntries(flags.map(flag => [flag, Boolean(set[flag])]))
    }
  },
}

// Arrays of numbers that can only hold what the list takes: they go over as they are.
const arrays = { u16: Uint16Array, s16: Int16Array, u32: Uint32Array, s32: Int32Array, u64: BigUint64Array, s64: BigInt64Array }

/** Each of them, and all that is wrong with them. */
const all = (list, each) => {
  const out = []
  together(tell => list.forEach((one, i) => tell(() => void (out[i] = each(one, i)))))
  return out
}

// How likely or how often something is can stand in it, and is 1 when it does not:
// `{ id: 'speed', duration: '10s', chance: 0.5 }` for `[{ id: 'speed', duration: 200 }, 0.5]`.
const shareOf = of => (of[0] === 'tuple' && of.length === 3 && Object.hasOwn(types, of[1]) && { f32: 'chance', u32: 'weight' }[of[2]]) || null

const lists = {
  list([, of]) {
    const to = converter(of)
    const fits = Object.hasOwn(arrays, of) ? arrays[of] : null
    // Pairs of a name and something can be an object or a map.
    const share = shareOf(of)
    const pairs = of[0] === 'tuple' && of.length === 3 && !share
    // One alone is a list of one: `lore: 'Shiny'`.
    const alone = value => (of === 'string' || share || Object.hasOwn(types, of)) && (typeof value === 'string' || isPlain(value))
    // What has a name or a number and one thing more can be an object, too: `{ sharpness: 5 }`, `{ 0: 'diamond' }`.
    const [first, second, ...more] = types[of]?.[0] === 'record' ? Object.entries(types[of][1]) : []
    const named = second && !more.length && ['string', 'u32'].includes(first[1][0])
    const byName = value => named && isPlain(value) && !Object.hasOwn(value, first[0]) && !Object.hasOwn(value, second[0])
    // Slots, some of them empty: `{ 0: 'iron_sword', 39: 'iron_helmet' }`, and `list[39] = 'iron_helmet'` has none before it.
    const slots = of[0] === 'option'
    const byNumber = value => slots && isPlain(value) && Object.keys(value).every(name => /^\d{1,3}$/.test(name))
    // What has a name and more to it can stand under its name, as commands do: `items: { ruby: { texture } }`.
    const isNamed = first?.[0] === 'name' && first[1][0] === 'string' && more.length > 0
    // (`items: { ruby: 'item/emerald' }`)
    const sole = { CustomItem: 'texture', CustomBlock: 'texture', CustomSound: 'files' }[of]
    const underNames = value =>
      isNamed && isPlain(value) && typeof value.name !== 'string' && Object.keys(value).some(name => !Object.hasOwn(types[of][1], name)) &&
      Object.values(value).every(one => isPlain(one) || (sole && (typeof one === 'string' || one instanceof Uint8Array)))
    const nameOf = name => (first[1][0] === 'u32' && /^\d+$/.test(name) ? Number(name) : name)
    return (value, where) => {
      if (fits && value instanceof fits) return value
      if (byNumber(value)) value = Object.assign([], value)
      if (underNames(value)) {
        const each = ([name, it]) => to({ [['CustomItem', 'CustomBlock', 'CustomMob', 'CustomEnchantment'].includes(of) ? 'id' : 'name']: name, ...(isPlain(it) ? it : { [sole]: it }) }, inside(where, name))
        return where === null ? Object.entries(value).map(each) : all(Object.entries(value), each)
      }
      // (`icons: { coin: { texture: 'gold_nugget' } }` as well, as items have it.)
      if (byName(value)) value = Object.entries(value).map(([name, it]) => [nameOf(name), isPlain(it) && Object.keys(it).join() === second[0] ? it[second[0]] : it])
      if (pairs && !Array.isArray(value)) value = value instanceof Map ? [...value] : isPlain(value) ? Object.entries(value) : value
      if (of === 'bytes' && (value instanceof ArrayBuffer || ArrayBuffer.isView(value) || typeof value === 'string')) value = [value]
      if (ArrayBuffer.isView(value) || value instanceof Set) value = [...value]
      else if (alone(value)) value = [value]
      if (!Array.isArray(value)) wrong(where, 'a list', value)
      if (slots) value = Array.from(value)
      const each = (item, i) => to(named && Array.isArray(item) && item.length === 2 ? { [first[0]]: item[0], [second[0]]: item[1] } : item, nth(where, i))
      return where === null ? value.map(each) : all(value, each)
    }
  },
  time([, of]) {
    const to = converter(of)
    // (An effect that never runs out: `-1` in the game.)
    const endless = value => of === 's32' && (value === Infinity || /^(infinite|infinity|forever|permanent)$/i.test(value))
    const wanted = `a number of ticks or ${aTime}${of === 's32' ? ", or 'infinite'" : ''}`
    return (value, where) => to(endless(value) ? -1 : typeof value === 'string' ? (inTicks(value) ?? wrong(where, wanted, value)) : value, where)
  },
  option([, of]) {
    const to = converter(of)
    return (value, where) => (value === undefined || value === null ? undefined : to(value, where))
  },
  tuple([, ...of]) {
    const all = of.map(converter)
    const share = shareOf(['tuple', ...of])
    return (value, where) => {
      if (share && !Array.isArray(value)) {
        const { [share]: much = 1, ...it } = isObject(value) ? value : {}
        return [all[0](isObject(value) ? it : value, where), all[1](much, inside(where, share))]
      }
      if (!Array.isArray(value) || value.length !== all.length) wrong(where, `a list of ${all.length}`, value)
      return all.map((to, i) => to(value[i], nth(where, i)))
    }
  },
  result([, ok, err]) {
    const to = { ok: ok && converter(ok), err: err && converter(err) }
    return (value, where) => {
      if (!isObject(value) || !Object.hasOwn(to, value.tag)) wrong(where, `{ tag: 'ok', val } or { tag: 'err', val }`, value)
      return { tag: value.tag, val: to[value.tag]?.(value.val, inside(where, 'val')) }
    }
  },
}

/** Data as the game writes it (SNBT), of what a plugin has as an object. (What is a text is taken to be some.) */
function inData(value) {
  if (typeof value === 'string') return JSON.stringify(value)
  if (typeof value === 'bigint' || (Number.isInteger(value) && Math.abs(value) > 0x7fffffff && Number.isSafeInteger(value))) return `${value}L`
  if (Array.isArray(value) || ArrayBuffer.isView(value)) return `[${[...value].filter(one => one != null).map(inData)}]`
  if (!isObject(value)) return String(value)
  return `{${Object.entries(value).filter(([, one]) => one != null).map(([name, one]) => `${JSON.stringify(name)}:${inData(one)}`)}}`
}

const float = (value, where) => {
  if (typeof value === 'bigint') return Number(value)
  value = typed(value, where)
  if (typeof value !== 'number' || Number.isNaN(value)) wrong(where, 'a number', value)
  return value
}
const longer = fits => (value, where) => {
  if (typeof value === 'number' && Number.isInteger(value)) value = BigInt(value)
  if (typeof value !== 'bigint' || fits(64, value) !== value) wrong(where, 'a whole number', value)
  return value
}
const simple = {
  ...Object.fromEntries(
    Object.entries(whole).map(([type, [least, most]]) => [
      type,
      (value, where) => {
        if (typeof value !== 'number') {
          // A player or an entity stands for its number.
          if (type === 's32' && isObject(value) && typeof value.id === 'number') value = value.id
          if (typeof value === 'bigint') value = Number(value)
          if (type !== 's32' || !isWho(where)) value = typed(value, where)
        }
        if (!Number.isInteger(value) || value < least || value > most) wrong(where, type === 's32' ? numbered(where, value, least, most) : isColour(where) ? "a colour: 'red', '#ff8800' or 0xff8800" : `a whole number from ${least} to ${most}${where === 'setSlot: slot' ? slots : ''}`, value)
        return value
      },
    ]),
  ),
  f32: float,
  f64: float,
  u64: longer(BigInt.asUintN),
  s64: longer(BigInt.asIntN),
  bool(value, where) {
    if (typeof value !== 'boolean') wrong(where, 'true or false', value)
    return value
  },
  string(value, where) {
    if (typeof value === 'string') return value
    if (['number', 'bigint', 'boolean'].includes(typeof value)) return String(value)
    // (A player is no text: some call has its values in another order.)
    if (isPlain(value) && typeof value.id === 'number' && typeof value.uuid === 'string' && !/(data|value|payload|details|body)$/i.test(where ?? '')) wrong(where, 'a text', value)
    // (`{ text: 'Hi', color: 'gold' }` is words, where words belong.)
    if (areWords(value)) {
      if (where === null) throw again
      if (ofWords.test(where)) return inCodes(value)
    }
    // Files of JSON are read as what they hold.
    if (isPlain(value) || Array.isArray(value)) return JSON.stringify(value)
    return wrong(where, 'a text', value)
  },
  snbt(value, where) {
    if (typeof value === 'string') return value
    return isPlain(value) ? inData(value) : wrong(where, "the game's data, as an object or a text", value)
  },
  char(value, where) {
    if (typeof value !== 'string' || [...value].length !== 1) wrong(where, 'one character', value)
    return value
  },
  bytes(value, where) {
    if (value instanceof Uint8Array) return value
    if (value instanceof ArrayBuffer) return new Uint8Array(value)
    if (ArrayBuffer.isView(value)) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
    if (typeof value === 'string') {
      if (/^[^\s{}<>]+\.(png|jpe?g|gif|webp|ogg|mp3|wav|nbt)$/i.test(value)) {
        // (Only what a plugin adds: a word to a web page may look like that.)
        if (where === null) throw again
        if (/^content\b/.test(where)) throw new TypeError(`${where} is "${value}", the name of a file: what is in it comes with \`import name from './${value.replace(/^\.?\//, '')}'\``)
      }
      return utf8(value)
    }
    if (Array.isArray(value) && value.every(byte => Number.isInteger(byte))) return Uint8Array.from(value)
    if (isPlain(value) || Array.isArray(value)) return utf8(JSON.stringify(value))
    return wrong(where, 'a file, as bytes or text', value)
  },
}

const made = new Map()
/** What makes a value into one of this type of `flint:tables`: `(value, where) => value`. */
function converter(type) {
  if (Array.isArray(type)) return lists[type[0]](type)
  if (Object.hasOwn(simple, type)) return simple[type]
  if (!made.has(type)) {
    if (!Object.hasOwn(types, type)) throw new Error(`the API has a type "${type}" that is not known here`)
    // (Types can hold themselves.)
    let to
    made.set(type, (value, where) => to(value, where))
    const [kind, of] = types[type]
    to = kinds[kind](type, of)
    made.set(type, to)
  }
  return made.get(type)
}

/**
 * @param type what the server takes, as `flint:tables` has it
 * @param value what the plugin gave
 * @param {string} where what the plugin would call it: `showForm: form.title`
 */
export const convert = (type, value, where) => converter(type)(value, where)

const asOne = { ItemStack: "{ id: 'diamond', count: 5 }", Effect: "{ id: 'speed', duration: '10s' }" }

/**
 * What a call takes from the `at`th value on, if an object there may name it: `sendTitle(player, 'Go!', { stay: '2s' })`.
 * (`undefined`: an object is itself something there.)
 */
function namedFrom(params, at) {
  let [param, type] = params[at]
  // (An entity has an `id`, too.)
  if (type === 's32' && (Object.hasOwn(people, param) || entities.includes(param))) return undefined
  while (type[0] === 'option' || type[0] === 'time') type = type[1]
  // (`playSound('block.bell.use', at, { only: player })`)
  if (param === 'only') return { names: [param], own: {}, only: false }
  if (Array.isArray(type) || type === 'snbt' || type === 'bytes') return undefined
  const names = params.slice(at).map(([param]) => param)
  const own = types[type]?.[1] ?? {}
  // (Where a number belongs, an object can mean nothing else.)
  return names.some(name => Object.hasOwn(own, name)) ? undefined : { names, own, only: names.length > 1 && type !== 'string' && !types[type] }
}

/** Whoever has a score or is on a team: a player by their name, other entities by their UUID, or any word. */
const holder = (value, where) => converter('string')(isObject(value) ? (Object.hasOwn(value, 'edition') ? value.name : value.uuid) ?? value : value, where)

/** Somebody by their name or UUID, or the player themselves. */
const person = (value, where) => converter('string')((isObject(value) && value.uuid) || value, where)

/** Whether a value of a call says who may see something, by their UUIDs: `setSeenBy(mob, [player])`. */
const areSeers = (param, type) => ['of', 'players'].includes(param) && String(type).endsWith('list,string')
/** Several of those, or one alone. */
const persons = (value, where) => (value === undefined || value === null ? undefined : (Array.isArray(value) ? value : [value]).map((one, i) => person(one, where && `${where}[${i}]`)))

/** Who alone hears or sees something: one, or several. */
const listeners = (value, where) => (value === undefined || value === null ? undefined : Array.isArray(value) ? value.map((one, i) => converter('s32')(one, where && `${where}[${i}]`)) : [converter('s32')(value, where)])

/** The levels of the log, and what else they are called. */
const levels = { trace: 'trace', debug: 'debug', info: 'info', warn: 'warn', warning: 'warn', error: 'error', err: 'error', severe: 'error', fatal: 'error' }

/** Makes all values of a call into what the call is said to take. */
export function converterOfAll(name, params) {
  const later = params.map((_, at) => namedFrom(params, at))
  const spread = values => {
    const [at, last] = [values.length - 1, values.at(-1)]
    if (!isPlain(last) || !later[at]) return values
    const [{ names, own, only }, said] = [later[at], Object.keys(last)]
    if (!(only || said.some(one => names.includes(one))) || said.some(one => Object.hasOwn(own, one))) return values
    const odd = said.find(one => !names.includes(one))
    // (`spawnNpc({ at: spawn, name: 'Bob', skin: 'Steve' })`: what it is like stands beside where.)
    const whole = kind === 'record' && names.includes(called) && last[called] === undefined && !calledHere(name, odd)
    if (odd !== undefined && whole) {
      const like = Object.fromEntries(Object.entries(last).filter(([key]) => !names.includes(key)))
      return [...values.slice(0, at), ...names.map(one => (one === called ? like : last[one]))]
    }
    if (odd !== undefined) {
      const [meant] = [calledHere(name, odd) ?? close(odd, names)].flat()
      throw new TypeError(`${name} takes no "${odd}": ${meant ? `did you mean ${meant}? What` : 'what'} can be named there is ${names.join(', ')}`)
    }
    return [...values.slice(0, at), ...names.map(one => last[one])]
  }
  const all = params.map(([param, type, left]) => ({ param, to: param === 'holder' ? holder : ['who', 'uuid'].includes(param) && type === 'string' && name !== 'ask' ? person : areSeers(param, type) ? persons : param === 'only' ? listeners : converter(type), left: left ?? undefined }))
  const names = params.map(p => p[0]).join(', ')
  // What the last value begins with can stand before the rest of it: `giveItem(player, 'bow', { count: 1, lore: 'Old' })`.
  const [called, lastType] = params.at(-1) ?? []
  const [kind, fields] = types[lastType?.[0] === 'option' ? lastType[1] : lastType] ?? []
  const [begins, [ofBegin] = []] = kind === 'record' ? Object.entries(fields)[0] : []
  // (`spawnNpc({ name: 'Bob', location: [0, 64, 0] })`)
  const placed = params.length === 2 && params[0][1] === 'Location' && kind === 'record'
  // (`setBlock(pos, 'oak_stairs', { facing: 'east' })` is `'oak_stairs[facing=east]'`.)
  const ofState = params.length > 1 && params.at(-1)[0] === 'block' && lastType === 'string'
  const asOneValue = values => {
    if (ofState && values.length === all.length + 1 && typeof values.at(-2) === 'string' && isPlain(values.at(-1))) {
      const said = Object.entries(values.at(-1)).map(([key, value]) => `${key}=${value}`)
      const [, block, more] = /^([^[]*)(?:\[(.*)\])?$/s.exec(values.at(-2)) ?? [, values.at(-2)]
      return [...values.slice(0, -2), said.length || more ? `${block}[${[more, ...said].filter(Boolean).join()}]` : block]
    }
    const at = placed && values.length === 1 && isPlain(values[0]) && ['at', 'location', 'position', 'pos'].find(key => values[0][key] !== undefined && !Object.hasOwn(fields, key))
    if (at) return (({ [at]: place, ...what }) => [place, what])(values[0])
    // (`addEffect(player, 'speed', '10s', 1)`)
    const [id, duration, amplifier, ...others] = lastType === 'Effect' ? values.slice(all.length - 1) : []
    if (typeof id === 'string' && duration !== undefined && !isObject(duration) && !others.length) return [...values.slice(0, all.length - 1), { id, duration, ...(amplifier !== undefined && { amplifier }) }]
    const [first, rest] = values.slice(-2)
    if (values.length === all.length + 1 && lastType === 'ItemStack' && isPlain(first) && (isPlain(rest) || typeof rest === 'number')) return [...values.slice(0, -2), withMore(first, rest)]
    if (values.length !== all.length + 1 || ofBegin !== 'string' || typeof first !== 'string') return values
    // (`giveItem(player, 'bread', 3)`)
    const more = isPlain(rest) ? rest : begins === 'id' && typeof typed(rest, name) === 'number' ? { count: rest } : undefined
    return more ? [...values.slice(0, -2), { [begins]: first, ...more }] : values
  }
  // (`dropItem(location, 'bread')`, `setBlock('stone', pos)`: elsewhere they stand the other way round.)
  const [isPlace, isThing] = [type => loose.has(type), type => ['string', 'ItemStack'].includes(type[0] === 'option' ? type[1] : type)]
  const pair = params.findIndex(([, one], i) => i + 1 < params.length && ((isPlace(one) && isThing(params[i + 1][1])) || (isThing(one) && isPlace(params[i + 1][1]))))
  const place = pair >= 0 && isPlace(params[pair + 1][1]) ? pair + 1 : pair
  const says = value => typeof value === 'string' || (isPlain(value) && typeof value.id === 'string' && value.x === undefined)
  // (`joinTeam('red', player)`, `sendMessage('Hi', player)`)
  const isOne = param => Object.hasOwn(people, param) || entities.includes(param) || param === 'holder'
  const who = params.findIndex(([param]) => isOne(param))
  const turns = who >= 0 && who + 1 < params.length && !isOne(params[who + 1][0])
  const isSomebody = value => isObject(value) && typeof value.uuid === 'string' && typeof value.id === 'number'
  // (`player.teleport(0, 64, 0)`, `spawnParticle('flame', x, y, z, 5)`: a number alone is no place, so three of them can only be one.)
  const spots = [params.findIndex(([, type]) => loose.has(type)), pair].filter(at => at >= 0)
  return given => {
    const spot = spots.find(at => given.length >= at + 3 && given.slice(at, at + 3).every(one => typeof one === 'number'))
    if (spot !== undefined) given = [...given.slice(0, spot), given.slice(spot, spot + 3), ...given.slice(spot + 3)]
    const values = asOneValue(spread(given))
    if (pair >= 0 && says(values[place]) && isObject(values[2 * pair + 1 - place]) && !says(values[2 * pair + 1 - place])) values.splice(pair, 2, values[pair + 1], values[pair])
    if (turns && says(values[who]) && isSomebody(values[who + 1])) values.splice(who, 2, values[who + 1], values[who])
    // (`server.log('Ready')`, `server.log('Players:', 5)`: as `console.log` does.)
    if (name === 'log' && values.length) {
      const level = values.length > 1 && typeof values[0] === 'string' ? levels[values[0].toLowerCase()] : undefined
      if (!level || values.length > 2) values.splice(0, Infinity, level ?? 'info', values.slice(level ? 1 : 0).map(value => known.told?.(value) ?? String(value)).join(' '))
      else values[0] = level
    }
    if (values.length > all.length) {
      const at = params.findIndex(([, type], i) => loose.has(type) && typeof values[i] === 'number')
      const one = params.find(([, type], i) => Object.hasOwn(asOne, type) && typeof values[i] === 'string')
      const hint = at >= 0 ? `: a place is one value, such as [0, 64, 0]` : one ? `: ${asOne[one[1]]} is one value` : name !== 'registerCommand' && ofBegin ? `: ${params.at(-1)[0]} is one value: { ${Object.keys(fields).slice(0, 4).map(field => `${field}: ...`).join(', ')} }` : name === 'registerCommand' ? ": a command can stand beside the plugin's name, `commands: { heal: ({ player }) => { ... } }`" : ''
      throw new TypeError(`${name} takes ${all.length} value${all.length === 1 ? '' : 's'} (${names}), not ${values.length}${hint}`)
    }
    return all.map(({ param, to, left }, i) => {
      const value = values[i] === undefined ? left : values[i]
      try {
        return to(value, null)
      } catch (error) {
        if (error !== again) throw error
        try {
          return to(value, `${name}: ${param}`)
        } catch (told) {
          // Which value belongs where, if it was one of the call's own.
          const [about, unlike] = [`${name}: ${param} `, told.message.includes('nothing there: it can')]
          if ((told.message.startsWith(`${about}is `) || (unlike && told.message.startsWith(about))) && all.length > 1) told.message += ` (${name} takes ${names})`
          if (name === 'openInventory' && isPlain(value) && Object.hasOwn(value, 'items')) told.message += ': openMenu(player, { title, rows, items }) shows a chest of the plugin\'s own'
          if (name === 'schedule' && typeof value === 'function') told.message += ': after(20, () => ...) and every(20, () => ...) run a function'
          throw told
        }
      }
    })
  }
}
