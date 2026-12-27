// Asking a player something, and what else the SDK itself can do for one: `player.ask({ ... })`, `player.openMenu({ ... })`.
import { openMenu } from './menus.js'
import { askedByIds, server, sorts } from './server.js'
import { waitFor } from './waiting.js'

/**
 * Asks a player something and waits for the answer: `await ask(player, { confirm: { title: 'Sure?' } })`.
 * It is `undefined` when they closed the form or left; the number of the button; true or false;
 * or a list with what each field holds.
 */
export const ask = (player, form) =>
  waitFor('form', server.showForm(player, form), typeof player === 'number' ? player : player.id)

/** Takes everything they have, what they wear too. */
const clearInventory = player => server.setInventory(player, [])

for (const [name, call] of Object.entries({ ask, openMenu, clearInventory })) {
  const value = function (what) {
    return call(this, what)
  }
  Object.defineProperty(sorts.Player, name, { value, writable: true, configurable: true })
}
askedByIds()
