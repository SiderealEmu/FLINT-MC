// The server's calls, as `server.sendMessage(player, 'hi')`.
import * as host from 'flint:server'
import { functions } from 'flint:tables'
import { converterOfAll } from './convert.js'

const state = { running: false }

/** From here on the plugin runs in a server (and is no longer being built). */
export const nowRunning = () => void (state.running = true)
export const isRunning = () => state.running

export const server = {}
for (const name in functions) {
  const [call, convertAll] = [host[name], converterOfAll(name, functions[name])]
  server[name] = (...values) => {
    const given = convertAll(values)
    if (!state.running) throw new Error(`server.${name} was called while the plugin was being built. Nothing runs before \`enable\`: call it there or in an event`)
    return call(...given)
  }
}
