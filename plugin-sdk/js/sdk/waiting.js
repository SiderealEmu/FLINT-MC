// Questions whose answers come in a later event: who waits for them.
const waiting = new Map()

export const waitFor = (kind, id, player) => new Promise(resolve => waiting.set(`${kind} ${id}`, { resolve, player }))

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
