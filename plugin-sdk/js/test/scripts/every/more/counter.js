import { by } from './deep.js'
export let step = by
export default class {
  n = 0
  up() {
    this.n += step
    return this
  }
}
export async function later(what) {
  return new Promise(done => sdkSleep(1).then(() => done(what)))
}
import { sleep as sdkSleep } from 'flint-plugin'
later.fail = () => {
  throw new Error('far away')
}
