// The particle effects of an add-on (`particles/*.json`, as Snowstorm writes them). Bedrock's game plays such a file itself,
// and Flint plays it for Java's.
import { particleLike, textOf } from './api/particles.js'

export class Particles {
  #all
  #used = new Set()

  constructor(addon, names) {
    Object.assign(this, { addon, names })
  }

  /** What a plugin adds for each, by the add-on's id. */
  get all() {
    if (this.#all) return this.#all
    const { addon, names } = this
    this.#all = new Map()
    for (const [, file] of addon.all(addon.resources, 'particles')) {
      const { identifier: id, basic_render_parameters: { texture } = {} } = file.particle_effect?.description ?? {}
      if (typeof id !== 'string') continue
      if (/^minecraft:/.test(id)) {
        addon.note(`${id} stays as it is: an add-on's changes to the game's own particles are not taken`)
        continue
      }
      // (Without a picture there is a note about it already.)
      const picture = addon.picture(texture ?? 'textures/particle/particles', 'whole', 512)
      if (picture) this.#all.set(id.toLowerCase(), { name: names.nameOf(id), texture: picture, file: JSON.stringify(file) })
    }
    return this.#all
  }

  /** What Flint calls an effect that something of the add-on gives off, which is needed from then on. Undefined: nobody knows it. */
  id(effect) {
    const own = this.all.get(effect.toLowerCase())
    if (!own) return particleLike(effect) && textOf(particleLike(effect), [])
    this.#used.add(own)
    return `${this.names.id}:${own.name}`
  }

  get used() {
    return [...this.#used]
  }
}
