// Promises that finish when Flint calls the plugin: the engine's own never do, since nothing runs
// its queue between two events. `async` functions are built to use these (see `lib/build.mjs`).

const queue = []
const unheard = new Set()

const run = () => {
  for (let i = 0; i < queue.length; i++) queue[i]()
  queue.length = 0
}
let look = () => {}
/** Who looks once nothing is due any more, and may find something. */
export const whenDone = who => void (look = who)

/** Runs what is due, until nothing is; returns what failed without anybody listening. */
export function runJobs() {
  run()
  look()
  run()
  const lost = [...unheard].map(promise => promise.reason)
  unheard.clear()
  return lost
}
export const later = job => void queue.push(job)

export class Promise {
  #state = 'pending'
  #value
  #waiting = []

  constructor(run) {
    if (typeof run !== 'function') throw new TypeError('a Promise takes a function')
    let done = false
    const once = settle => value => {
      if (!done) {
        done = true
        settle(value)
      }
    }
    const reject = reason => this.#settle('rejected', reason)
    const resolve = value => {
      if (value === this) return reject(new TypeError('a promise cannot wait for itself'))
      let then
      try {
        then = value !== null && ['object', 'function'].includes(typeof value) ? value.then : undefined
      } catch (e) {
        return reject(e)
      }
      if (typeof then !== 'function') return this.#settle('fulfilled', value)
      later(() => {
        let heard = false
        const first = f => v => {
          if (!heard) {
            heard = true
            f(v)
          }
        }
        try {
          then.call(value, first(resolve), first(reject))
        } catch (e) {
          first(reject)(e)
        }
      })
    }
    const [res, rej] = [once(resolve), reason => once(reject)(reason)]
    try {
      run(res, rej)
    } catch (e) {
      rej(e)
    }
  }

  #settle(state, value) {
    this.#state = state
    this.#value = value
    if (state === 'rejected' && this.#waiting.length === 0) unheard.add(this)
    for (const tell of this.#waiting) later(tell)
    this.#waiting = []
  }
  get reason() {
    return this.#value
  }

  then(onFulfilled, onRejected) {
    return new this.constructor((resolve, reject) => {
      const tell = () => {
        const [heard, otherwise] = this.#state === 'fulfilled' ? [onFulfilled, resolve] : [onRejected, reject]
        if (typeof heard !== 'function') return otherwise(this.#value)
        try {
          resolve(heard(this.#value))
        } catch (e) {
          reject(e)
        }
      }
      unheard.delete(this)
      if (this.#state === 'pending') this.#waiting.push(tell)
      else later(tell)
    })
  }
  catch(onRejected) {
    return this.then(undefined, onRejected)
  }
  finally(run) {
    if (typeof run !== 'function') return this.then(run, run)
    const own = this.constructor
    return this.then(
      value => own.resolve(run()).then(() => value),
      reason =>
        own.resolve(run()).then(() => {
          throw reason
        }),
    )
  }

  static resolve(value) {
    return value instanceof Promise && value.constructor === this ? value : new this(resolve => resolve(value))
  }
  static reject(reason) {
    return new this((_, reject) => reject(reason))
  }
  static try(run, ...args) {
    return new this(resolve => resolve(run(...args)))
  }
  static withResolvers() {
    const out = {}
    out.promise = new this((resolve, reject) => Object.assign(out, { resolve, reject }))
    return out
  }
  static #each(all, tell) {
    return new this((resolve, reject) => {
      const results = []
      let open = 1
      const finish = () => --open === 0 && resolve(results)
      let i = 0
      for (const one of all) {
        const at = i++
        open++
        tell(this.resolve(one), result => ((results[at] = result), finish()), reject)
      }
      finish()
    })
  }
  static all(all) {
    return Promise.#each.call(this, all, (one, done, reject) => one.then(done, reject))
  }
  static allSettled(all) {
    return Promise.#each.call(this, all, (one, done) =>
      one.then(
        value => done({ status: 'fulfilled', value }),
        reason => done({ status: 'rejected', reason }),
      ),
    )
  }
  static race(all) {
    return new this((resolve, reject) => {
      for (const one of all) this.resolve(one).then(resolve, reject)
    })
  }
  static any(all) {
    // The other way round: the first that works ends it, and all failures together fail.
    return new this((resolve, reject) => {
      Promise.#each.call(this, all, (one, done) => one.then(resolve, done)).then(errors => reject(new AggregateError(errors, 'none of them worked')), reject)
    })
  }
}
Object.defineProperty(Promise.prototype, Symbol.toStringTag, { value: 'Promise', configurable: true })
