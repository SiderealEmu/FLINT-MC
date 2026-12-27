// Doing things later. A tick is a twentieth of a second.
import { server } from './server.js'

const long = { t: 1, s: 20, m: 1200, h: 72000, d: 1728000, w: 12096000 }

/** So many ticks: a number of them, or `'30s'`, `'10m'`, `'1h 30m'`. */
export function ticks(time, where) {
  if (typeof time !== 'string') return time
  const parts = /^\s*(\d+(\.\d+)?\s*[tsmhdw]\s*)+$/.test(time) ? time.match(/\d+(\.\d+)?\s*[tsmhdw]/g) : undefined
  if (!parts) throw new TypeError(`${where} is ${JSON.stringify(time)}, not a time such as '30s', '10m' or '1h 30m'`)
  return Math.round(parts.reduce((sum, part) => sum + parseFloat(part) * long[part.at(-1)], 0))
}

const tasks = new Map()
const isRun = (run, name) => {
  if (typeof run !== 'function') throw new TypeError(`${name}: what to do is missing. A function belongs there: ${name}(20, () => { ... })`)
}

/** Runs something once, this many ticks from now. Returns the task's number, for `cancel`. */
export function after(time, run, ...args) {
  isRun(run, 'after')
  const task = server.schedule(ticks(time, 'after: the time'), 0)
  tasks.set(task, { run, args, once: true })
  return task
}
/** Runs something again and again, every so many ticks. */
export function every(time, run, ...args) {
  isRun(run, 'every')
  const each = ticks(time, 'every: the time')
  const task = server.schedule(each, typeof each === 'number' ? Math.max(1, each) : each)
  tasks.set(task, { run, args, once: false })
  return task
}
export function cancel(task) {
  if (tasks.delete(task)) server.cancelTask(task)
}
/** `await sleep(20)`: goes on a second later. The server does not wait meanwhile. */
export const sleep = time => new Promise(resolve => after(ticks(time, 'sleep: the time'), resolve))

/** What a task that is due does, if it is one of these. */
export function dueTask(task) {
  const due = tasks.get(task)
  if (due?.once) tasks.delete(task)
  return due && (() => due.run(...due.args))
}
