// The blocks of an add-on: how they look, stand, break and what they drop.
import { holds } from './molang.js'
import { missing, title } from './files.js'
import { coversGround, cross, elementsOf, sideAfter, tooLarge, turns } from './shapes.js'

const sides = ['up', 'down', 'north', 'south', 'east', 'west']

/** What a block is made of, by the sounds its pack gives it: `[material, the vanilla block that sounds so]`. */
const sounds = {
  stone: ['stone'],
  metal: ['metal'],
  iron: ['metal'],
  copper: ['metal', 'copper'],
  netherite: ['metal', 'netherite_block'],
  wood: ['wood'],
  bamboo_wood: ['wood', 'bamboo_wood'],
  cherry_wood: ['wood', 'cherry_wood'],
  nether_wood: ['wood', 'nether_wood'],
  ladder: ['wood', 'ladder'],
  scaffolding: ['wood', 'scaffolding'],
  grass: ['leaves', 'grass'],
  cherry_leaves: ['leaves', 'cherry_leaves'],
  azalea_leaves: ['leaves', 'azalea_leaves'],
  moss_block: ['leaves', 'moss'],
  gravel: ['dirt', 'gravel'],
  sand: ['dirt', 'sand'],
  mud: ['dirt', 'mud'],
  soul_sand: ['dirt', 'soul_sand'],
  soul_soil: ['dirt', 'soul_soil'],
  snow: ['dirt', 'snow'],
  powder_snow: ['dirt', 'powder_snow'],
  cloth: ['wool'],
  wool: ['wool'],
  slime: ['wool', 'slime_block'],
  honey_block: ['wool', 'honey_block'],
  coral: ['stone', 'coral_block'],
  glass: ['stone', 'glass'],
  amethyst_block: ['stone', 'amethyst_block'],
  amethyst_cluster: ['stone', 'amethyst_cluster'],
  bone_block: ['stone', 'bone_block'],
  basalt: ['stone', 'basalt'],
  deepslate: ['stone', 'deepslate'],
  deepslate_bricks: ['stone', 'deepslate_bricks'],
  nether_brick: ['stone', 'nether_bricks'],
  netherrack: ['stone', 'netherrack'],
  nether_gold_ore: ['stone', 'nether_gold_ore'],
  tuff: ['stone', 'tuff'],
  calcite: ['stone', 'calcite'],
  mud_bricks: ['stone', 'mud_bricks'],
  sculk: ['dirt', 'sculk'],
  anvil: ['metal', 'anvil'],
  chain: ['metal', 'chain'],
  lantern: ['metal', 'lantern'],
}

const component = (look, name) => look[`minecraft:${name}`]
const tagged = (look, tag) => look[`tag:${tag}`] !== undefined || look[`tag:minecraft:${tag}`] !== undefined || component(look, 'tags')?.tags?.some?.(one => one === tag || one === `minecraft:${tag}`)
const asList = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])

/** Everything that a state can be: `[true, false]`, or `{ values: { min, max } }`. */
function valuesOf(state) {
  if (Array.isArray(state)) return state
  const { min = 0, max = 0 } = state?.values ?? {}
  return Array.from({ length: max - min + 1 }, (_, i) => min + i)
}

export class Blocks {
  models = []
  made = new Map()
  /** How each block's states are here, by its id: for scripts (see api/ids.js). */
  states = new Map()

  /** `scripted`: states that nobody sees are kept as well. */
  constructor(addon, names, shapes, loot, scripted) {
    this.scripted = scripted
    this.addon = addon
    this.names = names
    this.shapes = shapes
    this.loot = loot
    this.textures = addon.merged('textures/terrain_texture.json', file => file.texture_data ?? {})
    this.drawn = addon.merged('blocks.json')
    const flipbook = 'textures/flipbook_textures.json'
    /** Which of the pictures move, by their short names. */
    this.flips = new Map()
    for (const { folder } of addon.resources) {
      const all = addon.known.has(folder + flipbook) ? addon.json(folder + flipbook) : []
      if (Array.isArray(all)) for (const one of all) if (one?.atlas_tile) this.flips.set(one.atlas_tile, one)
    }
  }

  /** How the picture in a file moves, by the file's path, once it was asked for. */
  flipping = new Map()

  /** A picture of a block that is drawn now. If it moves this is all of it, and `moves` says how. */
  picture(path, how, most) {
    const flip = this.flipping.get(path)
    const column = flip && this.addon.sized(path, 'column', most)
    const count = column ? column.height / column.width : 1
    if (count <= 1 || !Number.isInteger(count)) return this.addon.picture(path, how, most)
    // (There is one way to move for all pictures of a block.)
    this.moves ??= {
      ticks: Math.min(Math.max(Math.round(flip.ticks_per_frame ?? 1), 1), 1200),
      blend: flip.blend_frames ?? true,
      order: Array.isArray(flip.frames) ? flip.frames.filter(n => Number.isInteger(n) && n >= 0 && n < count).slice(0, 256) : [],
    }
    return column.png
  }

  /** The picture that Bedrock knows by a short name (`cool_table`): the path of its file. */
  file(short) {
    const of = this.textures[short]?.textures ?? this.addon.game.block(short)
    const first = Array.isArray(of) ? of[0] : of
    const path = typeof first === 'string' ? first : (first?.variations?.[0]?.path ?? first?.path)
    if (path) {
      const flip = this.flips.get(short) ?? (this.textures[short] ? undefined : this.addon.game.flip(short))
      if (flip) this.flipping.set(path, flip)
      return path
    }
    this.addon.note(`there is no block picture ${short}`)
    return undefined
  }

  /** The name of the picture for each side, by the block's `minecraft:material_instances` or, without any, the pack's blocks.json. */
  instances(id, look) {
    const given = component(look, 'material_instances')
    if (given) return given
    const { textures } = this.drawn[id] ?? {}
    if (typeof textures === 'string') return { '*': { texture: textures } }
    const all = {}
    for (const [side, texture] of Object.entries(textures ?? {})) all[side === 'side' ? '*' : side] = { texture }
    return all
  }

  /** One way the block can look, as Flint draws it: `{ textures: { up, down, ... }, model, through }`. */
  drawing(id, name, look) {
    const instances = this.instances(id, look)
    const instance = side => {
      let one = instances[side] ?? instances['*']
      for (let steps = 0; typeof one === 'string' && steps < 8; steps++) one = instances[one]
      return one
    }
    const pathOf = side => {
      const texture = instance(side)?.texture
      return texture === undefined ? undefined : this.file(texture)
    }
    const through = Object.keys(instances).some(side => !['opaque', undefined].includes(instance(side)?.render_method))
    const asked = component(look, 'geometry')
    const geometry = typeof asked === 'string' ? { identifier: asked } : (asked ?? {})
    const placed = component(look, 'transformation') ?? {}
    const moved = placed.scale || placed.translation
    const simple = !geometry.identifier || /^minecraft:geometry\.full_block/.test(geometry.identifier)

    if (simple && !moved) {
      const quarter = turns(placed.rotation ?? []).map(Math.round)
      const textures = {}
      for (const side of sides) textures[sideAfter(quarter, side)[0]] = pathOf(side)
      return { textures, any: pathOf('*') ?? textures.north, through }
    }

    const key = JSON.stringify([geometry, placed, instances])
    if (!this.made.has(key)) this.made.set(key, this.model(name, geometry, placed, pathOf))
    return { model: this.made.get(key), any: pathOf('*') ?? pathOf('north'), through, crossed: /geometry\.cross$/.test(geometry.identifier ?? '') }
  }

  /** A model for a geometry with these pictures: its name, or undefined with a note. */
  model(block, geometry, placed, pathOf) {
    const pictures = new Map()
    const picture = side => {
      const path = pathOf(side)
      if (!path) return undefined
      if (!pictures.has(path)) pictures.set(path, `t${pictures.size}`)
      return pictures.get(path)
    }
    let elements, uneven = 0
    if (/^minecraft:geometry\.cross$/.test(geometry.identifier)) elements = cross(picture('*') ?? picture('north'))
    else {
      const shape = this.shapes.get(geometry.identifier) ?? (/full_block/.test(geometry.identifier ?? 'full_block') ? cube : undefined)
      if (!shape) return void this.addon.note(`${block} is drawn as a plain cube: there is no ${geometry.identifier}`)
      ;({ elements, uneven } = elementsOf(shape, picture, placed, geometry.bone_visibility))
    }
    const large = elements.length ? (elements.length > 256 ? `it has ${elements.length} boxes, and 256 are the most` : tooLarge(elements)) : 'nothing of it can be seen'
    if (large) return void this.addon.note(`${block} is drawn as a plain cube: ${large}`)
    if (uneven) this.addon.note(`${block}: ${uneven} boxes of its model are turned round several lines at once, which Java cannot draw: they stand straighter`)
    const before = this.moves
    this.moves = undefined
    const textures = [...pictures].flatMap(([path, key]) => {
      const png = this.picture(path, 'square', 256)
      return png ? [[key, png]] : []
    })
    const { moves } = this
    this.moves = before
    if (textures.length < pictures.size) return undefined
    const name = `${block}${this.models.some(model => model.name === block) ? `_${this.models.length}` : ''}`
    this.models.push({ name, model: JSON.stringify({ elements }), textures, moves })
    this.reach ??= new Map()
    this.reach.set(name, elements)
    return name
  }

  /** The pictures of a drawing as a block of Flint's has them. */
  pictures({ textures, any, model }) {
    const png = path => (path ? this.picture(path, 'first', 512) : undefined)
    if (!textures) return { texture: png(any), model }
    const texture = png(any)
    const other = path => (path && path !== any ? png(path) : undefined)
    return { texture, top: other(textures.up), bottom: other(textures.down), front: other(textures.north), back: other(textures.south), left: other(textures.east), right: other(textures.west) }
  }

  /** A block, as `content.blocks` takes it. `item`: the item of the same name, if the add-on has one. */
  block({ description, components = {}, permutations = [] }, item) {
    const { identifier: id, states = description.properties ?? {}, traits = {} } = description
    const name = this.names.nameOf(id)
    const look = given => {
      const ask = (what, [state]) => (/^(block_state|block_property)$/.test(what) ? given[state] : undefined)
      const all = { ...components }
      for (const { condition, components: more } of permutations) {
        if (this.addon.try(`a condition of ${id}`, () => holds(condition, ask))) Object.assign(all, more)
      }
      return all
    }

    // How it is placed, and what its states are when somebody who looks south puts it on the ground.
    const direction = traits['minecraft:placement_direction'] ?? {}
    const position = traits['minecraft:placement_position'] ?? {}
    const has = (trait, state) => trait.enabled_states?.some(one => one.replace('minecraft:', '') === state)
    const first = Object.fromEntries(Object.entries(states).map(([state, values]) => [state, valuesOf(values)[0]]))
    const compass = ['south', 'west', 'north', 'east']
    const front = compass[(((direction.y_rotation_offset ?? 0) / 90) % 4 + 4) % 4]
    const differs = (state, values) => new Set(values.map(value => JSON.stringify(look({ ...first, [state]: value })))).size > 1
    let turnsBy = 'fixed'
    if (has(direction, 'cardinal_direction')) {
      first['minecraft:cardinal_direction'] = front
      if (differs('minecraft:cardinal_direction', compass)) turnsBy = 'horizontal'
    }
    if (has(direction, 'facing_direction')) {
      first['minecraft:facing_direction'] = front
      if (differs('minecraft:facing_direction', sides)) turnsBy = 'facing'
    }
    if (has(position, 'block_face')) {
      first['minecraft:block_face'] = 'up'
      if (turnsBy === 'fixed' && differs('minecraft:block_face', sides)) {
        // (As a log lies.)
        const like = (a, b) => ['geometry', 'material_instances'].every(part => JSON.stringify(component(look({ ...first, 'minecraft:block_face': a }), part)) === JSON.stringify(component(look({ ...first, 'minecraft:block_face': b }), part)))
        if (like('up', 'down') && like('north', 'south') && like('west', 'east')) turnsBy = 'axis'
      }
    }
    if (has(position, 'vertical_half')) first['minecraft:vertical_half'] = 'bottom'

    const plain = look(first)
    const drawing = this.drawing(id, name, plain)
    const { shape, plant } = this.shapeOf(plain, drawing, turnsBy, has(position, 'vertical_half'))
    this.moves = undefined
    const made = this.pictures(drawing)
    made.texture ??= missing()

    // What it is to dig.
    const sound = this.drawn[id]?.sound
    const [material, likeSound] = this.materialOf(plain, sound)
    const mined = component(plain, 'destructible_by_mining')
    const blown = component(plain, 'destructible_by_explosion')
    const emission = component(plain, 'light_emission') ?? (component(plain, 'block_light_emission') ?? 0) * 15
    const seconds = typeof mined === 'object' ? (mined.seconds_to_destroy ?? 0) : mined === false ? -1 : 0
    const turnsNow = shape === 'halves' || plant ? 'fixed' : turnsBy
    const { properties, kept } = this.properties(id, name, states, first, look, drawing, shape === 'halves')
    const traitsNow = ['cardinal_direction', 'facing_direction'].filter(state => has(direction, state)).concat(['block_face', 'vertical_half'].filter(state => has(position, state)))
    this.states.set(id.toLowerCase(), { turnsBy: turnsNow, offset: (direction.y_rotation_offset ?? 0) / 90, shape, properties: kept, traits: traitsNow })
    const block = {
      name,
      displayName: this.addon.named([component(plain, 'display_name'), `tile.${id}.name`], `block.${name}`, title(name)),
      ...made,
      material,
      // (A hand takes one and a half seconds for each of these.)
      hardness: component(plain, 'destroy_time') ?? (seconds > 0 ? seconds / 1.5 : seconds),
      blastResistance: blown === false ? 3600000 : (blown?.explosion_resistance ?? component(plain, 'explosion_resistance') ?? 0),
      light: Math.min(15, Math.round(emission)),
      needs: ['diamond', 'iron', 'stone'].find(level => tagged(plain, `${level}_tier_destructible`)) ?? 'hand',
      drops: this.dropsOf(id, plain),
      turns: turnsNow,
      fireproof: ['wood', 'wool', 'leaves'].includes(material) && !component(plain, 'flammable'),
      look: drawing.through ? 'see-through' : 'solid',
      shape,
      plant,
      waterlogs: Boolean(component(plain, 'liquid_detection')?.detection_rules?.some(rule => rule.can_contain_liquid)) && shape !== 'halves' && !plant && Boolean(drawing.model || drawing.through),
      properties,
      sounds: likeSound && this.soundsOf(likeSound),
      moves: this.moves,
    }
    if (item) {
      block.itemTexture = item.texture
      block.displayName = item.displayName ?? block.displayName
    }
    if (component(plain, 'friction') !== undefined) this.addon.note(`${id} is no more slippery than others`)
    return block
  }

  /** What one walks against. */
  shapeOf(look, { model, crossed }, turnsBy, halves) {
    const box = component(look, 'collision_box')
    const full = [[-8, 0, -8], [16, 16, 16]]
    const [origin, size] = box === undefined || box === true ? full : box === false ? [[0, 0, 0], [0, 0, 0]] : [box.origin ?? full[0], box.size ?? full[1]]
    const [w, h, d] = size
    if (halves && !model && h <= 9 && h > 0) return { shape: 'halves' }
    if (w * h * d === 0) {
      const elements = model ? this.reach.get(model) : []
      const [back, high] = [Math.min(...elements.map(e => e.from[2])), Math.max(...elements.map(e => e.to[1]))]
      if (model && turnsBy === 'horizontal' && back >= 8) return { shape: 'panel' }
      if (model && high <= 3) return { shape: 'thin' }
      if (turnsBy === 'fixed' && (crossed || model)) return { shape: 'cube', plant: { growsOn: this.standsOn(look), replaceable: component(look, 'replaceable') !== undefined } }
      return { shape: model ? 'rod' : 'cube' }
    }
    if (!model) return { shape: 'cube' }
    const top = origin[1] + h
    if (top <= 3 && w >= 10 && d >= 10) return { shape: 'thin' }
    // (Java players would look under the ground beside a slab that does not cover all of it.)
    if (top <= 10 && w >= 8 && d >= 8 && coversGround(this.reach.get(model))) return { shape: 'slab' }
    if (w <= 6 && d <= 6) return { shape: 'rod' }
    return { shape: 'cube' }
  }

  /** The blocks a plant of an add-on can stand on. */
  standsOn(look) {
    const all = (component(look, 'placement_filter')?.conditions ?? []).filter(rule => !rule.allowed_faces || rule.allowed_faces.some(face => /up|all/.test(face))).flatMap(rule => rule.block_filter ?? [])
    const found = all.flatMap(one => {
      const block = this.names.item(typeof one === 'string' ? one : one.name)
      if (block) return [block]
      const tags = [...(one.tags ?? '').matchAll(/'([^']+)'/g)].map(([, tag]) => tag)
      return tags.flatMap(tag => ({ dirt: ['#minecraft:dirt'], grass: ['minecraft:grass_block'], sand: ['#minecraft:sand'], stone: ['#minecraft:base_stone_overworld'], wood: ['#minecraft:logs'] })[tag] ?? [])
    })
    return found.length ? [...new Set(found)] : ['#minecraft:supports_vegetation', '#minecraft:sand', '#minecraft:base_stone_overworld', '#minecraft:planks']
  }

  materialOf(look, sound) {
    const byTool = Object.entries({ stone: 'is_pickaxe_item_destructible', wood: 'is_axe_item_destructible', dirt: 'is_shovel_item_destructible', leaves: 'is_hoe_item_destructible' }).find(([, tag]) => tagged(look, tag))?.[0]
    const byTag = ['metal', 'stone', 'wood', 'dirt'].find(tag => tagged(look, tag)) ?? (['sand', 'gravel', 'grass', 'snow'].some(tag => tagged(look, tag)) ? 'dirt' : undefined)
    const [bySound, like] = sounds[sound] ?? []
    const material = byTool === 'stone' && (bySound === 'metal' || byTag === 'metal') ? 'metal' : (byTool ?? byTag ?? bySound ?? 'stone')
    const usual = { stone: 'stone', metal: 'metal', wood: 'wood', dirt: 'gravel', wool: 'wool', leaves: 'grass' }
    return [material, like ?? (bySound && bySound !== material ? usual[bySound] : undefined)]
  }

  soundsOf(like) {
    const one = what => `minecraft:block.${like}.${what}`
    return { breaks: one('break'), places: one('place'), hits: one('hit'), steps: one('step'), falls: one('fall') }
  }

  dropsOf(id, look) {
    const table = component(look, 'loot')
    if (typeof table !== 'string') return 'itself'
    const drops = this.addon.try(`what ${id} drops`, () => this.loot.drops(table))
    return drops ? (drops.length ? { several: drops.slice(0, 16) } : 'nothing') : 'itself'
  }

  /**
   * The states that make it look different, as the properties of a block of Flint's, and for scripts all that it has. `kept`:
   * how each is here. (One that is not here stays what it is at first.)
   */
  properties(id, name, states, first, look, plain, none) {
    const [properties, kept] = [[], []]
    let ways = 1
    const all = Object.entries(states).map(([state, given]) => {
      const values = valuesOf(given)
      const same = JSON.stringify([component(look(first), 'light_emission'), plain])
      const looks = values.map(value => {
        const now = look({ ...first, [state]: value })
        const light = component(now, 'light_emission')
        const drawing = this.drawing(id, name, now)
        return { value, light, drawing, same: JSON.stringify([light, drawing]) === same }
      })
      return { state, values, looks, seen: !looks.every(one => one.same) }
    })
    // (Those that are seen come first, as there cannot be as many here.)
    for (const { state, values, looks, seen } of all.sort((a, b) => b.seen - a.seen)) {
      const named = this.names.nameOf(state)
      const property = ['facing', 'axis', 'waterlogged'].includes(named) ? `own_${named}` : named
      const names = values.map(value => String(value).toLowerCase().replace(/[^a-z0-9_]/g, '_'))
      const about = { state, property, values, names }
      if (none || !(seen || this.scripted)) {
        kept.push({ ...about, kept: true })
        continue
      }
      if (values.length > 16 || properties.length === 6 || ways * values.length > 64) {
        this.addon.note(`${id} has more ways to be than a block can have: ${state} is always ${values[0]}`)
        kept.push({ ...about, kept: true })
        continue
      }
      ways *= values.length
      kept.push(about)
      properties.push({
        name: property,
        values: looks.map(({ light, drawing, same }, i) => ({
          name: names[i],
          ...(!same && this.pictures(drawing)),
          light: same ? undefined : Math.round(light ?? 0),
        })),
      })
    }
    return { properties, kept }
  }
}

const face = { uv: [0, 0], uv_size: [16, 16] }
const cube = { description: { texture_width: 16, texture_height: 16 }, bones: [{ name: 'block', cubes: [{ origin: [-8, 0, -8], size: [16, 16, 16], uv: Object.fromEntries(sides.map(side => [side, face])) }] }] }
