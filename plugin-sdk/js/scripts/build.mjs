// `npm run scripts`: makes what Flint runs scripts with, plugins that are one file in the plugins folder.
// That is a plugin too, for all of them: the engine, the SDK, and start.js. Flint takes it into itself
// when it is built after this (build.rs). And the types of what they can use, for editors.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'
import { api, componentOf } from '../lib/build.mjs'
import { witPath } from '../lib/generate.mjs'
import { scriptTypes } from './types.mjs'

const here = fileURLToPath(new URL('.', import.meta.url))
const to = join(here, '../build')

// What it asks of the server besides what every plugin can (src/plugin/scripts.rs answers).
const more = `
world script {
  include plugin;
  import flint:script/source;
}

package flint:script {
  interface source {
    /// The script's file without its ending, which is the plugin's id, and with it.
    name: func() -> string;
    main: func() -> string;
    /// A file of the script, by its path in the plugins folder.
    read: func(path: string) -> result<list<u8>, string>;
    /// What the first copy of the plugin made of the script, for the copies after it.
    kept: func() -> option<string>;
    keep: func(made: string);
    /// Why the script cannot run.
    failed: func(why: string);
    /// Its own lines begin to run, those outside of its functions, or have come to their end.
    reads: func(begins: bool);

    /// It is a data pack or a resource pack for Java's game: what it is called, as JSON. And then what the server makes of it,
    /// with what there is to say of that. Its files stay with the server.
    pack: func() -> option<string>;
    pack-content: func() -> result<string, string>;
  }
}
`

const folder = mkdtempSync(join(tmpdir(), 'flint-scripts-'))
try {
  const wit = join(folder, 'flint.wit')
  writeFileSync(wit, readFileSync(witPath, 'utf8') + more)
  const given = { 'flint:user': join(here, 'script.js'), 'flint:project': { contents: "export { project as default } from 'flint:user'", loader: 'js' } }
  const made = await componentOf(join(here, 'start.js'), here, api(), given, 'script', wit, true)
  const pack = (name, what) => writeFileSync(join(to, name), gzipSync(what, { level: 9 }))
  pack('scripts.wasm.gz', made)
  pack('scripts.d.ts.gz', scriptTypes())
  console.log(`build/scripts.wasm.gz: ${(made.length / 1e6).toFixed(1)} MB unpacked`)
} finally {
  rmSync(folder, { recursive: true })
}
