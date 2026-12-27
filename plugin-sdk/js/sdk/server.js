// The server's calls, as `server.sendMessage(player, 'hi')`.
import * as host from 'flint:server'
import { functions, gives, instead, theirs, types, unnamed } from 'flint:tables'
import { dresser } from './asked.js'
import { converterOfAll, known, plain } from './convert.js'
import { elsewhere, things } from './names.js'

const state = { running: false }

/** From here on the plugin runs in a server (and is no longer being built). */
export const nowRunning = () => void (state.running = true)
export const isRunning = () => state.running

export const server = (things.server = {})
elsewhere.calls = instead
const { sorts, dresses } = dresser({ types, theirs, functions }, server)
for (const sort of Object.values(sorts)) plain.add(sort)
export { dresses, sorts }
for (const name in functions) {
  const [call, convertAll, dress] = [host[name], converterOfAll(name, functions[name]), gives[name] && dresses(gives[name])]
  server[name] = (...values) => {
    const given = convertAll(values)
    if (!state.running) throw new Error(`server.${name} was called before the plugin runs. Nothing can be before \`enable\`: call it there or in an event`)
    if (!dress) return call(...given)
    const answer = call(...given)
    if (answer !== undefined) dress(answer)
    return answer
  }
}
// `server.setEquipment(mob, { head: 'iron_helmet', hand: 'bow' })`: all of it at once.
const wear = server.setEquipment
if (wear) {
  server.setEquipment = (mob, slots, ...more) => {
    if (slots === null || typeof slots !== 'object' || Object.hasOwn(slots, 'slot')) return wear(mob, slots, ...more)
    for (const slot in slots) wear(mob, slot, slots[slot], ...more)
  }
}
known.dimensions = () => (state.running ? server.dimensions() : [])
// (What the file names is what the server's owner is told that the plugin may do: see lib/build.mjs.)
for (const name of unnamed) {
  server[name] = () => {
    throw new Error(`server.${name} was found nowhere in the plugin's code when it was built, so its file does not ask for it. Write the name out: server.${name}(...)`)
  }
}
