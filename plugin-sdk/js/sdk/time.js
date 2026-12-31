// Doing things later. A tick is a twentieth of a second.
import { ticks } from './convert.js'
import { isRunning, server } from './server.js'

const tasks = new Map()
const isRun = (run, name) => {
  if (typeof run !== 'function') throw new TypeError(`${name}: what to do is missing. A function belongs there: ${name}(20, () => { ... })`)
}

// `setInterval(...)` at the top of a file: nothing can be before the plugin runs, so it begins then.
const [early, begun] = [[], new Map()]
// (`after(2 + i / 2, ...)`: ticks are whole.)
const whole = time => (time > 0 && typeof time === 'number' ? Math.ceil(time) : time)
// The numbers of tasks grow.
let last = 0
function schedule(...times) {
  const [first, again] = times.map(whole)
  if (isRunning()) return (last = server.schedule(first, again))
  early.push([first, again])
  return -early.length
}
/** Whether something is to be run already, which can be all that a plugin does. */
export const isAnythingEarly = () => tasks.size > 0
/** The plugin runs from now on. */
export function startEarly() {
  for (const [i, when] of early.entries()) {
    const due = tasks.get(-1 - i)
    if (!due) continue
    const task = server.schedule(...when)
    tasks.delete(-1 - i)
    tasks.set(task, due)
    begun.set(-1 - i, task)
  }
}

/** Runs something once, this many ticks from now. Returns the task's number, for `cancel`. */
export function after(time, run, ...args) {
  isRun(run, 'after')
  const task = schedule(ticks(time, 'after: the time'), 0)
  tasks.set(task, { run, args, once: true })
  return task
}
/** Runs something again and again, every so many ticks. */
export function every(time, run, ...args) {
  isRun(run, 'every')
  const each = ticks(time, 'every: the time')
  const task = schedule(each, typeof each === 'number' ? Math.max(1, each) : each)
  tasks.set(task, { run, args, once: false })
  return task
}
export function cancel(of) {
  const task = begun.get(of) ?? of
  if (tasks.delete(task) && isRunning()) server.cancelTask(task)
}
// `clock.cancel()`, for the number that they gave.
Object.defineProperty(Number.prototype, 'cancel', {
  configurable: true,
  writable: true,
  value() {
    const task = Number(this)
    if (!Number.isInteger(task) || task > last || task < -early.length) throw new TypeError(`${task}.cancel(): only what \`after\` and \`every\` gave can be cancelled like that`)
    cancel(task)
  },
})
/** `await sleep(20)`: goes on a second later. The server does not wait meanwhile. */
export const sleep = time => new Promise(resolve => after(ticks(time, 'sleep: the time'), resolve))

/** What a task that is due does, if it is one of these. */
export function dueTask(task) {
  const due = tasks.get(task)
  if (due?.once) tasks.delete(task)
  return due && (() => due.run(...due.args))
}
