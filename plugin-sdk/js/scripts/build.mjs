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
  import flint:script/clock;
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

    /// It is a Bedrock add-on: the paths of all files in it, for \`read\`.
    files: func() -> option<list<string>>;
    /// It is a resource pack for Java's game: what it is called, as JSON. And then what is made of it for players of
    /// both editions, with what there is to say of that. Its files stay with the server.
    java-pack: func() -> option<string>;
    java-pack-content: func() -> result<string, string>;
    /// A picture of the add-on (PNG or TGA) as a PNG, and how wide and high it was. \`how\`: \`whole\`, \`first\` of
    /// those below one another in it, \`square\` that one drawn out to a square, \`middle\` with nothing around it;
    /// or whole with pixels that are there or not: \`cut\` those that are there by half, \`any\` those that are there at
    /// all, \`full\` each of them.
    picture: func(path: string, how: string, most: u32) -> result<tuple<list<u8>, u32, u32>, string>;
    /// A PNG with these pixels, four bytes each.
    png: func(width: u32, height: u32, pixels: list<u8>) -> option<list<u8>>;
    /// Java's keys of the texts that say just this in English (\`block.minecraft.stone\` for \`Stone\`), for each.
    java-keys: func(english: list<string>) -> list<list<string>>;
    /// What Java calls an item, a block or a sound of Bedrock's.
    java-item: func(name: string, data: u32) -> option<string>;
    java-sound: func(name: string) -> option<string>;
    /// Java's name of the potion in a bottle with this number: \`night_vision\`.
    java-potion: func(number: u32) -> option<string>;
    /// Whether the game's own data pack has a file: \`worldgen/template_pool/village/plains/houses\`.
    java-has: func(path: string) -> bool;
    /// A file of the game's own resource pack, as Mojang publishes it for people who make packs, and a picture of it.
    game: func(path: string) -> option<list<u8>>;
    /// These will be asked for: Mojang is asked at once for all that are not there yet.
    game-ready: func(paths: list<string>);
    game-picture: func(path: string, how: string, most: u32) -> option<tuple<list<u8>, u32, u32>>;
    /// The add-on's file at \`path\` is in the resource pack for Bedrock's players, or Java's, called so.
    pack-file: func(bedrock: bool, name: string, path: string) -> result<_, string>;
    /// The add-on's picture at \`path\` stands in Java's resource pack in place of the one of the game's own that Bedrock calls
    /// \`name\` (\`blocks/stone\`), and this is how it moves. Which files that makes: none, if Java has nothing like it.
    java-pictures: func(name: string, path: string, ticks: u16, blend: bool, order: list<u16>) -> result<list<string>, string>;
    bedrock-has-picture: func(name: string) -> bool;
    bedrock-item: func(name: string) -> option<string>;
    /// Java's block for one of Bedrock's and its states (JSON), and the other way.
    java-block: func(name: string, states: string) -> option<string>;
    bedrock-block: func(block: string) -> option<tuple<string, string>>;
    mob-has: func(mob: string, what: string) -> bool;
    /// The base value one of the game's mobs has of an attribute.
    mob-usual: func(mob: string, attribute: string) -> option<f64>;
    /// Where the game's mobs turn up by themselves in Java: mob, biome, weight, and how many at once, least and most.
    game-spawns: func() -> list<tuple<string, string, u32, u32, u32>>;
  }
  /// The time in the overworld with all its days, in ticks: add-ons count those.
  interface clock {
    now: func() -> s64;
    set: func(ticks: s64);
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
