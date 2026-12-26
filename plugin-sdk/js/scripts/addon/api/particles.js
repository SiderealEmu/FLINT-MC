// Particles: the add-on's own, and Java's for the game's.
import { server } from '../../../sdk/server.js'
import { lacks, number, place } from './core.js'
import { particleOf } from './ids.js'

export { particleLike } from './ids.js'

/** What an effect is told of itself: numbers by names such as `color.r`. */
export class MolangVariableMap {
  #all = new Map()

  #put(name, parts) {
    const own = String(name).toLowerCase().replace(/^(variable|v)\./, '')
    for (const [part, value] of Object.entries(parts)) this.#all.set(part ? `${own}${part}` : own, number(value))
  }
  setColorRGB(name, { red, green, blue }) {
    this.#put(name, { '.r': red, '.g': green, '.b': blue })
  }
  setColorRGBA(name, { red, green, blue, alpha }) {
    this.#put(name, { '.r': red, '.g': green, '.b': blue, '.a': alpha })
  }
  setFloat(name, value) {
    this.#put(name, { '': value })
  }
  setSpeedAndDirection(name, speed, { x, y, z }) {
    this.#put(name, { '.speed': speed, '.direction_x': x, '.direction_y': y, '.direction_z': z })
  }
  setVector3(name, { x, y, z }) {
    this.#put(name, { '.x': x, '.y': y, '.z': z })
  }

  /** The names and numbers, as many as Flint tells an effect. */
  get given() {
    return [...this.#all].slice(0, 32)
  }
}

// Java's particles that have a colour, and what else has to be said of each.
const coloured = { 'minecraft:dust': ',scale:1.0', 'minecraft:effect': '', 'minecraft:instant_effect': '' }
const float = value => (Number.isInteger(value) ? `${value}.0` : `${value}`)

/** A particle by Bedrock's name, as Flint's commands and calls have it. Undefined: there is none. */
export function particleText(name, variables) {
  const particle = particleOf(name)
  return particle && textOf(particle, variables?.given ?? [])
}

/** The same for one by Flint's name, with the numbers it is `given`. */
export function textOf(particle, given) {
  if (!particle.startsWith('minecraft:')) return given.length ? `${particle}{variables:{${given.map(([key, value]) => `${JSON.stringify(key)}:${float(value)}`).join(',')}}}` : particle
  const colour = new Map(given)
  const [r, g, b] = ['r', 'g', 'b'].map(part => colour.get(`color.${part}`))
  if (!(particle in coloured) || (r === undefined && particle !== 'minecraft:dust')) return particle
  return `${particle}{color:[${[r ?? 1, g ?? 0, b ?? 0].map(float).join(',')}]${coloured[particle]}}`
}

export function particleAt(name, dimension, at, variables, only) {
  const particle = particleText(String(name), variables)
  if (!particle) return lacks(`the particle ${name}`)
  try {
    server.spawnParticle(particle, place(dimension, at), 1, { x: 0, y: 0, z: 0 }, 0, only)
  } catch {
    lacks(`the particle ${name}`)
  }
}
