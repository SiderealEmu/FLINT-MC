// What a script reads of players, entities and the like that is nowhere: `player.hp`, `entity.type`. To the engine that is
// `undefined`, and nothing happens where something should.

const isFunction = node => /Function/.test(node?.type)
const named = node => (node?.computed ? undefined : (node?.key?.name ?? node?.key?.value))
const bare = node => (node?.type === 'ParenthesizedExpression' || node?.type === 'ChainExpression' ? bare(node.expression) : node)

function each(node, look, parent) {
  if (Array.isArray(node)) return node.forEach(one => each(one, look, parent))
  if (typeof node?.type !== 'string') return
  look(node, parent)
  for (const key in node) if (node[key] && typeof node[key] === 'object') each(node[key], look, node)
}

/** The names that a pattern makes. */
const namesIn = pattern => {
  const names = new Set()
  each(pattern, (node, parent) => {
    if (node.type === 'Identifier' && !(parent?.type === 'Property' && parent.key === node && !parent.shorthand)) names.add(node.name)
  })
  return names
}

/** What a node reads: `player.location.dimension` as `['player', ['location', 'dimension']]`. */
function pathOf(node) {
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
 * What `run` reads of its parameter `name`: `[position, path, whether it is called, the texts it is compared with]`. Nothing if
 * that is something else further on.
 */
function readOf(run, param, name) {
  const [found, sets] = [[], new Set()]
  let isElse = false
  const makes = pattern => pattern !== param && (isElse ||= namesIn(pattern).has(name))
  each([...run.params, run.body], (node, parent) => {
    if (node.type === 'VariableDeclarator') makes(node.id)
    if (node.type === 'CatchClause' && node.param) makes(node.param)
    if (isFunction(node)) node.params.forEach(makes)
    if (node.type === 'AssignmentExpression' && node.left.type !== 'MemberExpression') makes(node.left)
    const [what, texts] = comparedIn(node)
    const [whose, compared] = pathOf(what)
    if (whose === name) found.push([node.start, compared, false, texts])
    if (node.type !== 'MemberExpression') return
    const [of, path] = pathOf(node)
    if (of !== name) return
    if ((parent.type === 'AssignmentExpression' && parent.left === node) || parent.type === 'UpdateExpression') sets.add(path.join('.'))
    found.push([node.start, path, parent.type === 'CallExpression' && parent.callee === node])
  }, run)
  return isElse ? [] : found.filter(([, path]) => !sets.has(path.join('.')))
}

/**
 * What the functions for events and for commands read of what they are told: `[position, what it is, its name, path, whether
 * it is called, the texts it is compared with]`. What it is: `['onJoin', 0]` for the first value of an event, `'Player'` for
 * the `player` of a command, `'block'` for what `server.getBlock` says.
 */
export function readsIn(program) {
  const found = []
  const follow = (run, param, what) => {
    const name = param?.type === 'AssignmentPattern' ? param.left.name : param?.name
    if (name) for (const [at, ...read] of readOf(run, param, name)) found.push([at, what, name, ...read])
  }
  // The names that stand for a block, wherever they are made.
  const [asked, others] = [new Set(), new Set()]
  const isBlock = node => node?.type === 'CallExpression' && pathOf(node.callee).flat().join('.') === 'server.getBlock'
  each(program, node => {
    if (node.type === 'VariableDeclarator') for (const name of namesIn(node.id)) (isBlock(bare(node.init)) ? asked : others).add(name)
    if (isFunction(node)) node.params.forEach(param => namesIn(param).forEach(name => others.add(name)))
    if (node.type === 'AssignmentExpression' && node.left.type === 'Identifier' && !isBlock(bare(node.right))) others.add(node.left.name)
  })
  each(program, node => {
    const [what, texts] = comparedIn(node)
    const [name, path] = pathOf(what)
    if (isBlock(bare(what))) found.push([node.start, 'block', 'server.getBlock(...)', [], false, texts])
    else if (path?.length === 0 && asked.has(name) && !others.has(name)) found.push([node.start, 'block', name, [], false, texts])
  })
  each(program, node => {
    if (node.type !== 'Property') return
    const [name, value] = [named(node), bare(node.value)]
    if (/^on[A-Z]/.test(name) && isFunction(value)) value.params.forEach((param, i) => follow(value, param, [name, i]))
    if (name !== 'commands' || value.type !== 'ObjectExpression') return
    for (const command of value.properties) {
      const run = bare(command.value)
      for (const one of isFunction(run) ? [run] : (run?.properties ?? []).filter(own => named(own) === 'run').map(own => bare(own.value))) {
        const player = one.params?.[0]?.type === 'ObjectPattern' && one.params[0].properties.find(own => named(own) === 'player')
        if (player) follow(one, player.value, 'Player')
      }
    }
  })
  return found.sort(([a], [b]) => a - b)
}

/** What is an id of the game, whole. */
const ids = { Entity: 'kind', ItemStack: 'id', Effect: 'id' }

/**
 * What to say of such a read, if nothing is there, or if it is never what it is compared with. `tables`: `flint:tables`;
 * `asks(code)`: what somebody meant who called something of a player that the server has; `block(name, text)`: hears of the
 * blocks that something is compared with.
 */
export function nothingThere({ types, kinds, told, reads }, asks, block, what, name, path, called, texts) {
  const isEvent = typeof what !== 'string'
  let kind = isEvent ? kinds[what[0]]?.[what[1]] : what
  const all = isEvent ? ` (${what[0]} is told ${told[what[0]]?.join(', ')})` : ''
  let [of, id] = [name, what === 'block' || (isEvent && ['block', 'old', 'new'].includes(told[what[0]]?.[what[1]]))]
  for (const [i, field] of path.entries()) {
    while (Array.isArray(kind) && kind[0] === 'option') kind = kind[1]
    const [sort, members] = types[kind] ?? []
    if (sort === 'record') {
      if (field in {}) return undefined
      if (!Object.hasOwn(members, field) && texts) return undefined // (It is told as something that is read.)
      if (!Object.hasOwn(members, field)) {
        const said = `there is no ${of}.${field}`
        if (/^(event|evt|ev)$/.test(of)) return `${said}: there is no event object, and each value stands by itself${all}`
        const meant = reads[kind]?.[field.toLowerCase()]
        if (meant) return `${said}: did you mean ${of}.${meant}?`
        return (called && i === path.length - 1 && i === 0 && asks(`${of}.${field}(`)) || `${said}: it has ${Object.keys(members).join(', ')}${all}`
      }
      id = field === 'block' || ids[kind] === field
      if (ids[kind] === field) id = 'id'
      kind = members[field][0]
    } else {
      const [is, own] = kind === 'string' || sort === 'enum' ? ['a text', String] : ['s32', 'u32', 'u8', 'f32', 'f64'].includes(kind) ? ['a number', Number] : Array.isArray(kind) && kind[0] === 'list' ? ['a list', Array] : []
      if (!own || texts || field in own.prototype) return undefined
      const isId = kind === 's32' && (Object.hasOwn(types.Entity[1], field) || reads.Entity[field.toLowerCase()])
      return `there is no ${of}.${field}: ${of} is ${is}${isId ? `, the id of an entity: server.getEntity(${of}) says who that is` : ''}${all}`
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
