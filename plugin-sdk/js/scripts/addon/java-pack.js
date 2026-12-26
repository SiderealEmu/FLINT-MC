// A resource pack for Java's game as a plugin, a data pack, or both in one: `plugins/cool.zip`, as it was downloaded. The
// server itself makes files for both editions of it and reads the data pack (src/plugin/java_pack.rs), and here is only
// what it is called and what there is to say.
import * as host from 'flint:script/source'
import { server } from '../../sdk/server.js'

const plural = (n, one) => `${n} ${n === 1 ? one : `${one}s`}`

/** The plugin that the pack is. */
export function javaPackOf({ name, description, version }) {
  let made
  return {
    name,
    description,
    version,
    authors: [],
    content: Object.assign(() => {
      made = JSON.parse(host.javaPackContent())
      return {}
    }, { later: true }),
    enable() {
      if (!made) return
      if (made.data) server.log('info', `a data pack: ${plural(made.data, 'file')} for the world and its rules`)
      const theirs = [[made.pictures, 'picture'], [made.sounds, 'sound'], [made.texts || made.words, 'text'], [made.items, 'item look']]
        .flatMap(([n, one]) => (n ? [plural(n, one)] : []))
      if (made.java) server.log('info', `a resource pack for Java, for players of both editions: ${plural(made.java, 'file')}${theirs.length ? `, and for Bedrock players ${theirs.join(', ')}` : ', of which nothing is for Bedrock players'}`)
      for (const note of made.notes.slice(0, 40)) server.log('warn', note)
      if (made.notes.length > 40) server.log('warn', `and ${made.notes.length - 40} more like these`)
    },
  }
}
