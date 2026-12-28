// A script: a plugin that is one file in the server's plugins folder (`plugins/welcome.js` or `.ts`), which the
// server hands over as it is. What `flint-plugin build` does for other plugins is done here, as the
// plugin starts. (`flint:user` and `flint:project` of sdk/run.js are this file, see build.mjs.)
import * as host from 'flint:script/source'
import * as sdk from '../sdk/index.js'
import { endingOf, made, used } from './link.js'
import { packOf } from './pack.js'
import { besideMain, inPlaceOf } from '../sdk/names.js'
import { isAnythingEarly } from '../sdk/time.js'
import { events } from 'flint:tables'

// (The file's name without its ending, which is the plugin's id.)
const name = host.name()
const main = host.main()

// What the script's files are called that others name another way. The first copy of the plugin finds that out.
let found
const isThere = path => {
  try {
    return !!host.read(path)
  } catch {
    return false
  }
}
/** The file that is meant: `./prices` and `./prices.js` may be `prices.ts`, as in TypeScript. */
function fileFor(path, from) {
  if (Object.hasOwn(found, path)) return found[path]
  const ending = endingOf(path)
  if (ending && ending !== 'js') return path
  const bare = ending ? path.slice(0, -3) : path
  const all = [`${bare}.js`, `${bare}.ts`]
  if (endingOf(from) === 'ts') all.reverse()
  return (found[path] = all.find(isThere) ?? path)
}

/** The file that `./cookie.png` is in another one, from the plugins folder. */
function pathOf(from, needed) {
  if (needed === 'flint-plugin') return needed
  if (!/^\.\.?\//.test(needed)) throw new TypeError(`${from.includes('/') ? `${from}: ` : ''}a script can import 'flint-plugin' and files of its own, not '${needed}': ${inPlaceOf(needed)}`)
  const parts = from.split('/').slice(0, -1)
  for (const part of needed.split('/')) {
    if (part === '..') parts.pop()
    else if (part !== '.') parts.push(part)
  }
  const path = parts.join('/')
  if (path !== main && !path.startsWith(`${name}/`)) throw new TypeError(`the files of a script are in the folder ${name} beside it: import './${name}/${parts.at(-1)}'`)
  return fileFor(path, from)
}

/** The exports of the script. */
function loaded() {
  const given = Object.keys(sdk)
  const before = host.kept()
  const script = before === undefined ? { found: (found = {}), ...made([main], pathOf, given) } : JSON.parse(before)
  if (before === undefined) host.keep(JSON.stringify(script))
  found = script.found
  globalThis.__flint_odd = script.odd
  globalThis.__flint_blocks = script.blocks
  // (Asked for again when something went wrong, so that nobody has to keep it.)
  let texts
  globalThis.__flint_text = file => (texts ??= JSON.parse(host.kept()).texts)[file]
  const modules = path => (path === 'flint-plugin' ? sdk : undefined)
  return used(script, pathOf, modules, Object.values(sdk))(main)
}

// (Or it is no script but a pack for Java's game, `plugins/cool.zip`.)
const pack = host.pack()
const module = pack ? { default: packOf(JSON.parse(pack)) } : loaded()
if (!Object.keys(module).length && !isAnythingEarly()) throw new TypeError('the script exports nothing: it has to `export default { ... }`')
if (!pack) globalThis.__flint_odd.push(...besideMain(module, events))
export default module.default ?? module

/** Who it is, where it does not say so itself. */
export const project = { id: name, version: '0.1.0', description: '', authors: [] }
