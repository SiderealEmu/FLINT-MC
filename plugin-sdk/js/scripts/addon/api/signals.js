// What scripts listen to. An event is told either before it happens, or after it: that is once the tick is through.
import { after } from '../../../sdk/time.js'
import { safely } from './core.js'

/** One thing to listen to: `world.afterEvents.playerJoin`. */
export class Signal {
  constructor(name, wanted) {
    this.name = name
    this.wanted = wanted
    this.listeners = new Map()
  }
  /** `about`: what it is only to be told of; `passes(event, about)` of its kind of event says whether it is. */
  subscribe(run, about) {
    if (typeof run !== 'function') throw new TypeError(`${this.name}.subscribe takes a function`)
    this.listeners.set(run, about)
    this.wanted?.()
    this.wanted = undefined
    return run
  }
  unsubscribe(run) {
    this.listeners.delete(run)
  }
  get heard() {
    return this.listeners.size > 0
  }
  tell(event) {
    for (const [run, about] of [...this.listeners]) {
      if (about === undefined || (this.passes?.(event, about) ?? true)) safely(this.name, () => run(event))
    }
    return event
  }
}

/** The signals of `world.afterEvents` by their names. */
export const afterwards = {}

const queue = []
let waits = false
/** Does something once what happens now is over. */
export function soon(run) {
  queue.push(run)
  if (waits) return
  waits = true
  after(1, () => {
    waits = false
    for (const one of queue.splice(0)) safely('an event', one)
  })
}
/** Tells of what the scripts themselves did, or of what is about to happen, once it has happened. */
export function tellSoon(name, event) {
  if (afterwards[name]?.heard) soon(() => {
    const made = typeof event === 'function' ? event() : event
    if (made) afterwards[name].tell(made)
  })
}
