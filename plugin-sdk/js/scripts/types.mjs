// What editors know of scripts: the types of flint-plugin, which need no `import` there.
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { writeTypes } from '../lib/build.mjs'

const root = fileURLToPath(new URL('..', import.meta.url))
const read = path => readFileSync(path, 'utf8')

/** One file for a plugins folder, `flint-plugin.d.ts` beside the scripts. */
export function scriptTypes() {
  const types = read(writeTypes()).replace(/^\/\/.*\n/, '').replace('\ndeclare global {', '\nglobal {')
  const names = [...read(join(root, 'sdk/index.js')).matchAll(/^export (?:const (\w+)|\{ (.*) \})/gm)].flatMap(([, one, some]) => (one ? [one] : some.split(', ')))
  const there = names.map(name => `declare const ${name}: typeof import('flint-plugin').${name}`)
  // (What is made with a type of one's own has to be written out: `import type { Reading } from 'flint-plugin'`.)
  const kinds = [...types.matchAll(/^export (?:interface|type) (\w+)(?= [={]| extends)/gm)].map(([, name]) => `type ${name} = import('flint-plugin').${name}`)
  return `// For editors: what scripts can use. \`flint --new-plugin <script>.js\` (or \`.ts\`) renews it.
declare module 'flint-plugin' {
${types}}

// All of it is there without an \`import\`.
${there.join('\n')}
${kinds.join('\n')}

${read(join(root, 'files.d.ts'))}`
}
