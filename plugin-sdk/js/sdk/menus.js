// Item menus whose clicks somebody waits for.
import { inSlots } from './convert.js'
import { server } from './server.js'

/** Those on players' screens, by their numbers. */
const shown = new Map()

/** What a menu shows, without what its items do when somebody clicks them: that goes into `does`, by slot. */
function shows(menu, does) {
  const plain = (slot, item) => {
    if (typeof item?.onClick !== 'function') return item
    const { onClick, ...rest } = item
    does.set(Number(slot), onClick)
    return rest
  }
  let items = menu?.items
  if (!items || typeof items !== 'object') return menu
  if ('item' in items) items = [items]
  if (!Array.isArray(items)) return { ...menu, items: Object.fromEntries(Object.entries(items).map(([slot, item]) => [slot, plain(slot, item)])) }
  return {
    ...menu,
    items: inSlots(items).map(({ onClick, ...there }) => {
      const item = plain(there.slot, there.item)
      if (typeof onClick === 'function') does.set(Number(there.slot), onClick)
      return { ...there, item }
    }),
  }
}

/** One of them. What is clicked while nobody waits is kept. */
class OpenMenu {
  #player
  #does = new Map()
  #clicks = []
  #waiting = []
  #left

  constructor(player, menu) {
    this.number = server.showMenu(player, shows(menu, this.#does))
    this.#player = typeof player === 'number' ? player : player.id
    shown.set(this.number, this)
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
  told(click, items) {
    this.#left = items
    const does = this.#does.get(click?.slot)
    if (does) return [() => does({ ...click, menu: this })]
    if (items) for (const resolve of this.#waiting.splice(0)) resolve(undefined)
    else if (this.#waiting.length) this.#waiting.shift()(click)
    else this.#clicks.push(click)
    return []
  }
}

export const openMenu = (player, menu) => new OpenMenu(player, menu)

/** What is to be done for a click. `undefined`: the menu is not one of these. */
export const clicked = (number, slot, click) => shown.get(number)?.told({ slot, click })
/** False: it is not one of these. */
export function closed(number, items) {
  const menu = shown.get(number)
  shown.delete(number)
  menu?.told(undefined, items)
  return !!menu
}
