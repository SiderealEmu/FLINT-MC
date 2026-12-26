// Conditions and numbers of Bedrock's files that are asked once, when the add-on is read: `q.block_state('cool:lit') == true`.
// (The formulas in animations are for the players' games: Flint reads those itself.)

const parts = /\s*(?:(\d+\.?\d*(?:e-?\d+)?|\.\d+)f?|'([^']*)'|([a-z_][\w.]*)|(==|!=|<=|>=|&&|\|\||\?\?|[-+*/<>!?:(),;=[\]]))/iy

function split(text) {
  const all = []
  parts.lastIndex = 0
  while (parts.lastIndex < text.trimEnd().length) {
    const at = parts.lastIndex
    const found = parts.exec(text)
    if (!found) throw new Error(`'${text}' cannot be read from character ${at + 1} on`)
    const [, number, string, name, sign] = found
    all.push(number !== undefined ? { value: Number(number) } : string !== undefined ? { value: string } : name ? { name: name.toLowerCase() } : { sign })
  }
  return all
}

const levels = [['??'], ['||'], ['&&'], ['==', '!='], ['<', '>', '<=', '>='], ['+', '-'], ['*', '/']]
const number = value => (typeof value === 'number' ? value : value === true ? 1 : value === false || value === undefined ? 0 : Number(value) || 0)
const truth = value => (typeof value === 'string' ? value !== '' : number(value) !== 0)
const same = (a, b) => (typeof a === 'string' || typeof b === 'string' ? String(a) === String(b) : number(a) === number(b))
const signs = {
  '??': (a, b) => a ?? b,
  '||': (a, b) => truth(a) || truth(b),
  '&&': (a, b) => truth(a) && truth(b),
  '==': same,
  '!=': (a, b) => !same(a, b),
  '<': (a, b) => number(a) < number(b),
  '>': (a, b) => number(a) > number(b),
  '<=': (a, b) => number(a) <= number(b),
  '>=': (a, b) => number(a) >= number(b),
  '+': (a, b) => number(a) + number(b),
  '-': (a, b) => number(a) - number(b),
  '*': (a, b) => number(a) * number(b),
  '/': (a, b) => (number(b) ? number(a) / number(b) : 0),
}

const maths = {
  random: (a = 0, b = 1) => (number(a) + number(b)) / 2,
  random_integer: (a = 0, b = 1) => Math.round((number(a) + number(b)) / 2),
  die_roll: (n = 1, a = 0, b = 1) => (number(n) * (number(a) + number(b))) / 2,
  mod: (a, b) => number(a) % number(b),
  clamp: (a, low, high) => Math.min(Math.max(number(a), number(low)), number(high)),
}

/**
 * A formula taken apart: `{ is: 'number', value }`, `text`, `call` (`name`, `given`), `two` (`sign`, `a`, `b`), `not` and
 * `minus` (`a`), `choice` (`a`, `yes`, `no`). `array.skins[query.variant]` is a call as well.
 */
export function parse(text) {
  const all = split(text)
  let at = 0
  const is = sign => all[at]?.sign === sign && (at++, true)
  const need = sign => {
    if (!is(sign)) throw new Error(`'${text}' lacks a ${sign}`)
  }
  function choice() {
    const a = binary(0)
    if (!is('?')) return a
    const yes = choice()
    return { is: 'choice', a, yes, no: is(':') ? choice() : { is: 'number', value: 0 } }
  }
  function binary(level) {
    if (level === levels.length) return unary()
    let a = binary(level + 1)
    while (levels[level].includes(all[at]?.sign)) a = { is: 'two', sign: all[at++].sign, a, b: binary(level + 1) }
    return a
  }
  function unary() {
    if (is('!')) return { is: 'not', a: unary() }
    if (is('-')) return { is: 'minus', a: unary() }
    if (is('+')) return unary()
    if (is('(')) {
      const inner = choice()
      need(')')
      return inner
    }
    const { value, name } = all[at++] ?? {}
    if (value !== undefined) return { is: typeof value === 'number' ? 'number' : 'text', value }
    if (name === undefined) throw new Error(`'${text}' cannot be read`)
    if (name === 'true' || name === 'false') return { is: 'number', value: name === 'true' }
    const given = []
    if (is('[')) {
      given.push(choice())
      need(']')
    } else if (is('(') && !is(')')) {
      do given.push(choice())
      while (is(','))
      need(')')
    }
    return { is: 'call', name: name.replace(/^q\./, 'query.').replace(/^v\./, 'variable.').replace(/^t\./, 'temp.').replace(/^c\./, 'context.'), given }
  }
  const found = choice()
  if (at < all.length && !is(';')) throw new Error(`'${text}' cannot be read`)
  return found
}

/**
 * What a formula comes to. `ask(name, given)` answers what is asked for (`block_state`, without `query.`); undefined
 * is nothing, 0. Chance (`math.random`) is what it is on average.
 */
export function molang(text, ask = () => undefined) {
  if (typeof text !== 'string') return text
  const of = part => {
    switch (part.is) {
      case 'number':
      case 'text':
        return part.value
      case 'not':
        return !truth(of(part.a))
      case 'minus':
        return -number(of(part.a))
      case 'choice':
        return truth(of(part.a)) ? of(part.yes) : of(part.no)
      case 'two':
        return signs[part.sign](of(part.a), of(part.b))
    }
    const given = part.given.map(of)
    const [space, what] = part.name.split('.')
    if (space !== 'math') return ask(part.name.replace(/^query\./, ''), given)
    return what === 'pi' ? Math.PI : maths[what] ? maths[what](...given) : number(Math[what]?.(...given.map(number)))
  }
  return of(parse(text))
}

/** Whether a condition holds. */
export const holds = (text, ask) => truth(molang(text, ask))

/** What two numbers come to that a sign stands between. */
export const between = (sign, a, b) => number(signs[sign](a, b))
