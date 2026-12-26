// A script: a plugin that is one file in the server's plugins folder (`plugins/welcome.js`), which the
// server hands over as it is. What `flint-plugin build` does for other plugins is done here, as the
// plugin starts. (`flint:user` and `flint:project` of sdk/run.js are this file, see build.mjs.)
import * as host from 'flint:script/source'
import * as sdk from '../sdk/index.js'
import { made, used } from './link.js'
import { addonOf } from './addon/index.js'

// (The file's name without its `.js`, which is the plugin's id.)
const name = host.name()
const main = `${name}.js`

/** The file that `./cookie.png` is in another one, from the plugins folder. */
function pathOf(from, needed) {
  if (needed === 'flint-plugin') return needed
  if (!/^\.\.?\//.test(needed)) throw new TypeError(`a script can import 'flint-plugin' and files of its own, not '${needed}'. For more there is flint-plugin build`)
  const parts = from.split('/').slice(0, -1)
  for (const part of needed.split('/')) {
    if (part === '..') parts.pop()
    else if (part !== '.') parts.push(part)
  }
  const path = parts.join('/')
  if (path !== main && !path.startsWith(`${name}/`)) throw new TypeError(`the files of a script are in the folder ${name} beside it: import './${name}/${parts.at(-1)}'`)
  return path
}

/** The exports of the script. */
function loaded() {
  const given = Object.keys(sdk)
  let text = host.kept()
  if (text === undefined) host.keep((text = JSON.stringify(made([main], pathOf, given))))
  const modules = path => (path === 'flint-plugin' ? sdk : undefined)
  return used(JSON.parse(text), pathOf, modules, Object.values(sdk))(main)
}

// (Or it is no script but an add-on for Bedrock: `plugins/gems.mcaddon`.)
const files = host.files()
const module = files ? { default: addonOf(files) } : loaded()
if (!Object.keys(module).length) throw new TypeError('the script exports nothing: it has to `export default { ... }`')
export default module.default ?? module

/** Who it is, where it does not say so itself. */
export const project = { id: name, version: '0.1.0', description: '', authors: [] }
