// The commands that a plugin object holds, and what they are made of: `home: { run() {}, set: { run() {} }, delete() {} }` is
// `/home`, `/home set` and `/home delete`.
import { types } from 'flint:tables'
import { convert, ticks } from './convert.js'
import { formsOf, formsOfArgs } from './forms.js'
import { paramsOf, partsTaken } from './names.js'

// A part of a command: `'give'` is that word, `{ count: { whole: [1, 64] } }` has a name and what it takes.
const partOf = part => {
  if (typeof part === 'string') return { name: part }
  if (part === null || typeof part !== 'object' || 'takes' in part) return part
  const [[name, takes] = [], ...more] = Object.entries(part)
  return name === undefined || more.length ? part : { name, takes }
}
/** The ways to write a command: lists of parts, or texts such as `give <to:player> [count:1..64]`. */
const waysOf = (forms, where, last) => {
  if (typeof forms === 'string') return formsOf(forms, where, last)
  if (!Array.isArray(forms)) return forms
  return forms.flatMap((form, i) => (typeof form === 'string' ? formsOf(form, `${where}[${i}]`, last) : [Array.isArray(form) ? form.map(partOf) : form]))
}
/** A `duration` is a word to the server, and made into ticks here. `times`: what is called so. */
const withoutTimes = (forms, times) => {
  const plain = part => (part?.takes === 'duration' ? (times.add(part.name), { ...part, takes: 'text' }) : part)
  return Array.isArray(forms) ? forms.map(form => (Array.isArray(form) ? form.map(plain) : form)) : forms
}

const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value)

const levels = { everyone: 0, everybody: 0, all: 0, true: 0, op: 2, ops: 2, operator: 2, operators: 2, admin: 4, admins: 4, false: 4 }
/** The operator level that has something by itself: `'everyone'`, `'op'`, or the level. */
function levelOf(usual, where) {
  if (typeof usual !== 'number' && !Object.hasOwn(levels, usual)) throw new TypeError(`${where}.default is ${JSON.stringify(usual)}, not 'everyone', 'op' or the operator level that has it (0 to 4)`)
  return typeof usual === 'number' ? usual : levels[usual]
}
/** `permissions: { 'gems.give': 'Give gems away', 'gems.admin': { description: 'Reload the prices', default: 'op' } }`, as the server takes them. */
export function permissionsOf(given) {
  const all = Array.isArray(given) ? given.map(one => [isObject(one) ? (one.node ?? one.name) : one, one]) : Object.entries(given)
  return all.map(([node, own]) => {
    const where = `permissions["${node}"]`
    if (typeof own === 'string') own = own !== node && !Object.hasOwn(levels, own) ? { description: own } : { default: own }
    else if (!isObject(own)) own = { default: own }
    const { node: _, name, description, default: usual, ...more } = own
    if (usual !== undefined && usual !== node) more.defaultLevel ??= levelOf(usual, where)
    const { opLevel = 2, ...rest } = more
    return convert('PermissionSpec', { defaultLevel: opLevel, ...rest, node, description }, where)
  })
}
const spec = Object.keys(types.CommandSpec[1])
/** What stands beside the rest of a command and is a word behind it: a function, or an object that has one. */
const below = command => Object.entries(isObject(command) ? command : {}).filter(([name, one]) => !['run', 'complete', ...spec].includes(name) && isBelow(one))
const isBelow = one => typeof one === 'function' || (isObject(one) && (typeof one.run === 'function' || below(one).length > 0))

/** All functions of commands, for whoever looks into them. */
export const functionsOf = command => (typeof command === 'function' ? [command] : isObject(command) || Array.isArray(command) ? Object.values(command).flatMap(functionsOf) : [])

// What others call the two.
const others = {
  run: ['action', 'callback', 'exec', 'execute', 'executor', 'handle', 'handler', 'onCommand', 'onExecute'],
  complete: ['autocomplete', 'completer', 'completions', 'onTabComplete', 'tabComplete', 'tabCompleter'],
}
const word = name => ({ name, takes: { tag: 'word' } })
const rest = { name: 'args', takes: { tag: 'rest' } }

/** Commands and words behind one can be written as they are typed: `'home set'` is `home: { set: ... }`, and `'trust <friend:player>'` is `trust: { forms: '<friend:player>', ... }`. */
function byWords(all, where) {
  if (!all.some(([name]) => /\s/.test(name))) return all
  const whole = command => (typeof command === 'function' ? { run: command } : typeof command === 'string' ? { run: () => command } : command)
  const both = (one, other, where) => {
    const out = { ...whole(one) }
    for (const [name, more] of Object.entries(whole(other) ?? {})) {
      if (Object.hasOwn(out, name) && !(isBelow(out[name]) && isBelow(more) && name !== 'run')) throw new TypeError(`${where} is there twice: several ways to write a command are a list, forms: ['<to:player>', '<x> <y> <z>']`)
      out[name] = Object.hasOwn(out, name) ? both(out[name], more, `${where}.${name}`) : more
    }
    return out
  }
  const out = new Map()
  for (const [name, command] of all) {
    const [, words, forms] = /^([^<[]*)(.*)$/s.exec(name)
    const [first, ...more] = words.trim().split(/\s+/)
    const own = more.reduceRight((inner, word) => ({ [word]: inner }), forms ? { forms, ...whole(command) } : command)
    out.set(first, out.has(first) ? both(out.get(first), own, `${where}.${first}`) : own)
  }
  return [...out]
}

/** `command` and all below it, each with the words it is called by, and the ways to write them. `names`: what it is called itself. */
function partsOf(command, name, where, names) {
  // (A command that only ever says the same is its text: `rules: 'Be nice.'`.)
  let { run, complete, forms, ...more } = typeof command === 'function' ? { run: command } : typeof command === 'string' ? { run: () => command } : (command ?? {})
  // (`subcommands: { set: { ... } }`: in an object of their own.)
  const theirs = ['subcommands', 'subCommands'].find(name => typeof more[name] === 'object')
  if (theirs) {
    const { [theirs]: all, ...beside } = more
    more = { ...beside, ...(Array.isArray(all) ? Object.fromEntries(all.map(byName)) : all) }
  }
  let inner = below(more)
  for (const [ours, theirs] of Object.entries(others)) {
    const meant = theirs.find(name => typeof more[name] === 'function')
    if (meant && (ours === 'complete' || (!run && inner.length === 1))) throw new TypeError(`${where} has "${meant}", which means nothing there: did you mean ${ours}?`)
  }
  if (typeof run !== 'function' && (run !== undefined || !inner.length)) throw new TypeError(`${where} has no \`run\``)
  for (const [name] of inner) delete more[name]
  inner = byWords(inner, where)
  // (`permission: 'op'`: no permission is called so.)
  if (more.permission === 'op' || typeof more.permission === 'number') {
    more.opLevel ??= more.permission === 'op' ? 2 : more.permission
    delete more.permission
  }
  // `default: 'op'`, as `plugin.yml` has it.
  if (['string', 'boolean', 'number'].includes(typeof more.default)) {
    more.opLevel ??= levelOf(more.default, where)
    delete more.default
  }
  // `op: true`
  const forOps = ['op', 'opOnly', 'admin', 'adminOnly'].find(key => typeof more[key] === 'boolean')
  if (forOps) {
    if (more[forOps]) more.opLevel ??= 2
    delete more[forOps]
  }
  const cooldown = more.cooldown === undefined ? 0 : ticks(more.cooldown, `${where}.cooldown`)
  delete more.cooldown
  let [left, last, times] = [{}, [], new Set()]
  // (`args: '<to:player> <amount:1..64>'` says it as `forms` does.)
  if (forms === undefined && typeof more.args === 'string') {
    forms = more.args
    delete more.args
  }
  if (forms === undefined && more.args !== null && typeof more.args === 'object') {
    ;({ forms, left, last } = formsOfArgs(more.args, `${where}.args`))
    delete more.args
  }
  // (The server knows how one with forms is used.)
  const spec = convert('CommandSpec', { usage: forms || inner.length ? '' : `/${name}`, forms: withoutTimes(waysOf(forms, `${where}.forms`, last), times), ...more, name }, where)
  // (`{ type: 'duration', default: '10m' }`)
  left = Object.fromEntries(Object.entries(left).map(([name, one]) => [name, times.has(name) ? ticks(one, `${where}.args.${name}.default`) : one]))
  const [typed, { opLevel, permission }] = [spec.forms.length > 0, spec]
  const fixed = new Set(spec.forms.flat().filter(part => part.takes.tag === 'word').map(part => part.name))
  // (`run({ player, name = 'home' })`: what is left out is not there, whatever else is called so.)
  const none = Object.fromEntries(spec.forms.flatMap(form => form.filter(part => part.takes.tag !== 'word').map(part => [part.name, undefined])))
  // `heal(player) { player.setHealth(20) }` is given the player, and nobody else can run it. `(call, args)`: all the words, if none is said by name.
  const [who, what] = run ? paramsOf(run) : []
  // (`args: '<player> <time>', run({ player, time }) { mute(player) }` mutes whoever runs it.)
  const takes = run ? partsTaken(run) : ''
  if (Object.hasOwn(none, 'player') && /\bplayer\b/.test(takes) && !/\b(given|args)\b/.test(takes)) {
    globalThis.__flint_odd?.push(`${where}: \`player\` in \`run({ player })\` is who runs the command, and not the <player> they name: call that another way, as in <target:player>`)
  }
  const [forPlayer, completesFor] = [who === 'player', complete && paramsOf(complete)[0] === 'player']
  const whole = !typed && /^(args|argv|params)$/.test(what)
  const parts = names.map(words => ({ words, run, forPlayer, whole, complete, completesFor, typed, forms: spec.forms, fixed, none, left, last, times, opLevel, permission, cooldown, called: names[0] }))
  const ways = typed ? spec.forms : run ? [[], [rest]] : [[]]
  const all = names.flatMap(words => ways.map(way => [...words.map(word), ...way]))
  for (const [name, one] of inner) {
    const called = [name, ...[one.aliases ?? []].flat()]
    const found = partsOf(one, name, `${where}.${name}`, names.flatMap(words => called.map(word => [...words, word])))
    parts.push(...found.parts)
    all.push(...found.ways)
  }
  return { parts, ways: all, spec: inner.length ? { ...spec, forms: all } : spec }
}

/** `commands: [{ name: 'home', run() { ... } }]`: a list of them. */
function byName(command, i) {
  if (typeof command?.name !== 'string' || !isObject(command)) throw new TypeError(`commands[${i}] has to have a name: { name: 'home', run({ player }) { ... } }`)
  const { name, ...rest } = command
  return [name.replace(/^\//, ''), rest]
}

/** A plugin's commands by their names. `parts`: what each is made of, the longest words first. */
export const commandsOf = all =>
  new Map(
    byWords(Array.isArray(all) ? all.map(byName) : Object.entries(all).map(([name, command]) => [name.replace(/^\//, ''), command]), 'commands').map(([name, command]) => {
      const { parts, spec } = partsOf(command, name, `commands.${name}`, [[]])
      return [name, { parts: parts.sort((a, b) => b.words.length - a.words.length), spec }]
    }),
  )

/** The part of a command that is meant by what was typed behind its name. */
export const partAt = (command, args) => command.parts.find(({ words }) => words.every((word, i) => args[i] === word))
