// Structures that are put together out of many pieces, as villages are: the add-on's files in `worldgen/`. What Bedrock has there came
// from Java's game, so here they become the files of a data pack, with the names that Flint has. One wrong file of a data pack keeps
// the server from starting: whatever is not right is left out here.
import * as host from 'flint:script/source'
import { ownBlock, parts } from './api/ids.js'
import { biomesOf } from './biomes.js'

// What each kind of file is by its first key, and its folder in a data pack.
const folders = { 'minecraft:jigsaw': 'structure', 'minecraft:structure_set': 'structure_set', 'minecraft:template_pool': 'template_pool', 'minecraft:processor_list': 'processor_list' }
const steps = ['raw_generation', 'lakes', 'local_modifications', 'underground_structures', 'surface_structures', 'strongholds', 'underground_ores', 'underground_decoration', 'fluid_springs', 'vegetal_decoration', 'top_layer_modification']
const heightmaps = { world_surface: 'WORLD_SURFACE_WG', ocean_floor: 'OCEAN_FLOOR_WG', sea_floor: 'OCEAN_FLOOR_WG' }
const nowhere = 'minecraft:empty'

const full = id => (String(id).includes(':') ? String(id) : `minecraft:${id}`).toLowerCase()
const plain = value => String(value ?? '').replace(/^minecraft:/, '')
const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])
/** A whole number between two others; `usual` if there is none. */
const whole = (value, low, high, usual) => (Number.isFinite(value) ? Math.min(high, Math.max(low, Math.round(value))) : usual)
const missing = what => {
  throw new Error(what)
}

/** What the add-on calls its structures, their sets, pools and processors: `[path, body]` by their ids. */
export class Jigsaws {
  all = Object.fromEntries(Object.values(folders).map(folder => [folder, new Map()]))
  /** Those that are made: what Flint calls them, `undefined` for one that is left out. */
  made = new Map()
  files = []
  names_ = new Map()

  constructor(addon, names) {
    Object.assign(this, { addon, names })
    for (const [path, file] of addon.all(addon.behaviours, 'worldgen')) {
      const kind = Object.keys(folders).find(key => file[key]?.description?.identifier)
      if (kind) this.all[folders[kind]].set(full(file[kind].description.identifier), [path, file[kind]])
      else addon.note(`${path} is left out: it is no structure, structure_set, template_pool or processor_list`)
    }
    // (Jigsaw blocks name pools, and structures are read before the pools are.)
    for (const [folder, all] of Object.entries(this.all)) {
      const taken = new Set()
      for (const id of all.keys()) {
        let name = names.nameOf(id)
        while (taken.has(name)) name += '_'
        taken.add(name)
        this.names_.set(`${folder} ${id}`, `${names.id}:${name}`)
      }
    }
  }

  /** What Flint calls one of the add-on's by its id; undefined: it has none of that name. */
  own(folder, id) {
    return this.names_.get(`${folder} ${full(id)}`)
  }

  /** The same for one that may be the game's. */
  sure(folder, id, what) {
    const own = this.own(folder, id)
    if (own) return this.make(folder, full(id)) ?? missing(`the ${what} ${id} is left out`)
    if (full(id).startsWith('minecraft:') && host.javaHas(`worldgen/${folder}/${plain(full(id))}`)) return full(id)
    return missing(`there is no ${what} ${id}`)
  }

  /** Makes one of the add-on's own, if that is not done yet. */
  make(folder, id) {
    const key = `${folder} ${id}`
    if (!this.made.has(key)) {
      const name = this.names_.get(key)
      // (Pools name one another in a circle.)
      this.made.set(key, name)
      const [path, body] = this.all[folder].get(id)
      const done = this.addon.try(path, () => {
        this.files.push({ path: `${this.names.id}/worldgen/${folder}/${name.split(':')[1]}.json`, contents: JSON.stringify(this[folder](body, path, id)) })
        return true
      })
      if (!done) this.made.set(key, undefined)
    }
    return this.made.get(key)
  }

  /**
   * All of them. `template` gives what Flint calls a building from its place in the folder `structures`, `feature` the same for a feature
   * by its id, `states` those of the add-on's own blocks, and `table` what a loot table is called.
   */
  build(template, feature, states, table) {
    Object.assign(this, { template, feature, states, table })
    for (const folder of ['processor_list', 'template_pool', 'structure', 'structure_set']) for (const id of this.all[folder].keys()) this.make(folder, id)
    return this.files
  }

  structure(body, path) {
    const adapts = ['bury', 'beard_thin', 'beard_box', 'encapsulate'].find(one => one === plain(body.terrain_adaptation)) ?? 'none'
    const biomes = biomesOf(body.biome_filters)
    if (!biomes.length) this.addon.note(`${path}: none of the biomes it asks for is there, so it only comes by /place`)
    const far = body.max_distance_from_center ?? 80
    const [wide, high] = typeof far === 'object' ? [far.horizontal, far.vertical] : [far, far]
    const { dimension_padding: padding, start_jigsaw_name: starts } = body
    const step = plain(body.step)
    const map = heightmaps[plain(body.heightmap_projection)]
    return {
      type: 'minecraft:jigsaw',
      biomes,
      step: steps.includes(step) ? step : 'surface_structures',
      terrain_adaptation: adapts,
      spawn_overrides: {},
      start_pool: this.sure('template_pool', body.start_pool, 'pool'),
      ...(starts && { start_jigsaw_name: full(starts) }),
      size: whole(body.max_depth, 0, 20, 7),
      start_height: height(body.start_height ?? { absolute: 0 }, biomes),
      ...(map && { project_start_to_heightmap: map }),
      max_distance_from_center: { horizontal: whole(wide, 1, adapts === 'none' ? 128 : 116, 80), vertical: whole(high, 1, 4064, 4064) },
      ...(padding !== undefined && { dimension_padding: typeof padding === 'object' ? { bottom: whole(padding.bottom, 0, 4064, 0), top: whole(padding.top, 0, 4064, 0) } : whole(padding, 0, 4064, 0) }),
      pool_aliases: list(body.pool_aliases).flatMap(alias => this.alias(alias)),
      liquid_settings: plain(body.liquid_settings) === 'ignore_waterlogging' ? 'ignore_waterlogging' : 'apply_waterlogging',
      use_expansion_hack: false,
    }
  }

  /** One pool instead of another, for a whole structure: `direct`, `random` or `random_group`. */
  alias({ type, alias, target, targets, groups }) {
    const pool = id => this.own('template_pool', id) ?? full(id)
    const some = (all, turned) => list(all).map(({ data, weight }) => ({ data: turned(data), weight: whole(weight, 1, 10000, 1) }))
    const kind = plain(type)
    if (kind === 'direct') return [{ type: 'minecraft:direct', alias: pool(alias), target: pool(target) }]
    if (kind === 'random') return [{ type: 'minecraft:random', alias: pool(alias), targets: some(targets, pool) }]
    if (kind === 'random_group') return [{ type: 'minecraft:random_group', groups: some(groups, group => list(group).flatMap(one => this.alias(one))) }]
    return missing(`there is no pool alias of the kind ${type}`)
  }

  structure_set({ placement = {}, structures }, path, id) {
    const there = this.some(structures, path, ({ structure, weight }) => ({ structure: this.sure('structure', structure, 'structure'), weight: whole(weight, 1, 10000, 1) }))
    if (!there.length) missing('none of its structures is there')
    if (!/^random_spread$/.test(plain(placement.type ?? 'random_spread'))) missing(`there is no placement ${placement.type}`)
    const spacing = whole(placement.spacing, 1, 4096, 32)
    // (Where they are goes by the salt: without one, sets of two names are not to be in the same places.)
    const salt = [...id].reduce((sum, sign) => (Math.imul(sum, 31) + sign.charCodeAt(0)) & 0x7fffffff, 7)
    return {
      structures: there,
      placement: {
        type: 'minecraft:random_spread',
        salt: whole(placement.salt, 0, 0x7fffffff, salt),
        spacing,
        separation: whole(placement.separation, 0, spacing - 1, Math.min(8, spacing - 1)),
        spread_type: plain(placement.spread_type) === 'triangular' ? 'triangular' : 'linear',
      },
    }
  }

  template_pool({ elements, fallback }, path) {
    const there = this.some(elements, path, ({ element, weight }) => ({ element: this.element(element ?? {}, path), weight: whole(weight, 1, 150, 1) }))
    const after = fallback === undefined || full(fallback) === nowhere ? nowhere : this.some([fallback], path, one => this.sure('template_pool', one, 'pool'))[0]
    return { elements: there, fallback: after ?? nowhere }
  }

  element(element, path) {
    const { location, feature, elements, processors } = element
    const kind = plain(element.element_type)
    const projection = plain(element.projection) === 'terrain_matching' ? 'terrain_matching' : 'rigid'
    if (kind === 'empty_pool_element') return { element_type: 'minecraft:empty_pool_element' }
    if (kind === 'single_pool_element' || kind === 'legacy_single_pool_element') {
      const waters = { override_liquid_settings: plain(element.override_liquid_settings) }
      return {
        element_type: `minecraft:${kind}`,
        location: this.template(String(location)),
        projection,
        processors: processors === undefined || processors === nowhere ? nowhere : typeof processors === 'string' ? this.sure('processor_list', processors, 'list of processors') : this.processor_list(Array.isArray(processors) ? { processors } : processors, path),
        ...(/^(apply|ignore)_waterlogging$/.test(waters.override_liquid_settings) && waters),
      }
    }
    if (kind === 'feature_pool_element') {
      const flints = this.feature(String(feature)) ?? missing(`there is no feature ${feature}`)
      return { element_type: 'minecraft:feature_pool_element', feature: { feature: flints, placement: [] }, projection }
    }
    if (kind !== 'list_pool_element') return missing(`there is no element of the kind ${element.element_type}`)
    const there = this.some(elements, path, one => this.element(one, path))
    return there.length ? { element_type: 'minecraft:list_pool_element', elements: there, projection } : missing('nothing in one of its lists is there')
  }

  processor_list({ processors }, path) {
    return { processors: this.some(processors, path, one => this.processor(one, path)) }
  }

  processor(processor, path) {
    const kind = plain(processor.processor_type)
    const processor_type = `minecraft:${kind}`
    if (kind === 'rule') return { processor_type, rules: this.some(processor.rules, path, rule => this.rule(rule)) }
    if (kind === 'block_ignore') return { processor_type, blocks: list(processor.blocks).map(block => this.block(block)) }
    if (kind === 'protected_blocks') return { processor_type, value: `#${full(String(processor.value).replace(/^#/, ''))}` }
    if (kind === 'capped') return { processor_type, limit: amount(processor.limit), delegate: this.processor(processor.delegate ?? {}, path) }
    return missing(`there is no processor ${processor.processor_type}`)
  }

  rule({ input_predicate: input, location_predicate: there, position_predicate: where, output_state: output, block_entity_modifier: modifier }) {
    const always = { predicate_type: 'minecraft:always_true' }
    const at = plain(where?.predicate_type)
    const numbers = Object.fromEntries(['min_chance', 'max_chance', 'min_dist', 'max_dist'].filter(key => Number.isFinite(where?.[key])).map(key => [key, where[key]]))
    return {
      input_predicate: this.predicate(input ?? always),
      location_predicate: this.predicate(there ?? always),
      ...(at === 'axis_aligned_linear_pos' && { position_predicate: { predicate_type: `minecraft:${at}`, axis: ['x', 'y', 'z'].includes(where.axis) ? where.axis : 'y', ...numbers } }),
      output_state: this.block(output ?? missing('a rule in it puts no block')),
      ...(plain(modifier?.type) === 'append_loot' && { block_entity_modifier: { type: 'minecraft:append_loot', loot_table: this.loot(modifier.loot_table) } }),
    }
  }

  predicate({ predicate_type: type, block, block_state: state, tag, probability }) {
    const kind = plain(type)
    const predicate_type = `minecraft:${kind}`
    const chance = kind.startsWith('random_') && { probability: Number.isFinite(probability) ? probability : 1 }
    if (kind === 'always_true') return { predicate_type }
    if (/^(random_)?block_match$/.test(kind)) return { predicate_type, block: this.block(block), ...chance }
    if (/^(random_)?blockstate_match$/.test(kind)) return { predicate_type, block_state: this.block(state), ...chance }
    if (kind === 'tag_match') return { predicate_type, tag: full(tag) }
    return missing(`there is no predicate ${type}`)
  }

  /** A block: one of the add-on's own as Flint has it, or one of the game's, by the name and the states that Bedrock has for it. */
  block(block) {
    const { name = block, states = {} } = typeof block === 'object' && block ? block : {}
    if (typeof name !== 'string') return missing('a block in it has no name')
    const id = full(name)
    const flints = this.names.own.get(id)
    if (flints) {
      const [own, properties] = parts(ownBlock(flints, this.states.get(id), states))
      return { id: own, properties }
    }
    if (!id.startsWith('minecraft:')) missing(`there is no block ${name}`)
    return { 'flint:bedrock': id, states }
  }

  loot(path) {
    const own = this.table(path)
    if (own) return own
    // (Java has what lies in the ground of its ruins elsewhere.)
    const name = path.replace(/^loot_tables\//, '').replace(/\.json$/, '').replace(/^entities\/(.*)_brushable_block/, 'archaeology/$1')
    return host.javaHas(`loot_table/${name}`) ? `minecraft:${name}` : missing(`there is no loot table ${path}`)
  }

  /** What becomes of each in a list: one that is wrong does not take the others with it. */
  some(all, path, turned) {
    return list(all).flatMap(one => {
      try {
        return [turned(one)]
      } catch (error) {
        this.addon.note(`${path}: ${error.message ?? error}`)
        return []
      }
    })
  }
}

/** How many blocks a processor may change: a number, `{ type, value }` or `{ type, min_inclusive, max_inclusive }`. */
function amount(limit) {
  if (typeof limit !== 'object' || !limit) return whole(limit, 1, 4096, 1)
  const [low, high] = [limit.min_inclusive ?? limit.min ?? limit.value, limit.max_inclusive ?? limit.max ?? limit.value]
  const least = whole(low, 0, 4096, 1)
  return { type: 'minecraft:uniform', min_inclusive: least, max_inclusive: Math.max(least, whole(high, 0, 4096, 1)) }
}

/** Where it begins: a height, or one between two. */
function height(from, biomes) {
  // (Java knows no height over the sea: it is always the same in each dimension.)
  const sea = biomes.length && biomes.every(biome => /nether|crimson|warped|basalt|soul_sand/.test(biome)) ? 32 : 63
  const anchor = value => {
    if (Number.isFinite(value)) return { absolute: whole(value, -2032, 2031) }
    const [kind, by] = Object.entries(value ?? {}).find(([, number]) => Number.isFinite(number)) ?? missing('it does not say at which height it begins')
    if (kind === 'from_sea') return { absolute: whole(sea + by, -2032, 2031) }
    return ['absolute', 'above_bottom', 'below_top'].includes(kind) ? { [kind]: whole(by, -2032, 2031) } : missing(`there is no height ${kind}`)
  }
  const kind = plain(from.type)
  if (kind === 'uniform') return { type: 'minecraft:uniform', min_inclusive: anchor(from.min ?? from.min_inclusive), max_inclusive: anchor(from.max ?? from.max_inclusive) }
  return anchor(kind === 'constant' ? from.value : from)
}
