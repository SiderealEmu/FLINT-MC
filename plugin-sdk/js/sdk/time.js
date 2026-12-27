// Doing things later. A tick is a twentieth of a second.
import { server } from './server.js'

const tasks = new Map()
const isRun = (run, name) => {
  if (typeof run !== 'function') throw new TypeError(`${name}: what to do is missing. A function belongs there: ${name}(20, () => { ... })`)
}

/** Runs something once, this many ticks from now. Returns the task's number, for `cancel`. */
export function after(ticks, run, ...args) {
  isRun(run, 'after')
  const task = server.schedule(ticks, 0)
  tasks.set(task, { run, args, once: true })
  return task
}
/** Runs something again and again, every so many ticks. */
export function every(ticks, run, ...args) {
  isRun(run, 'every')
  const task = server.schedule(ticks, Math.max(1, ticks))
  tasks.set(task, { run, args, once: false })
  return task
}
export function cancel(task) {
  if (tasks.delete(task)) server.cancelTask(task)
}
/** `await sleep(20)`: goes on a second later. The server does not wait meanwhile. */
export const sleep = ticks => new Promise(resolve => after(ticks, resolve))

/** What a task that is due does, if it is one of these. */
export function dueTask(task) {
  const due = tasks.get(task)
  if (due?.once) tasks.delete(task)
  return due && (() => due.run(...due.args))
}
