// The game's own files, which every Bedrock player has: an add-on can name them without bringing them, a picture
// (`textures/items/apple`), a shape (`geometry.cow.v1.8`), a movement. Mojang publishes them for people who make packs, and
// Flint takes from there what an add-on names, the first time it does.
import * as host from 'flint:script/source'
import { text as textOf } from '../../sdk/text.js'
import { looseJson } from './json.js'
import { shapesOf } from './shapes.js'

// Where something is that is not in the file of its own name.
const elsewhere = {
  'geometry.horse.v3': 'horse_v3', 'geometry.irongolem': 'iron_golem', 'geometry.lavaslime': 'magma_cube', 'geometry.polarbear': 'polar_bear', 'geometry.snowgolem': 'snow_golem',
  'geometry.villager.witch': 'witch', 'geometry.zombie.drowned': 'drowned', 'geometry.zombie.husk': 'husk', 'geometry.happy_ghast_ropes': 'happy_ghast', 'geometry.nautilus_saddle': 'nautilus',
  'geometry.nautilus.baby': 'nautilus_baby', 'geometry.slime.armor': 'slime_armor',
  'animation.horse.v3': 'horse_v3', 'animation.polarbear': 'polar_bear', 'animation.rabbit.move.v2': 'rabbit.v2', 'animation.snowgolem': 'snow_golem', 'animation.zombie': 'humanoid',
  'controller.render.horse.v3': 'horse_v3',
}
/**
 * What the files are called that may have this in them, `skip` words after its beginning: `geometry.cow.v1.8` is in `cow`,
 * `geometry.cow.v2` in `cow.v2`, and `geometry.cow.baby` in `baby_cow`.
 */
export function filesFor(name, skip = 1) {
  const known = Object.keys(elsewhere).find(one => name === one || name.startsWith(`${one}.`))
  if (known) return [elsewhere[known]]
  const [mob, kind = ''] = name.split('.').slice(skip)
  if (/^v([2-9]|\d\d)/.test(kind)) return [`${mob}.${kind}`, mob]
  if (skip === 1 && /^(cold|warm)$/.test(kind)) return [`${mob}.${kind}`]
  return name.startsWith('geometry.') && kind === 'baby' ? [`baby_${mob}`, mob] : [mob]
}

export class Game {
  files = new Map()
  models = []

  /** All of these will be asked for: at once is faster than one after another, the first time. */
  ready(paths) {
    const others = paths.filter(path => !this.files.has(path))
    if (others.length > 1) host.gameReady(others)
  }

  /** One of its files as JSON; undefined: there is none, or Mojang cannot be asked. */
  json(path) {
    if (!this.files.has(path)) {
      const found = /^[\w./-]+$/.test(path) ? host.game(path) : undefined
      this.files.set(path, found && looseJson(textOf(found)))
    }
    return this.files.get(path)
  }

  /** One that is no JSON. */
  text(path) {
    const found = host.game(path)
    return found && textOf(found).replace(/^\uFEFF/, '')
  }

  /** One of the files of its behaviour pack: `loot_tables/entities/zombie.json`, `entities/zombie.json`. */
  behaviour(path) {
    return this.json(`behavior_pack/${path}`)
  }

  /** What it calls a picture of an item or a block (`apple_golden`): what its list has under `textures`. */
  item(short) {
    return this.json('textures/item_texture.json')?.texture_data?.[short]?.textures
  }
  block(short) {
    return this.json('textures/terrain_texture.json')?.texture_data?.[short]?.textures
  }
  /** How its picture of a block moves, if it does. */
  flip(short) {
    const all = this.json('textures/flipbook_textures.json')
    return Array.isArray(all) ? all.find(one => one.atlas_tile === short) : undefined
  }

  /** A picture by its path without an ending, as `Addon.sized` gives it. */
  picture(path, how, most) {
    if (!/^textures\/[\w./-]+$/.test(path)) return undefined
    const made = host.gamePicture(path.replace(/\.(png|tga)$/, ''), how, most)
    return made && { png: made[0], width: made[1], height: made[2] }
  }

  /** The shape of one of its mobs. */
  shape(name) {
    const have = () => shapesOf(this.models).get(name)
    this.load(name)
    return have()
  }
  load(name, depth = 0) {
    if (!/^geometry\.\w/.test(name) || depth > 4) return
    for (const path of [...filesFor(name).map(file => `models/entity/${file}.geo.json`), 'models/mobs.json']) {
      const found = this.json(path)
      if (!found) continue
      if (!this.models.includes(found)) this.models.push(found)
      const like = Object.keys(found).find(key => key.startsWith(`${name}:`))
      if (like) this.load(like.split(':')[1], depth + 1)
      if (like || name in found || found['minecraft:geometry']?.some(one => one.description?.identifier === name)) return
    }
  }

  /** The first of these files that has it under `key`. */
  one(files, key, name) {
    for (const file of files) {
      const found = this.json(file)?.[key]?.[name]
      if (found) return found
    }
    return undefined
  }

  animation(name) {
    // (Two of these files are called a little differently.)
    const files = () => filesFor(name).map(file => `animations/${file}.animation${/^(wolf|turtle)$/.test(file) ? 's' : ''}.json`)
    return /^animation\.\w/.test(name) ? this.one(files(), 'animations', name) : undefined
  }

  controller(name) {
    const files = () => filesFor(name, 2).map(file => `render_controllers/${file}.render_controllers.json`)
    return /^controller\.render\.\w/.test(name ?? '') ? this.one(files(), 'render_controllers', name) : undefined
  }
}
