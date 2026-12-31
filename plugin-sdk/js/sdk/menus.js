// Item menus whose clicks somebody waits for.
import { bySlots, convert, inFull, inSlots, withMore } from './convert.js'
import { paramsOf } from './names.js'
import { server } from './server.js'

/** Those on players' screens, by their numbers. */
const shown = new Map()
/** The last one that each player was shown, by the player's id. */
const newest = new Map()

/** What there is to say of a click, and of the end of a menu. */
const all = { onClick: ['player', 'slot', 'item', 'click', 'menu'], onClose: ['player', 'items', 'menu'] }

/** What is to be done for a click or as a menu goes, if it takes what it is given: what `call` tells it of. */
export function doing(run, name, call = 'openMenu', given = all[name]) {
  if (typeof run !== 'function') throw new TypeError(`${call}: ${name} is what to do then. A function belongs there: ${name}({ ${given.slice(0, name === 'onClick' ? 3 : 2).join(', ')} }) { ... }`)
  // (`onClick: (player, slot) => ...`: it is given what it names.)
  const names = paramsOf(run)
  if (names[0] === 'player' && names.every(one => given.includes(one))) return told => run(...names.map(one => told[one]))
  if (run.length > 1 || /^\s*(?:async\s+)?(?:function\b\s*)?\w*\s*\(?\s*player\d*\s*(?:[,)]|=>)/.test(String(run))) {
    throw new TypeError(`${call}: ${name} is given one thing with all that it may want: ${name}: ({ ${given.join(', ')} }) => ...`)
  }
  return run
}

/** What a menu shows, without what is to be done when somebody clicks it: that goes into `does`, by slot, `click` for all others and `close`. */
function shows(menu, does) {
  if (menu !== null && typeof menu === 'object' && ('onClick' in menu || 'onClose' in menu)) {
    const { onClick, onClose, ...rest } = menu
    if (onClick !== undefined) does.set('click', doing(onClick, 'onClick'))
    if (onClose !== undefined) does.set('close', doing(onClose, 'onClose'))
    menu = rest
  }
  const plain = (slot, item) => {
    if (typeof item?.onClick !== 'function') return item
    const { onClick, ...rest } = item
    does.set(Number(slot), doing(onClick, 'onClick'))
    return rest
  }
  let items = menu?.items
  if (!items || typeof items !== 'object') return menu
  if ('item' in items) items = [items]
  if (!Array.isArray(items)) return { ...menu, items: Object.fromEntries(Object.entries(bySlots(items)).map(([slot, item]) => [slot, plain(slot, item)])) }
  return {
    ...menu,
    items: inSlots(items).map(({ onClick, ...there }) => {
      const item = plain(there.slot, there.item)
      if (typeof onClick === 'function') does.set(Number(there.slot), doing(onClick, 'onClick'))
      return { ...there, item }
    }),
  }
}

/** One of them. What is clicked while nobody waits is kept. */
class OpenMenu {
  #player
  #does = new Map()
  #items = new Map()
  #clicks = []
  #waiting = []
  #left

  constructor(player, menu) {
    const asked = convert('ItemMenu', shows(menu, this.#does), 'openMenu: menu')
    for (const { slot, item } of asked.items) this.#items.set(slot, inFull(item))
    this.number = server.showMenu(player, asked)
    this.#player = typeof player === 'number' ? player : player.id
    shown.set(this.number, this)
    newest.set(this.#player, this)
  }

  // (The server changes the menu that is on the screen, which may be another one by now.)
  get #isThere() {
    return !this.#left && newest.get(this.#player) === this
  }

  setItem(slot, item, more) {
    if (!this.#isThere) return
    // (`shop.setItem(4, lot.item, { lore: 'Sold', onClick: buy })`, `shop.setItem(4, 'bread', buy)`)
    if (more !== undefined) item = withMore(item, typeof more === 'function' ? { onClick: more } : more)
    const { onClick, ...rest } = item !== null && typeof item === 'object' ? item : {}
    const does = onClick === undefined ? undefined : doing(onClick, 'onClick')
    const stack = item === undefined || item === null ? undefined : convert('ItemStack', onClick === undefined ? item : rest, 'setItem: item')
    server.setMenuItem(this.#player, slot, stack)
    if (does) this.#does.set(slot, does)
    else this.#does.delete(slot)
    if (stack) this.#items.set(slot, inFull(stack))
    else this.#items.delete(slot)
  }

  setTitle(title, pictures = []) {
    if (this.#isThere) server.setMenuTitle(this.#player, title, pictures)
  }

  get items() {
    return this.#left ?? server.menuItems(this.#player)
  }

  click() {
    return new Promise(resolve => {
      if (this.#clicks.length || this.#left) resolve(this.#clicks.shift())
      else this.#waiting.push(resolve)
    })
  }

  async *[Symbol.asyncIterator]() {
    for (let click; (click = await this.click()); ) yield click
  }

  close() {
    if (!this.#left) server.closeMenu(this.#player)
  }

  /** A click, or it is gone with these items. What is left to do. */
  told(player, click, items) {
    this.#left = items
    const does = items ? this.#does.get('close') : (this.#does.get(click.slot) ?? this.#does.get('click'))
    if (items) for (const resolve of this.#waiting.splice(0)) resolve(undefined)
    if (does) return [() => does({ player, ...(items ? { items } : { ...click, item: this.#items.get(click.slot) }), menu: this })]
    if (items) return []
    if (this.#waiting.length) this.#waiting.shift()(click)
    else this.#clicks.push(click)
    return []
  }
}

/** `openMenu(player, 'Shop', ['bread', 'apple'], onClick)`: a title, and what else there is by what it is. */
function titled(title, more) {
  const parts = more.map(one => {
    if (typeof one === 'number') return { rows: one }
    if (typeof one === 'function') return { onClick: one }
    return Array.isArray(one) || one instanceof Map || !['items', 'rows', 'open', 'onClick', 'onClose', 'stash'].some(name => name in Object(one)) ? { items: one } : one
  })
  return Object.assign({ title }, ...parts)
}
export const openMenu = (player, menu, ...more) => new OpenMenu(player, typeof menu === 'string' ? titled(menu, more) : menu)

/** What is to be done for a click. `undefined`: the menu is not one of these. */
export const clicked = (player, number, slot, click) => shown.get(number)?.told(player, { slot, click })
/** The same as it goes from the screen. */
export function closed(player, number, items) {
  const menu = shown.get(number)
  shown.delete(number)
  if (menu && newest.get(player.id) === menu) newest.delete(player.id)
  return menu?.told(player, undefined, items)
}
