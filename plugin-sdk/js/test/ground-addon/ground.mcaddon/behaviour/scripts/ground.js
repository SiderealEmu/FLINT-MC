// What the checks have in common.
const checks = []

/** `run(player)` throws if something is not as it should be, and may wait. */
export const check = (name, run) => void checks.push([name, run])

const text = value => JSON.stringify(value, (_, inner) => (inner === undefined ? 'undefined' : inner))
export function same(is, should, what = 'it') {
  if (text(is) !== text(should)) throw new Error(`${what} is ${text(is)} and not ${text(should)}`)
}
export function near(is, should, what = 'it') {
  if (!(Math.abs(is - should) < 0.01)) throw new Error(`${what} is ${is} and not ${should}`)
}
export function fails(run, what) {
  try {
    run()
  } catch {
    return
  }
  throw new Error(`${what} did not fail`)
}

export async function runAll(player, say) {
  let good = 0
  for (const [name, run] of checks) {
    try {
      await run(player)
      good++
    } catch (error) {
      say(`${name}: ${error?.message ?? error}`)
      console.warn(`${name}: ${error?.message ?? error}\n${error?.stack ?? ''}`)
    }
  }
  say(good === checks.length ? 'ground: all is well' : `ground: ${checks.length - good} of ${checks.length} are wrong`)
}
