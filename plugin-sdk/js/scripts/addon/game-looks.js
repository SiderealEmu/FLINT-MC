// What the resource packs of an add-on (or one that comes alone, a texture pack) change of the game's own: other pictures for
// its blocks, items, mobs and screens, other shapes, sounds, texts, letters. Bedrock players get the files as they are, those that
// are the game's by their names. What Java's game can show too it gets under its own names.
import * as host from 'flint:script/source'
import { utf8 as bytes } from '../../sdk/text.js'
import { textsIn } from './files.js'

const list = value => (value === undefined || value === null ? [] : Array.isArray(value) ? value : [value])
/** The same whatever stands first in it. */
const sorted = value => (Array.isArray(value) ? value.map(sorted) : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(key => [key, sorted(value[key])])) : value)
const same = (a, b) => JSON.stringify(sorted(a)) === JSON.stringify(sorted(b))
const plain = name => name.replace(/^minecraft:/, '')
const short = path => path.replace(/^textures\//, '').replace(/\.(png|tga)$/i, '')
const counted = (n, one, more = `${one}s`) => `${n} ${n === 1 ? one : more}`

/** Folders whose pictures are the game's whatever they are called: its screens and pages name others by themselves. */
const free = /^textures\/(ui|gui|environment|particle|map|misc|colormap|models|trims|painting|flame_atlas|persona_thumbnails)\//
/** Files that the game takes as they are, and Java has nothing like them. */
const taken = /^((ui|fogs|lighting|color_grading|atmospherics|shadows|water|pbr|local_lighting|cubemaps)\/.*\.json|splashes\.json|loading_messages\.json|font\/.*\.(png|json))$/
/** What its lists say of a block, side by side. */
const sides = ['up', 'down', 'north', 'south', 'east', 'west', 'side']

/** The pictures that an entry of the atlas names, one for each kind of the thing: `"textures/a"`, `[{ "path": .. }]`... */
export const pathsOf = textures =>
  list(textures).map(one => {
    const first = one?.variations ? one.variations[0] : one
    return typeof first === 'string' ? first : first?.path
  })

/** The entry of the atlas that a block has on a side, by what `blocks.json` says of it. */
export const onSide = (textures, side) =>
  typeof textures === 'string' ? textures : (textures?.[side] ?? (side === 'up' || side === 'down' ? undefined : textures?.side))

/** The names of shapes, movements and the like that a JSON file of a resource pack makes. */
export function madeIn(file) {
  const named = ['animations', 'animation_controllers', 'render_controllers'].flatMap(key => Object.keys(file[key] ?? {}))
  const shapes = [...list(file['minecraft:geometry']).map(one => one?.description?.identifier), ...Object.keys(file).filter(key => key.startsWith('geometry.')).map(key => key.split(':')[0])]
  const particle = file.particle_effect?.description?.identifier
  return [...named, ...shapes, ...(particle ? [particle] : [])].filter(name => typeof name === 'string')
}

/**
 * Java's names for lines of Bedrock's texts, a list for each. Both games say the same in English for nearly everything they both have:
 * `english(key)` is what Bedrock's says.
 */
export function javaKeys(keys, english) {
  const found = host.javaKeys(keys.map(key => english(key) ?? ''))
  return keys.map((key, i) => {
    const kind = /^(tile|item|entity)\./.exec(key)?.[1]
    const [, name] = /^(?:tile|item|entity)\.(?:minecraft:)?(\w+)\.name$/.exec(key) ?? []
    // (What is said of a thing is no name of another kind of thing: there is an "Orange" among the colours.)
    const right = found[i].filter(one => (kind === 'entity' ? /^entity\.minecraft\.\w+$/ : kind ? /^(block|item)\.minecraft\.\w+$/ : /^(?!(block|item|entity)\.minecraft\.)/).test(one))
    if (right.length || !name) return right
    if (kind === 'entity') return [`entity.minecraft.${name}`]
    const java = host.javaItem(name, 0)
    return java ? ['block', 'item'].map(one => `${one}.minecraft.${plain(java)}`) : []
  })
}
/** A text with places to fill in as Java's game reads it. */
const javaText = text => text.replace(/%(\d+\$)?[df]/g, (_, at = '') => `%${at}s`)

export class GameLooks {
  files = new Map()
  /** Whose picture (`blocks/stone`) is another file now. */
  swapped = new Map()
  counts = { pictures: 0, sounds: 0 }

  constructor(addon) {
    this.addon = addon
    this.game = addon.game
  }

  /** Those that were made here. (The others are in the packs already.) */
  get packFiles() {
    return [...this.files.values()].filter(file => file.contents)
  }

  /** A file for players of an edition, or the one of the add-on's that is `from`. The first one of a path counts. */
  put(edition, path, contents, from) {
    const key = `${edition} ${path}`
    if (this.files.has(key)) return
    if (from && !this.addon.try(from, () => (host.packFile(edition === 'bedrock', path, from), true))) return
    this.files.set(key, { edition, path, contents })
  }

  json(path, value) {
    this.put('bedrock', path, bytes(JSON.stringify(value)))
  }

  /** The file of the packs that is called so, as it is. */
  keep(path, as = path) {
    const pack = this.addon.resources.find(({ folder }) => this.addon.known.has(folder + path))
    if (!pack || this.files.has(`bedrock ${as}`)) return
    if (as.length > 80) return this.addon.note(`${path} is left out: consoles take paths of at most 80 letters`)
    if (!/^[\w./-]+$/.test(as)) return this.addon.note(`${path} is left out: its name has more than letters, digits and _ - . in it`)
    if (!path.endsWith('.json')) return this.put('bedrock', as, undefined, pack.folder + path)
    const found = this.addon.json(pack.folder + path)
    if (found === undefined) return
    this.json(as, found)
    this.named(JSON.stringify(found))
  }

  /** The pictures of the packs that a text names. */
  named(text) {
    for (const [, path] of text.matchAll(/"(textures\/[^"\\]+)"/g)) this.picture(path)
  }

  /** The file of a picture, with what says how light falls on it. */
  picture(path) {
    const file = this.addon.fileOf(path, ['.png', '.tga', '.jpg', '.jpeg'])
    if (!file) return undefined
    const folder = this.addon.resources.find(pack => file.startsWith(pack.folder))?.folder ?? ''
    const own = file.slice(folder.length)
    this.keep(own)
    const set = `${own.replace(/\.\w+$/, '')}.texture_set.json`
    if (this.addon.known.has(folder + set) && !this.files.has(`bedrock ${set}`)) {
      this.keep(set)
      const about = this.addon.json(folder + set)?.['minecraft:texture_set'] ?? {}
      for (const one of Object.values(about)) if (typeof one === 'string' && !one.startsWith('#')) this.picture(`${own.slice(0, own.lastIndexOf('/'))}/${one}`)
    }
    return file
  }

  /** Java players see this picture of the packs in place of the one the game calls `name` (`textures/blocks/stone`). */
  swap(name, path, tile, index = 0) {
    const [from, to] = [short(name ?? ''), this.addon.fileOf(path ?? '', ['.png', '.tga'])]
    if (!from || !to || this.swapped.has(from)) return
    this.swapped.set(from, to)
    this.addon.try(to, () => {
      const flip = [
        one => short(one.flipbook_texture ?? '') === short(path),
        one => one.atlas_tile === tile && (one.atlas_index ?? 0) === index,
        one => short(one.flipbook_texture ?? '') === from,
      ].reduce((found, is) => found ?? this.flips.find(one => one && is(one)), undefined)
      const order = Array.isArray(flip?.frames) ? flip.frames.map(Number).filter(n => n >= 0 && n < 65536) : flip ? [] : [0]
      const made = host.javaPictures(from, to, Math.max(1, Math.min(65535, Math.round(flip?.ticks_per_frame ?? 1))), flip?.blend_frames !== false && !!flip, Uint16Array.from(order))
      for (const path of made) this.files.set(`java ${path}`, { edition: 'java', path })
      if (made.length) this.counts.pictures++
    })
  }

  /** Reads the packs. `used(name)`: something of the add-on's own has a shape or a movement of that name. */
  read(used) {
    const { addon, game } = this
    if (!addon.resources.length) return this
    const paths = [...new Set(addon.resources.flatMap(pack => pack.files))]
    const moving = addon.resources.map(pack => pack.folder + 'textures/flipbook_textures.json').filter(path => addon.known.has(path)).flatMap(path => list(addon.json(path)))
    const theirs = game.json('textures/flipbook_textures.json')
    this.flips = [...moving, ...(Array.isArray(theirs) ? theirs : [])]

    this.blocks(moving)
    this.items()
    this.creatures(paths, used)
    for (const path of paths) {
      if (taken.test(path) && !path.endsWith('_ui_defs.json')) this.keep(path)
      else if (/^textures\/.*\.(png|tga|jpe?g)$/i.test(path)) this.overName(path)
      // (How far a picture of the screens may be stretched.)
      else if (/^textures\/(ui|gui)\/.*\.json$/.test(path)) this.keep(path)
    }
    this.lists()
    this.texts()
    this.sounds(paths)
    if (paths.some(path => path.startsWith('subpacks/'))) addon.note('its settings (subpacks) are not taken: it looks as it does without them')
    return this
  }

  /** A picture that has the name of one of the game's own. */
  overName(path) {
    const name = short(path)
    if (free.test(path)) this.keep(path)
    else if (host.bedrockHasPicture(name)) this.picture(path)
    else return
    this.swap(name, path)
  }

  blocks(moving) {
    const { addon, game } = this
    const own = addon.merged('textures/terrain_texture.json', file => file.texture_data ?? {})
    const theirs = game.json('textures/terrain_texture.json')?.texture_data ?? {}
    const data = {}
    const add = (tile, entry) => {
      data[tile] = entry
      this.named(JSON.stringify(entry))
      for (const path of pathsOf(entry.textures)) if (path) this.picture(path)
    }
    for (const [tile, entry] of Object.entries(own)) {
      if (!(tile in theirs) || !entry?.textures || same(entry.textures, theirs[tile].textures)) continue
      add(tile, entry)
      const [was, now] = [pathsOf(theirs[tile].textures), pathsOf(entry.textures)]
      now.forEach((path, i) => this.swap(was[i], path, tile, i))
    }

    const said = addon.merged('blocks.json')
    const usual = Object.keys(said).some(name => !/^\w+:/.test(name) || name.startsWith('minecraft:')) ? (game.json('blocks.json') ?? {}) : {}
    const changed = {}
    const tilesOf = ({ textures, carried_textures: carried } = {}) => [textures, carried].flatMap(one => (typeof one === 'string' ? [one] : Object.values(one ?? {})))
    let uses
    for (const [id, about] of Object.entries(said)) {
      const name = plain(id)
      const was = usual[name] ?? usual[id]
      if (!was || typeof about !== 'object' || same(about, was)) continue
      changed[name] = about
      for (const tile of tilesOf(about)) if (own[tile] && !(tile in data) && !(tile in theirs)) add(tile, own[tile])
      // (Java has a picture for each side of its own blocks: where two of the game's blocks have the same one, both would change.)
      uses ??= Object.values(usual).reduce((all, one) => {
        for (const tile of new Set(tilesOf(one))) all.set(tile, (all.get(tile) ?? 0) + 1)
        return all
      }, new Map())
      for (const side of sides) {
        const [from, to] = [onSide(was.textures, side), onSide(about.textures, side)]
        if (typeof from !== 'string' || typeof to !== 'string' || from === to) continue
        // (One of several, by the kind of the block: nothing says which.)
        const [before, after] = [theirs[from], own[to] ?? theirs[to]].map(one => new Set(pathsOf(one?.textures))).map(all => (all.size === 1 ? [...all][0] : undefined))
        if (before === after && before) continue
        if (uses.get(from) > 1 || !before || !after) addon.note(`Java players see ${name} as it was: others of the game's blocks have its pictures too`)
        else this.swap(before, after, to)
      }
    }
    if (Object.keys(data).length) this.json('textures/terrain_texture.json', { resource_pack_name: 'vanilla', texture_name: 'atlas.terrain', texture_data: data })
    if (Object.keys(changed).length) this.json('blocks.json', { format_version: '1.1.0', ...changed })
    // What is said of how the game's own pictures move.
    const books = moving.filter(one => one?.atlas_tile in theirs || one?.atlas_tile in data)
    for (const one of books) this.picture(one.flipbook_texture ?? '')
    if (books.length) this.json('textures/flipbook_textures.json', books)
  }

  items() {
    const own = this.addon.merged('textures/item_texture.json', file => file.texture_data ?? {})
    if (!Object.keys(own).length) return
    const theirs = this.game.json('textures/item_texture.json')?.texture_data ?? {}
    const data = {}
    for (const [name, entry] of Object.entries(own)) {
      if (!(name in theirs) || !entry?.textures || same(entry.textures, theirs[name].textures)) continue
      data[name] = entry
      const [was, now] = [pathsOf(theirs[name].textures), pathsOf(entry.textures)]
      now.forEach((path, i) => {
        if (path) this.picture(path)
        this.swap(was[i], path)
      })
    }
    if (Object.keys(data).length) this.json('textures/item_texture.json', { resource_pack_name: 'vanilla', texture_name: 'atlas.items', texture_data: data })
  }

  /** Mobs of the game's that look otherwise, things that are worn or held, and the shapes and movements they have. */
  creatures(paths, used) {
    const { addon, game } = this
    const makes = new Map()
    const folders = /^(models|animations|animation_controllers|render_controllers|particles)\/.*\.json$/
    for (const path of paths.filter(path => folders.test(path))) {
      const pack = addon.resources.find(({ folder }) => addon.known.has(folder + path))
      const file = pack && addon.json(pack.folder + path)
      if (file && typeof file === 'object') makes.set(path, madeIn(file))
    }
    const lower = path => path.toLowerCase().replace(/[^a-z0-9_./-]/g, '_')
    const needed = new Set()
    const need = text => {
      for (const [path, names] of makes) {
        if (needed.has(path) || !names.some(name => text.includes(`"${name}"`))) continue
        needed.add(path)
        this.keep(path, lower(path))
        const kept = this.addon.json(addon.resources.find(({ folder }) => addon.known.has(folder + path)).folder + path)
        need(JSON.stringify(kept))
      }
    }
    for (const [path, file] of [...addon.all(addon.resources, 'entity'), ...addon.all(addon.resources, 'attachables')]) {
      const about = (file['minecraft:client_entity'] ?? file['minecraft:attachable'])?.description
      if (!/^minecraft:\w+$/.test(about?.identifier ?? '')) continue
      const name = plain(about.identifier)
      const [folder, ending, key] = file['minecraft:attachable'] ? ['attachables', '.json', 'minecraft:attachable'] : ['entity', '.entity.json', 'minecraft:client_entity']
      const was = (game.json(path) ?? game.json(`${folder}/${name}${ending}`))?.[key]?.description
      if (was && same(was, about)) continue
      this.keep(path, lower(path))
      need(JSON.stringify(file))
      if (!was) continue
      const shape = about.geometry && !same(about.geometry, was.geometry)
      if (shape) addon.note(`Java players see ${name} in the game's own shape, with the game's own picture`)
      else for (const [kind, texture] of Object.entries(about.textures ?? {})) if (typeof was.textures?.[kind] === 'string' && was.textures[kind] !== texture) this.swap(was.textures[kind], texture)
    }
    // (Those that nothing of the add-on's own has are other ones for the game's: a `geometry.pig`.)
    for (const [path, names] of makes) {
      const games = path.startsWith('particles/') ? names.some(name => name.startsWith('minecraft:')) : names.length && !names.some(used)
      if (games && !needed.has(path)) this.keep(path, lower(path))
    }
  }

  /** Lists that all packs have something in. */
  lists() {
    const { addon } = this
    const defs = addon.resources.flatMap(({ folder }) => (addon.known.has(`${folder}ui/_ui_defs.json`) ? list(addon.json(`${folder}ui/_ui_defs.json`)?.ui_defs) : []))
    if (defs.length) this.json('ui/_ui_defs.json', { ui_defs: [...new Set(defs)] })
    const biomes = addon.merged('biomes_client.json', file => file.biomes ?? {})
    const known = Object.fromEntries(Object.entries(biomes).filter(([name]) => !/^\w+:/.test(name) || name.startsWith('minecraft:')))
    if (Object.keys(known).length) this.json('biomes_client.json', { biomes: known })
    for (const pack of addon.resources) {
      for (const path of pack.below('biomes', '.client_biome.json')) {
        const id = addon.json(pack.folder + path)?.['minecraft:client_biome']?.description?.identifier
        if (!/^(minecraft:)?\w+$/.test(id ?? '')) continue
        this.keep(path, path.toLowerCase())
        addon.note(`Java players see the colours of ${plain(id)} as they were`)
      }
    }
    // Pages of letters: signs that texts show in between (`\uE100`).
    for (const pack of addon.resources) {
      for (const path of pack.below('font', '.png')) {
        const page = /^font\/(glyph_[0-9A-F]{2})\.png$/i.exec(path)?.[1]
        if (page) addon.try(path, () => host.javaPictures(`font/${page.toLowerCase()}`, pack.folder + path, 1, false, new Uint16Array()))
      }
    }
  }

  /** What its texts call the game's own things. */
  texts() {
    let usual
    const english = key => {
      usual ??= textsIn(this.game.text('texts/en_US.lang') ?? '')
      return usual.get(key)
    }
    for (const [language, texts] of this.addon.texts) {
      const own = [...texts].filter(([key]) => !/^(pack\.(name|description)$|(item|tile|entity|action)\.(?!minecraft:)\w+:)/.test(key))
      if (!own.length || !/^[a-z]{2}_[A-Z]{2}$/.test(language)) continue
      this.put('bedrock', `texts/${language}.lang`, bytes(own.map(([key, text]) => `${key}=${text}\n`).join('')))
      const names = javaKeys(own.map(([key]) => key), english)
      const java = Object.fromEntries(own.flatMap(([, text], i) => names[i].map(name => [name, javaText(text)])))
      if (Object.keys(java).length) this.put('java', `minecraft/lang/${language.toLowerCase()}.json`, bytes(JSON.stringify(java)))
    }
  }

  sounds(paths) {
    const { addon, game } = this
    // Its files, by the names that lists have for them.
    const files = new Map(paths.flatMap(path => (/^sounds\/.*\.(ogg|fsb|wav|mp3)$/i.test(path) ? [[path.replace(/\.\w+$/, ''), path]] : [])))
    const own = addon.merged('sounds/sound_definitions.json', file => file.sound_definitions ?? file)
    const when = addon.merged('sounds.json')
    if (!files.size && !Object.keys(own).length && !Object.keys(when).length) return
    const found = game.json('sounds/sound_definitions.json')
    const theirs = found?.sound_definitions ?? found ?? {}
    const nameOf = one => (typeof one === 'string' ? one : one?.name)
    const kept = {}
    /** Bedrock gets this one, with its files. */
    const keep = sound => {
      if (!own[sound] || sound in kept) return
      kept[sound] = own[sound]
      for (const one of list(own[sound].sounds)) if (files.has(nameOf(one))) this.keep(files.get(nameOf(one)))
    }
    for (const [sound, about] of Object.entries(theirs)) {
      if (own[sound] && !same(own[sound], about)) {
        keep(sound)
        this.hear(sound, own[sound], files, about.subtitle)
      } else if (list(about.sounds).some(one => files.has(nameOf(one)))) {
        for (const one of about.sounds) if (files.has(nameOf(one))) this.keep(files.get(nameOf(one)))
        this.hear(sound, about, files, about.subtitle)
      }
    }
    // What the game plays when: another of its sounds, or one of the add-on's.
    if (Object.keys(when).length) {
      const usual = game.json('sounds.json') ?? {}
      const soundOf = one => (typeof one === 'string' ? one : typeof one?.sound === 'string' ? one.sound : undefined)
      let changed = false
      const walk = (mine, was) => {
        for (const [key, one] of Object.entries(mine)) {
          const before = was?.[key]
          const [now, then] = [soundOf(one), soundOf(before)]
          if (now !== undefined && then !== undefined) {
            if (now === then) continue
            changed = true
            keep(now)
            if (then) this.hear(then, own[now] ?? { sounds: theirs[now] ? [{ event: host.javaSound(now) }] : [] }, files, theirs[then]?.subtitle)
          } else if (one && before && typeof one === 'object' && !Array.isArray(one)) walk(one, before)
        }
      }
      walk(when, usual)
      if (changed) this.json('sounds.json', when)
    }
    if (Object.keys(kept).length) this.json('sounds/sound_definitions.json', { format_version: '1.20.20', sound_definitions: kept })
    if (Object.keys(this.java).length) this.put('java', 'minecraft/sounds.json', bytes(JSON.stringify(this.java)))
  }

  java = {}

  /** Java players hear this in place of what the game plays for one of Bedrock's sounds (`mob.pig.say`). */
  hear(sound, { sounds }, files, subtitle) {
    const { addon } = this
    const event = plain(host.javaSound(sound) ?? '')
    if (!event || event in this.java) return
    let all = true
    const made = list(sounds).flatMap(one => {
      const about = typeof one === 'string' ? { name: one } : one
      if (about.event) return [{ name: about.event, type: 'event' }]
      const file = files.get(about.name)
      if (!/\.ogg$/i.test(file ?? '')) {
        all = false
        return []
      }
      const name = `${addon.id}/${about.name.replace(/^sounds\//, '').toLowerCase().replace(/[^a-z0-9_./-]/g, '_')}`
      const pack = addon.resources.find(({ folder }) => addon.known.has(folder + file))
      const path = `minecraft/sounds/${name}.ogg`
      this.put('java', path, undefined, pack.folder + file)
      const number = (key, most) => (typeof about[key] === 'number' && about[key] > 0 ? { [key]: Math.min(about[key], most) } : {})
      return [{ name: `minecraft:${name}`, ...number('volume', 1), ...number('pitch', 2), ...(about.weight > 1 && { weight: Math.round(about.weight) }), ...(about.stream && { stream: true }) }]
    })
    if (!made.length) return
    // (Those that are the game's own as before are called otherwise there, and stay beside the new ones.)
    this.java[event] = { ...(all && { replace: true }), sounds: made, ...(all && typeof subtitle === 'string' && { subtitle }) }
    this.counts.sounds++
  }

  /** What to say of it as the server starts. */
  get found() {
    const files = [...this.files.values()].filter(file => file.edition === 'bedrock').length
    const java = [counted(this.counts.pictures, 'picture'), ...(this.counts.sounds ? [counted(this.counts.sounds, 'sound')] : [])].join(' and ')
    return files ? [`${counted(files, 'file')} for how the game's own things look and sound (${java} on Java too)`] : []
  }
}
