// What Flint runs scripts with, one file for all of them: it becomes the plugin that a script is when
// it is first asked something.
import * as host from 'flint:script/source'
import { events as known } from 'flint:tables'
import { trace } from '../sdk/globals.js'
// (All of the SDK is awake before that, so that a script starts at once.)
import '../sdk/index.js'
import './lower.js'
import './pack.js'

function plugin() {
  try {
    // (Evaluated once, now. As an `import` it would be while this file is built.)
    return require('../sdk/run.js')
  } catch (error) {
    // (All that is wrong in it at once, and not one thing at each start.)
    const [odd, most] = [globalThis.__flint_odd ?? [], 15]
    host.failed([trace(error), ...odd.slice(0, most), ...(odd.length > most ? [`and ${odd.length - most} more`] : [])].join('\n  '))
    throw error
  }
}

export const info = () => plugin().info()
export const content = () => plugin().content()
export const enable = () => plugin().enable()
export const disable = () => plugin().disable()
export const events = Object.fromEntries(Object.keys(known).map(event => [event, (...given) => plugin().events[event](...given)]))
