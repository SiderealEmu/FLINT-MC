// Questions whose answers come in a later event: who waits for them.
import { dimensionId } from './convert.js'

const waiting = new Map()

export const waitFor = (kind, id, player) =>
  new Promise(resolve => {
    const [key, more] = [`${kind} ${id}`, waiting.get(`${kind} ${id}`)]
    // (Two can wait for the same land.)
    waiting.set(key, { resolve: more ? answer => (more.resolve(answer), resolve(answer)) : resolve, player })
  })
/** What chunks go by here. */
export const landOf = chunks => chunks.map(({ dimension, x, z }) => `${dimensionId(dimension)} ${x} ${z}`).join()

/** Hands an answer on. False: nobody here waits for that one. */
export function arrived(kind, id, answer) {
  const asked = waiting.get(`${kind} ${id}`)
  if (!asked) return false
  waiting.delete(`${kind} ${id}`)
  asked.resolve(answer)
  return true
}
/** Whoever left answers no more. */
export function gone(player) {
  for (const [key, asked] of waiting) {
    if (asked.player === player) {
      waiting.delete(key)
      asked.resolve(undefined)
    }
  }
}
