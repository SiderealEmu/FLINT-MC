// A script: a plugin that is one file in the server's plugins folder (`plugins/welcome.js`), which the
// server hands over as it is. What `flint-plugin build` does for other plugins is done here, as the
// plugin starts. (`flint:user` and `flint:project` of sdk/run.js are this file, see build.mjs.)
import * as host from 'flint:script/source'
import * as sdk from '../sdk/index.js'
import { lowered } from './lower.js'
import { text as textOf } from '../sdk/text.js'
import { addonOf } from './addon/index.js'

// (The file's name without its `.js`, which is the plugin's id.)
const name = host.name()
const main = `${name}.js`

// What a script can import besides others: the same files as a plugin that is built.
const asBytes = ['png', 'ogg', 'nbt', 'bin']
const asText = ['txt', 'html', 'css', 'svg', 'sql', 'mcfunction']
const endingOf = path => /\.(\w+)$/.exec(path)?.[1].toLowerCase()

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

/** Text that the engine can run, for the script and all that it imports, and where its lines are from. */
function made() {
  const parts = []
  const lines = []
  let line = 2
  const known = new Set([main])
  for (const file of known) {
    let module
    try {
      module = lowered(textOf(host.read(file)))
    } catch (error) {
      if (!error.loc) throw error
      const { line, column } = error.loc
      throw new SyntaxError(`${file}:${line}:${column + 1}: ${error.message.replace(/ \(\d+:\d+\)$/, '')}`)
    }
    const { needs, body } = module
    for (const needed of needs) {
      const path = pathOf(file, needed)
      if (endingOf(path) === 'js') known.add(path)
    }
    // (The first line of each says what it needs, and is nobody's.)
    parts.push(`${JSON.stringify(file)}: ($own, $import) => {${body}\n},`)
    lines.push([line, '', 0], [line + 1, file, 1])
    line += body.split('\n').length + 1
  }
  const given = Object.keys(sdk).join(', ')
  return { code: `(function ($async, $each, ${given}) { 'use strict'; return {\n${parts.join('\n')}\n} })`, lines }
}

/** What an `async` function does, with a `yield` for every `await`. */
const run = (self, given, body) =>
  new Promise((resolve, reject) => {
    const steps = body.apply(self, given)
    const step = (how, value) => {
      let next
      try {
        next = steps[how](value)
      } catch (error) {
        return reject(error)
      }
      if (next.done) resolve(next.value)
      else Promise.resolve(next.value).then(value => step('next', value), error => step('throw', error))
    }
    step('next')
  })

/** What `for await` goes through: things that come one after the other, or a list of promises. */
function each(of) {
  if (of[Symbol.asyncIterator]) return of[Symbol.asyncIterator]()
  const all = of[Symbol.iterator]()
  const next = () => {
    const { done, value } = all.next()
    return done ? { done } : Promise.resolve(value).then(value => ({ done, value }))
  }
  return { next }
}

/** The exports of the script. */
function loaded() {
  let text = host.kept()
  if (text === undefined) host.keep((text = JSON.stringify(made())))
  const { code, lines } = JSON.parse(text)
  globalThis.__flint_script = lines
  const files = (0, eval)(code)(run, each, ...Object.values(sdk))
  const modules = new Map([['flint-plugin', sdk]])

  function use(path) {
    const there = modules.get(path)
    if (there) return there
    const exports = {}
    modules.set(path, exports)
    const ending = endingOf(path)
    if (Object.hasOwn(files, path)) {
      const own = (given, ofAnother) => {
        const { default: main, ...all } = Object.getOwnPropertyDescriptors(given)
        Object.defineProperties(exports, main && !ofAnother ? { default: main, ...all } : all)
      }
      const take = (needed, names, line) => {
        const found = use(pathOf(path, needed))
        for (const name of names) {
          if (!(name in found)) throw new SyntaxError(`${path}:${line}: '${needed}' has no \`${name}\``)
          try {
            found[name]
          } catch {
            throw new ReferenceError(`${path}:${line}: \`${name}\` is not there yet, as '${needed}' needs this file first. Put what both need into a third one`)
          }
        }
        return found
      }
      files[path](own, take)
    } else {
      const bytes = host.read(path)
      if (asBytes.includes(ending)) exports.default = bytes
      else if (asText.includes(ending)) exports.default = textOf(bytes)
      else if (ending === 'json') exports.default = JSON.parse(textOf(bytes))
      else throw new TypeError(`${path}: a script can import files that end in js, json, ${[...asBytes, ...asText].join(', ')}`)
    }
    return exports
  }
  return use(main)
}

// (Or it is no script but an add-on for Bedrock: `plugins/gems.mcaddon`.)
const files = host.files()
const module = files ? { default: addonOf(files) } : loaded()
if (!Object.keys(module).length) throw new TypeError('the script exports nothing: it has to `export default { ... }`')
export default module.default ?? module

/** Who it is, where it does not say so itself. */
export const project = { id: name, version: '0.1.0', description: '', authors: [] }
