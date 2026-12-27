// A pack for Java's game among the plugins: a data pack, a resource pack or both in one file, `plugins/cool.zip`. The server
// reads it (src/plugin/java_pack.rs), and here is only what it is called and what there is to say.
import * as host from 'flint:script/source'
import { server } from '../sdk/server.js'

const plural = (n, one) => `${n} ${n === 1 ? one : `${one}s`}`

/** The plugin that the pack is. */
export function packOf({ name, description, version }) {
  let made
  return {
    name,
    description,
    version,
    authors: [],
    content: Object.assign(() => {
      made = JSON.parse(host.packContent())
      return {}
    }, { later: true }),
    enable() {
      if (!made) return
      if (made.data) server.log('info', `a data pack: ${plural(made.data, 'file')} for the world and its rules`)
      const theirs = [[made.pictures, 'picture'], [made.sounds, 'sound'], [made.texts || made.words, 'text'], [made.items, 'item look']]
        .flatMap(([n, one]) => (n ? [plural(n, one)] : []))
      if (made.java) server.log('info', `a resource pack for Java, for players of both editions: ${plural(made.java, 'file')}${theirs.length ? `, and for Bedrock players ${theirs.join(', ')}` : ''}`)
      for (const note of made.notes.slice(0, 40)) server.log('warn', note)
      if (made.notes.length > 40) server.log('warn', `and ${made.notes.length - 40} more like these`)
    },
  }
}
