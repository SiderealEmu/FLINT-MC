// Runs a plugin in Node with a server that only writes down what it is asked.
import { build } from 'esbuild'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { tables } from '../lib/generate.mjs'
import { readWit } from '../lib/wit.mjs'

export const root = dirname(dirname(fileURLToPath(import.meta.url)))
export const api = readWit(readFileSync(join(root, '..', 'wit', 'flint.wit'), 'utf8'))

let runs = 0
// (Whatever comes from the server is new each time, and everybody has a uuid.)
const anew = value => {
  if (typeof value !== 'object' || value === null) return value
  const copy = structuredClone(value)
  if ('kind' in copy && 'id' in copy) copy.uuid ??= `of ${copy.id}`
  return copy
}
/**
 * @param {string} source the plugin's module
 * @param {object} answers what the server's calls give back, by their names
 * @returns the plugin as Flint sees it, and `asked`: every call as `[name, ...values]`
 */
export async function run(source, answers = {}) {
  const id = `__server_${runs++}`
  const asked = []
  let task = 0
  const all = { schedule: () => ++task, ...answers }
  globalThis[id] = Object.fromEntries(
    api.functions.map(({ name }) => {
      const js = name.replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase())
      return [js, (...values) => (asked.push([js, ...values]), anew(typeof all[js] === 'function' ? all[js](...values) : all[js]))]
    }),
  )
  const modules = {
    'flint:tables': tables(api),
    'flint:project': `export default { id: 'test', version: '1.0.0', description: '', authors: [] }`,
    'flint:server': `module.exports = globalThis.${id}`,
    'flint:user': source,
  }
  const { outputFiles } = await build({
    entryPoints: [join(root, 'sdk', 'run.js')],
    bundle: true,
    write: false,
    format: 'esm',
    platform: 'neutral',
    supported: { 'async-await': false, 'async-generator': false, 'for-await': false },
    plugins: [
      {
        name: 'test',
        setup(on) {
          on.onResolve({ filter: /^flint-plugin$/ }, () => ({ path: join(root, 'sdk', 'index.js') }))
          on.onResolve({ filter: /^flint:/ }, ({ path }) => ({ path, namespace: 'test' }))
          on.onLoad({ filter: /.*/, namespace: 'test' }, ({ path }) => ({ contents: modules[path], resolveDir: root }))
        },
      },
    ],
  })
  // The plugin's own Promise, console and timers are not to stay for the tests.
  const kept = Object.fromEntries(['Promise', 'console', 'setTimeout', 'setInterval', 'clearTimeout', 'clearInterval', 'queueMicrotask', 'fetch', 'WebSocket', 'TextEncoder', 'TextDecoder'].map(name => [name, globalThis[name]]))
  const random = Math.random
  // Its functions go on asking for them by name, so it gets a scope of its own.
  const text = outputFiles[0].text
  const code = text.replace(/export \{([^}]*)\};?\s*$/, (_, names) => `return { ${names.replace(/(\w+) as (\w+)/g, '$2: $1')} }`)
  const own = new Proxy(globalThis, { has: () => true, get: (_, name) => (name === Symbol.unscopables ? undefined : name === 'globalThis' ? scope : name in scope ? scope[name] : globalThis[name]) })
  const scope = { [id]: globalThis[id] }
  try {
    const plugin = new Function('own', `with (own) { return (() => { 'use strict'\n${code}\n})() }`)(own)
    for (const [name, told] of Object.entries(plugin.events)) plugin.events[name] = (...values) => told(...values.map(anew))
    return { plugin, asked, take: () => asked.splice(0) }
  } finally {
    Object.assign(globalThis, kept)
    Math.random = random
    delete globalThis[id]
  }
}
