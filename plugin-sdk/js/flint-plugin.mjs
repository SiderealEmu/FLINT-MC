#!/usr/bin/env node
// The command `flint-plugin`: see README.md.
import { existsSync, mkdirSync, readdirSync, watch, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { build, writeTypes } from './lib/build.mjs'

const usage = `flint-plugin new <folder>                     starts a plugin
flint-plugin build [folder] [--out file.wasm]   builds it (--watch: again after every change)
flint-plugin types                              writes the types for editors`

function newPlugin(folder) {
  const path = resolve(folder)
  const id = basename(path)
  if (!/^[a-z][a-z0-9_-]*$/.test(id)) throw new Error(`"${id}" cannot be a plugin's name: a small letter first, then a to z, 0 to 9, _ and -`)
  if (existsSync(path) && readdirSync(path).length) throw new Error(`${path} is not empty`)
  const sdk = dirname(fileURLToPath(import.meta.url))
  const json = value => `${JSON.stringify(value, null, 2)}\n`
  const files = {
    'package.json': json({
      name: id,
      version: '0.1.0',
      description: 'A plugin for Flint',
      private: true,
      type: 'module',
      main: 'plugin.js',
      scripts: { build: 'flint-plugin build' },
      devDependencies: { 'flint-plugin': `file:${relative(path, sdk).replaceAll('\\', '/')}` },
    }),
    'jsconfig.json': json({
      compilerOptions: { checkJs: true, strict: true, target: 'es2023', lib: ['es2023'], module: 'esnext', moduleResolution: 'bundler', resolveJsonModule: true, types: ['flint-plugin/files'] },
    }),
    '.gitignore': 'node_modules/\n*.wasm\n',
    'plugin.js': `import { plugin, server } from 'flint-plugin'

export default plugin({
  commands: {
    hello: {
      description: 'Says hello',
      run({ player, reply }) {
        reply(\`§aHello, \${player?.name ?? 'console'}!\`)
      },
    },
  },
  enable() {
    console.log('Hello from JavaScript')
  },
  onJoin(player) {
    server.sendMessage(player, \`§eWelcome, \${player.name}\`)
  },
})
`,
    'tests/hello.test': `# What the plugin is to do. \`flint --test-plugin\` plays it, for Java and for Bedrock.

test Whoever joins is greeted
  Alex joins
  Alex sees "Welcome, Alex" in chat

test /hello says hello
  Alex joins
  Alex runs /hello
  Alex sees "Hello, Alex!"
`,
  }
  mkdirSync(join(path, 'tests'), { recursive: true })
  for (const [name, text] of Object.entries(files)) writeFileSync(join(path, name), text)
  console.log(`${relative('.', path) || '.'} is a plugin now. Next:\n  cd ${relative('.', path) || '.'}\n  npm install\n  npm run build`)
}

async function buildPlugin(folder, out) {
  const started = Date.now()
  const { wasm, id, folder: where, version } = await build(folder)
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
  if (command === 'new' && args.length === 1) newPlugin(args[0])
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
