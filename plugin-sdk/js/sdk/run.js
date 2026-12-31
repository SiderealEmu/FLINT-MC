// The plugin as Flint sees it: what the world `plugin` in `flint.wit` asks for, around what the
// plugin's own module exports.
import { loggedBefore, shuffle, trace } from './globals.js'
import * as module from 'flint:user'
import project from 'flint:project'
import { events as known, kinds, others, told as toldOf, types } from 'flint:tables'
import './ask.js'
import { commandsOf, functionsOf, partAt, permissionsOf } from './commands.js'
import { turnOf } from './cooldown.js'
import { convert, inTicks, known as spoken, together } from './convert.js'
import { askedInVain, nowKept, storage } from './index.js'
import { heard, over, pack, unpack } from './jobs.js'
import { LandChunk } from './land.js'
import { socketNews, tcpNews } from './lines.js'
import { clicked, closed } from './menus.js'
import { close, notOfCall, paramsOf } from './names.js'
import { runJobs } from './promise.js'
import { ownOf } from './own.js'
import { areWords, clickable } from './parts.js'
import { begin, end } from './people.js'
import { recipesOf } from './recipes.js'
import { dresses, nowRunning, server, sorts } from './server.js'
import { plain } from './shapes.js'
import { standingOf } from './standing.js'
import { lookAtAll } from './table.js'
import { asWritten, known as settings, settings as asTheyAre, settingsOf } from './settings.js'
import { dueTask, isAnythingEarly, startEarly } from './time.js'
import { arrived, gone, landOf } from './waiting.js'
import { answered } from './web.js'
import { addsNothing, wholeOf } from './whole.js'
import { own, sayWord } from './words.js'

if (!Object.keys(module).length && !isAnythingEarly()) throw new TypeError('the plugin exports nothing: it has to `export default plugin({ ... })`')
askedInVain()
const plugin = wholeOf(module)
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
  "asked: 'first', for a plugin that forbids things? There are no priorities": ['priority', 'loadOrder'],
  commands: ['command'],
  settings: ['config', 'configuration', 'setting', 'defaultConfig'],
  "every('5s', () => { ... }) in `enable`": ['tick', 'ticks', 'schedule', 'scheduled', 'timer', 'timers', 'tasks', 'interval', 'intervals', 'cron', 'every'],
  content: ['contents'],
  permissions: ['permission', 'perms'],
  npcs: ['npc', 'people'],
  holograms: ['hologram', 'floatingTexts', 'floatingText'],
  'enable() { ... }': ['init', 'initialize', 'start', 'setup', 'load', 'main', 'enabled', 'ready'],
  'disable() { ... }': ['stop', 'unload', 'shutdown', 'disabled'],
  'onJoin(player) { ... } and the other events, each beside `enable`': ['events', 'event', 'listeners', 'handlers', 'listen'],
}
const wrong = []
// (What the plugin calls itself, `this.start()`, is its own business.)
const code = [...Object.values(plugin), ...functionsOf(plugin.commands ?? {})].filter(one => typeof one === 'function').join('\n')
for (const name of Object.keys(plugin).filter(name => !code.includes(`.${name}`))) {
  const [ours] = Object.entries(besides).find(([, theirs]) => theirs.includes(name)) ?? []
  const event = `on${name[0]?.toUpperCase()}${name.slice(1)}`
  // (`export const info = { name: 'Shop', depends: ['bank'] }`)
  const said = ['info', 'meta', 'metadata', 'manifest', 'pluginInfo'].includes(name) ? about.filter(one => [one, ...(besides[one] ?? [])].some(its => Object.hasOwn(Object(plugin[name]), its))) : []
  const meant = said.length ? `${said.join(', ')}, each by itself` : ours ?? (typeof plugin[name] === 'function' && Object.hasOwn(known, event) ? event : undefined)
  if (meant) odd.push(`\`${name}\` beside \`enable\` is the plugin's own and nothing to the server: did you mean ${meant}${meant.includes('?') ? '' : '?'}`)
}
for (const name of Object.keys(plugin)) {
  const event = Object.keys(known).find(event => event.toLowerCase() === name.toLowerCase())
  // (All others are called so, too.)
  if (['onEnable', 'onDisable'].includes(name) && plugin[name.slice(2).toLowerCase()] === undefined) continue
  if (event !== name && (event || /^on[A-Z]/.test(name)) && !(name in known)) {
    const meant = event ? [event] : eventsLike(name)
    wrong.push(`there is no event \`${name}\`${meant.length ? `: did you mean ${meant.join(', ')}?` : ''}`)
  }
  const theirs = (name === 'tags' || Object.hasOwn(types.Content[1], name)) && !code.includes(`.${name}`) && plugin[name] && Object.values(plugin[name])
  if (theirs?.length && theirs.every(one => one && typeof one === 'object')) {
    odd.push(addsNothing(name, plugin[name]))
  }
}

// `onInteract(player, item)`: what comes second is the hand.
for (const [name, told] of Object.entries(toldOf)) {
  const [, takes] = (typeof plugin[name] === 'function' && /^[\w$*\s]*\(([\w$,\s]*)\)/.exec(plugin[name])) || []
  const names = takes?.split(',').map(one => one.trim()) ?? []
  if (names.some((one, i) => one.length > 1 && told.includes(one) && one !== told[i])) odd.push(`${name}(${names.join(', ')}) is told other things, or in another order: ${name}(${told.join(', ')})`)
}

if (typeof plugin.onCommand === 'function' && plugin.commands && !code.includes('registerCommand'))
  odd.push('`onCommand` hears nothing of what is in `commands`, which goes to its `run`: `onPlayerCommand(player, line)` hears of every command that a player types')

// (With what the script reads that is nowhere: `loaded` in scripts/script.js.)
globalThis.__flint_odd = [...odd, ...(globalThis.__flint_odd ?? [])]

if (wrong.length) throw new TypeError(wrong.join('\n  '))

// ----- who it is and what it adds: made once, when the plugin is built -----

const said = Object.fromEntries(about.filter(key => plugin[key] !== undefined).map(key => [key, plugin[key]]))
const who = { ...project, ...said, settings: settingsOf(plugin.settings ?? {}) }
const self = convert('PluginInfo', { ...who, name: who.name ?? who.id }, 'the plugin')

for (const { name, takes } of self.settings) settings.set(name, takes.tag === 'choice' ? 'text' : takes.tag)
// (`export const settings = { radius: 5 }`, and `settings.radius` further down: that object is what the owner made of it, too.)
if (plugin.settings && !Array.isArray(plugin.settings) && !Object.isSealed(plugin.settings)) {
  for (const name of Object.keys(plugin.settings)) {
    Object.defineProperty(plugin.settings, name, { get: () => asTheyAre[name], set: value => void (asTheyAre[name] = value), enumerable: true, configurable: true })
  }
}
// (`this.settings.radius` as well.)
if (plugin.settings && Object.getOwnPropertyDescriptor(plugin, 'settings')?.writable && !Object.isFrozen(plugin)) plugin.settings = asTheyAre
// (`storage: { wins: {} }`: what is in the storage as long as nothing else is. `this.storage` is all that is.)
const begins = Object.getPrototypeOf(plugin.storage ?? 0) === Object.prototype && plugin.storage !== storage ? plugin.storage : {}
if (plugin.storage === begins && Object.getOwnPropertyDescriptor(plugin, 'storage')?.writable && !Object.isFrozen(plugin)) plugin.storage = storage

const folders = { block: 'block', item: 'item', 'entity-type': 'entity_type', fluid: 'fluid', biome: 'worldgen/biome', 'damage-type': 'damage_type', structure: 'worldgen/structure' }
function tagFile({ kind, tag, members }, i) {
  if (!Object.hasOwn(folders, kind)) throw new TypeError(`content.tags[${i}].kind has to be one of ${Object.keys(folders).join(', ')}`)
  const [, namespace = 'minecraft', name] = /^#?(?:([^:]*):)?(.*)$/.exec(tag)
  return { path: `${namespace}/tags/${folders[kind]}/${name}.json`, contents: { values: members } }
}
// (`tags: { item: { gems: ['diamond'] } }`)
const tagsIn = tags => (Array.isArray(tags) ? tags : Object.entries(tags).flatMap(([kind, own]) => Object.entries(own).map(([tag, members]) => ({ kind, tag, members: [members].flat() }))))
function contentOf({ tags = [], worldFiles = [], ...rest }) {
  const files = new Map()
  for (const file of tagsIn(tags).map(tagFile)) {
    const there = files.get(file.path)
    if (there) there.contents.values.push(...file.contents.values)
    else files.set(file.path, { ...file, contents: { values: [...file.contents.values] } })
  }
  if (Array.isArray(rest.recipes)) rest.recipes = recipesOf(rest.recipes)
  return convert('Content', { ...rest, worldFiles: [...worldFiles, ...files.values()] }, 'content')
}
const contentGiven = () => (typeof plugin.content === 'function' ? plugin.content() : plugin.content) ?? {}
// (That of a pack is read when the server asks for it, and not kept here: see scripts/pack.js.)
const later = plugin.content?.later === true
const withNames = adds => {
  for (const { name } of [...adds.items, ...adds.blocks, ...adds.mobs]) spoken.things.set(name, `${self.id}:${name}`)
  spoken.skins = new Set(adds.skins.map(skin => skin.name))
  return adds
}
let [ownEvents, adds, standing] = [new Map()]
together(tell => {
  if (!later) {
    const [ours, theirs] = ownOf(contentGiven(), self.id, { kinds, told: toldOf }, at => server.block(at), tell)
    ownEvents = theirs
    tell(() => (adds = withNames(contentOf(ours))))
  }
  tell(() => (standing = standingOf(plugin)))
  if (!later) tell(() => standing?.check())
})
for (const [event, what, fits, run] of standing.heard) ownEvents.set(event, [...(ownEvents.get(event) ?? []), { what, fits, run }])

// A plugin is not asked about what it does itself, but its own mobs hear when they begin, whoever spawns them.
const { spawnEntity } = server
const beginnings = ownEvents.get('onEntitySpawn')
if (beginnings) {
  server.spawnEntity = (...given) => {
    const id = spawnEntity(...given)
    const entity = server.getEntity(id)
    for (const { what, fits, run } of beginnings) {
      if (!entity || !fits([entity])) continue
      try {
        run.call(plugin, entity)?.then?.(undefined, error => failed(what, error))
      } catch (error) {
        failed(what, error)
      }
    }
    return id
  }
}

const commands = commandsOf(plugin.commands ?? {})
const permissions = permissionsOf(plugin.permissions ?? {})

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

const numbers = ['f32', 'f64', 'u8', 'u16', 'u32', 'u64', 's32', 's64']
/** `onDamage: (player, amount) => amount / 2` and `onChat: (player, text) => text.trim()`: the first way to answer that takes such a value. */
function inItsCase(type, value) {
  const [kind, cases] = types[type] ?? []
  if (kind !== 'variant' || (typeof value === 'string' && (value.toLowerCase() in cases || /^(allow|cancel|deny)$/i.test(value)))) return value
  const of = takes => Object.keys(cases).find(name => cases[name] && takes(cases[name]))
  const [text, number] = ['string', 'number'].map(is => typeof value === is)
  // (One line of a sign or one item is a list as well.)
  const name = number ? of(type => numbers.includes(type)) : ((text && of(type => type === 'string')) || ((text || Array.isArray(value)) && of(([is]) => is === 'list'))) || undefined
  return name ? { [name]: value } : value
}

/** `onJoin: player => seen.push(player.name)`: what comes out of that is no answer to the event, and was not meant as one. */
const noAnswer = (type, value) =>
  value === undefined || value === null || typeof value === 'number' || typeof value === 'bigint' || value instanceof Map || value instanceof Set || (Array.isArray(value) && types[type]?.[0] === 'enum')

const notSaid = event => `what ${event} returns is a text, and nobody reads it: \`onAnnounce(player, kind, message)\` can return { rewrite: '...' } for what all read of it`
const notStopped = new Set()
/** `onQuit: () => false`: said once. */
function cannotStop(event) {
  if (notStopped.has(event)) return
  notStopped.add(event)
  const before = { onJoin: '`onLogin` can keep somebody out', onDeath: '`onDying` can save them', onEntityDeath: '`onDying` can save them' }[event]
  server.log('warn', `${event} only tells, and what it returns stops nothing${before ? `: ${before}` : ''}`)
}

/** What a handler returned, as the answer the event wants. Nothing: let it happen. */
function answer(event, value) {
  const type = known[event]
  if (event === 'onComplete' || event === 'onWord') return value === undefined || value === null ? undefined : convert(type, value, event)
  // (Nobody asked: it has happened already, or happens in any case.)
  if (type === 'Heard') {
    if (value === false || value === 'cancel') cannotStop(event)
    else if (typeof value === 'string' && ['onJoin', 'onQuit', 'onDeath'].includes(event) && !['allow', 'unhandled'].includes(value)) failed(event, new TypeError(notSaid(event)))
    return value === 'unhandled' ? value : 'heard'
  }
  const yes = event === 'onAsk' ? 'pass' : 'allow'
  try {
    value = inItsCase(type, value)
    return convert(type, value === true || noAnswer(type, value) ? yes : value === false ? 'cancel' : value, `what ${event} returns`)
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
    if (known[event] === 'Heard') return
    convert(known[event], value === false ? 'cancel' : inItsCase(known[event], value), event)
  } catch {
    return // (It never was an answer.)
  }
  tooLate.add(event)
  server.log('warn', `what ${event} returned came too late: it had waited for something (\`await\`), and the event cannot wait. Decide before the first \`await\``)
}

// What a command's call says to whoever has just the player in mind.
const callOfPlayer = Object.create(
  Object.prototype,
  Object.fromEntries(
    [...Object.keys(types.Player[1]), ...Object.getOwnPropertyNames(sorts.Player)].map(name => [
      name,
      {
        configurable: true,
        get() {
          throw new TypeError(notOfCall(name))
        },
        set(value) {
          Object.defineProperty(this, name, { value, writable: true, enumerable: true, configurable: true })
        },
      },
    ]),
  ),
)
plain.add(callOfPlayer)
const callWith = own => Object.assign(Object.create(callOfPlayer), own)

// Commands that the plugin object holds.
function runCommand(sender, name, args) {
  const command = commandOf(name)
  if (!command) return undefined
  const part = partAt(command, args)
  const words = part.words.length
  args = args.slice(words)
  const player = sender.tag === 'player' ? sender.val : undefined
  let now = true
  const reply = message => {
    if (now && !(player && clickable(message))) server.reply(message)
    else if (player) server.sendMessage(player, message)
    else server.log('info', message)
  }
  // A text that comes back is the answer.
  let turn
  const refuse = why => {
    turn?.back()
    return now ? server.refuse(why) : reply(`§c${why}`)
  }
  const heard = said => {
    if (said === false) turn?.back()
    // (`return lines`: each is a line.)
    const lines = typeof said === 'string' || areWords(said) ? [said] : Array.isArray(said) && said.every(line => typeof line === 'string') ? said : undefined
    return lines ? lines.forEach(reply) : said
  }
  // (The server asks for what the whole command needs.)
  if (words && player && !(part.permission ? server.hasPermission(player.id, part.permission) : player.opLevel >= part.opLevel)) {
    server.refuse(`You may not use /${[name, ...part.words].join(' ')}`)
    return 'allow'
  }
  if (part.forPlayer && !player) {
    server.refuse('A player is required to run this command here')
    return 'allow'
  }
  if (part.cooldown && player) {
    turn = turnOf(player, [name, ...part.called].join(' '), part.cooldown)
    if (turn.wait) {
      server.refuse(turn.wait)
      return 'allow'
    }
  }
  const values = part.typed ? server.commandValues().slice(words) : []
  // (A text at the end can be typed in quotes, as anywhere else.)
  const said = values.map(({ name, value }) => [name, part.last.includes(name) && typeof value.val === 'string' ? value.val.replace(/^"([^"]*)"$/, '$1') : value.val])
  for (const one of said) {
    if (!part.times.has(one[0])) continue
    const [name, typed] = one
    one[1] = inTicks(typed)
    if (one[1] !== undefined) continue
    turn?.back()
    server.refuse(`${name}: "${typed}" is not a time such as 30s, 10m, 1h30m or 7d`)
    return 'allow'
  }
  said.push(...Object.entries(part.left).filter(([name]) => !said.some(([typed]) => typed === name)))
  const given = Object.fromEntries(said)
  // What follows the call: what was typed, without the words that are always the same.
  // (Of `flag <flag>` the second is the one that has a name.)
  const isWord = ([name], i) => part.fixed.has(name) && !(name in part.none && said.findLastIndex(([other]) => other === name) === i)
  const told = part.typed ? said.filter((one, i) => !isWord(one, i)).map(([, value]) => value) : part.whole ? [args] : args
  // (`args.amount` is as good as `amount`.)
  for (const name in given) if (!(name in args)) Object.defineProperty(args, name, { value: given[name], writable: true, configurable: true })
  // Whoever wrote the command thought of players only.
  const noPlayer = error => {
    turn?.back()
    if (!player && error instanceof TypeError && /undefined|: (player|entity|id|who|viewer|target) is /.test(error.message)) error.message += ` (no player ran /${name}: \`player\` is undefined then)`
    throw error
  }
  let done
  try {
    done = call(`/${name}`, () => {
      try {
        // (`sender.sendMessage('hi')`, as others have it, is the answer.)
        const said = part.run?.call(plugin, part.forPlayer ? player : callWith({ sendMessage: reply, isPlayer: !!player, ...part.none, ...given, player, args, given, command: name, reply, refuse }), ...told)
        return typeof said?.then === 'function' ? said.then(heard).catch(noPlayer) : part.run ? heard(said) : false
      } catch (error) {
        noPlayer(error)
      }
    })
  } finally {
    now = false
  }
  return done === false ? 'cancel' : 'allow'
}
/** What a `duration` could be: `5` is completed to `5s`, `5m`, `5h` and `5d`. */
function timesFor({ times, forms }, args) {
  const at = args.length - 1
  if (!times.size || !forms.some(form => times.has(form[at]?.name) && !form.slice(0, at).some(({ takes }) => takes.tag.endsWith('position')))) return undefined
  const typed = args[at] ?? ''
  return /^\d+$/.test(typed) ? [...'smhd'].map(unit => typed + unit) : ['30s', '10m', '1h', '1d', '7d'].filter(time => time.startsWith(typed))
}
/** The part that somebody is typing. (A place is three words.) */
function typedNow({ forms }, args) {
  const [form, at] = [forms.at(-1) ?? [], args.length - 1]
  if (form.slice(0, at).some(({ takes }) => takes.tag.endsWith('position'))) return undefined
  return form[at] ?? (['rest', 'text'].includes(form.at(-1)?.takes.tag) ? form.at(-1) : undefined)
}
function completeCommand(sender, name, args) {
  const command = commandOf(name)
  const part = command && partAt(command, args.slice(0, -1))
  if (!part) return undefined
  args = args.slice(part.words.length)
  const complete = part.complete ?? part.completes[typedNow(part, args)?.name]
  if (!complete) return timesFor(part, args)
  const player = sender.tag === 'player' ? sender.val : undefined
  // (`complete: player => ...`, `complete: text => ...`)
  const [who] = paramsOf(complete)
  if (who === 'player' && !player) return []
  const typed = args.at(-1) ?? ''
  const first = who === 'player' ? player : ['text', 'word', 'typed', 'prefix', 'current', 'partial', 'input'].includes(who) ? typed : callWith({ player, args, command: name })
  const found = call(`the completion of /${name}`, () => complete.call(plugin, first, args))
  return [...(found ?? [])].map(String).filter(word => word.toLowerCase().startsWith(typed.toLowerCase()))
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
  onMenuClick: (player, menu, slot, click) => tell(`the click on slot ${slot}`, clicked(player, menu, slot, click)),
  onMenuClose: (player, menu, items) => tell('the end of a menu', closed(player, menu, items)),
  onChunksReady: chunks => (arrived('land', landOf(chunks), chunks) ? 'allow' : undefined),
  onPlaceFound: (request, found) => (arrived('place', request, found) ? 'allow' : undefined),
  onHttpResponse: (request, response) => (answered(request, response) ? 'allow' : undefined),
  onSocket: (socket, event) => tell('what listens to a web socket', socketNews(socket, event)),
  onTcp: (line, event) => tell('what listens to a TCP line', tcpNews(line, event)),
  // (Whoever is back has another id: what is said of them is enough, see people.js.)
  onJoin: () => undefined,
  onQuit: player => void gone(player.id),
  onJobDone: (job, name, end) => (over(job, end) ? 'allow' : undefined),
  onJobProgress: (job, name, part) => {
    const told = heard(job, part)
    return tell(`what the job ${name} tells`, told && [told])
  },
}

export const events = Object.fromEntries(
  Object.keys(known).map(event => {
    const [mine, theirs, ofThings] = [first[event], plugin[event], ownEvents.get(event) ?? []]
    const dressed = (kinds[event] ?? []).map(dresses).flatMap((dress, i) => (dress ? [[i, dress]] : []))
    // An event nobody here wants is one Flint need not send again.
    if (!mine && typeof theirs !== 'function' && !ofThings.length) return [event, () => (event === 'onComplete' || event === 'onWord' ? undefined : convert(known[event], 'unhandled', event))]
    return [
      event,
      (...args) => {
        begin()
        for (const [i, dress] of dressed) if (args[i] !== undefined) args[i] = dress(args[i])
        let result = mine?.(...args)
        if (event === 'onSettingsChange') args = [args[0].map(asWritten)]
        // (What the item, the block or the mob says itself comes before what the plugin does.)
        for (const { what, fits, run } of ofThings) if (result === undefined && fits(args)) result = call(what, () => run.apply(plugin, args), value => answeredLate(event, value))
        if (result === undefined && typeof theirs === 'function') result = call(event, () => theirs.apply(plugin, args), value => answeredLate(event, value))
        else if (mine) for (const reason of runJobs()) failed(event, reason)
        // (`onChat: (player, message) => `[VIP] ${player.name}: ${message}``: that is the whole line, and not what they wrote.)
        if (event === 'onChat' && typeof result === 'string' && result.includes(args[0].name) && !args[1].includes(args[0].name)) result = { format: result }
        end()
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
export const content = () => adds ?? withNames(contentOf(contentGiven()))
export function enable() {
  nowRunning()
  shuffle()
  for (const line of early) server.log('info', line)
  // (`item.id === 'ruby'`: whose ruby it is, is known by now.)
  const whose = line => line.replace(/'minecraft:(\w+)'$/, (games, name) => (spoken.things.has(name) ? `'${spoken.things.get(name)}'` : games))
  for (const line of [...globalThis.__flint_odd.map(whose), ...(globalThis.__flint_blocks ?? []).flatMap(neverThat)]) server.log('warn', line)
  try {
    // (All that is wrong with them is told at once.)
    const wrong = new Set()
    // (Each call by its name, or the plugin's file would not ask for it: `namedIn` in lib/build.mjs.)
    const register = add => {
      try {
        add()
      } catch (error) {
        wrong.add(error.message)
      }
    }
    for (const spec of permissions) register(() => server.registerPermission(spec))
    const known = new Set(permissions.map(({ node }) => node))
    for (const [name, { spec, parts }] of commands) {
      for (const { words, permission: node, opLevel: defaultLevel } of parts) if (words.length && node && !known.has(node)) register(() => server.registerPermission({ node, description: `/${[name, ...words].join(' ')}`, defaultLevel }))
      register(() => server.registerCommand(spec))
    }
    if (wrong.size) throw new Error([...wrong].join('\n  '))
    for (const [name, { description }] of words) server.registerWord({ name, description })
    nowKept()
    for (const [name, value] of Object.entries(begins)) if (!(name in storage)) storage[name] = value
    startEarly()
    const result = (plugin.enable ?? plugin.onEnable)?.call(plugin)
    // An `enable` that waits for something goes on later: from then on its errors are logged.
    let started = false
    let error
    result?.then?.(undefined, reason => (started ? failed('enable', reason) : (error = [reason])))
    for (const reason of runJobs()) failed('enable', reason)
    if (error) throw error[0]
    started = true
    standing.start(call)
  } catch (error) {
    throw trace(error)
  }
}
export function disable() {
  begin()
  call('disable', () => (plugin.disable ?? plugin.onDisable)?.call(plugin))
  call('keeping what is in the storage', lookAtAll)
}
