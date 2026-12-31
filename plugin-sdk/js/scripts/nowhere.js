// Names that a script says and that nobody made: `Material.STONE`, `playr.kick()`, `count = 1` without a `let`. The engine
// finds out when it gets there, which may be the evening on which somebody wins.
import { close } from '../sdk/names.js'
import { bare, each, isFunction, namesIn } from './reads.js'

const isName = node => node?.type === 'Identifier'

/** Whether a name stands there as one that says what a thing is called, and not for the thing. */
function isLabel(node, parent) {
  if (!parent) return false
  if (['MemberExpression', 'MetaProperty'].includes(parent.type)) return parent.object !== node && !parent.computed
  if (['Property', 'MethodDefinition', 'PropertyDefinition'].includes(parent.type)) return parent.key === node && !parent.computed && !parent.shorthand
  return /^((Import|Export)\w*Specifier|ImportAttribute|ExportAllDeclaration|(Labeled|Break|Continue)Statement)$/.test(parent.type)
}

/**
 * The names that a script uses and makes nowhere, each where it is first: `[position, name, whether it is set there]`. (A name that is
 * made somewhere in the file counts as there: this never takes for wrong what is right.) And what the server is asked for
 * without being called, `[position, 'onlinePlayers']`: `for (const player of server.onlinePlayers)`.
 */
export function nowhereIn(program) {
  const [made, asked, used, called] = [new Set(['arguments', 'undefined']), new Set(), new Map(), new Set()]
  const [values, theirs] = [[], new Set()]
  const makes = pattern => namesIn(pattern).forEach(name => made.add(name))
  each(program, (node, parent) => {
    if (node.type === 'VariableDeclarator' || /^(Function|Class)/.test(node.type)) makes(node.id)
    if (isFunction(node)) node.params.forEach(makes)
    if (node.type === 'CatchClause') makes(node.param)
    if (/^Import\w*Specifier$/.test(node.type)) (parent.source.value === 'flint-plugin' && node.imported?.name === 'server' ? theirs : made).add(node.local.name)
    // (`typeof Material` may look first whether there is one.)
    if (node.type === 'UnaryExpression' && node.operator === 'typeof' && isName(bare(node.argument))) asked.add(bare(node.argument).name)
    if (node.type === 'CallExpression' && isName(node.callee)) called.add(node.callee.name)
    if (isName(node) && !isLabel(node, parent) && !used.has(node.name)) {
      used.set(node.name, [node.start, (parent.type === 'AssignmentExpression' && parent.operator === '=' && parent.left === node) || (/^For(In|Of)Statement$/.test(parent.type) && parent.left === node)])
    }
    if (node.type === 'MemberExpression' && !node.computed && isName(node.object) && node.object.name === 'server' && isValue(node, parent)) {
      values.push([node.start, node.property.name, parent.type === 'VariableDeclarator' && parent.id.name])
    }
  })
  return {
    made: [...made],
    names: [...used].filter(([name]) => ![made, asked, theirs].some(all => all.has(name))).map(([name, [at, isSet]]) => [at, name, isSet]),
    values: made.has('server') ? [] : values.filter(([, , into]) => !called.has(into)).map(([at, name]) => [at, name]),
  }
}

/** Whether something is wanted as a value where it stands, and nobody could want a function there. */
function isValue(node, parent) {
  if (['CallExpression', 'NewExpression'].includes(parent.type)) return parent.callee !== node
  if (parent.type === 'MemberExpression') return parent.object === node && !['apply', 'bind', 'call', 'name'].includes(parent.property.name)
  if (parent.type === 'ForOfStatement') return parent.right === node
  if (parent.type === 'BinaryExpression') return !/^[!=]=/.test(parent.operator)
  if (parent.type === 'VariableDeclarator') return isName(parent.id)
  return ['AwaitExpression', 'SpreadElement', 'TemplateLiteral'].includes(parent.type)
}

/**
 * What to say of them: `[line, why]`. `isThere(name)`: whether the SDK or the engine has something by that name. `meant(name, line)`: what
 * somebody means by it who has it from elsewhere. `functions`, `gives`: of `flint:tables`, what each call takes and gives.
 */
export function neverThere({ functions, gives }, isThere, meant, { made, names, values }) {
  const why = (line, name, isSet) => {
    if (isSet) return `there is no ${name} yet: \`let ${name}\` makes it, there or at the top of the file`
    const own = close(name, made)
    return meant(name, line) ?? `there is no ${name}${own.length ? `: did you mean ${own.join(', ')}?` : ''}`
  }
  const missing = names.filter(([, name]) => !isThere(name)).map(([line, name, isSet]) => [line, why(line, name, isSet)])
  // (`setTimeout(server.saveWorld, 100)`: what gives nothing can only be meant itself.)
  const uncalled = values
    .filter(([, name]) => Object.hasOwn(gives, name) && !functions[name].length)
    .map(([line, name]) => [line, `server.${name} is a function, and what it answers is server.${name}()`])
  return [...missing, ...uncalled].sort(([a], [b]) => a - b)
}
