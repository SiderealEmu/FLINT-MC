// Asking a player something, and what else the SDK itself can do for one: `player.ask({ ... })`, `player.openMenu({ ... })`.
import { doing, openMenu } from './menus.js'
import { askedByIds, server, sorts } from './server.js'
import { waitFor } from './waiting.js'

/**
 * Asks a player something and waits for the answer: `await ask(player, { confirm: { title: 'Sure?' } })`.
 * It is `undefined` when they closed the form or left; the number of the button; true or false;
 * or a list with what each field holds.
 */
export function ask(player, form, more) {
  // (`ask(player, 'Sure?')`, `ask(player, 'Where to?', ['Home', 'Spawn'])`)
  if (typeof form === 'string') {
    form = { title: form, ...(Array.isArray(more) ? { buttons: more } : more) }
    // (No more than that is asked with yes or no.)
    if (Object.keys(form).every(key => key === 'title' || key === 'body')) form = { confirm: form }
  }
  const does = []
  const answer = waitFor('form', server.showForm(player, withoutDoing(form, does)), typeof player === 'number' ? player : player.id)
  return does.length ? answer.then(button => Promise.resolve(does[button]?.({ player, button })).then(() => button)) : answer
}

/** `buttons: [{ text: 'Home', onClick() { ... } }]`: what a button does goes into `does`, and is no part of what they see. */
function withoutDoing(form, does) {
  const buttons = form?.buttons
  if (buttons && !Array.isArray(buttons)) return Array.isArray(buttons.buttons) ? { ...form, buttons: withoutDoing(buttons, does) } : form
  if (!buttons?.some(button => button?.onClick !== undefined)) return form
  return {
    ...form,
    buttons: buttons.map((button, i) => {
      if (button?.onClick === undefined) return button
      const { onClick, ...rest } = button
      does[i] = doing(onClick, 'onClick', 'ask', ['player', 'button'])
      return rest
    }),
  }
}

// (What they look at, from their eyes on.)
const look = (player, range, stops) => {
  const eyes = server.eyeLocation(player)
  return eyes && server.raycast(eyes, eyes.direction(), range, stops, player)
}
/** What they look at, up to `range` blocks away: a block or an entity, whichever is nearer. */
const lookingAt = (player, range = 5) => look(player, range, ['blocks', 'entities'])
/** The block they look at, through whoever stands in between. */
const targetBlock = (player, range = 5) => look(player, range, ['blocks'])?.target.val
/** The player, mob or whatever else they look at, unless a block is in the way. */
const targetEntity = (player, range = 5) => {
  const { target } = lookingAt(player, range) ?? {}
  return target?.tag === 'entity' ? target.val : undefined
}

/** Takes everything they have, what they wear too. */
const clearInventory = player => server.setInventory(player, [])

for (const [name, call] of Object.entries({ ask, openMenu, clearInventory, lookingAt, targetBlock, targetEntity })) {
  const value = function (...what) {
    return call(this, ...what)
  }
  Object.defineProperty(sorts.Player, name, { value, writable: true, configurable: true })
}
askedByIds()
