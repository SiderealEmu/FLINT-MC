// Time, and what the scripts do in it.
import { after, cancel, every } from '../../../sdk/time.js'
import { server } from '../../../sdk/server.js'
import { safely } from './core.js'
import { Signal, soon } from './signals.js'

const jobs = new Map()
let next = 1
let works
/** Goes on with the scripts' jobs for a few milliseconds of each tick. */
function work() {
  const end = Date.now() + 5
  while (jobs.size) {
    for (const [id, job] of jobs) {
      const step = safely('a job', () => job.next())
      if (!step || step.done) jobs.delete(id)
      if (Date.now() >= end) return
    }
  }
  cancel(works)
  works = undefined
}

export const system = {
  afterEvents: { scriptEventReceive: new Signal('scriptEventReceive') },
  beforeEvents: { startup: new Signal('startup'), shutdown: new Signal('shutdown'), watchdogTerminate: new Signal('watchdogTerminate') },
  isEditorWorld: false,
  serverSystemInfo: { maxRenderDistance: 32, memoryTier: 4, platformType: 'Desktop' },
  get currentTick() {
    return Number(server.currentTick())
  },
  run: callback => after(1, () => safely('system.run', callback)),
  runInterval: (callback, ticks = 1) => every(Math.max(1, Math.round(ticks) || 1), () => safely('system.runInterval', callback)),
  runTimeout: (callback, ticks = 1) => after(Math.max(1, Math.round(ticks) || 1), () => safely('system.runTimeout', callback)),
  clearRun: cancel,
  runJob(generator) {
    jobs.set(next, generator)
    works ??= every(1, work)
    return next++
  },
  clearJob: id => void jobs.delete(id),
  waitTicks: ticks => new Promise(resolve => after(Math.max(1, Math.round(ticks) || 1), resolve)),
  sendScriptEvent(id, message) {
    soon(() => scriptEvent({ id, message, sourceType: 'Server' }))
  },
}
export const scriptEvent = event => system.afterEvents.scriptEventReceive.tell(event)
// (`{ namespaces: ['my'] }` is all that this one can be asked for.)
system.afterEvents.scriptEventReceive.passes = ({ id }, { namespaces }) => !namespaces || namespaces.includes(id.split(':')[0])
