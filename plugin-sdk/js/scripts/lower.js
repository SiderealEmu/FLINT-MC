// Scripts (`plugins/welcome.js`) are read by the server as they are, with no tool in between. The
// engine finishes no promise by itself (see sdk/promise.js), and knows no modules but those that were
// built into it: so `async`, `await`, `import` and `export` are written another way here. Every line
// stays where it is, for the errors.
import { getLineInfo, parse } from 'acorn'
import { nowhereIn } from './nowhere.js'
import { readsIn } from './reads.js'
import { comparedIn } from './same.js'

/** The names a pattern gives something to: `{ a, b: [c] }`. */
function names(pattern) {
  if (!pattern) return []
  if (pattern.type === 'Identifier') return [pattern.name]
  if (pattern.type === 'ObjectPattern') return pattern.properties.flatMap(p => names(p.value ?? p.argument))
  if (pattern.type === 'ArrayPattern') return pattern.elements.flatMap(names)
  return names(pattern.type === 'AssignmentPattern' ? pattern.left : pattern.argument)
}
const nameOf = node => node.name ?? node.value
const quoted = text => JSON.stringify(text)
const early = 'there is nothing to wait for before the plugin runs: `await` it in `enable`'

/** Something the script has to say another way. */
class Not extends SyntaxError {
  constructor(message, source, { start }) {
    super(message)
    this.loc = getLineInfo(source, start)
  }
}

/**
 * What a module needs (`import ... from`), and the body of a function `($own, $import, $async, $each)` that
 * does what it does, on one line more. `$own` is told its exports. `calls`: what it calls of objects that it
 * does not name itself, `[line, 'server', 'getBlock']`, where it does not look first whether there is such a thing.
 * `reads`: what its functions for events and commands read of what they are told (see reads.js). `sets`: the fields it sets of objects that it did not make, `[line, 'player', 'health']`.
 * `idle`: what has the name of something that the server looks for, and is neither exported nor used, `[line, 'onJoin']`.
 */
export function lowered(source) {
  const program = parse(source, { ecmaVersion: 'latest', sourceType: 'module', preserveParens: true, allowHashBang: true })
  // What to put in the place of parts of the text: `[from, to, text]`.
  let edits = []
  const put = (from, to, text) => void edits.push([from, to, text])
  const breaks = (from, to) => source.slice(from, to).split('\n').length - 1
  const lines = (from, to) => '\n'.repeat(breaks(from, to))
  const without = (from, to) => put(from, to, lines(from, to))

  /** A part of the text with what was put into it so far. The edits in it are used up. */
  function rendered(from, to) {
    const isInside = ([a, b]) => a >= from && b <= to
    const inside = edits.filter(isInside).sort((a, b) => a[0] - b[0])
    edits = edits.filter(edit => !isInside(edit))
    let out = ''
    let at = from
    for (const [a, b, text] of inside) {
      out += source.slice(at, a) + text
      at = b
    }
    return out + source.slice(at, to)
  }
  /** Where a sign stands first behind a place, not counting comments. */
  function find(sign, from) {
    let at = from
    while (!source.startsWith(sign, at)) {
      if (source.startsWith('/*', at)) at = source.indexOf('*/', at + 2) + 2
      else if (source.startsWith('//', at)) at = source.indexOf('\n', at)
      else at++
    }
    return at
  }

  // Where statements begin that are nothing but an expression.
  const statements = new Set()
  // Whether what is looked at now is in an `async` function.
  let waits = false
  const [calls, sets, forms, makes] = [[], [], [], new Set()]
  const looked = new Set()
  const own = new Set()

  function visit(node, parent) {
    if (Array.isArray(node)) return node.forEach(one => visit(one, parent))
    if (typeof node?.type !== 'string') return
    note(node, parent)
    const inner = () => {
      for (const key in node) if (node[key] && typeof node[key] === 'object') visit(node[key], node)
    }
    if (node.async && node.generator) throw new Not('there is no `async function*` in scripts', source, node)
    if (/Function/.test(node.type)) {
      const before = waits
      waits = node.async
      into(node, parent, inner)
      waits = before
    } else into(node, parent, inner)
  }
  function note(node, parent) {
    const set = node.type === 'AssignmentExpression' ? node.left : node.type === 'UpdateExpression' ? node.argument : undefined
    if (set?.type === 'MemberExpression' && set.object.type === 'Identifier' && !set.computed) sets.push([getLineInfo(source, node.start).line, set.object.name, set.property.name])
    if (node.type === 'AwaitExpression' && node.argument.type === 'CallExpression' && node.argument.callee.property?.name === 'showForm') {
      forms.push([getLineInfo(source, node.start).line, node.argument.callee.object.name])
    }
    if (node.type === 'VariableDeclarator' && node.id.type === 'Identifier' && ['ObjectExpression', 'NewExpression'].includes(node.init?.type)) makes.add(node.id.name)
    if (node.type === 'MemberExpression' && node.object.type === 'Identifier' && !node.computed) {
      const [of, name] = [node.object.name, node.property.name]
      if (parent.type === 'CallExpression' && parent.callee === node && !parent.optional) calls.push([getLineInfo(source, node.start).line, of, name])
      else looked.add(`${of}.${name}`)
    }
    for (const pattern of [node.type === 'VariableDeclarator' && node.id, node.type === 'CatchClause' && node.param, /Function|Class/.test(node.type) && node.id, ...(node.params ?? [])]) {
      for (const name of names(pattern || null)) own.add(name)
    }
  }
  function into(node, parent, inner) {
    switch (node.type) {
      case 'ArrowFunctionExpression': {
        if (!node.async) return inner()
        const { params, body } = node
        // (`async name => ..`, without parentheses.)
        const bare = params.length > 0 && !source.slice(node.start + 5, params[0].start).trim()
        put(node.start, node.start + 5, `(...$a) => $async(this, $a, function* ${bare ? '(' : ''}`)
        visit(params, node)
        const arrow = find('=>', params.at(-1)?.end ?? node.start + 5)
        put(arrow, arrow + 2, bare ? ')' : '')
        const short = body.type !== 'BlockStatement'
        if (short) put(body.start, body.start, '{ return (')
        visit(body, node)
        return put(node.end, node.end, short ? ') })' : ')')
      }
      case 'FunctionDeclaration':
      case 'FunctionExpression': {
        if (!node.async) return inner()
        // (A method's `async` stands before its name, and the function begins behind that.)
        const method = parent.type === 'MethodDefinition' || (parent.type === 'Property' && parent.method)
        const word = method ? source.slice(0, parent.key.start).lastIndexOf('async') : node.start
        put(word, word + 5, '')
        const open = method ? node.start : find('(', node.id?.end ?? find('function', node.start) + 8)
        put(open, open, '() { return $async(this, arguments, function* ')
        inner()
        return put(node.end, node.end, ') }')
      }
      case 'AwaitExpression': {
        if (!waits) throw new Not(early, source, node)
        // (A line that begins with a parenthesis would belong to the one before it.)
        const alone = parent.type === 'ExpressionStatement'
        const begins = !alone && statements.has(node.start)
        put(node.start, node.argument.start, alone ? 'yield ' : begins ? 'void 0, (yield ' : '(yield ')
        inner()
        return put(node.end, node.end, (alone ? '' : ')') + lines(node.start, node.argument.start))
      }
      case 'ExpressionStatement':
        statements.add(node.start)
        return inner()
      case 'ForOfStatement': {
        inner()
        if (!node.await) return
        if (!waits) throw new Not(early, source, node)
        const { left, right, body } = node
        const [into, of] = [left, right].map(part => rendered(part.start, part.end))
        const takes = left.type === 'VariableDeclaration' ? `${into} = $r.value;` : `(${into} = $r.value);`
        const more = breaks(node.start, body.start) - breaks(left.start, left.end) - breaks(right.start, right.end)
        put(node.start, body.start, `for (let $i = $each(${of}), $r; !($r = yield $i.next()).done;) { ${takes} ${'\n'.repeat(more)}`)
        return put(node.end, node.end, ' }')
      }
      case 'Super':
        if (waits) throw new Not('there is no `super` in `async` functions of scripts', source, node)
        return
      case 'ImportExpression':
        throw new Not('a script says at its top what it needs: `import ... from ...`', source, node)
      default:
        return inner()
    }
  }

  // What the module imports comes first, wherever it stands.
  const first = []
  const gives = []
  const needs = new Set()
  const taken = (node, all) => needs.add(node.source.value) && `$import(${quoted(node.source.value)}, ${JSON.stringify(all)}, ${getLineInfo(source, node.start).line})`
  for (const node of program.body) {
    switch (node.type) {
      case 'ImportDeclaration': {
        const whole = node.specifiers.find(s => s.type === 'ImportNamespaceSpecifier')
        if (node.source.value !== 'flint-plugin') for (const { local } of node.specifiers) own.add(local.name)
        const some = node.specifiers.filter(s => s !== whole).map(s => [s.imported ? nameOf(s.imported) : 'default', s.local.name])
        const from = taken(node, some.map(([name]) => name))
        if (whole) first.push(`const ${whole.local.name} = ${from};`)
        if (some.length) first.push(`const { ${some.map(([name, local]) => `${quoted(name)}: ${local}`).join(', ')} } = ${from};`)
        if (!node.specifiers.length) first.push(`${from};`)
        without(node.start, node.end)
        break
      }
      case 'ExportAllDeclaration':
        if (node.exported) gives.push([nameOf(node.exported), taken(node, [])])
        else first.push(`$own(${taken(node, [])}, true);`)
        without(node.start, node.end)
        break
      case 'ExportNamedDeclaration':
        if (node.declaration) {
          const { declarations, id } = node.declaration
          for (const name of declarations ? declarations.flatMap(d => names(d.id)) : [id.name]) gives.push([name, name])
          without(node.start, node.declaration.start)
          visit(node.declaration, node)
          break
        }
        for (const { exported, local } of node.specifiers) {
          const from = node.source && taken(node, [nameOf(local)])
          gives.push([nameOf(exported), from ? `${from}[${quoted(nameOf(local))}]` : local.name])
        }
        without(node.start, node.end)
        break
      case 'ExportDefaultDeclaration': {
        const { declaration } = node
        const named = declaration.id && declaration.type.endsWith('Declaration')
        gives.push(['default', named ? declaration.id.name : '$default'])
        if (named) without(node.start, declaration.start)
        else put(node.start, declaration.start, `const $default = ${lines(node.start, declaration.start)}`)
        visit(declaration, node)
        if (!named) put(declaration.end, node.end, `;${lines(declaration.end, node.end)}`)
        break
      }
      default:
        visit(node, program)
    }
  }
  if (source.startsWith('#!')) put(0, 2, '//')
  const getters = gives.map(([name, is]) => `get ${quoted(name)}() { return ${is} }`)
  const given = calls.filter(([, of, name]) => !own.has(of) && !looked.has(`${of}.${name}`))
  const reads = readsIn(program).map(([at, ...read]) => [getLineInfo(source, at).line, ...read])
  const same = comparedIn(program)
  const onLines = all => all.map(([at, ...one]) => [getLineInfo(source, at).line, ...one])
  same.compared = onLines(same.compared)
  const { made, names: strange, values } = nowhereIn(program)
  const nowhere = { made, names: onLines(strange), values: onLines(values) }
  // (`function onJoin(player) { ... }`, without an `export` before it.)
  const isOnce = name => source.split(new RegExp(`(?<![\\w$])${name}(?![\\w$])`)).length === 2
  const idle = program.body
    .flatMap(node => node.declarations ?? (node.type === 'FunctionDeclaration' ? [node] : []))
    .filter(({ id, init, body }) => (id.type === 'Identifier' && (/^on[A-Z]\w+$/.test(id.name) ? body || /Function/.test(init?.type) : id.name === 'commands' && init?.type === 'ObjectExpression')) && isOnce(id.name))
    .map(({ id }) => [getLineInfo(source, id.start).line, id.name, gives.some(([name]) => name === 'default')])
  return { needs: [...needs], calls: given, idle, reads, same, nowhere, sets: sets.filter(([, of]) => !makes.has(of)), forms, body: `$own({ ${getters.join(', ')} }); ${first.join(' ')}\n${rendered(0, source.length)}` }
}
