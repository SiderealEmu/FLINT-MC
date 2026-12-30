// Reads the plugin API (`plugin-sdk/wit/flint.wit`): its types, functions and events with their
// comments. Only what that file uses of the WIT language is known here.

/** `block-pos` as JavaScript names it: `blockPos`. */
export const camel = name => name.replace(/-([a-z0-9])/g, (_, c) => c.toUpperCase())
/** `block-pos` as a type is named: `BlockPos`. */
export const pascal = name => camel(`-${name}`)

/**
 * A type is `{ is: 'string' | 'bool' | 'char' | 'u8' | ... }`, `{ is: 'list' | 'option', of }`,
 * `{ is: 'tuple', of: [...] }`, `{ is: 'result', ok, err }` or `{ is: 'named', name }`.
 *
 * @param {string} text the WIT file
 */
export function readWit(text) {
  text = text.replaceAll('\r\n', '\n')
  const tokens = [...text.matchAll(/\/\/([^\n]*)|->|%?[A-Za-z_][\w-]*|\d[\w.]*|\S/g)]
  const api = { version: '', types: new Map(), functions: [], events: [], world: [] }
  let at = 0
  let doc = []

  // The next token that is no comment; the `///` lines before it are kept in `doc`.
  function skipComments() {
    while (tokens[at]?.[1] !== undefined) {
      const comment = tokens[at++][1]
      if (comment.startsWith('/')) doc.push(comment.slice(1).replace(/^ /, ''))
      else doc = []
    }
  }
  const peek = () => (skipComments(), tokens[at]?.[0])
  const next = () => {
    const token = peek()
    at++
    return token
  }
  const take = () => {
    const lines = doc
    doc = []
    return lines
  }
  const expect = what => {
    const got = next()
    if (got !== what) throw new Error(`flint.wit: "${what}" expected before ${text.slice(tokens[at - 1]?.index, tokens[at - 1]?.index + 40)}`)
  }
  const given = what => peek() === what && (at++, true)
  const name = () => next().replace(/^%/, '')

  function type() {
    const word = name()
    if (word === '_') return null
    if (!given('<')) return /^([us](8|16|32|64)|f32|f64|bool|char|string)$/.test(word) ? { is: word } : { is: 'named', name: word }
    const of = []
    while (!given('>')) {
      of.push(type())
      given(',')
    }
    if (word === 'tuple') return { is: word, of }
    if (word === 'result') return { is: word, ok: of[0] ?? null, err: of[1] ?? null }
    return { is: word, of: of[0] }
  }
  // `(a: x, b: y) -> z`
  function signature() {
    expect('(')
    const params = []
    while (!given(')')) {
      const param = name()
      expect(':')
      params.push({ name: param, type: type() })
      given(',')
    }
    return { params, result: given('->') ? type() : null }
  }
  // What stands between `{` and `}`, one after another.
  function members(read) {
    const all = []
    expect('{')
    while (peek() !== '}') {
      const lines = take()
      all.push({ name: name(), doc: lines, ...read() })
      take()
      given(',')
    }
    expect('}')
    return all
  }
  function inInterface(functions) {
    expect('{')
    while (peek() !== '}') {
      const lines = take()
      const word = name()
      if (word === 'use') {
        // (Every type is known by its name everywhere; only another name for one is news.)
        let last = ''
        for (let word = next(); word !== ';'; word = next()) {
          if (word === 'as') api.types.set(peek(), { kind: 'alias', name: peek(), doc: [], type: { is: 'named', name: last } })
          last = word
        }
      } else if (['record', 'variant', 'enum', 'flags'].includes(word)) {
        const known = name()
        const read = {
          record: () => (expect(':'), { type: type() }),
          variant: () => {
            if (!given('(')) return { type: null }
            const of = type()
            expect(')')
            return { type: of }
          },
          enum: () => ({}),
          flags: () => ({}),
        }[word]
        api.types.set(known, { kind: word, name: known, doc: lines, members: members(read) })
      } else if (word === 'type') {
        const known = name()
        expect('=')
        api.types.set(known, { kind: 'alias', name: known, doc: lines, type: type() })
        expect(';')
      } else {
        expect(':')
        expect('func')
        // (What it was called before is no part of what is said about it.)
        const [was, doc] = [lines.flatMap(line => /^@was: (\S+)$/.exec(line)?.[1] ?? []), lines.filter(line => !line.startsWith('@was: '))]
        functions.push({ name: word, doc, was, ...signature() })
        expect(';')
      }
      take()
    }
    expect('}')
    take()
  }

  expect('package')
  while (peek() !== ';') api.version += next()
  api.version = api.version.split('@')[1]
  expect(';')
  while (peek()) {
    take()
    const word = next()
    const known = name()
    if (word === 'world') break
    if (word !== 'interface') throw new Error(`flint.wit: "${word}" is not known here`)
    inInterface(known === 'server' ? api.functions : known === 'events' ? api.events : [])
  }
  return api
}

/**
 * The same file without the calls whose names `kept` does not take. What a plugin asks the server for is told to
 * the server's owner by the calls that its file names.
 *
 * @param {string} text the WIT file
 * @param {(name: string) => boolean} kept
 */
export function witOf(text, kept) {
  text = text.replaceAll('\r\n', '\n')
  const [from, to] = [text.indexOf('\ninterface server {'), text.indexOf('\n}\n', text.indexOf('\ninterface server {'))]
  const calls = text.slice(from, to + 1).replace(/(?:^ +\/\/[^\n]*\n)*^ +%?([\w-]+): func\([^;]*;[^\n]*\n/gm, (all, name) => (kept(name) ? all : ''))
  return text.slice(0, from) + calls + text.slice(to + 1)
}
