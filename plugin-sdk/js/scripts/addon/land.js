// What an add-on puts into new land: its features (`features`), and the rules that say which goes where (`feature_rules`). Flint's
// generator reads them as they are (src/world/worldgen/feature/addon.rs), once every name in them is one that Flint has:
// here they become files of a data pack. Ores that a rule places without formulas are ores as any plugin's.
import * as host from 'flint:script/source'
import { ownBlock } from './api/ids.js'
import { biomeNamed, biomesByDimension, biomesWith } from './biomes.js'
import { molang } from './molang.js'

const list = value => (value === undefined ? [] : Array.isArray(value) ? value : [value])
const number = value => Number(molang(value ?? 0)) || 0

// Where in the features' files other features are named.
const naming = new Set(['places_feature', 'feature_to_snap', 'feature_to_place', 'vegetation_feature', 'scan_surface_feature', 'feature', 'log_decoration_feature'])
const kinds = new Set([
  ...[
    'aggregate', 'sequence', 'weighted_random', 'scatter', 'search', 'snap_to_surface', 'surface_relative_threshold', 'height_difference_filter', 'single_block', 'growing_plant', 'multipart_block_column', 'multiface',
    'partially_exposed_blob', 'horizontal_tree_decoration', 'structure_template', 'tree', 'ore', 'vegetation_patch', 'geode', 'sculk_patch',
  ].map(kind => `minecraft:${kind}_feature`),
  ...['conditional_list', 'beards_and_shavers', 'scan_surface', 'rect_layout'].map(kind => `minecraft:${kind}`),
])

// The order in which Bedrock goes through the rules. What comes before the plants of the surface does so here too.
const passes = ['pregeneration', 'first', 'before_underground', 'underground', 'after_underground', 'before_surface', 'surface', 'after_surface', 'before_sky', 'sky', 'after_sky', 'final']

// Bedrock's own features that others name, where Java calls them something else.
const javas = {
  oak_tree: 'oak', fancy_oak_tree: 'fancy_oak', birch_tree: 'birch', super_birch_tree: 'super_birch_bees_0002', spruce_tree: 'spruce', pine_tree: 'pine', mega_pine_tree: 'mega_pine', mega_spruce_tree: 'mega_spruce',
  undecorated_jungle_tree: 'jungle_tree_no_vine', savanna_tree: 'acacia', roofed_tree: 'dark_oak', swamp_tree: 'swamp_oak', standing_oak_tree: 'oak', standing_spruce_tree: 'spruce', roofed_forest: 'dark_oak',
  tall_grass: 'grass', jungle_tall_grass: 'grass_jungle', taiga_tall_grass: 'taiga_grass', fern: 'taiga_grass', ferns: 'taiga_grass', grass_double_plant: 'tall_grass', grass_double_plant_patch: 'tall_grass',
  fern_double_plant: 'large_fern', fern_double_plant_patch: 'large_fern', sunflower_double_plant: 'sunflower', sunflower_double_plant_patch: 'sunflower', sweet_berry_bush: 'berry_bush', fossil: 'fossil_coal',
  cherry_tree: 'cherry', cherry_tree_with_beehive: 'cherry_bees_005', pale_oak_tree: 'pale_oak', red_poplar_tree: 'red_poplar', orange_poplar_tree: 'orange_poplar', yellow_poplar_tree: 'yellow_poplar',
  andesite: 'ore_andesite', diorite: 'ore_diorite', granite: 'ore_granite', dirt: 'ore_dirt', gravel_ore: 'ore_gravel', coal_ore: 'ore_coal', copper_ore: 'ore_copper_small', diamond_ore: 'ore_diamond_small', gold_ore: 'ore_gold',
  iron_ore: 'ore_iron', lapis_ore: 'ore_lapis', redstone_ore: 'ore_redstone', silverfish: 'ore_infested', nether_soul_sand_underground: 'ore_soul_sand', bamboo_then_podzol: 'bamboo_some_podzol',
}
// (Those that no file of Bedrock's describes, because its game makes them by itself.)
Object.assign(javas, {
  reeds: 'sugar_cane', bamboo: 'bamboo_no_podzol', basalt_columns: 'small_basalt_columns', huge_mushroom: 'huge_red_mushroom', clay: 'disk_clay', sand: 'disk_sand', gravel: 'disk_gravel',
  seagrass: 'seagrass_short', pickle: 'sea_pickle', coral: 'warm_ocean_vegetation', coral_crust: 'warm_ocean_vegetation', _basalt_pillar: 'basalt_pillar', _huge_crimson_fungus: 'crimson_fungus',
  _huge_warped_fungus: 'warped_fungus', _twisting_vines_cluster: 'twisting_vines', _weeping_vines_cluster: 'weeping_vines', 'legacy:bamboo_jungle_tree': 'bamboo_vegetation', 'legacy:birch_forest_tree': 'trees_birch',
  'legacy:birch_forest_mutated_tree': 'birch_tall', 'legacy:emerald_ore': 'ore_emerald', 'legacy:extreme_hills_plus_trees_tree': 'trees_windswept_hills', 'legacy:flower_forest_flower': 'flower_flower_forest',
  'legacy:flower_forest_foliage': 'flower_flower_forest', 'legacy:flower_forest_tree': 'trees_flower_forest', 'legacy:forest_flower': 'flower_default', 'legacy:forest_foliage': 'forest_flowers',
  'legacy:overworld_flower': 'flower_default', 'legacy:plains_flower': 'flower_plain', 'legacy:swamp_flower': 'flower_swamp', 'legacy:swamp_foliage': 'grass', 'legacy:forest_rock': 'forest_rock',
  'legacy:forest_tree': 'trees_birch_and_oak_leaf_litter', 'legacy:ice': 'iceberg_packed', 'legacy:ice_tree': 'trees_snowy', 'legacy:jungle_edge_tree': 'trees_sparse_jungle', 'legacy:jungle_tree': 'trees_jungle',
  'legacy:mega_taiga_tree': 'trees_old_growth_pine_taiga', 'legacy:mesa_plateau_stone_tree': 'trees_badlands', 'legacy:plains_tree': 'trees_plains', 'legacy:redwood_taiga_mutated_tree': 'trees_old_growth_spruce_taiga',
  'legacy:savanna_tree': 'trees_savanna', 'legacy:savanna_mutated_tree': 'trees_savanna', 'legacy:small_mushrooms': 'brown_mushroom', 'legacy:springs': 'spring_water', 'legacy:taiga_tree': 'trees_taiga',
})
// (These have the same name.)
for (const name of ['jungle_tree', 'jungle_bush', 'mega_jungle_tree', 'fallen_birch_tree', 'fallen_jungle_tree', 'fallen_oak_tree', 'fallen_spruce_tree', 'fallen_super_birch_tree', 'crimson_fungus', 'warped_fungus', 'crimson_roots', 'nether_sprouts', 'kelp', 'vines', 'waterlily', 'cactus', 'dead_bush', 'melon', 'pumpkin', 'ice_spike', 'ice_patch', 'desert_well', 'delta', 'brown_mushroom', 'red_mushroom']) javas[name] = name

/** Java's feature that is most like one of Bedrock's: `minecraft:select_oak_tree_feature`. */
export function likeOf(id) {
  const name = id.replace(/^minecraft:/, '').replace(/_feature$/, '')
  const plain = name.replace(/^(optional|select|random|scatter|noop)_/, '').replace(/_scatter$/, '').replace(/_with_.*$/, '').replace(/_from_sapling$/, '')
  const java = javas[name] ?? javas[plain]
  return java && `minecraft:${java}`
}

class Features {
  /** `[path, kind, what is in it]` by the ids. */
  all = new Map()
  made = new Map()
  files = []

  constructor(addon, names, states, read) {
    Object.assign(this, { addon, names, states, read })
    for (const [path, file] of addon.all(addon.behaviours, 'features')) {
      const [kind, body] = Object.entries(file).find(([key, value]) => value?.description?.identifier && key.startsWith('minecraft:')) ?? []
      if (body) this.all.set(body.description.identifier.toLowerCase(), [path, kind, body])
      else addon.note(`${path} is left out: there is no feature in it`)
    }
    this.structures = new Map(addon.behaviours.flatMap(pack => pack.below('structures', '.mcstructure').map(file => {
      const [space, ...rest] = file.slice('structures/'.length, -'.mcstructure'.length).split('/')
      return [(rest.length ? `${space}:${rest.join('/')}` : `mystructure:${space}`).toLowerCase(), pack.folder + file]
    })))
  }

  /** What Flint calls a feature, once it is there. */
  named(id) {
    const key = String(id).toLowerCase()
    if (!this.made.has(key)) {
      if (!this.all.has(key)) {
        const java = likeOf(key)
        if (!java) throw new Error(`there is no feature ${id}`)
        this.made.set(key, java)
      } else {
        const [path, kind, body] = this.all.get(key)
        // (Until it is done, whoever names it goes round in a circle.)
        this.made.set(key, undefined)
        this.addon.try(path, () => {
          if (!kinds.has(kind)) throw new Error(`Flint does not know features of the kind ${kind}`)
          const { description, ...rest } = body
          this.write(this.names.nameOf(key), { [kind]: this.turned(rest) })
          this.made.set(key, `${this.names.id}:${this.names.nameOf(key)}`)
        })
      }
    }
    const made = this.made.get(key)
    if (!made) throw new Error(`the feature ${id} is left out`)
    return made
  }

  write(name, what) {
    this.files.push({ path: `${this.names.id}/worldgen/feature/${name}.json`, contents: JSON.stringify({ type: 'flint:addon', ...what }) })
  }

  /** Those of a list that are there: one that is left out does not take the others with it. */
  some(all, of = one => one) {
    const there = all.filter(one => {
      try {
        return this.named(of(one))
      } catch {
        return false
      }
    })
    if (!there.length) throw new Error('none of the features that it names is there')
    return there
  }

  /** The same with names as Flint has them. */
  turned(value, key) {
    if (naming.has(key)) return this.named(value)
    if (key === 'features') return this.some(value, one => (Array.isArray(one) ? one[0] : one)).map(one => (Array.isArray(one) ? [this.named(one[0]), ...one.slice(1)] : this.named(one)))
    if (key === 'conditional_features') value = this.some(value, one => one.places_feature)
    if (key === 'structure_name') return this.structure(value)
    if (typeof value === 'string') return this.mine(value) ?? formula(value)
    if (Array.isArray(value)) return value.map(one => this.turned(one))
    if (!value || typeof value !== 'object') return value
    const own = typeof value.name === 'string' && this.mine(value.name, value.states)
    return own || Object.fromEntries(Object.entries(value).map(([name, one]) => [name, this.turned(one, name)]))
  }

  /** One of the add-on's own blocks as Flint has it: `cool:reeds[age=3]`. */
  mine(id, states) {
    const flints = this.names.own.get(id.toLowerCase())
    return flints && ownBlock(flints, this.states.get(id.toLowerCase()), states)
  }

  structure(id) {
    const key = (id.includes(':') ? id : `mystructure:${id}`).toLowerCase()
    const file = this.structures.get(key)
    if (!file) throw new Error(`there is no structure ${id}`)
    const name = key.replace(/^mystructure:/, '').replace(/[^a-z0-9_./-]/g, '/')
    const path = `${this.names.id}/structure/addon/${name}.nbt`
    if (!this.files.some(one => one.path === path)) this.files.push({ path, contents: this.read(file) })
    return `${this.names.id}:addon/${name}`
  }
}

/** Formulas ask for Bedrock's biomes and their tags; the generator knows which biomes there are. */
const formula = text => text.replace(/\bq(?:uery)?\.(has_biome_tag|is_biome)\s*\(([^)]*)\)/gi, (_, asks, given) => {
  const named = [...given.matchAll(/['"]([^'"]*)['"]/g)].map(([, one]) => one)
  const biomes = asks.toLowerCase() === 'is_biome' ? named.map(name => biomeNamed(name)).filter(Boolean) : biomesWith(named)
  return `query.is_biome(${biomes.map(biome => `'${biome}'`).join(', ')})`
})

/** An ore of a rule that places it without formulas, as `land-part.ore`. */
function oreOf(names, ore, distribution) {
  const rules = ore.replace_rules ?? [{ places_block: ore.places_block, may_replace: ore.may_replace }]
  const targets = rules.flatMap(({ places_block: block, may_replace: may }) => {
    const puts = names.sure(typeof block === 'string' ? block : block.name)
    const over = list(may).map(one => names.item(typeof one === 'string' ? one : one.name)).filter(Boolean)
    return (over.length ? over : ['#minecraft:stone_ore_replaceables']).map(replaces => ({ replaces, block: puts }))
  })
  const { extent = [0, 64], distribution: how } = typeof distribution.y === 'object' ? distribution.y : { extent: [number(distribution.y), number(distribution.y)] }
  const [lowest, highest] = extent.map(value => Math.min(320, Math.max(-64, Math.round(number(value)))))
  const scatter = distribution.scatter_chance
  const chance = typeof scatter === 'object' ? scatter.numerator / scatter.denominator : scatter === undefined ? 1 : number(scatter) / 100
  return {
    targets: targets.slice(0, 16),
    size: Math.min(64, Math.max(1, Math.round(ore.count ?? 9))),
    veins: Math.min(256, Math.max(0.01, number(distribution.iterations ?? 1) * chance)),
    lowest: Math.min(lowest, highest),
    highest: Math.max(lowest, highest),
    spread: how === 'triangle' || how === 'gaussian' ? 'middle' : 'even',
  }
}
const asks = value => (typeof value === 'string' ? /[a-z]\s*\./i.test(value) : value !== null && typeof value === 'object' && Object.values(value).some(asks))

/**
 * What goes into new land, and the `files` of a data pack that say what that is. `feature` and `featurerule` are what Flint calls one of
 * the add-on's or of the game's, by the name it has on Bedrock. `read` gives a structure's file with Flint's names in it.
 */
export function landOf(addon, names, states, read) {
  const features = new Features(addon, names, states, read)
  const land = []
  const [rules, taken] = [new Map(), new Set()]
  for (const [path, file] of addon.all(addon.behaviours, 'feature_rules')) {
    const { description, conditions = {}, distribution = {} } = file['minecraft:feature_rules'] ?? {}
    if (!description) continue
    addon.try(path, () => {
      const places = biomesByDimension(conditions['minecraft:biome_filter'])
      if (!places.length) throw new Error('none of the biomes it asks for is there')
      let name = names.nameOf(description.identifier)
      while (taken.has(name)) name += '_'
      taken.add(name)
      const [, kind, body] = features.all.get(String(description.places_feature).toLowerCase()) ?? []
      if (kind === 'minecraft:ore_feature' && !asks(distribution)) {
        const part = { ore: oreOf(names, body, distribution) }
        return void land.push(...places.map(([dimension, biomes], i) => ({ name: i ? `${name}_${i}` : name, dimension, biomes, part })))
      }
      const pass = Math.max(0, passes.indexOf(String(conditions.placement_pass ?? 'surface_pass').replace(/_pass$/, '')))
      const what = { description: { places_feature: features.named(description.places_feature) }, biomes: places.flatMap(([, biomes]) => biomes), distribution: features.turned(distribution) }
      features.write(`rule/${name}`, { 'minecraft:feature_rules': what })
      rules.set(description.identifier.toLowerCase(), `${names.id}:rule/${name}`)
      const json = JSON.stringify({ feature: `${names.id}:rule/${name}`, placement: [] })
      // (What is put in one after the other goes by the order of the names.)
      land.push(...places.map(([dimension], i) => ({ name: `${String.fromCharCode(97 + pass)}_${name}${i ? `_${i}` : ''}`, dimension, biomes: [], part: pass < passes.indexOf('surface') ? { underground: json } : { surface: json } })))
    })
  }
  // (Scripts can place those that no rule does.)
  for (const [id, [path]] of features.all) if (!features.made.has(id)) addon.try(path, () => void features.named(id))
  const full = id => (id.includes(':') ? id : `minecraft:${id}`).toLowerCase()
  // (Whoever names one by Java's name for it means that one.)
  const games = id => (id.startsWith('minecraft:') && host.javaHas(`worldgen/feature/${id.slice('minecraft:'.length)}`) ? id : undefined)
  const of = id => features.made.get(full(id)) ?? likeOf(full(id)) ?? games(full(id))
  /** What a building is called by its place in the folder `structures`: one of the add-on's, or of the game's. */
  const template = location => {
    const [space, ...rest] = location.toLowerCase().replace(/^minecraft:/, '').split('/')
    const id = rest.length ? `${space}:${rest.join('/')}` : `mystructure:${space}`
    const own = features.structures.has(id)
    if (!own && !host.javaHas(`structure/${[space, ...rest].join('/')}`)) throw new Error(`there is no structures/${location}.mcstructure`)
    return own ? features.structure(id) : `minecraft:${[space, ...rest].join('/')}`
  }
  return { land, files: features.files, template, feature: of, featurerule: id => rules.get(full(id)) }
}
