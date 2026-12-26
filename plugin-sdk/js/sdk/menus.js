// Item menus whose clicks somebody waits for.
import { server } from './server.js'

/** Those on players' screens, by their numbers. */
const shown = new Map()

/** One of them. What is clicked while nobody waits is kept. */
class OpenMenu {
  #player
  #clicks = []
  #waiting = []
  #left

  constructor(player, menu) {
    this.number = server.showMenu(player, menu)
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

  close() {
    if (!this.#left) server.closeMenu(this.#player)
  }

  /** A click, or it is gone with these items. */
  told(click, items) {
    this.#left = items
    if (items) for (const resolve of this.#waiting.splice(0)) resolve(undefined)
    else if (this.#waiting.length) this.#waiting.shift()(click)
    else this.#clicks.push(click)
  }
}

export const openMenu = (player, menu) => new OpenMenu(player, menu)

/** False: it is not one of these. */
export function clicked(number, slot, click) {
  const menu = shown.get(number)
  menu?.told({ slot, click })
  return !!menu
}
export function closed(number, items) {
  const menu = shown.get(number)
  shown.delete(number)
  menu?.told(undefined, items)
  return !!menu
}
