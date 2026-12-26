#!/usr/bin/env node
// What is hard on scripts (`plugins/every.js`): the ways to import and export, and `async` in all its forms.
import { plugin, server as host, sleep as rest, job as work } from 'flint-plugin'
import * as sdk from 'flint-plugin'
import Counter, { step, later as afterwards } from './every/more/counter.js'
import * as all from './every/more/all.js'
import words from './every/words.txt'
import numbers from './every/numbers.json' with { type: 'json' }
import bytes from './every/some.bin'

const { log } = console
log('awake', typeof sdk.server, numbers.length)

class Slow {
  #waits = 0
  static async of(n) {
    await rest(1)
    return Object.assign(new Slow(), { n })
  }
  async 'and wait'() {
    this.#waits++; await rest(1)
    return this.#waits + this.n
  }
}

async function sum(list, start = 0) {
  let all = start
  for await (const n of list)
    all += n
  outer: for (const n of [1, 2]) {
    for await (const m of [n, Promise.resolve(10)]) {
      if (m === 10) continue outer
      all += await m
    }
  }
  return all
}

const tries = {
  async imports() {
    const counter = new Counter()
    counter.up().up()
    return [counter.n, step, all.one, all.two, all.default, words.trim(), numbers.at(-1), [...bytes].length, await afterwards(5)].join(' ')
  },
  async waits() {
    const slow = await Slow.of(3)
    const twice = async x => { const y = await x; return y * 2 }
    const short = async (a, { b } = { b: 2 }) => ({ a: await a, b })
    const [one, two] = await Promise.all([twice(4), short(rest(1).then(() => 1))])
    return [await slow['and wait'](), one, JSON.stringify(two), await sum([rest(1).then(() => 1), 2, 3])].join(' ')
  },
  async catches() {
    try {
      await rest(1)
      await (async () => { throw new RangeError('far') })()
    } catch (error) {
      return `${error.name} ${error.message}`
    } finally {
      await rest(1)
    }
  },
  // (The server's owner was told what is named in here, and no call for that is.)
  names() {
    const any = host
    try {
      return any['add' + 'Ban']('Eve', undefined, undefined, undefined)
    } catch (error) {
      return error.message
    }
  },
  job: () => work('squares', { to: 4 }),
  globals: () => [fillIn === sdk.fillIn, storage === sdk.storage, typeof fetch, typeof all.soon, this === undefined].join(' '),
}

export default plugin({
  version: '2.3',
  commands: {
    async every({ args: [name], reply, player }) {
      const said = tries[name]()
      reply('asked')
      host.sendMessage(player, `${name}: ${await said}`)
    },
    fails() {
      const nothing = null
      // (The log says which line: the next.)
      return nothing.here
    },
    async far() {
      await rest(1)
      afterwards.fail()
    },
  },
  jobs: {
    squares: async ({ to }) => Array.from({ length: to }, (_, i) => i * i).join(),
  },
})
