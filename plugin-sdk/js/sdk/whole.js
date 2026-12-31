// What belongs to a plugin, wherever in its file it stands.
import { events, types } from 'flint:tables'
import { functionsOf } from './commands.js'

// What the server knows of a plugin besides its events, by names that nobody exports for anything else.
const known = ['authors', 'commands', 'content', 'disable', 'enable', 'holograms', 'jobs', 'land', 'npcs', 'onDisable', 'onEnable', 'permissions', 'settings']
// What a list of wares has as well, or of prizes: `export const items = [{ name: 'Bread', price: 5 }]`.
const ofAny = ['amount', 'chance', 'cost', 'count', 'description', 'icon', 'id', 'item', 'lore', 'material', 'name', 'price', 'slot', 'weight']
const isObject = value => value !== null && typeof value === 'object'

export const addsNothing = (name, given) => `nothing comes of \`${name}\` beside \`enable\`: what a plugin adds belongs in \`content: { ${name}: ${Array.isArray(given) ? '[...]' : '{ ... }'} }\``

/** The plugin that a file is. What stands beside an `export default { ... }`, as in `export function onJoin(player) { ... }`, belongs to it as well. */
export function wholeOf(module) {
  const main = module.default
  if (main === undefined) return module
  if (!Object.isExtensible(main)) return main
  const code = functionsOf({ ...module, ...main }).join('\n')
  for (const [name, given] of Object.entries(module)) {
    if (main[name] !== undefined) continue
    if (Object.hasOwn(events, name) || known.includes(name)) main[name] = given
    // (Or it is a list of theirs, which nothing here says.)
    const all = Object.hasOwn(types.Content[1], name) && isObject(given) ? Object.values(given) : []
    const isAdded = all.length && all.every(isObject) && all.some(one => Object.keys(one).some(key => !ofAny.includes(key)))
    if (isAdded && name !== 'holograms' && !new RegExp(`\\b${name}\\b`).test(code)) (globalThis.__flint_odd ??= []).push(addsNothing(name, given))
  }
  return main
}
