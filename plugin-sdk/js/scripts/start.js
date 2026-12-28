// What Flint runs scripts with, one file for all of them: it becomes the plugin that a script is when
// it is first asked something.
import * as host from 'flint:script/source'
import { events as known } from 'flint:tables'
import { trace } from '../sdk/globals.js'
import { early } from '../sdk/server.js'
import { saveAll } from '../sdk/table.js'
// (All of the SDK is awake before that, so that a script starts at once.)
import '../sdk/index.js'
import './lower.js'
import './pack.js'

/** What the script may do at the top of its file besides: keep things, and look at what it kept (src/plugin/runtime/early.rs). */
function reads(begins) {
  early(begins)
  host.reads(begins)
}

let made
function plugin() {
  if (made) return made
  try {
    reads(true)
    // (Evaluated once, now. As an `import` it would be while this file is built.)
    made = require('../sdk/run.js')
    saveAll()
    reads(false)
    return made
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
