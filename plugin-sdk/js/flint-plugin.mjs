#!/usr/bin/env node
// The command `flint-plugin`: see README.md.
import { existsSync, mkdirSync, readdirSync, readFileSync, watch, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { build, writeTypes } from './lib/build.mjs'

const usage = `flint-plugin new <folder> [ts]                starts a plugin, in JavaScript or TypeScript
flint-plugin build [folder] [--out file.wasm]   builds it (--watch: again after every change)
flint-plugin types                              writes the types for editors`

function newPlugin(folder, ts) {
  const path = resolve(folder)
  const id = basename(path)
  if (!/^[a-z][a-z0-9_-]*$/.test(id)) throw new Error(`"${id}" cannot be a plugin's name: a small letter first, then a to z, 0 to 9, _ and -`)
  if (existsSync(path) && readdirSync(path).length) throw new Error(`${path} is not empty`)
  const sdk = dirname(fileURLToPath(import.meta.url))
  const names = ts ? { 'plugin.js': 'plugin.ts', 'jsconfig.json': 'tsconfig.json' } : {}
  mkdirSync(join(path, 'tests'), { recursive: true })
  for (const name of ['package.json', 'jsconfig.json', 'plugin.js', 'hello.test']) {
    let text = readFileSync(join(sdk, 'starter', name), 'utf8')
    if (name === 'package.json') text = text.replace('my-plugin', id).replace('file:flint-plugin', `file:${relative(path, sdk).replaceAll('\\', '/')}`)
    if (ts) text = text.replace('"plugin.js"', '"plugin.ts"').replace('    "checkJs": true,\n', '').replace('"*.js"', '"*.ts"')
    writeFileSync(join(path, name === 'hello.test' ? 'tests/hello.test' : (names[name] ?? name)), text)
  }
  writeFileSync(join(path, '.gitignore'), 'node_modules/\n*.wasm\n')
  console.log(`${relative('.', path) || '.'} is a plugin now. Next:\n  cd ${relative('.', path) || '.'}\n  npm install\n  npm run build`)
}

async function buildPlugin(folder, out) {
  const started = Date.now()
  const { wasm, id, folder: where, version, odd } = await build(folder)
  for (const line of odd) console.warn(line.startsWith(where) ? relative(where, line) : line)
  const path = resolve(out ?? join(where, `${id}.wasm`))
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, wasm)
  console.log(`${relative('.', path)}: ${(wasm.length / 1e6).toFixed(1)} MB, plugin API ${version}, in ${((Date.now() - started) / 1000).toFixed(1)} s`)
  return { where, path }
}

/** What is wrong, without the way it took through the tools. */
function problem(error) {
  if (error.errors?.length) return error.errors.map(({ text, location: at }) => (at ? `${at.file}:${at.line}: ${text}` : text)).join('\n')
  return error.message
}

const [command, ...args] = process.argv.slice(2)
const option = name => {
  const at = args.indexOf(name)
  return at < 0 ? undefined : args.splice(at, 2)[1]
}
try {
  if (command === 'new' && (args.length === 1 || (args.length === 2 && args[1] === 'ts'))) newPlugin(args[0], args.length === 2)
  else if (command === 'types') writeTypes()
  else if (command === 'build') {
    const out = option('--out')
    const again = args.includes('--watch')
    const folder = args.find(arg => !arg.startsWith('--')) ?? '.'
    writeTypes()
    if (!again) await buildPlugin(folder, out)
    else {
      let timer
      const run = () => buildPlugin(folder, out).catch(error => console.error(problem(error)))
      await run()
      watch(resolve(folder), { recursive: true }, (_, name) => {
        if (!name || /(^|[\\/])(node_modules|out|\.git)([\\/]|$)|\.wasm$/.test(name)) return
        clearTimeout(timer)
        timer = setTimeout(run, 100)
      })
    }
  } else {
    console.log(usage)
    process.exitCode = command === undefined || command === 'help' || command === '--help' ? 0 : 2
  }
} catch (error) {
  console.error(problem(error))
  process.exitCode = 1
}
