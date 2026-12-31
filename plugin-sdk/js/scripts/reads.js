// What a script reads of players, entities and the like that is nowhere: `player.hp`, `entity.type`. To the engine that is
// `undefined`, and nothing happens where something should.

import { briefly } from '../sdk/asked.js'
import { otherwise, spotsWith } from '../sdk/spots.js'
import { isInventory, isOwn, notOfCall, ofInventory, onlySaid } from '../sdk/names.js'

const isEventName = name => /^(event|evt|ev|e)$/.test(name)
export const isFunction = node => /Function/.test(node?.type)
export const named = node => (node?.computed ? undefined : (node?.key?.name ?? node?.key?.value))
export const bare = node => (node?.type === 'ParenthesizedExpression' || node?.type === 'ChainExpression' ? bare(node.expression) : node)

export function each(node, look, parent) {
  if (Array.isArray(node)) return node.forEach(one => each(one, look, parent))
  if (typeof node?.type !== 'string') return
  look(node, parent)
  for (const key in node) if (node[key] && typeof node[key] === 'object') each(node[key], look, node)
}

/** The names that a pattern makes. */
export const namesIn = pattern => {
  const names = new Set()
  each(pattern, (node, parent) => {
    if (node.type === 'Identifier' && !(parent?.type === 'Property' && parent.key === node && !parent.shorthand)) names.add(node.name)
  })
  return names
}

/** What a node reads: `player.location.dimension` as `['player', ['location', 'dimension']]`. */
export function pathOf(node) {
  const path = []
  let of = bare(node)
  for (; of?.type === 'MemberExpression' && !of.computed && of.property.type === 'Identifier'; of = bare(of.object)) path.unshift(of.property.name)
  return of?.type === 'Identifier' ? [of.name, path] : []
}

const textsIn = nodes => nodes.map(bare).flatMap(one => (one?.type === 'Literal' && typeof one.value === 'string' ? [one.value] : []))
/** What a node compares with texts that stand there: `[what, the texts]`. */
function comparedIn(node) {
  if (node.type === 'BinaryExpression' && /^[!=]==?$/.test(node.operator)) {
    const texts = textsIn([node.left, node.right])
    return texts.length === 1 ? [textsIn([node.left]).length ? node.right : node.left, texts] : []
  }
  if (node.type === 'SwitchStatement') return [node.discriminant, textsIn(node.cases.map(one => one.test))]
  const list = node.type === 'CallExpression' && node.callee.type === 'MemberExpression' && node.callee.property.name === 'includes' && bare(node.callee.object)
  return list?.type === 'ArrayExpression' ? [node.arguments[0], textsIn(list.elements)] : []
}

/**
 * What the server gave, if that is what an expression is: `{ call: 'onlinePlayers', one: true }` for one of those it gave.
 * `known`: names that stand for such a thing.
 */
function givenBy(node, known) {
  node = bare(node)
  if (node?.type === 'Identifier') return known.get(node.name)
  if (node?.type === 'ArrayExpression' && node.elements.length === 1 && node.elements[0]?.type === 'SpreadElement') return givenBy(node.elements[0].argument, known)
  if (node?.type === 'MemberExpression' && node.computed) return oneOf(givenBy(node.object, known))
  if (node?.type !== 'CallExpression') return undefined
  const [of, path] = pathOf(node.callee)
  if (of === 'server' && path.length === 1) return { call: path[0], one: false }
  if (node.callee.type !== 'MemberExpression' || node.callee.computed) return undefined
  const [all, how] = [givenBy(node.callee.object, known), node.callee.property.name]
  if (/^(filter|slice|sort|toSorted|reverse|toReversed)$/.test(how)) return all?.one ? undefined : all
  return /^(at|find|findLast|pop|shift)$/.test(how) ? oneOf(all) : undefined
}
const oneOf = all => (all && !all.one ? { ...all, one: true } : undefined)

/**
 * What `run` reads of `name`, a parameter or what `pattern` makes in it: `[position, path, whether it is called, the texts it is compared with, the table whose
 * row it names]`. Nothing if that is something else further on, unless it `isKept`: what is put there is always such a thing.
 * `tables`: the names of tables (`storage.table`).
 */
function readOf(run, pattern, name, tables, isKept) {
  const [found, sets] = [[], new Set()]
  let isElse = false
  const makes = one => one !== pattern && (isElse ||= namesIn(one).has(name))
  each([...run.params, run.body], (node, parent) => {
    if (node.type === 'VariableDeclarator') makes(node.id)
    if (node.type === 'CatchClause' && node.param) makes(node.param)
    if (isFunction(node)) node.params.forEach(makes)
    if (node.type === 'AssignmentExpression' && node.left.type !== 'MemberExpression' && !isKept) makes(node.left)
    const [what, texts] = comparedIn(node)
    const [whose, compared] = pathOf(what)
    if (whose === name) found.push([node.start, compared, false, texts])
    if (node.type !== 'MemberExpression') return
    if (node.computed && bare(node.property).name === name && tables.has(node.object.name)) found.push([node.start, [], false, undefined, node.object.name])
    const [of, path] = pathOf(node)
    if (of !== name) return
    if ((parent.type === 'AssignmentExpression' && parent.left === node) || parent.type === 'UpdateExpression') sets.add(path.join('.'))
    found.push([node.start, path, parent.type === 'CallExpression' && parent.callee === node])
  }, run)
  // (`event.cancelled = true`: there is no such thing to be set.)
  return isElse ? [] : found.filter(([, path]) => !sets.has(path.join('.')) || isEventName(name))
}

/** What a command's call has besides what was typed by name. */
const inCall = ['player', 'args', 'given', 'command', 'reply', 'refuse', 'sendMessage', 'isPlayer']

/** The names of a command's parts, as `args: { to: 'player' }` and `forms: 'give <to:player>'` say them. */
function partsIn(node) {
  const [names, text] = [[], one => typeof one?.value === 'string' && [...one.value.matchAll(/(?:^|[<[])([^:<>[\]?]+)/g)].forEach(([, name]) => names.push(...name.trim().split(/\s+/)))]
  text(node)
  each(node, one => {
    if (one.type === 'Property') names.push(named(one)?.replace(/\?$/, ''), ...(named(one) === 'name' && typeof one.value.value === 'string' ? [one.value.value] : []))
    if (one.type === 'ArrayExpression') one.elements.forEach(text)
  })
  return names
}

/**
 * What the functions for events and for commands read of what they are told: `[position, what it is, its name, path, whether
 * it is called, the texts it is compared with]`. What it is: `['onJoin', 0]` for the first value of an event, `'Player'` for
 * the `player` of a command, `{ call: 'getPlayer', one: false }` for what the server gave.
 */
export function readsIn(program) {
  const found = []
  // (`player.mined = 0`: the plugin's own, wherever it is read.)
  const own = new Set()
  each(program, node => {
    const left = node.type === 'AssignmentExpression' && bare(node.left)
    if (left?.type === 'MemberExpression' && !left.computed && isOwn(left.property.name ?? '')) own.add(left.property.name)
  })
  // `const homes = storage.table('homes')`
  const tables = new Set()
  each(program, ({ type, id, init }) => {
    if (type === 'VariableDeclarator' && id.type === 'Identifier' && bare(init)?.type === 'CallExpression' && pathOf(bare(init).callee).join('.') === 'storage.table') tables.add(id.name)
  })
  each(program, (node, parent) => {
    if (parent?.type === 'CallExpression' && parent.callee === node && node.type === 'MemberExpression' && !node.computed && tables.has(node.object.name)) found.push([node.start, 'Table', node.object.name, [node.property.name]])
  })
  const follow = (run, param, what, pattern = param, isKept = false) => {
    const name = param?.type === 'AssignmentPattern' ? param.left.name : param?.name
    // (`onDeath(player, { killer })`)
    const apart = param?.type === 'AssignmentPattern' ? param.left : param
    if (what && apart?.type === 'ObjectPattern') for (const own of apart.properties) if (named(own) !== undefined) found.push([own.start, what, undefined, [named(own)], false])
    if (name && what) for (const [at, ...read] of readOf(run, pattern, name, tables, isKept)) found.push([at, what, name, ...read])
  }
  // Commands, and the words behind them.
  const isSaid = node => !node || typeof node.value === 'string' || (node.type === 'ArrayExpression' ? node.elements.every(isSaid) : node.type === 'ObjectExpression' && node.properties.every(own => own.type === 'Property' && !own.computed && (typeof own.value.value !== 'undefined' || isSaid(own.value))))
  const of = (command, typed) => {
    if (command?.type === 'ArrayExpression') return command.elements.forEach(one => of(one && bare(one)))
    if (command?.type === 'ObjectExpression') {
      const ways = command.properties.find(own => ['forms', 'args'].includes(named(own)))
      const isKnown = command.properties.every(own => own.type === 'Property') && isSaid(ways && bare(ways.value))
      // (What stands above it, `'trust <friend>': { run({ friend }) { ... } }`, is typed as well.)
      const names = ways ? partsIn(bare(ways.value)) : isKnown ? typed : []
      const says = isKnown ? names : ['...', ...names]
      // (`'trust <friend:player>': ...`)
      return command.properties.forEach(own => of(bare(own.value), /[<[]/.test(named(own)) ? partsIn(own.key) : says))
    }
    if (!isFunction(command)) return
    const playerIn = pattern => pattern?.type === 'ObjectPattern' && pattern.properties.find(own => named(own) === 'player')?.value
    const param = command.params[0]
    // (`({ player, target }) => ...`, and nothing says that a target is typed)
    if (param?.type === 'ObjectPattern' && !typed?.includes('...')) {
      for (const own of param.properties) if (named(own) !== undefined && !inCall.includes(named(own)) && !typed?.includes(named(own))) found.push([own.start, 'CommandCall', undefined, [named(own)], false])
    }
    if (playerIn(param)) return follow(command, playerIn(param), 'Player')
    // `heal(player) { ... }` is given the player. `(call) => ...`: `call.player`, and names made of that.
    const name = param?.type === 'Identifier' && param.name
    if (name === 'player') return follow(command, param, 'Player')
    if (!name) return
    for (const [at, [of, ...path], ...read] of readOf(command, param, name, tables)) {
      if (of === 'player' && (path.length || read[1])) found.push([at, 'Player', `${name}.player`, path, ...read])
      else if (of && of !== 'sendMessage' && !typed?.includes(of)) found.push([at, 'CommandCall', name, [of], ...read])
    }
    each(command.body, node => {
      if (node.type !== 'BlockStatement') return
      for (const { id, init } of node.body.flatMap(one => (one.type === 'VariableDeclaration' ? one.declarations : []))) {
        const [of, path] = pathOf(init)
        if (of === name) follow({ params: [], body: node }, path.length ? path.join() === 'player' && id : playerIn(id), 'Player', id)
      }
    })
  }
  // The names that always stand for what the server gave.
  const [known, times] = [new Map(), new Map()]
  const makes = pattern => namesIn(pattern).forEach(name => times.set(name, (times.get(name) ?? 0) + 1))
  each(program, node => {
    if (node.type === 'VariableDeclarator') makes(node.id)
    if (isFunction(node)) node.params.forEach(makes)
    if (node.type === 'AssignmentExpression' && node.left.type === 'Identifier') makes(node.left)
  })
  each(program, node => {
    if (node.type !== 'VariableDeclarator' || times.get(node.id.name) !== 1) return
    const given = givenBy(node.init, known)
    if (given) known.set(node.id.name, given)
  })
  // What a plugin keeps: `let boss`, and `this.mob` in a class. Whatever is put there is one thing that the server gives, or nothing.
  const kept = new Map()
  const keeps = (name, value) => {
    value = value && bare(value)
    if (!value || (value.type === 'Literal' && value.value === null) || (value.type === 'Identifier' && value.name === 'undefined')) return
    const given = givenBy(value, known)
    const isSame = !kept.has(name) || (kept.get(name)?.call === given?.call && kept.get(name)?.one === given?.one)
    kept.set(name, isSame ? given : undefined)
  }
  const ofThis = node => (node?.type === 'MemberExpression' && !node.computed && node.object.type === 'ThisExpression' ? `this.${node.property.name}` : undefined)
  const [lets, others] = [new Set(), new Set()]
  each(program, node => {
    if (node.type === 'VariableDeclaration') {
      for (const { id, init } of node.declarations) {
        if (id.type === 'Identifier' && !lets.has(id.name)) (lets.add(id.name), keeps(id.name, init))
        else namesIn(id).forEach(name => others.add(name))
      }
    }
    if (isFunction(node)) node.params.forEach(param => namesIn(param).forEach(name => others.add(name)))
    if (node.type === 'AssignmentExpression') {
      const left = bare(node.left)
      const name = ofThis(left) ?? (left.type === 'Identifier' ? left.name : undefined)
      if (name) keeps(name, node.operator === '=' || node.operator === '??=' ? node.right : { type: 'Literal', value: 0 })
      else if (left.type !== 'MemberExpression') namesIn(left).forEach(name => others.add(name))
    }
    if (node.type === 'PropertyDefinition' && named(node)) keeps(`this.${named(node)}`, node.value)
  })
  for (const { id } of program.body.flatMap(one => (one.type === 'VariableDeclaration' ? one.declarations : []))) {
    if (id.type === 'Identifier' && times.get(id.name) > 1 && !others.has(id.name) && kept.get(id.name)) follow({ params: [], body: program }, id, kept.get(id.name), id, true)
  }
  const keptIn = node => {
    const path = []
    let of = bare(node)
    for (; of?.type === 'MemberExpression' && !of.computed && !ofThis(of); of = bare(of.object)) path.unshift(of.property.name)
    const name = ofThis(of) ?? (of?.type === 'Identifier' && !others.has(of.name) ? of.name : undefined)
    return path.length && kept.get(name) ? [name, path] : []
  }
  each(program, (node, parent) => {
    const [name, path] = node.type === 'MemberExpression' ? keptIn(node) : []
    // (`boss.health = 200`)
    if (name && parent.type === 'AssignmentExpression' && parent.left === node) return path.length === 1 && found.push([node.start, 'Set', name, path])
    if (name?.startsWith('this.')) found.push([node.start, kept.get(name), name, path, parent.type === 'CallExpression' && parent.callee === node])
    const [what, texts] = comparedIn(node)
    const [whose, compared] = keptIn(what)
    if (whose?.startsWith('this.')) found.push([node.start, kept.get(whose), whose, compared, false, texts])
  })
  // It is read there and then, by a name in its block, in a loop, or by what is done with each.
  each(program, (node, parent) => {
    const [what, texts] = comparedIn(node)
    if (what && bare(what).type !== 'Identifier' && givenBy(what, known)) found.push([node.start, givenBy(what, known), 'what the server gave', [], false, texts])
    if (node.type === 'MemberExpression' && !node.computed && bare(node.object).type !== 'Identifier' && givenBy(node.object, known)) found.push([node.start, givenBy(node.object, known), 'what the server gave', [node.property.name], parent?.type === 'CallExpression' && parent.callee === node])
    if (node.type === 'BlockStatement' || node.type === 'Program')
      for (const { id, init } of node.body.flatMap(one => (one.type === 'VariableDeclaration' ? one.declarations : []))) follow({ params: [], body: node }, givenBy(init, known) && id, givenBy(init, known))
    if (node.type === 'ForOfStatement' && node.left.type === 'VariableDeclaration') follow({ params: [], body: node.body }, node.left.declarations[0].id, oneOf(givenBy(node.right, known)))
    if (node.type === 'CallExpression' && node.callee.type === 'MemberExpression' && isFunction(node.arguments[0]) && /^(every|filter|find|findIndex|findLast|flatMap|forEach|map|some|sort|toSorted)$/.test(node.callee.property.name)) {
      const [run, one] = [node.arguments[0], oneOf(givenBy(node.callee.object, known))]
      for (const param of run.params.slice(0, /ort/.test(node.callee.property.name) ? 2 : 1)) follow(run, param, one)
    }
  })
  each(program, node => {
    // (`export function onJoin(player) { ... }`, `export const commands = { ... }`)
    const alone = node.type === 'ExportNamedDeclaration' ? (node.declaration?.type === 'VariableDeclaration' ? node.declaration.declarations : [node.declaration]) : []
    for (const one of alone.filter(one => one?.id?.type === 'Identifier')) is(one.id.name, one.type === 'FunctionDeclaration' ? one : one.init && bare(one.init))
    if (node.type === 'Property') is(named(node), bare(node.value))
  })
  function is(name, value) {
    if (/^on[A-Z]/.test(name) && isFunction(value)) value.params.forEach((param, i) => follow(value, param, [name, i]))
    if (name === 'commands') of(value)
  }
  return found.map(([at, what, name, path, ...read]) => [at, what, name, path, read[0], read[1], read[2], path.find(one => own.has(one))]).sort(([a], [b]) => a - b)
}

const places = spotsWith()
/** Whether a `kind` is asked for `field` itself: `player.kick(...)`. */
const isAsked = ({ theirs, there, before }, kind, field) =>
  (Object.hasOwn(before, field) && isAsked({ theirs, there, before }, kind, briefly(before[field]))) ||
  (Object.hasOwn(places, kind) && Object.hasOwn(places[kind], field)) ||
  (Object.hasOwn(theirs, kind) && (theirs[kind].some(name => name === field || briefly(name) === field) || there.includes(field) || (kind === 'Player' && ['ask', 'openMenu', 'clearInventory', 'lookingAt', 'targetBlock', 'targetEntity'].includes(field))))

/** What is an id of the game, whole. */
const ids = { Entity: 'kind', ItemStack: 'id', Effect: 'id' }

/**
 * What to say of such a read, if nothing is there, or if it is never what it is compared with. `tables`: `flint:tables`;
 * `asks(code)`: what somebody meant who wants something of a player that the server has; `block(name, text)`: hears of the
 * blocks that something is compared with.
 */
export function nothingThere(tables, asks, block, what, name, path, called, texts, table, own) {
  const { types, functions, kinds, told, stops, gives, reads, theirs, instead, before } = tables
  if (Object.hasOwn(before, what.call)) what = { ...what, call: before[what.call] }
  if (what === 'Table') {
    if (path[0] in {}) return undefined
    const ways = { get: `${name}[key]`, set: `${name}[key] = value`, has: `key in ${name}`, delete: `delete ${name}[key]`, keys: `Object.keys(${name})`, entries: `Object.entries(${name})` }
    return `there is no ${name}.${path[0]}(...): a table is used like an object, ${ways[path[0]] ?? `and Object.values(${name}) are its rows`}`
  }
  if (what === 'Set') return onlySaid(name, path[0])
  if (what === 'CommandCall' && name === undefined) {
    return `there is no ${path[0]} in a command's call: it has player, args, reply and refuse, and by name what its forms name, as in 'trust <${/^\w+$/.test(path[0]) ? path[0] : 'who'}:player>'`
  }
  if (what === 'CommandCall') return Object.hasOwn(types.Player[1], path[0]) || isAsked(tables, 'Player', path[0]) ? notOfCall(path[0]) : undefined
  const isEvent = Array.isArray(what)
  // (Said in the same words for all that is read of it, so that it is told once.)
  const noEvent = () => `there is no event object: each value stands by itself, ${what[0]}(${told[what[0]].join(', ')}) { ... }${stops.includes(what[0]) ? ', and `return false` stops it' : ''}`
  let kind = isEvent ? kinds[what[0]]?.[what[1]] : typeof what === 'string' ? what : gives[what.call]
  if (what.one) {
    while (Array.isArray(kind) && kind[0] === 'option') kind = kind[1]
    kind = Array.isArray(kind) && kind[0] === 'list' ? kind[1] : undefined
  }
  const has = (types[Array.isArray(kind) && kind[0] === 'option' ? kind[1] : kind] ?? [])[1] ?? {}
  if (name === undefined) {
    // (`onClick({ player })` of a menu, which is no event.)
    if (isEvent && !told[what[0]]) return undefined
    if (isEvent && what[1] === 0 && !Object.hasOwn(has, path[0]) && (told[what[0]].includes(path[0]) || /^(player|cancel|setCancelled|preventDefault)$/.test(path[0]))) return noEvent()
    name = isEvent ? told[what[0]]?.[what[1]] : typeof what === 'string' ? what.toLowerCase() : 'what the server gave'
  }
  if (table && kind === 'Player') return `${table}[${name}] goes by their name, which can change: did you mean ${table}[${name}.uuid]?`
  if (table) return kind === 'Entity' ? `${table}[${name}] is the same row for all of them: did you mean ${table}[${name}.uuid]?` : undefined
  if (name === 'what the server gave') name = `server.${what.call}(...)${what.one ? '[0]' : ''}`
  const all = isEvent ? ` (${what[0]} is told ${told[what[0]]?.join(', ')})` : ''
  let [of, id] = [name, what.call === 'block' || (isEvent && ['block', 'old', 'new'].includes(told[what[0]]?.[what[1]]))]
  for (const [i, field] of path.entries()) {
    while (Array.isArray(kind) && kind[0] === 'option') kind = kind[1]
    const [sort, members] = types[kind] ?? []
    if (sort === 'record') {
      if (field in {}) return undefined
      // (`player.sendMessage('hi')`: what it answers is not looked at.)
      if (!Object.hasOwn(members, field) && isAsked(tables, kind, field)) {
        // (`player.data.coins = 5`)
        if (field === 'data' && kind === 'Player' && !called) return `${of}.data is a function, and keeps nothing: what a plugin keeps of each player is a table, storage.table('coins', 0)`
        const isTheirs = name => isAsked(tables, kind, name)
        const call = name => (isTheirs(name) ? `${of}.${briefly(name)}(${functions[name]?.length > 1 ? '...' : ''})` : `server.${name}`)
        const inside = isInventory(field) && path[i + 1] && ofInventory(`${of}.${field}`, path[i + 1], instead, isTheirs, call)
        if (inside) return inside
        const whole = theirs[kind]?.find(name => name === field || briefly(name) === field)
        return called && i === path.length - 1 ? undefined : `${of}.${field} is a function, and what it answers is ${of}.${field}(${functions[whole]?.length === 1 ? '' : '...'})`
      }
      if (!Object.hasOwn(members, field) && texts) return undefined // (It is told as something that is read.)
      if (!Object.hasOwn(members, field)) {
        if (isEvent && i === 0 && told[what[0]] && isEventName(of) && !told[what[0]][what[1]]?.startsWith(of)) return noEvent()
        if (own !== undefined && own === field) return undefined
        const said = `there is no ${of}.${field}`
        // (`player.world.createExplosion(...)`: a world is asked nothing, the server is.)
        const asked = i === 0 && called && path.length === 2 && /^(world|level)$/i.test(field) && asks(`${of}.${path[1]}(`)?.split(': did you mean ')[1]
        if (asked) return `${said}: did you mean ${asked}`
        const word = field.toLowerCase()
        const meant = reads[kind]?.[word] ?? (Object.hasOwn(places, kind) && Object.hasOwn(otherwise, word) ? otherwise[word] : undefined)
        // (`item.data.door`: `itemData(item).door`.)
        if (meant) return `${said}: did you mean ${meant.endsWith('()') ? `${meant.slice(0, -1)}${of})` : `${of}.${meant}`}?`
        // (`block.type`: it is only where one is.)
        if (kind === 'BlockPos' && /^(type|block|blocktype|name|id|kind|material|state|data)$/.test(word)) return `${said}: server.block(${of}) says what stands there`
        const isLast = path.length === 1
        // (`server.entitiesNear(at, 10)[0].sendTitle('Hi')`)
        if (kind === 'Entity' && isAsked(tables, 'Player', field)) return `${said}: only players have it, and server.getPlayer(${of}.id) is the player, if it is one`
        return (i === 0 && asks(`${of}.${field}${called && isLast ? '(' : ''}`, undefined, isLast)) || `${said}: it has ${Object.keys(members).join(', ')}${all}`
      }
      id = field === 'block' || ids[kind] === field
      if (ids[kind] === field) id = 'id'
      kind = members[field][0]
    } else {
      // (`killer.name`, `server.spawnEntity('zombie', at).location.x`: whoever has only the id asks the same.)
      const mayBe = kind === 's32' && (i === 0 || /^(id|by|cloud|dragon|source|target|thrower)$/.test(path[i - 1]))
      const theirOwn = mayBe && [types.Entity[1], types.Player[1]].find(members => Object.hasOwn(members, field))
      if (theirOwn) {
        id = field === 'kind' && 'id'
        kind = theirOwn[field][0]
        of += `.${field}`
        continue
      }
      const [is, own] = kind === 'string' || sort === 'enum' ? ['a text', String] : ['s32', 'u32', 'u8', 'f32', 'f64'].includes(kind) ? ['a number', Number] : Array.isArray(kind) && kind[0] === 'list' && !/^[usf]\d/.test(kind[1]) ? ['a list', Array] : []
      if (!own || texts || field in own.prototype) return undefined
      // (`server.spawnEntity('zombie', at).addEffect('speed')`: whoever has only the id asks the same.)
      if (kind === 's32' && called && i === path.length - 1 && ['Entity', 'Player'].some(sort => isAsked(tables, sort, field))) return undefined
      // (`attacker.heal(4)`, `server.spawnEntity('pig', at).addPassenger(player)`)
      const meant = kind === 's32' && called && i === path.length - 1 && asks(`entity.${field}(`, undefined, true)
      if (meant) return meant.replace(/\bentity\.(?=\w)/g, `${of}.`)
      // (`boss.isAlive`)
      const said = kind === 's32' && !called && asks(`entity.${field}(`, undefined, true)
      if (said && !/did you mean/.test(said)) return said.replace(/\bentity\.(?=\w)/g, `${of}.`)
      const other = mayBe && (reads.Entity[field.toLowerCase()] ?? reads.Player[field.toLowerCase()])
      if (other) return `there is no ${of}.${field}: did you mean ${of}.${other}?`
      // (`server.block(pos).type`)
      if (is === 'a text' && i === 0 && (what.call === 'block' || (isEvent && id))) {
        return `there is no ${of}.${field}: a block is a text, 'minecraft:oak_stairs[facing=north,half=bottom]', so ${of}.startsWith('minecraft:oak_stairs') or ${of}.includes('half=bottom')`
      }
      // (`onDeath(player, killer)`)
      const asked = isEvent && i === 0 && [name, field, /^attacker$/.test(field) && 'killer'].find(one => told[what[0]][0] === 'player' && one !== 'player' && isAsked(tables, 'Player', one))
      return `there is no ${of}.${field}: ${of} is ${is}${all}${asked ? `, and player.${asked}() says that` : ''}`
    }
    of += `.${field}`
  }
  if (!texts?.length) return undefined
  while (Array.isArray(kind) && kind[0] === 'option') kind = kind[1]
  const [sort, members] = types[kind] ?? []
  if (kind === 'Dimension') return `${of} is no text, and never '${texts[0]}': dimensionId(${of}) is one, such as 'minecraft:overworld'`
  if (sort === 'enum') {
    const wrong = texts.find(text => !members.includes(text))
    return wrong === undefined ? undefined : `${of} is never '${wrong}', but one of ${members.join(', ')}${all}`
  }
  if (id === 'id') {
    const wrong = texts.find(text => /^\w+$/.test(text))
    return wrong && `${of} is never '${wrong}': it is the whole id, 'minecraft:${wrong}'`
  }
  if (id) for (const text of texts) block(of, text)
}
