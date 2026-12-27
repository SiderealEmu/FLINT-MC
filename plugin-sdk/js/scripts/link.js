// Runs JavaScript that comes as text: a script and all that it imports.
import * as host from 'flint:script/source'
import * as tables from 'flint:tables'
import { asks } from '../sdk/globals.js'
import { missing, onlyTold, undefinedName } from '../sdk/names.js'
import { text as textOf } from '../sdk/text.js'
import { lowered } from './lower.js'
import { nothingThere } from './reads.js'
import { neverTheSame } from './same.js'
import { typeless } from './typeless.js'

// What a script can import besides others: the same files as a plugin that is built.
const asBytes = ['png', 'ogg', 'nbt', 'bin']
const asText = ['txt', 'html', 'css', 'svg', 'sql', 'mcfunction']
export const endingOf = path => /\.(\w+)$/.exec(path)?.[1].toLowerCase()
const isCode = path => ['js', 'ts'].includes(endingOf(path))

/**
 * Text that the engine can run, for a script and all that it imports, and where its lines are from. `pathOf(from, needed)`: which
 * file something is that another one imports. `given`: names that are there without an import. With it come the
 * files' own `texts`, what they call that there is not (`odd`), and the `blocks` that they look for: `[place, name, block]`.
 */
export function made(mains, pathOf, given = []) {
  const parts = []
  const [lines, texts, odd, blocks] = [[], {}, [], []]
  let line = 2
  const known = new Set(mains)
  for (const file of known) {
    let module
    try {
      const text = (texts[file] = textOf(host.read(file)))
      module = lowered(endingOf(file) === 'ts' ? typeless(text) : text)
    } catch (error) {
      if (!error.loc) throw error
      const { line, column } = error.loc
      throw new SyntaxError(`${file}:${line}:${column + 1}: ${error.message.replace(/ \(\d+:\d+\)$/, '')}`)
    }
    const { needs, calls, idle, reads, same, sets, forms, body } = module
    for (const [line, name, hasMain] of idle) {
      if (name === 'commands' || Object.hasOwn(tables.told, name)) odd.push(`${file}:${line}: \`${name}\` is nothing to the server: ${hasMain ? 'it belongs in `export default { ... }`' : 'it lacks an `export` before it'}`)
    }
    for (const [line, of, name] of calls) {
      const why = missing(of, name)
      if (why) odd.push(`${file}:${line}: ${why}`)
    }
    for (const [line, ...read] of reads) {
      const why = nothingThere(tables, asks, (of, block) => void blocks.push([`${file}:${line}`, of, block]), ...read)
      // (`player.world.explode()` reads `player.world` as well, and is told of first.)
      // (And that events have no object is told once of each of them.)
      const isTold = one => one.startsWith(`${file}:${line}: ${why.split(':')[0]}`) || (/^there is no event object/.test(why) && one.startsWith(`${file}:`) && one.endsWith(`: ${why}`))
      if (why && !odd.some(isTold)) odd.push(`${file}:${line}: ${why}`)
    }
    for (const [line, why] of neverTheSame(tables, same)) odd.push(`${file}:${line}: ${why}`)
    for (const [line, of, name] of sets) {
      const why = onlyTold(of, name)
      if (why) odd.push(`${file}:${line}: ${why}`)
    }
    for (const [line, of] of forms) {
      const [shown, asked] = of === 'server' ? ['server.showForm(player, ...)', 'ask(player, ...)'] : [`${of ?? 'player'}.showForm(...)`, `${of ?? 'player'}.ask(...)`]
      odd.push(`${file}:${line}: await ${shown} waits for nothing, and gives the number of the form: await ${asked} waits for the answer`)
    }
    for (const needed of needs) {
      const path = pathOf(file, needed)
      if (isCode(path)) known.add(path)
    }
    // (The first line of each says what it needs, and is nobody's.)
    parts.push(`${JSON.stringify(file)}: ($own, $import) => {${body}\n},`)
    lines.push([line, '', 0], [line + 1, file, 1])
    line += body.split('\n').length + 1
  }
  return { code: `(function (${['$async', '$each', ...given].join(', ')}) { 'use strict'; return {\n${parts.join('\n')}\n} })`, lines, texts, odd, blocks }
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

/** Runs what `made` gave: a function that gives the exports of a file. `modules(path)`: those that are no file. */
export function used({ code, lines }, pathOf, modules, given = []) {
  globalThis.__flint_script = lines
  const files = (0, eval)(code)(run, each, ...given)
  const all = new Map()
  return function use(path) {
    const there = all.get(path) ?? modules(path)
    if (there) {
      all.set(path, there)
      return there
    }
    const exports = {}
    all.set(path, exports)
    const ending = endingOf(path)
    if (Object.hasOwn(files, path)) {
      const own = (given, ofAnother) => {
        const { default: main, ...others } = Object.getOwnPropertyDescriptors(given)
        Object.defineProperties(exports, main && !ofAnother ? { default: main, ...others } : others)
      }
      const take = (needed, names, line) => {
        const found = use(pathOf(path, needed))
        for (const name of names) {
          if (!(name in found)) {
            const [, why] = (needed === 'flint-plugin' && undefinedName(name)?.match(/: (.*)/)) || []
            throw new SyntaxError(`${path}:${line}: '${needed}' has no \`${name}\`${why ? `: ${why}` : ''}`)
          }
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
      else throw new TypeError(`${path}: a script can import files that end in js, ts, json, ${[...asBytes, ...asText].join(', ')}`)
    }
    return exports
  }
}
