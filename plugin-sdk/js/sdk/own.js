// What an item, a block or a mob of a plugin hears of itself: `items: { wand: { texture, onUse(player) { ... } } }`. It is an
// event of the plugin that is only told of that one.

/** What events are called there, besides their own names. */
export const short = {
  items: { onUse: 'onInteract', onHit: 'onBlow', onEat: 'onConsume', onDrink: 'onConsume', onDrop: 'onDropItem', onPickup: 'onPickupItem', onRelease: 'onItemRelease', onBreak: 'onItemBreak' },
  blocks: { onUse: 'onInteract', onHit: 'onBlockHit', onBreak: 'onBlockBreak', onPlace: 'onBlockPlace' },
  mobs: { onUse: 'onInteractEntity', onInteract: 'onInteractEntity', onSpawn: 'onEntitySpawn', onDamage: 'onEntityDamage', onDeath: 'onEntityDeath' },
}

// What else they are called.
const others = { onclick: ['onUse'], onrightclick: ['onUse'], onleftclick: ['onHit'], onattack: ['onHit'], onconsume: ['onEat'], onbroken: ['onBreak'], ondestroy: ['onBreak'], onmined: ['onBreak'], onmine: ['onBreak'], onhurt: ['onDamage'], onkill: ['onDeath'], ondie: ['onDeath'], onkilled: ['onDeath'], onshoot: ['onRelease'], onplaced: ['onPlace'], onequip: ['onWear'] }

const one = kind => (Array.isArray(kind) && kind[0] === 'option' ? kind[1] : kind)

/**
 * Where an event names an item, a block or a mob: `[which of its values, how]`; undefined if it has to do with none.
 * `kinds` and `told`: what the event's values are, and their names. `name`: what it is called there.
 */
export function whereIn(sort, kinds, told, name) {
  const at = (how, fits) => {
    const i = kinds.findIndex((kind, i) => fits(one(kind), told[i]))
    return i < 0 ? undefined : [i, how]
  }
  if (sort === 'mobs') return at('mob', kind => kind === 'Entity')
  // (Which block a place has is asked of the server, and only for `onUse`: `behind` in lib/build.mjs.)
  if (sort === 'blocks') return at('block', (kind, called) => called === 'block' && kind === 'string') ?? (name === 'onUse' ? at('place', (kind, called) => called === 'block' && kind === 'BlockPos') : undefined)
  // (What a player does is done with what they hold.)
  return at('item', kind => kind === 'ItemStack') ?? (told[0] === 'player' && kinds[0] === 'Player' ? [0, 'held'] : undefined)
}

const isPlain = value => value !== null && typeof value === 'object' && [Object.prototype, null].includes(Object.getPrototypeOf(value))

/**
 * Takes the functions out of a plugin's `content`: `[what is left of it, the functions of each event]`.
 *
 * @param events `flint:tables`
 * @param blockAt The block at a place.
 * @param tell Runs what may tell of something wrong, and goes on.
 */
export function ownOf(content, id, { kinds, told }, blockAt, tell) {
  const heard = new Map()
  const take = (sort, thing, name) => {
    if (!isPlain(thing) || typeof name !== 'string') return thing
    const [whole, rest] = [name.includes(':') ? name : `${id}:${name}`, {}]
    for (const [key, value] of Object.entries(thing)) {
      if (typeof value !== 'function' || !/^on[A-Z]/.test(key)) {
        rest[key] = value
        continue
      }
      const event = short[sort][key] ?? key
      const [at, how] = (Object.hasOwn(kinds, event) && whereIn(sort, kinds[event], told[event], key)) || []
      const what = `${key} of ${name}`
      if (how === undefined) {
        const like = others[key.toLowerCase()]?.find(one => Object.hasOwn(short[sort], one))
        tell(() => {
          throw new TypeError(`content.${sort}: there is no ${what}: ${like ? `did you mean ${like}? It` : { items: 'an item', blocks: 'a block', mobs: 'a mob' }[sort]} can have ${Object.keys(short[sort]).join(', ')} and the events that name one`)
        })
        continue
      }
      const hand = told[event].indexOf('hand')
      const fits = {
        item: args => args[at]?.id === whole,
        held: args => args[at].heldItem?.id === whole,
        mob: args => args[at]?.kind === whole,
        block: args => args[at].split('[')[0] === whole,
        // (Who clicks a block does so with one hand, and then with the other.)
        place: args => args[at] !== undefined && (hand < 0 || args[hand] === 'main-hand') && blockAt(args[at])?.split('[')[0] === whole,
      }[how]
      if (!heard.has(event)) heard.set(event, [])
      heard.get(event).push({ what, fits, run: value })
    }
    return rest
  }
  const left = { ...content }
  for (const sort in short) {
    const things = content[sort]
    const nameOf = (thing, name) => thing?.id ?? name ?? thing?.name
    if (Array.isArray(things)) left[sort] = things.map(thing => take(sort, thing, nameOf(thing)))
    else if (isPlain(things) && typeof nameOf(things) === 'string') left[sort] = take(sort, things, nameOf(things))
    else if (isPlain(things)) left[sort] = Object.fromEntries(Object.entries(things).map(([name, thing]) => [name, take(sort, thing, nameOf(thing, name))]))
  }
  return [left, heard]
}
