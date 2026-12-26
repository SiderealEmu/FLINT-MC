// The sounds of an add-on, as far as something of it makes them, and the game's by Java's names.
import * as host from 'flint:script/source'

const categories = { ambient: 'ambient', block: 'block', bottle: 'player', bucket: 'player', hostile: 'hostile', music: 'music', neutral: 'neutral', player: 'player', record: 'record', ui: 'master', weather: 'weather' }

export class Sounds {
  all = new Map()

  constructor(addon, names) {
    this.addon = addon
    this.names = names
    this.definitions = addon.merged('sounds/sound_definitions.json', file => file.sound_definitions ?? file)
  }

  /** The id of a sound that Bedrock knows as `mob.cool.growl`. Undefined: nobody knows it. */
  id(sound, more = {}) {
    const said = this.definitions[sound]
    if (!said) return host.javaSound(sound)
    const name = this.names.nameOf(sound.replaceAll('.', '_'))
    if (!this.all.has(name)) this.all.set(name, this.addon.try(`the sound ${sound}`, () => this.make(name, said, more)))
    return this.all.get(name) && `${this.names.id}:${name}`
  }

  make(name, { sounds = [], category = 'neutral', max_distance: far }, more) {
    const files = sounds.flatMap(one => {
      const path = this.addon.fileOf(typeof one === 'string' ? one : one.name, ['.ogg'])
      return path?.endsWith('.ogg') ? [host.read(path)] : []
    })
    if (!files.length) throw new Error('Flint plays Ogg Vorbis files (.ogg) only')
    return { name, files: files.slice(0, 16), range: Math.min(256, Math.max(1, Math.round(far ?? 16))), category: categories[category] ?? 'neutral', ...more }
  }

  get made() {
    return [...this.all.values()].filter(Boolean)
  }
}
