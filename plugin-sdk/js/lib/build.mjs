// Makes a plugin's `.wasm` file out of its JavaScript or TypeScript.
import { componentize } from 'componentize-qjs'
import { build as bundle } from 'esbuild'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { briefly } from '../sdk/asked.js'
import { hint, isElsewhere, onlyTold, things, undefinedName } from '../sdk/names.js'
import { readable } from '../sdk/places.js'
import { lowered } from '../scripts/lower.js'
import { oddIn } from '../scripts/odd.js'
import { declarations, insteadOf, tables, witPath } from './generate.mjs'
import { camel, readWit, witOf } from './wit.mjs'

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const sdk = join(root, 'sdk')

export const api = () => readWit(readFileSync(witPath, 'utf8'))

/** Writes the types that editors and TypeScript read. */
export function writeTypes(path = join(root, 'flint-plugin.d.ts')) {
  const own = readFileSync(join(sdk, 'types.d.ts'), 'utf8')
  const text = `// Made by \`flint-plugin types\` from flint.wit: do not change it here.\n${own}\n${declarations(api())}`
  if (!existsSync(path) || readFileSync(path, 'utf8') !== text) writeFileSync(path, text)
  return path
}

const files = {
  ...Object.fromEntries(['.png', '.ogg', '.nbt', '.bin'].map(end => [end, 'binary'])),
  ...Object.fromEntries(['.txt', '.html', '.css', '.svg', '.sql', '.mcfunction'].map(end => [end, 'text'])),
}

/** Where a plugin starts: what its package.json says, or a file with a usual name. */
function entryOf(folder, project) {
  const names = [project.main, 'plugin.ts', 'plugin.js', 'src/plugin.ts', 'src/plugin.js'].filter(Boolean)
  const found = names.map(name => join(folder, name)).find(existsSync)
  if (!found) throw new Error(`${folder} has no plugin.js or plugin.ts`)
  return found
}

/** What the plugin is called and so on, for what the plugin itself does not say. */
function projectInfo(project, entry) {
  const person = one => (typeof one === 'string' ? one.replace(/\s*[<(].*$/, '') : one?.name)
  const id = (project.name ?? basename(entry).replace(/\.\w+$/, '')).replace(/^@[^/]*\//, '')
  const authors = [project.author, ...(project.contributors ?? [])].map(person).filter(Boolean)
  return { id, version: project.version ?? '0.1.0', description: project.description ?? '', authors }
}

/** `"flint": { "impact": 4 }` in package.json, how heavy the plugin is, as the part of its file that says it. */
function impactOf(project) {
  const impact = project.flint?.impact
  if (impact === undefined) return []
  if (!Number.isInteger(impact) || impact < 1 || impact > 10) throw new Error(`package.json: flint.impact is ${JSON.stringify(impact)}, not a whole number from 1 to 10`)
  const [name, text] = ['flint:impact', String(impact)].map(part => Buffer.from(part))
  // (All of it is shorter than 128 bytes, so each length is one byte.)
  return [0, 1 + name.length + text.length, name.length, ...name, ...text]
}

/** For every line of the built file the file and line it is from, as `[line, file, line]` where that jumps. */
function origins(map, folder) {
  const digits = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
  const jumps = []
  let [source, line] = [0, 0]
  let last
  map.mappings.split(';').forEach((segments, at) => {
    let here
    for (const segment of segments ? segments.split(',') : []) {
      const numbers = []
      let [value, shift] = [0, 0]
      for (const char of segment) {
        const digit = digits.indexOf(char)
        value |= (digit & 31) << shift
        shift += 5
        if (!(digit & 32)) {
          numbers.push(value & 1 ? -(value >> 1) : value >> 1)
          ;[value, shift] = [0, 0]
        }
      }
      if (numbers.length < 4) continue
      source += numbers[1]
      line += numbers[2]
      here ??= [source, line]
    }
    if (!here) return
    const path = resolve(folder, 'out', map.sources[here[0]])
    const file = path.startsWith(sdk) || map.sources[here[0]].includes('flint:') ? '' : relative(folder, path).replaceAll('\\', '/')
    // (Lines count from 1, and the table itself is the first of the built file.)
    const now = [at + 2, file, here[1] + 1]
    if (!last || last[1] !== now[1] || (file && now[2] - last[2] !== now[0] - last[0])) jumps.push((last = now))
  })
  return jumps
}

const looks = ['lookingAt', 'targetBlock', 'targetEntity']
const stands = ['npcs', 'holograms']
const clicks = ['click', 'clickEvent', 'click_event', 'hover', 'hoverEvent', 'hover_event']
/** Calls that the SDK has in it for all plugins, and what one uses of it that needs them. */
const behind = { block: ['onUse'], broadcastParts: clicks, eyeLocation: looks, findPlayer: ['getPlayer'], httpSend: ['fetch'], inventory: ['equipment'], isInPlay: stands, mergeEntityData: ['holograms'], playerByUuid: ['getPlayer'], raycast: looks, sendParts: clicks, setEquipment: ['npcs'], setInventory: ['clearInventory'], setSaved: stands, setSlot: ['setEquipment'], showForm: ['ask'], socketOpen: ['WebSocket'], spawnEntity: ['holograms'], spawnNpc: ['npcs'], tcpConnect: ['tcp'], tcpListen: ['tcp'] }

/**
 * Whether a plugin made of these files calls something of the server, by the call's name in JavaScript: its file
 * asks for no more than that. Whoever puts names together (`server[name]`) asks for everything.
 *
 * @param {string[]} files
 */
export function namedIn(files) {
  const [words, own, asked] = [new Set(), new Set(), new Set()]
  for (const file of files) {
    const text = readFileSync(file, 'utf8')
    if (file.startsWith(sdk)) {
      // (Comments and names.js only speak of calls.)
      const calls = file.endsWith('names.js') ? '' : text.replace(/^\s*(\/\/|\/?\*).*$/gm, '')
      for (const [, name] of calls.matchAll(/\bserver\.(\w+)\(/g)) own.add(name)
    } else if (/\bserver\s*(\?\.\s*)?\[|\bin\s+server\b|\.\.\.\s*server\b|\b(Reflect|Object)\s*\.\s*\w+\s*\(\s*server\b/.test(text)) return () => true
    else {
      for (const [word] of text.matchAll(/[\w$]+/g)) words.add(word)
      // (`mob.remove()` is `server.removeEntity(mob)`.)
      for (const [, name] of text.matchAll(/\.\s*(\w+)\s*(?:\?\.\s*)?\(/g)) asked.add(name)
    }
  }
  return name => words.has(name) || (briefly(name) !== name && asked.has(briefly(name))) || (behind[name]?.some(word => words.has(word)) ?? own.has(name))
}

/**
 * What the plugin's own files call of `server` that is no call of it, each with its place. (An editor that knows
 * the types says so as well.) What they look for first, `if (server.newCall)`, is left out.
 *
 * @param {string[]} files
 * @param {string[]} all
 * @param {string[]} before What some of them were called before.
 */
export function unknownIn(files, all, before = []) {
  const [odd, calls] = [[], insteadOf()]
  for (const file of ownOf(files)) {
    // (A comment stays as long as it is, in lines.)
    const text = readFileSync(file, 'utf8').replace(/\/\*[^]*?\*\/|(?<![:'"`\\])\/\/.*/g, comment => comment.replace(/[^\n]/g, ''))
    for (const { 1: of, 2: name, index } of text.matchAll(/(?<![\w$.])(\w+)\.(\w+)\s*(?:[-+*/]?=(?![=>])|\+\+|--)/g)) {
      const why = !new RegExp(`\\b(?:const|let|var)\\s+${of}\\s*=\\s*(?:\\{|new\\b)`).test(text) && onlyTold(of, name)
      if (why) odd.push(`${file}:${text.slice(0, index).split('\n').length}: ${why}`)
    }
    if (!/\bimport\s*(type\s*)?\{[^}]*\bserver\b(?!\s+as\b)[^}]*\}\s*from\s*['"]flint-plugin['"]/.test(text)) continue
    for (const { 1: name, index } of text.matchAll(/(?<![\w$.])server\.(\w+)\(/g)) {
      if (all.includes(name) || before.includes(name) || new RegExp(`(?<![\\w$.])server\\.${name}\\b(?!\\()`).test(text)) continue
      const said = hint(name, all, calls)
      odd.push(`${file}:${text.slice(0, index).split('\n').length}: there is no server.${name}${said ? `: ${said}` : ''}`)
    }
  }
  return odd
}

/** The files of code that are the plugin's own. */
const ownOf = files => files.filter(file => !file.startsWith(sdk) && /\.[cm]?[jt]sx?$/.test(file) && !/[\\/]node_modules[\\/]/.test(file))

/**
 * What else looks wrong in the plugin's own files of plain JavaScript, as scripts are told of it. (TypeScript has its own eyes.)
 *
 * @param {string[]} files
 * @param {{ [table: string]: any }} known What `flint:tables` holds.
 */
export function oddOf(files, known) {
  things.server ??= Object.defineProperties({}, Object.fromEntries([...Object.keys(known.functions).map(name => [name, { value: true, enumerable: true }]), ...Object.keys(known.before).map(name => [name, { value: true }])]))
  // (Node.js has things that the server has not.)
  const isThere = name => name in globalThis && !isElsewhere(name)
  const exported = [...readFileSync(join(sdk, 'index.js'), 'utf8').matchAll(/^export (?:\w+ (\w+)|\{([^}]*)\})/gm)].flatMap(([, one, all]) => one ?? all.split(',').map(name => name.trim()))
  const meant = name => (exported.includes(name) ? `there is no ${name}: \`import { ${name} } from 'flint-plugin'\` brings it` : undefinedName(name))
  return ownOf(files)
    .filter(file => /\.[cm]?js$/.test(file))
    .flatMap(file => {
      let module
      try {
        module = lowered(readFileSync(file, 'utf8'))
      } catch {
        return [] // (Whatever is wrong with it, the bundler says it.)
      }
      return oddIn(known, module, { isThere, meant }).map(([line, why]) => `${file}:${line}: ${why}`)
    })
}

/**
 * Builds the plugin in `folder` (or the one file it is) and returns its bytes and id, and what looks wrong in it.
 *
 * @param {string} folder
 */
export async function build(folder) {
  let entry = resolve(folder)
  let project = {}
  if (/\.[cm]?[jt]s$/.test(entry)) folder = dirname(entry)
  else {
    folder = entry
    const path = join(folder, 'package.json')
    if (existsSync(path)) project = JSON.parse(readFileSync(path, 'utf8'))
    entry = entryOf(folder, project)
  }
  const read = api()
  const info = projectInfo(project, entry)
  const impact = impactOf(project)
  const given = { 'flint:user': entry, 'flint:project': { contents: `export default ${JSON.stringify(info)}\n`, loader: 'js' } }
  const start = join(sdk, 'run.js')
  const { files } = await bundled(start, folder, read, given)
  const isNamed = namedIn(files)
  const isWanted = f => [f.name, ...f.was].some(name => isNamed(camel(name)))
  const known = await import(`data:text/javascript,${encodeURIComponent(tables(read))}`)
  const odd = [...unknownIn(files, read.functions.map(f => camel(f.name)), read.functions.flatMap(f => f.was.map(camel))), ...oddOf(files, known)]
  const [named, unnamed] = [true, false].map(is => read.functions.filter(f => isWanted(f) === is))
  const made = mkdtempSync(join(tmpdir(), 'flint-plugin-'))
  try {
    const wit = join(made, 'flint.wit')
    writeFileSync(wit, witOf(readFileSync(witPath, 'utf8'), name => named.some(f => f.name === name)))
    given['flint:tables'] = { contents: tables({ ...read, functions: named }, unnamed.map(f => camel(f.name))), loader: 'js' }
    const component = await componentOf(start, folder, read, given, 'plugin', wit)
    return { wasm: Buffer.concat([component, Buffer.from(impact)]), id: info.id, folder, version: read.version, odd }
  } finally {
    rmSync(made, { recursive: true })
  }
}

/**
 * The component that the file `start` becomes with the modules `given`: their paths, or what is in them.
 * `small`: nobody will look for a line in it.
 */
export async function componentOf(start, folder, read, given, world, wit, small = false) {
  const { script, map } = await bundled(start, folder, read, given, small)
  const lines = small ? [] : origins(JSON.parse(map), folder)
  const jsSource = `globalThis.__flint_lines = ${JSON.stringify(lines)}\n${script}`
  // (The plugin's module runs now, up to `enable`: what it holds then is in the file.)
  const { component } = await componentize({ witPath: wit, jsSource, world, sync: true }).catch(error => {
    throw new Error(readable(error.message.replace(/^[^]*Failed to finish JavaScript module evaluation: (Error: )?/, ''), lines).join('\n'))
  })
  return component
}

/** All of a plugin's code in one text, where its lines are from, and the files that are in it. */
async function bundled(start, folder, read, given, small = false) {
  const made = { 'flint:tables': { contents: tables(read), loader: 'js' }, ...given }
  const { outputFiles, metafile } = await bundle({
    entryPoints: [start],
    absWorkingDir: folder,
    outdir: join(folder, 'out'),
    bundle: true,
    write: false,
    format: 'esm',
    platform: 'neutral',
    mainFields: ['module', 'main'],
    target: 'es2023',
    // The engine finishes no promise by itself: `async` is built on the SDK's own.
    supported: { 'async-await': false, 'async-generator': false, 'for-await': false, 'top-level-await': false },
    keepNames: true,
    minify: small,
    sourcemap: 'external',
    metafile: true,
    loader: files,
    logLevel: 'silent',
    plugins: [
      {
        name: 'flint',
        setup(on) {
          on.onResolve({ filter: /^flint-plugin$/ }, () => ({ path: join(sdk, 'index.js') }))
          on.onResolve({ filter: /^flint:/ }, ({ path }) => {
            if (path === 'flint:server') return { path: `flint:plugin/server@${read.version}`, external: true }
            if (path.startsWith('flint:script/')) return { path, external: true }
            if (typeof made[path] === 'string') return { path: made[path] }
            return path in made ? { path, namespace: 'flint' } : { errors: [{ text: `there is no "${path}"` }] }
          })
          on.onLoad({ filter: /.*/, namespace: 'flint' }, ({ path }) => made[path])
        },
      },
    ],
  })
  const [script, map] = ['.js', '.js.map'].map(end => outputFiles.find(file => file.path.endsWith(end)).text)
  const inputs = Object.keys(metafile.inputs).filter(file => !file.startsWith('flint:') && /\.[cm]?[jt]sx?$/.test(file))
  return { script, map, files: inputs.map(file => resolve(folder, file)) }
}
