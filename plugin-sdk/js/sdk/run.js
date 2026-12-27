// The plugin as Flint sees it: what the world `plugin` in `flint.wit` asks for, around what the
// plugin's own module exports.
import { loggedBefore, shuffle, trace } from './globals.js'
import * as module from 'flint:user'
import project from 'flint:project'
import { events as known, others, told as toldOf, types } from 'flint:tables'
import { convert } from './convert.js'
import { formsOf } from './forms.js'
import { heard, over, pack, unpack } from './jobs.js'
import { LandChunk } from './land.js'
import { socketNews, tcpNews } from './lines.js'
import { clicked, closed } from './menus.js'
import { close } from './names.js'
import { runJobs } from './promise.js'
import { nowRunning, server } from './server.js'
import { asWritten, known as settings, settingsOf } from './settings.js'
import { dueTask } from './time.js'
import { arrived, gone } from './waiting.js'
import { answered } from './web.js'
import { own, sayWord } from './words.js'

if (!Object.keys(module).length) throw new TypeError('the plugin exports nothing: it has to `export default plugin({ ... })`')
const plugin = module.default ?? module
if (plugin === null || typeof plugin !== 'object') throw new TypeError('the plugin has to `export default` an object')

const about = ['id', 'name', 'version', 'description', 'authors', 'needs', 'clashes', 'offers', 'asked', 'updates']
const odd = []
const written = { enable: 'enable() { ... }', disable: 'disable() { ... }', every: "every(1, () => { ... }) in enable" }
/** The events somebody may have meant by `name`, of which there is none. */
function eventsLike(name) {
  const word = name.slice(2).replace(/^Player(?=[A-Z])/, '')
  const [short, whole] = [word, name.slice(2)].map(one => one[0].toLowerCase() + one.slice(1))
  if (`on${word}` in known) return [`on${word}`]
  return (others[whole] ?? others[short])?.map(one => written[one] ?? one) ?? close(name, Object.keys(known))
}
// What a plugin has by other names elsewhere.
const besides = {
  authors: ['author'],
  needs: ['depend', 'depends', 'dependencies', 'requires', 'softDepend', 'softdepend', 'loadAfter'],
  clashes: ['conflicts', 'incompatible'],
  commands: ['command'],
  settings: ['config', 'configuration', 'setting', 'defaultConfig'],
  content: ['contents'],
  'enable() { ... }': ['init', 'initialize', 'start', 'setup', 'load', 'main', 'enabled', 'ready'],
  'disable() { ... }': ['stop', 'unload', 'shutdown', 'disabled'],
  'onJoin(player) { ... } and the other events, each beside `enable`': ['events', 'event', 'listeners', 'handlers', 'listen'],
}
const wrong = []
// (What the plugin calls itself, `this.start()`, is its own business.)
const code = [...Object.values(plugin), ...Object.values(plugin.commands ?? {}).flatMap(one => [one, one?.run])].filter(one => typeof one === 'function').join('\n')
for (const name of Object.keys(plugin).filter(name => !code.includes(`.${name}`))) {
  const [ours] = Object.entries(besides).find(([, theirs]) => theirs.includes(name)) ?? []
  const event = `on${name[0]?.toUpperCase()}${name.slice(1)}`
  const meant = ours ?? (typeof plugin[name] === 'function' && Object.hasOwn(known, event) ? event : undefined)
  if (meant) odd.push(`\`${name}\` beside \`enable\` is the plugin's own and nothing to the server: did you mean ${meant}?`)
}
for (const name of Object.keys(plugin)) {
  const event = Object.keys(known).find(event => event.toLowerCase() === name.toLowerCase())
  if (event !== name && (event || /^on[A-Z]/.test(name)) && !(name in known)) {
    const meant = event ? [event] : eventsLike(name)
    wrong.push(`there is no event \`${name}\`${meant.length ? `: did you mean ${meant.join(', ')}?` : ''}`)
  }
  if ((name === 'tags' || Object.hasOwn(types.Content[1], name)) && Array.isArray(plugin[name]) && typeof plugin[name][0] === 'object') {
    odd.push(`nothing comes of \`${name}\` beside \`enable\`: what a plugin adds belongs in \`content: { ${name}: [...] }\``)
  }
}

// `onInteract(player, item)`: what comes second is the hand.
for (const [name, told] of Object.entries(toldOf)) {
  const [, takes] = (typeof plugin[name] === 'function' && /^[\w$*\s]*\(([\w$,\s]*)\)/.exec(plugin[name])) || []
  const names = takes?.split(',').map(one => one.trim()) ?? []
  if (names.some((one, i) => one.length > 1 && told.includes(one) && one !== told[i])) odd.push(`${name}(${names.join(', ')}) is told other things, or in another order: ${name}(${told.join(', ')})`)
}

if (wrong.length) throw new TypeError(wrong.join('\n  '))

// ----- who it is and what it adds: made once, when the plugin is built -----

const said = Object.fromEntries(about.filter(key => plugin[key] !== undefined).map(key => [key, plugin[key]]))
const who = { ...project, ...said, settings: settingsOf(plugin.settings ?? {}) }
const self = convert('PluginInfo', { ...who, name: who.name ?? who.id }, 'the plugin')

for (const { name, takes } of self.settings) settings.set(name, takes.tag === 'choice' ? 'text' : takes.tag)

const folders = { block: 'block', item: 'item', 'entity-type': 'entity_type', fluid: 'fluid', biome: 'worldgen/biome', 'damage-type': 'damage_type' }
function tagFile({ kind, tag, members }, i) {
  if (!Object.hasOwn(folders, kind)) throw new TypeError(`content.tags[${i}].kind has to be one of ${Object.keys(folders).join(', ')}`)
  const [, namespace = 'minecraft', name] = /^#?(?:([^:]*):)?(.*)$/.exec(tag)
  return { path: `${namespace}/tags/${folders[kind]}/${name}.json`, contents: { values: members } }
}
function contentOf({ tags = [], worldFiles = [], ...rest }) {
  const files = new Map()
  for (const file of tags.map(tagFile)) {
    const there = files.get(file.path)
    if (there) there.contents.values.push(...file.contents.values)
    else files.set(file.path, { ...file, contents: { values: [...file.contents.values] } })
  }
  return convert('Content', { ...rest, worldFiles: [...worldFiles, ...files.values()] }, 'content')
}
const contentNow = () => contentOf((typeof plugin.content === 'function' ? plugin.content() : plugin.content) ?? {})
// (That of a pack is read when the server asks for it, and not kept here: see scripts/pack.js.)
const adds = plugin.content?.later ? undefined : contentNow()

// A part of a command: `'give'` is that word, `{ count: { whole: [1, 64] } }` has a name and what it takes.
const partOf = part => {
  if (typeof part === 'string') return { name: part }
  if (part === null || typeof part !== 'object' || 'takes' in part) return part
  const [[name, takes] = [], ...more] = Object.entries(part)
  return name === undefined || more.length ? part : { name, takes }
}
/** The ways to write a command: lists of parts, or texts such as `give <to:player> [count:1..64]`. */
const waysOf = (forms, where) => {
  if (typeof forms === 'string') return formsOf(forms, where)
  if (!Array.isArray(forms)) return forms
  return forms.flatMap((form, i) => (typeof form === 'string' ? formsOf(form, `${where}[${i}]`) : [Array.isArray(form) ? form.map(partOf) : form]))
}
const commands = new Map()
for (const [name, command] of Object.entries(plugin.commands ?? {})) {
  // (A command that only ever says the same is its text: `rules: 'Be nice.'`.)
  const { run, complete, forms, ...more } = typeof command === 'function' ? { run: command } : typeof command === 'string' ? { run: () => command } : (command ?? {})
  if (typeof run !== 'function') throw new TypeError(`commands.${name} has no \`run\``)
  // (The server knows how one with forms is used.)
  const written = { usage: forms ? '' : `/${name}`, forms: waysOf(forms, `commands.${name}.forms`), ...more, name }
  const spec = convert('CommandSpec', written, `commands.${name}`)
  const words = new Set(spec.forms.flat().filter(part => part.takes.tag === 'word').map(part => part.name))
  commands.set(name, { run, complete, typed: Boolean(spec.forms.length), words, spec })
}

// The one somebody typed: a command's own name comes before another's alias.
const lower = name => name.toLowerCase()
const commandOf = name =>
  commands.get(name) ?? [...commands].find(([own]) => lower(own) === name)?.[1] ?? [...commands.values()].find(c => c.spec.aliases.some(a => lower(a) === name))

// Words that texts can hold in braces, by what stands behind the plugin's id and a dot.
const words = new Map()
for (const [name, word] of Object.entries(plugin.words ?? {})) {
  const { say, description = '' } = typeof word === 'function' ? { say: word } : word
  if (typeof say !== 'function') throw new TypeError(`words.${name} has no \`say\``)
  words.set(`${self.id}.${name}`, { say, description })
}
own.names = new Set(words.keys())
own.say = (word, detail, about) => {
  const known = words.get(word)
  return known && call(`the word ${word}`, () => known.say.call(plugin, about, detail))
}

const jobs = plugin.jobs ?? {}
for (const name in jobs) if (typeof jobs[name] !== 'function') throw new TypeError(`jobs.${name} has to be a function`)

const land = plugin.land ?? {}
if (typeof land !== 'function') for (const name in land) if (typeof land[name] !== 'function') throw new TypeError(`land.${name} has to be a function`)

runJobs()
const early = loggedBefore()

// ----- running -----

const failed = (what, error) => server.log('error', `${what} failed: ${trace(error)}`)

/** Runs a part of the plugin, and what its promises have come to. An `async` function that did not have to wait for
 *  anything has its answer by then; whoever else has one is heard by `late`. */
function call(what, run, late) {
  let result
  let now = true
  try {
    result = run()
    if (typeof result?.then === 'function') {
      const promise = result
      result = undefined
      promise.then(value => void (now ? (result = value) : late?.(value)), error => failed(what, error))
    }
  } catch (error) {
    failed(what, error)
  }
  for (const reason of runJobs()) failed(what, reason)
  now = false
  return result
}

/** What a handler returned, as the answer the event wants. Nothing: let it happen. */
function answer(event, value) {
  const type = known[event]
  if (event === 'onComplete' || event === 'onWord') return value === undefined || value === null ? undefined : convert(type, value, event)
  const yes = event === 'onAsk' ? 'pass' : 'allow'
  try {
    return convert(type, value === undefined || value === true ? yes : value === false ? 'cancel' : value, `what ${event} returns`)
  } catch (error) {
    failed(event, error)
    return convert(type, yes, event)
  }
}

/** What to say of `block === 'stone'` or `block === 'minecraft:grass_block'`: a block is its whole id, with its state. */
function neverThat([place, of, block]) {
  let whole
  try {
    whole = server.turnedBlock(block, 'none', 'none')
  } catch {
    return `${place}: there is no block '${block}'`
  }
  if (whole === block) return []
  return `${place}: ${of} is never '${block}', but ${whole.includes('[') ? `with its state, such as '${whole}': ${of}.startsWith('${whole.split('[')[0]}[') asks for all of them` : `the whole id, '${whole}'`}`
}

const tooLate = new Set()
/** What an `async` handler had to say after all, and nobody could wait for. */
function answeredLate(event, value) {
  if (tooLate.has(event) || value === undefined || value === true) return
  try {
    convert(known[event], value === false ? 'cancel' : value, event)
  } catch {
    return // (It never was an answer.)
  }
  tooLate.add(event)
  server.log('warn', `what ${event} returned came too late: it had waited for something (\`await\`), and the event cannot wait. Decide before the first \`await\``)
}

// Commands that the plugin object holds.
function runCommand(sender, name, args) {
  const command = commandOf(name)
  if (!command) return undefined
  const player = sender.tag === 'player' ? sender.val : undefined
  let now = true
  const reply = message => {
    if (now) server.reply(message)
    else if (player) server.sendMessage(player, message)
    else server.log('info', message)
  }
  // A text that comes back is the answer.
  const refuse = why => (now ? server.refuse(why) : reply(`§c${why}`))
  const heard = said => (typeof said === 'string' ? void reply(said) : said)
  const values = command.typed ? server.commandValues() : []
  const given = Object.fromEntries(values.map(({ name, value }) => [name, value.val]))
  // What follows the call: what was typed, without the words that are always the same.
  const told = command.typed ? values.filter(({ name }) => !command.words.has(name)).map(({ value }) => value.val) : args
  // Whoever wrote the command thought of players only.
  const noPlayer = error => {
    if (!player && error instanceof TypeError && /undefined|: player is /.test(error.message)) error.message += ` (no player ran /${name}: \`player\` is undefined then)`
    throw error
  }
  let done
  try {
    done = call(`/${name}`, () => {
      try {
        const said = command.run.call(plugin, { player, args, given, command: name, reply, refuse }, ...told)
        return typeof said?.then === 'function' ? said.then(heard).catch(noPlayer) : heard(said)
      } catch (error) {
        noPlayer(error)
      }
    })
  } finally {
    now = false
  }
  return done === false ? 'cancel' : 'allow'
}
function completeCommand(sender, name, args) {
  const command = commandOf(name)
  if (!command?.complete) return undefined
  const player = sender.tag === 'player' ? sender.val : undefined
  const typed = (args.at(-1) ?? '').toLowerCase()
  const found = call(`the completion of /${name}`, () => command.complete.call(plugin, { player, args, command: name }))
  return (found ?? []).map(String).filter(word => word.toLowerCase().startsWith(typed))
}

const formAnswer = ({ tag, val }) => (tag === 'closed' ? undefined : tag === 'values' ? val.map(value => (value.tag === 'empty' ? undefined : value.val)) : val)

/** Calls what waits for that. `undefined`: nobody of the SDK's does. */
function tell(what, listeners) {
  if (!listeners) return undefined
  for (const run of listeners) call(what, run)
  return 'allow'
}

// What the SDK does with an event itself. `undefined`: it is the plugin's.
const first = {
  onCommand: runCommand,
  onComplete: completeCommand,
  onWord: sayWord,
  onTimer: task => {
    const due = dueTask(task)
    if (!due) return undefined
    call('a task', due)
    return 'allow'
  },
  onFormResponse: (player, form, response) => (arrived('form', form, formAnswer(response)) ? 'allow' : undefined),
  onMenuClick: (player, menu, slot, click) => tell(`the click on slot ${slot}`, clicked(menu, slot, click)),
  onMenuClose: (player, menu, items) => (closed(menu, items) ? 'allow' : undefined),
  onPlaceFound: (request, found) => (arrived('place', request, found) ? 'allow' : undefined),
  onHttpResponse: (request, response) => (answered(request, response) ? 'allow' : undefined),
  onSocket: (socket, event) => tell('what listens to a web socket', socketNews(socket, event)),
  onTcp: (line, event) => tell('what listens to a TCP line', tcpNews(line, event)),
  onQuit: player => void gone(player.id),
  onJobDone: (job, name, end) => (over(job, end) ? 'allow' : undefined),
  onJobProgress: (job, name, part) => {
    const told = heard(job, part)
    return tell(`what the job ${name} tells`, told && [told])
  },
}

export const events = Object.fromEntries(
  Object.keys(known).map(event => {
    const [mine, theirs] = [first[event], plugin[event]]
    // An event nobody here wants is one Flint need not send again.
    if (!mine && typeof theirs !== 'function') return [event, () => (event === 'onComplete' || event === 'onWord' ? undefined : convert(known[event], 'unhandled', event))]
    return [
      event,
      (...args) => {
        let result = mine?.(...args)
        if (event === 'onSettingsChange') args = [args[0].map(asWritten)]
        if (result === undefined && typeof theirs === 'function') result = call(event, () => theirs.apply(plugin, args), value => answeredLate(event, value))
        else if (mine) for (const reason of runJobs()) failed(event, reason)
        return answer(event, result)
      },
    ]
  }),
)

// A job. This is a copy of the plugin that is asked nothing else: it was not enabled.
events.runJob = (name, input) => {
  nowRunning()
  shuffle()
  const job = Object.hasOwn(jobs, name) ? jobs[name] : undefined
  let end
  const not = error => void (end = { tag: 'failed', val: trace(error) })
  const done = found => void (end = { tag: 'done', val: pack(found) })
  try {
    if (!job) return convert(known.runJob, plugin.runJob?.(name, input) ?? 'unhandled', 'what runJob returns')
    const found = job.call(plugin, unpack(input), { progress: part => server.jobProgress(pack(part)) })
    if (typeof found?.then === 'function') found.then(done).then(undefined, not)
    else done(found)
  } catch (error) {
    not(error)
  }
  for (const reason of runJobs()) failed(`the job ${name}`, reason)
  return end ?? { tag: 'failed', val: 'it waits for something that does not come in a job: no ticks pass there, and nobody answers' }
}

// A chunk of land. This copy of the plugin does nothing else, and is asked for one after another.
events.makeChunk = wanted => {
  nowRunning()
  const make = typeof land === 'function' ? land : Object.hasOwn(land, wanted.land) ? land[wanted.land] : undefined
  try {
    if (!make) {
      const all = Object.keys(land)
      if (all.length) return { tag: 'failed', val: `there is no land.${wanted.land}, only ${all.join(', ')}` }
      return convert(known.makeChunk, plugin.makeChunk?.(wanted) ?? 'unhandled', 'what makeChunk returns')
    }
    const chunk = new LandChunk(wanted)
    const waits = typeof make.call(plugin, chunk)?.then === 'function'
    for (const reason of runJobs()) failed(`the land ${wanted.land}`, reason)
    if (waits) return { tag: 'failed', val: 'land is made at once: a function for it cannot be `async`' }
    return { tag: 'made', val: chunk.made }
  } catch (error) {
    return { tag: 'failed', val: trace(error) }
  }
}

export const info = () => self
export const content = () => adds ?? contentNow()
export function enable() {
  nowRunning()
  shuffle()
  for (const line of early) server.log('info', line)
  for (const line of [...odd, ...(globalThis.__flint_odd ?? []), ...(globalThis.__flint_blocks ?? []).flatMap(neverThat)]) server.log('warn', line)
  try {
    for (const { spec } of commands.values()) server.registerCommand(spec)
    for (const [name, { description }] of words) server.registerWord({ name, description })
    const result = plugin.enable?.()
    // An `enable` that waits for something goes on later: from then on its errors are logged.
    let started = false
    let error
    result?.then?.(undefined, reason => (started ? failed('enable', reason) : (error = [reason])))
    for (const reason of runJobs()) failed('enable', reason)
    if (error) throw error[0]
    started = true
  } catch (error) {
    throw trace(error)
  }
}
export function disable() {
  call('disable', () => plugin.disable?.())
}
