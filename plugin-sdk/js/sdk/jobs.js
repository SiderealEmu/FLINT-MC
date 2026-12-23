// Work on other cores. A job runs in a fresh copy of the plugin, which is told and tells nothing
// but bytes: a plugin's jobs give and take whatever JSON can say, or bytes as they are.
import { server } from './server.js'
import { text, utf8 } from './text.js'

const [BYTES, JSON_TEXT] = [0, 1]

/** A value as the bytes that go from one copy of the plugin to another. */
export function pack(value) {
  if (value === undefined) return new Uint8Array()
  const isBytes = value instanceof Uint8Array || value instanceof ArrayBuffer
  const said = isBytes ? new Uint8Array(value) : utf8(JSON.stringify(value) ?? 'null')
  const packed = new Uint8Array(said.length + 1)
  packed[0] = isBytes ? BYTES : JSON_TEXT
  packed.set(said, 1)
  return packed
}
export function unpack(packed) {
  if (packed.length === 0) return undefined
  const said = packed.subarray(1)
  return packed[0] === BYTES ? said.slice() : JSON.parse(text(said))
}

// The jobs that somebody here waits for.
const waiting = new Map()

/**
 * Has one of the plugin's `jobs` done on another core and waits for what comes out of it:
 * `await job('count', { from: 3 })`. `progress` hears of what the job tells on the way.
 */
export function job(name, input, progress) {
  let id
  const end = new Promise((resolve, reject) => {
    id = server.startJob(name, pack(input))
    waiting.set(id, { name, resolve, reject, progress })
  })
  end.stop = () => {
    const asked = waiting.get(id)
    if (!asked) return
    waiting.delete(id)
    server.cancelJob(id)
    asked.resolve(undefined)
  }
  return end
}

/** Hands on what a job tells on the way. `undefined`: nobody here waits for that one. */
export function heard(id, part) {
  const asked = waiting.get(id)
  return asked && (() => asked.progress?.(unpack(part)))
}
/** Hands on what came out of a job. False: nobody here waits for that one. */
export function over(id, { tag, val }) {
  const asked = waiting.get(id)
  if (!asked) return false
  waiting.delete(id)
  if (tag === 'ok') asked.resolve(unpack(val))
  else asked.reject(new Error(`the job ${asked.name}: ${val}`))
  return true
}
