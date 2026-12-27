// What a script takes for the same, and is not: `killer === player`, where one is the id of somebody and the other is the
// player. To the engine that is `false`, always, and nothing happens where something should.
import { bare, each, isFunction, named, pathOf } from './reads.js'

const written = node => {
  const [of, path] = node?.type === 'MemberExpression' && bare(node.object).type === 'ThisExpression' ? ['this', [node.property.name]] : pathOf(node)
  return of && [of, ...path].join('.')
}
const looks = /^(delete|has|includes|indexOf|lastIndexOf)$/

/**
 * What the names of a script stand for, `[name, what]`, what the lists and sets hold, `[name, what]`, and what is compared:
 * `[position, how, the one, the other]`. `what`: `['onDeath', 1]` for the second value of an event, `'Player'`,
 * `{ call: 'spawnEntity', one: false }` for what the server gave, `{ as: name }`, `{ in: name }`, `'id'`, or null for all else.
 */
export function comparedIn(program) {
  const [stands, holds, compared] = [[], [], []]
  const whatIs = node => {
    node = bare(node)
    if (!node || (node.type === 'Literal' && node.value === null) || (node.type === 'Identifier' && node.name === 'undefined')) return undefined
    if (node.type === 'AwaitExpression') return whatIs(node.argument)
    if (['LogicalExpression', 'AssignmentExpression'].includes(node.type)) return whatIs(node.right)
    if (node.type === 'CallExpression' && node.callee.type === 'MemberExpression' && !node.callee.computed) {
      const [of, how] = [node.callee.object, node.callee.property.name]
      if (/^(at|find|findLast|pop|shift)$/.test(how)) return given(of)
      return { call: how, one: false }
    }
    if (node.type === 'MemberExpression' && node.computed) return given(node.object)
    if (node.type === 'MemberExpression' && node.property.name === 'id') return 'id'
    const name = written(node)
    return name ? { as: name } : null
  }
  // One of what is in it.
  const given = node => {
    node = bare(node)
    if (node?.type === 'ArrayExpression' && node.elements.length === 1 && node.elements[0]?.type === 'SpreadElement') return given(node.elements[0].argument)
    if (node?.type === 'CallExpression' && node.callee.type === 'MemberExpression' && !node.callee.computed) {
      return /^(filter|slice|sort|toSorted|reverse|toReversed)$/.test(node.callee.property.name) ? given(node.callee.object) : { call: node.callee.property.name, one: true }
    }
    const name = written(node)
    return name ? { in: name } : null
  }
  const is = (to, what) => what !== undefined && to && stands.push([to, what])
  const known = (name, value) => {
    if (/^on[A-Z]/.test(name) && isFunction(value)) value.params.forEach((param, i) => param.type === 'Identifier' && is(param.name, [name, i]))
  }
  each(program, node => {
    if (node.type === 'VariableDeclarator' && node.id.type === 'Identifier') {
      is(node.id.name, node.init ? whatIs(node.init) : undefined)
      if (node.init && isFunction(bare(node.init))) known(node.id.name, bare(node.init))
      if (node.init?.type === 'NewExpression' && node.init.arguments[0]?.type === 'ArrayExpression') for (const one of node.init.arguments[0].elements) if (one) holds.push([node.id.name, whatIs(one)])
      if (node.init?.type === 'ArrayExpression') for (const one of node.init.elements) if (one) holds.push([node.id.name, whatIs(one)])
    }
    if (node.type === 'FunctionDeclaration') known(node.id?.name, node)
    if (node.type === 'Property') known(named(node), bare(node.value))
    if (node.type === 'AssignmentExpression' && /^(=|\?\?=|\|\|=)$/.test(node.operator)) is(written(node.left), whatIs(node.right))
    if (node.type === 'ForOfStatement' && node.left.type === 'VariableDeclaration') is(node.left.declarations[0].id.name, given(node.right))
    // (`({ player, args }) => ...` is a command, or what a menu tells.)
    if (isFunction(node)) for (const own of node.params.flatMap(param => (param.type === 'ObjectPattern' ? param.properties : []))) if (named(own) === 'player' && own.value.type === 'Identifier') is(own.value.name, 'Player')
    if (node.type === 'BinaryExpression' && /^[!=]==?$/.test(node.operator)) compared.push([node.start, node.operator, whatIs(node.left), whatIs(node.right), written(node.left), written(node.right)])
    if (node.type !== 'CallExpression' || node.callee.type !== 'MemberExpression' || node.callee.computed) return
    const [of, how, [first]] = [written(node.callee.object), node.callee.property.name, node.arguments]
    if (isFunction(first) && /^(every|filter|find|findIndex|findLast|flatMap|forEach|map|some)$/.test(how)) is(first.params[0]?.type === 'Identifier' && first.params[0].name, given(node.callee.object))
    if (!of || !first) return
    if (/^(add|push|unshift)$/.test(how) || (how === 'set' && node.arguments.length === 2)) holds.push([of, whatIs(first)])
    if (looks.test(how) || how === 'get') compared.push([node.start, how, { in: of }, whatIs(first), of, written(first)])
  })
  const isNamed = ([, , , , one, other]) => one && other
  return { stands, holds, compared: compared.filter(isNamed) }
}

/** What to say of what `comparedIn` found: `[position, text]`. `tables`: `flint:tables`. */
export function neverTheSame({ kinds, told, gives, givesIds }, { stands, holds, compared }) {
  const [names, inside] = [new Map(), new Map()]
  for (const [all, found] of [[names, stands], [inside, holds]]) for (const [name, what] of found) all.set(name, [...(all.get(name) ?? []), what])
  const sortOf = kind => {
    while (Array.isArray(kind) && kind[0] === 'option') kind = kind[1]
    return kind
  }
  // `'Player'`, `'Entity'` or `'id'`, if it is that wherever it is made.
  const sort = (what, seen = new Set()) => {
    if (typeof what === 'string') return what
    if (Array.isArray(what)) {
      const [event, i] = what
      const kind = sortOf(kinds[event]?.[i])
      return kind === 's32' && /^(attacker|by|killer|shooter|source|thrower)$/.test(told[event]?.[i]) ? 'id' : ['Player', 'Entity'].includes(kind) ? kind : undefined
    }
    if (what?.call) {
      const kind = sortOf(gives[what.call])
      const one = !what.one ? kind : Array.isArray(kind) && kind[0] === 'list' ? kind[1] : undefined
      return one === 's32' && givesIds.includes(what.call) ? 'id' : ['Player', 'Entity'].includes(one) ? one : undefined
    }
    const [name, all] = what?.as ? [what.as, names] : what?.in ? [what.in, inside] : []
    if (!name || seen.has(what)) return undefined
    const sorts = new Set((all.get(name) ?? []).map(one => sort(one, new Set([...seen, what]))))
    return sorts.size === 1 ? [...sorts][0] : undefined
  }
  const say = { id: 'an id', Player: 'a player', Entity: 'an entity' }
  return compared.flatMap(([at, how, one, other, left, right]) => {
    const [a, b] = [sort(one), sort(other)]
    if (!a || !b || a === b) return []
    const [mine, theirs] = [a === 'id' ? '' : '.id', b === 'id' ? '' : '.id']
    if (/=/.test(how)) return [[at, `${left} is ${say[a]} and ${right} is ${say[b]}, which are never the same: did you mean ${left}${mine} ${how} ${right}${theirs}?`]]
    return [[at, `${left} holds ${{ id: 'ids', Player: 'players', Entity: 'entities' }[a]}, and ${right} is ${say[b]}: did you mean ${left}.${how}(${a === 'id' ? `${right}.id` : `server.get${a}(${right}${theirs})`})?`]]
  })
}
